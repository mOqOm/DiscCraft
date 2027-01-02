use crate::params::{opt_str, opt_u64, req_link, req_str, req_u64, req_usize, with_streams};
use crate::{CommandResult, CommandSpec, Session};
use disccraft_project::{
    AssetId, AssetKind, AudioTrack, ClipTrim, FrameRate, Link, LinkStreams, MAX_AUDIO_TRACKS,
    SubtitleColor, SubtitleColorSet, SubtitleGroup, SubtitleSetHolder, SubtitleTrack, Tick,
    TimelineId, VideoStandard,
};
use serde_json::{Map, Value};
use std::collections::BTreeSet;

use super::source_subtitles::{LeftOutSubtitle, Why, unread_characters};
use super::{always_enabled, empty_object, object};

pub(crate) const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "timeline.import",
        label: "Import as Timeline",
        menu: &["File", "Import"],
        shortcut: None,
        params: r#"{"paths": [string] (videos, or sounds: a sound's timeline has no video and the sound on audio track 1, and plays black, or pictures: a picture's timeline has one still clip), "stillSeconds"?: number (a picture's still clip, 6 when left out)} → {"assets": [id], "timelines": [id], "soundLeftOut"?, "soundAsItIs"?, "soundStreamsLeftOut"?, "subtitlesLeftOut"? (as timeline.create gives), "programs"? (as asset.import gives)}"#,
        enabled: always_enabled,
        run: run_import,
        journal: true,
    },
    CommandSpec {
        id: "timeline.create",
        label: "Create Timeline",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"asset"?: id (left out: an empty timeline; a sound: no video and the sound on audio track 1, which plays black; a picture: one still clip), "name"?: string, "stillSeconds"?: number (a picture's still clip, 6 when left out)} → {"timeline", "soundLeftOut"?: [string] (sound of the video that no disc takes and DiscCraft cannot decode, such as Dolby TrueHD: it has no track), "soundAsItIs"?: [string] (DTS: its track goes on the disc as it is and is not heard before), "soundStreamsLeftOut"?: [number] (the video's sound streams past the 8 audio tracks a timeline has, 0 = its first: they get no track), "subtitlesLeftOut"?: [{"format", "language", "why"}] (subtitle tracks of the video that the timeline did not get: "format" for one that is not read, such as WebVTT in an MP4, "nothing" for an empty or damaged one, "full" past 32), "unreadCharacters"?: number (characters of its subtitles that have no text, such as those a Japanese broadcaster sends as drawings: each is written as 〓)}"#,
        enabled: always_enabled,
        run: run_create,
        journal: true,
    },
    CommandSpec {
        id: "timeline.addChapter",
        label: "Add Chapter",
        menu: &["Timeline"],
        shortcut: Some("C"),
        params: r#"{"timeline": id, "timecode"?: "HH:MM:SS;FF", "time"?: ticks, "name"?: string, "apart"?: bool (true: 0.4 seconds or more from the other chapters, as Encore adds one: on a GOP, the next one when that is nearer; elsewhere, 0.4 seconds after the chapter before or before the one after, when nearer than that; none where that too is nearer)}"#,
        enabled: always_enabled,
        run: run_add_chapter,
        journal: true,
    },
    CommandSpec {
        id: "timeline.appendVideo",
        label: "Add Video Clip",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "asset": id (a video, or a picture: a still clip), "stillSeconds"?: number (a still clip's length, 6 when left out)} → {"clip", "chapter", "audioTrack": number or null, "time", "timecode", "soundLeftOut"?, "soundAsItIs"?, "soundStreamsLeftOut"?, "subtitlesLeftOut"? (as timeline.create gives), "soundNotJoined"?: true (its sound or that of the clips before is DTS, and the other is not)}"#,
        enabled: always_enabled,
        run: run_append_video,
        journal: true,
    },
    CommandSpec {
        id: "timeline.removeVideo",
        label: "Delete Video Clip",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "clip": index (1 = the second clip), "ripple"?: bool (false: its place is left empty)}"#,
        enabled: always_enabled,
        run: run_remove_video,
        journal: true,
    },
    CommandSpec {
        id: "timeline.trimVideo",
        label: "Trim Video Clip",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "clip": index (0 on a timeline of sound alone, for the black kept at its end), "edge": "in" | "out", "timecode"?: "HH:MM:SS;FF", "time"?: ticks} → {"start", "end": frames of the file or null (to its end), "endGap"?: frames (the out edge of the last clip with black kept after it, a shorter file having been put in its place: the end of that black, which a time before the clip's own end takes off)}"#,
        enabled: always_enabled,
        run: run_trim_video,
        journal: true,
    },
    CommandSpec {
        id: "timeline.moveVideo",
        label: "Move Video Clip",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "clip": index, "timecode"?: "HH:MM:SS;FF", "time"?: ticks}"#,
        enabled: always_enabled,
        run: run_move_video,
        journal: true,
    },
    CommandSpec {
        id: "timeline.clips",
        label: "List Video Clips",
        menu: &[],
        shortcut: None,
        params: r#"{"timeline": id} → {"clips": [{"asset", "start", "duration", "sourceStart", "still"?: true (a still clip: a picture), "scale"?: "scaleAndMatte" | "scaleAndCrop" | "noScale"}], "duration" (the timeline's: its clips, or to the end of its sound when that goes on past them, which plays over black), "endGap"?: frames (the black the timeline keeps after its last clip, a shorter file having been put in its place)}"#,
        enabled: always_enabled,
        run: run_clips,
        journal: false,
    },
    CommandSpec {
        id: "timeline.stepGop",
        label: "Step to GOP",
        menu: &[],
        shortcut: None,
        params: r#"{"timeline": id, "timecode"?: "HH:MM:SS;FF", "time"?: ticks, "forward"?: bool (false: the previous GOP)} → {"time": ticks or null (no GOP to go to: forward from the last GOP, back from the start, in a clip whose GOPs are not known (H.264, a file converted from another rate), in the empty stretch in front of a clip, past the end of the video; the Monitor's playhead stays)}"#,
        enabled: always_enabled,
        run: run_step_gop,
        journal: false,
    },
    CommandSpec {
        id: "timeline.removeChapter",
        label: "Delete Chapter",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "chapter": index}"#,
        enabled: always_enabled,
        run: run_remove_chapter,
        journal: true,
    },
    CommandSpec {
        id: "timeline.moveChapter",
        label: "Move Chapter",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "chapter": index, "timecode"?: "HH:MM:SS;FF", "time"?: ticks}"#,
        enabled: always_enabled,
        run: run_move_chapter,
        journal: true,
    },
    CommandSpec {
        id: "timeline.renameChapter",
        label: "Rename Chapter",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "chapter": index, "name": string}"#,
        enabled: always_enabled,
        run: run_rename_chapter,
        journal: true,
    },
    CommandSpec {
        id: "timeline.setPosterFrame",
        label: "Set Poster Frame",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "chapter": index, "time"?: ticks | null, "timecode"?: string}"#,
        enabled: always_enabled,
        run: run_set_poster_frame,
        journal: true,
    },
    CommandSpec {
        id: "timeline.setChapterEndAction",
        label: "Set Chapter End Action",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "chapter": index, "target": Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}"#,
        enabled: always_enabled,
        run: run_set_chapter_end_action,
        journal: true,
    },
    CommandSpec {
        id: "timeline.setChapterOverride",
        label: "Set Chapter Override",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "chapter": index, "target": Link | null, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}"#,
        enabled: always_enabled,
        run: run_set_chapter_override,
        journal: true,
    },
    CommandSpec {
        id: "timeline.setEndAction",
        label: "Set End Action",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "target": Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}"#,
        enabled: always_enabled,
        run: run_set_end_action,
        journal: true,
    },
    CommandSpec {
        id: "timeline.setParentalLevel",
        label: "Set Parental Level",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "level": null (the disc's level) | 0 (none) | 1-8}"#,
        enabled: always_enabled,
        run: run_set_parental_level,
        journal: true,
    },
    CommandSpec {
        id: "timeline.setParentalAlternative",
        label: "Set If Not Allowed",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "target": Link (not set: stop)}"#,
        enabled: always_enabled,
        run: run_set_parental_alternative,
        journal: true,
    },
    CommandSpec {
        id: "timeline.setParentalChapter",
        label: "Set Chapter Parental Alternative",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "chapter": from 0 (the chapter's number - 1), "level": 2-8 (players below this level play the alternative) | null (no alternative), "asset"?: id (the alternative video; needed with level)}"#,
        enabled: always_enabled,
        run: run_set_parental_chapter,
        journal: true,
    },
    CommandSpec {
        id: "timeline.setMenuRemote",
        label: "Set Remote Menu",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "target": Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}"#,
        enabled: always_enabled,
        run: run_set_menu_remote,
        journal: true,
    },
    CommandSpec {
        id: "timeline.setPopupMenu",
        label: "Set Pop-up Menu",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "menu": id | null}"#,
        enabled: always_enabled,
        run: run_set_popup_menu,
        journal: true,
    },
    CommandSpec {
        id: "timeline.list",
        label: "List Timelines",
        menu: &["Timeline"],
        shortcut: None,
        params: "{}",
        enabled: always_enabled,
        run: run_list,
        journal: false,
    },
    CommandSpec {
        id: "timeline.addAudioTrack",
        label: "Add Audio Track",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "asset": id, "language"?: string, "stream"?: number (the file's sound stream, 0 = its first)}"#,
        enabled: always_enabled,
        run: run_add_audio_track,
        journal: true,
    },
    CommandSpec {
        id: "timeline.addSubtitleTrack",
        label: "Add Subtitle Track",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "asset": id (.srt), "language"?: string (without it, the one at the end of the file's name, as in movie.en.srt or movie.jpn.srt; a VobSub's own), "stream"?: number (a VobSub's language, 0 = the file's first; without it every language of the file becomes a track), "justify"?: "left" | "center" | "right", "frame"?: [left, top, right, bottom] (0 to 10000), "align"?: 0-100 (from the top) | null (the bottom) (the side, the text frame and the place of the file's text subtitles that have no place of their own, kept in the project as the track's own; the import dialog gives Encore's, left, [1000, 1000, 9000, 9000] and the bottom)} → {"track", "tracks"}"#,
        enabled: always_enabled,
        run: run_add_subtitle_track,
        journal: true,
    },
    CommandSpec {
        id: "timeline.duplicateSubtitleTrack",
        label: "Duplicate Track",
        menu: &["Edit"],
        shortcut: None,
        params: r#"{"timeline": id, "track": index} → {"track"} (a copy of the subtitle track, its file, language, colour group and clips, after the last one)"#,
        enabled: always_enabled,
        run: run_duplicate_subtitle_track,
        journal: true,
    },
    CommandSpec {
        id: "timeline.importSourceChapters",
        label: "Source Chapters to Chapter Points",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "replace"?: bool (replaces the chapter points there are)} → {"added", "skipped"} (the chapters in an mkv or mp4)"#,
        enabled: always_enabled,
        run: run_import_source_chapters,
        journal: true,
    },
    CommandSpec {
        id: "timeline.importSourceSubtitles",
        label: "Subtitles in the Video to Subtitle Tracks",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id} → {"added", "extended", "there", "skipped", "subtitlesLeftOut"?, "unreadCharacters"? (as timeline.create gives)} (the subtitles in the files of all the clips: an mkv's, an mp4 / mov's text and VobSub tracks, a television recording's DVB subtitles, teletext and ARIB captions, and a Blu-ray clip's PGS, are taken out to .srt / .sup / .idx in `<project>.subtitles` and added as subtitle tracks, one for each language; a track that has some of them from before is extended, and one that has them all is left as it is (there); a DVD draws PGS in its four colours, a Blu-ray makes VobSub PGS)"#,
        enabled: always_enabled,
        run: super::source_subtitles::run_import_source_subtitles,
        journal: true,
    },
    CommandSpec {
        id: "timeline.importFilmCraftMarkers",
        label: "FilmCraft Markers to Chapters",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "path": string (.fcproj), "sequence"?: string, "all"?: bool}"#,
        enabled: always_enabled,
        run: run_import_filmcraft_markers,
        journal: true,
    },
    CommandSpec {
        id: "filmcraft.sequences",
        label: "FilmCraft Project Sequences",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"path": string (.fcproj)}"#,
        enabled: always_enabled,
        run: run_filmcraft_sequences,
        journal: false,
    },
    CommandSpec {
        id: "colorset.save",
        label: "Save Subtitle Color Set As",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"name": string, "timeline"?: id, "slideshow"?: id} (the colours kept as a named set of the project, which the timeline or slideshow goes on)"#,
        enabled: always_enabled,
        run: run_save_color_set,
        journal: true,
    },
    CommandSpec {
        id: "colorset.apply",
        label: "Apply Subtitle Color Set",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"name": string, "timeline"?: id, "slideshow"?: id} (the timeline or slideshow goes on the project's named set, which every timeline and slideshow on it shares)"#,
        enabled: always_enabled,
        run: run_apply_color_set,
        journal: true,
    },
    CommandSpec {
        id: "colorset.delete",
        label: "Delete Subtitle Color Set",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"name": string} (the timelines and slideshows on it go to the Timeline Default)"#,
        enabled: always_enabled,
        run: run_delete_color_set,
        journal: true,
    },
    CommandSpec {
        id: "colorset.export",
        label: "Export Subtitle Color Set",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline"?: id, "slideshow"?: id, "path": string, "name"?: string (the set's name in an Encore file)} (an Encore colour set file, .cs; DiscCraft's own when the path ends in .dccolors)"#,
        enabled: always_enabled,
        run: run_export_color_set,
        journal: false,
    },
    CommandSpec {
        id: "colorset.import",
        label: "Import Subtitle Color Set",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline"?: id, "slideshow"?: id, "path": string, "reserved"?: [string]} (an Encore colour set file, .cs, or DiscCraft's own, .dccolors; "reserved": names no set is kept under, taken as a set's are: the window's name of the Timeline Default; the set is kept under the file's name without its extension when that is free, and the timeline or slideshow goes on it; else it takes the colours as its own) -> {"name": that name, "saved": bool, "taken": bool (a set has that name already)}"#,
        enabled: always_enabled,
        run: run_import_color_set,
        journal: true,
    },
    CommandSpec {
        id: "timeline.setSubtitleColors",
        label: "Set Timeline Color Set",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "groups": [{"fill": [r, g, b], "fillOpacity"?: 0-100, "stroke": [r, g, b], "strokeOpacity"?: 0-100, "antialias"?: [r, g, b], "antialiasOpacity"?: 0-100} x 3] | null (the project's Timeline Default), "timelineDefault"?: bool (the groups become the project's Timeline Default, which every timeline and slideshow without a set of its own shows, and this one goes on it)}"#,
        enabled: always_enabled,
        run: run_set_subtitle_colors,
        journal: true,
    },
    CommandSpec {
        id: "timeline.setSubtitleGroup",
        label: "Set Subtitle Track Color Group",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "track": index, "group": 1-3}"#,
        enabled: always_enabled,
        run: run_set_subtitle_group,
        journal: true,
    },
    CommandSpec {
        id: "timeline.removeSubtitleTrack",
        label: "Delete Subtitle Track",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "track": index}"#,
        enabled: always_enabled,
        run: run_remove_subtitle_track,
        journal: true,
    },
    CommandSpec {
        id: "timeline.setAspect",
        label: "Set Timeline Aspect Ratio",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "aspect": "4:3" | "16:9" | null (the disc's)}"#,
        enabled: always_enabled,
        run: run_set_aspect,
        journal: true,
    },
    CommandSpec {
        id: "timeline.setOverride",
        label: "Set Override",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "target": Link | null, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}"#,
        enabled: always_enabled,
        run: run_set_override,
        journal: true,
    },
    CommandSpec {
        id: "timeline.setUserOps",
        label: "Set User Operations",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "prohibited": ["fastForward", ...]}"#,
        enabled: always_enabled,
        run: run_set_user_ops,
        journal: true,
    },
    CommandSpec {
        id: "timeline.trimAudio",
        label: "Trim Audio Clip",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "track": index, "clip"?: number (0 = the first clip), "edge": "in" | "out", "timecode"?: "HH:MM:SS;FF", "time"?: ticks} → {"start", "trimStart", "trimEnd": frames of the file or null (to its end), "endGap"?: frames (the black the clip keeps after its sound, a shorter file having been put in its place: the out edge is the end of that black, which a time in it or past it leaves as it is, and a time in the sound takes off)}"#,
        enabled: always_enabled,
        run: run_trim_audio,
        journal: true,
    },
    CommandSpec {
        id: "timeline.moveAudio",
        label: "Move Audio Clip",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "track": index, "clip"?: number (0 = the first clip), "timecode"?: "HH:MM:SS;FF", "time"?: ticks}"#,
        enabled: always_enabled,
        run: run_move_audio,
        journal: true,
    },
    CommandSpec {
        id: "timeline.setAudioStream",
        label: "Set Audio Track Stream",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "track": index, "stream": number (the file's sound stream, 0 = its first)}"#,
        enabled: always_enabled,
        run: run_set_audio_stream,
        journal: true,
    },
    CommandSpec {
        id: "timeline.setTrackLanguage",
        label: "Set Track Language",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "kind": "audio"|"subtitle", "track": index, "language": "ja" (ISO 639-1, or "")}"#,
        enabled: always_enabled,
        run: run_set_track_language,
        journal: true,
    },
    CommandSpec {
        id: "timeline.addAudioClip",
        label: "Add Audio Clip",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "track": index, "asset": id, "timecode"?: "HH:MM:SS;FF", "time"?: ticks (left out: after the last clip)}"#,
        enabled: always_enabled,
        run: run_add_audio_clip,
        journal: true,
    },
    CommandSpec {
        id: "timeline.removeAudioClip",
        label: "Delete Audio Clip",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "track": index, "clip": number (0 = the first clip)}"#,
        enabled: always_enabled,
        run: run_remove_audio_clip,
        journal: true,
    },
    CommandSpec {
        id: "timeline.removeAudioTrack",
        label: "Delete Audio Track",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "track": index}"#,
        enabled: always_enabled,
        run: run_remove_audio_track,
        journal: true,
    },
    CommandSpec {
        id: "timeline.setStillScale",
        label: "Set Still Clip Scale",
        menu: &[],
        shortcut: None,
        params: r#"{"timeline": id, "clip": index (a still clip), "scale": "scaleAndMatte" | "scaleAndCrop" | "noScale"}"#,
        enabled: always_enabled,
        run: run_set_still_scale,
        journal: true,
    },
];

/// Encore's 読み込み ▸ タイムライン…: each video file becomes an asset and a timeline of its own, named after the
/// file, in the order of the file names (one undo step for all of them).
fn run_import(session: &mut Session, params: &Value) -> CommandResult {
    let paths = req_paths(params)?;
    let mut assets = Vec::with_capacity(paths.len());
    let mut timelines = Vec::with_capacity(paths.len());
    let mut tracks = SourceTracks::default();
    for path in &paths {
        let file = std::path::Path::new(path);
        if !file.is_file() {
            return Err(format!("timeline.import: file does not exist: {path}"));
        }
        let asset = super::asset::add_file(session, file)?;
        let found = session.project.assets.get(&asset);
        let kind = found.map(|asset| asset.kind);
        let timeline = match kind {
            Some(disccraft_project::AssetKind::Video) => {
                let timeline = session
                    .project
                    .add_timeline(asset, None)
                    .map_err(|error| error.to_string())?;
                take_source_streams(session, timeline, &mut tracks);
                timeline
            }
            Some(disccraft_project::AssetKind::Audio | disccraft_project::AssetKind::Image) => {
                sound_or_picture_timeline(session, asset, None, params)?
            }
            _ => {
                return Err(format!(
                    "timeline.import: not a video, sound or picture file: {path}"
                ));
            }
        };
        // As in Encore, the first timeline becomes the disc's first play.
        session.project.adopt_first_play(timeline);
        assets.push(Value::from(asset.0));
        timelines.push(Value::from(timeline.0));
    }
    let mut fields = vec![
        ("assets", Value::Array(assets)),
        ("timelines", Value::Array(timelines)),
    ];
    fields.extend(super::asset::programs(
        paths.iter().map(std::path::Path::new),
    ));
    Ok(tracks.answer(&fields))
}

/// What became of the sound and the subtitles of the videos a command put on a timeline, beside what is plain to see.
#[derive(Default)]
struct SourceTracks {
    /// The kinds that were left out: DiscCraft cannot decode them (M6.962: `Dolby TrueHD`).
    left_out: BTreeSet<String>,
    /// The kinds that go on the disc as they are and are not heard before (M6.1040: `DTS`).
    as_it_is: BTreeSet<String>,
    /// Whether a clip's sound was left out because it cannot be on the track of the clips before (M6.1040: DTS beside
    /// other sound).
    not_joined: bool,
    /// The subtitle tracks that were left out (M6.1041).
    subtitles: Vec<LeftOutSubtitle>,
    /// How many characters of its subtitles are not known (M6.1126).
    unread_characters: usize,
    /// The sound streams (0 = a file's first) past the [`MAX_AUDIO_TRACKS`] a timeline has, which got no track
    /// (M6.1531).
    past_room: BTreeSet<usize>,
}

impl SourceTracks {
    /// A command's answer of `fields`, with these: `soundLeftOut`, `soundAsItIs`, `soundNotJoined`,
    /// `soundStreamsLeftOut`, `subtitlesLeftOut` and `unreadCharacters`, each when there is any.
    fn answer(self, fields: &[(&str, Value)]) -> Value {
        let mut fields = fields.to_vec();
        let named = [
            ("soundLeftOut", self.left_out),
            ("soundAsItIs", self.as_it_is),
        ];
        for (name, kinds) in named.into_iter().filter(|(_, kinds)| !kinds.is_empty()) {
            let kinds: Vec<String> = kinds.into_iter().collect();
            fields.push((name, Value::from(kinds)));
        }
        if self.not_joined {
            fields.push(("soundNotJoined", Value::Bool(true)));
        }
        if !self.past_room.is_empty() {
            let streams: Vec<usize> = self.past_room.into_iter().collect();
            fields.push(("soundStreamsLeftOut", Value::from(streams)));
        }
        if !self.subtitles.is_empty() {
            fields.push(LeftOutSubtitle::field(&self.subtitles));
        }
        fields.extend(unread_characters(self.unread_characters));
        object(&fields)
    }

    /// Takes note of the sound streams of the video file `path` that are not decoded, and gives which of its `streams`
    /// can be on a track.
    fn look_at(&mut self, path: &std::path::Path, streams: usize) -> Vec<usize> {
        let undecoded = disccraft_transcode::undecoded_streams(path);
        self.left_out
            .extend(disccraft_transcode::unlisted_sound(path).map(str::to_owned));
        let usable = |stream: &usize| {
            let Some(kind) = undecoded.get(*stream).and_then(Option::as_ref) else {
                return true;
            };
            let number = u32::try_from(*stream).unwrap_or(u32::MAX);
            let goes_as_it_is = disccraft_dvd::disc_dts(path, number).is_some();
            let kinds = if goes_as_it_is {
                &mut self.as_it_is
            } else {
                &mut self.left_out
            };
            let _ = kinds.insert(kind.clone());
            goes_as_it_is
        };
        (0..streams.max(undecoded.len()))
            .filter(usable)
            .filter(|stream| *stream < streams)
            // (M6.1075: the mono tracks that are one sound are all heard with the first of them.)
            .filter(|stream| !disccraft_transcode::is_heard_with_another(path, *stream))
            // (M6.1433: nor is a recording's sound that comes in after its pictures, where its programme moved its streams.)
            .filter(|stream| !disccraft_transcode::starts_after_the_pictures(path, *stream))
            // (M6.1456: nor the sound that moved to another PID on the way, which is heard on the track of the one before.)
            .filter(|stream| !disccraft_transcode::is_heard_in_another(path, *stream))
            .collect()
    }
}

/// The "paths" parameter: one or more file paths, in the order of their file names (as Encore takes the files of
/// one import).
pub(crate) fn req_paths(params: &Value) -> Result<Vec<String>, String> {
    let paths: Vec<String> = params
        .get("paths")
        .and_then(Value::as_array)
        .ok_or_else(|| "parameter \"paths\" must be a list of file paths".to_string())?
        .iter()
        .map(|path| {
            path.as_str()
                .map(str::to_owned)
                .ok_or_else(|| "parameter \"paths\" must be a list of file paths".to_string())
        })
        .collect::<Result<_, _>>()?;
    if paths.is_empty() {
        return Err("parameter \"paths\" is empty".to_string());
    }
    let mut paths = paths;
    paths.sort_by_key(|path| {
        std::path::Path::new(path)
            .file_name()
            .map(|name| name.to_string_lossy().to_lowercase())
            .unwrap_or_default()
    });
    Ok(paths)
}

fn run_create(session: &mut Session, params: &Value) -> CommandResult {
    let name = opt_str(params, "name")?;
    // M6.579: without an asset, an empty timeline (Encore's New Timeline with nothing selected).
    if params.get("asset").is_none_or(Value::is_null) {
        let id = session
            .project
            .add_empty_timeline(name)
            .map_err(|error| error.to_string())?;
        session.project.adopt_first_play(id);
        return Ok(object(&[("timeline", Value::from(id.0))]));
    }
    let asset = AssetId(req_u64(params, "asset")?);
    // M6.1387: a sound or a picture makes the timeline Import ▸ Timeline… makes of its file (the sound was taken for the
    // timeline's video, which could not be read, and the picture made a still clip of ten hours).
    let kind = session.project.assets.get(&asset).map(|found| found.kind);
    if matches!(
        kind,
        Some(disccraft_project::AssetKind::Audio | disccraft_project::AssetKind::Image)
    ) {
        let id = sound_or_picture_timeline(session, asset, name, params)?;
        session.project.adopt_first_play(id);
        return Ok(object(&[("timeline", Value::from(id.0))]));
    }
    let id = session
        .project
        .add_timeline(asset, name)
        .map_err(|error| error.to_string())?;
    let mut tracks = SourceTracks::default();
    take_source_streams(session, id, &mut tracks);
    take_first_chapter_poster(session, id);
    // The chapters its file carries become its chapter points (Encore: the chapter markers embedded in a file).
    let _ = source_chapters(session, id);
    // As in Encore, the first timeline becomes the disc's first play.
    session.project.adopt_first_play(id);

    Ok(tracks.answer(&[("timeline", Value::from(id.0))]))
}

/// The timeline of a sound or a picture `asset`, named `name` or the asset's name (`timeline.import` of its file, and
/// `timeline.create` of it). M6.1335: as in Encore, a sound makes a timeline with no video and the sound on its first
/// audio track (in the disc's language), which plays black. M6.1336: a picture makes one with one still clip of the
/// Still Duration (`stillSeconds` of `params`, six seconds unless asked).
fn sound_or_picture_timeline(
    session: &mut Session,
    asset: AssetId,
    name: Option<String>,
    params: &Value,
) -> Result<TimelineId, String> {
    let found = session.project.assets.get(&asset);
    let picture = found.is_some_and(|found| found.kind == disccraft_project::AssetKind::Image);
    // M6.1444: the asset's name, numbered as Encore numbers it (encore-behavior.md 7: "a9 2" for a second one).
    let name = name.or_else(|| found.map(|found| session.project.timeline_name(&found.name)));
    let frames = if picture {
        Some(still_frames_param(&session.project, params)?)
    } else {
        None
    };
    let timeline = session
        .project
        .add_empty_timeline(name)
        .map_err(|error| error.to_string())?;
    match frames {
        Some(frames) => {
            session
                .project
                .append_still_clip(timeline, asset, Tick::ZERO, frames)
                .map_err(|error| error.to_string())?;
            take_first_chapter_poster(session, timeline);
        }
        None => {
            if let Some(found) = session.project.timeline_mut(timeline) {
                found.audio.push(AudioTrack::of(asset));
            }
        }
    }
    Ok(timeline)
}

/// A new timeline's first chapter gets the poster frame Encore gives it: where a video that starts black first shows
/// something, at a half second (Encore CS6, 2026-11-23: a Blu-ray's clips that fade in got 1;15 or 2;00, the others none),
/// at the nearest frame. Nothing changes when the file cannot be read or does not start black.
fn take_first_chapter_poster(session: &mut Session, timeline: TimelineId) {
    let rate = session.project.settings.frame_rate();
    let video = session
        .project
        .timelines
        .get(&timeline)
        .and_then(|timeline| session.project.assets.get(&timeline.video))
        .filter(|asset| asset.kind == AssetKind::Video)
        .map(|asset| asset.media_file().into_owned());
    let poster = video
        .and_then(|path| disccraft_transcode::FrameReader::open(&path).ok())
        .and_then(|reader| reader.first_chapter_poster().ok().flatten());
    let Some(seconds) = poster else {
        return;
    };
    let frame = (seconds * rate.as_f64()).round();
    if !frame.is_finite() {
        return;
    }
    // `as` saturates.
    let tick = rate.tick_of(frame as i64);
    if let Some(first) = session
        .project
        .timelines
        .get_mut(&timeline)
        .and_then(|timeline| timeline.chapters.first_mut())
    {
        first.poster = Some(tick);
    }
}

/// A new timeline takes from its video what Encore's timelines do: the aspect (16:9 for a wide picture, 4:3
/// otherwise), and the file's sound as its own track, Audio 1 (Encore lays a video's picture and sound out as
/// separate tracks, so more audio and subtitle tracks go beside them). Nothing changes when the file cannot be read
/// (an offline asset): the timeline follows the disc's aspect and plays the video's sound, if any. M6.962: a sound
/// stream DiscCraft cannot decode (Dolby TrueHD) gets no track, M6.1040: but DTS, which goes on the disc as it is, does;
/// which there were goes into `tracks`, with the subtitle tracks left out (M6.1041).
fn take_source_streams(session: &mut Session, timeline: TimelineId, tracks: &mut SourceTracks) {
    let video = session
        .project
        .timelines
        .get(&timeline)
        .map(|timeline| timeline.video);
    let video_asset = video
        .and_then(|video| session.project.assets.get(&video))
        .filter(|asset| asset.kind == AssetKind::Video);
    let video_path = video_asset.map(|asset| asset.media_file().into_owned());
    // (M6.1456: one whose sound may have moved to another PID on the way is not made into tracks until that is known: the
    // window's edit is made again then.)
    if let Some(path) = video_path.as_deref()
        && video_asset.is_some_and(|asset| asset.moved_unknown)
        && disccraft_transcode::puts_off()
    {
        disccraft_transcode::note_unread(path);
        return;
    }
    let probe = video_path
        .as_deref()
        .and_then(|path| disccraft_transcode::probe_video(path).ok());
    if let (Some(probe), Some(video), Some(timeline)) =
        (probe, video, session.project.timelines.get_mut(&timeline))
    {
        timeline.widescreen = Some(probe.wide);
        if probe.has_audio && timeline.audio.is_empty() {
            // Each sound stream of the file a track of its own (M6.418: an MKV's languages, a camcorder's second
            // stereo pair), as many as a disc takes.
            let streams = video_path
                .as_deref()
                .map_or(1, disccraft_transcode::audio_stream_count)
                .max(1);
            let usable = video_path
                .as_deref()
                .map_or_else(|| vec![0], |path| tracks.look_at(path, streams));
            // M6.421: each track in the language the file names for its stream (else the disc's own).
            let languages = video_path
                .as_deref()
                .map(stream_languages)
                .unwrap_or_default();
            let mut usable = usable.into_iter();
            for stream in usable.by_ref().take(MAX_AUDIO_TRACKS) {
                timeline.audio.push(disccraft_project::AudioTrack {
                    more: Vec::new(),
                    asset: video,
                    stream: u32::try_from(stream).unwrap_or(0),
                    language: languages.get(stream).cloned().flatten().unwrap_or_default(),
                    start: 0,
                    trim_start: 0,
                    trim_end: None,
                    end_gap: 0,
                });
            }
            // M6.1531: the rest are told.
            tracks.past_room.extend(usable);
        }
    }
    if let Some(path) = video_path.as_deref() {
        let empty = session
            .project
            .timelines
            .get(&timeline)
            .is_some_and(|timeline| timeline.subtitles.is_empty());
        if empty {
            add_embedded_subtitles(session, timeline, path, tracks);
        }
        // (A video without any sound that is listed was not looked at above.)
        let _ = tracks.look_at(path, 0);
    }
}

pub(crate) use disccraft_project::MAX_SUBTITLE_TRACKS;

/// M6.422: the subtitle tracks inside the video file `path` (an MKV's, M6.542: an MP4 / MOV's text tracks), each
/// taken out as a subtitle file (`.srt`, `.sup` — M6.541: a DVD draws PGS in its four colours — or, M6.542, a
/// VobSub `.idx` + `.sub`, which a Blu-ray makes PGS, M6.546; M6.1125 to M6.1127: a television recording's) and laid out as a subtitle track of `timeline` in the language the file
/// names for it (English on every track counts as the file saying nothing, as for the sound streams), up to
/// [`MAX_SUBTITLE_TRACKS`] in all. The file is the timeline's one clip, all of it (`source_subtitles` adds those of
/// clips that were edited). A track that cannot be taken out and those past the limit are left out: `tracks` has them (M6.1041).
fn add_embedded_subtitles(
    session: &mut Session,
    timeline: TimelineId,
    path: &std::path::Path,
    tracks: &mut SourceTracks,
) {
    let left_out = &mut tracks.subtitles;
    left_out.extend(LeftOutSubtitle::of_file(path));
    let room = session
        .project
        .timelines
        .get(&timeline)
        .map_or(0, |timeline| {
            MAX_SUBTITLE_TRACKS.saturating_sub(timeline.subtitles.len())
        });
    // M6.546: a Blu-ray takes VobSub too (each subpicture made PGS).
    // M6.1374: a Blu-ray's clip's in the languages of the disc's clip information.
    let embedded = super::source_subtitles::embedded_subtitles(path);
    let english = |code: &str| disccraft_bdmv::iso639_1(code) == Some("en");
    let all_english = embedded
        .iter()
        .filter_map(|subtitle| subtitle.language.as_deref())
        .all(english);
    let folder = session.subtitle_folder();
    let mut placed = 0;
    for subtitle in embedded {
        // (One that has nothing takes none of the room.)
        if placed >= room {
            left_out.push(LeftOutSubtitle::new(&subtitle, Why::Full));
            continue;
        }
        let unread = &mut tracks.unread_characters;
        let taken =
            disccraft_transcode::extract_counting_unknown(path, subtitle.stream, &folder, unread);
        let Ok(file) = taken else {
            left_out.push(LeftOutSubtitle::new(&subtitle, Why::Nothing));
            continue;
        };
        session.made_file(&file);
        let Ok(asset) = session.project.add_asset(&file) else {
            left_out.push(LeftOutSubtitle::new(&subtitle, Why::Nothing));
            continue;
        };
        let language = subtitle
            .language
            .as_deref()
            .filter(|code| !(all_english && english(code)))
            .and_then(disccraft_bdmv::iso639_1)
            .unwrap_or_default()
            .to_owned();
        if let Some(timeline) = session.project.timelines.get_mut(&timeline) {
            placed += 1;
            timeline.subtitles.push(SubtitleTrack {
                stream: 0,
                asset,
                language,
                group: 0,
                spans: Vec::new(),
            });
        }
    }
}

/// The languages (ISO 639-1, as a track holds them) the media file at `path` names for its sound streams, in their
/// order (M6.421); `None` for a stream it names none for, or names one the disc formats do not know.
pub(crate) fn stream_languages(path: &std::path::Path) -> Vec<Option<String>> {
    disccraft_transcode::audio_stream_languages(path)
        .into_iter()
        .map(|code| {
            code.as_deref()
                .and_then(disccraft_bdmv::iso639_1)
                .map(str::to_owned)
        })
        .collect()
}

fn run_add_chapter(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let time = timeline_time(session, params, timeline)?;
    let time = time_on_timeline(session, timeline, time)?;
    // M6.1757: the window's Add Chapter Point keeps it from the others, as Encore CS6's (docs/encore-behavior.md 9.163;
    // M6.1777: 9.164, in a timeline of each rate).
    let apart = crate::params::opt_bool(params, "apart")?.unwrap_or(false);
    let pick = if apart {
        GopPick::Apart
    } else {
        GopPick::AtOrBefore
    };
    let asked = time;
    let mut files = ChapterFiles::default();
    let mut time = gop_chapter_time(session, (timeline, &mut files), asked, None, pick)?;
    // M6.1763: put after another chapter (or before one), into another clip maybe: on a GOP of that one, when it has them.
    if apart && time != asked {
        time = gop_chapter_time(session, (timeline, &mut files), time, None, pick)?;
    }
    // (Not past the end, where one put after another would go.)
    if apart && time != asked && time_on_timeline(session, timeline, time).ok() != Some(time) {
        return Err(CHAPTER_TOO_NEAR.to_string());
    }
    let name = opt_str(params, "name")?;

    let index = session
        .project
        .add_chapter(timeline, time, name)
        .map_err(|error| error.to_string())?;

    let chapter = u64::try_from(index).map_err(|_| "chapter index is too large".to_string())?;
    let timecode = timecode_of(&session.project, timeline, time);

    let mut result = object(&[
        ("chapter", Value::from(chapter)),
        ("time", Value::from(time.0)),
        ("timecode", Value::String(timecode)),
    ]);
    add_plays_from(session, timeline, time, &mut result);
    Ok(result)
}

/// M6.992: adds to `result`, that of a command that put a chapter at `time`, where a player starts it when that is earlier
/// (`"playsFrom"`, a timecode, and `"framesEarly"`): in a clip that goes on an HD Blu-ray as it is, at the I picture before
/// it. (A chapter in video that is converted has its own.)
fn add_plays_from(session: &mut Session, timeline: TimelineId, time: Tick, result: &mut Value) {
    let Some((from, early)) = plays_from(session, timeline, time) else {
        return;
    };
    let timecode = timecode_of(&session.project, timeline, from);
    if let Some(result) = result.as_object_mut() {
        let _ = result.insert("timecode".to_owned(), {
            Value::String(timecode_of(&session.project, timeline, time))
        });
        let _ = result.insert("playsFrom".to_owned(), Value::String(timecode));
        let _ = result.insert("framesEarly".to_owned(), Value::from(early));
    }
}

/// [`add_plays_from`]'s place on the timeline, and how many frames before `time` it is.
fn plays_from(session: &mut Session, timeline: TimelineId, time: Tick) -> Option<(Tick, i64)> {
    let spans = clip_spans(session, timeline).ok()?;
    let (clip, (asset, start, _)) = spans
        .into_iter()
        .enumerate()
        .rfind(|(_, (_, start, _))| *start <= time)?;
    let project = &session.project;
    let found = project.assets.get(&asset)?;
    let path = found.media_file().into_owned();
    // (M6.1321: and video an SD Blu-ray keeps HD.)
    if !disccraft_dvd::encodes_asset(project, asset)
        || !disccraft_dvd::asset_goes_as_is(project, asset)
    {
        return None;
    }
    let cuts =
        disccraft_dvd::bd_cut_points(project, &path, &disccraft_dvd::cut_index_dir()).ok()??;
    let rate = project.settings.frame_rate();
    let into = rate.frame_at(time).checked_sub(rate.frame_at(start))?;
    // (The clip itself starts on a picture of its own.)
    let first = i64::from(project.timeline(timeline)?.video_trim(clip).start);
    let frame = first.checked_add(into)?;
    let from = cuts.plays_from(frame)?.max(first);
    let early = frame.checked_sub(from).filter(|early| *early > 0)?;
    let at = rate.frame_at(time).checked_sub(early)?;
    Some((rate.tick_of(at), early))
}

/// M6.1403: the frame rate the timecodes of timeline `id` count, as Encore's timeline shows them: M6.1415, the rate its
/// first video clip is converted to (23.976 for film on an NTSC DVD; a Blu-ray's HD title in its own format: 23.976
/// non-drop for 1080p23.976), else the disc's. Its positions stay on the standard's frames; only the words of a time are
/// its rate's (they said 29.97 drop-frame on every timeline).
pub(crate) fn timecode_rate(project: &disccraft_project::Project, id: TimelineId) -> FrameRate {
    // (M6.1406: the window counts the same, `disccraft_dvd::timeline_timecode_rate`.)
    disccraft_build::timecode_rate_of(project, id)
}

/// M6.1403: `t` on timeline `id` as a timecode of its own rate ([`timecode_rate`]).
pub(crate) fn timecode_of(project: &disccraft_project::Project, id: TimelineId, t: Tick) -> String {
    disccraft_project::format_time_at(t, timecode_rate(project, id))
}

/// M6.1403: the `"timecode"` (at timeline `id`'s own rate, [`timecode_rate`]) or `"time"` of `params`. M6.1422: an edit the
/// window puts off (`disccraft_transcode::PutOff`) while whether the timeline's first clip is film is still being found goes
/// no further: it is put off at once (the engine takes it back as [`crate::STILL_READING`]), rather than made at a rate not
/// known yet and thrown away.
fn timeline_time(session: &Session, params: &Value, id: TimelineId) -> Result<Tick, String> {
    let asked = disccraft_transcode::asked_unread();
    let rate = timecode_rate(&session.project, id);
    if disccraft_transcode::asked_unread() != asked {
        return Err(crate::STILL_READING.to_owned());
    }
    crate::params::time_param_at(params, rate)
}

/// `time` on the frame nearest it, inside `timeline` (M6.862): its very end is its last frame, where a marker dragged all
/// the way goes; a time past that is refused. Any time is taken while there is no video or its length cannot be read.
pub(super) fn time_on_timeline(
    session: &mut Session,
    timeline: TimelineId,
    time: Tick,
) -> Result<Tick, String> {
    if time < Tick::ZERO {
        return Err("a time on the timeline must not be negative".to_string());
    }
    let rate = session.project.settings.frame_rate();
    let frame = rate.frame_at(rate.snap_nearest(time));
    let video = clip_spans(session, timeline)
        .ok()
        .and_then(|spans| spans.last().copied())
        .map(|(_, start, length)| Tick(start.0.saturating_add(length.0)));
    // M6.1605: and the black kept after the last clip (in Encore CS6, the part of the clip its file no longer fills).
    let video = with_kept_black(&session.project, timeline, video);
    // M6.1335: a sound-only timeline is as long as its sound; M6.1344: so is one whose sound goes on past its video;
    // M6.1348: or its subtitles. (Not after a chapter left past them: nothing is put there, as in Encore CS6.)
    let sound = content_length(&session.project, timeline);
    let last = match (video, sound) {
        (Some(video), Some(sound)) => Some(video.max(sound)),
        (video, sound) => video.or(sound),
    };
    let Some(last) = last else {
        return Ok(rate.tick_of(frame));
    };
    let end = rate.frame_at(last);
    if frame > end {
        let project = &session.project;
        return Err(format!(
            "{} is past the end of the timeline ({})",
            timecode_of(project, timeline, time),
            timecode_of(project, timeline, rate.tick_of(end))
        ));
    }
    Ok(rate.tick_of(frame.min(end.saturating_sub(1))))
}

/// M6.1605: the end `video` of the clips of `timeline` (`None`: it has none, or their length cannot be read) after the black
/// it keeps after its last clip ([`disccraft_project::Timeline::end_gap`]): on a timeline of sound alone, from its start.
pub(crate) fn with_kept_black(
    project: &disccraft_project::Project,
    timeline: TimelineId,
    video: Option<Tick>,
) -> Option<Tick> {
    let kept = project.timeline(timeline).map_or(0, |found| found.end_gap);
    if kept == 0 {
        return video;
    }
    let black = project.settings.frame_rate().tick_of(i64::from(kept));
    let empty = project
        .timeline(timeline)
        .is_some_and(disccraft_project::Timeline::is_empty);
    match video {
        Some(end) => Some(Tick(end.0.saturating_add(black.0))),
        None if empty => Some(black),
        None => None,
    }
}

/// M6.1335: how long `timeline` plays its sound: every frame of its longest audio track
/// ([`disccraft_dvd::sound_end_frame`]). A sound-only timeline plays black that long; M6.1344: one whose sound goes on
/// past its video plays black after it up to there, as in Encore CS6; M6.1348: and its subtitles, as long as they go on
/// ([`disccraft_dvd::content_end_frame`]). `None` without sound or subtitles, or when the length of none can be read.
pub(crate) fn content_length(
    project: &disccraft_project::Project,
    timeline: TimelineId,
) -> Option<Tick> {
    let found = project.timeline(timeline)?;
    let frames = disccraft_dvd::content_end_frame(project, found)?;
    Some(project.settings.frame_rate().tick_of(i64::from(frames)))
}

/// M6.1348: how long `timeline`, whose video ends at `video`, plays on the disc: past its video to the end of its sound and
/// its subtitles, and to 12 frames after a chapter an edit left past those ([`disccraft_dvd::title_end_frame`]: Encore CS6
/// keeps such a chapter and makes the title go on in black to it).
pub(crate) fn title_length(
    project: &disccraft_project::Project,
    timeline: TimelineId,
    video: Tick,
) -> Tick {
    let rate = project.settings.frame_rate();
    let frames = u32::try_from(rate.frame_at(rate.snap_nearest(video)).max(0)).unwrap_or(u32::MAX);
    project.timeline(timeline).map_or(video, |found| {
        let end = disccraft_dvd::title_end_frame(project, found, frames);
        Tick(video.0.max(rate.tick_of(i64::from(end)).0))
    })
}

/// M6.1344: after an edit of `timeline` (M6.1606: any that may have made it shorter): the layer break that the edit left
/// past its end goes, as one on the end of a clip trimmed off does. (M6.1348: the chapters left there stay, as in Encore
/// CS6, and the title goes on to them: [`title_length`].) M6.1601: so does a chapter's poster frame left there (one typed
/// into Properties in the black after the video), as one on a picture trimmed off does (M6.862): the chapter shows its own
/// frame. It stayed past the end. Nothing goes while the length of a clip cannot be read.
pub(crate) fn drop_past_the_end(session: &mut Session, timeline: TimelineId) {
    let Ok(spans) = clip_spans(session, timeline) else {
        return;
    };
    let video = spans.last().map_or(Tick::ZERO, |(_, start, length)| {
        Tick(start.0.saturating_add(length.0))
    });
    let end = title_length(&session.project, timeline, video);
    let rate = session.project.settings.frame_rate();
    let frames = rate.frame_at(rate.snap_nearest(end)).max(1);
    let past = |time: Tick| rate.frame_at(rate.snap_nearest(time)) >= frames;
    if let Some(found) = session.project.timeline_mut(timeline) {
        for chapter in &mut found.chapters {
            if chapter.poster.is_some_and(past) {
                chapter.poster = None;
            }
        }
    }
    let settings = &mut session.project.settings;
    if settings
        .layer_break
        .is_some_and(|point| point.timeline == timeline && past(point.time))
    {
        settings.layer_break = None;
    }
}

/// M6.1603: how long the clips of the file of an asset are before another file is put in its place
/// ([`lengths_before`]), for [`keep_in_place`].
pub(crate) struct ClipLengths {
    /// Its video clips: their timeline and number, the frame they start at (`None`: not known) and the frames of the file.
    videos: Vec<(TimelineId, usize, Option<i64>, i64)>,
    /// Its audio clips: their timeline, track and number ([`AudioTrack::clips`]), the frames of the file's sound, and
    /// (M6.1619) the frame of the timeline the clip ended at with the black it kept after its sound (`None`: not known),
    /// [`disccraft_dvd::audio_clip_end_frame`].
    sounds: Vec<(TimelineId, usize, usize, i64, Option<i64>)>,
}

/// M6.1603: what a shorter file did to the clips of a timeline ([`KeptInPlace::shorter`]).
#[derive(Default)]
pub(crate) struct Shorter {
    pub(crate) videos: usize,
    pub(crate) sounds: usize,
    pub(crate) chapters: usize,
    pub(crate) empty: usize,
}

/// What [`keep_in_place`] found, by timeline.
#[derive(Default)]
pub(crate) struct KeptInPlace {
    /// The timelines whose clips of the file play less of it now: how many of their video clips and their sound clips, how
    /// many chapters are on the part the video clips no longer play, and how many of those have nothing left to play.
    pub(crate) shorter: std::collections::BTreeMap<TimelineId, Shorter>,
    /// The timelines whose clips keep their length in a longer file, which they do not play to its end: how many of their
    /// video clips and their sound clips.
    pub(crate) unused: std::collections::BTreeMap<TimelineId, (usize, usize)>,
}

/// M6.1603: the lengths of the clips of `asset`'s file, before another is put in its place. A clip whose file cannot be read
/// (one that is missing, being found again) is left out: nothing is known of how long it was.
pub(crate) fn lengths_before(session: &mut Session, asset: AssetId) -> ClipLengths {
    let mut lengths = ClipLengths {
        videos: Vec::new(),
        sounds: Vec::new(),
    };
    let Some(found) = session.project.assets.get(&asset) else {
        return lengths;
    };
    if !matches!(found.kind, AssetKind::Video | AssetKind::Audio)
        || disccraft_dvd::is_still(&session.project, asset)
    {
        return lengths;
    }
    let path = found.media_file().into_owned();
    let ids: Vec<TimelineId> = session.project.timelines.keys().copied().collect();
    for id in ids {
        let Some(timeline) = session.project.timeline(id) else {
            continue;
        };
        let clips: Vec<usize> = (timeline.videos().iter().enumerate())
            .filter(|(_, video)| **video == asset)
            .map(|(clip, _)| clip)
            .collect();
        let sounds: Vec<(usize, usize)> = (timeline.audio.iter().enumerate())
            .flat_map(|(track, found)| {
                let clips = found.clips().into_iter();
                clips
                    .filter(|(_, clip)| clip.asset == asset)
                    .map(move |(number, _)| (track, number))
            })
            .collect();
        // (M6.1613: where its clips play, read once for their starts.)
        let starts = if clips.is_empty() {
            None
        } else {
            clip_spans(session, id).ok()
        };
        if !clips.is_empty() {
            let file = frames_of(&mut session.gops, &session.project, asset, &path);
            let rate = session.project.settings.frame_rate();
            for clip in clips {
                let start = (starts.as_ref())
                    .and_then(|spans| spans.get(clip))
                    .map(|(_, start, _)| rate.frame_at(*start));
                if let Ok(file) = file {
                    lengths.videos.push((id, clip, start, file));
                }
            }
        }
        if let Some(file) = audio_file_frames(session, asset) {
            let project = &session.project;
            let ended = |track: usize, number: usize| {
                let found = project.timeline(id)?.audio.get(track)?.clip(number)?;
                disccraft_dvd::audio_clip_end_frame(project, &found).map(i64::from)
            };
            let sounds: Vec<_> = sounds
                .into_iter()
                .map(|(track, number)| (id, track, number, file, ended(track, number)))
                .collect();
            lengths.sounds.extend(sounds);
        }
    }
    lengths
}

/// M6.1603: after another file is put in the place of `asset`'s, what was on its timelines stays where it was, as Encore
/// CS6's Replace Asset leaves it (docs/encore-behavior.md 9.142): a clip keeps its in point, its out point and its place.
/// Of a shorter file, a video clip plays what there is and the empty track in front of the next clip is as much longer
/// (black and silence there); the clips after it, their sound, the chapters, the subtitles and the other tracks do not move.
/// Of a longer file, a clip that played to the end of its file ends where that was. A sound's clips likewise: of a shorter
/// file, silence to where they ended; of a longer one, they end there. The same length changes nothing. Before, the clips
/// after a video clip moved up or back by the difference while their sound stayed, so that it was heard early or late, and
/// a clip of a longer sound ran into the one after it on its track. (A clip that has nothing of it left to play: the check
/// says so.) M6.1608: such a clip, and a sound left so, plays again of a longer file in the room it left, up to the next
/// clip. M6.1605: the last video clip of a timeline, which nothing follows, keeps its length too, as black after it
/// ([`disccraft_project::Timeline::end_gap`]), which it takes back of a longer file; a sound keeps its out point past the
/// end of a shorter file; and a title keeps the length it had. `before`: [`lengths_before`].
pub(crate) fn keep_in_place(
    session: &mut Session,
    asset: AssetId,
    before: &ClipLengths,
) -> KeptInPlace {
    let mut kept = KeptInPlace::default();
    let Some(path) =
        (session.project.assets.get(&asset)).map(|found| found.media_file().into_owned())
    else {
        return kept;
    };
    let rate = session.project.settings.frame_rate();
    let new_frames = if before.videos.is_empty() {
        None
    } else {
        frames_of(&mut session.gops, &session.project, asset, &path).ok()
    };
    for &(id, clip, start, old) in &before.videos {
        let Some(new) = new_frames.filter(|new| *new != old) else {
            continue;
        };
        let Some(timeline) = session.project.timeline(id) else {
            continue;
        };
        let last = clip >= timeline.more_video.len();
        let trim = timeline.video_trim(clip);
        let (from, to) = (i64::from(trim.start), trim.end.map(i64::from));
        let old_end = to.map_or(old, |end| end.min(old));
        let played = old_end.saturating_sub(from);
        // M6.1605: of a longer file, the last clip takes back the black kept after it, as far as the file goes (as in
        // Encore CS6, it plays its out point again when the file is as long as before).
        if last
            && new > old
            && let Some(back) = into_kept_black(timeline, trim, (old, new))
        {
            take_back_kept_black(session, (id, clip), back, &mut kept);
            continue;
        }
        if played <= 0 {
            // M6.1608: a clip a shorter file left with nothing to play (its in point past that file's end) plays again of a
            // longer one in the empty track it left in front of the next clip, and no further: the clips after it stay where
            // they are. (Before, they moved back by what it played again, and the empty track stayed in front of them.)
            if new > old && !last {
                play_again(session, (id, clip), new, &mut kept);
            }
            continue;
        }
        if new > old {
            // It ends where it did (M6.1603: its out point, which it did not have when it played to the end of its file).
            if to.is_none_or(|end| end > old) {
                let end = u32::try_from(old_end).unwrap_or(u32::MAX);
                let trim = ClipTrim {
                    start: trim.start,
                    end: Some(end),
                };
                if session
                    .project
                    .trim_timeline_video(id, clip, trim, None)
                    .is_ok()
                {
                    kept.unused.entry(id).or_default().0 += 1;
                }
            }
            continue;
        }
        let new_end = to.map_or(new, |end| end.min(new));
        let left = new_end.saturating_sub(from).max(0);
        let lost = played.saturating_sub(left);
        if lost <= 0 {
            continue;
        }
        let shorter = kept.shorter.entry(id).or_default();
        shorter.videos += 1;
        if let Some(start) = start {
            let (gone, end) = (start.saturating_add(left), start.saturating_add(played));
            shorter.chapters += timeline
                .chapters
                .iter()
                .filter(|chapter| (gone..end).contains(&rate.frame_at(chapter.time)))
                .count();
        }
        if left == 0 {
            // (Nothing of it left: the check names it, and the clips after it stay where they are all the same.)
            shorter.empty += 1;
        }
        if last {
            // M6.1605: the title keeps the black after it (an out point past the new end is its end, as below).
            keep_black_after(session, (id, clip), (trim, new), lost);
            continue;
        }
        // An out point past the end of the file is its end: the empty track in front of the next clip takes the rest.
        if to.is_some_and(|end| end > new) {
            let trim = ClipTrim {
                start: trim.start,
                end: None,
            };
            let _ = session.project.trim_timeline_video(id, clip, trim, None);
        }
        add_gap(session, id, clip.saturating_add(1), lost);
    }
    let new_sound = if before.sounds.is_empty() {
        None
    } else {
        audio_file_frames(session, asset)
    };
    for &(id, track, number, old, ended) in &before.sounds {
        let Some(new) = new_sound.filter(|new| *new != old) else {
            continue;
        };
        let Some(clip) = (session.project.timeline(id))
            .and_then(|found| found.audio.get(track))
            .and_then(|sounds| sounds.clip(number))
        else {
            continue;
        };
        // M6.1619: of a shorter file, and of a longer one into the black it keeps, a clip keeps where it ended, as in
        // Encore CS6, with black after its sound to there (its own, which goes with it).
        if let Some(ended) = ended
            && (new < old || clip.end_gap > 0)
        {
            keep_sound_in_place(session, (id, track, number), (old, new, ended), &mut kept);
            continue;
        }
        // M6.1608: likewise a sound a shorter file left with nothing to play (before, it ran into the next clip).
        if new > old && sound_again(session, (id, track, number), (old, new), &mut kept) {
            continue;
        }
        let Some(sounds) =
            (session.project.timeline_mut(id)).and_then(|found| found.audio.get_mut(track))
        else {
            continue;
        };
        let (from, to) = (i64::from(clip.trim_start), clip.trim_end.map(i64::from));
        let old_end = to.map_or(old, |end| end.min(old));
        if new < old || old_end <= from {
            continue;
        }
        match to {
            // It ends where it did.
            None => {
                let ends = disccraft_project::AudioClip {
                    trim_end: Some(u32::try_from(old_end).unwrap_or(u32::MAX)),
                    ..clip
                };
                if sounds.set_clip(number, ends) {
                    kept.unused.entry(id).or_default().1 += 1;
                }
            }
            // M6.1605: one that kept its out point past the end of its file (a shorter file was put in its place
            // before, or the file was saved shorter) plays to it again, as far as the file goes and up to the next clip
            // on its track.
            Some(end) if end > old => {
                sound_to_its_end(session, (id, track, number), (end, new), &mut kept);
            }
            Some(_) => {}
        }
    }
    kept
}

/// M6.1619: audio clip `number` of `track` of `timeline`, whose file of `old` frames another of `new` replaced, keeps where
/// it ended on the timeline (`ended`, with the black it kept: [`disccraft_dvd::audio_clip_end_frame`]), as Encore CS6's
/// keeps its out point (docs/encore-behavior.md 9.146): of a shorter file it plays what there is (its out point stays, past
/// the end of the file: it ends there, M6.1368), and the black it keeps after its sound
/// ([`disccraft_project::AudioClip::end_gap`]) lasts to where it ended, so that the title keeps its length; of a longer
/// one it plays into that black again, to where it ended at most (an out point there, when the file goes on past it).
/// The file it had gives back the clip as it was. (M6.1605 kept the black after the timeline's last video clip, and an out
/// point past the end of the file as the mark of where the sound had ended.)
fn keep_sound_in_place(
    session: &mut Session,
    (timeline, track, number): (TimelineId, usize, usize),
    (old, new, ended): (i64, i64, i64),
    kept: &mut KeptInPlace,
) {
    let Some(clip) = (session.project.timeline(timeline))
        .and_then(|found| found.audio.get(track))
        .and_then(|sounds| sounds.clip(number))
    else {
        return;
    };
    let (from, to) = (i64::from(clip.trim_start), clip.trim_end.map(i64::from));
    let mut now = disccraft_project::AudioClip { end_gap: 0, ..clip };
    if new < old {
        // (It plays less: counted as before.)
        let old_end = to.map_or(old, |end| end.min(old));
        if old_end > from && to.map_or(new, |end| end.min(new)) < old_end {
            kept.shorter.entry(timeline).or_default().sounds += 1;
        }
    } else {
        // Where in the file it ended, and where the new file's whole frames go to with its out point: past there, it
        // ends there (and does not play the file to its end).
        let until = from.saturating_add(ended.saturating_sub(i64::from(clip.start)));
        let whole = audio_file_length(session, clip.asset)
            // `as` saturates; a clip's length is far inside the range.
            .map_or(new, |frames| (frames + 0.001).floor() as i64);
        if to.map_or(whole, |end| end.min(whole)) > until {
            let end = until.max(from.saturating_add(1));
            now.trim_end = Some(u32::try_from(end).unwrap_or(u32::MAX));
            kept.unused.entry(timeline).or_default().1 += 1;
        }
    }
    // The black after its sound, to where it ended.
    let heard =
        disccraft_dvd::audio_clip_end_frame(&session.project, &now).map_or(ended, i64::from);
    now.end_gap = u32::try_from(ended.saturating_sub(heard).max(0)).unwrap_or(u32::MAX);
    if let Some(sounds) =
        (session.project.timeline_mut(timeline)).and_then(|found| found.audio.get_mut(track))
    {
        let _ = sounds.set_clip(number, now);
    }
}

/// M6.1605: the last clip `clip` of `timeline`, of a longer file, takes back the black kept after it: its trim, the black
/// left and whether it does not play the file to its end, as [`into_kept_black`] found them.
fn take_back_kept_black(
    session: &mut Session,
    (timeline, clip): (TimelineId, usize),
    (grown, black, unused): (ClipTrim, u32, bool),
    kept: &mut KeptInPlace,
) {
    let _ = session
        .project
        .trim_timeline_video(timeline, clip, grown, None);
    if let Some(found) = session.project.timeline_mut(timeline) {
        found.end_gap = black;
    }
    if unused {
        kept.unused.entry(timeline).or_default().0 += 1;
    }
}

/// M6.1608: video clip `clip` of `timeline`, which a shorter file left with nothing to play (its in point past that
/// file's end; not the last clip), of a file of `new` frames: it plays again in the empty track it left in front of the
/// next clip, and no further (its out point, then, where that clip starts: of a longer file it does not play to its end).
fn play_again(
    session: &mut Session,
    (timeline, clip): (TimelineId, usize),
    new: i64,
    kept: &mut KeptInPlace,
) {
    let Some(found) = session.project.timeline(timeline) else {
        return;
    };
    let trim = found.video_trim(clip);
    let from = i64::from(trim.start);
    let left = (trim.end.map_or(new, |end| i64::from(end).min(new))).saturating_sub(from);
    let room = left.min(i64::from(found.video_gap(clip.saturating_add(1))));
    if room <= 0 {
        return;
    }
    if room < left {
        let end = u32::try_from(from.saturating_add(room)).unwrap_or(u32::MAX);
        let trim = ClipTrim {
            start: trim.start,
            end: Some(end),
        };
        if session
            .project
            .trim_timeline_video(timeline, clip, trim, None)
            .is_ok()
        {
            kept.unused.entry(timeline).or_default().0 += 1;
        }
    }
    add_gap(
        session,
        timeline,
        clip.saturating_add(1),
        room.saturating_neg(),
    );
}

/// M6.1608: whether audio clip `number` of `track` had nothing of its file of `old` frames to play (its in point past its
/// end). It sounds again of the file of `new` frames, up to the next clip on its track at most.
fn sound_again(
    session: &mut Session,
    (timeline, track, number): (TimelineId, usize, usize),
    (old, new): (i64, i64),
    kept: &mut KeptInPlace,
) -> bool {
    let Some(sounds) =
        (session.project.timeline(timeline)).and_then(|found| found.audio.get(track))
    else {
        return false;
    };
    let Some(clip) = sounds.clip(number) else {
        return false;
    };
    let (from, to) = (i64::from(clip.trim_start), clip.trim_end.map(i64::from));
    if to.map_or(old, |end| end.min(old)) > from {
        return false;
    }
    let (_, next) = audio_clip_room(session, sounds, number);
    let start = i64::from(clip.start);
    let end = to.map_or(new, |end| end.min(new));
    if let Some(next) = next
        && start.saturating_add(end.saturating_sub(from)) > next
    {
        let room = next.saturating_sub(start).max(1);
        let ends = disccraft_project::AudioClip {
            trim_end: Some(u32::try_from(from.saturating_add(room)).unwrap_or(u32::MAX)),
            ..clip
        };
        let set = (session.project.timeline_mut(timeline))
            .and_then(|found| found.audio.get_mut(track))
            .is_some_and(|sounds| sounds.set_clip(number, ends));
        if set {
            kept.unused.entry(timeline).or_default().1 += 1;
        }
    }
    true
}

/// M6.1605: what the last clip of `timeline`, trimmed `trim`, takes back of the black kept after it
/// ([`disccraft_project::Timeline::end_gap`]) when its file of `old` frames is replaced by one of `new`, more: its trim, the
/// black left and whether it does not play the new file to its end. `None` when it did not play to the end of its file, or
/// there is no black.
fn into_kept_black(
    timeline: &disccraft_project::Timeline,
    trim: ClipTrim,
    (old, new): (i64, i64),
) -> Option<(ClipTrim, u32, bool)> {
    let black = i64::from(timeline.end_gap);
    let (from, to) = (i64::from(trim.start), trim.end.map(i64::from));
    if black == 0 || to.is_some_and(|end| end < old) {
        return None;
    }
    // Where it ended in its file: at its end (or its in point, past that: nothing of it played).
    let ended = old.max(from);
    let until = new
        .min(ended.saturating_add(black))
        .min(to.unwrap_or(i64::MAX));
    let grown = until.saturating_sub(ended);
    if grown <= 0 {
        return None;
    }
    let end = if until < new {
        Some(u32::try_from(until).ok()?)
    } else {
        None
    };
    let left = u32::try_from(black.saturating_sub(grown)).ok()?;
    Some((
        ClipTrim {
            start: trim.start,
            end,
        },
        left,
        until < new,
    ))
}

/// M6.1605: the last clip `clip` of `timeline`, trimmed `trim`, whose new file of `new` frames plays `lost` frames less of it:
/// the title keeps them as black after it ([`disccraft_project::Timeline::end_gap`]). An out point past the new end is its
/// end.
fn keep_black_after(
    session: &mut Session,
    (timeline, clip): (TimelineId, usize),
    (trim, new): (ClipTrim, i64),
    lost: i64,
) {
    if trim.end.is_some_and(|end| i64::from(end) > new) {
        let whole = ClipTrim {
            start: trim.start,
            end: None,
        };
        let _ = session
            .project
            .trim_timeline_video(timeline, clip, whole, None);
    }
    if let Some(found) = session.project.timeline_mut(timeline) {
        let lost = u32::try_from(lost.max(0)).unwrap_or(u32::MAX);
        found.end_gap = found.end_gap.saturating_add(lost);
    }
}

/// M6.1605: audio clip `number` of `track` of `timeline`, whose out point `end` is past the end of the file it had (a
/// shorter file was put in its place before), of a file of `new` frames: it plays to its out point again, as far as the
/// file goes (to its end, then, with no out point; one past that one too is kept) and up to the next clip on its track (an
/// out point there: of a longer file it does not play to its end).
fn sound_to_its_end(
    session: &mut Session,
    (timeline, track, number): (TimelineId, usize, usize),
    (end, new): (i64, i64),
    kept: &mut KeptInPlace,
) {
    let Some(sounds) =
        (session.project.timeline(timeline)).and_then(|found| found.audio.get(track))
    else {
        return;
    };
    let Some(clip) = sounds.clip(number) else {
        return;
    };
    let (_, next) = audio_clip_room(session, sounds, number);
    let from = i64::from(clip.trim_start);
    let room = next.map_or(i64::MAX, |next| {
        from.saturating_add(next.saturating_sub(i64::from(clip.start)).max(1))
    });
    let until = end.min(new).min(room);
    let trim_end = if until < new {
        Some(until)
    } else if end > new {
        Some(end)
    } else {
        None
    };
    let ends = disccraft_project::AudioClip {
        trim_end: trim_end.map(|end| u32::try_from(end).unwrap_or(u32::MAX)),
        ..clip
    };
    let set = (session.project.timeline_mut(timeline))
        .and_then(|found| found.audio.get_mut(track))
        .is_some_and(|sounds| sounds.set_clip(number, ends));
    if set && until < new {
        kept.unused.entry(timeline).or_default().1 += 1;
    }
}

/// Adds `frames` of empty track in front of video clip `clip` of `timeline` (M6.1608: or takes them off, when less than 0;
/// the gaps end with the last that is not 0, as the model keeps them).
fn add_gap(session: &mut Session, timeline: TimelineId, clip: usize, frames: i64) {
    let Some(found) = session.project.timeline_mut(timeline) else {
        return;
    };
    let fewer = frames < 0;
    let frames = u32::try_from(frames.unsigned_abs()).unwrap_or(u32::MAX);
    if frames == 0 || clip == 0 || clip > found.more_video.len() {
        return;
    }
    if found.video_gaps.len() <= clip {
        found.video_gaps.resize(clip.saturating_add(1), 0);
    }
    if let Some(gap) = found.video_gaps.get_mut(clip) {
        *gap = if fewer {
            gap.saturating_sub(frames)
        } else {
            gap.saturating_add(frames)
        };
    }
    while found.video_gaps.last() == Some(&0) {
        let _ = found.video_gaps.pop();
    }
}

/// Where each video clip of `timeline` plays: its asset, start and length. An MPEG-2 elementary stream is as long
/// as its pictures are shown; other files as long as they say.
pub(super) fn clip_spans(
    session: &mut Session,
    timeline: TimelineId,
) -> Result<Vec<(AssetId, Tick, Tick)>, String> {
    let (project, cache) = (&session.project, &mut session.gops);
    let found = project
        .timeline(timeline)
        .ok_or_else(|| format!("timeline {} does not exist", timeline.0))?;
    // (M6.1243: what each file's clips make of it is found once, not for each clip.)
    let _same = disccraft_dvd::ProjectLook::new(project);
    let videos = found.videos();
    let trims: Vec<ClipTrim> = (0..videos.len())
        .map(|clip| found.video_trim(clip))
        .collect();
    let gaps: Vec<u32> = (0..videos.len())
        .map(|clip| found.video_gap(clip))
        .collect();
    let rate = project.settings.frame_rate();
    let mut spans = Vec::new();
    let mut frames = 0_i64;
    // (M6.1610: and how long each file is, once: each clip looked at its file again, which a trim does several times.)
    let mut lengths = std::collections::HashMap::new();
    for ((video, trim), gap) in videos.into_iter().zip(trims).zip(gaps) {
        // The empty stretch in front of the clip.
        frames = frames.saturating_add(i64::from(gap));
        let path = project
            .assets
            .get(&video)
            .map(|asset| asset.media_file().into_owned())
            .ok_or_else(|| format!("asset {} does not exist", video.0))?;
        let length = match lengths.get(&video) {
            Some(length) => *length,
            None => *lengths
                .entry(video)
                .or_insert(frames_of(cache, project, video, &path)?),
        };
        // The trimmed part of the clip.
        let end = trim.end.map_or(length, |end| i64::from(end).min(length));
        let length = end.saturating_sub(i64::from(trim.start));
        if length <= 0 {
            return Err(format!("{} has no length", path.display()));
        }
        let start = rate.tick_of(frames);
        frames = frames.saturating_add(length);
        spans.push((
            video,
            start,
            Tick(rate.tick_of(frames).0.saturating_sub(start.0)),
        ));
    }
    Ok(spans)
}

/// Encore: a video dropped on the video track is butted on to the end of the clips, wherever it is dropped, and a
/// chapter appears at the join. M6.1380: after the sound of the last clip when that goes on after its pictures, leaving a
/// gap ([`own_sound_end`]).
fn run_append_video(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let asset = AssetId(req_u64(params, "asset")?);
    let was_empty = session
        .project
        .timeline(timeline)
        .is_some_and(disccraft_project::Timeline::is_empty);
    let spans = clip_spans(session, timeline)?;
    let end = spans.last().map_or(Tick::ZERO, |(_, start, length)| {
        Tick(start.0.saturating_add(length.0))
    });
    // M6.1605: after the black kept after the last clip, which is empty track in front of the new one then (Encore CS6:
    // after the part of the last clip its file no longer fills).
    let after = if spans.is_empty() {
        end
    } else {
        with_kept_black(&session.project, timeline, Some(end)).unwrap_or(end)
    };
    let join = own_sound_end(session, timeline)?.map_or(after, |sound| sound.max(after));
    let rate = session.project.settings.frame_rate();
    let gap = u32::try_from(rate.frame_at(join) - rate.frame_at(end)).unwrap_or(0);
    // M6.1336: a picture goes on as a still clip of the Still Duration, with nothing of its own to hear.
    if disccraft_dvd::is_still(&session.project, asset) {
        let frames = still_frames_param(&session.project, params)?;
        let chapter = session
            .project
            .append_still_clip(timeline, asset, join, frames)
            .map_err(|error| error.to_string())?;
        leave_gap(session, timeline, spans.len(), gap);
        black_before_the_new_clip(session, timeline);
        if was_empty {
            take_first_chapter_poster(session, timeline);
        }
        return Ok(object(&[
            ("clip", Value::from(spans.len())),
            ("chapter", Value::from(chapter)),
            ("audioTrack", Value::Null),
            ("time", Value::from(join.0)),
            (
                "timecode",
                Value::String(timecode_of(&session.project, timeline, join)),
            ),
        ]));
    }
    let chapter = session
        .project
        .append_timeline_video(timeline, asset, join)
        .map_err(|error| error.to_string())?;
    leave_gap(session, timeline, spans.len(), gap);
    black_before_the_new_clip(session, timeline);
    // M6.579: the first video on an empty timeline makes it what a timeline made from that video is (its sound
    // streams as tracks, its aspect, its first chapter's poster, the chapters the file carries).
    let mut tracks = SourceTracks::default();
    let track = if was_empty {
        take_source_streams(session, timeline, &mut tracks);
        take_first_chapter_poster(session, timeline);
        let _ = source_chapters(session, timeline);
        session
            .project
            .timeline(timeline)
            .and_then(|found| (!found.audio.is_empty()).then_some(0))
    } else {
        let media = session.project.assets.get(&asset);
        if let Some(media) = media.map(disccraft_project::Asset::media_file) {
            let _ = tracks.look_at(&media, 0);
        }
        let placed = place_own_sound(session, timeline, asset, join)?;
        tracks.not_joined = placed.not_joined;
        placed.track
    };
    if track.is_none() {
        tracks.as_it_is.clear();
    }
    chapters_to_gops(session, timeline)?;
    Ok(tracks.answer(&[
        ("clip", Value::from(spans.len())),
        ("chapter", Value::from(chapter)),
        ("audioTrack", track.map_or(Value::Null, Value::from)),
        ("time", Value::from(join.0)),
        (
            "timecode",
            Value::String(timecode_of(&session.project, timeline, join)),
        ),
    ]))
}

/// M6.1380: where the sound of the last video clip of `timeline` ends when it goes on after the clip's pictures
/// ([`disccraft_dvd::sound_past_pictures`]): the end of the audio clips linked to it ([`is_linked`]). Encore puts a video
/// dropped after such a clip (a program stream's, a QuickTime movie's) after its sound, leaving a gap that plays black
/// (docs/encore-behavior.md 9.103). `None` for other clips.
fn own_sound_end(session: &mut Session, timeline: TimelineId) -> Result<Option<Tick>, String> {
    let places = clip_places(session, timeline)?;
    let Some(last) = places.last() else {
        return Ok(None);
    };
    if disccraft_dvd::sound_past_pictures(&session.project, last.asset).is_none() {
        return Ok(None);
    }
    let Some(found) = session.project.timeline(timeline) else {
        return Ok(None);
    };
    let ends = found.audio.iter().flat_map(AudioTrack::clips);
    let ends = ends.filter(|(_, clip)| is_linked(last, clip));
    let end = ends
        .filter_map(|(_, clip)| audio_clip_span(session, &clip).1)
        .max();
    let rate = session.project.settings.frame_rate();
    Ok(end.map(|frames| rate.tick_of(frames)))
}

/// M6.1605: after a clip was put on the end of `timeline`, the black kept after the clip before is the empty track in front
/// of it ([`leave_gap`] left it there). A clip put on an empty video track (a timeline of sound alone) plays over as much of
/// the black kept after the sound, so that the title is as long as before when it is shorter; without sound, the black
/// goes.
fn black_before_the_new_clip(session: &mut Session, timeline: TimelineId) {
    let Some(kept) = session
        .project
        .timeline(timeline)
        .map(|found| found.end_gap)
        .filter(|kept| *kept > 0)
    else {
        return;
    };
    let first = session
        .project
        .timeline(timeline)
        .is_some_and(|found| found.more_video.is_empty());
    let left = if first {
        let heard = session
            .project
            .timeline(timeline)
            .is_some_and(disccraft_project::Timeline::has_sound);
        let rate = session.project.settings.frame_rate();
        let frames = clip_spans(session, timeline)
            .ok()
            .and_then(|spans| spans.first().map(|(_, _, length)| rate.frame_at(*length)))
            .unwrap_or(0);
        if heard {
            u32::try_from(i64::from(kept).saturating_sub(frames).max(0)).unwrap_or(0)
        } else {
            0
        }
    } else {
        0
    };
    if let Some(found) = session.project.timeline_mut(timeline) {
        found.end_gap = left;
    }
}

/// Leaves `frames` of empty track in front of video clip `clip` of `timeline` (M6.1380: one put after the sound of the clip
/// before).
fn leave_gap(session: &mut Session, timeline: TimelineId, clip: usize, frames: u32) {
    let Some(found) = session.project.timeline_mut(timeline) else {
        return;
    };
    if frames == 0 || clip == 0 {
        return;
    }
    if found.video_gaps.len() <= clip {
        found.video_gaps.resize(clip.saturating_add(1), 0);
    }
    if let Some(gap) = found.video_gaps.get_mut(clip) {
        *gap = frames;
    }
}

/// Where the sound of a clip went ([`place_own_sound`]).
#[derive(Default)]
struct OwnSound {
    /// The first track that has it; `None` when it has no sound that can be had, or the tracks hold other sound.
    track: Option<usize>,
    /// Some of it went nowhere because it is DTS and the sound of the clips before is not, or the other way round (M6.1040).
    not_joined: bool,
}

/// Whether the video file of `asset` has sound that can be on a track of the stream `stream`.
fn has_sound(session: &Session, asset: AssetId, stream: u32) -> bool {
    session.project.assets.get(&asset).is_some_and(|found| {
        let media = found.media_file();
        found.kind == AssetKind::Video
            && disccraft_transcode::probe_video(&media).is_ok_and(|probe| probe.has_audio)
            && (disccraft_transcode::undecoded_sound(&media, stream as usize).is_none()
                || disccraft_dvd::disc_dts(&media, stream).is_some())
    })
}

/// Encore lays a clip's sound beside its picture (M6.361): the sound of video `asset`, just appended at `join`, goes
/// on the timeline at the clip's place. It joins the tracks of the clips' own sounds (those whose clips are all the
/// timeline's video files; the sound of the clip before is cut at the join when it runs on). A timeline without
/// audio tracks gets a track of all its clips' own sounds, each cut as its clip is. Nothing is placed for a video
/// without sound or (M6.962) with sound that cannot be decoded (M6.1040: DTS goes on the disc as it is, beside DTS of its
/// form only), nor when the tracks hold other sound.
///
/// M6.1043: every stream of the file goes on, each on the track of its number; before, only the first track went on, and
/// the second language of a joined film was silent from the join on. A file with fewer streams plays its first on the
/// others, and one with more gets a track for each more (as a timeline made from it has), on which the clips before play
/// their first.
fn place_own_sound(
    session: &mut Session,
    timeline: TimelineId,
    asset: AssetId,
    join: Tick,
) -> Result<OwnSound, String> {
    let rate = session.project.settings.frame_rate();
    let frame = |tick: Tick| u32::try_from(rate.frame_at(tick).max(0)).unwrap_or(u32::MAX);
    let at = frame(join);
    let spans = clip_spans(session, timeline)?;
    let Some(found) = session.project.timeline(timeline) else {
        return Ok(OwnSound::default());
    };
    // (M6.1433: a recording's sound that comes in after its pictures has no track on a timeline made of it: not counted.
    // M6.1456: nor the sound that moved to another PID on the way, heard on the track of the one before.)
    let late = |asset: AssetId, stream: usize| {
        let file = session.project.assets.get(&asset);
        file.is_some_and(|file| {
            let path = file.media_file();
            disccraft_transcode::starts_after_the_pictures(&path, stream)
                || disccraft_transcode::is_heard_in_another(&path, stream)
        })
    };
    let streams = |asset: AssetId| {
        let file = session.project.assets.get(&asset);
        let count = file.map_or(0, |file| {
            disccraft_transcode::audio_stream_count(&file.media_file())
        });
        let heard = (0..count).rev().find(|stream| !late(asset, *stream));
        u32::try_from(heard.map_or(0, |last| last + 1)).unwrap_or(0)
    };
    let languages = session.project.assets.get(&asset);
    let languages = languages.map_or_else(Vec::new, |file| stream_languages(&file.media_file()));
    let language = |stream: u32| {
        let named = languages.get(stream as usize).cloned().flatten();
        named.unwrap_or_default()
    };
    let videos = found.videos();
    let earlier = videos.get(..videos.len().saturating_sub(1)).unwrap_or(&[]);
    // Each track of the clips' own sounds (its number; a new one has none yet) with the new clip's sound behind.
    let mut joined: Vec<(Option<usize>, AudioTrack)> = Vec::new();
    // What a track for one more stream of the file starts with.
    let before;
    if found.audio.is_empty() {
        // The clips' own sounds, as the preview plays a timeline without a track.
        let mut clips = Vec::new();
        let places = spans.iter().take(earlier.len());
        for (index, (clip_asset, start, _)) in places.enumerate() {
            if has_sound(session, *clip_asset, 0) {
                let trim = found.video_trim(index);
                clips.push(disccraft_project::AudioClip {
                    asset: *clip_asset,
                    start: frame(*start),
                    trim_start: trim.start,
                    trim_end: trim.end,
                    end_gap: 0,
                });
            }
        }
        before = clips.first().copied().map(|first| AudioTrack {
            more: clips.get(1..).unwrap_or(&[]).to_vec(),
            asset: first.asset,
            stream: 0,
            language: String::new(),
            start: first.start,
            trim_start: first.trim_start,
            trim_end: first.trim_end,
            end_gap: 0,
        });
        let first = match &before {
            Some(before) => with_own_sound(session, before, asset, at),
            None => Some(AudioTrack {
                start: at,
                language: language(0),
                ..AudioTrack::of(asset)
            }),
        };
        joined.extend(
            first
                .filter(|_| has_sound(session, asset, 0))
                .map(|track| (None, track)),
        );
    } else {
        let is_own = |track: &AudioTrack| {
            let clips = track.clips();
            clips.iter().all(|(_, clip)| earlier.contains(&clip.asset))
        };
        let own = found.audio.iter().enumerate();
        let own: Vec<(usize, &AudioTrack)> = own.filter(|(_, track)| is_own(track)).collect();
        // (The tracks hold other sound.)
        let Some((_, first)) = own.first() else {
            return Ok(OwnSound::default());
        };
        before = Some((*first).clone());
        for (number, track) in own {
            if has_sound(session, asset, track.stream)
                && let Some(track) = with_own_sound(session, track, asset, at)
            {
                joined.push((Some(number), track));
            }
        }
    }
    // One more stream than any clip before has gets its track.
    let has = before.as_ref().map_or(0, |before| {
        let files = before.clips().into_iter().map(|(_, clip)| clip.asset);
        files.map(streams).max().unwrap_or(0)
    });
    let room = MAX_AUDIO_TRACKS.saturating_sub(found.audio.len());
    for stream in has.max(1)..streams(asset) {
        let made = joined.iter().filter(|(number, _)| number.is_none()).count();
        if made >= room {
            break;
        }
        let start = match &before {
            Some(before) => {
                let before = AudioTrack {
                    stream,
                    ..before.clone()
                };
                with_own_sound(session, &before, asset, at)
            }
            None => Some(AudioTrack {
                stream,
                start: at,
                ..AudioTrack::of(asset)
            }),
        };
        let heard = has_sound(session, asset, stream) && !late(asset, stream as usize);
        if let Some(track) = start.filter(|_| heard) {
            let language = language(stream);
            joined.push((None, AudioTrack { language, ..track }));
        }
    }
    let mut placed = OwnSound::default();
    for (number, track) in joined {
        if disccraft_dvd::dts_of_track(&session.project, &track) == disccraft_dvd::DtsTrack::Part {
            placed.not_joined = true;
            continue;
        }
        let Some(found) = session.project.timeline_mut(timeline) else {
            break;
        };
        let number = number.unwrap_or(found.audio.len());
        match found.audio.get_mut(number) {
            Some(slot) => *slot = track,
            None => found.audio.push(track),
        }
        placed.track = placed.track.or(Some(number));
    }
    Ok(placed)
}

/// `track`, which has the own sounds of a timeline's clips, with the sound of the video `asset` behind them, from the frame
/// `at` on. `None` when there is no room for it. M6.1600: on a track left empty (its every clip taken off, M6.1357) the
/// sound is its only clip; it went after the empty track's first clip, a clip of no file from the start of the timeline,
/// and Project Check and the build stopped at "referenced asset does not exist".
fn with_own_sound(
    session: &Session,
    track: &AudioTrack,
    asset: AssetId,
    at: u32,
) -> Option<AudioTrack> {
    if track.more.len().saturating_add(1) >= disccraft_project::MAX_AUDIO_CLIPS {
        return None;
    }
    let mut track = track.clone();
    // The sound before the join ends there (a clip trimmed at its out point leaves its file's sound running on).
    if let Some((number, last)) = track.clips().last().copied() {
        let (start, end) = audio_clip_span(session, &last);
        if end.is_none_or(|end| end > i64::from(at)) {
            if start >= i64::from(at) {
                return None;
            }
            // M6.1619: the black it keeps after its sound ends there, or (its sound going on there) the sound.
            let sound = disccraft_project::AudioClip { end_gap: 0, ..last };
            let (_, heard) = audio_clip_span(session, &sound);
            let cut = match heard.filter(|heard| *heard <= i64::from(at)) {
                Some(heard) => disccraft_project::AudioClip {
                    end_gap: u32::try_from(i64::from(at) - heard).unwrap_or(u32::MAX),
                    ..last
                },
                None => {
                    let kept = u32::try_from(i64::from(at) - start).unwrap_or(u32::MAX);
                    disccraft_project::AudioClip {
                        trim_end: Some(last.trim_start.saturating_add(kept)),
                        end_gap: 0,
                        ..last
                    }
                }
            };
            let _ = track.set_clip(number, cut);
        }
    }
    let _ = track.add_clip(disccraft_project::AudioClip {
        asset,
        start: at,
        trim_start: 0,
        trim_end: None,
        end_gap: 0,
    });
    Some(track)
}

/// Where a video clip is on its timeline: its file, its first frame on the timeline, the frames of its file's head it
/// leaves out, and how many frames it plays.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) struct ClipPlace {
    pub(crate) asset: AssetId,
    pub(crate) start: i64,
    pub(crate) trim_start: u32,
    pub(crate) frames: i64,
}

/// The places of timeline `timeline`'s video clips (M6.379).
pub(crate) fn clip_places(
    session: &mut Session,
    timeline: TimelineId,
) -> Result<Vec<ClipPlace>, String> {
    let spans = clip_spans(session, timeline)?;
    let rate = session.project.settings.frame_rate();
    let Some(found) = session.project.timeline(timeline) else {
        return Err(format!("timeline {} does not exist", timeline.0));
    };
    Ok(spans
        .iter()
        .enumerate()
        .map(|(index, (asset, start, length))| ClipPlace {
            asset: *asset,
            start: rate.frame_at(*start),
            trim_start: found.video_trim(index).start,
            frames: rate.frame_at(*length),
        })
        .collect())
}

/// Whether an audio clip is linked to the video clip at `place` (M6.379): of the same file, from the same frame of the
/// timeline, with as much of the file's head left out.
pub(super) fn is_linked(place: &ClipPlace, clip: &disccraft_project::AudioClip) -> bool {
    place.asset == clip.asset
        && place.start == i64::from(clip.start)
        && place.trim_start == clip.trim_start
}

/// The frame of its file linked clip `clip` ends at when its video clip goes from `old` to `new`: where the picture
/// does, or earlier where the sound was trimmed shorter than the picture by itself (M6.861).
fn linked_end(clip: &disccraft_project::AudioClip, old: &ClipPlace, new: &ClipPlace) -> i64 {
    let end = |place: &ClipPlace| i64::from(place.trim_start).saturating_add(place.frames);
    clip.trim_end
        .map(i64::from)
        .filter(|own| *own < end(old))
        .map_or(end(new), |own| own.min(end(new)))
}

/// Encore links a clip's picture and its sound (M6.379): after an edit of the video clips, the audio clips linked
/// to them (on any track, see [`is_linked`]) follow. `before` are the clips' places before the edit, `mapping` what
/// each became (`None`: removed, and its sound with it). A linked clip takes its video clip's new place, in point and
/// length; a track left with no clip goes. Other sound stays where it is, and the sounds of a track stay beside each
/// other (M6.861, see [`part_sounds`]).
fn follow_video_edit(
    session: &mut Session,
    timeline: TimelineId,
    before: &[ClipPlace],
    mapping: &[Option<usize>],
) -> Result<(), String> {
    let after = clip_places(session, timeline)?;
    let Some(found) = session.project.timeline(timeline) else {
        return Ok(());
    };
    let mut tracks = Vec::new();
    for (index, track) in found.audio.iter().enumerate() {
        let mut changed = false;
        // The clips, and whether the edit moved each.
        let mut clips = Vec::new();
        for (_, clip) in track.clips() {
            let linked = before
                .iter()
                .zip(mapping)
                .find(|(place, _)| is_linked(place, &clip));
            let Some((old, now)) = linked else {
                clips.push((clip, false));
                continue;
            };
            // Its video clip went.
            let Some(now) = now else {
                changed = true;
                continue;
            };
            let Some(new) = after.get(*now).filter(|new| *new != old) else {
                clips.push((clip, false));
                continue;
            };
            changed = true;
            let end = linked_end(&clip, old, new);
            if end <= i64::from(new.trim_start) {
                // The picture starts behind what was left of its sound.
                continue;
            }
            let (Ok(start), Ok(end)) = (u32::try_from(new.start), u32::try_from(end)) else {
                return Err("the clip is too far along".to_string());
            };
            // (M6.1619: the black it keeps after its sound stays while it is as long.)
            let moved = disccraft_project::AudioClip {
                asset: clip.asset,
                start,
                trim_start: new.trim_start,
                trim_end: Some(end),
                end_gap: if new.frames == old.frames {
                    clip.end_gap
                } else {
                    0
                },
            };
            clips.push((moved, true));
        }
        if !changed {
            tracks.push(track.clone());
            continue;
        }
        clips.sort_by_key(|(clip, _)| clip.start);
        part_sounds(session, timeline, index, &mut clips)?;
        let mut track = track.clone();
        match clips.split_first() {
            Some(((first, _), rest)) => {
                track.more = rest.iter().map(|(clip, _)| *clip).collect();
                let _ = track.set_clip(0, *first);
            }
            // M6.1357: a track whose every clip went stays, empty, as in Encore CS6 (it went too).
            None => track.clear(),
        }
        tracks.push(track);
    }
    if let Some(found) = session.project.timeline_mut(timeline) {
        found.audio = tracks;
    }
    Ok(())
}

/// M6.1217: after a video clip is appended, removed, moved or trimmed, a chapter that is now in a clip whose MPEG-2 goes on
/// the disc as it is (one set in an empty stretch or past the end, which a clip came under) goes to a GOP of it
/// ([`gop_chapter_time`]): the disc can start it at a GOP only, and the build took the nearest one, up to two frames before
/// where the timeline showed it. M6.1323: to the nearest GOP ([`GopPick::Nearest`]), where Encore CS6's build puts it (it
/// leaves the chapter where it was until a build, which moves it there and writes that into the project); it went to the GOP
/// at or before it, as one added there does. One that has nowhere to go (both GOPs beside it taken) stays, and the
/// build starts it at the GOP after it and says so (M6.1117). Chapters elsewhere stay where they are, and so do those of a
/// project from an earlier version that is opened ([`close_up`] keeps them where the monitor showed them).
fn chapters_to_gops(session: &mut Session, timeline: TimelineId) -> Result<(), String> {
    // (A file that cannot be read leaves them all where they are; the check reports it.)
    let Ok(spans) = clip_spans(session, timeline) else {
        return Ok(());
    };
    // (M6.1610: what is known of the files, until a chapter moves: a converted GOP starts at a chapter, M6.1122.)
    let mut files = ChapterFiles::default();
    let mut kept = Vec::new();
    let (project, cache) = (&session.project, &mut session.gops);
    // (M6.1610: what each file's clips make of it, once for all of them: each file went through all the clips of the project
    // again.)
    let same = disccraft_dvd::ProjectLook::new(project);
    for (asset, start, length) in spans {
        let path = project
            .assets
            .get(&asset)
            .map(|found| found.media_file().into_owned());
        let as_it_is = path.is_some_and(|path| {
            let known = (files.0)
                .entry(asset)
                .or_insert_with(|| (gops_of(cache, project, asset, &path), None));
            known.0.is_some()
        });
        if as_it_is {
            kept.push(start.0..start.0.saturating_add(length.0));
        }
    }
    drop(same);
    let Some(found) = session.project.timeline(timeline) else {
        return Ok(());
    };
    let inside = |time: &Tick| kept.iter().any(|span| span.contains(&time.0));
    // (The first one stays at the timeline's head.)
    let times: Vec<Tick> = found
        .chapters
        .iter()
        .skip(1)
        .map(|chapter| chapter.time)
        .filter(inside)
        .collect();
    for time in times {
        let chapters = session
            .project
            .timeline(timeline)
            .map(|found| &found.chapters);
        let Some(index) =
            chapters.and_then(|chapters| chapters.iter().position(|chapter| chapter.time == time))
        else {
            continue;
        };
        let Ok(to) = gop_chapter_time(
            session,
            (timeline, &mut files),
            time,
            Some(index),
            GopPick::Nearest,
        ) else {
            continue;
        };
        if to != time && to > Tick::ZERO {
            session
                .project
                .move_chapter(timeline, index, to)
                .map_err(|error| error.to_string())?;
            files = ChapterFiles::default();
        }
    }
    Ok(())
}

/// Keeps the clips of audio track `index` off each other once linked sounds (`true`) went with their pictures
/// (M6.861): a sound that runs into the next one ends where that starts, as when a clip is appended. Where one of the
/// two would be gone, or the later one sits inside the earlier, the edit is refused, as a clip added there is.
fn part_sounds(
    session: &Session,
    timeline: TimelineId,
    index: usize,
    clips: &mut [(disccraft_project::AudioClip, bool)],
) -> Result<(), String> {
    for at in 1..clips.len() {
        let (Some((earlier, earlier_moved)), Some((later, later_moved))) =
            (clips.get(at - 1).copied(), clips.get(at).copied())
        else {
            break;
        };
        if !earlier_moved && !later_moved {
            continue;
        }
        let (start, end) = audio_clip_span(session, &earlier);
        let (next, next_end) = audio_clip_span(session, &later);
        if end.is_some_and(|end| end <= next) {
            continue;
        }
        let inside = end.zip(next_end).is_some_and(|(end, next)| next < end);
        let kept = u32::try_from(next.saturating_sub(start)).unwrap_or(0);
        if kept == 0 || inside {
            let time = session.project.settings.frame_rate().tick_of(next);
            return Err(format!(
                "the sound of a clip would lie over another clip of audio track {} at {}; move or remove that one first",
                index.saturating_add(1),
                timecode_of(&session.project, timeline, time)
            ));
        }
        if let Some((slot, _)) = clips.get_mut(at - 1) {
            slot.trim_end = Some(slot.trim_start.saturating_add(kept));
        }
    }
    Ok(())
}

/// Where video clip `clip` of `places` may start so that the sounds linked to it keep off the other clips of their
/// tracks, frames (`None`: as late as wanted).
fn linked_sound_room(
    session: &Session,
    timeline: TimelineId,
    places: &[ClipPlace],
    clip: usize,
) -> (i64, Option<i64>) {
    let mut room = (0, None);
    let (Some(place), Some(found)) = (places.get(clip), session.project.timeline(timeline)) else {
        return room;
    };
    // Where a sound ends; one that runs on past its own picture can make way there.
    let sound_end = |clip: &disccraft_project::AudioClip| {
        let (start, end) = audio_clip_span(session, clip);
        let end = end.unwrap_or_else(|| start.saturating_add(1));
        places
            .iter()
            .find(|place| is_linked(place, clip))
            .map_or(end, |place| {
                end.min(place.start.saturating_add(place.frames))
            })
    };
    for track in &found.audio {
        let clips = track.clips();
        for (at, (_, clip)) in clips.iter().enumerate() {
            if !is_linked(place, clip) {
                continue;
            }
            let before = at
                .checked_sub(1)
                .and_then(|at| clips.get(at))
                .map_or(0, |(_, clip)| sound_end(clip));
            let length = linked_end(clip, place, place).saturating_sub(i64::from(clip.trim_start));
            let latest = clips
                .get(at.saturating_add(1))
                .map(|(_, after)| i64::from(after.start).saturating_sub(length));
            room = (room.0.max(before), room.1.into_iter().chain(latest).min());
        }
    }
    room
}

/// M6.859: moves up what is behind the video clips of `timeline` that were `held` frames longer (one number for each
/// clip) when it was made: the chapters and the subtitles, and the sound linked to the clips, which ends with them. M6.1082:
/// what is behind one that was shorter (fewer than none) moves along.
pub(crate) fn close_up(
    session: &mut Session,
    timeline: TimelineId,
    held: &[i64],
) -> Result<(), String> {
    let now = clip_places(session, timeline)?;
    let rate = session.project.settings.frame_rate();
    let mut before = now.clone();
    let mut cuts = Vec::new();
    let mut late = 0_i64;
    for (clip, (place, held)) in before.iter_mut().zip(held).enumerate() {
        place.start = place.start.saturating_add(late);
        if *held != 0 {
            let end = place.start.saturating_add(place.frames);
            place.frames = place.frames.saturating_add(*held).max(0);
            late = late.saturating_add(*held);
            cuts.push((clip, end, *held));
        }
    }
    // From the last one on: what is in front of a cut stays where it is.
    for (clip, end, held) in cuts.into_iter().rev() {
        let Some(trim) = session
            .project
            .timeline(timeline)
            .map(|found| found.video_trim(clip))
        else {
            continue;
        };
        if held < 0 {
            let from = rate.tick_of(end.saturating_add(held));
            let by = Tick(rate.tick_of(end).0.saturating_sub(from.0));
            session
                .project
                .grow_timeline_video(timeline, clip, (from, by), false)
                .map_err(|error| error.to_string())?;
            continue;
        }
        let (from, to) = (rate.tick_of(end), rate.tick_of(end.saturating_add(held)));
        let cut = ((from, Tick(to.0.saturating_sub(from.0))), false);
        session
            .project
            .trim_timeline_video(timeline, clip, trim, Some(cut))
            .map_err(|error| error.to_string())?;
    }
    let mapping: Vec<Option<usize>> = (0..before.len()).map(Some).collect();
    follow_video_edit(session, timeline, &before, &mapping)
}

/// Takes a clip after the first off the timeline; its chapters go with it and the rest moves up.
pub(super) fn run_remove_video(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let clip = req_usize(params, "clip")?;
    let before = clip_places(session, timeline)?;
    let spans = clip_spans(session, timeline)?;
    let (_, start, length) = spans
        .get(clip)
        .copied()
        .ok_or_else(|| "there is no such video clip to remove".to_string())?;
    // The empty stretch in front of the clip goes with it.
    let gap = session
        .project
        .timeline(timeline)
        .map_or(0, |found| found.video_gap(clip));
    let gap = session
        .project
        .settings
        .frame_rate()
        .tick_of(i64::from(gap));
    let (start, length) = (
        Tick(start.0.saturating_sub(gap.0)),
        Tick(length.0.saturating_add(gap.0)),
    );
    // M6.1605: so does the black kept after the last clip (in Encore CS6, the end of the clip its file no longer fills),
    // with the chapters in it.
    let length = if clip.saturating_add(1) == spans.len() {
        let kept =
            with_kept_black(&session.project, timeline, Some(Tick::ZERO)).unwrap_or(Tick::ZERO);
        Tick(length.0.saturating_add(kept.0))
    } else {
        length
    };
    // "ripple": false leaves the clip's place empty (Encore's Clear); the clips after it stay where they are.
    let ripple = match params.get("ripple") {
        None | Some(Value::Null) => true,
        Some(Value::Bool(ripple)) => *ripple,
        Some(_) => return Err("parameter \"ripple\" must be a boolean".to_string()),
    };
    if ripple {
        session
            .project
            .remove_timeline_video(timeline, clip, (start, length))
    } else {
        let rate = session.project.settings.frame_rate();
        let frames = u32::try_from(rate.frame_at(rate.snap_nearest(length)))
            .map_err(|_| "the clip is too long".to_string())?;
        session
            .project
            .clear_timeline_video(timeline, clip, (start, length), frames)
    }
    .map_err(|error| error.to_string())?;
    // Its linked sound goes with it; the others follow their clips (M6.379).
    let mapping: Vec<Option<usize>> = (0..before.len())
        .map(|index| match index.cmp(&clip) {
            std::cmp::Ordering::Less => Some(index),
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Greater => Some(index - 1),
        })
        .collect();
    follow_video_edit(session, timeline, &before, &mapping)?;
    chapters_to_gops(session, timeline)?;
    Ok(empty_object())
}

/// Moves a video clip along the track to start at the time given (Encore: a clip dragged along the video track; it
/// moves by frames and leaves a gap, which plays black). The clip cannot go in front of the clip before it or past
/// the one after it, which stays where it is; the last clip can go as far as wanted. The chapters inside the clip
/// move with it, and so does its linked sound, which stops at its neighbours on its track (M6.861).
///
/// Encore removes a clip that another is dropped on; here the move stops at the neighbour instead.
pub(super) fn run_move_video(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let clip = req_usize(params, "clip")?;
    let before = clip_places(session, timeline)?;
    let time = timeline_time(session, params, timeline)?;
    let spans = clip_spans(session, timeline)?;
    let (_, start, length) = spans
        .get(clip)
        .copied()
        .ok_or_else(|| "there is no such video clip".to_string())?;
    let rate = session.project.settings.frame_rate();
    let found = session
        .project
        .timeline(timeline)
        .ok_or_else(|| format!("timeline {} does not exist", timeline.0))?;
    let old_gap = i64::from(found.video_gap(clip));
    let next = clip.saturating_add(1);
    let next_gap = (next < spans.len()).then(|| i64::from(found.video_gap(next)));
    // Frames: where the clip is, where it may start at the earliest and at the latest.
    let old_start = rate.frame_at(start);
    let earliest = old_start.saturating_sub(old_gap);
    let latest = next_gap.map_or(i64::MAX, |gap| old_start.saturating_add(gap));
    let (sound_earliest, sound_latest) = linked_sound_room(session, timeline, &before, clip);
    let earliest = earliest.max(sound_earliest.min(old_start));
    let latest = sound_latest.map_or(latest, |sound| latest.min(sound.max(old_start)));
    let wanted = rate.frame_at(rate.snap_nearest(Tick(time.0.max(0))));
    let new_start = wanted.clamp(earliest, latest);
    let moved = new_start.saturating_sub(old_start);
    let narrow =
        |frames: i64| u32::try_from(frames).map_err(|_| "the clip is too far along".to_string());
    let gap = narrow(old_gap.saturating_add(moved))?;
    let next_gap = next_gap
        .map(|next| narrow(next.saturating_sub(moved)))
        .transpose()?;
    let by = Tick(rate.tick_of(new_start).0.saturating_sub(start.0));
    session
        .project
        .move_timeline_video(timeline, clip, (gap, next_gap), (start, length), by)
        .map_err(|error| error.to_string())?;
    // Its linked sound moves with it (M6.379).
    let mapping: Vec<Option<usize>> = (0..before.len()).map(Some).collect();
    follow_video_edit(session, timeline, &before, &mapping)?;
    chapters_to_gops(session, timeline)?;
    let at = rate.tick_of(new_start);
    Ok(object(&[
        ("start", Value::from(at.0)),
        (
            "timecode",
            Value::String(timecode_of(&session.project, timeline, at)),
        ),
        ("gap", Value::from(gap)),
    ]))
}

/// Trims a video clip's in or out point to the time given on the timeline, as Encore CS6 does: the point goes to
/// the nearest GOP start of the clip's file (the out point also to its end), and at least one GOP stays. M6.1307: as in
/// Encore, nothing else moves: the frames an edge takes off leave the track empty there (in front of the clip, or in
/// front of the clip after it), the chapters on them go and the chapter on the clip's head goes to its new head; an edge
/// taken back takes that empty track again and stops at the clip beside it (or the timeline's start). Only the end of
/// the last clip, which nothing follows, makes the timeline shorter or longer. (Before, what followed moved up or made
/// room.) Video that is used as it is is cut where it can be: an MPEG-2 elementary stream at its GOPs, and
/// (M10.21, M6.782) H.264 that goes on an HD Blu-ray as it is at the pictures that open its GOPs, and (M6.990) both where
/// the clip beside it is cut, when that plays the same file. Other video of an HD Blu-ray is encoded clip by clip, so it is
/// trimmed to the frame asked for, and so is video transcoded for a DVD (or an SD Blu-ray, M6.409): its transcode starts a
/// GOP on the trim's frames. (M6.1033: MPEG-2 transcoded for a GOP longer than a DVD allows is cut at its GOPs when the trim
/// leaves that GOP out, so that the file goes on the disc as it is.)
///
/// Encore also shortens the clip's end on a head trim; that is not copied (the end did not ask to move).
pub(super) fn run_trim_video(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let clip = req_usize(params, "clip")?;
    let before = clip_places(session, timeline)?;
    let out_edge = match req_str(params, "edge")?.as_str() {
        "in" => false,
        "out" => true,
        other => {
            return Err(format!(
                "parameter \"edge\" must be \"in\" or \"out\", not \"{other}\""
            ));
        }
    };
    let time = timeline_time(session, params, timeline)?;
    let spans = clip_spans(session, timeline)?;
    if out_edge && let Some(answer) = trim_kept_black(session, timeline, (clip, &spans), time) {
        return Ok(answer);
    }
    let (asset, start, length) = spans
        .get(clip)
        .copied()
        .ok_or_else(|| "there is no such video clip".to_string())?;
    let path = session
        .project
        .assets
        .get(&asset)
        .map(|asset| asset.media_file().into_owned())
        .ok_or_else(|| format!("asset {} does not exist", asset.0))?;
    let rate = session.project.settings.frame_rate();
    let old = session
        .project
        .timeline(timeline)
        .map(|found| found.video_trim(clip))
        .unwrap_or_default();
    let old_start = i64::from(old.start);
    // The frame of the file under `time`.
    let asked =
        old_start.saturating_add(rate.frame_at(rate.snap_nearest(time)) - rate.frame_at(start));
    // Where the clip can be cut, how long its file is, and (H.264) which of the points a clip can start on.
    let mut any_frame = false;
    // Video transcoded for a DVD (or an SD Blu-ray) is cut on any frame too (M6.409): the build starts a GOP there.
    // M6.1033: what is left of the clip decides it, which may leave out the part it is transcoded for (a GOP longer than a
    // DVD allows), or take it in.
    // M6.1336: a still clip is cut on any frame, and its end drawn out as far as wanted (Encore), up to STILL_LONGEST.
    let still = disccraft_dvd::is_still(&session.project, asset);
    let planned = if still {
        session.project.clone()
    } else {
        project_trimmed_to(
            &session.project,
            ((timeline, clip), (start, length)),
            (asked, out_edge),
            &path,
        )
    };
    let transcoded = !still && transcoded_for_sd(&planned, asset);
    let gops = if still {
        None
    } else {
        gops_of(&mut session.gops, &planned, asset, &path)
    };
    // On an HD Blu-ray, MPEG-2 that goes on it as it is starts on the I picture of a GOP, not on the pictures an open one
    // shows before it (M6.789).
    let own = match &gops {
        Some(_) => {
            disccraft_dvd::bd_cut_points(&session.project, &path, &disccraft_dvd::cut_index_dir())
                .map_err(|error| error.to_string())?
        }
        None => None,
    };
    let (starts, pictures, as_it_is) = match gops {
        None if still => {
            any_frame = true;
            (Vec::new(), STILL_LONGEST, None)
        }
        Some(gops) if own.is_some() => (Vec::new(), gops.frames, own),
        Some(gops) => (gops.starts.clone(), gops.frames, None),
        None if transcoded => {
            any_frame = true;
            let frames = converted_frames(&planned, &path)?;
            (Vec::new(), frames, None)
        }
        None => {
            if !disccraft_dvd::encodes_asset(&session.project, asset) {
                return Err(format!(
                    "{}: the video's GOPs cannot be read, so it cannot be trimmed",
                    path.display()
                ));
            }
            let cut = disccraft_dvd::bd_cut_points(
                &session.project,
                &path,
                &disccraft_dvd::cut_index_dir(),
            )
            .map_err(|error| error.to_string())?;
            let probe =
                disccraft_transcode::probe_video(&path).map_err(|error| error.to_string())?;
            // (M6.1393: a movie whose last picture is held, as long as it is shown.)
            let seconds =
                disccraft_dvd::held_seconds(&session.project, asset).unwrap_or(probe.seconds);
            // `as` saturates; a clip's length is far inside the range.
            let pictures = (seconds * rate.as_f64()).round() as i64;
            // Video that is encoded for the disc is cut on any frame.
            any_frame = cut.is_none();
            (Vec::new(), pictures, cut)
        }
    };
    struct Points {
        starts: Vec<i64>,
        pictures: i64,
    }
    let gops = Points { starts, pictures };
    let old_end = old
        .end
        .map_or(gops.pictures, |end| i64::from(end).min(gops.pictures));
    // M6.1307: how far each edge can be taken back: over the empty track beside it (the end of the last clip as far
    // as the file goes).
    let (before_room, after_room) = session
        .project
        .timeline(timeline)
        .map(|found| {
            let last = clip >= found.more_video.len();
            let after = (!last).then(|| i64::from(found.video_gap(clip.saturating_add(1))));
            (i64::from(found.video_gap(clip)), after)
        })
        .unwrap_or((0, None));
    let earliest = old_start.saturating_sub(before_room);
    let latest = after_room.map_or(i64::MAX, |room| old_end.saturating_add(room));
    // GOP starts, and for the out point the end of the file too.
    let mut points = gops.starts.clone();
    if out_edge {
        points.push(gops.pictures);
    }
    if any_frame {
        // The frame asked for, with at least one frame left of the clip.
        points = vec![if out_edge {
            asked
                .max(old_start.saturating_add(1))
                .min(gops.pictures)
                .min(latest)
        } else {
            asked.min(old_end.saturating_sub(1)).max(0).max(earliest)
        }];
    }
    // Where the clip next to the edge is cut, when it plays the same file and there is no gap between the two (M6.990).
    let beside = session.project.timeline(timeline).and_then(|found| {
        let (other, after) = match out_edge {
            true => (clip.checked_add(1)?, clip.checked_add(1)?),
            false => (clip.checked_sub(1)?, clip),
        };
        let same = found.videos().get(other) == Some(&asset) && found.video_gap(after) == 0;
        let trim = same.then(|| found.video_trim(other))?;
        let point = if out_edge { Some(trim.start) } else { trim.end };
        point.filter(|point| *point > 0).map(i64::from)
    });
    let nearest = |allowed: &dyn Fn(i64) -> bool| {
        let allowed = |point: i64| allowed(point) && point <= gops.pictures;
        // An H.264 clip starts on a picture that opens a GOP: some near the one asked for are read from the file to
        // tell.
        let key = as_it_is
            .as_ref()
            .and_then(|cut| cut.nearest_beside(asked, !out_edge, beside, &allowed));
        points
            .iter()
            .copied()
            .filter(|point| allowed(*point))
            .chain(key)
            .min_by_key(|point| (point.saturating_sub(asked).abs(), *point))
    };
    let (new_start, new_end) = if out_edge {
        let end = nearest(&|point| point > old_start && point <= latest)
            .ok_or_else(|| "the clip has no GOP to keep".to_string())?;
        (old_start, end)
    } else {
        let start = nearest(&|point| point < old_end && point >= earliest)
            .ok_or_else(|| "the clip has no GOP to keep".to_string())?;
        (start, old_end)
    };
    let narrow = |frame: i64| u32::try_from(frame).map_err(|_| "the clip is too long".to_string());
    let trim = ClipTrim {
        start: narrow(new_start)?,
        // (A still clip keeps its end: it has no file's end to run to.)
        end: (still || new_end < gops.pictures)
            .then(|| narrow(new_end))
            .transpose()?,
    };
    set_trim(
        &mut session.project,
        (timeline, clip),
        (start, length),
        (trim, out_edge.then_some(new_end)),
    )?;
    // M6.1605: the end of the last clip drawn in from its black kept after it ([`trim_kept_black`]) takes the black off.
    if out_edge
        && clip.saturating_add(1) == spans.len()
        && let Some(found) = session.project.timeline_mut(timeline)
    {
        found.end_gap = 0;
    }
    // Its linked sound is cut as it is, and the sound of the clips after it moves up with them (M6.379). (The project
    // moves the chapters and the subtitles, M6.820.)
    let mapping: Vec<Option<usize>> = (0..before.len()).map(Some).collect();
    follow_video_edit(session, timeline, &before, &mapping)?;
    chapters_to_gops(session, timeline)?;
    Ok(object(&[
        ("start", Value::from(trim.start)),
        ("end", trim.end.map_or(Value::Null, Value::from)),
    ]))
}

/// M6.1605: the out edge of the last clip of `timeline` (clip 0 of a timeline of sound alone) with black kept after it
/// ([`disccraft_project::Timeline::end_gap`]) is the end of that black, as the end of a clip whose file no longer fills it
/// is in Encore CS6: let go at `time` past the clip's own end, the black is up to there (it cannot get longer); before it,
/// the clip is trimmed and the black goes (`None`: [`run_trim_video`] trims it). `spans`: the clips' places. The answer is
/// the clip's trim and `endGap`, the frames of black left.
fn trim_kept_black(
    session: &mut Session,
    timeline: TimelineId,
    (clip, spans): (usize, &[(AssetId, Tick, Tick)]),
    time: Tick,
) -> Option<Value> {
    let found = session.project.timeline(timeline)?;
    let kept = found.end_gap;
    if kept == 0 || clip.saturating_add(1) != spans.len().max(1) {
        return None;
    }
    let trim = found.video_trim(clip);
    let rate = session.project.settings.frame_rate();
    let video = spans.last().map_or(0, |(_, start, length)| {
        rate.frame_at(Tick(start.0.saturating_add(length.0)))
    });
    let asked = rate.frame_at(rate.snap_nearest(Tick(time.0.max(0))));
    if asked < video {
        return None;
    }
    let left = u32::try_from(asked.saturating_sub(video))
        .unwrap_or(u32::MAX)
        .min(kept);
    session.project.timeline_mut(timeline)?.end_gap = left;
    // M6.1619: and the black its sound keeps after it (the same shorter file's) ends there at the latest, as Encore CS6
    // trims a clip's picture and its sound together.
    if let Some((asset, start, _)) = spans.last() {
        let start = rate.frame_at(*start);
        let place = ClipPlace {
            asset: *asset,
            start,
            trim_start: trim.start,
            frames: video.saturating_sub(start),
        };
        linked_black_until(
            session,
            timeline,
            &place,
            video.saturating_add(i64::from(left)),
        );
    }
    let (start, end) = if spans.is_empty() {
        (Value::Null, Value::Null)
    } else {
        (
            Value::from(trim.start),
            trim.end.map_or(Value::Null, Value::from),
        )
    };
    Some(object(&[
        ("start", start),
        ("end", end),
        ("endGap", Value::from(left)),
    ]))
}

/// M6.1619: the black the sound linked to the video clip at `place` ([`is_linked`]) keeps after it ends at frame `until` of
/// `timeline` at the latest.
fn linked_black_until(session: &mut Session, timeline: TimelineId, place: &ClipPlace, until: i64) {
    let project = &session.project;
    let Some(found) = project.timeline(timeline) else {
        return;
    };
    let mut cut = Vec::new();
    for (index, track) in found.audio.iter().enumerate() {
        for (number, clip) in track.clips() {
            if clip.end_gap == 0 || !is_linked(place, &clip) {
                continue;
            }
            let Some(end) = disccraft_dvd::audio_clip_end_frame(project, &clip) else {
                continue;
            };
            if i64::from(end) <= until {
                continue;
            }
            let heard = disccraft_project::AudioClip { end_gap: 0, ..clip };
            let heard =
                disccraft_dvd::audio_clip_end_frame(project, &heard).map_or(until, i64::from);
            let end_gap = u32::try_from(until.saturating_sub(heard).max(0)).unwrap_or(u32::MAX);
            cut.push((
                index,
                number,
                disccraft_project::AudioClip { end_gap, ..clip },
            ));
        }
    }
    for (index, number, clip) in cut {
        if let Some(track) =
            (session.project.timeline_mut(timeline)).and_then(|found| found.audio.get_mut(index))
        {
            let _ = track.set_clip(number, clip);
        }
    }
}

/// Trims clip `clip` of `timeline`, which is at `place` on it (its start and its length), with its out point moved to a frame
/// of its file or, without one, its in point. M6.1307: as in Encore, the other clips stay where they are: the frames an
/// edge takes off become empty track in front of the clip or of the one after it, with the chapters on them gone (the
/// chapter on the clip's head goes to its new head), and an edge taken back takes that empty track (as far as there is).
/// M6.1348: the end of the last clip too: what is after it (in the black to the end of the sound, the subtitles or a
/// chapter past them) stays where it is, as in Encore CS6 (docs/encore-behavior.md 9.92). It moved with the end before.
fn set_trim(
    project: &mut disccraft_project::Project,
    (timeline, clip): (TimelineId, usize),
    place: (Tick, Tick),
    (trim, out): (ClipTrim, Option<i64>),
) -> Result<(), String> {
    let (start, length) = place;
    let rate = project.settings.frame_rate();
    let Some(found) = project.timeline(timeline) else {
        return Err(format!("timeline {} does not exist", timeline.0));
    };
    let old = found.video_trim(clip);
    let last = clip >= found.more_video.len();
    let (gap, next_gap) = (
        i64::from(found.video_gap(clip)),
        i64::from(found.video_gap(clip.saturating_add(1))),
    );
    let old_start = i64::from(old.start);
    let end_tick = Tick(start.0.saturating_add(length.0));
    let frames = |frames: i64| u32::try_from(frames.max(0)).unwrap_or(u32::MAX);
    match out {
        Some(new_end) if !last => {
            // The clip's end: what it takes off is empty track in front of the next clip, what it gives back comes off
            // that.
            let old_end = old_start.saturating_add(rate.frame_at(length));
            let by = old_end.saturating_sub(new_end);
            let kept = rate.tick_of(new_end.saturating_sub(old_start));
            let new_end_tick = Tick(start.0.saturating_add(kept.0));
            project
                .trim_timeline_video_in_place(
                    timeline,
                    (clip, trim),
                    (None, Some(frames(next_gap.saturating_add(by)))),
                    ((end_tick, new_end_tick), false),
                )
                .map_err(|error| error.to_string())
        }
        Some(new_end) => {
            // The last clip's end: the chapters on what it takes off go, and nothing else moves.
            let kept = rate.tick_of(new_end.saturating_sub(old_start));
            let new_end_tick = Tick(start.0.saturating_add(kept.0));
            project
                .trim_timeline_video_in_place(
                    timeline,
                    (clip, trim),
                    (None, None),
                    ((end_tick, new_end_tick), false),
                )
                .map_err(|error| error.to_string())
        }
        None => {
            // The clip's head: the picture stays where it is, the empty track in front of it longer or shorter.
            let by = i64::from(trim.start).saturating_sub(old_start);
            let new_head = Tick(start.0.saturating_add(rate.tick_of(by).0));
            project
                .trim_timeline_video_in_place(
                    timeline,
                    (clip, trim),
                    (Some(frames(gap.saturating_add(by))), None),
                    ((start, new_head), true),
                )
                .map_err(|error| error.to_string())
        }
    }
}

/// `project` with one edge of a clip of a timeline (its out point when the second of `edge` is set) at a frame of its file at
/// `path`, as far as something of the clip stays: only whether the file goes on the disc as it is is asked of it. When it
/// does once the edge is on the GOP nearest the frame, the edge is there. (An HD Blu-ray's clip is encoded where it cannot
/// be cut: the project as it is.) `place`: where the clip is on the timeline.
fn project_trimmed_to(
    project: &disccraft_project::Project,
    ((timeline, clip), place): ((TimelineId, usize), (Tick, Tick)),
    (frame, out_edge): (i64, bool),
    path: &std::path::Path,
) -> disccraft_project::Project {
    let cut_at = |frame: i64| {
        let mut planned = project.clone();
        let found = planned.timeline(timeline);
        let mut trim = found
            .map(|found| found.video_trim(clip))
            .unwrap_or_default();
        let frame = u32::try_from(frame.max(0)).unwrap_or(u32::MAX);
        if out_edge {
            trim.end = Some(frame.max(trim.start.saturating_add(1)));
        } else {
            let last = trim.end.map_or(u32::MAX, |end| end.saturating_sub(1));
            trim.start = frame.min(last);
        }
        // (The chapters move as they will: M6.1122 asks where they are. A clip that is not there is told of later.)
        let out = trim.end.filter(|_| out_edge).map(i64::from);
        let _ = set_trim(&mut planned, (timeline, clip), place, (trim, out));
        planned
    };
    // (M6.1321: and video an SD Blu-ray keeps HD.)
    let asset = project
        .timeline(timeline)
        .and_then(|found| found.videos().get(clip).copied());
    if asset.is_some_and(|asset| disccraft_dvd::encodes_asset(project, asset)) {
        return project.clone();
    }
    let cuts = disccraft_dvd::long_gop_cuts(project, path);
    let cuts_anywhere = cuts.is_some();
    let nearest = cuts
        .into_iter()
        .flatten()
        .min_by_key(|cut| (cut.saturating_sub(frame).abs(), *cut));
    // (M6.1122: on the frame itself where it starts a GOP, or is in one of the few long ones, which are converted.)
    let places = [cuts_anywhere.then_some(frame), nearest]
        .into_iter()
        .flatten();
    places
        .map(cut_at)
        .find(|planned| {
            let clip = planned
                .timeline(timeline)
                .and_then(|found| found.videos().get(clip).copied());
            clip.is_some_and(|asset| disccraft_dvd::asset_goes_as_is(planned, asset))
        })
        .unwrap_or_else(|| cut_at(frame))
}

/// Whether the video of `asset` is transcoded for the project's disc, a DVD or an SD Blu-ray (its MPEG-2 is made by
/// the build, so it is cut on any frame, and the GOPs of the file say nothing of it; M6.1321: not video an SD Blu-ray
/// keeps HD, which is an HD disc's).
fn transcoded_for_sd(project: &disccraft_project::Project, asset: AssetId) -> bool {
    !disccraft_dvd::encodes_asset(project, asset)
        && !disccraft_dvd::asset_goes_as_is(project, asset)
}

/// Where the GOPs of the video of `asset` at `path` start, in frames of the timeline, when it goes on the disc as it is: an
/// elementary stream's or a program stream's read from its headers, else (M6.780) those of a transport stream, or of a
/// program stream that starts in the middle of a GOP, on a DVD. (An HD Blu-ray's are found by
/// [`disccraft_dvd::bd_cut_points`].) M6.812: `None` for video that is converted for the disc, whose GOPs are not the
/// file's: a 25-frame MPEG-2 file on an NTSC disc was as long as its pictures make at 29.97.
fn gops_of(
    cache: &mut crate::gop::GopCache,
    project: &disccraft_project::Project,
    asset: AssetId,
    path: &std::path::Path,
) -> Option<std::sync::Arc<crate::gop::Gops>> {
    // (M6.1321: and video an SD Blu-ray keeps HD.)
    let hd = disccraft_dvd::encodes_asset(project, asset);
    let frame = match project.settings.standard {
        VideoStandard::Ntsc => 900_900,
        VideoStandard::Pal => 1_080_000,
    };
    // (Asked first: it is known for the file, and most files have none.)
    let asked = disccraft_transcode::asked_unread();
    let gops = cache.starts(path);
    // M6.1399: nor anything else of a file whose GOPs are still being read, for an edit that is put off (it is taken back).
    if gops.is_none() && (hd || disccraft_transcode::asked_unread() != asked) {
        return None;
    }
    if !disccraft_dvd::asset_goes_as_is(project, asset) {
        return None;
    }
    // (M6.1082: what was counted says nothing of how long the recording was paused.)
    let on_time = gops.is_some() && disccraft_dvd::is_put_on_time(path);
    let gops = if let Some(gops) = gops.filter(|_| !on_time) {
        gops.counted_in(frame)
    } else {
        if on_time && hd {
            return None;
        }
        let (starts, frames) =
            disccraft_dvd::container_gop_starts(path, project.settings.standard)?;
        std::sync::Arc::new(crate::gop::Gops {
            starts,
            frames,
            frame,
        })
    };
    // M6.1122: the few GOPs of a DVD's video that are converted get one wherever it is cut or has a chapter.
    let mut starts = disccraft_dvd::frames_anew(project, path);
    if starts.is_empty() {
        return Some(gops);
    }
    starts.extend(&gops.starts);
    starts.sort_unstable();
    starts.dedup();
    Some(std::sync::Arc::new(crate::gop::Gops {
        starts,
        frames: gops.frames,
        frame,
    }))
}

/// How many frames the video of `asset` at `path` plays: what the pictures of an MPEG-2 stream that goes on the disc as
/// it is are shown for, else its length at the disc's rate.
pub(crate) fn file_frames(
    session: &mut Session,
    asset: AssetId,
    path: &std::path::Path,
) -> Result<i64, String> {
    frames_of(&mut session.gops, &session.project, asset, path)
}

/// [`file_frames`] with the session's GOPs `cache` and its `project`.
fn frames_of(
    cache: &mut crate::gop::GopCache,
    project: &disccraft_project::Project,
    asset: AssetId,
    path: &std::path::Path,
) -> Result<i64, String> {
    // M6.1336: a still clip's picture has no length of its own: its clip is as long as it is trimmed to.
    if disccraft_dvd::is_still(project, asset) {
        return Ok(STILL_LONGEST);
    }
    // M6.1393: a QuickTime movie whose sound plays on after its pictures is as long as its sound, its last picture held, as
    // Encore CS6's clip of it is (docs/encore-behavior.md 9.103).
    if let Some(seconds) = disccraft_dvd::held_seconds(project, asset) {
        // `as` saturates; a clip's length is far inside the range.
        return Ok((seconds * project.settings.frame_rate().as_f64()).round() as i64);
    }
    if let Some(gops) = gops_of(cache, project, asset, path) {
        return Ok(gops.frames);
    }
    converted_frames(project, path)
}

/// M6.1336: the most frames a still clip can be trimmed to (Encore's still clip has no length of its own): ten hours at
/// 30 frames a second.
const STILL_LONGEST: i64 = 1_080_000;

/// The Still Duration a still clip is put on with when none is given, in seconds (Encore's Edit Still Duration).
const STILL_SECONDS: f64 = 6.0;

/// M6.1336: the frames of the still clip `params` ask for: `"stillSeconds"` (Encore's Still Duration, six seconds when it
/// is not given) at the disc's rate, at least one.
fn still_frames_param(project: &disccraft_project::Project, params: &Value) -> Result<u32, String> {
    let seconds = match params.get("stillSeconds") {
        None | Some(Value::Null) => STILL_SECONDS,
        Some(value) => value
            .as_f64()
            .filter(|seconds| seconds.is_finite() && *seconds > 0.0 && *seconds <= 36_000.0)
            .ok_or("\"stillSeconds\" must be a number of seconds above 0, up to 36000")?,
    };
    let frames = (seconds * project.settings.frame_rate().as_f64()).round();
    // (In range: at most ten hours of frames.)
    Ok((frames as u32).max(1))
}

/// How many frames the video at `path` plays when it is converted for the disc: its length at the disc's rate. (M6.1370:
/// only its length is asked: the whole probe asked again whether its sound can be had, from the head of the file, for
/// each clip of each timeline listed in the window, on every pass.)
fn converted_frames(
    project: &disccraft_project::Project,
    path: &std::path::Path,
) -> Result<i64, String> {
    let seconds = disccraft_transcode::probe_seconds(path).map_err(|error| error.to_string())?;
    // `as` saturates; a clip's length is far inside the range.
    Ok((seconds * project.settings.frame_rate().as_f64()).round() as i64)
}

/// The clips of the video track, in order: `{"clips": [{"asset", "start", "duration", "sourceStart"}],
/// "duration"}` (ticks; `sourceStart` is where in its file the clip starts playing).
fn run_clips(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let spans = clip_spans(session, timeline)?;
    // (M6.1335 / M6.1344: to the end of its sound, when that is later; M6.1348: or of its subtitles, or 12 frames after a
    // chapter left past them, as the disc's title.)
    let video = spans
        .last()
        .map_or(0, |(_, start, length)| start.0.saturating_add(length.0));
    let total = title_length(&session.project, timeline, Tick(video)).0;
    let rate = session.project.settings.frame_rate();
    let found = session.project.timeline(timeline);
    let clips: Vec<Value> = spans
        .iter()
        .enumerate()
        .map(|(clip, (asset, start, length))| {
            // Where in its file the clip starts playing (its trimmed in point).
            let source = found
                .map(|found| rate.tick_of(i64::from(found.video_trim(clip).start)).0)
                .unwrap_or(0);
            let mut fields = vec![
                ("asset", Value::from(asset.0)),
                ("start", Value::from(start.0)),
                ("duration", Value::from(length.0)),
                ("sourceStart", Value::from(source)),
            ];
            // M6.1336: a still clip, and how it fills the frame.
            if disccraft_dvd::is_still(&session.project, *asset) {
                let scale = found
                    .map(|found| found.still_scale(clip))
                    .unwrap_or_default();
                fields.push(("still", Value::Bool(true)));
                fields.push(("scale", Value::from(scale.as_str())));
            }
            object(&fields)
        })
        .collect();
    let mut answer = vec![
        ("clips", Value::Array(clips)),
        ("duration", Value::from(total)),
    ];
    // M6.1605: the black kept after the last clip.
    let kept = session
        .project
        .timeline(timeline)
        .map_or(0, |found| found.end_gap);
    if kept > 0 {
        answer.push(("endGap", Value::from(kept)));
    }
    Ok(object(&answer))
}

/// M6.1610: what [`gop_chapter_time`] found of each video of a timeline: its GOPs, else its frames, kept for the chapters
/// after it while the project does not change. Each chapter it took to its GOP after a trim, a move or a new clip asked
/// again of every clip (a second for a timeline of 60 clips and 60 chapters, where a file's GOPs go through all the clips of
/// the project).
#[derive(Default)]
struct ChapterFiles(
    std::collections::HashMap<
        AssetId,
        (
            Option<std::sync::Arc<crate::gop::Gops>>,
            Option<Result<i64, String>>,
        ),
    >,
);

/// Where a chapter asked for at `time` goes, as in Encore CS6: in a clip that is MPEG-2 used as it is, so that its GOPs
/// stay, the first frame of the last GOP at or before `time`, or of the next GOP when another chapter (not `moving`) is
/// already there (M6.1652: a moved one, the nearest GOP, [`GopPick::Moved`]). M6.1652: so also in an MPEG-1 or MPEG-2
/// file (an elementary or a program stream) that is converted, on the file's GOPs, as Encore's
/// ([`converted_mpeg_gops`]). Other clips are transcoded with a GOP starting at every chapter, so chapters in them stay
/// where they are put (M6.935: also when another clip of the timeline is used as it is, and the other way round: one
/// such clip left the chapters of all clips where they were put, and the disc had those of the others up to a quarter
/// of a second away), and so do the ones in the empty stretch in front of a clip, whose black is made with a GOP at
/// each of them too (M6.837). `files`: what is known of the timeline's videos (M6.1610: [`ChapterFiles`]).
fn gop_chapter_time(
    session: &mut Session,
    (timeline, files): (TimelineId, &mut ChapterFiles),
    time: Tick,
    moving: Option<usize>,
    pick: GopPick,
) -> Result<Tick, String> {
    let (project, cache) = (&session.project, &mut session.gops);
    let Some(found) = project.timeline(timeline) else {
        return Ok(time);
    };
    // M6.1610: and what each file's clips make of it is found once for all of them (as for their lengths, M6.1243).
    let _same = disccraft_dvd::ProjectLook::new(project);
    let rate = project.settings.frame_rate();
    let frame = rate.frame_at(rate.snap_nearest(time));
    // M6.1757: the other chapters, that one added `apart` keeps from (M6.1777: in the frames of the timeline's timecode).
    let apart = (pick == GopPick::Apart).then(|| {
        let others = (found.chapters.iter().enumerate())
            .filter(|(index, _)| Some(*index) != moving)
            .map(|(_, chapter)| chapter.time);
        Apart::new(timecode_rate(project, timeline), others)
    });
    // Where it goes where it is not put on a GOP.
    let as_put = |time: Tick| {
        apart
            .as_ref()
            .map_or(Ok(time), |apart| apart.put(time, rate))
    };
    // The places a chapter can go to: where each clip starts, and its GOPs.
    let mut starts = Vec::new();
    let mut offset = 0_i64;
    for (clip, video) in found.videos().into_iter().enumerate() {
        let Some(path) = project
            .assets
            .get(&video)
            .map(|asset| asset.media_file().into_owned())
        else {
            return as_put(time);
        };
        let known = (files.0).entry(video).or_insert_with(|| {
            let gops = gops_of(cache, project, video, &path)
                .or_else(|| converted_mpeg_gops(cache, project, video, &path));
            (gops, None)
        });
        let gops = known.0.clone();
        let empty = offset;
        offset = offset.saturating_add(i64::from(found.video_gap(clip)));
        if (empty..offset).contains(&frame) {
            return as_put(time);
        }
        let frames = match &gops {
            Some(gops) => gops.frames,
            None => {
                match (known.1).get_or_insert_with(|| frames_of(cache, project, video, &path)) {
                    Ok(frames) => *frames,
                    Err(_) => return as_put(time),
                }
            }
        };
        // Only the GOPs inside the clip's trim, counted from its in point.
        let trim = found.video_trim(clip);
        let first = i64::from(trim.start);
        let end = trim.end.map_or(frames, |end| i64::from(end).min(frames));
        let next = offset.saturating_add(end.saturating_sub(first).max(0));
        // (It starts one wherever it is cut: on an HD Blu-ray, after the pictures an open GOP shows first.)
        starts.push(offset);
        match gops {
            Some(gops) => starts.extend(
                gops.starts
                    .iter()
                    .filter(|start| **start > first && **start < end)
                    .map(|start| start.saturating_sub(first).saturating_add(offset)),
            ),
            None if (offset..next).contains(&frame) => {
                let Some(groups) = hd_mpeg2_groups(project, video, &path) else {
                    return as_put(time);
                };
                let within = groups
                    .into_iter()
                    .filter(|start| *start > first && *start < end);
                starts
                    .extend(within.map(|start| start.saturating_sub(first).saturating_add(offset)));
            }
            None => {}
        }
        offset = next;
    }
    // M6.1335: a timeline with no video (a sound-only one, whose black is made with a GOP at each chapter) takes a chapter
    // on any frame; M6.1344: so does the black after the video, up to the end of the sound.
    if starts.is_empty() || frame >= offset {
        return as_put(rate.tick_of(frame));
    }
    let taken = |frame: i64| {
        let at = rate.tick_of(frame);
        found
            .chapters
            .iter()
            .enumerate()
            .any(|(index, chapter)| Some(index) != moving && chapter.time == at)
    };
    let to = match pick {
        GopPick::AtOrBefore => crate::gop::chapter_frame(&starts, frame, taken),
        // M6.1757: and 0.4 seconds or more from the others. M6.1777, as Encore CS6's (docs/encore-behavior.md 9.164): the
        // GOP it goes to first (the next when the one at or before has a chapter) goes on to the next when it is near one.
        // (Only the one at or before went on, and that next was the last.)
        GopPick::Apart => {
            let near =
                |frame: i64| (apart.as_ref()).is_some_and(|apart| apart.near(rate.tick_of(frame)));
            crate::gop::apart_chapter_frame(&starts, frame, taken, near)
        }
        GopPick::Moved => crate::gop::moved_chapter_frame(&starts, frame, taken),
        GopPick::Nearest => {
            // Between the chapters beside it: they keep their order.
            let beside = |index: Option<usize>| {
                index
                    .and_then(|index| found.chapters.get(index))
                    .map(|chapter| rate.frame_at(chapter.time))
            };
            let after = beside(moving.and_then(|index| index.checked_sub(1)));
            let before = beside(moving.and_then(|index| index.checked_add(1)));
            let bounds = (after.unwrap_or(i64::MIN), before.unwrap_or(i64::MAX));
            crate::gop::nearest_chapter_frame(&starts, frame, bounds, taken)
        }
    };
    let refused = if apart.is_some() {
        CHAPTER_TOO_NEAR
    } else {
        CHAPTER_GOP_TAKEN
    };
    to.map(|frame| rate.tick_of(frame))
        .ok_or_else(|| refused.to_string())
}

/// M6.1757: how many frames of `rate` Encore CS6 keeps a chapter it adds from the others: M6.1777, the fewest as long as
/// 0.4 seconds or longer, in the frames of the timeline's timecode (docs/encore-behavior.md 9.163 and 9.164): 12 of 29.97,
/// 10 of 25 and of 23.976, 24 of 59.94 (20 of 50). (It was 12 of NTSC and 10 of PAL, the TV standard's, on every
/// timeline.)
fn chapter_apart_frames(rate: FrameRate) -> i64 {
    // 0.4 × num / den, up: (2 num + 5 den − 1) / (5 den).
    let (num, den) = (i128::from(rate.num), i128::from(rate.den));
    let five = den.saturating_mul(5);
    if num <= 0 || five <= 0 {
        return 1;
    }
    let up = num.saturating_mul(2).saturating_add(five - 1) / five;
    i64::try_from(up).unwrap_or(i64::MAX).max(1)
}

/// M6.1757: whether a chapter at `frame` is less than `apart` frames from one of those at `others`.
fn near_any(others: &[i64], frame: i64, apart: i64) -> bool {
    (others.iter()).any(|other| other.abs_diff(frame) < apart.unsigned_abs())
}

/// M6.1757: what a chapter added `"apart"` keeps from the other chapters ([`gop_chapter_time`]). M6.1777: 0.4 seconds in
/// the frames of the timeline's timecode ([`timecode_rate`], [`chapter_apart_frames`]), as Encore CS6 keeps them on a
/// timeline of each rate (docs/encore-behavior.md 9.164: 10 frames of a Blu-ray's 23.976, 24 of its 59.94): they were the
/// TV standard's frames, 12 of 29.97 (0.4004 seconds) on a 23.976 timeline too, and one put 12 of them after another went
/// between two frames of 23.976, shown on either.
struct Apart {
    /// The rate of the timeline's timecode.
    shown: FrameRate,
    /// How many of its frames it keeps from each other chapter.
    frames: i64,
    /// The frames (of `shown`) of the other chapters.
    others: Vec<i64>,
}

impl Apart {
    /// What one added to a timeline of timecodes of rate `shown` keeps from the chapters at `others`.
    fn new(shown: FrameRate, others: impl IntoIterator<Item = Tick>) -> Self {
        let frame = |time: Tick| shown.frame_at(shown.snap_nearest(time));
        Self {
            shown,
            frames: chapter_apart_frames(shown),
            others: others.into_iter().map(frame).collect(),
        }
    }

    /// The frame of the timeline's timecode nearest `time`.
    fn frame(&self, time: Tick) -> i64 {
        self.shown.frame_at(self.shown.snap_nearest(time))
    }

    /// Whether a chapter at `time` is less than 0.4 seconds from another one.
    fn near(&self, time: Tick) -> bool {
        near_any(&self.others, self.frame(time), self.frames)
    }

    /// M6.1757: where a chapter asked for at `time` goes where [`gop_chapter_time`] does not put it on a GOP: there, or,
    /// less than 0.4 seconds after another one, that far after it, else less than that before one, that far before it,
    /// as Encore CS6 adds one in a clip it transcodes (docs/encore-behavior.md 9.163); none ([`CHAPTER_TOO_NEAR`]) where
    /// that is less than 0.4 seconds from another one too. (M6.1777: on the frame of `rate`, the TV standard's, where a
    /// chapter goes, nearest it.)
    fn put(&self, time: Tick, rate: FrameRate) -> Result<Tick, String> {
        let (frame, apart) = (self.frame(time), self.frames);
        let before = (self.others.iter().copied())
            .filter(|other| *other <= frame && frame.saturating_sub(*other) < apart)
            .max();
        let after = (self.others.iter().copied())
            .filter(|other| *other > frame && other.saturating_sub(frame) < apart)
            .min();
        let to = match (before, after) {
            (Some(before), _) => before.saturating_add(apart),
            (None, Some(after)) => after.saturating_sub(apart),
            (None, None) => return Ok(time),
        };
        if to < 0 || near_any(&self.others, to, apart) {
            return Err(CHAPTER_TOO_NEAR.to_string());
        }
        Ok(rate.tick_of(rate.frame_at(rate.snap_nearest(self.shown.tick_of(to)))))
    }
}

/// The error of a chapter added or moved where the GOP it would go to has a chapter already ([`gop_chapter_time`]):
/// nothing was changed. M6.1652: the window says nothing of it when a chapter is moved, as Encore CS6, which leaves the
/// chapter where it was (docs/encore-behavior.md 9.150).
pub const CHAPTER_GOP_TAKEN: &str = "there is already a chapter at this GOP";

/// M6.1757: the error of a chapter added `"apart"` where it would go less than 0.4 seconds from another one
/// ([`gop_chapter_time`]): nothing was changed. The window says nothing of it, as Encore CS6 adds none there
/// (docs/encore-behavior.md 9.163).
pub const CHAPTER_TOO_NEAR: &str =
    "there is already a chapter less than 0.4 seconds from where this one would go";

/// Which GOP [`gop_chapter_time`] takes for a chapter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum GopPick {
    /// The one at or before it, or the next when that one is taken: a chapter added there (Encore CS6's; until
    /// M6.1652, also one moved).
    AtOrBefore,
    /// M6.1323: the nearest one: a chapter a clip came under, as Encore CS6's build moves it.
    Nearest,
    /// M6.1757: [`Self::AtOrBefore`], 0.4 seconds or more from the other chapters ([`Apart`]): a chapter added by the
    /// window's Add Chapter Point, as Encore CS6 adds one (docs/encore-behavior.md 9.163; M6.1777:
    /// [`crate::gop::apart_chapter_frame`], 9.164).
    Apart,
    /// M6.1652: the nearest one, or none when a chapter is already there: a chapter moved, as Encore CS6 puts one
    /// dragged by its marker or given a time in its Properties (docs/encore-behavior.md 9.150; it went where one is
    /// added before).
    Moved,
}

/// M6.1652: where the GOPs of the MPEG-1 or MPEG-2 video of `asset` at `path` start when the disc converts it, for
/// [`gop_chapter_time`] and (M6.1749) the Alt steps, [`gop_step`], only: Encore CS6 puts a chapter on the GOPs of such a
/// file (an elementary stream or a program stream, which it calls MPEG video) in a DVD and in a Blu-ray project alike,
/// also one set to be transcoded and one it is to transcode for the disc (an SD file in an HD Blu-ray project, an HD file
/// in a DVD project), but not those of a transport stream, H.264 or DV (docs/encore-behavior.md 9.150), and steps to
/// them (9.162). Only for a file at the disc's rate, counted in the timeline's frames as they are (frames of another
/// length are not measured), and not one whose pictures are put on by their times (M6.1082). Its length is the clip's
/// ([`frames_of`]); the GOPs [`gops_of`] has for video that goes on the disc as it is come first.
fn converted_mpeg_gops(
    cache: &mut crate::gop::GopCache,
    project: &disccraft_project::Project,
    asset: AssetId,
    path: &std::path::Path,
) -> Option<std::sync::Arc<crate::gop::Gops>> {
    let frame = match project.settings.standard {
        VideoStandard::Ntsc => 900_900,
        VideoStandard::Pal => 1_080_000,
    };
    let gops = cache.starts(path)?;
    if gops.frame != frame || disccraft_dvd::is_put_on_time(path) {
        return None;
    }
    let frames = frames_of(cache, project, asset, path).ok()?;
    Some(std::sync::Arc::new(crate::gop::Gops {
        starts: gops.starts.clone(),
        frames,
        frame,
    }))
}

/// M6.992: where the GOPs of the video of `asset` at `path` start, when that is HD MPEG-2 of a transport stream that goes on
/// an HD Blu-ray as it is, as [`gops_of`] has them for an elementary or a program stream.
fn hd_mpeg2_groups(
    project: &disccraft_project::Project,
    asset: AssetId,
    path: &std::path::Path,
) -> Option<Vec<i64>> {
    let format = disccraft_dvd::BdVideoFormat::of_path(project, path)?;
    if !disccraft_dvd::mpeg2_fits_bd(path, format)
        || !disccraft_dvd::asset_goes_as_is(project, asset)
    {
        return None;
    }
    let cuts = disccraft_dvd::bd_cut_points(project, path, &disccraft_dvd::cut_index_dir());
    cuts.ok()?.map(|cuts| cuts.groups())
}

/// M6.1308: where the monitor's Step Backward and Step Forward go with Alt held, as Encore CS6's do ("Hold Alt for
/// previous GOP" / "next GOP").
fn run_step_gop(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let time = timeline_time(session, params, timeline)?;
    if time < Tick::ZERO {
        return Err("a time on the timeline must not be negative".to_string());
    }
    let forward = match params.get("forward") {
        None | Some(Value::Null) => false,
        Some(value) => value
            .as_bool()
            .ok_or_else(|| "parameter \"forward\" must be true or false".to_string())?,
    };
    let to = gop_step(session, timeline, time, forward)?;
    Ok(object(&[(
        "time",
        to.map_or(Value::Null, |tick| Value::from(tick.0)),
    )]))
}

/// From the frame at `time`, the first frame of the next GOP (`forward`) or of the one before it, as Encore CS6's Step
/// Forward and Step Backward go with Alt held (M6.1749, docs/encore-behavior.md 9.162): where the frame at the playhead is
/// in a clip whose GOPs are known, MPEG-2 that goes on the disc as it is, or (as Encore's, which steps by the file's GOPs
/// before it is transcoded) an MPEG-1 or MPEG-2 file that is converted ([`converted_mpeg_gops`]). Forward, to the next
/// GOP inside a clip's trim, in the clips after it too: not to where a clip starts or ends (Encore's goes from the last
/// GOP of a clip to the second of the next, and from the last of the timeline nowhere). Back, to the GOP before it or
/// where a clip starts. `None` where there is none to go to, and where the frame at the playhead is in a clip whose GOPs
/// are not known (H.264, video converted from another rate), in the empty stretch in front of a clip, or past the end of
/// the video: the playhead stays, as Encore's (M6.1308 stepped a frame there, and went to where a clip ends).
fn gop_step(
    session: &mut Session,
    timeline: TimelineId,
    time: Tick,
    forward: bool,
) -> Result<Option<Tick>, String> {
    let found = session
        .project
        .timeline(timeline)
        .cloned()
        .ok_or_else(|| format!("timeline {} does not exist", timeline.0))?;
    let rate = session.project.settings.frame_rate();
    let frame = rate.frame_at(rate.snap_nearest(time));
    // Each clip: where it starts and ends on the timeline, and where its GOPs start in its file's frames, when known.
    let mut clips = Vec::new();
    let mut offset = 0_i64;
    for (clip, video) in found.videos().into_iter().enumerate() {
        offset = offset.saturating_add(i64::from(found.video_gap(clip)));
        let Some(path) = session
            .project
            .assets
            .get(&video)
            .map(|asset| asset.media_file().into_owned())
        else {
            return Ok(None);
        };
        let gops = gops_of(&mut session.gops, &session.project, video, &path)
            .or_else(|| converted_mpeg_gops(&mut session.gops, &session.project, video, &path));
        let frames = match &gops {
            Some(gops) => gops.frames,
            None => match file_frames(session, video, &path) {
                Ok(frames) => frames,
                Err(_) => return Ok(None),
            },
        };
        let trim = found.video_trim(clip);
        let first = i64::from(trim.start);
        let end = trim.end.map_or(frames, |end| i64::from(end).min(frames));
        let next = offset.saturating_add(end.saturating_sub(first).max(0));
        clips.push(StepClip {
            video,
            path,
            start: offset,
            end: next,
            first,
            last: end,
            gops: gops.map(|gops| gops.starts.clone()),
        });
        offset = next;
    }
    let Some(under) = clips
        .iter()
        .position(|clip| (clip.start..clip.end).contains(&frame))
    else {
        return Ok(None);
    };
    let order: Vec<usize> = if forward {
        (under..clips.len()).collect()
    } else {
        (0..=under).rev().collect()
    };
    for index in order {
        let Some(clip) = clips.get(index) else {
            return Ok(None);
        };
        // (An HD Blu-ray's transport stream's, found only for the clips stepped through.)
        let Some(starts) = clip
            .gops
            .clone()
            .or_else(|| hd_mpeg2_groups(&session.project, clip.video, &clip.path))
        else {
            return Ok(None);
        };
        let inside = starts
            .into_iter()
            .filter(|start| *start > clip.first && *start < clip.last)
            .map(|start| start.saturating_sub(clip.first).saturating_add(clip.start));
        let to = if forward {
            inside.filter(|point| *point > frame).min()
        } else {
            inside
                .chain([clip.start])
                .filter(|point| *point < frame)
                .max()
        };
        if let Some(to) = to {
            return Ok(Some(rate.tick_of(to)));
        }
    }
    Ok(None)
}

/// A clip of a timeline as [`gop_step`] steps through it, in frames.
struct StepClip {
    video: AssetId,
    path: std::path::PathBuf,
    /// Where it starts on the timeline, and where it ends.
    start: i64,
    end: i64,
    /// The frames of its file it plays: from `first` up to `last`.
    first: i64,
    last: i64,
    /// Where the GOPs of its file start (its frames), when they are known before an HD Blu-ray's are looked for.
    gops: Option<Vec<i64>>,
}

fn run_remove_chapter(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let chapter = req_usize(params, "chapter")?;

    session
        .project
        .remove_chapter(timeline, chapter)
        .map_err(|error| error.to_string())?;

    Ok(empty_object())
}

pub(super) fn run_move_chapter(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let chapter = req_usize(params, "chapter")?;
    let time = timeline_time(session, params, timeline)?;
    let time = time_on_timeline(session, timeline, time)?;
    let time = gop_chapter_time(
        session,
        (timeline, &mut ChapterFiles::default()),
        time,
        Some(chapter),
        GopPick::Moved,
    )?;

    let index = session
        .project
        .move_chapter(timeline, chapter, time)
        .map_err(|error| error.to_string())?;

    let new_index = u64::try_from(index).map_err(|_| "chapter index is too large".to_string())?;
    let mut result = object(&[("chapter", Value::from(new_index))]);
    add_plays_from(session, timeline, time, &mut result);
    Ok(result)
}

fn run_rename_chapter(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let chapter = req_usize(params, "chapter")?;
    let name = req_str(params, "name")?;

    session
        .project
        .rename_chapter(timeline, chapter, &name)
        .map_err(|error| error.to_string())?;

    Ok(empty_object())
}

/// Set a chapter's poster frame; without "time" / "timecode" (or with `"time": null`) it goes back to the
/// chapter's own frame.
fn run_set_poster_frame(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let chapter = req_usize(params, "chapter")?;
    let given = ["time", "timecode"]
        .iter()
        .any(|name| params.get(*name).is_some_and(|value| !value.is_null()));
    let poster = if given {
        let time = timeline_time(session, params, timeline)?;
        Some(time_on_timeline(session, timeline, time)?)
    } else {
        None
    };

    session
        .project
        .set_poster_frame(timeline, chapter, poster)
        .map_err(|error| error.to_string())?;

    Ok(empty_object())
}

fn run_set_end_action(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let target = req_link(params, "target")?;

    let Some(timeline) = session.project.timeline_mut(timeline) else {
        return Err(format!("timeline {} does not exist", timeline.0));
    };

    // M6.1256: the audio and subtitle it selects (Encore's Specify Link), when they are given.
    let streams = with_streams(timeline.end_action_streams, params)?;
    timeline.end_action = target;
    timeline.end_action_streams = streams;
    Ok(empty_object())
}

/// The chapter `chapter` (index) of `timeline`, to change.
fn chapter_mut(
    session: &mut Session,
    timeline: TimelineId,
    chapter: usize,
) -> Result<&mut disccraft_project::Chapter, String> {
    session
        .project
        .timeline_mut(timeline)
        .ok_or_else(|| format!("timeline {} does not exist", timeline.0))?
        .chapters
        .get_mut(chapter)
        .ok_or_else(|| format!("chapter {chapter} does not exist"))
}

/// M6.1310: where to go once a chapter has played (Encore's chapter End Action; not set plays on).
fn run_set_chapter_end_action(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let index = req_usize(params, "chapter")?;
    let target = req_link(params, "target")?;
    if !matches!(target, Link::NotSet) && !session.project.link_resolves(&target) {
        return Err("the end action's target does not exist".to_string());
    }
    let chapter = chapter_mut(session, timeline, index)?;
    let streams = with_streams(chapter.end_action_streams, params)?;
    chapter.end_action = target;
    chapter.end_action_streams = streams;
    Ok(empty_object())
}

/// M6.1310: where to go when the title a chapter's end action plays has finished (Encore's chapter Override).
fn run_set_chapter_override(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let index = req_usize(params, "chapter")?;
    let target = match params.get("target") {
        None | Some(Value::Null) => None,
        Some(_) => Some(req_link(params, "target")?).filter(|link| !matches!(link, Link::NotSet)),
    };
    if let Some(link) = &target
        && !session.project.link_resolves(link)
    {
        return Err("the override target does not exist".to_string());
    }
    let chapter = chapter_mut(session, timeline, index)?;
    chapter.override_streams = match target {
        Some(_) => with_streams(chapter.override_streams, params)?,
        None => LinkStreams::default(),
    };
    chapter.override_link = target;
    Ok(empty_object())
}

/// The parental level a title asks (M6.363): `null` the disc's, 0 none, 1 to 8.
pub(crate) fn parental_level_param(params: &Value) -> Result<Option<u8>, String> {
    match params.get("level") {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .and_then(|level| u8::try_from(level).ok())
            .filter(|level| *level <= 8)
            .map(Some)
            .ok_or_else(|| "parameter \"level\" must be null or 0 to 8".to_string()),
    }
}

/// The title's own parental level (M6.363).
fn run_set_parental_level(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let level = parental_level_param(params)?;
    let Some(found) = session.project.timeline_mut(timeline) else {
        return Err(format!("timeline {} does not exist", timeline.0));
    };
    found.parental_level = level;
    Ok(empty_object())
}

/// What plays in the title's place for a player below its parental level (M6.363).
fn run_set_parental_alternative(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let target = req_link(params, "target")?;
    if target
        == (Link::Timeline {
            id: timeline,
            chapter: 0,
        })
    {
        return Err("a title cannot play itself in its own place".to_string());
    }
    let Some(found) = session.project.timeline_mut(timeline) else {
        return Err(format!("timeline {} does not exist", timeline.0));
    };
    found.parental_alternative = target;
    Ok(empty_object())
}

/// M13.17: another video for a chapter, for players below a parental level (a DVD parental block); `level` null
/// takes it away.
fn run_set_parental_chapter(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let chapter = usize::try_from(req_u64(params, "chapter")?)
        .map_err(|_| "parameter \"chapter\" is too large".to_string())?;
    let level = match params.get("level") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_u64()
                .and_then(|level| u8::try_from(level).ok())
                .filter(|level| (2..=8).contains(level))
                .ok_or_else(|| "parameter \"level\" must be null or 2 to 8".to_string())?,
        ),
    };
    let alternative = match level {
        Some(_) => {
            let asset = AssetId(req_u64(params, "asset")?);
            match session.project.assets.get(&asset) {
                Some(found) if found.kind == disccraft_project::AssetKind::Video => Some(asset),
                Some(_) => return Err(format!("asset {} is not a video", asset.0)),
                None => return Err(format!("asset {} does not exist", asset.0)),
            }
        }
        None => None,
    };
    let Some(found) = session.project.timeline_mut(timeline) else {
        return Err(format!("timeline {} does not exist", timeline.0));
    };
    if chapter >= found.chapters.len() {
        // M6.604: the number shown counts from 1; a huge one stays itself (it added past the largest number).
        return Err(format!(
            "chapter {} does not exist",
            chapter.saturating_add(1)
        ));
    }
    found
        .parental_chapters
        .retain(|parental| parental.chapter != chapter);
    if let (Some(level), Some(alternative)) = (level, alternative) {
        if found.parental_chapters.len() >= disccraft_project::MAX_PARENTAL_CHAPTERS {
            return Err(format!(
                "a timeline has at most {} chapters with a parental alternative",
                disccraft_project::MAX_PARENTAL_CHAPTERS
            ));
        }
        found
            .parental_chapters
            .push(disccraft_project::ParentalChapter {
                chapter,
                level,
                alternative,
            });
        found
            .parental_chapters
            .sort_by_key(|parental| parental.chapter);
    }
    Ok(empty_object())
}

/// Where the remote's MENU key goes while the timeline plays (DVD: the title set's root menu).
fn run_set_menu_remote(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let target = req_link(params, "target")?;

    let Some(timeline) = session.project.timeline_mut(timeline) else {
        return Err(format!("timeline {} does not exist", timeline.0));
    };

    // M6.1262: the audio and subtitle it selects (Encore's Specify Link; a DVD's), when they are given.
    timeline.menu_remote_streams = with_streams(timeline.menu_remote_streams, params)?;
    timeline.menu_remote = target;
    Ok(empty_object())
}

/// Encore's timeline "Set Pop-up Menu" (M6.579): the Blu-ray pop-up menu the remote's Pop-up Menu key opens over the
/// title, a menu set as a Blu-ray pop-up menu (any of its pages names it; the first page is kept), or none (null).
fn run_set_popup_menu(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let menu = match params.get("menu") {
        None => return Err("parameter \"menu\" is required (a menu id or null)".to_string()),
        Some(Value::Null) => None,
        Some(value) => Some(disccraft_project::MenuId(value.as_u64().ok_or_else(
            || "parameter \"menu\" must be a menu id or null".to_string(),
        )?)),
    };
    let target = match menu {
        None => Link::NotSet,
        Some(menu) => {
            let Some(found) = session.project.menu(menu) else {
                return Err(format!("menu {} does not exist", menu.0));
            };
            if !found.popup {
                return Err(format!(
                    "menu {} is not set as a Blu-ray pop-up menu (the menu's Pop-up tab)",
                    menu.0
                ));
            }
            Link::Menu {
                id: session.project.menu_root(menu),
                button: None,
            }
        }
    };
    let Some(timeline) = session.project.timeline_mut(timeline) else {
        return Err(format!("timeline {} does not exist", timeline.0));
    };
    timeline.popup_menu = target;
    Ok(empty_object())
}

fn run_list(session: &mut Session, _params: &Value) -> CommandResult {
    let mut timelines = Vec::new();

    for timeline in session.project.timelines.values() {
        let mut chapters = Vec::new();

        for chapter in &timeline.chapters {
            let mut chapter_map = Map::new();
            chapter_map.insert("time".to_string(), Value::from(chapter.time.0));
            chapter_map.insert(
                "timecode".to_string(),
                Value::String(timecode_of(&session.project, timeline.id, chapter.time)),
            );
            chapter_map.insert("name".to_string(), Value::String(chapter.name.clone()));
            chapters.push(Value::Object(chapter_map));
        }

        let mut map = Map::new();
        map.insert("id".to_string(), Value::from(timeline.id.0));
        map.insert("name".to_string(), Value::String(timeline.name.clone()));
        map.insert("video".to_string(), Value::from(timeline.video.0));
        map.insert("chapters".to_string(), Value::Array(chapters));
        timelines.push(Value::Object(map));
    }

    Ok(Value::Array(timelines))
}

/// One colour of a colour set from its parameters: `[r, g, b]` and an opacity in percent.
fn subtitle_color(group: &Value, color: &str, opacity: &str) -> Result<SubtitleColor, String> {
    let channels = group
        .get(color)
        .and_then(Value::as_array)
        .filter(|channels| channels.len() == 3)
        .ok_or_else(|| format!("\"{color}\" must be [r, g, b]"))?;
    let mut rgb = [0_u8; 3];
    for (slot, channel) in rgb.iter_mut().zip(channels) {
        *slot = channel
            .as_u64()
            .and_then(|value| u8::try_from(value).ok())
            .ok_or_else(|| format!("\"{color}\" must be [r, g, b] of 0 to 255"))?;
    }
    let opacity = match group.get(opacity) {
        None | Some(Value::Null) => 100,
        Some(value) => value
            .as_u64()
            .and_then(|value| u8::try_from(value).ok())
            .filter(|value| *value <= 100)
            .ok_or_else(|| format!("\"{opacity}\" must be 0 to 100"))?,
    };
    Ok(SubtitleColor { rgb, opacity })
}

/// The name a colour set file says it is.
const COLOR_SET_FORMAT: &str = "disccraft.subtitleColorSet";
/// The largest colour set file read.
const MAX_COLOR_SET_BYTES: u64 = 64 * 1024;

/// The timeline or slideshow the parameters name (`"timeline"` or `"slideshow"`).
fn owner_of(params: &Value) -> Result<SubtitleSetHolder, String> {
    if let Some(id) = params.get("timeline").and_then(Value::as_u64) {
        return Ok(SubtitleSetHolder::Timeline(TimelineId(id)));
    }
    req_u64(params, "slideshow")
        .map(SubtitleSetHolder::Slideshow)
        .map_err(|_| "give \"timeline\" or \"slideshow\"".to_string())
}

/// The colour set of the timeline or slideshow the parameters name (`"timeline"` or `"slideshow"`).
fn owner_colors(session: &Session, params: &Value) -> Result<SubtitleColorSet, String> {
    if let Some(id) = params.get("timeline").and_then(Value::as_u64) {
        return session
            .project
            .timeline(TimelineId(id))
            .map(|timeline| {
                session
                    .project
                    .subtitle_colors_or_default(timeline.subtitle_colors)
            })
            .ok_or_else(|| format!("timeline {id} does not exist"));
    }
    let id = req_u64(params, "slideshow")
        .map_err(|_| "give \"timeline\" or \"slideshow\"".to_string())?;
    session
        .project
        .slideshow(id)
        .map(|slideshow| {
            session
                .project
                .subtitle_colors_or_default(slideshow.subtitle_colors)
        })
        .ok_or_else(|| format!("slideshow {id} does not exist"))
}

/// Whether `path` names DiscCraft's own colour set file (`.dccolors`, M6.226) rather than Encore's.
fn is_own_color_set_file(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|extension| extension.eq_ignore_ascii_case("dccolors"))
}

/// Writes a timeline's or a slideshow's subtitle colour set to a file (Encore: the export button of the Timeline
/// Color Set dialog), to be read into another timeline, slideshow or project. M6.1329: Encore's colour set file
/// (`.cs`, the Menu Color Set dialog's of M6.1318, with `"name"` as the name in it); DiscCraft's own JSON file (M6.226)
/// when the path ends in `.dccolors`.
fn run_export_color_set(session: &mut Session, params: &Value) -> CommandResult {
    let path = req_str(params, "path")?;
    let set = owner_colors(session, params)?;
    if !is_own_color_set_file(&path) {
        let name = crate::params::opt_str(params, "name")?.unwrap_or_default();
        let text = disccraft_project::encore_subtitle_color_set_file(&set, &name);
        std::fs::write(&path, text).map_err(|error| format!("{path}: {error}"))?;
        return Ok(object(&[("path", Value::String(path))]));
    }
    let groups: Vec<Value> = set
        .groups
        .iter()
        .map(|group| {
            let mut entry = vec![
                ("fill", serde_json::json!(group.fill.rgb)),
                ("fillOpacity", Value::from(group.fill.opacity)),
                ("stroke", serde_json::json!(group.stroke.rgb)),
                ("strokeOpacity", Value::from(group.stroke.opacity)),
            ];
            if let Some(color) = group.antialias {
                entry.push(("antialias", serde_json::json!(color.rgb)));
                entry.push(("antialiasOpacity", Value::from(color.opacity)));
            }
            object(&entry)
        })
        .collect();
    let file = object(&[
        ("format", Value::String(COLOR_SET_FORMAT.to_owned())),
        ("version", Value::from(1)),
        ("groups", Value::Array(groups)),
    ]);
    let text = serde_json::to_string_pretty(&file).map_err(|error| error.to_string())?;
    std::fs::write(&path, text).map_err(|error| format!("{path}: {error}"))?;
    Ok(object(&[("path", Value::String(path))]))
}

/// Reads a colour set file into a timeline or a slideshow (Encore: the import button of the Timeline Color Set
/// dialog). M6.1329: Encore's colour set file (`.cs`) or DiscCraft's own from before (`.dccolors`), told apart by what
/// the file holds. As in Encore (and its Menu Color Set dialog, M6.1318), the set also joins the project's named sets
/// under the file's name (not the name in the file), and the timeline or slideshow goes on it (M6.1382: it is shared,
/// as in Encore); when a set has that name already, the timeline or slideshow takes the colours as its own and the
/// answer says so (`"taken"`), for the set to be kept under another name.
fn run_import_color_set(session: &mut Session, params: &Value) -> CommandResult {
    let path = req_str(params, "path")?;
    let size = std::fs::metadata(&path)
        .map_err(|error| format!("{path}: {error}"))?
        .len();
    if size > MAX_COLOR_SET_BYTES {
        return Err(format!("{path}: not a colour set file (too large)"));
    }
    let text = std::fs::read_to_string(&path).map_err(|error| format!("{path}: {error}"))?;
    let colors = if disccraft_project::is_xml_color_set(&text) {
        disccraft_project::read_encore_subtitle_color_set(&text)
            .map_err(|error| format!("{path}: {error}"))?
    } else {
        let file: Value =
            serde_json::from_str(&text).map_err(|_| format!("{path}: not a colour set file"))?;
        if file.get("format").and_then(Value::as_str) != Some(COLOR_SET_FORMAT) {
            return Err(format!("{path}: not a colour set file"));
        }
        color_set_param(&file)?.ok_or_else(|| format!("{path}: no colour groups"))?
    };
    let holder = owner_of(params)?;
    // There, before a set is kept for it.
    let _ = owner_colors(session, params)?;
    let name = std::path::Path::new(&path)
        .file_stem()
        .map(|stem| stem.to_string_lossy().trim().to_owned())
        .unwrap_or_default();
    // M6.1570: and the names the caller lists other sets by.
    let reserved = match crate::params::opt_value(params, "reserved") {
        None => false,
        Some(Value::Array(names)) => names.iter().any(|other| other.as_str() == Some(&name)),
        Some(_) => return Err("parameter \"reserved\" must be an array of names".to_string()),
    };
    let taken = reserved || session.project.subtitle_color_sets.contains_key(&name);
    // A name too long, or a project with as many sets as it keeps: the colours only.
    let saved = !name.is_empty()
        && !taken
        && session
            .project
            .save_subtitle_color_set(&name, colors)
            .is_ok();
    if saved {
        session
            .project
            .use_named_subtitle_set(holder, &name, None)
            .map_err(|error| error.to_string())?;
    } else {
        // Its own colours: not the set's it was on.
        session.project.leave_named_subtitle_set(holder);
        set_owner_colors(session, params, Some(colors))?;
    }
    Ok(object(&[
        ("name", Value::String(name)),
        ("saved", Value::Bool(saved)),
        ("taken", Value::Bool(taken)),
    ]))
}

/// Gives the timeline or slideshow the parameters name a colour set.
fn set_owner_colors(
    session: &mut Session,
    params: &Value,
    colors: Option<SubtitleColorSet>,
) -> Result<(), String> {
    if let Some(id) = params.get("timeline").and_then(Value::as_u64) {
        return session
            .project
            .set_timeline_subtitle_colors(TimelineId(id), colors)
            .map_err(|error| error.to_string());
    }
    let id = req_u64(params, "slideshow")
        .map_err(|_| "give \"timeline\" or \"slideshow\"".to_string())?;
    session
        .project
        .set_slideshow_subtitle_colors(id, colors)
        .map_err(|error| error.to_string())
}

/// Keeps a timeline's or a slideshow's colours in the project under a name (Encore: New in the Timeline Color
/// Set dialog), and puts it on that set (M6.1382: as Encore's New, which chooses the new set).
fn run_save_color_set(session: &mut Session, params: &Value) -> CommandResult {
    let name = req_str(params, "name")?;
    let set = owner_colors(session, params)?;
    let holder = owner_of(params)?;
    session
        .project
        .save_subtitle_color_set(&name, set)
        .map_err(|error| error.to_string())?;
    session
        .project
        .use_named_subtitle_set(holder, &name, None)
        .map_err(|error| error.to_string())?;
    Ok(empty_object())
}

/// Puts a timeline or a slideshow on a named set of the project (M6.1382: shared, as in Encore: changing its colours
/// for one changes them for every timeline and slideshow on it). It took a copy of the set's colours.
fn run_apply_color_set(session: &mut Session, params: &Value) -> CommandResult {
    let name = req_str(params, "name")?;
    let holder = owner_of(params)?;
    session
        .project
        .use_named_subtitle_set(holder, &name, None)
        .map_err(|error| error.to_string())?;
    Ok(empty_object())
}

/// Takes a named colour set out of the project (Encore: Delete in the Timeline Color Set dialog). M6.1382: the
/// timelines and slideshows on it go to the Timeline Default, as in Encore.
fn run_delete_color_set(session: &mut Session, params: &Value) -> CommandResult {
    let name = req_str(params, "name")?;
    session
        .project
        .remove_subtitle_color_set(&name)
        .map_err(|error| error.to_string())?;
    Ok(empty_object())
}

/// The `"groups"` of a colour set command: three groups of a fill and a stroke, or `null` for the default set.
pub(crate) fn color_set_param(params: &Value) -> Result<Option<SubtitleColorSet>, String> {
    let colors = match params.get("groups") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let groups = value
                .as_array()
                .filter(|groups| groups.len() == 3)
                .ok_or_else(|| "\"groups\" must be three groups or null".to_string())?;
            let mut set = SubtitleColorSet::default();
            for (slot, group) in set.groups.iter_mut().zip(groups) {
                *slot = SubtitleGroup {
                    fill: subtitle_color(group, "fill", "fillOpacity")?,
                    stroke: subtitle_color(group, "stroke", "strokeOpacity")?,
                    // Left out: made from the fill and the stroke.
                    antialias: match group.get("antialias") {
                        None | Some(Value::Null) => None,
                        Some(_) => Some(subtitle_color(group, "antialias", "antialiasOpacity")?),
                    },
                };
            }
            Some(set)
        }
    };
    Ok(colors)
}

/// M6.1320: with `"timelineDefault": true`, `colors` (when given) become the project's Timeline Default, which every
/// timeline and slideshow without a set of its own shows, and the owner goes on it (`None`: no set of its own), as
/// Encore's Timeline Default changes for all when it is changed with it chosen. Otherwise `colors` are the owner's own.
pub(crate) fn own_or_shared_colors(
    session: &mut Session,
    params: &Value,
    colors: Option<SubtitleColorSet>,
) -> Result<Option<SubtitleColorSet>, String> {
    if !crate::params::opt_bool(params, "timelineDefault")?.unwrap_or(false) {
        return Ok(colors);
    }
    if colors.is_some() {
        session
            .project
            .set_timeline_default_colors(colors)
            .map_err(|error| error.to_string())?;
    }
    Ok(None)
}

/// The timeline colour set (Encore's Edit Timeline Color Set): three groups of a fill and a stroke; `null` goes
/// back to the project's Timeline Default, which `"timelineDefault": true` changes (M6.1320).
fn run_set_subtitle_colors(session: &mut Session, params: &Value) -> CommandResult {
    let id = TimelineId(req_u64(params, "timeline")?);
    let colors = color_set_param(params)?;
    if session.project.timeline(id).is_none() {
        return Err(format!("timeline {} does not exist", id.0));
    }
    let colors = own_or_shared_colors(session, params, colors)?;
    session
        .project
        .set_timeline_subtitle_colors(id, colors)
        .map_err(|error| error.to_string())?;
    Ok(empty_object())
}

/// The colour group (1 to 3) a subtitle track's subtitles use.
fn run_set_subtitle_group(session: &mut Session, params: &Value) -> CommandResult {
    let id = TimelineId(req_u64(params, "timeline")?);
    let track = req_usize(params, "track")?;
    let group = req_u64(params, "group")?
        .checked_sub(1)
        .and_then(|group| u8::try_from(group).ok())
        .ok_or_else(|| "\"group\" must be 1 to 3".to_string())?;
    session
        .project
        .set_subtitle_track_group(id, track, group)
        .map_err(|error| error.to_string())?;
    Ok(empty_object())
}

/// The sequences of a FilmCraft project and how many markers each has (for choosing one to take chapters from).
fn run_filmcraft_sequences(_session: &mut Session, params: &Value) -> CommandResult {
    let path = req_str(params, "path")?;
    let sequences = disccraft_film::read_sequences(std::path::Path::new(&path))
        .map_err(|error| error.to_string())?;
    let list: Vec<Value> = sequences
        .iter()
        .map(|sequence| {
            let chapters = sequence
                .markers
                .iter()
                .filter(|marker| marker.chapter)
                .count();
            object(&[
                ("id", Value::from(sequence.id)),
                ("name", Value::String(sequence.name.clone())),
                ("duration", Value::from(sequence.duration.0)),
                ("markers", Value::from(sequence.markers.len())),
                ("chapterMarkers", Value::from(chapters)),
            ])
        })
        .collect();
    Ok(object(&[("sequences", Value::Array(list))]))
}

/// The most chapters a title holds.
const MAX_CHAPTERS: usize = 99;

/// Chapter points from a FilmCraft sequence's markers (Encore makes chapters of Premiere Pro's chapter markers):
/// the chapter markers, or every marker with `"all": true`, each snapped to a GOP start like a chapter added by
/// hand and named after the marker. A marker at the very start names the first chapter. Markers past the end of
/// the timeline, on a taken place, or beyond 99 chapters are left out and counted.
/// Adds the chapters the timeline's video files carry (Matroska chapters, an MP4's chapter track) as chapter
/// points, each where it falls in its clip; a chapter at a clip's very start names the chapter that is there.
/// Returns how many were added and how many were left out (outside the clip's used part, on a point that is
/// there already, past the 99).
fn source_chapters(session: &mut Session, timeline: TimelineId) -> Result<(u64, u64), String> {
    const TICKS_PER_SECOND: f64 = 254_016_000_000.0;
    // M6.668: the clips' lengths only when a file carries chapters (a file's chapters are in its header; an MPEG-2
    // stream's length is its pictures, counted by reading it through, which a new timeline of one waited for).
    let carries = session.project.timeline(timeline).is_some_and(|found| {
        found.videos().iter().any(|asset| {
            session.project.assets.get(asset).is_some_and(|asset| {
                !disccraft_transcode::file_chapters(&asset.media_file()).is_empty()
            })
        })
    });
    if !carries {
        return Ok((0, 0));
    }
    let spans = clip_spans(session, timeline)?;
    let rate = session.project.settings.frame_rate();
    let (mut added, mut skipped) = (0_u64, 0_u64);
    for (clip, (asset, start, length)) in spans.into_iter().enumerate() {
        let Some((path, trim)) = session.project.timeline(timeline).and_then(|found| {
            let asset = session.project.assets.get(&asset)?;
            Some((asset.media_file().into_owned(), found.video_trim(clip)))
        }) else {
            continue;
        };
        // Where the clip's used part starts in its file.
        let source_in = rate.tick_of(i64::from(trim.start));
        for (seconds, title) in disccraft_transcode::file_chapters(&path) {
            // `as` saturates; a chapter's time is far inside the range.
            let in_file = Tick((seconds * TICKS_PER_SECOND) as i64);
            let offset = in_file.0.saturating_sub(source_in.0);
            let name = (!title.is_empty()).then_some(title);
            if offset < 0 || offset >= length.0 {
                skipped = skipped.saturating_add(1);
                continue;
            }
            let at = Tick(start.0.saturating_add(offset));
            if at <= Tick::ZERO {
                // The first chapter is always at the start: the file's chapter gives it its name.
                if let Some(name) = name {
                    let _ = session.project.rename_chapter(timeline, 0, &name);
                }
                continue;
            }
            let count = session
                .project
                .timeline(timeline)
                .map_or(0, |found| found.chapters.len());
            if count >= MAX_CHAPTERS {
                skipped = skipped.saturating_add(1);
                continue;
            }
            let time = gop_chapter_time(
                session,
                (timeline, &mut ChapterFiles::default()),
                at,
                None,
                GopPick::AtOrBefore,
            )?;
            match session.project.add_chapter(timeline, time, name) {
                Ok(_) => added = added.saturating_add(1),
                Err(_) => skipped = skipped.saturating_add(1),
            }
        }
    }
    Ok((added, skipped))
}

fn run_import_source_chapters(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    // "replace": the chapter points there are go first (Encore's Update Markers from Source (Replace All
    // Markers)); the first chapter, at the start, always stays.
    let replace = matches!(params.get("replace"), Some(Value::Bool(true)));
    if replace {
        let count = session
            .project
            .timeline(timeline)
            .ok_or_else(|| format!("timeline {} does not exist", timeline.0))?
            .chapters
            .len();
        for at in (1..count).rev() {
            session
                .project
                .remove_chapter(timeline, at)
                .map_err(|error| error.to_string())?;
        }
    }
    let (added, skipped) = source_chapters(session, timeline)?;
    if replace && added == 0 {
        // Nothing to put in their place: the command fails, and the chapter points stay as they were.
        return Err(
            "the source has no chapter markers to replace the chapter points with".to_string(),
        );
    }
    Ok(object(&[
        ("added", Value::from(added)),
        ("skipped", Value::from(skipped)),
    ]))
}

fn run_import_filmcraft_markers(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let path = req_str(params, "path")?;
    let wanted = opt_str(params, "sequence")?;
    let all = params.get("all").and_then(Value::as_bool).unwrap_or(false);

    let (timeline_name, video_name) = {
        let found = session
            .project
            .timeline(timeline)
            .ok_or_else(|| format!("timeline {} does not exist", timeline.0))?;
        let video = session
            .project
            .assets
            .get(&found.video)
            .map(|asset| asset.name.clone())
            .unwrap_or_default();
        (found.name.clone(), video)
    };
    let sequences = disccraft_film::read_sequences(std::path::Path::new(&path))
        .map_err(|error| error.to_string())?;
    let sequence = disccraft_film::choose_sequence(
        &sequences,
        wanted.as_deref(),
        &[timeline_name.as_str(), video_name.as_str()],
    )
    .ok_or_else(|| {
        let names: Vec<&str> = sequences.iter().map(|s| s.name.as_str()).collect();
        match &wanted {
            Some(wanted) => format!("the project has no sequence \"{wanted}\""),
            None if names.is_empty() => "the project has no sequences".to_string(),
            None => format!("choose a sequence: {}", names.join(", ")),
        }
    })?;

    let end = clip_spans(session, timeline)?
        .last()
        .map_or(Tick::ZERO, |(_, start, length)| {
            Tick(start.0.saturating_add(length.0))
        });
    let (mut added, mut skipped) = (0_u64, 0_u64);
    for marker in sequence
        .markers
        .iter()
        .filter(|marker| all || marker.chapter)
    {
        if marker.time <= Tick::ZERO {
            // The first chapter is always at the start: the marker gives it its name.
            if marker.time == Tick::ZERO && !marker.name.is_empty() {
                session
                    .project
                    .rename_chapter(timeline, 0, &marker.name)
                    .map_err(|error| error.to_string())?;
            }
            continue;
        }
        let count = session
            .project
            .timeline(timeline)
            .map_or(0, |found| found.chapters.len());
        if marker.time >= end || count >= MAX_CHAPTERS {
            skipped = skipped.saturating_add(1);
            continue;
        }
        let time = gop_chapter_time(
            session,
            (timeline, &mut ChapterFiles::default()),
            marker.time,
            None,
            GopPick::AtOrBefore,
        )?;
        let name = (!marker.name.is_empty()).then(|| marker.name.clone());
        match session.project.add_chapter(timeline, time, name) {
            Ok(_) => added = added.saturating_add(1),
            Err(_) => skipped = skipped.saturating_add(1),
        }
    }
    Ok(object(&[
        ("sequence", Value::String(sequence.name.clone())),
        ("added", Value::from(added)),
        ("skipped", Value::from(skipped)),
    ]))
}

fn run_add_subtitle_track(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let asset = AssetId(req_u64(params, "asset")?);
    // M6.1533: without a language, the one at the end of the file's name (`movie.en.srt`), as the window's import
    // takes it (the track had none: the disc named no language). A VobSub's streams keep their own.
    let named = || {
        let path = std::path::Path::new(&session.project.assets.get(&asset)?.path);
        let is_idx = path
            .extension()
            .is_some_and(|ending| ending.eq_ignore_ascii_case("idx"));
        (!is_idx)
            .then(|| super::subtitle::subtitle_language_from_name(path))
            .flatten()
    };
    let language = match opt_str(params, "language")? {
        Some(language) => language,
        None => named().unwrap_or_default(),
    };
    let stream = opt_u64(params, "stream")?;
    // M6.1333: the import dialog's side and text frame; M6.1475: and its place from the top.
    let look = super::subtitle::import_look(params)?;
    let streams = match session.project.assets.get(&asset) {
        Some(a) if a.kind == AssetKind::Subtitle => {
            subtitle_streams(std::path::Path::new(&a.path), stream, &language)?
        }
        Some(_) => {
            return Err(format!(
                "asset {} is not a subtitle asset (.srt, .vtt, .txt, .idx or .sup)",
                asset.0
            ));
        }
        None => return Err(format!("asset {} does not exist", asset.0)),
    };
    let Some(timeline) = session.project.timeline_mut(timeline) else {
        return Err(format!("timeline {} does not exist", timeline.0));
    };
    let first = timeline.subtitles.len();
    let room = MAX_SUBTITLE_TRACKS.saturating_sub(first);
    if room == 0 {
        return Err("a timeline holds at most 32 subtitle tracks".to_string());
    }
    let tracks = streams
        .into_iter()
        .take(room)
        .map(|(stream, language)| SubtitleTrack {
            asset,
            stream,
            language,
            group: 0,
            spans: Vec::new(),
        });
    timeline.subtitles.extend(tracks);
    let added = timeline.subtitles.len().saturating_sub(first);
    let timeline = timeline.id;
    if added == 1 && (look.0.is_some() || look.1.is_some() || look.2.is_some()) {
        place_imported_subtitles(session, (timeline, first), look)?;
    }
    Ok(object(&[
        ("track", Value::from(first)),
        ("tracks", Value::from(added)),
    ]))
}

/// M6.1333: gives the text subtitles that subtitle track `track` of `timeline` reads from its file, those without a place
/// of their own (an SRT's `{\an}`, an ASS style's), the side, the text frame and (M6.1475) the place from the top `look`
/// gives (each given or not), as Encore's import dialog places what it imports (at first left aligned in a frame a tenth
/// of the picture in from each edge, at the bottom). The subtitles are kept in the project then (Encore copies what it imports into its project): on the asset
/// when no other track shows it, else on a copy of it for this track
/// ([`disccraft_project::Project::own_subtitle_asset`]), so that the subtitles the project already has stay as they are.
/// Subtitles the project keeps already (edited ones, picture scripts), a file that cannot be read, and one whose
/// subtitles all have a place of their own or are pictures, are left as they are.
fn place_imported_subtitles(
    session: &mut Session,
    (timeline, track): (TimelineId, usize),
    look: super::subtitle::ImportLook,
) -> Result<(), String> {
    let Some(shown) = session
        .project
        .timeline(timeline)
        .and_then(|found| found.subtitles.get(track))
        .map(|found| found.asset)
    else {
        return Ok(());
    };
    let Some(asset) = session
        .project
        .assets
        .get(&shown)
        .filter(|asset| asset.cues.is_none())
    else {
        return Ok(());
    };
    let Ok(mut cues) = super::subtitle::file_cues(asset, &session.project.settings) else {
        return Ok(());
    };
    if !super::subtitle::place_unplaced(&mut cues, look) {
        return Ok(());
    }
    let shows = session
        .project
        .timelines
        .values()
        .flat_map(|found| &found.subtitles)
        .filter(|other| other.asset == shown)
        .count();
    if shows > 1 {
        let _ = session
            .project
            .own_subtitle_asset((timeline, track), cues)
            .map_err(|error| error.to_string())?;
    } else if let Some(asset) = session.project.assets.get_mut(&shown) {
        asset.cues = Some(cues);
    }
    Ok(())
}

/// M6.834: the subtitle streams of the file `path` that a new track is made for, each with its language: the one
/// asked for, else every one of a VobSub with several. A file with one is `language`'s; of several, each is in the
/// language that the file gives it (`language` when it gives none).
fn subtitle_streams(
    path: &std::path::Path,
    stream: Option<u64>,
    language: &str,
) -> Result<Vec<(u8, String)>, String> {
    let is_idx = path
        .extension()
        .is_some_and(|ending| ending.eq_ignore_ascii_case("idx"));
    let streams = if is_idx {
        disccraft_dvd::vobsub_streams(path)
    } else {
        Vec::new()
    };
    let Some(asked) = stream else {
        return Ok(match streams.len() {
            0 | 1 => vec![(
                streams.first().map_or(0, |(number, _)| *number),
                language.to_owned(),
            )],
            _ => streams
                .into_iter()
                .map(|(number, own)| (number, own.unwrap_or_else(|| language.to_owned())))
                .collect(),
        });
    };
    let found = streams
        .into_iter()
        .find(|(number, _)| u64::from(*number) == asked);
    match found {
        Some((number, own)) if language.is_empty() => Ok(vec![(number, own.unwrap_or_default())]),
        Some((number, _)) => Ok(vec![(number, language.to_owned())]),
        None if asked == 0 => Ok(vec![(0, language.to_owned())]),
        None => Err(format!("the file has no subtitle stream {asked}")),
    }
}

/// M6.1268: Encore's Edit ▸ Duplicate in the Timeline panel ("Duplicate Track"): a copy of subtitle track `track`
/// (the one the Monitor shows there) goes after the last one, showing the same clips in the same language and colour
/// group. The two share the subtitle file until one is edited (M6.1242 gives the edited track a copy of its own).
fn run_duplicate_subtitle_track(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let track = req_usize(params, "track")?;
    let Some(timeline) = session.project.timeline_mut(timeline) else {
        return Err(format!("timeline {} does not exist", timeline.0));
    };
    let Some(copy) = timeline.subtitles.get(track).cloned() else {
        return Err(format!("subtitle track {track} does not exist"));
    };
    if timeline.subtitles.len() >= MAX_SUBTITLE_TRACKS {
        return Err("a timeline holds at most 32 subtitle tracks".to_string());
    }
    timeline.subtitles.push(copy);
    Ok(object(&[(
        "track",
        Value::from(timeline.subtitles.len().saturating_sub(1)),
    )]))
}

fn run_remove_subtitle_track(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let track = req_usize(params, "track")?;
    let Some(timeline) = session.project.timeline_mut(timeline) else {
        return Err(format!("timeline {} does not exist", timeline.0));
    };
    if track >= timeline.subtitles.len() {
        return Err(format!("subtitle track {track} does not exist"));
    }
    timeline.subtitles.remove(track);
    Ok(object(&[]))
}

fn run_add_audio_track(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let asset = AssetId(req_u64(params, "asset")?);
    let language = opt_str(params, "language")?;
    let stream = opt_u64(params, "stream")?.unwrap_or(0);

    let (asset_id, asset_kind, path) = match session.project.assets.get(&asset) {
        Some(asset) => (asset.id, asset.kind, asset.path.clone()),
        None => return Err(format!("asset {} does not exist", asset.0)),
    };

    // An audio file, or a video file's own sound (Encore lays a video's picture and sound out as separate tracks).
    match asset_kind {
        AssetKind::Audio => {}
        AssetKind::Video => {
            let has_audio = disccraft_transcode::probe_video(std::path::Path::new(&path))
                .is_ok_and(|probe| probe.has_audio);
            if !has_audio {
                // (M6.1152: of sound that does not decode, what it is.)
                crate::undecoded::refuse_undecoded(&session.project, asset_id, 0)?;
                return Err(format!("video asset {} has no sound", asset_id.0));
            }
        }
        _ => return Err(format!("asset {} is not an audio asset", asset_id.0)),
    }

    let stream = checked_stream(session, asset_id, stream)?;
    let alone = AudioTrack {
        stream,
        ..AudioTrack::of(asset_id)
    };
    crate::undecoded::refuse_undecoded_track(&session.project, &alone, asset_id)?;
    // M6.421: without a language given, the one the file names for the stream.
    let language = match language {
        Some(language) => language,
        None => stream_languages(std::path::Path::new(&path))
            .get(usize::try_from(stream).unwrap_or(usize::MAX))
            .cloned()
            .flatten()
            .unwrap_or_default(),
    };
    let Some(timeline) = session.project.timeline_mut(timeline) else {
        return Err(format!("timeline {} does not exist", timeline.0));
    };

    if timeline.audio.len() >= MAX_AUDIO_TRACKS {
        return Err("a timeline holds at most 8 audio tracks".to_string());
    }

    timeline.audio.push(AudioTrack {
        more: Vec::new(),
        asset: asset_id,
        stream,
        language,
        start: 0,
        trim_start: 0,
        trim_end: None,
        end_gap: 0,
    });

    let index = u64::try_from(timeline.audio.len().saturating_sub(1))
        .map_err(|_| "audio track index is too large".to_string())?;
    Ok(object(&[("track", Value::from(index))]))
}

/// The timeline's own aspect ratio (`null`: follow the disc).
fn run_set_aspect(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let aspect = match params.get("aspect") {
        None | Some(Value::Null) => None,
        Some(Value::String(text)) if text == "4:3" => Some(false),
        Some(Value::String(text)) if text == "16:9" => Some(true),
        Some(_) => return Err("parameter \"aspect\" must be \"4:3\", \"16:9\" or null".to_string()),
    };
    let Some(timeline) = session.project.timeline_mut(timeline) else {
        return Err(format!("timeline {} does not exist", timeline.0));
    };
    timeline.widescreen = aspect;
    Ok(empty_object())
}

/// Set where to go when the title that the end action leads to has finished (Encore's Override). `null` or a
/// not-set link removes it.
fn run_set_override(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let target = match params.get("target") {
        None | Some(Value::Null) => None,
        Some(_) => Some(req_link(params, "target")?).filter(|link| !matches!(link, Link::NotSet)),
    };
    if let Some(link) = &target
        && !session.project.link_resolves(link)
    {
        return Err("the override target does not exist".to_string());
    }
    let Some(timeline) = session.project.timeline_mut(timeline) else {
        return Err(format!("timeline {} does not exist", timeline.0));
    };
    // M6.1256: its audio and subtitle, when they are given; an override that is removed takes them with it.
    timeline.override_streams = match target {
        Some(_) => with_streams(timeline.override_streams, params)?,
        None => LinkStreams::default(),
    };
    timeline.override_link = target;
    Ok(empty_object())
}

/// Set the remote operations a timeline prohibits (an empty list allows everything).
fn run_set_user_ops(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let ops = super::user_ops_param(params)?;
    let Some(timeline) = session.project.timeline_mut(timeline) else {
        return Err(format!("timeline {} does not exist", timeline.0));
    };
    timeline.prohibited_ops = ops;
    Ok(empty_object())
}

/// Change the language of an audio or subtitle track (Encore's language list in the track header).
/// The length of an audio clip's file in frames of the disc's standard rate, when it can be told.
fn audio_file_frames(session: &Session, asset: AssetId) -> Option<i64> {
    // `as` saturates; a clip's length is far inside the range.
    audio_file_length(session, asset).map(|frames| (frames.round() as i64).max(1))
}

/// [`audio_file_frames`], with the part of a frame at its end. M6.1380: a video's sound to its own end when it goes on after
/// its pictures ([`disccraft_dvd::sound_past_pictures`]).
fn audio_file_length(session: &Session, asset: AssetId) -> Option<f64> {
    let rate = session.project.settings.frame_rate();
    disccraft_dvd::clip_sound_seconds(&session.project, asset)
        .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
        .map(|seconds| seconds * rate.as_f64())
}

/// Where a clip sounds on the timeline, frames: its start and its end (`None`: its file's length is not known,
/// so it is taken to go on to the end of the timeline). M6.1368: an out point past the end of its file is its end, as the
/// screen draws it. M6.1619: a clip that keeps black after its sound ends where that does
/// ([`disccraft_dvd::audio_clip_end_frame`], the title's whole frames: no later than it ended before a shorter file was put
/// in its place); no other clip goes there, as in Encore CS6.
pub(super) fn audio_clip_span(
    session: &Session,
    clip: &disccraft_project::AudioClip,
) -> (i64, Option<i64>) {
    let start = i64::from(clip.start);
    if clip.end_gap > 0
        && let Some(end) = disccraft_dvd::audio_clip_end_frame(&session.project, clip)
    {
        return (start, Some(i64::from(end).max(start.saturating_add(1))));
    }
    let file = audio_file_frames(session, clip.asset);
    let file_end = match (clip.trim_end.map(i64::from), file) {
        (Some(end), Some(file)) => Some(end.min(file)),
        (end, file) => end.or(file),
    };
    let length = file_end.map(|end| end.saturating_sub(i64::from(clip.trim_start)).max(1));
    (start, length.map(|length| start.saturating_add(length)))
}

/// The room clip `number` of `track` has on its track, frames: where the clip before it ends (0 without one)
/// and where the clip after it starts (`None` without one).
fn audio_clip_room(
    session: &Session,
    track: &disccraft_project::AudioTrack,
    number: usize,
) -> (i64, Option<i64>) {
    let clips = track.clips();
    let at = clips.iter().position(|(other, _)| *other == number);
    let before = at
        .and_then(|at| at.checked_sub(1))
        .and_then(|at| clips.get(at))
        .map(|(_, clip)| {
            let (start, end) = audio_clip_span(session, clip);
            // A clip of unknown length: at least its first frame is its own.
            end.unwrap_or_else(|| start.saturating_add(1))
        });
    let after = at
        .and_then(|at| clips.get(at.saturating_add(1)))
        .map(|(_, clip)| i64::from(clip.start));
    (before.unwrap_or(0), after)
}

/// The optional "clip" parameter: which clip of the track (0, the first, when left out).
fn clip_param(params: &Value) -> Result<usize, String> {
    match params.get("clip") {
        None | Some(Value::Null) => Ok(0),
        Some(_) => req_usize(params, "clip"),
    }
}

/// Adds a clip to an audio track (Encore: a sound file dropped on a track that has a clip): at the time given,
/// or right after the track's last clip. A clip does not go over another: one that would is refused. One whose
/// last part of a frame is all that does not fit in front of the next clip ends there (M6.858): the file of the
/// sound of a scene is hardly ever a whole number of frames long.
fn run_add_audio_clip(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let track = req_usize(params, "track")?;
    let asset = AssetId(req_u64(params, "asset")?);
    let kind = session
        .project
        .assets
        .get(&asset)
        .map(|asset| asset.kind)
        .ok_or_else(|| format!("asset {} does not exist", asset.0))?;
    if !matches!(kind, AssetKind::Audio | AssetKind::Video) {
        return Err(format!("asset {} has no sound", asset.0));
    }
    let rate = session.project.settings.frame_rate();
    let found = session
        .project
        .timeline(timeline)
        .ok_or_else(|| format!("timeline {} does not exist", timeline.0))?;
    let old = found
        .audio
        .get(track)
        .cloned()
        .ok_or_else(|| format!("audio track {track} does not exist"))?;
    // M6.962: sound that does not decode is no clip. M6.1040: DTS is, beside clips of the same DTS. M6.1600: on a track
    // left empty (M6.1357), alone, as on a new track: DTS was refused there as sound that does not decode, the track
    // being taken for one with a clip of no file in front of it.
    let mut with_it = old.clone();
    let _ = with_it.add_clip(disccraft_project::AudioClip {
        asset,
        ..old.first_clip()
    });
    crate::undecoded::refuse_undecoded_track(&session.project, &with_it, asset)?;
    if old.more.len().saturating_add(1) >= disccraft_project::MAX_AUDIO_CLIPS {
        return Err(format!(
            "an audio track holds at most {} clips",
            disccraft_project::MAX_AUDIO_CLIPS
        ));
    }
    let spans: Vec<(i64, Option<i64>)> = old
        .clips()
        .iter()
        .map(|(_, clip)| audio_clip_span(session, clip))
        .collect();
    let asked = if params.get("time").is_some() || params.get("timecode").is_some() {
        let time = timeline_time(session, params, timeline)?;
        Some(rate.frame_at(rate.snap_nearest(Tick(time.0.max(0)))))
    } else {
        None
    };
    let start = match asked {
        Some(start) => start,
        // Right after the last clip.
        None => spans
            .iter()
            .map(|(start, end)| end.unwrap_or_else(|| start.saturating_add(1)))
            .max()
            .unwrap_or(0),
    };
    let length = audio_file_length(session, asset);
    let mut end = length.map(|length| start.saturating_add((length.round() as i64).max(1)));
    let next = spans
        .iter()
        .map(|(other_start, _)| *other_start)
        .filter(|other_start| *other_start > start)
        .min();
    let mut trim_end = None;
    if let (Some(length), Some(next)) = (length, next)
        && end.is_some_and(|end| end > next)
    {
        let room = next.saturating_sub(start);
        // The whole frames of the file (a length told in seconds may be a hair short of one).
        if (length + 1e-6).floor() as i64 <= room {
            trim_end = u32::try_from(room).ok();
            end = Some(next);
        }
    }
    let overlaps = spans.iter().any(|(other_start, other_end)| {
        let ends_before = end.is_some_and(|end| end <= *other_start);
        let starts_after = other_end.is_some_and(|other_end| start >= other_end);
        !(ends_before || starts_after)
    });
    if overlaps {
        return Err(
            "the clip would lie over another clip of the track; put it where there is room"
                .to_string(),
        );
    }
    let clip = disccraft_project::AudioClip {
        asset,
        start: u32::try_from(start).map_err(|_| "the clip is too far along".to_string())?,
        trim_start: 0,
        trim_end,
        end_gap: 0,
    };
    let Some(slot) = session
        .project
        .timeline_mut(timeline)
        .and_then(|found| found.audio.get_mut(track))
    else {
        return Err(format!("audio track {track} does not exist"));
    };
    // (M6.1357: on an empty track, its first clip.)
    let number = slot.add_clip(clip);
    Ok(object(&[
        ("clip", Value::from(number)),
        ("start", Value::from(clip.start)),
    ]))
}

/// Takes a clip off an audio track (Encore: Clear on an audio clip). M6.1357: the track's only clip goes too, and the
/// track stays, empty, as in Encore CS6 (`timeline.removeAudioTrack` removes the track).
pub(super) fn run_remove_audio_clip(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let track = req_usize(params, "track")?;
    let clip = req_usize(params, "clip")?;
    let Some(slot) = session
        .project
        .timeline_mut(timeline)
        .ok_or_else(|| format!("timeline {} does not exist", timeline.0))?
        .audio
        .get_mut(track)
    else {
        return Err(format!("audio track {track} does not exist"));
    };
    if slot.clip(clip).is_none() {
        return Err(format!("audio clip {clip} does not exist"));
    }
    let _ = slot.remove_clip(clip);
    Ok(empty_object())
}

/// Moves an audio clip along its track (Encore: dragging an audio clip): its sound starts at the frame nearest
/// the time given, and the track is silent before it. On a track of several clips the clip stays between its
/// neighbours: it stops where the one before it ends and where the one after it starts.
pub(super) fn run_move_audio(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let track = req_usize(params, "track")?;
    let number = clip_param(params)?;
    let time = timeline_time(session, params, timeline)?;
    let rate = session.project.settings.frame_rate();
    let frame = rate.frame_at(rate.snap_nearest(Tick(time.0.max(0))));
    let found = session
        .project
        .timeline(timeline)
        .ok_or_else(|| format!("timeline {} does not exist", timeline.0))?;
    let old_track = found
        .audio
        .get(track)
        .cloned()
        .ok_or_else(|| format!("audio track {track} does not exist"))?;
    let mut clip = old_track
        .clip(number)
        .ok_or_else(|| format!("audio clip {number} does not exist"))?;
    let (earliest, next_start) = audio_clip_room(session, &old_track, number);
    let (old_start, old_end) = audio_clip_span(session, &clip);
    let length = old_end.map(|end| end.saturating_sub(old_start));
    // No later than where it still ends in front of the next clip (when its length is known).
    let latest = match (next_start, length) {
        (Some(next), Some(length)) => next.saturating_sub(length).max(earliest),
        (Some(next), None) => next.saturating_sub(1).max(earliest),
        (None, _) => i64::MAX,
    };
    let start = frame.max(0).clamp(earliest, latest);
    let start = u32::try_from(start).map_err(|_| "the clip is too far along".to_string())?;
    clip.start = start;
    let at = rate.tick_of(i64::from(start));
    let Some(slot) = session
        .project
        .timeline_mut(timeline)
        .and_then(|found| found.audio.get_mut(track))
    else {
        return Err(format!("audio track {track} does not exist"));
    };
    let _ = slot.set_clip(number, clip);
    Ok(object(&[
        ("start", Value::from(at.0)),
        (
            "timecode",
            Value::String(timecode_of(&session.project, timeline, at)),
        ),
        ("frame", Value::from(start)),
    ]))
}

/// Trims an audio clip's in or out point to the time given on the timeline (M6.254). The sound that stays keeps
/// its place: trimming the in point moves the clip's start along with it. At least one frame stays; an out point
/// at or past the file's end plays to the end. On a track of several clips an edge does not pass the clip next
/// to it. `{"start", "trimStart", "trimEnd"}` in frames (`trimEnd` null: to the end of the file), and (M6.1619) `endGap`.
pub(super) fn run_trim_audio(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let track = req_usize(params, "track")?;
    let number = clip_param(params)?;
    let out_edge = match req_str(params, "edge")?.as_str() {
        "in" => false,
        "out" => true,
        other => {
            return Err(format!(
                "parameter \"edge\" must be \"in\" or \"out\", not \"{other}\""
            ));
        }
    };
    let time = timeline_time(session, params, timeline)?;
    let rate = session.project.settings.frame_rate();
    let asked = rate.frame_at(rate.snap_nearest(time));
    let found = session
        .project
        .timeline(timeline)
        .ok_or_else(|| format!("timeline {} does not exist", timeline.0))?;
    let old_track = found
        .audio
        .get(track)
        .cloned()
        .ok_or_else(|| format!("audio track {track} does not exist"))?;
    let old = old_track
        .clip(number)
        .ok_or_else(|| format!("audio clip {number} does not exist"))?;
    let (earliest, next_start) = audio_clip_room(session, &old_track, number);
    // The file's length in frames, when it can be told.
    let length = audio_file_frames(session, old.asset);
    let (start, trim_start) = (i64::from(old.start), i64::from(old.trim_start));
    let old_end = old
        .trim_end
        .map(i64::from)
        .or(length)
        .map(|end| length.map_or(end, |length| end.min(length)));
    let narrow = |frame: i64| u32::try_from(frame).map_err(|_| "the clip is too long".to_string());
    let mut new = old;
    if out_edge {
        // No further than where the next clip starts.
        let asked = next_start.map_or(asked, |next| asked.min(next));
        // The frame of the file under the time; at least one frame past the in point.
        let end = trim_start
            .saturating_add(asked.saturating_sub(start))
            .max(trim_start.saturating_add(1));
        // M6.1619: the out edge of a clip that keeps black after its sound is the end of that black. Let go in it, or past
        // it, it changes nothing, as in Encore CS6 (docs/encore-behavior.md 9.146); in its sound, it trims the clip, which
        // keeps no black then.
        if old.end_gap > 0 {
            if old_end.is_none_or(|heard| end >= heard) {
                return Ok(trimmed_audio(&old));
            }
            new.end_gap = 0;
        }
        new.trim_end = match length {
            Some(length) if end >= length => {
                // To the end of the file, unless that would run into the next clip.
                match next_start {
                    Some(next)
                        if start.saturating_add(length.saturating_sub(trim_start)) > next =>
                    {
                        Some(narrow(
                            trim_start
                                .saturating_add(next.saturating_sub(start))
                                .max(trim_start.saturating_add(1)),
                        )?)
                    }
                    _ => None,
                }
            }
            _ => Some(narrow(end)?),
        };
    } else {
        // No further back than where the clip before it ends.
        let asked = asked.max(earliest);
        // The in point moves by as much as the clip's head does; no further back than the file's head or
        // the timeline's, and one frame before the out point at most.
        let mut by = asked.saturating_sub(start).max(-trim_start).max(-start);
        if let Some(end) = old_end {
            by = by.min(end.saturating_sub(1).saturating_sub(trim_start));
        }
        // M6.1619: one with nothing left to play (its in point past the end of a shorter file) goes back no further than
        // the clip before it ends (the frame it keeps of its file is at least where its in point is asked to).
        by = by.max(earliest.saturating_sub(start).min(0));
        new.trim_start = narrow(trim_start.saturating_add(by))?;
        new.start = narrow(start.saturating_add(by))?;
        // M6.1619: the black it keeps after its sound ends where it did, as its out point stays (Encore CS6, 9.146).
        if old.end_gap > 0
            && let Some(ended) = disccraft_dvd::audio_clip_end_frame(&session.project, &old)
        {
            let heard = disccraft_project::AudioClip { end_gap: 0, ..new };
            let heard = disccraft_dvd::audio_clip_end_frame(&session.project, &heard)
                .map_or(i64::from(ended), i64::from);
            new.end_gap =
                u32::try_from(i64::from(ended).saturating_sub(heard).max(0)).unwrap_or(u32::MAX);
        }
    }
    let Some(slot) = session
        .project
        .timeline_mut(timeline)
        .and_then(|found| found.audio.get_mut(track))
    else {
        return Err(format!("audio track {track} does not exist"));
    };
    let _ = slot.set_clip(number, new);
    Ok(trimmed_audio(&new))
}

/// The answer of `timeline.trimAudio`: where `clip` starts and its in and out points, and (M6.1619) the black it keeps
/// after its sound, when it keeps any.
fn trimmed_audio(clip: &disccraft_project::AudioClip) -> Value {
    let mut fields = vec![
        ("start", Value::from(clip.start)),
        ("trimStart", Value::from(clip.trim_start)),
        ("trimEnd", clip.trim_end.map_or(Value::Null, Value::from)),
    ];
    if clip.end_gap > 0 {
        fields.push(("endGap", Value::from(clip.end_gap)));
    }
    object(&fields)
}

/// `stream` when asset `asset`'s file has that sound stream (M6.418): 0 always (a file whose streams cannot be
/// counted, a raw AC-3, plays its one).
fn checked_stream(session: &Session, asset: AssetId, stream: u64) -> Result<u32, String> {
    if stream == 0 {
        return Ok(0);
    }
    let path = session
        .project
        .assets
        .get(&asset)
        .map(|asset| asset.media_file().into_owned())
        .ok_or_else(|| format!("asset {} does not exist", asset.0))?;
    let count = disccraft_transcode::audio_stream_count(&path);
    if usize::try_from(stream).map_or(true, |stream| stream >= count) {
        return Err(format!(
            "asset {} has {count} sound stream(s): there is no stream {stream} (0 is the first)",
            asset.0
        ));
    }
    u32::try_from(stream).map_err(|_| "stream number too large".to_string())
}

/// Which sound stream of its file an audio track plays (M6.418).
fn run_set_audio_stream(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let track = req_usize(params, "track")?;
    let stream = req_u64(params, "stream")?;
    let changed = session
        .project
        .timeline(timeline)
        .ok_or_else(|| format!("timeline {} does not exist", timeline.0))?
        .audio
        .get(track)
        .ok_or_else(|| format!("audio track {track} does not exist"))?;
    let (asset, mut changed) = (changed.asset, changed.clone());
    let stream = checked_stream(session, asset, stream)?;
    changed.stream = stream;
    crate::undecoded::refuse_undecoded_track(&session.project, &changed, asset)?;
    if let Some(slot) = session
        .project
        .timeline_mut(timeline)
        .and_then(|timeline| timeline.audio.get_mut(track))
    {
        slot.stream = stream;
    }
    Ok(empty_object())
}

fn run_set_track_language(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let kind = req_str(params, "kind")?;
    let track = req_usize(params, "track")?;
    let language = req_str(params, "language")?.trim().to_ascii_lowercase();
    // DVD writes ISO 639-1 codes (two letters) into the IFO; empty means "not specified".
    if !(language.is_empty()
        || (language.len() == 2 && language.chars().all(|c| c.is_ascii_lowercase())))
    {
        return Err(format!(
            "language {language:?} is not a two-letter ISO 639-1 code"
        ));
    }
    let Some(timeline) = session.project.timeline_mut(timeline) else {
        return Err(format!("timeline {} does not exist", timeline.0));
    };
    let slot = match kind.as_str() {
        "audio" => timeline
            .audio
            .get_mut(track)
            .map(|track| &mut track.language),
        "subtitle" => timeline
            .subtitles
            .get_mut(track)
            .map(|track| &mut track.language),
        other => return Err(format!("unknown track kind {other:?} (audio or subtitle)")),
    };
    let Some(slot) = slot else {
        return Err(format!("{kind} track {track} does not exist"));
    };
    *slot = language;
    Ok(empty_object())
}

pub(super) fn run_remove_audio_track(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let track = req_usize(params, "track")?;

    let Some(timeline) = session.project.timeline_mut(timeline) else {
        return Err(format!("timeline {} does not exist", timeline.0));
    };

    if track >= timeline.audio.len() {
        return Err(format!("audio track index {track} is out of range"));
    }

    timeline.audio.remove(track);
    Ok(empty_object())
}

/// M6.1336: how a still clip fills the frame (Encore's Scale of a still clip in its Properties).
fn run_set_still_scale(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let clip = req_usize(params, "clip")?;
    let scale = params
        .get("scale")
        .and_then(Value::as_str)
        .and_then(disccraft_project::SlideScale::parse)
        .ok_or("\"scale\" must be scaleAndMatte, scaleAndCrop or noScale")?;
    let project = &mut session.project;
    let Some(found) = project.timeline(timeline) else {
        return Err(format!("timeline {} does not exist", timeline.0));
    };
    let Some(video) = found.videos().get(clip).copied() else {
        return Err(format!("video clip index {clip} is out of range"));
    };
    if !disccraft_dvd::is_still(project, video) {
        return Err(format!("video clip {clip} is not a still clip"));
    }
    let Some(found) = project.timeline_mut(timeline) else {
        return Err(format!("timeline {} does not exist", timeline.0));
    };
    if found.still_scales.len() <= clip {
        found
            .still_scales
            .resize(clip.saturating_add(1), Default::default());
    }
    if let Some(slot) = found.still_scales.get_mut(clip) {
        *slot = scale;
    }
    while found.still_scales.last() == Some(&Default::default()) {
        let _ = found.still_scales.pop();
    }
    Ok(empty_object())
}

#[cfg(test)]
pub(super) mod tests {
    use crate::Session;
    use serde_json::{Map, Value};
    use std::error::Error;
    use std::fs;
    use std::path::{Path, PathBuf};

    /// M13.17: a chapter gets a parental alternative (a video, for players below a level from 2 to 8), another one
    /// replaces it, `level` null takes it away; a sound, a chapter that does not exist and a level out of range are
    /// refused.
    /// M6.579: Encore's New Timeline with nothing selected makes an empty timeline (M6.1358: of which the check says
    /// nothing, as Encore CS6's); the first video dropped becomes its first clip, at its first chapter.
    #[test]
    fn an_empty_timeline_takes_its_first_video() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let created = session.execute("timeline.create", &serde_json::json!({}))?;
        let id = disccraft_project::TimelineId(
            created
                .get("timeline")
                .and_then(Value::as_u64)
                .ok_or("timeline")?,
        );
        let timeline = session.project.timeline(id).ok_or("timeline")?;
        assert!(timeline.is_empty());
        assert!(timeline.videos().is_empty());
        // M6.1444: Encore's name (it was "Timeline 1").
        assert_eq!(timeline.name, "Untitled Timeline");
        let check = |session: &Session| {
            session
                .project
                .check()
                .iter()
                .any(|problem| problem.severity == disccraft_project::Severity::Error)
        };
        assert!(!check(&session));

        let asset = session.project.add_asset(Path::new("no-such-movie.m2v"))?;
        session.execute(
            "timeline.appendVideo",
            &serde_json::json!({ "timeline": id.0, "asset": asset.0 }),
        )?;
        let timeline = session.project.timeline(id).ok_or("timeline")?;
        assert_eq!(timeline.video, asset);
        assert!(timeline.more_video.is_empty());
        assert_eq!(timeline.chapters.len(), 1);
        assert!(!check(&session));
        session.undo()?;
        assert!(
            session
                .project
                .timeline(id)
                .is_some_and(disccraft_project::Timeline::is_empty)
        );
        Ok(())
    }

    #[test]
    fn a_chapter_gets_a_parental_alternative() -> Result<(), Box<dyn Error>> {
        let dir =
            std::env::temp_dir().join(format!("disccraft-engine-parental-{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let movie = dir.join("movie.m2v");
        let bars = dir.join("bars.m2v");
        let sound = dir.join("sound.wav");
        for path in [&movie, &bars, &sound] {
            fs::write(path, b"")?;
        }
        let mut session = Session::new();
        let video = session.project.add_asset(&movie)?;
        let alternative = session.project.add_asset(&bars)?;
        let audio = session.project.add_asset(&sound)?;
        let timeline = session.project.add_timeline(video, None)?;
        let set = |session: &mut Session, params: Value| {
            session.execute("timeline.setParentalChapter", &params)
        };
        set(
            &mut session,
            serde_json::json!({ "timeline": timeline.0, "chapter": 0, "level": 5, "asset": alternative.0 }),
        )?;
        set(
            &mut session,
            serde_json::json!({ "timeline": timeline.0, "chapter": 0, "level": 3, "asset": alternative.0 }),
        )?;
        let chapters = |session: &Session| {
            session
                .project
                .timeline(timeline)
                .map(|found| found.parental_chapters.clone())
                .unwrap_or_default()
        };
        assert_eq!(
            chapters(&session),
            [disccraft_project::ParentalChapter {
                chapter: 0,
                level: 3,
                alternative,
            }]
        );
        for refused in [
            serde_json::json!({ "timeline": timeline.0, "chapter": 0, "level": 5, "asset": audio.0 }),
            serde_json::json!({ "timeline": timeline.0, "chapter": 1, "level": 5, "asset": alternative.0 }),
            serde_json::json!({ "timeline": timeline.0, "chapter": 0, "level": 1, "asset": alternative.0 }),
            serde_json::json!({ "timeline": timeline.0, "chapter": 0, "level": 9, "asset": alternative.0 }),
            serde_json::json!({ "timeline": timeline.0, "chapter": 0, "level": 5 }),
        ] {
            assert!(set(&mut session, refused.clone()).is_err(), "{refused}");
        }
        set(
            &mut session,
            serde_json::json!({ "timeline": timeline.0, "chapter": 0, "level": null }),
        )?;
        assert!(chapters(&session).is_empty());
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    /// An MPEG-2 stream that goes on an NTSC DVD as it is (720 x 480, 4:3, 29.97, 8 Mbit/s): ten closed GOPs of an I
    /// and twelve P pictures, 130 frames (the pictures' headers and the start of a slice only).
    pub(in crate::commands) fn ten_gops() -> Vec<u8> {
        let mut bytes = vec![
            0, 0, 1, 0xB3, 0x2D, 0x01, 0xE0, 0x24, 0x13, 0x88, 0x23, 0x80, 0, 0, 1, 0xB5, 0x14,
            0x8A, 0, 1, 0, 0,
        ];
        for _ in 0..10 {
            bytes.extend_from_slice(&[0, 0, 1, 0xB8, 0, 8, 0, 0x40]);
            for number in 0..13_u8 {
                let kind = if number == 0 { 1 } else { 2 };
                // The number's ten bits, the type, the rest of the header; its coding extension; a slice.
                let low = (number & 3) << 6 | kind << 3 | 7;
                bytes.extend_from_slice(&[0, 0, 1, 0, number >> 2, low, 0xFF, 0xF8]);
                bytes.extend_from_slice(&[0, 0, 1, 0xB5, 0x8F, 0xFF, 0xF3, 0x41, 0x80]);
                bytes.extend_from_slice(&[0, 0, 1, 1, 0x13, 0xF8]);
            }
        }
        bytes
    }

    /// M6.1357: a timeline's only clip goes too, as in Encore CS6, and leaves the video track empty; its chapters go
    /// with it, the first one stays. Undone, it is back with them.
    fn the_only_clip_goes(
        session: &mut Session,
        timeline: disccraft_project::TimelineId,
    ) -> Result<(), Box<dyn Error>> {
        session.execute(
            "timeline.removeVideo",
            &serde_json::json!({ "timeline": timeline.0, "clip": 0 }),
        )?;
        let found = session.project.timeline(timeline).ok_or("timeline")?;
        assert!(found.is_empty() && found.videos().is_empty());
        assert_eq!(found.chapters.len(), 1);
        // Nothing is left to remove.
        assert!(
            session
                .execute(
                    "timeline.removeVideo",
                    &serde_json::json!({ "timeline": timeline.0, "clip": 0, "ripple": false }),
                )
                .is_err()
        );
        session.undo()?;
        let found = session.project.timeline(timeline).ok_or("timeline")?;
        assert_eq!((found.videos().len(), found.chapters.len()), (1, 4));
        Ok(())
    }

    /// As in Encore CS6, a chapter on an MPEG-2 elementary stream goes to the start of the GOP before it, or to
    /// the next GOP when a chapter is already there; moving a chapter snaps the same way.
    #[test]
    fn chapters_snap_to_gop_starts() -> Result<(), Box<dyn Error>> {
        let dir = std::env::temp_dir().join(format!("disccraft-engine-gop-{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let video = dir.join("clip.m2v");
        fs::write(&video, ten_gops())?;

        let mut session = Session::new();
        let asset = session.project.add_asset(&video)?;
        let timeline = session.project.add_timeline(asset, None)?;
        let add = |session: &mut Session, timecode: &str| {
            session.execute(
                "timeline.addChapter",
                &serde_json::json!({ "timeline": timeline.0, "timecode": timecode }),
            )
        };
        let timecode = |value: &Value| {
            value
                .get("timecode")
                .and_then(Value::as_str)
                .map(str::to_owned)
        };
        // Frame 30 is in the GOP that starts on frame 26; a second chapter there goes to the next GOP (39).
        assert_eq!(
            timecode(&add(&mut session, "00;00;01;00")?).as_deref(),
            Some("00;00;00;26")
        );
        assert_eq!(
            timecode(&add(&mut session, "00;00;01;00")?).as_deref(),
            Some("00;00;01;09")
        );
        // Frame 5 is in the first GOP, where chapter 1 sits: the next GOP (13).
        assert_eq!(
            timecode(&add(&mut session, "00;00;00;05")?).as_deref(),
            Some("00;00;00;13")
        );
        // Moving the chapter on frame 39 to frame 70 snaps to the GOP on frame 65.
        session.execute(
            "timeline.moveChapter",
            &serde_json::json!({ "timeline": timeline.0, "chapter": 3, "timecode": "00;00;02;10" }),
        )?;
        let times: Vec<i64> = session
            .project
            .timeline(timeline)
            .ok_or("timeline")?
            .chapters
            .iter()
            .map(|chapter| session.project.settings.frame_rate().frame_at(chapter.time))
            .collect();
        assert_eq!(times, vec![0, 13, 26, 65]);

        // A second clip is butted on to the end (130 frames in) with a chapter at the join, and chapters on it
        // snap to its GOPs.
        let appended = session.execute(
            "timeline.appendVideo",
            &serde_json::json!({ "timeline": timeline.0, "asset": asset.0 }),
        )?;
        assert_eq!(timecode(&appended).as_deref(), Some("00;00;04;10"));
        assert_eq!(appended.get("clip").and_then(Value::as_u64), Some(1));
        // Frame 150 is in the second clip's GOP that starts on frame 143.
        assert_eq!(
            timecode(&add(&mut session, "00;00;05;00")?).as_deref(),
            Some("00;00;04;23")
        );
        let clips = session.execute(
            "timeline.clips",
            &serde_json::json!({ "timeline": timeline.0 }),
        )?;
        assert_eq!(
            clips.pointer("/clips/1/start").and_then(Value::as_i64),
            Some(rate_tick(130))
        );
        assert_eq!(
            clips.get("duration").and_then(Value::as_i64),
            Some(rate_tick(260))
        );
        // Removing the clip takes its chapters with it; the first clip cannot go.
        session.execute(
            "timeline.removeVideo",
            &serde_json::json!({ "timeline": timeline.0, "clip": 1 }),
        )?;
        let found = session.project.timeline(timeline).ok_or("timeline")?;
        assert!(found.more_video.is_empty());
        assert_eq!(found.chapters.len(), 4);
        the_only_clip_goes(&mut session, timeline)?;
        // One step back: the clip and its chapters return.
        session.undo()?;
        // With two clips the first can go too: the second takes its place, and its chapters move to the start.
        session.execute(
            "timeline.removeVideo",
            &serde_json::json!({ "timeline": timeline.0, "clip": 0 }),
        )?;
        let found = session.project.timeline(timeline).ok_or("timeline")?;
        assert!(found.more_video.is_empty());
        let frames: Vec<i64> = found
            .chapters
            .iter()
            .map(|chapter| session.project.settings.frame_rate().frame_at(chapter.time))
            .collect();
        // The join's chapter lands on the start (one chapter there), the one at frame 143 on frame 13.
        assert_eq!(frames, vec![0, 13]);
        session.undo()?;
        let found = session.project.timeline(timeline).ok_or("timeline")?;
        assert_eq!(found.more_video.len(), 1);
        assert_eq!(found.chapters.len(), 6);
        // M6.267: Clear ("ripple": false) leaves the clip's place empty: the second clip stays where it plays,
        // with the first one's 130 frames of empty track in front of it, and so do its chapters.
        session.execute(
            "timeline.removeVideo",
            &serde_json::json!({ "timeline": timeline.0, "clip": 0, "ripple": false }),
        )?;
        let found = session.project.timeline(timeline).ok_or("timeline")?;
        assert!(found.more_video.is_empty());
        assert_eq!(found.video_gap(0), 130);
        let frames: Vec<i64> = found
            .chapters
            .iter()
            .map(|chapter| session.project.settings.frame_rate().frame_at(chapter.time))
            .collect();
        assert_eq!(frames, vec![0, 130, 143]);
        let clips = session.execute(
            "timeline.clips",
            &serde_json::json!({ "timeline": timeline.0 }),
        )?;
        assert_eq!(
            clips.get("duration").and_then(Value::as_i64),
            Some(rate_tick(260))
        );
        session.undo()?;
        let found = session.project.timeline(timeline).ok_or("timeline")?;
        assert_eq!((found.more_video.len(), found.chapters.len()), (1, 6));
        // Clearing the last clip is a plain removal: nothing follows it.
        session.execute(
            "timeline.removeVideo",
            &serde_json::json!({ "timeline": timeline.0, "clip": 1, "ripple": false }),
        )?;
        let found = session.project.timeline(timeline).ok_or("timeline")?;
        assert!(found.more_video.is_empty() && !found.has_video_gaps());
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    /// Trimming a clip, as measured in Encore CS6 on a GOP-13 clip: the out point goes to the nearest GOP start,
    /// the in point too. M6.1307: as in Encore, the other clip stays where it is: what an edge takes off is empty track,
    /// the chapter on a clip's head goes to its new head, and an edge taken back stops at the clip beside it. (Before, the
    /// clips stayed butted and the chapters moved up with them.)
    #[test]
    fn clips_are_trimmed_to_gop_starts() -> Result<(), Box<dyn Error>> {
        let dir =
            std::env::temp_dir().join(format!("disccraft-engine-trim-{}", std::process::id()));
        fs::create_dir_all(&dir)?;
        let video = dir.join("clip.m2v");
        // A stream that goes on the disc as it is: its GOPs are where it is cut (one the build transcodes is cut on
        // any frame, M6.409).
        fs::write(&video, ten_gops())?;
        let mut session = Session::new();
        let asset = session.project.add_asset(&video)?;
        let timeline = session.project.add_timeline(asset, None)?;
        assert!(disccraft_dvd::asset_goes_as_is(&session.project, asset));
        session.execute(
            "timeline.appendVideo",
            &serde_json::json!({ "timeline": timeline.0, "asset": asset.0 }),
        )?;
        let frames = |session: &Session| -> Vec<i64> {
            session
                .project
                .timeline(timeline)
                .map(|found| {
                    found
                        .chapters
                        .iter()
                        .map(|chapter| session.project.settings.frame_rate().frame_at(chapter.time))
                        .collect()
                })
                .unwrap_or_default()
        };
        let trim = |session: &mut Session, clip: usize, edge: &str, frame: i64| {
            session.execute(
                "timeline.trimVideo",
                &serde_json::json!({ "timeline": timeline.0, "clip": clip, "edge": edge, "time": rate_tick(frame) }),
            )
        };
        assert_eq!(frames(&session), vec![0, 130]);
        let gaps = |session: &Session| {
            session
                .project
                .timeline(timeline)
                .map(|found| found.video_gaps.clone())
                .unwrap_or_default()
        };
        let duration = |session: &mut Session| -> Result<Option<i64>, Box<dyn Error>> {
            let clips = session.execute(
                "timeline.clips",
                &serde_json::json!({ "timeline": timeline.0 }),
            )?;
            Ok(clips.get("duration").and_then(Value::as_i64))
        };

        // The first clip's out point at frame 95: the nearest GOP start is 91. The second clip and its chapter stay, 39
        // frames of empty track in front of it.
        let trimmed = trim(&mut session, 0, "out", 95)?;
        assert_eq!(trimmed.get("end").and_then(Value::as_u64), Some(91));
        assert_eq!(frames(&session), vec![0, 130]);
        assert_eq!(gaps(&session), vec![0, 39]);
        // The second clip's in point 30 frames in (timeline frame 160): the nearest GOP start is 26. Its picture stays
        // where it is, the empty track in front of it 26 frames longer, and the chapter on its head goes to the new head.
        let trimmed = trim(&mut session, 1, "in", 160)?;
        assert_eq!(trimmed.get("start").and_then(Value::as_u64), Some(26));
        assert_eq!(frames(&session), vec![0, 156]);
        assert_eq!(gaps(&session), vec![0, 65]);
        assert_eq!(duration(&mut session)?, Some(rate_tick(260)));
        // At least one GOP stays: an out point dragged to the clip's head stops one GOP in.
        let trimmed = trim(&mut session, 0, "out", 0)?;
        assert_eq!(trimmed.get("end").and_then(Value::as_u64), Some(13));
        assert_eq!(gaps(&session), vec![0, 143]);
        // Taking the trim back lengthens the clip over the empty track, to the end of its file here.
        let trimmed = trim(&mut session, 0, "out", 500)?;
        assert_eq!(trimmed.get("end"), Some(&Value::Null));
        assert_eq!(gaps(&session), vec![0, 26]);
        // The second clip moved up to 13 frames after the first: its head taken back to the first clip's end stops there,
        // 13 frames back (the frame asked for is 9 of its file).
        session.execute(
            "timeline.moveVideo",
            &serde_json::json!({ "timeline": timeline.0, "clip": 1, "time": rate_tick(143) }),
        )?;
        assert_eq!(gaps(&session), vec![0, 13]);
        let trimmed = trim(&mut session, 1, "in", 100)?;
        assert_eq!(trimmed.get("start").and_then(Value::as_u64), Some(13));
        assert!(gaps(&session).iter().all(|gap| *gap == 0));
        assert_eq!(frames(&session), vec![0, 130]);
        assert_eq!(duration(&mut session)?, Some(rate_tick(130 + 117)));
        // The first clip's head: the picture stays, the timeline starts with 26 frames of empty track, and the first
        // chapter stays at the start.
        let trimmed = trim(&mut session, 0, "in", 30)?;
        assert_eq!(trimmed.get("start").and_then(Value::as_u64), Some(26));
        assert_eq!(gaps(&session), vec![26]);
        assert_eq!(frames(&session), vec![0, 130]);
        assert_eq!(duration(&mut session)?, Some(rate_tick(130 + 117)));
        assert!(trim(&mut session, 5, "out", 10).is_err());
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    /// Ticks of an NTSC frame number.
    fn rate_tick(frame: i64) -> i64 {
        disccraft_project::DiscSettings::default()
            .frame_rate()
            .tick_of(frame)
            .0
    }

    /// M10.21: H.264 that goes on an HD Blu-ray as it is is trimmed at its key pictures (the fixture, made by the
    /// Blu-ray tests with ffmpeg, has an IDR picture every 30 frames of its 90); on a DVD, where it is
    /// transcoded, on the frame asked for (M6.409: it could not be trimmed).
    #[test]
    fn h264_kept_as_it_is_is_trimmed_at_its_key_pictures() -> Result<(), Box<dyn Error>> {
        let video =
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures/h264_1080i.mkv");
        if !video.is_file() {
            disccraft_test_support::skipped(
                "no target/fixtures/h264_1080i.mkv (made by the Blu-ray tests with ffmpeg)",
            );
            return Ok(());
        }
        let mut session = Session::new();
        let asset = session.project.add_asset(&video)?;
        let timeline = session.project.add_timeline(asset, None)?;
        let trim = |session: &mut Session, edge: &str, frame: i64| {
            session.execute(
                "timeline.trimVideo",
                &serde_json::json!({ "timeline": timeline.0, "clip": 0, "edge": edge, "time": rate_tick(frame) }),
            )
        };
        // A DVD project: the file is transcoded, and cut on the frame asked for (taken back for the next disc). M6.1307: the
        // clip stays where it is, so a frame of the timeline is the same frame of the file.
        let trimmed = trim(&mut session, "in", 40)?;
        assert_eq!(trimmed.get("start").and_then(Value::as_u64), Some(40));
        let trimmed = trim(&mut session, "in", -40)?;
        assert_eq!(trimmed.get("start").and_then(Value::as_u64), Some(0));
        // An HD Blu-ray of another format: the clip is encoded for it, and cut on the frame asked for. (M6.1326: the file's
        // 1080i 29.97 is kept on a 720p disc, as Encore CS6 keeps it, so the disc's format is chosen as its own here.)
        session.project.settings.kind = disccraft_project::DiscKind::BluRay;
        session.project.settings.bd_video = disccraft_project::BdVideo::Hd720p59;
        if let Some(found) = session.project.assets.get_mut(&asset) {
            found.bluray_video = Some(disccraft_project::BdVideo::Hd720p59);
        }
        let trimmed = trim(&mut session, "in", 40)?;
        assert_eq!(trimmed.get("start").and_then(Value::as_u64), Some(40));
        let trimmed = trim(&mut session, "out", 45)?;
        assert_eq!(trimmed.get("end").and_then(Value::as_u64), Some(45));
        let trimmed = trim(&mut session, "out", 500)?;
        assert_eq!(trimmed.get("end"), Some(&Value::Null));
        let trimmed = trim(&mut session, "in", -500)?;
        assert_eq!(trimmed.get("start").and_then(Value::as_u64), Some(0));
        session.project.settings.kind = disccraft_project::DiscKind::BluRay;
        session.project.settings.bd_video = disccraft_project::BdVideo::Hd1080i59;
        if let Some(found) = session.project.assets.get_mut(&asset) {
            found.bluray_video = None;
        }
        // The in point asked for at frame 40 goes to the key picture on frame 30; the out point at frame 70
        // to the one on frame 60.
        let trimmed = trim(&mut session, "in", 40)?;
        assert_eq!(trimmed.get("start").and_then(Value::as_u64), Some(30));
        assert_eq!(trimmed.get("end"), Some(&Value::Null));
        let trimmed = trim(&mut session, "out", 70)?;
        assert_eq!(trimmed.get("start").and_then(Value::as_u64), Some(30));
        assert_eq!(trimmed.get("end").and_then(Value::as_u64), Some(60));
        // The out point taken back past the last key picture: the end of the file.
        let trimmed = trim(&mut session, "out", 88)?;
        assert_eq!(trimmed.get("end"), Some(&Value::Null));
        // The in point taken back to the head.
        let trimmed = trim(&mut session, "in", -30)?;
        assert_eq!(trimmed.get("start").and_then(Value::as_u64), Some(0));
        Ok(())
    }

    /// A new timeline takes its video's aspect, as in Encore: 16:9 for a 16:9 source, 4:3 for a 4:3 one, whatever
    /// the disc's (needs the fixture the transcode tests make with ffmpeg; M6.1617: the 4:3 video is the tests' video,
    /// made without it).
    #[test]
    fn a_timeline_takes_its_video_aspect() -> Result<(), Box<dyn Error>> {
        let wide = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures/h264_aac.mp4");
        if !wide.is_file() {
            disccraft_test_support::skipped(
                "no target/fixtures/h264_aac.mp4 (made by the transcode tests with ffmpeg)",
            );
            return Ok(());
        }
        let dir = disccraft_test_support::TempDir::new("timeline-aspect")?;
        let narrow = dir.join("ntsc.m2v");
        disccraft_test_support::made::video(&narrow)?;
        let mut session = Session::default();
        let mut aspect = |path: &Path| -> Result<Option<bool>, Box<dyn Error>> {
            let imported = session.execute(
                "timeline.import",
                &serde_json::json!({"paths": [path.to_string_lossy()]}),
            )?;
            let id = imported["timelines"][0].as_u64().ok_or("no timeline")?;
            let asset = imported["assets"][0].as_u64().ok_or("no asset")?;
            let created =
                session.execute("timeline.create", &serde_json::json!({"asset": asset}))?;
            let second = created["timeline"].as_u64().ok_or("no timeline")?;
            let of = |id: u64| {
                session
                    .project
                    .timelines
                    .get(&disccraft_project::TimelineId(id))
                    .and_then(|timeline| timeline.widescreen)
            };
            assert_eq!(of(id), of(second));
            Ok(of(id))
        };
        assert_eq!(aspect(&wide)?, Some(true));
        assert_eq!(aspect(&narrow)?, Some(false));
        Ok(())
    }

    /// A timeline made from a video with sound lays the sound out as Audio 1, the video file itself (Encore
    /// separates a video's picture and sound into tracks). Uses the transcode tests' fixture when it is there.
    #[test]
    fn a_new_timeline_takes_its_videos_sound_as_audio_1() -> Result<(), Box<dyn Error>> {
        let fixture =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures/h264_aac.mp4");
        if !fixture.is_file() {
            disccraft_test_support::skipped(
                "no target/fixtures/h264_aac.mp4 (made by the transcode tests with ffmpeg)",
            );
            return Ok(());
        }
        let mut session = Session::new();
        let video = value_u64(
            &session.execute("asset.import", &obj(&[("path", string_value(&fixture))]))?,
            "asset",
        )?;
        let timeline = value_u64(
            &session.execute("timeline.create", &obj(&[("asset", Value::from(video))]))?,
            "timeline",
        )?;
        let made = session
            .project
            .timeline(disccraft_project::TimelineId(timeline))
            .ok_or("no timeline")?;
        assert_eq!(made.audio.len(), 1);
        assert_eq!(made.audio.first().map(|track| track.asset.0), Some(video));
        assert_eq!(
            made.audio.first().map(|track| track.language.as_str()),
            Some("")
        );
        assert_eq!(made.widescreen, Some(true));
        let probe = session.execute("asset.probe", &obj(&[("asset", Value::from(video))]))?;
        assert_eq!(probe.get("audio"), Some(&Value::from(true)));
        // The same sound again, as a second track (another language, say).
        let added = session.execute(
            "timeline.addAudioTrack",
            &obj(&[
                ("timeline", Value::from(timeline)),
                ("asset", Value::from(video)),
                ("language", Value::from("en")),
            ]),
        )?;
        assert_eq!(added.get("track"), Some(&Value::from(1)));
        Ok(())
    }

    /// M6.379: a clip's sound follows its picture (Encore links them): trimming a clip cuts its sound and moves
    /// the sound of the clips after it up, moving a clip moves its sound, and removing a clip takes its sound away.
    #[test]
    fn a_clips_sound_follows_its_edits() -> Result<(), Box<dyn Error>> {
        let fixture =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures/h264_aac.mp4");
        if !fixture.is_file() {
            disccraft_test_support::skipped(
                "no target/fixtures/h264_aac.mp4 (made by the transcode tests with ffmpeg)",
            );
            return Ok(());
        }
        let mut session = Session::new();
        // An HD Blu-ray: its encoded clips are trimmed to the frame.
        session.project.settings.kind = disccraft_project::DiscKind::BluRay;
        session.project.settings.bd_video = disccraft_project::BdVideo::Hd1080p23;
        let video = value_u64(
            &session.execute("asset.import", &obj(&[("path", string_value(&fixture))]))?,
            "asset",
        )?;
        // (M6.1326: the file's 720p24 H.264 is kept as it is on a 1080p disc, as Encore CS6 keeps it, and cut at its key
        // pictures; the disc's format chosen as its own encodes it.)
        if let Some(found) = session
            .project
            .assets
            .get_mut(&disccraft_project::AssetId(video))
        {
            found.bluray_video = Some(disccraft_project::BdVideo::Hd1080p23);
        }
        let timeline = value_u64(
            &session.execute("timeline.create", &obj(&[("asset", Value::from(video))]))?,
            "timeline",
        )?;
        let appended = session.execute(
            "timeline.appendVideo",
            &obj(&[
                ("timeline", Value::from(timeline)),
                ("asset", Value::from(video)),
            ]),
        )?;
        assert_eq!(appended.get("audioTrack"), Some(&Value::from(0)));
        let sound = |session: &Session| -> Vec<(u32, u32, Option<u32>)> {
            session
                .project
                .timeline(disccraft_project::TimelineId(timeline))
                .and_then(|found| found.audio.first())
                .map(|track| {
                    track
                        .clips()
                        .iter()
                        .map(|(_, clip)| (clip.start, clip.trim_start, clip.trim_end))
                        .collect()
                })
                .unwrap_or_default()
        };
        // The first clip's out point to frame 30: its sound ends there. M6.1307: the second clip and its sound stay at
        // frame 180 (before, they moved up to frame 30).
        session.execute(
            "timeline.trimVideo",
            &obj(&[
                ("timeline", Value::from(timeline)),
                ("clip", Value::from(0)),
                ("edge", Value::from("out")),
                ("time", Value::from(rate_tick(30))),
            ]),
        )?;
        let laid = sound(&session);
        assert_eq!(laid.first(), Some(&(0, 0, Some(30))), "{laid:?}");
        assert_eq!(laid.get(1).map(|clip| clip.0), Some(180), "{laid:?}");
        // The second clip's in point to frame 10 of its file: its sound leaves out as much, and stays with the picture.
        session.execute(
            "timeline.trimVideo",
            &obj(&[
                ("timeline", Value::from(timeline)),
                ("clip", Value::from(1)),
                ("edge", Value::from("in")),
                ("time", Value::from(rate_tick(190))),
            ]),
        )?;
        let laid = sound(&session);
        assert_eq!(
            laid.get(1).map(|clip| (clip.0, clip.1)),
            Some((190, 10)),
            "{laid:?}"
        );
        // Moved 15 frames on, with a gap before it: its sound goes along.
        session.execute(
            "timeline.moveVideo",
            &obj(&[
                ("timeline", Value::from(timeline)),
                ("clip", Value::from(1)),
                ("time", Value::from(rate_tick(45))),
            ]),
        )?;
        let laid = sound(&session);
        assert_eq!(laid.get(1).map(|clip| clip.0), Some(45), "{laid:?}");
        // Removed: its sound goes, the first clip's stays.
        session.execute(
            "timeline.removeVideo",
            &obj(&[
                ("timeline", Value::from(timeline)),
                ("clip", Value::from(1)),
            ]),
        )?;
        assert_eq!(sound(&session), [(0, 0, Some(30))]);
        Ok(())
    }

    /// A DVD-ready program stream of `pictures` flat NTSC pictures with `frames` frames (32 ms each) of Dolby Digital
    /// silence.
    fn video_with_sound(pictures: usize, frames: usize) -> Result<Vec<u8>, Box<dyn Error>> {
        use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
        use disccraft_psmux::{es, mux, sink};
        let mut encoder = Encoder::new(EncoderConfig {
            standard: disccraft_mpeg2venc::Standard::Ntsc,
            gop_size: 12,
            bitrate: 2_000_000,
            max_bitrate: 4_000_000,
            wide: false,
            format: Format::Sd,
            pulldown: false,
        })?;
        let frame = disccraft_mpeg2venc::Frame420 {
            width: 720,
            height: 480,
            y: vec![90; 720 * 480],
            cb: vec![128; 360 * 240],
            cr: vec![128; 360 * 240],
        };
        let mut video = Vec::new();
        for _ in 0..pictures {
            video.extend(encoder.encode_frame(&frame)?);
        }
        video.extend(encoder.finish());
        let sound = disccraft_ac3enc::silent_frame(2, false, 192)?.repeat(frames);
        // (A title starts 0.3 s in, the first pictures being sent before.)
        let parsed = es::mpeg2v::parse_video(&video, 8_100_000)?;
        let start = parsed.pictures.first().ok_or("no picture")?.pts;
        let mut out = sink::MemorySink::default();
        mux::mux_vobs(
            &mux::MuxInput {
                video: &parsed,
                video_data: &video,
                audio: vec![mux::AudioSource::Ac3 {
                    stream: &es::ac3::parse_ac3(&sound, start)?,
                    data: &sound,
                }],
                audio_start_pts: start,
                subpictures: Vec::new(),
                cell_starts: vec![0],
                vob_id: 1,
                ntsc: true,
            },
            &mut out,
        )?;
        Ok(out.sectors.concat())
    }

    /// M6.1217: chapters set in the empty stretch in front of an MPEG-2 clip used as it is stay where they are put; when
    /// the clip is moved under them they go to its GOPs, and undo puts them back; so does one past the end that an appended
    /// clip comes under. (They stayed between two GOPs, and the disc started one at the nearest GOP, up to two frames before
    /// the marker.) M6.1323: to the nearest GOP, as Encore CS6's build puts them, without passing another chapter.
    #[test]
    fn chapters_a_clip_is_moved_under_go_to_its_gops() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("chapters-under-a-clip")?;
        let video = dir.path().join("clip.m2v");
        fs::write(&video, ten_gops())?;
        let mut session = Session::new();
        let asset = session.project.add_asset(&video)?;
        let timeline = session.project.add_timeline(asset, None)?;
        let rate = session.project.settings.frame_rate();
        let chapters = |session: &Session| -> Vec<i64> {
            let found = session.project.timeline(timeline);
            found
                .iter()
                .flat_map(|found| &found.chapters)
                .map(|chapter| rate.frame_at(chapter.time))
                .collect()
        };
        let move_to = |session: &mut Session, frame: i64| {
            session.execute(
                "timeline.moveVideo",
                &serde_json::json!({"timeline": timeline.0, "clip": 0, "time": rate.tick_of(frame).0}),
            )
        };
        // The clip (130 frames, a GOP every 13) 30 frames on; two chapters in the black in front of it.
        move_to(&mut session, 30)?;
        for frame in [20, 25] {
            session.execute(
                "timeline.addChapter",
                &serde_json::json!({"timeline": timeline.0, "time": rate.tick_of(frame).0}),
            )?;
        }
        assert_eq!(chapters(&session), [0, 20, 25]);
        // On frame 22: the one still in front of it stays; the other, on the clip's third frame, goes to its first GOP.
        move_to(&mut session, 22)?;
        assert_eq!(chapters(&session), [0, 20, 22]);
        session.undo()?;
        assert_eq!(chapters(&session), [0, 20, 25]);
        // On frame 0: the first is nearer the GOP on frame 26, but that is past the second, which goes there: it goes to
        // the one on frame 13.
        move_to(&mut session, 0)?;
        assert_eq!(chapters(&session), [0, 13, 26]);
        // One past the end (as an older project may have it) is in the clip appended there, which has a chapter at its
        // start (frame 130): on its frame 20, it goes to that clip's nearest GOP, on frame 156 (143 before M6.1323).
        session
            .project
            .add_chapter(timeline, rate.tick_of(150), None)?;
        session.execute(
            "timeline.appendVideo",
            &serde_json::json!({"timeline": timeline.0, "asset": asset.0}),
        )?;
        assert_eq!(chapters(&session), [0, 13, 26, 130, 156]);
        Ok(())
    }

    /// M6.935: in a timeline with a clip that is encoded, chapters in the others, whose video goes on the disc as it
    /// is, still go to their GOPs, where the disc has them. M6.1652: and so does one in the encoded clip, an MPEG-2
    /// program stream, as in Encore CS6 (docs/encore-behavior.md 9.150; it stayed where it was put).
    #[test]
    fn chapters_snap_in_the_clips_used_as_they_are() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("mixed-chapters")?;
        let mut session = Session::new();
        let stream = video_with_sound(60, 63)?;
        let mut assets = Vec::new();
        for name in ["kept.mpg", "coded.mpg"] {
            let path = dir.path().join(name);
            fs::write(&path, &stream)?;
            assets.push(session.project.add_asset(&path)?);
        }
        let [kept, coded] = assets[..] else {
            return Err("assets".into());
        };
        session.execute(
            "asset.setTranscode",
            &serde_json::json!({"asset": coded.0, "kbps": 4000}),
        )?;
        // 60 frames each: as it is, encoded, as it is.
        let timeline = session.project.add_timeline(kept, None)?;
        for asset in [coded, kept] {
            session.execute(
                "timeline.appendVideo",
                &serde_json::json!({"timeline": timeline.0, "asset": asset.0}),
            )?;
        }
        let rate = session.project.settings.frame_rate();
        let chapters = |session: &Session| -> Vec<i64> {
            let found = session.project.timeline(timeline);
            found
                .iter()
                .flat_map(|found| &found.chapters)
                .map(|chapter| rate.frame_at(chapter.time))
                .collect()
        };
        assert_eq!(chapters(&session), [0, 60, 120]);
        // GOPs of 12; the last of the first clip is taken by the second one that asks for it, and the next place is the
        // next clip's start, where a chapter is.
        for (frame, at) in [
            (20, Some(12)),
            (80, Some(72)),
            (140, Some(132)),
            (59, Some(48)),
        ] {
            let before = chapters(&session);
            session.execute(
                "timeline.addChapter",
                &serde_json::json!({"timeline": timeline.0, "time": rate.tick_of(frame).0}),
            )?;
            let added: Vec<i64> = chapters(&session)
                .into_iter()
                .filter(|frame| !before.contains(frame))
                .collect();
            assert_eq!(added, Vec::from_iter(at), "{frame}");
        }
        assert!(
            session
                .execute(
                    "timeline.addChapter",
                    &serde_json::json!({"timeline": timeline.0, "time": rate.tick_of(59).0}),
                )
                .is_err()
        );
        Ok(())
    }

    /// The frames of the chapters of `timeline` in `session`.
    fn chapter_frames(session: &Session, timeline: disccraft_project::TimelineId) -> Vec<i64> {
        let rate = session.project.settings.frame_rate();
        let found = session.project.timeline(timeline);
        found
            .iter()
            .flat_map(|found| &found.chapters)
            .map(|chapter| rate.frame_at(chapter.time))
            .collect()
    }

    /// M6.1652: as Encore CS6 (docs/encore-behavior.md 9.150), a chapter in an MPEG-2 elementary stream that the disc
    /// converts goes to its GOPs too: one set to be transcoded on a DVD, and one an HD Blu-ray converts (Encore's
    /// MPEG-2 set to transcode, and its SD MPEG-2 in a Blu-ray project of 1920 x 1080). It is added at the GOP at or
    /// before it, as before, and moved to the nearest one, or not at all when another chapter is there (Encore's marker
    /// drag and the In of a chapter's Properties), also in a clip used as it is. Not one of a file at another rate (an
    /// NTSC file on a PAL disc). (A chapter in a converted clip stayed where it was put, and a moved one went to the
    /// GOP at or before.)
    #[test]
    fn chapters_go_to_the_gops_of_mpeg_that_is_converted() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("converted-mpeg-chapters")?;
        let video = dir.path().join("clip.m2v");
        fs::write(&video, ten_gops())?;
        // (A GOP every 13 frames: 52, 65, 91 and 104 among them.)
        for kind in ["kept", "transcoded", "hd", "pal"] {
            let mut session = Session::new();
            match kind {
                "hd" => {
                    session.project.settings.kind = disccraft_project::DiscKind::BluRay;
                    session.project.settings.bd_video = disccraft_project::BdVideo::Hd1080i59;
                }
                "pal" => session.project.settings.standard = disccraft_project::VideoStandard::Pal,
                _ => {}
            }
            let asset = session.project.add_asset(&video)?;
            if kind == "transcoded" {
                session.execute(
                    "asset.setTranscode",
                    &serde_json::json!({"asset": asset.0, "kbps": 4000}),
                )?;
            }
            let timeline = session.project.add_timeline(asset, None)?;
            let rate = session.project.settings.frame_rate();
            let add = |session: &mut Session, frame: i64| {
                session.execute(
                    "timeline.addChapter",
                    &serde_json::json!({"timeline": timeline.0, "time": rate.tick_of(frame).0}),
                )
            };
            let move_to = |session: &mut Session, chapter: usize, frame: i64| {
                session.execute(
                    "timeline.moveChapter",
                    &serde_json::json!({"timeline": timeline.0, "chapter": chapter, "time": rate.tick_of(frame).0}),
                )
            };
            let gops = kind != "pal";
            add(&mut session, 60)?;
            assert_eq!(
                chapter_frames(&session, timeline),
                [0, if gops { 52 } else { 60 }],
                "{kind}"
            );
            move_to(&mut session, 1, 62)?;
            assert_eq!(
                chapter_frames(&session, timeline),
                [0, if gops { 65 } else { 62 }],
                "{kind}"
            );
            add(&mut session, 100)?;
            // The nearest GOP of frame 64 has a chapter: it stays.
            let moved = move_to(&mut session, 2, 64);
            assert_eq!(moved.is_ok(), !gops, "{kind}");
            assert_eq!(
                chapter_frames(&session, timeline),
                if gops {
                    vec![0, 65, 91]
                } else {
                    vec![0, 62, 64]
                },
                "{kind}"
            );
        }
        Ok(())
    }

    /// M6.1652: chapters an older DiscCraft put between the GOPs of a converted MPEG-2 clip stay there when the project
    /// is opened again and when the clip is trimmed: only a chapter added or moved goes to a GOP
    /// (docs/encore-behavior.md 9.150).
    #[test]
    fn chapters_put_before_in_converted_mpeg_stay_where_they_are() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("converted-mpeg-chapters-kept")?;
        let video = dir.path().join("clip.m2v");
        fs::write(&video, ten_gops())?;
        let mut session = Session::new();
        let asset = session.project.add_asset(&video)?;
        session.execute(
            "asset.setTranscode",
            &serde_json::json!({"asset": asset.0, "kbps": 4000}),
        )?;
        let timeline = session.project.add_timeline(asset, None)?;
        let rate = session.project.settings.frame_rate();
        for frame in [60, 100] {
            session
                .project
                .add_chapter(timeline, rate.tick_of(frame), None)?;
        }
        let saved = dir.path().join("before.dcproj");
        session.execute("file.saveAs", &serde_json::json!({ "path": saved }))?;
        let mut opened = Session::new();
        opened.execute("file.open", &serde_json::json!({ "path": saved }))?;
        assert_eq!(chapter_frames(&opened, timeline), [0, 60, 100]);
        opened.execute(
            "timeline.trimVideo",
            &serde_json::json!({"timeline": timeline.0, "clip": 0, "edge": "out", "time": rate.tick_of(120).0}),
        )?;
        assert_eq!(chapter_frames(&opened, timeline), [0, 60, 100]);
        Ok(())
    }

    /// M6.861: sounds linked to pictures stay off the other sounds of their track: a moved clip stops where its sound
    /// would meet one, a sound that runs into the next ends where that starts, an edit that would cover one is
    /// refused, and a sound trimmed shorter than its picture stays so.
    #[test]
    fn linked_sounds_do_not_lie_over_others() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("linked_sounds")?;
        let path = dir.path().join("talk.vob");
        // 60 pictures, and a sound a little longer (63 frames of 32 ms: 60.4 pictures).
        fs::write(&path, video_with_sound(60, 63)?)?;
        let mut session = Session::new();
        session.project.settings.kind = disccraft_project::DiscKind::BluRay;
        session.project.settings.bd_video = disccraft_project::BdVideo::Hd1080p23;
        let video = value_u64(
            &session.execute("asset.import", &obj(&[("path", string_value(&path))]))?,
            "asset",
        )?;
        let timeline = value_u64(
            &session.execute("timeline.create", &obj(&[("asset", Value::from(video))]))?,
            "timeline",
        )?;
        let run = |session: &mut Session, id: &str, mut params: Value| {
            if let Value::Object(params) = &mut params {
                let _ = params.insert("timeline".to_owned(), Value::from(timeline));
            }
            session.execute(id, &params)
        };
        let sound = |session: &Session| -> Vec<(u32, u32, Option<u32>)> {
            session
                .project
                .timeline(disccraft_project::TimelineId(timeline))
                .and_then(|found| found.audio.first())
                .map(|track| {
                    let clips = track.clips();
                    let clips = clips.iter();
                    clips
                        .map(|(_, clip)| (clip.start, clip.trim_start, clip.trim_end))
                        .collect()
                })
                .unwrap_or_default()
        };
        use serde_json::json;
        assert_eq!(sound(&session), [(0, 0, None)]);
        // Another clip of the same file's sound behind it, at frame 70.
        run(
            &mut session,
            "timeline.addAudioClip",
            json!({"track": 0, "asset": video, "time": rate_tick(70)}),
        )?;
        // The picture can go on as far as its sound can: to 10 (60 frames before 70).
        let moved = run(
            &mut session,
            "timeline.moveVideo",
            json!({"clip": 0, "time": rate_tick(30)}),
        )?;
        assert_eq!(moved.get("gap"), Some(&Value::from(10)));
        assert_eq!(sound(&session), [(10, 0, Some(60)), (70, 0, None)]);
        // The out point taken back to 40, the second sound put right behind: then the picture grows again, and its
        // sound goes on only as far as there is room.
        run(
            &mut session,
            "timeline.trimVideo",
            json!({"clip": 0, "edge": "out", "time": rate_tick(50)}),
        )?;
        run(
            &mut session,
            "timeline.moveAudio",
            json!({"track": 0, "clip": 1, "time": rate_tick(55)}),
        )?;
        assert_eq!(sound(&session), [(10, 0, Some(40)), (55, 0, None)]);
        run(
            &mut session,
            "timeline.trimVideo",
            json!({"clip": 0, "edge": "out", "time": rate_tick(70)}),
        )?;
        assert_eq!(sound(&session), [(10, 0, Some(45)), (55, 0, None)]);
        // That sound, shorter than its picture now, stays so when the clip moves.
        run(
            &mut session,
            "timeline.moveVideo",
            json!({"clip": 0, "time": rate_tick(4)}),
        )?;
        assert_eq!(sound(&session), [(4, 0, Some(45)), (55, 0, None)]);
        // A silent stretch of the track, then a third clip with its sound; the first two clips' edits move it back.
        run(
            &mut session,
            "timeline.appendVideo",
            json!({"asset": video}),
        )?;
        let laid = sound(&session);
        assert_eq!(laid, [(4, 0, Some(45)), (55, 0, Some(9)), (64, 0, None)]);
        // Trimmed to 30 pictures, the first clip leaves the second and its sound where they are (M6.1307; before, they
        // came to 34, over the sound at 55, and the edit was refused).
        run(
            &mut session,
            "timeline.trimVideo",
            json!({"clip": 0, "edge": "out", "time": rate_tick(34)}),
        )?;
        assert_eq!(
            sound(&session),
            [(4, 0, Some(30)), (55, 0, Some(9)), (64, 0, None)]
        );
        // Taken back to 59: its sound runs into the one at 55, and ends there.
        run(
            &mut session,
            "timeline.trimVideo",
            json!({"clip": 0, "edge": "out", "time": rate_tick(59)}),
        )?;
        assert_eq!(
            sound(&session),
            [(4, 0, Some(51)), (55, 0, Some(9)), (64, 0, None)]
        );
        // The second clip's head trimmed by 20 frames, and the sound at 55 moved to 70 in the room that leaves: the head
        // taken back to 64 would put its sound over that one, and is refused.
        run(
            &mut session,
            "timeline.trimVideo",
            json!({"clip": 1, "edge": "in", "time": rate_tick(84)}),
        )?;
        run(
            &mut session,
            "timeline.moveAudio",
            json!({"track": 0, "clip": 1, "time": rate_tick(70)}),
        )?;
        assert_eq!(
            sound(&session),
            [(4, 0, Some(51)), (70, 0, Some(9)), (84, 20, Some(60))]
        );
        let before = session.project.clone();
        let refused = run(
            &mut session,
            "timeline.trimVideo",
            json!({"clip": 1, "edge": "in", "time": rate_tick(64)}),
        );
        let message = refused
            .err()
            .ok_or("the sounds lie over one another")?
            .to_string();
        assert!(
            message.contains("audio track 1") && message.contains("move or remove"),
            "{message}"
        );
        assert_eq!(session.project, before);
        // Taken back to 80 only: its sound starts where the one at 70 ends.
        run(
            &mut session,
            "timeline.trimVideo",
            json!({"clip": 1, "edge": "in", "time": rate_tick(80)}),
        )?;
        assert_eq!(
            sound(&session),
            [(4, 0, Some(51)), (70, 0, Some(9)), (80, 16, Some(60))]
        );
        Ok(())
    }

    /// M6.881: the last clip moved up leaves no chapter behind the end of the timeline: the ones of the empty stretch that
    /// was in front of it go with the stretch, with a poster frame there. (In the stretch a chapter stays on the frame it
    /// is put on, beside video that goes on the disc as it is too; it went to a GOP of a clip.)
    #[test]
    fn a_clip_moved_up_takes_the_stretch_before_it_away() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("moved_up")?;
        let path = dir.path().join("talk.vob");
        fs::write(&path, video_with_sound(60, 63)?)?;
        let mut session = Session::new();
        let video = value_u64(
            &session.execute("asset.import", &obj(&[("path", string_value(&path))]))?,
            "asset",
        )?;
        let timeline = value_u64(
            &session.execute("timeline.create", &obj(&[("asset", Value::from(video))]))?,
            "timeline",
        )?;
        let id = disccraft_project::TimelineId(timeline);
        let frame = |frame: i64| disccraft_project::FrameRate::FPS_29_97.tick_of(frame);
        let run = |session: &mut Session, id: &str, params: Value| {
            let mut params = params.as_object().cloned().unwrap_or_default();
            let _ = params.insert("timeline".to_owned(), Value::from(timeline));
            session.execute(id, &Value::Object(params))
        };
        let chapters = |session: &Session| -> Vec<disccraft_project::Tick> {
            let found = session.project.timeline(id);
            found.map_or_else(Vec::new, |found| {
                found.chapters.iter().map(|chapter| chapter.time).collect()
            })
        };
        let mv = "timeline.moveVideo";
        run(&mut session, mv, json!({"clip": 0, "time": frame(300).0}))?;
        for at in [40, 200, 312] {
            run(
                &mut session,
                "timeline.addChapter",
                json!({"time": frame(at).0}),
            )?;
        }
        let poster = json!({"chapter": 1, "time": frame(250).0});
        run(&mut session, "timeline.setPosterFrame", poster)?;
        assert_eq!(chapters(&session), [0, 40, 200, 312].map(frame));
        // The clip plays from 100 to 160 now: the chapter at 200 is gone, the clip's own is at 112.
        run(&mut session, mv, json!({"clip": 0, "time": frame(100).0}))?;
        assert_eq!(chapters(&session), [0, 40, 112].map(frame));
        let found = session.project.timeline(id).ok_or("no timeline")?;
        assert_eq!(
            found.chapters.get(1).and_then(|chapter| chapter.poster),
            None
        );
        // Moved on, it takes nothing away.
        run(&mut session, mv, json!({"clip": 0, "time": frame(200).0}))?;
        assert_eq!(chapters(&session), [0, 40, 212].map(frame));
        Ok(())
    }

    /// M6.361: an appended clip's sound goes on the timeline at the clip's place, as Encore lays it beside the
    /// picture: on the track of the clips' sounds (the one before cut at the join), or a new track of all the
    /// clips' sounds when there was none; a clip without sound adds none. (M6.1617: the clip without sound is the tests'
    /// video, made without ffmpeg.)
    #[test]
    fn an_appended_clips_sound_goes_beside_it() -> Result<(), Box<dyn Error>> {
        let with_sound =
            PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures/h264_aac.mp4");
        if !with_sound.is_file() {
            disccraft_test_support::skipped(
                "no target/fixtures/h264_aac.mp4 (made by the transcode tests with ffmpeg)",
            );
            return Ok(());
        }
        let dir = disccraft_test_support::TempDir::new("appended-sound")?;
        let silent = dir.join("ntsc.m2v");
        disccraft_test_support::made::video(&silent)?;
        let mut session = Session::new();
        let import = |session: &mut Session, path: &PathBuf| -> Result<u64, Box<dyn Error>> {
            value_u64(
                &session.execute("asset.import", &obj(&[("path", string_value(path))]))?,
                "asset",
            )
        };
        let (sound, quiet) = (
            import(&mut session, &with_sound)?,
            import(&mut session, &silent)?,
        );
        let create = |session: &mut Session, asset: u64| -> Result<u64, Box<dyn Error>> {
            value_u64(
                &session.execute("timeline.create", &obj(&[("asset", Value::from(asset))]))?,
                "timeline",
            )
        };
        let append = |session: &mut Session, timeline: u64, asset: u64| {
            session.execute(
                "timeline.appendVideo",
                &obj(&[
                    ("timeline", Value::from(timeline)),
                    ("asset", Value::from(asset)),
                ]),
            )
        };
        let rate = session.project.settings.frame_rate();
        let join_frame = |appended: &Value| {
            appended
                .get("time")
                .and_then(Value::as_i64)
                .map(|ticks| u32::try_from(rate.frame_at(super::Tick(ticks))).unwrap_or(0))
        };
        let clips = |session: &Session, timeline: u64, track: usize| {
            session
                .project
                .timeline(disccraft_project::TimelineId(timeline))
                .and_then(|found| found.audio.get(track))
                .map(|track| {
                    track
                        .clips()
                        .into_iter()
                        .map(|(_, clip)| clip)
                        .collect::<Vec<_>>()
                })
                .unwrap_or_default()
        };

        // Audio 1 is the first clip's sound; the second clip's joins it at the join, its first clip trimmed at its
        // out point is cut there.
        let movie = create(&mut session, sound)?;
        if let Some(found) = session
            .project
            .timeline_mut(disccraft_project::TimelineId(movie))
        {
            found.video_trims = vec![disccraft_project::ClipTrim {
                start: 0,
                end: Some(30),
            }];
        }
        let appended = append(&mut session, movie, sound)?;
        assert_eq!(appended.get("audioTrack"), Some(&Value::from(0)));
        let at = join_frame(&appended).ok_or("no join")?;
        assert_eq!(at, 30);
        let laid = clips(&session, movie, 0);
        assert_eq!(laid.len(), 2);
        assert_eq!(
            laid.first().map(|clip| (clip.start, clip.trim_end)),
            Some((0, Some(30)))
        );
        assert_eq!(
            laid.get(1)
                .map(|clip| (clip.asset.0, clip.start, clip.trim_start, clip.trim_end)),
            Some((sound, 30, 0, None))
        );
        // A clip without sound adds none.
        let appended = append(&mut session, movie, quiet)?;
        assert_eq!(appended.get("audioTrack"), Some(&Value::Null));
        assert_eq!(clips(&session, movie, 0).len(), 2);

        // A timeline of a silent video has no track: the appended clip's sound makes one, from the join.
        let silent_movie = create(&mut session, quiet)?;
        let appended = append(&mut session, silent_movie, sound)?;
        assert_eq!(appended.get("audioTrack"), Some(&Value::from(0)));
        let at = join_frame(&appended).ok_or("no join")?;
        assert!(at > 0);
        let laid = clips(&session, silent_movie, 0);
        assert_eq!(
            laid.iter()
                .map(|clip| (clip.asset.0, clip.start))
                .collect::<Vec<_>>(),
            [(sound, at)]
        );
        // A track of another file's sound is left alone.
        let other = create(&mut session, quiet)?;
        session.execute(
            "timeline.addAudioTrack",
            &obj(&[
                ("timeline", Value::from(other)),
                ("asset", Value::from(sound)),
            ]),
        )?;
        let appended = append(&mut session, other, sound)?;
        assert_eq!(appended.get("audioTrack"), Some(&Value::Null));
        assert_eq!(clips(&session, other, 0).len(), 1);
        Ok(())
    }

    /// A clip moves along the track by frames and leaves a gap (Encore); it stops at the clip before it and at the
    /// clip after it, which stays where it is; its chapters go with it; removing it takes its gap along.
    #[test]
    fn a_clip_moves_and_leaves_a_gap() -> Result<(), Box<dyn Error>> {
        let dir = temp_dir("move-clip")?;
        let video = dir.join("clip.m2v");
        fs::write(&video, ten_gops())?;
        let mut session = Session::new();
        let asset = session.project.add_asset(&video)?;
        let timeline = session.project.add_timeline(asset, None)?;
        for _ in 0..2 {
            session.execute(
                "timeline.appendVideo",
                &serde_json::json!({ "timeline": timeline.0, "asset": asset.0 }),
            )?;
        }
        let starts = |session: &mut Session| -> Result<Vec<i64>, String> {
            let clips = session.execute(
                "timeline.clips",
                &serde_json::json!({ "timeline": timeline.0 }),
            )?;
            Ok(clips
                .get("clips")
                .and_then(Value::as_array)
                .map(|clips| {
                    clips
                        .iter()
                        .filter_map(|clip| clip.get("start").and_then(Value::as_i64))
                        .collect()
                })
                .unwrap_or_default())
        };
        let chapters = |session: &Session| -> Vec<i64> {
            session
                .project
                .timeline(timeline)
                .map(|found| found.chapters.iter().map(|c| c.time.0).collect())
                .unwrap_or_default()
        };
        let frames = |ticks: Vec<i64>| -> Vec<i64> {
            ticks
                .into_iter()
                .map(|t| (t + rate_tick(1) / 2) / rate_tick(1))
                .collect()
        };
        assert_eq!(frames(starts(&mut session)?), [0, 130, 260]);
        let mv = |session: &mut Session, clip: usize, frame: i64| {
            session.execute(
                "timeline.moveVideo",
                &serde_json::json!({ "timeline": timeline.0, "clip": clip, "time": rate_tick(frame) }),
            )
        };
        // The last clip goes as far as asked: a gap of 40 frames.
        mv(&mut session, 2, 300)?;
        assert_eq!(frames(starts(&mut session)?), [0, 130, 300]);
        assert_eq!(frames(chapters(&session)), [0, 130, 300]);
        // The middle clip moves into the gap; the last clip stays. Past the last clip it stops at it.
        mv(&mut session, 1, 150)?;
        assert_eq!(frames(starts(&mut session)?), [0, 150, 300]);
        mv(&mut session, 1, 400)?;
        assert_eq!(frames(starts(&mut session)?), [0, 170, 300]);
        assert_eq!(frames(chapters(&session)), [0, 170, 300]);
        // It cannot go in front of the clip before it.
        mv(&mut session, 1, 10)?;
        assert_eq!(frames(starts(&mut session)?), [0, 130, 300]);
        // A chapter put into a gap stays there (M6.881): its black gets a GOP for it.
        let added = session.execute(
            "timeline.addChapter",
            &serde_json::json!({ "timeline": timeline.0, "time": rate_tick(280) }),
        )?;
        let at = added.get("time").and_then(Value::as_i64).ok_or("no time")?;
        assert_eq!(frames(vec![at]), [280]);
        // Removing the last clip takes its gap along, with that chapter.
        session.execute(
            "timeline.removeVideo",
            &serde_json::json!({ "timeline": timeline.0, "clip": 2 }),
        )?;
        assert_eq!(frames(starts(&mut session)?), [0, 130]);
        assert_eq!(frames(chapters(&session)), [0, 130]);
        assert!(
            session
                .project
                .timeline(timeline)
                .is_some_and(|t| !t.has_video_gaps())
        );
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M6.1320: the Timeline Default is one colour set of the project, as Encore's: changed with it chosen, it changes
    /// for every timeline and slideshow on it, not for one with a set of its own; such a set equal to it goes on it.
    #[test]
    fn the_timeline_default_is_shared() -> Result<(), Box<dyn Error>> {
        let dir = temp_dir("timeline-default")?;
        let mut session = Session::new();
        let video = session.project.add_asset(&dir.join("no-such.m2v"))?;
        let first = session.project.add_timeline(video, None)?;
        let second = session.project.add_timeline(video, None)?;
        let own = session.project.add_timeline(video, None)?;
        let show = session.project.add_slideshow(None)?;
        let groups = |fill: u8| {
            serde_json::json!([
                {"fill": [fill, 2, 3], "stroke": [4, 5, 6]},
                {"fill": [7, 8, 9], "stroke": [0, 0, 0]},
                {"fill": [10, 11, 12], "stroke": [13, 14, 15]},
            ])
        };
        session.execute(
            "timeline.setSubtitleColors",
            &serde_json::json!({ "timeline": own.0, "groups": groups(9) }),
        )?;
        let own_set = session.project.timeline_subtitle_colors(own);
        session.execute(
            "timeline.setSubtitleColors",
            &serde_json::json!({ "timeline": first.0, "groups": groups(1), "timelineDefault": true }),
        )?;
        let shared = session.project.timeline_default_colors();
        assert_eq!(shared.groups.first().map(|g| g.fill.rgb), Some([1, 2, 3]));
        assert_eq!(session.project.timeline_default_color_set, Some(shared));
        for timeline in [first, second] {
            assert_eq!(session.project.timeline_subtitle_colors(timeline), shared);
            assert_eq!(
                session
                    .project
                    .timeline(timeline)
                    .and_then(|t| t.subtitle_colors),
                None
            );
        }
        let shown = session.project.slideshow(show).map(|found| {
            session
                .project
                .subtitle_colors_or_default(found.subtitle_colors)
        });
        assert_eq!(shown, Some(shared));
        assert_eq!(session.project.timeline_subtitle_colors(own), own_set);
        // From the slideshow too; a slideshow given the Timeline Default's colours goes on it.
        session.execute(
            "slideshow.setSubtitleColors",
            &serde_json::json!({ "slideshow": show, "groups": groups(2), "timelineDefault": true }),
        )?;
        let shared = session.project.timeline_default_colors();
        assert_eq!(shared.groups.first().map(|g| g.fill.rgb), Some([2, 2, 3]));
        assert_eq!(session.project.timeline_subtitle_colors(second), shared);
        session.execute(
            "slideshow.setSubtitleColors",
            &serde_json::json!({ "slideshow": show, "groups": groups(2) }),
        )?;
        assert_eq!(
            session
                .project
                .slideshow(show)
                .and_then(|s| s.subtitle_colors),
            None
        );
        // A named set saved from a timeline on it has its colours; Encore's Timeline Default cannot be deleted.
        session.execute(
            "colorset.save",
            &serde_json::json!({ "name": "Kept", "timeline": second.0 }),
        )?;
        assert_eq!(
            session.project.subtitle_color_sets.get("Kept"),
            Some(&shared)
        );
        assert!(
            session
                .execute(
                    "colorset.delete",
                    &serde_json::json!({ "name": "Timeline Default" })
                )
                .is_err()
        );
        // Nothing changes for a timeline or a slideshow that is not there.
        for (command, params) in [
            (
                "timeline.setSubtitleColors",
                serde_json::json!({ "timeline": 999, "groups": groups(5), "timelineDefault": true }),
            ),
            (
                "slideshow.setSubtitleColors",
                serde_json::json!({ "slideshow": 999, "groups": groups(5), "timelineDefault": true }),
            ),
        ] {
            assert!(session.execute(command, &params).is_err(), "{command}");
        }
        assert_eq!(session.project.timeline_default_colors(), shared);
        // Back to DiscCraft's colours: the project file no longer has a Timeline Default.
        let plain = disccraft_project::SubtitleColorSet::default();
        let plain_groups: Vec<Value> = plain
            .groups
            .iter()
            .map(|g| serde_json::json!({"fill": g.fill.rgb, "fillOpacity": g.fill.opacity, "stroke": g.stroke.rgb, "strokeOpacity": g.stroke.opacity}))
            .collect();
        session.execute(
            "timeline.setSubtitleColors",
            &serde_json::json!({ "timeline": first.0, "groups": plain_groups, "timelineDefault": true }),
        )?;
        assert_eq!(session.project.timeline_default_color_set, None);
        // Undone, it is back.
        session.undo()?;
        assert_eq!(session.project.timeline_default_colors(), shared);
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    /// A colour set goes to a file and into a slideshow (Encore: the export and import buttons of the colour set
    /// dialog); what is not a colour set file is refused. M6.1329: the file is Encore's (.cs) unless the path ends in
    /// .dccolors, either is read by what it holds, and the set read joins the named sets under the file's name when that
    /// is free.
    #[test]
    fn a_colour_set_is_exported_and_imported() -> Result<(), Box<dyn Error>> {
        let dir = temp_dir("colour-set")?;
        let mut session = Session::new();
        let video = session.project.add_asset(&dir.join("no-such.m2v"))?;
        let timeline = session.project.add_timeline(video, None)?;
        let show = session.project.add_slideshow(None)?;
        session.execute(
            "timeline.setSubtitleColors",
            &serde_json::json!({ "timeline": timeline.0, "groups": [
                {"fill": [1, 2, 3], "fillOpacity": 40, "stroke": [4, 5, 6]},
                {"fill": [7, 8, 9], "stroke": [0, 0, 0], "strokeOpacity": 0},
                {"fill": [10, 11, 12], "stroke": [13, 14, 15]},
            ]}),
        )?;
        let file = dir.join("set.dccolors");
        session.execute(
            "colorset.export",
            &serde_json::json!({ "timeline": timeline.0, "path": file }),
        )?;
        assert!(fs::read_to_string(&file)?.contains(super::COLOR_SET_FORMAT));
        let read = session.execute(
            "colorset.import",
            &serde_json::json!({ "slideshow": show, "path": file }),
        )?;
        assert_eq!(
            read,
            serde_json::json!({ "name": "set", "saved": true, "taken": false })
        );
        let wanted = session
            .project
            .timeline(timeline)
            .and_then(|found| found.subtitle_colors)
            .ok_or("no colours")?;
        assert_eq!(
            wanted.groups.first().map(|g| (g.fill.rgb, g.fill.opacity)),
            Some(([1, 2, 3], 40))
        );
        assert_eq!(
            session
                .project
                .slideshow(show)
                .and_then(|s| s.subtitle_colors),
            Some(wanted)
        );
        // A named set of the project: saved from the timeline, applied to another timeline, deleted.
        let second = session.project.add_timeline(video, None)?;
        session.execute(
            "colorset.save",
            &serde_json::json!({ "name": " Warm ", "timeline": timeline.0 }),
        )?;
        assert!(session.project.subtitle_color_sets.contains_key("Warm"));
        session.execute(
            "colorset.apply",
            &serde_json::json!({ "name": "Warm", "timeline": second.0 }),
        )?;
        assert_eq!(
            session
                .project
                .timeline(second)
                .and_then(|found| found.subtitle_colors),
            Some(wanted)
        );
        assert!(
            session
                .execute(
                    "colorset.apply",
                    &serde_json::json!({ "name": "Cold", "timeline": second.0 })
                )
                .is_err()
        );
        assert!(
            session
                .execute(
                    "colorset.save",
                    &serde_json::json!({ "name": "  ", "timeline": second.0 })
                )
                .is_err()
        );
        session.execute("colorset.delete", &serde_json::json!({ "name": "Warm" }))?;
        assert_eq!(
            session
                .project
                .subtitle_color_sets
                .keys()
                .collect::<Vec<_>>(),
            ["set"]
        );
        // M6.1382: on the Timeline Default, as in Encore (it kept a copy).
        assert_eq!(
            session
                .project
                .timeline(second)
                .and_then(|found| found.subtitle_colors),
            None
        );
        // So is the timeline it was saved from (on it since): its colours again, its own.
        session
            .project
            .set_timeline_subtitle_colors(timeline, Some(wanted))?;
        // Encore's file: the name given in it, colour 0 black; read back into a timeline under a name taken already,
        // the colours only. The file's name, not the name in it, and a .dccolors file holding Encore's is read too.
        let encore = dir.join("set.cs");
        session.execute(
            "colorset.export",
            &serde_json::json!({ "timeline": timeline.0, "path": encore, "name": "Mine" }),
        )?;
        let text = fs::read_to_string(&encore)?;
        assert!(
            text.contains("<ustring>adobe_dvd_color_set</ustring>"),
            "{text}"
        );
        assert!(text.contains("<string>Mine</string>"), "{text}");
        let third = session.project.add_timeline(video, None)?;
        let read = session.execute(
            "colorset.import",
            &serde_json::json!({ "timeline": third.0, "path": encore }),
        )?;
        assert_eq!(
            read,
            serde_json::json!({ "name": "set", "saved": false, "taken": true })
        );
        // M6.1570: a name the caller lists another set by is taken too, and what is no list of names is refused.
        let other = dir.join("Default.cs");
        fs::copy(&encore, &other)?;
        let import = |session: &mut Session, reserved: Value| {
            session.execute(
                "colorset.import",
                &serde_json::json!({ "timeline": third.0, "path": other, "reserved": reserved }),
            )
        };
        assert!(import(&mut session, Value::from("Default")).is_err());
        assert_eq!(
            import(&mut session, serde_json::json!([7, "Default"]))?,
            serde_json::json!({ "name": "Default", "saved": false, "taken": true })
        );
        assert!(!session.project.subtitle_color_sets.contains_key("Default"));
        let imported = session
            .project
            .timeline(third)
            .and_then(|found| found.subtitle_colors)
            .ok_or("no colours")?;
        // Opacities go through Encore's contrasts (40 % is 6 of 15, read back as 40 %).
        assert_eq!(imported, wanted);
        let renamed = dir.join("Mine.dccolors");
        fs::copy(&encore, &renamed)?;
        let read = session.execute(
            "colorset.import",
            &serde_json::json!({ "timeline": third.0, "path": renamed }),
        )?;
        assert_eq!(read["saved"], true);
        assert_eq!(
            session.project.subtitle_color_sets.get("Mine"),
            Some(&wanted)
        );
        // Other files are refused.
        let other = dir.join("other.json");
        fs::write(&other, "{\"groups\": []}")?;
        assert!(
            session
                .execute(
                    "colorset.import",
                    &serde_json::json!({ "timeline": timeline.0, "path": other })
                )
                .is_err()
        );
        fs::write(&other, "not json")?;
        assert!(
            session
                .execute(
                    "colorset.import",
                    &serde_json::json!({ "timeline": timeline.0, "path": other })
                )
                .is_err()
        );
        fs::write(
            &other,
            "<?xml version='1.0'?>\n<prop.map version='4'><prop.list></prop.list></prop.map>\n",
        )?;
        assert!(
            session
                .execute(
                    "colorset.import",
                    &serde_json::json!({ "timeline": timeline.0, "path": other })
                )
                .is_err()
        );
        assert!(!session.project.subtitle_color_sets.contains_key("other"));
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M6.1382: a named subtitle colour set is shared by the timelines and slideshows on it, as in Encore
    /// (docs/encore-behavior.md 9.80, 9.102): two timelines and a slideshow put on "TS1", the colours changed for one of
    /// them change for all of them (another set and the Timeline Default stay), as one step of undo; deleting the set
    /// puts them on the Timeline Default. Before, each took a copy, which the set's changes did not reach.
    #[test]
    fn named_subtitle_sets_are_shared_by_their_timelines_and_slideshows()
    -> Result<(), Box<dyn Error>> {
        let dir = temp_dir("shared-subtitle-sets")?;
        let mut session = Session::new();
        let video = session.project.add_asset(&dir.join("no-such.m2v"))?;
        let [first, second, plain] = [
            session.project.add_timeline(video, None)?,
            session.project.add_timeline(video, None)?,
            session.project.add_timeline(video, None)?,
        ];
        let show = session.project.add_slideshow(None)?;
        let groups = |fill: u8| {
            serde_json::json!([
                {"fill": [fill, 2, 3], "stroke": [4, 5, 6]},
                {"fill": [7, 8, 9], "stroke": [0, 0, 0]},
                {"fill": [10, 11, 12], "stroke": [13, 14, 15]},
            ])
        };
        let colors = |session: &Session| -> Vec<Option<[u8; 3]>> {
            let project = &session.project;
            let show = project
                .slideshow(show)
                .map(|found| project.subtitle_colors_or_default(found.subtitle_colors));
            [first, second, plain]
                .iter()
                .map(|id| Some(project.timeline_subtitle_colors(*id)))
                .chain([show])
                .map(|set| set.and_then(|set| set.groups.first().map(|group| group.fill.rgb)))
                .collect()
        };
        session.execute(
            "timeline.setSubtitleColors",
            &serde_json::json!({ "timeline": first.0, "groups": groups(1) }),
        )?;
        session.execute(
            "colorset.save",
            &serde_json::json!({ "name": "TS1", "timeline": first.0 }),
        )?;
        for owner in [
            serde_json::json!({ "timeline": second.0 }),
            serde_json::json!({ "slideshow": show }),
        ] {
            let mut params = owner;
            params["name"] = Value::from("TS1");
            session.execute("colorset.apply", &params)?;
        }
        let default = session.project.timeline_default_colors();
        let default_fill = default.groups.first().map(|group| group.fill.rgb);
        assert_eq!(
            colors(&session),
            [
                Some([1, 2, 3]),
                Some([1, 2, 3]),
                default_fill,
                Some([1, 2, 3])
            ]
        );
        // Changed in the second timeline: the set, the first timeline and the slideshow change with it.
        session.execute(
            "timeline.setSubtitleColors",
            &serde_json::json!({ "timeline": second.0, "groups": groups(2) }),
        )?;
        assert_eq!(
            colors(&session),
            [
                Some([2, 2, 3]),
                Some([2, 2, 3]),
                default_fill,
                Some([2, 2, 3])
            ]
        );
        assert_eq!(
            session
                .project
                .subtitle_color_sets
                .get("TS1")
                .and_then(|set| set.groups.first().map(|group| group.fill.rgb)),
            Some([2, 2, 3])
        );
        // And in the slideshow.
        session.execute(
            "slideshow.setSubtitleColors",
            &serde_json::json!({ "slideshow": show, "groups": groups(3) }),
        )?;
        assert_eq!(
            colors(&session),
            [
                Some([3, 2, 3]),
                Some([3, 2, 3]),
                default_fill,
                Some([3, 2, 3])
            ]
        );
        // One step of undo.
        session.undo()?;
        assert_eq!(
            colors(&session),
            [
                Some([2, 2, 3]),
                Some([2, 2, 3]),
                default_fill,
                Some([2, 2, 3])
            ]
        );
        // Deleted: all of them on the Timeline Default.
        session.execute("colorset.delete", &serde_json::json!({ "name": "TS1" }))?;
        assert_eq!(colors(&session), [default_fill; 4]);
        for id in [first, second] {
            assert_eq!(
                session
                    .project
                    .timeline(id)
                    .and_then(|found| found.subtitle_colors),
                None
            );
        }
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    /// FilmCraft's chapter markers become chapter points (as Encore takes Premiere Pro's): snapped to GOP starts,
    /// named after the markers; a marker at the start names chapter 1; comment markers only with "all"; markers
    /// past the end are left out.
    #[test]
    fn filmcraft_chapter_markers_become_chapters() -> Result<(), Box<dyn Error>> {
        use filmcraft_project::{MarkerKind, Project, SequenceSettings};
        let dir = temp_dir("filmcraft-markers")?;
        let video = dir.join("clip.m2v");
        fs::write(&video, ten_gops())?;

        let second = filmcraft_time::TICKS_PER_SECOND;
        let mut film = Project::new("Film");
        let _ = film.new_sequence("Other", SequenceSettings::default(), 1, 1, None);
        let cut = film.new_sequence("Clip", SequenceSettings::default(), 1, 1, None);
        let label = serde_json::to_value(filmcraft_project::Label::Violet)?;
        let mut markers = Vec::new();
        for (id, ticks, name, kind) in [
            (901_u64, 0_i64, "Opening", MarkerKind::Chapter),
            (902, second, "Scene 2", MarkerKind::Chapter),
            (903, second * 2, "A note", MarkerKind::Comment),
            (904, second * 60, "Too late", MarkerKind::Chapter),
        ] {
            markers.push(serde_json::from_value(serde_json::json!({
                "id": id, "start": ticks, "duration": 0, "name": name, "comment": "",
                "kind": kind, "color": label,
            }))?);
        }
        film.sequence_mut(cut).ok_or("no sequence")?.markers = markers;
        let project_path = dir.join("film.fcproj");
        fs::write(&project_path, filmcraft_format::encode(&film, false))?;

        let mut session = Session::new();
        let asset = session.project.add_asset(&video)?;
        let timeline = session.project.add_timeline(asset, None)?;
        let listed = session.execute(
            "filmcraft.sequences",
            &serde_json::json!({ "path": project_path }),
        )?;
        let names: Vec<&str> = listed
            .get("sequences")
            .and_then(Value::as_array)
            .map(|list| {
                list.iter()
                    .filter_map(|s| s.get("name").and_then(Value::as_str))
                    .collect()
            })
            .unwrap_or_default();
        assert_eq!(names, ["Other", "Clip"]);

        // The sequence called like the video ("clip") is taken without being named.
        let result = session.execute(
            "timeline.importFilmCraftMarkers",
            &serde_json::json!({ "timeline": timeline.0, "path": project_path }),
        )?;
        assert_eq!(result.get("sequence").and_then(Value::as_str), Some("Clip"));
        assert_eq!(value_u64(&result, "added")?, 1);
        assert_eq!(value_u64(&result, "skipped")?, 1);
        let chapters = |session: &Session| -> Vec<(i64, String)> {
            session
                .project
                .timeline(timeline)
                .map(|found| {
                    found
                        .chapters
                        .iter()
                        .map(|c| (c.time.0, c.name.clone()))
                        .collect()
                })
                .unwrap_or_default()
        };
        // One second is frame 30, in the GOP that starts on frame 26.
        assert_eq!(
            chapters(&session),
            [
                (0, "Opening".to_owned()),
                (rate_tick(26), "Scene 2".to_owned())
            ]
        );

        // Every marker: the comment at two seconds (frame 60, GOP 52) comes too; the chapter that is there stays.
        let result = session.execute(
            "timeline.importFilmCraftMarkers",
            &serde_json::json!({ "timeline": timeline.0, "path": project_path, "sequence": "Clip", "all": true }),
        )?;
        assert_eq!(value_u64(&result, "added")?, 2);
        let times: Vec<i64> = chapters(&session).iter().map(|(time, _)| *time).collect();
        assert_eq!(times, [0, rate_tick(26), rate_tick(39), rate_tick(52)]);

        // An unknown sequence, and a file that is no project, are errors.
        assert!(
            session
                .execute(
                    "timeline.importFilmCraftMarkers",
                    &serde_json::json!({ "timeline": timeline.0, "path": project_path, "sequence": "Nope" }),
                )
                .is_err()
        );
        assert!(
            session
                .execute(
                    "timeline.importFilmCraftMarkers",
                    &serde_json::json!({ "timeline": timeline.0, "path": video }),
                )
                .is_err()
        );
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    /// A folder of the test's own, removed with the value (M6.629).
    fn temp_dir(name: &str) -> Result<disccraft_test_support::TempDir, Box<dyn Error>> {
        Ok(disccraft_test_support::TempDir::new(&format!(
            "engine-{name}"
        ))?)
    }

    fn string_value(path: &Path) -> Value {
        Value::String(path.to_string_lossy().into_owned())
    }

    fn obj(entries: &[(&str, Value)]) -> Value {
        let mut map = Map::new();
        for (key, value) in entries {
            map.insert((*key).to_string(), (*value).clone());
        }
        Value::Object(map)
    }

    fn value_u64(value: &Value, key: &str) -> Result<u64, Box<dyn Error>> {
        value
            .get(key)
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("missing {key}").into())
    }

    #[test]
    fn video_files_import_as_timelines_and_images_as_one_slideshow() -> Result<(), Box<dyn Error>> {
        let dir = temp_dir("import-as")?;
        let file = |name: &str| -> Result<Value, Box<dyn Error>> {
            let path = dir.join(name);
            fs::write(&path, b"fake")?;
            Ok(string_value(&path))
        };
        let mut session = Session::new();
        // Two videos: an asset and a timeline each, named after the file, in file name order; one undo step.
        let imported = session.execute(
            "timeline.import",
            &obj(&[(
                "paths",
                Value::Array(vec![file("clipB.mp4")?, file("clipA.mp4")?]),
            )]),
        )?;
        let timelines = imported
            .get("timelines")
            .and_then(Value::as_array)
            .ok_or("timelines")?;
        assert_eq!(timelines.len(), 2);
        let names: Vec<&str> = session
            .project
            .timelines
            .values()
            .map(|timeline| timeline.name.as_str())
            .collect();
        assert_eq!(names, vec!["clipA", "clipB"]);
        assert_eq!(session.project.assets.len(), 2);
        assert_eq!(session.undo_label(), Some("Import as Timeline"));
        session.undo()?;
        assert!(session.project.timelines.is_empty() && session.project.assets.is_empty());
        // M6.1336: a picture makes a timeline of a still clip, as in Encore.
        let imported = session.execute(
            "timeline.import",
            &obj(&[(
                "paths",
                Value::Array(vec![file("clip.mp4")?, file("still.png")?]),
            )]),
        )?;
        assert_eq!(
            imported
                .get("timelines")
                .and_then(Value::as_array)
                .map(Vec::len),
            Some(2)
        );
        session.undo()?;
        assert!(session.project.timelines.is_empty() && session.project.assets.is_empty());
        // A subtitle file is not a timeline: nothing is imported.
        assert!(
            session
                .execute(
                    "timeline.import",
                    &obj(&[(
                        "paths",
                        Value::Array(vec![file("clip.mp4")?, file("words.srt")?])
                    )]),
                )
                .is_err()
        );
        assert!(session.project.assets.is_empty());

        // Three images: one slideshow, the slides in file name order, named after the first.
        let imported = session.execute(
            "slideshow.import",
            &obj(&[(
                "paths",
                Value::Array(vec![
                    file("pic2.png")?,
                    file("pic1.png")?,
                    file("pic3.png")?,
                ]),
            )]),
        )?;
        let id = value_u64(&imported, "slideshow")?;
        let slideshow = session.project.slideshow(id).ok_or("slideshow")?;
        assert_eq!(slideshow.name, "pic1");
        let slides: Vec<String> = slideshow
            .slides
            .iter()
            .filter_map(|slide| session.project.assets.get(&slide.asset))
            .map(|asset| asset.name.clone())
            .collect();
        assert_eq!(slides, vec!["pic1", "pic2", "pic3"]);
        assert_eq!(session.undo_label(), Some("Import as Slideshow"));
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn a_timeline_keeps_its_own_aspect() -> Result<(), Box<dyn Error>> {
        let dir = temp_dir("aspect")?;
        let video = dir.join("movie.mp4");
        fs::write(&video, b"fake")?;
        let mut session = Session::new();
        let video_id = value_u64(
            &session.execute("asset.import", &obj(&[("path", string_value(&video))]))?,
            "asset",
        )?;
        let timeline_id = value_u64(
            &session.execute("timeline.create", &obj(&[("asset", Value::from(video_id))]))?,
            "timeline",
        )?;
        let wide = |session: &Session| {
            session.project.timelines.values().next().map(|timeline| {
                (
                    timeline.widescreen,
                    timeline.wide(&session.project.settings),
                )
            })
        };
        assert_eq!(wide(&session), Some((None, false)));
        session.execute(
            "timeline.setAspect",
            &obj(&[
                ("timeline", Value::from(timeline_id)),
                ("aspect", Value::from("16:9")),
            ]),
        )?;
        assert_eq!(wide(&session), Some((Some(true), true)));
        // The disc's aspect is every title's: the timeline follows it again.
        session.execute("disc.setAspect", &obj(&[("aspect", Value::from("4:3"))]))?;
        assert_eq!(wide(&session), Some((None, false)));
        session.execute("disc.setAspect", &obj(&[("aspect", Value::from("16:9"))]))?;
        assert_eq!(wide(&session), Some((None, true)));
        session.execute(
            "timeline.setAspect",
            &obj(&[
                ("timeline", Value::from(timeline_id)),
                ("aspect", Value::from("4:3")),
            ]),
        )?;
        assert_eq!(wide(&session), Some((Some(false), false)));
        assert!(
            session
                .execute(
                    "timeline.setAspect",
                    &obj(&[
                        ("timeline", Value::from(timeline_id)),
                        ("aspect", Value::from("2.35"))
                    ]),
                )
                .is_err()
        );
        session.undo()?;
        assert_eq!(wide(&session), Some((None, true)));
        // Undoing the disc's aspect gives the timeline its own back.
        session.undo()?;
        session.undo()?;
        assert_eq!(wide(&session), Some((Some(true), true)));
        Ok(())
    }

    #[test]
    fn overrides_are_set_checked_and_undone() -> Result<(), Box<dyn Error>> {
        let dir = temp_dir("override")?;
        let video = dir.join("movie.mp4");
        fs::write(&video, b"fake")?;
        let mut session = Session::new();
        let video_id = value_u64(
            &session.execute("asset.import", &obj(&[("path", string_value(&video))]))?,
            "asset",
        )?;
        let timeline_id = value_u64(
            &session.execute("timeline.create", &obj(&[("asset", Value::from(video_id))]))?,
            "timeline",
        )?;
        let menu = value_u64(&session.execute("menu.create", &obj(&[]))?, "menu")?;
        let set =
            |target: Value| obj(&[("timeline", Value::from(timeline_id)), ("target", target)]);
        let current = |session: &Session| {
            session
                .project
                .timelines
                .values()
                .next()
                .and_then(|timeline| timeline.override_link.clone())
        };
        session.execute(
            "timeline.setOverride",
            &set(obj(&[("menu", Value::from(menu))])),
        )?;
        assert!(matches!(
            current(&session),
            Some(disccraft_project::Link::Menu { .. })
        ));
        // A menu that does not exist is refused.
        assert!(
            session
                .execute(
                    "timeline.setOverride",
                    &set(obj(&[("menu", Value::from(999))]))
                )
                .is_err()
        );
        session.execute("timeline.setOverride", &set(Value::Null))?;
        assert_eq!(current(&session), None);
        session.undo()?;
        assert!(current(&session).is_some());
        Ok(())
    }

    /// M6.1310: a chapter's End Action and Override (Encore's chapter properties) are set, checked, cleared and undone.
    #[test]
    fn a_chapters_end_action_and_override_are_set_checked_and_undone() -> Result<(), Box<dyn Error>>
    {
        use disccraft_project::{Link, MenuId, TimelineId};
        let dir = temp_dir("chapter_end")?;
        let video = dir.join("movie.mp4");
        fs::write(&video, b"fake")?;
        let mut session = Session::new();
        let video_id = value_u64(
            &session.execute("asset.import", &obj(&[("path", string_value(&video))]))?,
            "asset",
        )?;
        let create = |session: &mut Session| -> Result<u64, Box<dyn Error>> {
            value_u64(
                &session.execute("timeline.create", &obj(&[("asset", Value::from(video_id))]))?,
                "timeline",
            )
        };
        let first = create(&mut session)?;
        let second = create(&mut session)?;
        let menu = value_u64(&session.execute("menu.create", &obj(&[]))?, "menu")?;
        let set = |target: Value| {
            obj(&[
                ("timeline", Value::from(first)),
                ("chapter", Value::from(0)),
                ("target", target),
            ])
        };
        let chapter = |session: &Session| {
            session
                .project
                .timeline(TimelineId(first))
                .and_then(|timeline| timeline.chapters.first())
                .map(|chapter| (chapter.end_action.clone(), chapter.override_link.clone()))
        };
        session.execute(
            "timeline.setChapterEndAction",
            &set(obj(&[("timeline", Value::from(second))])),
        )?;
        session.execute(
            "timeline.setChapterOverride",
            &set(obj(&[("menu", Value::from(menu))])),
        )?;
        assert_eq!(
            chapter(&session),
            Some((
                Link::Timeline {
                    id: TimelineId(second),
                    chapter: 0
                },
                Some(Link::Menu {
                    id: MenuId(menu),
                    button: None
                })
            ))
        );
        // A target that does not exist, and a chapter the timeline does not have, are refused.
        for (command, params) in [
            (
                "timeline.setChapterEndAction",
                set(obj(&[("menu", Value::from(999))])),
            ),
            (
                "timeline.setChapterOverride",
                set(obj(&[("menu", Value::from(999))])),
            ),
            (
                "timeline.setChapterEndAction",
                obj(&[
                    ("timeline", Value::from(first)),
                    ("chapter", Value::from(5)),
                    ("target", obj(&[("menu", Value::from(menu))])),
                ]),
            ),
        ] {
            assert!(session.execute(command, &params).is_err(), "{command}");
        }
        session.execute("timeline.setChapterOverride", &set(Value::Null))?;
        session.execute("timeline.setChapterEndAction", &set(Value::from("notSet")))?;
        assert_eq!(chapter(&session), Some((Link::NotSet, None)));
        session.undo()?;
        session.undo()?;
        assert!(matches!(
            chapter(&session),
            Some((Link::Timeline { .. }, Some(_)))
        ));
        // Removing the timeline it goes to takes the end action with it, as any link.
        session.execute(
            "project.remove",
            &obj(&[
                ("kind", Value::from("timeline")),
                ("id", Value::from(second)),
            ]),
        )?;
        assert!(matches!(chapter(&session), Some((Link::NotSet, Some(_)))));
        Ok(())
    }

    /// M6.1256: an end action and an override select an audio track and a subtitle as a button does (Encore's
    /// Specify Link): given with the link or alone, left as they are when left out, refused out of range, gone with a
    /// removed override, and undone.
    #[test]
    fn end_actions_and_overrides_select_streams() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{LinkStreams, SubtitleDefault, TimelineId};
        let dir = temp_dir("end_streams")?;
        let video = dir.join("movie.mp4");
        fs::write(&video, b"fake")?;
        let mut session = Session::new();
        let video_id = value_u64(
            &session.execute("asset.import", &obj(&[("path", string_value(&video))]))?,
            "asset",
        )?;
        let mut timelines = Vec::new();
        for _ in 0..2 {
            timelines.push(value_u64(
                &session.execute("timeline.create", &obj(&[("asset", Value::from(video_id))]))?,
                "timeline",
            )?);
        }
        let (a, b) = (timelines[0], timelines[1]);
        let to_a = obj(&[("timeline", Value::from(a))]);
        let streams = |session: &Session| {
            session
                .project
                .timeline(TimelineId(b))
                .map(|timeline| (timeline.end_action_streams, timeline.override_streams))
                .unwrap_or_default()
        };
        // As in the Encore test of docs/encore-behavior.md 9.41: b ends at a's first chapter with A3 S2, and its
        // override goes there with A2 S3.
        session.execute(
            "timeline.setEndAction",
            &obj(&[
                ("timeline", Value::from(b)),
                ("target", to_a.clone()),
                ("audio", Value::from(3)),
                ("subtitle", Value::from(2)),
            ]),
        )?;
        session.execute(
            "timeline.setOverride",
            &obj(&[
                ("timeline", Value::from(b)),
                ("target", to_a.clone()),
                ("audio", Value::from(2)),
                ("subtitle", Value::from(3)),
            ]),
        )?;
        let (end, over) = streams(&session);
        assert_eq!(
            end,
            LinkStreams {
                audio: Some(3),
                subtitle: SubtitleDefault::Stream(2)
            }
        );
        assert_eq!(
            over,
            LinkStreams {
                audio: Some(2),
                subtitle: SubtitleDefault::Stream(3)
            }
        );
        // A link alone keeps them; a number alone changes only that one.
        session.execute(
            "timeline.setEndAction",
            &obj(&[("timeline", Value::from(b)), ("target", to_a.clone())]),
        )?;
        assert_eq!(streams(&session).0, end);
        session.execute(
            "timeline.setEndAction",
            &obj(&[
                ("timeline", Value::from(b)),
                ("target", to_a.clone()),
                ("audio", Value::Null),
                ("subtitle", Value::from("off")),
            ]),
        )?;
        assert_eq!(
            streams(&session).0,
            LinkStreams {
                audio: None,
                subtitle: SubtitleDefault::Off
            }
        );
        // Out of range: refused, nothing changes.
        for (key, value) in [
            ("audio", Value::from(9)),
            ("audio", Value::from(0)),
            ("subtitle", Value::from(33)),
            ("subtitle", Value::from("on")),
        ] {
            assert!(
                session
                    .execute(
                        "timeline.setOverride",
                        &obj(&[
                            ("timeline", Value::from(b)),
                            ("target", to_a.clone()),
                            (key, value)
                        ]),
                    )
                    .is_err(),
                "{key}"
            );
        }
        assert_eq!(streams(&session).1, over);
        // A removed override takes its numbers with it; undo brings them back.
        session.execute(
            "timeline.setOverride",
            &obj(&[("timeline", Value::from(b)), ("target", Value::Null)]),
        )?;
        assert_eq!(streams(&session).1, LinkStreams::default());
        session.undo()?;
        assert_eq!(streams(&session).1, over);
        session.undo()?;
        assert_eq!(streams(&session).0, end);
        // The other holders' commands take the same parameters.
        let menu = value_u64(&session.execute("menu.create", &obj(&[]))?, "menu")?;
        let slideshow = value_u64(
            &session.execute("slideshow.create", &obj(&[]))?,
            "slideshow",
        )?;
        let playlist = value_u64(&session.execute("playlist.create", &obj(&[]))?, "playlist")?;
        let list = value_u64(
            &session.execute(
                "chapterplaylist.create",
                &obj(&[("timeline", Value::from(a))]),
            )?,
            "chapterPlaylist",
        )?;
        let numbers = [("audio", Value::from(4)), ("subtitle", Value::from(5))];
        for (command, key, id) in [
            ("menu.setEndAction", "menu", menu),
            ("menu.setOverride", "menu", menu),
            ("slideshow.setEndAction", "slideshow", slideshow),
            ("slideshow.setOverride", "slideshow", slideshow),
            ("playlist.setEndAction", "playlist", playlist),
            ("chapterplaylist.setEndAction", "chapterPlaylist", list),
            ("chapterplaylist.setOverride", "chapterPlaylist", list),
        ] {
            let mut params = vec![(key, Value::from(id)), ("target", to_a.clone())];
            params.extend(numbers.iter().cloned());
            session.execute(command, &obj(&params))?;
        }
        let four_five = LinkStreams {
            audio: Some(4),
            subtitle: SubtitleDefault::Stream(5),
        };
        let project = &session.project;
        let found_menu = project
            .menu(disccraft_project::MenuId(menu))
            .ok_or("menu")?;
        let show = project.slideshow(slideshow).ok_or("slideshow")?;
        let chapters = project.chapter_playlist(list).ok_or("chapter playlist")?;
        assert_eq!(
            [
                found_menu.end_action_streams,
                found_menu.override_streams,
                show.end_action_streams,
                show.override_streams,
                project
                    .playlist(playlist)
                    .ok_or("playlist")?
                    .end_action_streams,
                chapters.end_action_streams,
                chapters.override_streams,
            ],
            [four_five; 7]
        );
        Ok(())
    }

    /// M6.1262: a button's override, the disc's override, the Title button, a Menu Remote and a playlist's new item
    /// select an audio track and a subtitle as an end action does (Encore's Specify Link): given with the link, kept by
    /// a link alone, refused out of range, gone with a removed override or a cleared Title button, and undone.
    #[test]
    fn the_other_links_select_streams() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{LinkStreams, MenuId, SubtitleDefault, TimelineId};
        let dir = temp_dir("other_link_streams")?;
        let video = dir.join("movie.mp4");
        fs::write(&video, b"fake")?;
        let mut session = Session::new();
        let video_id = value_u64(
            &session.execute("asset.import", &obj(&[("path", string_value(&video))]))?,
            "asset",
        )?;
        let a = value_u64(
            &session.execute("timeline.create", &obj(&[("asset", Value::from(video_id))]))?,
            "timeline",
        )?;
        let to_a = obj(&[("timeline", Value::from(a))]);
        let menu = value_u64(&session.execute("menu.create", &obj(&[]))?, "menu")?;
        let to_menu = obj(&[("menu", Value::from(menu))]);
        session.execute(
            "menu.addButton",
            &obj(&[
                ("menu", Value::from(menu)),
                ("label", Value::from("Play")),
                ("target", to_a.clone()),
            ]),
        )?;
        let slideshow = value_u64(
            &session.execute("slideshow.create", &obj(&[]))?,
            "slideshow",
        )?;
        let playlist = value_u64(&session.execute("playlist.create", &obj(&[]))?, "playlist")?;
        let three_off = LinkStreams {
            audio: Some(3),
            subtitle: SubtitleDefault::Off,
        };
        let numbers = [("audio", Value::from(3)), ("subtitle", Value::from("off"))];
        let with = |pairs: &[(&str, Value)]| {
            let mut all: Vec<(&str, Value)> = pairs.to_vec();
            all.extend(numbers.iter().cloned());
            obj(&all)
        };
        session.execute(
            "button.setOverride",
            &with(&[
                ("menu", Value::from(menu)),
                ("button", Value::from(0)),
                ("target", to_menu.clone()),
            ]),
        )?;
        session.execute(
            "nav.setFirstPlayOverride",
            &with(&[("target", to_menu.clone())]),
        )?;
        session.execute("nav.setTitleRemote", &with(&[("target", to_menu.clone())]))?;
        session.execute(
            "timeline.setMenuRemote",
            &with(&[("timeline", Value::from(a)), ("target", to_menu.clone())]),
        )?;
        session.execute(
            "slideshow.setMenuRemote",
            &with(&[
                ("slideshow", Value::from(slideshow)),
                ("target", to_menu.clone()),
            ]),
        )?;
        session.execute(
            "playlist.addItem",
            &with(&[
                ("playlist", Value::from(playlist)),
                ("timeline", Value::from(a)),
            ]),
        )?;
        session.execute(
            "playlist.addItem",
            &obj(&[
                ("playlist", Value::from(playlist)),
                ("timeline", Value::from(a)),
            ]),
        )?;
        let all = |session: &Session| -> Result<[LinkStreams; 7], Box<dyn Error>> {
            let project = &session.project;
            let button = project
                .menu(MenuId(menu))
                .and_then(|menu| menu.buttons.first())
                .ok_or("button")?;
            let list = project.playlist(playlist).ok_or("playlist")?;
            Ok([
                button.override_streams,
                project.settings.first_play_override_streams,
                project.settings.title_remote_streams,
                project
                    .timeline(TimelineId(a))
                    .ok_or("a")?
                    .menu_remote_streams,
                project
                    .slideshow(slideshow)
                    .ok_or("slideshow")?
                    .menu_remote_streams,
                list.item_streams_of(0),
                list.item_streams_of(1),
            ])
        };
        let none = LinkStreams::default();
        assert_eq!(
            all(&session)?,
            [
                three_off, three_off, three_off, three_off, three_off, three_off, none
            ]
        );
        // A link alone keeps them.
        session.execute("nav.setTitleRemote", &obj(&[("target", to_menu.clone())]))?;
        session.execute(
            "timeline.setMenuRemote",
            &obj(&[("timeline", Value::from(a)), ("target", to_menu.clone())]),
        )?;
        assert_eq!(all(&session)?[2..4], [three_off, three_off]);
        // Out of range: refused, nothing added or changed.
        for (key, value) in [("audio", Value::from(9)), ("subtitle", Value::from(33))] {
            assert!(
                session
                    .execute(
                        "playlist.addItem",
                        &obj(&[
                            ("playlist", Value::from(playlist)),
                            ("timeline", Value::from(a)),
                            (key, value.clone()),
                        ]),
                    )
                    .is_err(),
                "{key}"
            );
            assert!(
                session
                    .execute(
                        "nav.setFirstPlayOverride",
                        &obj(&[("target", to_menu.clone()), (key, value)]),
                    )
                    .is_err(),
                "{key}"
            );
        }
        assert_eq!(
            session
                .project
                .playlist(playlist)
                .map(|list| list.items.len()),
            Some(2)
        );
        assert_eq!(all(&session)?[1], three_off);
        // A removed override and a cleared Title button take their numbers with them; undo brings them back.
        session.execute(
            "button.setOverride",
            &obj(&[
                ("menu", Value::from(menu)),
                ("button", Value::from(0)),
                ("target", Value::Null),
            ]),
        )?;
        session.execute("nav.setFirstPlayOverride", &obj(&[("target", Value::Null)]))?;
        session.execute(
            "nav.setTitleRemote",
            &obj(&[("target", Value::from("notSet"))]),
        )?;
        assert_eq!(all(&session)?[..3], [none, none, none]);
        session.undo()?;
        session.undo()?;
        session.undo()?;
        assert_eq!(all(&session)?[..3], [three_off, three_off, three_off]);
        Ok(())
    }

    #[test]
    fn user_ops_are_set_and_undone() -> Result<(), Box<dyn Error>> {
        let dir = temp_dir("user_ops")?;
        let video = dir.join("movie.mp4");
        fs::write(&video, b"fake")?;
        let mut session = Session::new();
        let video_id = value_u64(
            &session.execute("asset.import", &obj(&[("path", string_value(&video))]))?,
            "asset",
        )?;
        let timeline_id = value_u64(
            &session.execute("timeline.create", &obj(&[("asset", Value::from(video_id))]))?,
            "timeline",
        )?;
        let set = |names: &[&str]| {
            obj(&[
                ("timeline", Value::from(timeline_id)),
                (
                    "prohibited",
                    Value::Array(names.iter().map(|name| Value::from(*name)).collect()),
                ),
            ])
        };
        session.execute(
            "timeline.setUserOps",
            &set(&["rewind", "fastForward", "rewind"]),
        )?;
        let ops = |session: &Session| {
            session
                .project
                .timelines
                .values()
                .next()
                .map(|timeline| timeline.prohibited_ops.clone())
                .unwrap_or_default()
        };
        assert_eq!(
            ops(&session),
            vec![
                disccraft_project::UserOp::FastForward,
                disccraft_project::UserOp::Rewind
            ]
        );
        assert!(
            session
                .execute("timeline.setUserOps", &set(&["warp"]))
                .is_err()
        );
        assert!(
            session
                .execute(
                    "timeline.setUserOps",
                    &obj(&[("timeline", Value::from(timeline_id))])
                )
                .is_err()
        );
        session.undo()?;
        assert!(ops(&session).is_empty());
        Ok(())
    }

    #[test]
    fn an_audio_clip_moves_along_its_track() -> Result<(), Box<dyn Error>> {
        let dir = temp_dir("move_audio")?;
        let video = dir.join("movie.mp4");
        let audio = dir.join("audio.wav");
        fs::write(&video, b"fake")?;
        fs::write(&audio, b"fake")?;
        let mut session = Session::new();
        let video_id = value_u64(
            &session.execute("asset.import", &obj(&[("path", string_value(&video))]))?,
            "asset",
        )?;
        let audio_id = value_u64(
            &session.execute("asset.import", &obj(&[("path", string_value(&audio))]))?,
            "asset",
        )?;
        let timeline_id = value_u64(
            &session.execute("timeline.create", &obj(&[("asset", Value::from(video_id))]))?,
            "timeline",
        )?;
        session.execute(
            "timeline.addAudioTrack",
            &obj(&[
                ("timeline", Value::from(timeline_id)),
                ("asset", Value::from(audio_id)),
            ]),
        )?;
        let start = |session: &Session| {
            session
                .project
                .timeline(disccraft_project::TimelineId(timeline_id))
                .and_then(|timeline| timeline.audio.first().map(|track| track.start))
        };
        assert_eq!(start(&session), Some(0));
        // Ten seconds in (NTSC drop-frame: frame 300), given as a timecode.
        let moved = session.execute(
            "timeline.moveAudio",
            &serde_json::json!({"timeline": timeline_id, "track": 0, "timecode": "00;00;10;00"}),
        )?;
        assert_eq!(start(&session), Some(300));
        assert_eq!(moved.get("frame"), Some(&Value::from(300)));
        // Before the start is the start; a track that is not there is an error and changes nothing.
        session.execute(
            "timeline.moveAudio",
            &serde_json::json!({"timeline": timeline_id, "track": 0, "time": -5}),
        )?;
        assert_eq!(start(&session), Some(0));
        assert!(
            session
                .execute(
                    "timeline.moveAudio",
                    &serde_json::json!({"timeline": timeline_id, "track": 3, "time": 0}),
                )
                .is_err()
        );
        // One step back: where it was moved to.
        session.execute("edit.undo", &Value::Null)?;
        assert_eq!(start(&session), Some(300));
        // The file keeps the start, and leaves it out when it is 0.
        let text = serde_json::to_string(&session.project)?;
        assert!(text.contains("\"start\":300"), "{text}");
        session.execute("edit.undo", &Value::Null)?;
        assert!(!serde_json::to_string(&session.project)?.contains("\"start\""));
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M6.269: an audio track takes several clips. A clip is added behind the last one or where there is room,
    /// moves and trims between its neighbours, and goes; the track's only clip stays.
    #[test]
    fn an_audio_track_takes_several_clips() -> Result<(), Box<dyn Error>> {
        let dir = temp_dir("audio_clips")?;
        let video = dir.join("movie.mp4");
        let audio = dir.join("audio.wav");
        fs::write(&video, b"fake")?;
        // Ten seconds of 16-bit mono silence at 48 kHz: 300 frames of the NTSC rate.
        let samples = 48_000_u32 * 10;
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + samples * 2).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16_u32.to_le_bytes());
        wav.extend_from_slice(&1_u16.to_le_bytes());
        wav.extend_from_slice(&1_u16.to_le_bytes());
        wav.extend_from_slice(&48_000_u32.to_le_bytes());
        wav.extend_from_slice(&96_000_u32.to_le_bytes());
        wav.extend_from_slice(&2_u16.to_le_bytes());
        wav.extend_from_slice(&16_u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(samples * 2).to_le_bytes());
        wav.resize(wav.len() + (samples * 2) as usize, 0);
        fs::write(&audio, wav)?;

        let mut session = Session::new();
        let video_id = value_u64(
            &session.execute("asset.import", &obj(&[("path", string_value(&video))]))?,
            "asset",
        )?;
        let audio_id = value_u64(
            &session.execute("asset.import", &obj(&[("path", string_value(&audio))]))?,
            "asset",
        )?;
        let timeline_id = value_u64(
            &session.execute("timeline.create", &obj(&[("asset", Value::from(video_id))]))?,
            "timeline",
        )?;
        session.execute(
            "timeline.addAudioTrack",
            &obj(&[
                ("timeline", Value::from(timeline_id)),
                ("asset", Value::from(audio_id)),
            ]),
        )?;
        // Each clip as (start, trim start, trim end), the first clip first.
        let clips = |session: &Session| -> Vec<(u32, u32, Option<u32>)> {
            session
                .project
                .timeline(disccraft_project::TimelineId(timeline_id))
                .and_then(|timeline| timeline.audio.first())
                .map(|track| {
                    (0..=track.more.len())
                        .filter_map(|number| track.clip(number))
                        .map(|clip| (clip.start, clip.trim_start, clip.trim_end))
                        .collect()
                })
                .unwrap_or_default()
        };
        let run = |session: &mut Session, command: &str, fields: serde_json::Value| {
            let mut params = serde_json::json!({"timeline": timeline_id, "track": 0});
            if let (Some(params), Some(fields)) = (params.as_object_mut(), fields.as_object()) {
                params.extend(fields.clone());
            }
            session.execute(command, &params)
        };

        // Without a time the clip goes behind the last one: the file is 300 frames long.
        let added = run(
            &mut session,
            "timeline.addAudioClip",
            serde_json::json!({"asset": audio_id}),
        )?;
        assert_eq!(added.get("clip").and_then(Value::as_u64), Some(1));
        assert_eq!(clips(&session), [(0, 0, None), (300, 0, None)]);
        // Over another clip it is refused.
        assert!(
            run(
                &mut session,
                "timeline.addAudioClip",
                serde_json::json!({"asset": audio_id, "time": rate_tick(100)})
            )
            .is_err()
        );
        // It does not move in front of where the first clip ends.
        run(
            &mut session,
            "timeline.moveAudio",
            serde_json::json!({"clip": 1, "time": rate_tick(50)}),
        )?;
        assert_eq!(clips(&session), [(0, 0, None), (300, 0, None)]);
        // The first clip trimmed to 100 frames makes room: the second moves up to frame 150.
        run(
            &mut session,
            "timeline.trimAudio",
            serde_json::json!({"clip": 0, "edge": "out", "time": rate_tick(100)}),
        )?;
        run(
            &mut session,
            "timeline.moveAudio",
            serde_json::json!({"clip": 1, "time": rate_tick(150)}),
        )?;
        assert_eq!(clips(&session), [(0, 0, Some(100)), (150, 0, None)]);
        // The first clip moves no further than where it still ends in front of the second.
        run(
            &mut session,
            "timeline.moveAudio",
            serde_json::json!({"clip": 0, "time": rate_tick(500)}),
        )?;
        assert_eq!(clips(&session), [(50, 0, Some(100)), (150, 0, None)]);
        // Its out point does not pass the second clip's start, nor the second's in point the first's end.
        run(
            &mut session,
            "timeline.trimAudio",
            serde_json::json!({"clip": 0, "edge": "out", "time": rate_tick(400)}),
        )?;
        run(
            &mut session,
            "timeline.trimAudio",
            serde_json::json!({"clip": 1, "edge": "in", "time": rate_tick(100)}),
        )?;
        assert_eq!(clips(&session), [(50, 0, Some(100)), (150, 0, None)]);
        // The first clip goes: the second is the track's clip now. M6.1357: the only one goes too, and the track
        // stays, empty (Encore), until a clip is added to it again.
        run(
            &mut session,
            "timeline.removeAudioClip",
            serde_json::json!({"clip": 0}),
        )?;
        assert_eq!(clips(&session), [(150, 0, None)]);
        run(
            &mut session,
            "timeline.removeAudioClip",
            serde_json::json!({"clip": 0}),
        )?;
        assert!(clips(&session).is_empty());
        let tracks = |session: &Session| {
            session
                .project
                .timeline(disccraft_project::TimelineId(timeline_id))
                .map(|timeline| timeline.audio.len())
        };
        assert_eq!(tracks(&session), Some(1));
        assert!(
            run(
                &mut session,
                "timeline.removeAudioClip",
                serde_json::json!({"clip": 0})
            )
            .is_err()
        );
        let again = serde_json::json!({"asset": audio_id, "time": rate_tick(20)});
        assert_eq!(
            run(&mut session, "timeline.addAudioClip", again)?["clip"],
            0
        );
        assert_eq!(clips(&session), [(20, 0, None)]);
        session.undo()?;
        session.undo()?;
        assert_eq!(clips(&session), [(150, 0, None)]);
        session.undo()?;
        assert_eq!(clips(&session), [(50, 0, Some(100)), (150, 0, None)]);
        // The file is in use by both clips: it cannot be removed while one is left.
        assert!(
            session
                .execute("asset.remove", &obj(&[("asset", Value::from(audio_id))]))
                .is_err()
        );
        // M6.858: the ten seconds are 299.7 frames. Between two clips with 299 frames of room the last part of
        // a frame is left out; with 298 the clip does not fit.
        for (clip, frame) in [(1, 150 + 300 + 299), (0, 50)] {
            run(
                &mut session,
                "timeline.moveAudio",
                serde_json::json!({"clip": clip, "time": rate_tick(frame)}),
            )?;
        }
        let between = serde_json::json!({"asset": audio_id, "time": rate_tick(450)});
        run(&mut session, "timeline.addAudioClip", between.clone())?;
        assert_eq!(
            clips(&session),
            [(50, 0, Some(100)), (749, 0, None), (450, 0, Some(299))]
        );
        session.undo()?;
        run(
            &mut session,
            "timeline.moveAudio",
            serde_json::json!({"clip": 1, "time": rate_tick(748)}),
        )?;
        assert!(run(&mut session, "timeline.addAudioClip", between).is_err());
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M6.254: an audio clip's in and out points are trimmed on the timeline; the sound that stays keeps its
    /// place.
    #[test]
    fn an_audio_clip_is_trimmed_at_its_edges() -> Result<(), Box<dyn Error>> {
        let dir = temp_dir("trim_audio")?;
        let video = dir.join("movie.mp4");
        let audio = dir.join("audio.wav");
        fs::write(&video, b"fake")?;
        // Ten seconds of 16-bit mono silence at 48 kHz: 300 frames of the NTSC rate (299.7).
        let samples = 48_000_u32 * 10;
        let mut wav = Vec::new();
        wav.extend_from_slice(b"RIFF");
        wav.extend_from_slice(&(36 + samples * 2).to_le_bytes());
        wav.extend_from_slice(b"WAVEfmt ");
        wav.extend_from_slice(&16_u32.to_le_bytes());
        wav.extend_from_slice(&1_u16.to_le_bytes());
        wav.extend_from_slice(&1_u16.to_le_bytes());
        wav.extend_from_slice(&48_000_u32.to_le_bytes());
        wav.extend_from_slice(&96_000_u32.to_le_bytes());
        wav.extend_from_slice(&2_u16.to_le_bytes());
        wav.extend_from_slice(&16_u16.to_le_bytes());
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(samples * 2).to_le_bytes());
        wav.resize(wav.len() + (samples * 2) as usize, 0);
        fs::write(&audio, wav)?;

        let mut session = Session::new();
        let video_id = value_u64(
            &session.execute("asset.import", &obj(&[("path", string_value(&video))]))?,
            "asset",
        )?;
        let audio_id = value_u64(
            &session.execute("asset.import", &obj(&[("path", string_value(&audio))]))?,
            "asset",
        )?;
        let timeline_id = value_u64(
            &session.execute("timeline.create", &obj(&[("asset", Value::from(video_id))]))?,
            "timeline",
        )?;
        session.execute(
            "timeline.addAudioTrack",
            &obj(&[
                ("timeline", Value::from(timeline_id)),
                ("asset", Value::from(audio_id)),
            ]),
        )?;
        let track = |session: &Session| -> Option<(u32, u32, Option<u32>)> {
            session
                .project
                .timeline(disccraft_project::TimelineId(timeline_id))
                .and_then(|timeline| timeline.audio.first())
                .map(|track| (track.start, track.trim_start, track.trim_end))
        };
        let trim = |session: &mut Session, edge: &str, frame: i64| {
            session.execute(
                "timeline.trimAudio",
                &serde_json::json!({"timeline": timeline_id, "track": 0, "edge": edge, "time": rate_tick(frame)}),
            )
        };
        assert_eq!(track(&session), Some((0, 0, None)));
        // The out point at frame 200 of the timeline: the file's frame 200.
        let trimmed = trim(&mut session, "out", 200)?;
        assert_eq!(trimmed.get("trimEnd"), Some(&Value::from(200)));
        assert_eq!(track(&session), Some((0, 0, Some(200))));
        // The in point at frame 60: the clip starts there, with the file's frame 60.
        trim(&mut session, "in", 60)?;
        assert_eq!(track(&session), Some((60, 60, Some(200))));
        // Moved 100 frames along: the same part of the file.
        session.execute(
            "timeline.moveAudio",
            &serde_json::json!({"timeline": timeline_id, "track": 0, "time": rate_tick(160)}),
        )?;
        assert_eq!(track(&session), Some((160, 60, Some(200))));
        // The in point taken back by 30 frames, then by more than there is of the file: its head.
        trim(&mut session, "in", 130)?;
        assert_eq!(track(&session), Some((130, 30, Some(200))));
        trim(&mut session, "in", 0)?;
        assert_eq!(track(&session), Some((100, 0, Some(200))));
        // The in point cannot pass the out point: one frame stays.
        trim(&mut session, "in", 5000)?;
        assert_eq!(track(&session), Some((299, 199, Some(200))));
        trim(&mut session, "in", 100)?;
        // The out point cannot pass the in point either, and past the file's end it is the end.
        trim(&mut session, "out", 0)?;
        assert_eq!(track(&session), Some((100, 0, Some(1))));
        trim(&mut session, "out", 5000)?;
        assert_eq!(track(&session), Some((100, 0, None)));
        // Undone step by step; the file leaves the trims out when there are none.
        session.execute("edit.undo", &Value::Null)?;
        assert_eq!(track(&session), Some((100, 0, Some(1))));
        let text = serde_json::to_string(&session.project)?;
        assert!(text.contains("\"trimEnd\":1"), "{text}");
        session.execute("edit.undo", &Value::Null)?;
        assert_eq!(track(&session), Some((100, 0, Some(200))));
        assert!(
            session
                .execute(
                    "timeline.trimAudio",
                    &serde_json::json!({"timeline": timeline_id, "track": 4, "edge": "in", "time": 0}),
                )
                .is_err()
        );
        let _ = fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn set_track_language_and_undo() -> Result<(), Box<dyn Error>> {
        let dir = temp_dir("set_track_language")?;
        let video = dir.join("movie.mp4");
        let audio = dir.join("audio.wav");
        fs::write(&video, b"fake")?;
        fs::write(&audio, b"fake")?;

        let mut session = Session::new();
        let video_id = value_u64(
            &session.execute("asset.import", &obj(&[("path", string_value(&video))]))?,
            "asset",
        )?;
        let audio_id = value_u64(
            &session.execute("asset.import", &obj(&[("path", string_value(&audio))]))?,
            "asset",
        )?;
        let timeline_id = value_u64(
            &session.execute("timeline.create", &obj(&[("asset", Value::from(video_id))]))?,
            "timeline",
        )?;
        session.execute(
            "timeline.addAudioTrack",
            &obj(&[
                ("timeline", Value::from(timeline_id)),
                ("asset", Value::from(audio_id)),
                ("language", Value::String("ja".to_string())),
            ]),
        )?;

        let set = |language: &str, kind: &str, track: u64| {
            obj(&[
                ("timeline", Value::from(timeline_id)),
                ("kind", Value::String(kind.to_string())),
                ("track", Value::from(track)),
                ("language", Value::String(language.to_string())),
            ])
        };
        session.execute("timeline.setTrackLanguage", &set("EN", "audio", 0))?;
        let language = |session: &Session| {
            session
                .project
                .timelines
                .values()
                .next()
                .and_then(|timeline| timeline.audio.first())
                .map(|track| track.language.clone())
        };
        assert_eq!(language(&session).as_deref(), Some("en"));

        // Bad codes, kinds and tracks are refused and leave the track alone.
        assert!(
            session
                .execute("timeline.setTrackLanguage", &set("eng", "audio", 0))
                .is_err()
        );
        assert!(
            session
                .execute("timeline.setTrackLanguage", &set("j1", "audio", 0))
                .is_err()
        );
        assert!(
            session
                .execute("timeline.setTrackLanguage", &set("fr", "video", 0))
                .is_err()
        );
        assert!(
            session
                .execute("timeline.setTrackLanguage", &set("fr", "audio", 3))
                .is_err()
        );
        assert!(
            session
                .execute("timeline.setTrackLanguage", &set("fr", "subtitle", 0))
                .is_err()
        );
        assert_eq!(language(&session).as_deref(), Some("en"));

        session.undo()?;
        assert_eq!(language(&session).as_deref(), Some("ja"));
        Ok(())
    }

    /// M6.1403: a timecode of a timeline counts its title's frames, as Encore's timeline does: on a 1080p23.976 Blu-ray
    /// 24 a second, non-drop, in what is given and in the replies (they said 29.97 drop-frame, `00;00;04;12` for the
    /// 108th frame). A DVD's are the TV standard's.
    #[test]
    fn a_timelines_timecodes_count_its_titles_frames() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let mut session = Session::new();
        session.execute("file.new", &json!({ "kind": "bluRay" }))?;
        session.execute("disc.setBlurayVideo", &json!({ "video": "1080p23.976" }))?;
        let made = session.execute("timeline.create", &json!({}))?;
        let timeline = value_u64(&made, "timeline")?;
        let added = session.execute(
            "timeline.addChapter",
            &json!({ "timeline": timeline, "timecode": "00:00:04:12" }),
        )?;
        let film = disccraft_project::FrameRate::FPS_23_976;
        assert_eq!(added.get("timecode"), Some(&json!("00:00:04:12")));
        assert_eq!(
            added.get("time").and_then(Value::as_i64),
            Some(film.tick_of(108).0)
        );
        let listed = session.execute("timeline.list", &json!({}))?;
        assert!(listed.to_string().contains("00:00:04:12"), "{listed}");
        let past = session.execute(
            "timeline.moveChapter",
            &json!({ "timeline": timeline, "chapter": 1, "timecode": "00:00:05:00" }),
        );
        assert!(past.is_ok(), "{past:?}");
        session.execute("file.new", &json!({ "kind": "dvd" }))?;
        let made = session.execute("timeline.create", &json!({}))?;
        let added = session.execute(
            "timeline.addChapter",
            &json!({ "timeline": value_u64(&made, "timeline")?, "timecode": "00:00:04:12" }),
        )?;
        assert_eq!(added.get("timecode"), Some(&json!("00;00;04;12")));
        Ok(())
    }

    /// M6.1415: a DVD timeline's timecodes count the rate its first video clip in time is converted to, as Encore's do
    /// (docs/encore-behavior.md 9.108), and follow the clips and their settings at once: on NTSC 23.976 without dropping
    /// frames when that clip is made film (Automatic of progressive 23.976 video unless its frames are blended, or a film
    /// preset), else 29.97 drop-frame; a still in front and a timeline without video count the disc's 29.97; PAL 25.
    /// (They counted the TV standard's on every DVD: `00;00;00;15` for each of them.)
    #[test]
    fn a_dvd_timelines_timecodes_count_its_first_video_clips_rate() -> Result<(), Box<dyn Error>> {
        use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format, FrameRate as Rate};
        use serde_json::json;
        let dir = temp_dir("dvd-timecode-rate")?;
        // 1.25 s of 720p video: film (23.976) and 59.94, as an MPEG-2 elementary stream.
        let video = |rate: Rate, pictures: usize, name: &str| -> Result<PathBuf, Box<dyn Error>> {
            let mut encoder = Encoder::new(EncoderConfig {
                standard: disccraft_mpeg2venc::Standard::Ntsc,
                gop_size: 12,
                bitrate: 4_000_000,
                max_bitrate: 8_000_000,
                wide: true,
                format: Format::Hd720,
                pulldown: false,
            })?;
            encoder.set_progressive(rate)?;
            let frame = disccraft_mpeg2venc::Frame420 {
                width: 1280,
                height: 720,
                y: vec![90; 1280 * 720],
                cb: vec![128; 640 * 360],
                cr: vec![128; 640 * 360],
            };
            let mut bytes = Vec::new();
            for _ in 0..pictures {
                bytes.extend(encoder.encode_frame(&frame)?);
            }
            bytes.extend(encoder.finish());
            let path = dir.join(name);
            fs::write(&path, bytes)?;
            Ok(path)
        };
        let film = video(Rate::Fps23_976, 30, "film.m2v")?;
        let fast = video(Rate::Fps59_94, 75, "fast.m2v")?;
        let png = dir.join("still.png");
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, 80, 60);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()?
            .write_image_data(&[90; 80 * 60 * 3])?;
        fs::write(&png, bytes)?;

        // The words of a chapter point added half a second in (15 frames of 29.97), which is taken away again.
        let half = disccraft_project::FrameRate::FPS_29_97.tick_of(15).0;
        let said = |session: &mut Session, timeline: u64| -> Result<String, Box<dyn Error>> {
            let added = session.execute(
                "timeline.addChapter",
                &json!({ "timeline": timeline, "time": half }),
            )?;
            session.undo()?;
            let timecode = added.get("timecode").and_then(Value::as_str);
            Ok(timecode.ok_or("no timecode")?.to_owned())
        };
        let (drop, film_words) = ("00;00;00;15", "00:00:00:12");
        let mut session = Session::new();
        session.execute("file.new", &json!({ "kind": "dvd" }))?;
        let import = |session: &mut Session, path: &Path| -> Result<u64, Box<dyn Error>> {
            let imported = session.execute("asset.import", &json!({ "path": path }))?;
            value_u64(&imported, "asset")
        };
        let (film, fast, still) = (
            import(&mut session, &film)?,
            import(&mut session, &fast)?,
            import(&mut session, &png)?,
        );
        let timeline = value_u64(&session.execute("timeline.create", &json!({}))?, "timeline")?;
        let append = |session: &mut Session, asset: u64| -> Result<(), Box<dyn Error>> {
            session.execute(
                "timeline.appendVideo",
                &json!({ "timeline": timeline, "asset": asset, "stillSeconds": 1 }),
            )?;
            Ok(())
        };
        let remove = |session: &mut Session, clip: u64| -> Result<(), Box<dyn Error>> {
            session.execute(
                "timeline.removeVideo",
                &json!({ "timeline": timeline, "clip": clip }),
            )?;
            Ok(())
        };
        let transcode = |session: &mut Session, asset: u64, preset: Value| {
            let mut params = preset;
            params["asset"] = json!(asset);
            session.execute("asset.setTranscode", &params).map(|_| ())
        };
        // Nothing on it, then a still alone: the disc's.
        assert_eq!(said(&mut session, timeline)?, drop);
        append(&mut session, still)?;
        assert_eq!(said(&mut session, timeline)?, drop);
        // Film behind the still is its first video clip; 59.94 behind it does not change it.
        append(&mut session, film)?;
        assert_eq!(said(&mut session, timeline)?, film_words);
        append(&mut session, fast)?;
        assert_eq!(said(&mut session, timeline)?, film_words);
        // And a time typed there is read in its frames.
        let typed = session.execute(
            "timeline.addChapter",
            &json!({ "timeline": timeline, "timecode": film_words }),
        )?;
        assert_eq!(typed.get("time").and_then(Value::as_i64), Some(half));
        session.undo()?;
        // The film clip deleted: the 59.94 one is first.
        remove(&mut session, 1)?;
        assert_eq!(said(&mut session, timeline)?, drop);
        // Its preset made film, then Automatic again.
        transcode(&mut session, fast, json!({ "kbps": 7000, "film": true }))?;
        assert_eq!(said(&mut session, timeline)?, film_words);
        transcode(&mut session, fast, json!({ "kbps": null }))?;
        assert_eq!(said(&mut session, timeline)?, drop);
        // Film behind it, then the 59.94 clip deleted.
        append(&mut session, film)?;
        assert_eq!(said(&mut session, timeline)?, drop);
        remove(&mut session, 1)?;
        assert_eq!(said(&mut session, timeline)?, film_words);
        // A 29.97 preset of the film, and Automatic with its frames blended.
        transcode(&mut session, film, json!({ "kbps": 7000 }))?;
        assert_eq!(said(&mut session, timeline)?, drop);
        transcode(&mut session, film, json!({ "kbps": null }))?;
        assert_eq!(said(&mut session, timeline)?, film_words);
        session.execute(
            "asset.setRendering",
            &json!({ "asset": film, "frameBlend": true }),
        )?;
        assert_eq!(said(&mut session, timeline)?, drop);
        // Undone, as it was.
        session.undo()?;
        assert_eq!(said(&mut session, timeline)?, film_words);

        // PAL: 25 whatever the clip.
        session.execute("file.new", &json!({ "kind": "dvd", "standard": "pal" }))?;
        let film = import(&mut session, &dir.join("film.m2v"))?;
        let made = session.execute("timeline.create", &json!({ "asset": film }))?;
        let timeline = value_u64(&made, "timeline")?;
        let pal = disccraft_project::FrameRate::new(25, 1);
        let added = session.execute(
            "timeline.addChapter",
            &json!({ "timeline": timeline, "time": pal.tick_of(20).0 }),
        )?;
        assert_eq!(added.get("timecode"), Some(&json!("00:00:00:20")));
        Ok(())
    }

    /// A Blu-ray took any number, and its build stopped at the ninth (M6.867).
    #[test]
    fn a_timeline_takes_eight_audio_tracks_on_both_kinds() -> Result<(), Box<dyn Error>> {
        let dir = temp_dir("eight_audio_tracks")?;
        let audio = dir.join("audio.wav");
        fs::write(&audio, b"fake")?;
        for kind in ["dvd", "bluRay"] {
            let mut session = Session::new();
            session.execute(
                "file.new",
                &obj(&[("kind", Value::String(kind.to_string()))]),
            )?;
            let asset = session.execute("asset.import", &obj(&[("path", string_value(&audio))]))?;
            let timeline = session.execute("timeline.create", &obj(&[]))?;
            let add = obj(&[
                ("timeline", Value::from(value_u64(&timeline, "timeline")?)),
                ("asset", Value::from(value_u64(&asset, "asset")?)),
            ]);
            for _ in 0..8 {
                session.execute("timeline.addAudioTrack", &add)?;
            }
            assert!(
                session.execute("timeline.addAudioTrack", &add).is_err(),
                "{kind}"
            );
        }
        Ok(())
    }

    #[test]
    fn add_audio_track_and_undo() -> Result<(), Box<dyn Error>> {
        let dir = temp_dir("add_audio_track_undo")?;
        let video = dir.join("movie.mp4");
        let audio = dir.join("audio.wav");
        fs::write(&video, b"fake")?;
        fs::write(&audio, b"fake")?;

        let mut session = Session::new();

        let video_import =
            session.execute("asset.import", &obj(&[("path", string_value(&video))]))?;
        let video_id = value_u64(&video_import, "asset")?;

        let audio_import =
            session.execute("asset.import", &obj(&[("path", string_value(&audio))]))?;
        let audio_id = value_u64(&audio_import, "asset")?;

        let create =
            session.execute("timeline.create", &obj(&[("asset", Value::from(video_id))]))?;
        let timeline_id = value_u64(&create, "timeline")?;

        let add = session.execute(
            "timeline.addAudioTrack",
            &obj(&[
                ("timeline", Value::from(timeline_id)),
                ("asset", Value::from(audio_id)),
                ("language", Value::String("ja".to_string())),
            ]),
        )?;
        assert_eq!(value_u64(&add, "track")?, 0);

        let timeline = session
            .project
            .timelines
            .values()
            .next()
            .ok_or("missing timeline")?;
        assert_eq!(timeline.audio.len(), 1);
        assert_eq!(
            timeline.audio.first().map(|track| track.language.as_str()),
            Some("ja")
        );

        session.undo()?;

        let timeline = session
            .project
            .timelines
            .values()
            .next()
            .ok_or("missing timeline")?;
        assert!(timeline.audio.is_empty());

        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn poster_frames_are_set_cleared_and_undone() -> Result<(), Box<dyn Error>> {
        let dir = temp_dir("poster_frame")?;
        let video = dir.join("movie.mp4");
        fs::write(&video, b"fake")?;

        let mut session = Session::new();
        let import = session.execute("asset.import", &obj(&[("path", string_value(&video))]))?;
        let create = session.execute(
            "timeline.create",
            &obj(&[("asset", Value::from(value_u64(&import, "asset")?))]),
        )?;
        let timeline_id = value_u64(&create, "timeline")?;
        let timeline = Value::from(timeline_id);
        let poster_of = |session: &Session| {
            session
                .project
                .timeline(disccraft_project::TimelineId(timeline_id))
                .and_then(|timeline| timeline.chapters.first())
                .and_then(|chapter| chapter.poster)
        };

        session.execute(
            "timeline.setPosterFrame",
            &obj(&[
                ("timeline", timeline.clone()),
                ("chapter", Value::from(0)),
                ("timecode", Value::from("00;00;02;00")),
            ]),
        )?;
        assert!(poster_of(&session).is_some_and(|poster| poster > disccraft_project::Tick::ZERO));

        session.execute(
            "timeline.setPosterFrame",
            &obj(&[
                ("timeline", timeline.clone()),
                ("chapter", Value::from(0)),
                ("time", Value::Null),
            ]),
        )?;
        assert_eq!(poster_of(&session), None);
        session.execute("edit.undo", &obj(&[]))?;
        assert!(poster_of(&session).is_some());

        for params in [
            obj(&[
                ("timeline", timeline.clone()),
                ("chapter", Value::from(5)),
                ("time", Value::from(10)),
            ]),
            obj(&[
                ("timeline", timeline.clone()),
                ("chapter", Value::from(0)),
                ("time", Value::from(-1)),
            ]),
        ] {
            assert!(session.execute("timeline.setPosterFrame", &params).is_err());
        }
        Ok(())
    }

    /// M6.862: poster frames stay on their pictures through the edits of the video, whichever chapter has them; a
    /// chapter or a poster frame is on a frame of the timeline, its end being its last one and a time past that
    /// refused. (M6.1652: a chapter on a GOP of the MPEG-2 file, as in Encore CS6, also where it is encoded.)
    #[test]
    fn chapters_and_posters_keep_to_the_video() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("posters")?;
        let path = dir.path().join("talk.vob");
        fs::write(&path, video_with_sound(60, 62)?)?;
        let mut session = Session::new();
        // Encoded for the disc, so that it is cut on any frame.
        session.project.settings.kind = disccraft_project::DiscKind::BluRay;
        session.project.settings.bd_video = disccraft_project::BdVideo::Hd1080p23;
        let video = value_u64(
            &session.execute("asset.import", &obj(&[("path", string_value(&path))]))?,
            "asset",
        )?;
        let timeline = value_u64(
            &session.execute("timeline.create", &obj(&[("asset", Value::from(video))]))?,
            "timeline",
        )?;
        let run = |session: &mut Session, id: &str, mut params: Value| {
            if let Value::Object(params) = &mut params {
                let _ = params.insert("timeline".to_owned(), Value::from(timeline));
            }
            session.execute(id, &params)
        };
        // (frame of the chapter, frame of its poster)
        let chapters = |session: &Session| -> Vec<(i64, Option<i64>)> {
            let rate = session.project.settings.frame_rate();
            session
                .project
                .timeline(disccraft_project::TimelineId(timeline))
                .map(|found| {
                    let chapters = found.chapters.iter();
                    chapters
                        .map(|chapter| {
                            (
                                rate.frame_at(chapter.time),
                                chapter.poster.map(|poster| rate.frame_at(poster)),
                            )
                        })
                        .collect()
                })
                .unwrap_or_default()
        };
        let add = "timeline.addChapter";
        let poster = "timeline.setPosterFrame";
        // Two clips of 60 frames, the second with a chapter at its start (the join).
        let _ = run(
            &mut session,
            "timeline.appendVideo",
            json!({ "asset": video }),
        )?;
        // Between two frames, at the very end, past it. (M6.1652: on the GOPs of the MPEG-2 file, every 12 frames, as
        // Encore's, also where it is encoded: the one at the end on the last GOP's first frame.)
        let _ = run(&mut session, add, json!({ "time": rate_tick(24) + 12 }))?;
        let _ = run(&mut session, add, json!({ "time": rate_tick(120) }))?;
        assert_eq!(
            chapters(&session),
            [(0, None), (24, None), (60, None), (108, None)]
        );
        let refused = run(&mut session, add, json!({ "time": rate_tick(121) }));
        let message = refused.err().ok_or("a chapter past the end")?.to_string();
        assert!(message.contains("past the end"), "{message}");
        assert!(
            run(
                &mut session,
                "timeline.moveChapter",
                json!({ "chapter": 1, "time": rate_tick(500) })
            )
            .is_err()
        );
        assert!(
            run(
                &mut session,
                poster,
                json!({ "chapter": 1, "time": rate_tick(500) })
            )
            .is_err()
        );
        // Posters: the first chapter's and the second's in the second clip, the third's in the first, the last's at
        // the end.
        for (chapter, frame) in [(0, 70), (1, 110), (2, 40), (3, 120)] {
            let _ = run(
                &mut session,
                poster,
                json!({ "chapter": chapter, "time": rate_tick(frame) }),
            )?;
        }
        let start = [
            (0, Some(70)),
            (24, Some(110)),
            (60, Some(40)),
            (108, Some(119)),
        ];
        assert_eq!(chapters(&session), start);
        // 10 frames later, the second clip takes its pictures along.
        let _ = run(
            &mut session,
            "timeline.moveVideo",
            json!({ "clip": 1, "time": rate_tick(70) }),
        )?;
        assert_eq!(
            chapters(&session),
            [
                (0, Some(80)),
                (24, Some(120)),
                (70, Some(40)),
                (118, Some(129))
            ]
        );
        session.undo()?;
        // The first clip ends at 30: the poster at 40 is gone, the others stay with their pictures, which stay where they
        // are (M6.1307; before, they moved up 30 frames).
        let _ = run(
            &mut session,
            "timeline.trimVideo",
            json!({ "clip": 0, "edge": "out", "time": rate_tick(30) }),
        )?;
        assert_eq!(
            chapters(&session),
            [(0, Some(70)), (24, Some(110)), (60, None), (108, Some(119))]
        );
        // The trim taken back: they are where they were (but for the one that went).
        let _ = run(
            &mut session,
            "timeline.trimVideo",
            json!({ "clip": 0, "edge": "out", "time": rate_tick(60) }),
        )?;
        assert_eq!(
            chapters(&session),
            [(0, Some(70)), (24, Some(110)), (60, None), (108, Some(119))]
        );
        // The second clip goes, and the pictures in it.
        let _ = run(&mut session, "timeline.removeVideo", json!({ "clip": 1 }))?;
        assert_eq!(chapters(&session), [(0, None), (24, None)]);
        Ok(())
    }

    /// M6.893: the frame a pop-up menu is shown over in the editor follows its picture when the video is edited, and is
    /// a frame of the timeline.
    #[test]
    fn a_popup_menus_background_keeps_to_its_picture() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("popup-background")?;
        let path = dir.path().join("talk.vob");
        fs::write(&path, video_with_sound(60, 62)?)?;
        let mut session = Session::new();
        // Encoded for the disc, so that it is cut on any frame.
        session.project.settings.kind = disccraft_project::DiscKind::BluRay;
        session.project.settings.bd_video = disccraft_project::BdVideo::Hd1080p23;
        let video = value_u64(
            &session.execute("asset.import", &obj(&[("path", string_value(&path))]))?,
            "asset",
        )?;
        // (M6.1414: left to itself, SD video is made in SD on an HD disc too, at 29.97.)
        for asset in session.project.assets.values_mut() {
            asset.bluray_video = Some(disccraft_project::BdVideo::Hd1080p23);
        }
        let made = session.execute("timeline.create", &obj(&[("asset", Value::from(video))]))?;
        let timeline = value_u64(&made, "timeline")?;
        let _ = session.execute(
            "timeline.appendVideo",
            &json!({ "timeline": timeline, "asset": video }),
        )?;
        let short = session.execute("timeline.create", &obj(&[("asset", Value::from(video))]))?;
        let short = value_u64(&short, "timeline")?;
        let menu = value_u64(
            &session.execute("menu.create", &json!({ "name": "Pop" }))?,
            "menu",
        )?;
        let set = |session: &mut Session, timeline: u64, timecode: &str| {
            let mut params = json!({ "menu": menu, "timeline": timeline });
            if !timecode.is_empty() {
                params["timecode"] = json!(timecode);
            }
            session.execute("menu.setPopupBackground", &params)
        };
        let shown = |session: &Session| {
            let menu = session.project.menu(disccraft_project::MenuId(menu))?;
            let background = menu.popup_background?;
            let rate = session.project.settings.frame_rate();
            Some((background.timeline.0, rate.frame_at(background.time)))
        };
        // Past the end of the 120 frames, at the end, and in the second clip. (M6.1403: the timecodes count the title's
        // frames, 24 a second: 2:08 is frame 70 of the timeline's 29.97.)
        assert!(set(&mut session, timeline, "00:00:04:01").is_err());
        let _ = set(&mut session, timeline, "00:00:04:00")?;
        assert_eq!(shown(&session), Some((timeline, 119)));
        let _ = set(&mut session, timeline, "00:00:02:08")?;
        assert_eq!(shown(&session), Some((timeline, 70)));
        let edits = [
            (
                "timeline.moveVideo",
                json!({ "clip": 1, "time": rate_tick(70) }),
                80,
            ),
            // (M6.1307: the second clip stays where it is; before, it moved up to 50.)
            (
                "timeline.trimVideo",
                json!({ "clip": 0, "edge": "out", "time": rate_tick(30) }),
                80,
            ),
            ("timeline.removeVideo", json!({ "clip": 1 }), 0),
        ];
        for (command, mut params, frame) in edits {
            params["timeline"] = json!(timeline);
            let _ = session.execute(command, &params)?;
            assert_eq!(shown(&session), Some((timeline, frame)), "{command}");
        }
        // Another timeline: the same frame, if it has one there.
        let _ = session.execute(
            "timeline.appendVideo",
            &json!({ "timeline": timeline, "asset": video }),
        )?;
        for (at, kept) in [("00:00:01:12", 45), ("00:00:02:22", 0)] {
            let _ = set(&mut session, timeline, at)?;
            let _ = set(&mut session, short, "")?;
            assert_eq!(shown(&session), Some((short, kept)));
        }
        Ok(())
    }

    /// M6.864: the manual layer break follows its picture when the video is edited, keeps inside the timeline, and goes
    /// with it.
    #[test]
    fn the_layer_break_keeps_to_its_picture() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("layer-break")?;
        let path = dir.path().join("talk.vob");
        fs::write(&path, video_with_sound(60, 62)?)?;
        let mut session = Session::new();
        // Encoded for the disc, so that it is cut on any frame.
        session.project.settings.bd_video = disccraft_project::BdVideo::Hd1080p23;
        session.project.settings.kind = disccraft_project::DiscKind::BluRay;
        let video = value_u64(
            &session.execute("asset.import", &obj(&[("path", string_value(&path))]))?,
            "asset",
        )?;
        let made = session.execute("timeline.create", &obj(&[("asset", Value::from(video))]))?;
        let timeline = value_u64(&made, "timeline")?;
        let _ = session.execute(
            "timeline.appendVideo",
            &json!({ "timeline": timeline, "asset": video }),
        )?;
        let set = |session: &mut Session, time: i64| {
            session.execute(
                "disc.setLayerBreak",
                &json!({ "timeline": timeline, "time": time }),
            )
        };
        let found = |session: &Session| {
            let rate = session.project.settings.frame_rate();
            session
                .project
                .settings
                .layer_break
                .map(|point| rate.frame_at(point.time))
        };
        assert!(set(&mut session, rate_tick(121)).is_err());
        let empty = session.execute("timeline.create", &json!({}))?;
        assert!(
            session
                .execute(
                    "disc.setLayerBreak",
                    &json!({ "timeline": value_u64(&empty, "timeline")?, "time": 0 })
                )
                .is_err()
        );
        let _ = set(&mut session, rate_tick(120))?;
        assert_eq!(found(&session), Some(119));
        let _ = set(&mut session, rate_tick(70) + 9)?;
        assert_eq!(found(&session), Some(70));
        let edits = [
            // The second clip 10 frames later; the first clip 30 long (M6.1307: the second stays where it is; before, it
            // moved up to 40); 15 frames of the second's head gone; the second gone.
            (
                "timeline.moveVideo",
                json!({ "clip": 1, "time": rate_tick(70) }),
                Some(80),
            ),
            (
                "timeline.trimVideo",
                json!({ "clip": 0, "edge": "out", "time": rate_tick(30) }),
                Some(70),
            ),
            (
                "timeline.trimVideo",
                json!({ "clip": 1, "edge": "in", "time": rate_tick(75) }),
                None,
            ),
            ("timeline.removeVideo", json!({ "clip": 1 }), None),
        ];
        for (command, mut params, expected) in edits {
            if let Value::Object(params) = &mut params {
                let _ = params.insert("timeline".to_owned(), Value::from(timeline));
            }
            let _ = session.execute(command, &params)?;
            assert_eq!(found(&session), expected, "{command} {params}");
            session.undo()?;
            assert_eq!(found(&session), Some(70), "{command} undone");
        }
        let _ = session.execute(
            "project.remove",
            &json!({ "kind": "timeline", "id": timeline }),
        )?;
        assert_eq!(found(&session), None);
        session.undo()?;
        assert_eq!(found(&session), Some(70));
        Ok(())
    }

    #[test]
    fn rename_and_retime_a_chapter_with_undo() -> Result<(), Box<dyn Error>> {
        let dir = temp_dir("rename_chapter")?;
        let video = dir.join("movie.mp4");
        fs::write(&video, b"fake")?;

        let mut session = Session::new();
        let import = session.execute("asset.import", &obj(&[("path", string_value(&video))]))?;
        let create = session.execute(
            "timeline.create",
            &obj(&[("asset", Value::from(value_u64(&import, "asset")?))]),
        )?;
        let timeline = Value::from(value_u64(&create, "timeline")?);
        session.execute(
            "timeline.addChapter",
            &obj(&[
                ("timeline", timeline.clone()),
                ("timecode", Value::from("00;00;07;24")),
            ]),
        )?;

        session.execute(
            "timeline.renameChapter",
            &obj(&[
                ("timeline", timeline.clone()),
                ("chapter", Value::from(1)),
                ("name", Value::from("Opening")),
            ]),
        )?;
        let chapter_name = |session: &Session| {
            session
                .project
                .timelines
                .values()
                .next()
                .and_then(|timeline| timeline.chapters.get(1))
                .map(|chapter| chapter.name.clone())
        };
        assert_eq!(chapter_name(&session).as_deref(), Some("Opening"));

        // The In point typed in the Properties panel uses the same timecode form as the display.
        let moved = session.execute(
            "timeline.moveChapter",
            &obj(&[
                ("timeline", timeline.clone()),
                ("chapter", Value::from(1)),
                ("timecode", Value::from("00;00;02;00")),
            ]),
        )?;
        assert_eq!(value_u64(&moved, "chapter")?, 1);

        session.undo()?;
        session.undo()?;
        assert_eq!(chapter_name(&session).as_deref(), Some("Chapter 2"));

        let missing = session.execute(
            "timeline.renameChapter",
            &obj(&[
                ("timeline", timeline),
                ("chapter", Value::from(7)),
                ("name", Value::from("x")),
            ]),
        );
        assert!(missing.is_err());

        fs::remove_dir_all(dir)?;
        Ok(())
    }

    /// A video's sound can be an audio track (see `a_new_timeline_takes_its_videos_sound_as_audio_1`); a video
    /// with no sound it can read cannot.
    #[test]
    fn add_audio_track_rejects_a_video_without_sound() -> Result<(), Box<dyn Error>> {
        let dir = temp_dir("add_audio_track_video")?;
        let video = dir.join("movie.mp4");
        fs::write(&video, b"fake")?;

        let mut session = Session::new();

        let import = session.execute("asset.import", &obj(&[("path", string_value(&video))]))?;
        let video_id = value_u64(&import, "asset")?;

        let create =
            session.execute("timeline.create", &obj(&[("asset", Value::from(video_id))]))?;
        let timeline_id = value_u64(&create, "timeline")?;

        let result = session.execute(
            "timeline.addAudioTrack",
            &obj(&[
                ("timeline", Value::from(timeline_id)),
                ("asset", Value::from(video_id)),
            ]),
        );

        fs::remove_dir_all(dir)?;
        let message = result.err().ok_or("expected video asset rejection")?;
        assert!(message.contains("has no sound"), "{message}");
        Ok(())
    }

    /// M6.1333: subtitles brought in through the Add Subtitle Track dialog come as Encore's import dialog first places
    /// them, left aligned in the title-safe frame: the file's text subtitles without a place of their own (not the
    /// one an SRT tag puts at the top) are kept so in the project, on a copy for the track when another track shows
    /// the file (which keeps the file's), and one Undo takes it all back. Without `justify` and `frame` (the CLI's
    /// default), and for subtitles the project keeps already, nothing changes; a wrong side is refused before
    /// anything is added.
    #[test]
    fn imported_subtitles_take_the_import_dialogs_place() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{CueLook, SubtitleJustify, TimelineId};
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-subtitle-import-place")?;
        let srt = dir.join("en.srt");
        fs::write(
            &srt,
            "1\n00:00:01,000 --> 00:00:02,000\nOne\n\n2\n00:00:03,000 --> 00:00:04,000\n{\\an8}Two\n\n\
             3\n00:00:05,000 --> 00:00:06,000\nThree\n",
        )?;
        let mut session = Session::new();
        let imported = session.execute("asset.import", &json!({ "path": srt }))?;
        let asset = disccraft_project::AssetId(
            imported
                .get("asset")
                .and_then(Value::as_u64)
                .ok_or("asset")?,
        );
        let first = session.project.add_empty_timeline(None)?;
        let second = session.project.add_empty_timeline(None)?;
        let dialog = |timeline: TimelineId| {
            json!({
                "timeline": timeline.0,
                "asset": asset.0,
                "justify": "left",
                "frame": CueLook::TITLE_SAFE,
            })
        };
        let shown = |session: &Session, timeline: TimelineId| {
            session
                .project
                .timeline(timeline)
                .and_then(|found| found.subtitles.last())
                .map(|track| track.asset)
        };
        let top = CueLook {
            align: Some(0),
            ..CueLook::default()
        };
        let placed = |session: &Session, kept: disccraft_project::AssetId| {
            session
                .project
                .assets
                .get(&kept)
                .and_then(|found| found.cues.as_ref())
                .map(|cues| cues.iter().map(|cue| cue.look).collect::<Vec<_>>())
        };
        let encores = vec![CueLook::added(), top, CueLook::added()];

        // The CLI's default: the file's subtitles, as they were.
        session.execute(
            "timeline.addSubtitleTrack",
            &json!({ "timeline": first.0, "asset": asset.0 }),
        )?;
        assert_eq!(placed(&session, asset), None);

        // Through the dialog onto a second timeline: a copy for its track, the first keeps the file's.
        session.execute("timeline.addSubtitleTrack", &dialog(second))?;
        let copy = shown(&session, second).ok_or("track")?;
        assert_ne!(copy, asset);
        assert_eq!(shown(&session, first), Some(asset));
        assert_eq!(placed(&session, asset), None);
        assert_eq!(placed(&session, copy), Some(encores.clone()));
        assert_eq!(
            CueLook::added().justify,
            Some(SubtitleJustify::Left),
            "Encore's import starts left aligned"
        );
        session.undo()?;
        assert!(!session.project.assets.contains_key(&copy));
        assert_eq!(shown(&session, second), None);

        // Onto the only track that shows the file: on the asset itself.
        session.execute(
            "timeline.removeSubtitleTrack",
            &json!({ "timeline": first.0, "track": 0 }),
        )?;
        session.execute("timeline.addSubtitleTrack", &dialog(second))?;
        assert_eq!(shown(&session, second), Some(asset));
        assert_eq!(session.project.assets.len(), 1);
        assert_eq!(placed(&session, asset), Some(encores.clone()));

        // Subtitles the project keeps already stay as they are.
        session.execute(
            "subtitle.setCue",
            &json!({ "asset": asset.0, "cue": 0, "justify": "right" }),
        )?;
        session.execute("timeline.addSubtitleTrack", &dialog(first))?;
        assert_eq!(shown(&session, first), Some(asset));
        let kept = placed(&session, asset).ok_or("cues")?;
        assert_eq!(
            kept.first().and_then(|look| look.justify),
            Some(SubtitleJustify::Right)
        );

        // A wrong side adds nothing.
        let tracks = |session: &Session| {
            session
                .project
                .timeline(first)
                .map_or(0, |found| found.subtitles.len())
        };
        let before = tracks(&session);
        let mut wrong = dialog(first);
        wrong["justify"] = json!("middle");
        assert!(
            session
                .execute("timeline.addSubtitleTrack", &wrong)
                .is_err()
        );
        assert_eq!(tracks(&session), before);
        Ok(())
    }

    /// M6.1533: a subtitle track added without a language (the command line's, MCP's) takes the one at the end of the
    /// file's name, as the window's Import Subtitles does (it had none, and the disc named none); a language given is
    /// kept, and a name without one gives none.
    #[test]
    fn a_subtitle_tracks_language_comes_from_its_files_name() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-subtitle-language")?;
        let mut session = Session::new();
        let timeline = session.project.add_empty_timeline(None)?;
        let mut language_of = |name: &str, given: Option<&str>| -> Result<String, Box<dyn Error>> {
            let path = dir.join(name);
            std::fs::write(&path, "1\n00:00:01,000 --> 00:00:02,000\nOne\n")?;
            let imported =
                session.execute("asset.import", &json!({ "path": path.to_string_lossy() }))?;
            let asset = imported
                .get("asset")
                .and_then(Value::as_u64)
                .ok_or("asset")?;
            let mut params = json!({ "timeline": timeline.0, "asset": asset });
            if let Some(given) = given {
                params["language"] = json!(given);
            }
            let added = session.execute("timeline.addSubtitleTrack", &params)?;
            let track = added.get("track").and_then(Value::as_u64).ok_or("track")?;
            let found = session.project.timeline(timeline).ok_or("timeline")?;
            let track = found
                .subtitles
                .get(usize::try_from(track)?)
                .ok_or("no track")?;
            Ok(track.language.clone())
        };
        assert_eq!(language_of("movie.en.srt", None)?, "en");
        assert_eq!(language_of("movie.pt-BR.srt", None)?, "pt");
        assert_eq!(language_of("movie.jpn.srt", None)?, "ja");
        assert_eq!(language_of("movie.en.forced.srt", None)?, "en");
        assert_eq!(language_of("movie.de.srt", Some("fr"))?, "fr");
        assert_eq!(language_of("movie.srt", None)?, "");
        assert_eq!(language_of("The.Big.Cat.srt", None)?, "");
        Ok(())
    }

    /// M6.1353: the Monitor (and the Project Preview) show a still clip as they show a video, at its title's shape: on a 4:3
    /// NTSC DVD the 640 x 480 of the part of the frame the disc's pictures fill, a 16:9 picture right across it between
    /// black bars; on a 16:9 PAL DVD 1024 x 576; on an HD Blu-ray the HD frame its build fills. It was the DVD's frame of
    /// 720 pixels (which the Monitor showed 3:2), black at its sides, and on an HD title placed as on a DVD.
    #[test]
    fn a_still_clip_is_shown_at_its_titles_shape() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-still-shown")?;
        let png = dir.join("wide.png");
        // 160 x 90: red on the left half, blue on the right.
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, 160, 90);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        let pixels: Vec<u8> = (0..160_u32 * 90)
            .flat_map(|index| {
                if index % 160 < 80 {
                    [220, 30, 30]
                } else {
                    [30, 30, 220]
                }
            })
            .collect();
        encoder.write_header()?.write_image_data(&pixels)?;
        fs::write(&png, bytes)?;
        for (kind, standard, video, wide, expected) in [
            ("dvd", "ntsc", None, false, (640, 480)),
            ("dvd", "pal", None, true, (1024, 576)),
            ("bluRay", "ntsc", Some("1080p23.976"), true, (1920, 1080)),
        ] {
            let mut session = Session::new();
            session.execute("file.new", &json!({ "kind": kind, "standard": standard }))?;
            if let Some(video) = video {
                session.execute("disc.setBlurayVideo", &json!({ "video": video }))?;
            }
            let imported = session.execute(
                "timeline.import",
                &json!({ "paths": [png], "stillSeconds": 2 }),
            )?;
            let id =
                disccraft_project::TimelineId(imported["timelines"][0].as_u64().ok_or("timeline")?);
            session
                .project
                .timeline_mut(id)
                .ok_or("timeline")?
                .widescreen = Some(wide);
            let (width, height, rgb) =
                crate::still_clip_frame(&session.project, id, 0).ok_or("frame")?;
            assert_eq!((width, height), expected, "{kind} {standard}");
            let at = |x: u32, y: u32| {
                let index = ((y * width + x) * 3) as usize;
                [rgb[index], rgb[index + 1], rgb[index + 2]]
            };
            // Right across: red at its left edge, blue at its right.
            let left = at(2, height / 2);
            let right = at(width - 3, height / 2);
            assert!(left[0] > 180 && left[2] < 80, "{kind} {standard}: {left:?}");
            assert!(
                right[2] > 180 && right[0] < 80,
                "{kind} {standard}: {right:?}"
            );
            // Between black bars on the 4:3 title (its 4:3 is the picture's 16:9 three quarters as high); none on the others.
            let top = at(width / 4, 4);
            let barred = top.iter().all(|level| *level < 30);
            assert_eq!(barred, !wide, "{kind} {standard}: {top:?}");
        }
        Ok(())
    }

    /// M6.1336: as Encore's Import ▸ Timeline… of a picture, a picture makes a timeline of its name with one still clip of
    /// the Still Duration (six seconds unless asked), its chapter at zero; a picture dropped on a timeline goes on after the
    /// clips as a still clip with a chapter at its head; a still clip's end can be trimmed past any length, its Scale set,
    /// and the check and the build's stops find nothing wrong with it.
    #[test]
    fn a_picture_makes_a_timeline_of_a_still_clip() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-still-timeline")?;
        let png = dir.join("photo.png");
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, 80, 60);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()?
            .write_image_data(&vec![128_u8; 80 * 60 * 3])?;
        fs::write(&png, bytes)?;
        let mut session = Session::new();
        let imported = session.execute("timeline.import", &json!({ "paths": [png] }))?;
        let id = imported["timelines"][0].as_u64().ok_or("timeline")?;
        let timeline = session
            .project
            .timeline(disccraft_project::TimelineId(id))
            .ok_or("timeline")?;
        assert_eq!(timeline.name, "photo");
        assert_eq!(timeline.chapters.len(), 1);
        let rate = session.project.settings.frame_rate();
        let clips = session.execute("timeline.clips", &json!({ "timeline": id }))?;
        assert_eq!(clips["duration"].as_i64(), Some(rate.tick_of(180).0));
        assert_eq!(clips["clips"][0]["still"], json!(true));
        assert_eq!(clips["clips"][0]["scale"], json!("scaleAndMatte"));
        // Another picture dropped on it, for two seconds: after the clip, with a chapter at its head.
        let asset = imported["assets"][0].as_u64().ok_or("asset")?;
        let added = session.execute(
            "timeline.appendVideo",
            &json!({ "timeline": id, "asset": asset, "stillSeconds": 2 }),
        )?;
        assert_eq!(added["clip"], json!(1));
        assert_eq!(added["time"].as_i64(), Some(rate.tick_of(180).0));
        let clips = session.execute("timeline.clips", &json!({ "timeline": id }))?;
        assert_eq!(clips["duration"].as_i64(), Some(rate.tick_of(240).0));
        let timeline = session
            .project
            .timeline(disccraft_project::TimelineId(id))
            .ok_or("timeline")?;
        assert_eq!(timeline.chapters.len(), 2);
        // Its end drawn out to ten seconds, past anything a file of it would hold.
        let trimmed = session.execute(
            "timeline.trimVideo",
            &json!({ "timeline": id, "clip": 1, "edge": "out", "time": rate.tick_of(480).0 }),
        );
        assert!(trimmed.is_ok(), "{trimmed:?}");
        let clips = session.execute("timeline.clips", &json!({ "timeline": id }))?;
        assert_eq!(clips["duration"].as_i64(), Some(rate.tick_of(480).0));
        let scaled = session.execute(
            "timeline.setStillScale",
            &json!({ "timeline": id, "clip": 1, "scale": "scaleAndCrop" }),
        );
        assert!(scaled.is_ok(), "{scaled:?}");
        let clips = session.execute("timeline.clips", &json!({ "timeline": id }))?;
        assert_eq!(clips["clips"][1]["scale"], json!("scaleAndCrop"));
        assert!(
            session
                .execute(
                    "timeline.setStillScale",
                    &json!({ "timeline": id, "clip": 1, "scale": "stretch" }),
                )
                .is_err()
        );
        let errors: Vec<_> = session
            .project
            .check()
            .into_iter()
            .filter(|problem| problem.severity == disccraft_project::Severity::Error)
            .collect();
        assert_eq!(errors, []);
        assert_eq!(disccraft_dvd::build_stops(&session.project), []);
        // The picture's frame (thumbnails, the flowchart): the grey picture on the disc's 4:3 frame.
        let frame = session.execute(
            "asset.frame",
            &json!({ "asset": asset, "seconds": 1.0, "bars": false }),
        )?;
        assert_eq!(
            (frame["width"].as_u64(), frame["height"].as_u64()),
            (Some(720), Some(480))
        );
        let rgb = frame["rgb"].as_array().ok_or("rgb")?;
        let middle = (240 * 720 + 360) * 3;
        assert!(
            rgb[middle]
                .as_u64()
                .is_some_and(|level| (90..170).contains(&level)),
            "{:?}",
            rgb[middle]
        );
        Ok(())
    }

    /// One second of NTSC MPEG-2: the headers of 30 I pictures, a GOP of 15.
    fn ntsc_second_of_mpeg2() -> Vec<u8> {
        let mut stream = Vec::new();
        for picture in 0..30_u8 {
            if picture % 15 == 0 {
                stream.extend([
                    0, 0, 1, 0xB3, 0x2D, 0x01, 0xE0, 0x24, 0x4E, 0x20, 0x23, 0x80,
                ]);
                stream.extend([0, 0, 1, 0xB5, 0x14, 0x82, 0x00, 0x01, 0x00, 0x00]);
                stream.extend([0, 0, 1, 0xB8, 0x00, 0x08, 0x00, 0x40]);
            }
            let order = picture % 15;
            stream.extend([0, 0, 1, 0x00, order >> 2, (order << 6) | 0x0F, 0xFF, 0xF8]);
            stream.extend([0, 0, 1, 0xB5, 0x8F, 0xFF, 0xF3, 0x41, 0x80]);
            stream.extend([0, 0, 1, 0x01, 0x22, 0x80, 0x80]);
        }
        stream
    }

    /// `samples` of mono silence at 48 kHz, a WAV.
    fn mono_silence(samples: u32) -> Vec<u8> {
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
        bytes
    }

    /// M6.1344: a timeline whose sound goes on past its video is, as in Encore CS6, as long as the sound's frames
    /// (M6.1661: as Encore counts them, 9.152): its clips' duration, a chapter on any frame after the video (black
    /// there, made with a GOP at each), none past the sound. M6.1348: the end of its last clip trimmed in place, and a
    /// chapter that an edit of the sound leaves past the end kept, the timeline going on to 12 frames after it
    /// (docs/encore-behavior.md 9.92).
    #[test]
    fn a_timeline_is_as_long_as_its_sound() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-sound-past-video")?;
        let video = dir.join("film.m2v");
        fs::write(&video, ntsc_second_of_mpeg2())?;
        // Two seconds: 59.94 frames, 60 as Encore counts them (M6.1661; 59 whole ones before).
        let wav = dir.join("song.wav");
        fs::write(&wav, mono_silence(96_000))?;
        let mut session = Session::new();
        let film = session.execute("asset.import", &json!({ "path": video }))?["asset"].clone();
        let made = session.execute("timeline.create", &json!({ "asset": film }))?;
        let id = made["timeline"].as_u64().ok_or("timeline")?;
        let rate = session.project.settings.frame_rate();
        let clips = session.execute("timeline.clips", &json!({ "timeline": id }))?;
        assert_eq!(clips["duration"].as_i64(), Some(rate.tick_of(30).0));
        let song = session.execute("asset.import", &json!({ "path": wav }))?["asset"].clone();
        let _ = session.execute(
            "timeline.addAudioTrack",
            &json!({ "timeline": id, "asset": song }),
        )?;
        let clips = session.execute("timeline.clips", &json!({ "timeline": id }))?;
        assert_eq!(clips["duration"].as_i64(), Some(rate.tick_of(60).0));
        assert_eq!(clips["clips"].as_array().map(Vec::len), Some(1));
        // After the video, on its frame (the clip's GOPs are not there).
        let added = session.execute(
            "timeline.addChapter",
            &json!({ "timeline": id, "time": rate.tick_of(47).0 }),
        )?;
        assert_eq!(added["time"].as_i64(), Some(rate.tick_of(47).0));
        assert!(
            session
                .execute(
                    "timeline.addChapter",
                    &json!({ "timeline": id, "time": rate.tick_of(70).0 }),
                )
                .is_err(),
            "past the sound"
        );
        // M6.1348: on the clip, on its GOP; the end of the clip trimmed to frame 10 takes it off, and nothing else moves (as
        // in Encore CS6: the chapter in the black stays where it is, the title as long as the sound).
        let _ = session.execute(
            "timeline.addChapter",
            &json!({ "timeline": id, "time": rate.tick_of(15).0 }),
        )?;
        let chapters = |session: &Session| -> Vec<i64> {
            session
                .project
                .timeline(disccraft_project::TimelineId(id))
                .map(|timeline| {
                    timeline
                        .chapters
                        .iter()
                        .map(|chapter| rate.frame_at(chapter.time))
                        .collect()
                })
                .unwrap_or_default()
        };
        assert_eq!(chapters(&session), [0, 15, 47]);
        let _ = session.execute(
            "timeline.trimVideo",
            &json!({ "timeline": id, "clip": 0, "edge": "out", "time": rate.tick_of(10).0 }),
        )?;
        let clips = session.execute("timeline.clips", &json!({ "timeline": id }))?;
        assert_eq!(clips["duration"].as_i64(), Some(rate.tick_of(60).0));
        assert_eq!(
            clips["clips"][0]["duration"].as_i64(),
            Some(rate.tick_of(10).0)
        );
        assert_eq!(chapters(&session), [0, 47]);
        // Taken back to frame 30: the chapter in the black stays where it is.
        let _ = session.execute(
            "timeline.trimVideo",
            &json!({ "timeline": id, "clip": 0, "edge": "out", "time": rate.tick_of(30).0 }),
        )?;
        let clips = session.execute("timeline.clips", &json!({ "timeline": id }))?;
        assert_eq!(
            clips["clips"][0]["duration"].as_i64(),
            Some(rate.tick_of(30).0)
        );
        assert_eq!(chapters(&session), [0, 47]);
        // The sound trimmed to frame 40: the chapter it leaves past its end stays, as in Encore CS6, and the timeline goes
        // on in black to 12 frames after it (the title's cell on Encore's DVD). None can be put past the sound.
        let _ = session.execute(
            "timeline.trimAudio",
            &json!({ "timeline": id, "track": 0, "edge": "out", "time": rate.tick_of(40).0 }),
        )?;
        let clips = session.execute("timeline.clips", &json!({ "timeline": id }))?;
        assert_eq!(clips["duration"].as_i64(), Some(rate.tick_of(59).0));
        assert_eq!(chapters(&session), [0, 47]);
        assert!(
            session
                .execute(
                    "timeline.addChapter",
                    &json!({ "timeline": id, "time": rate.tick_of(44).0 }),
                )
                .is_err(),
            "past the sound"
        );
        // M6.1348: the sound's file replaced by a shorter one (half a second), the same.
        let short = dir.join("short.wav");
        fs::write(&short, mono_silence(24_000))?;
        let _ = session.execute("asset.setPath", &json!({ "asset": song, "path": short }))?;
        let clips = session.execute("timeline.clips", &json!({ "timeline": id }))?;
        assert_eq!(clips["duration"].as_i64(), Some(rate.tick_of(59).0));
        assert_eq!(chapters(&session), [0, 47]);
        // Without the sound, the same: the chapter stays (a menu's button to it still goes there).
        let _ = session.execute(
            "timeline.removeAudioTrack",
            &json!({ "timeline": id, "track": 0 }),
        )?;
        let clips = session.execute("timeline.clips", &json!({ "timeline": id }))?;
        assert_eq!(clips["duration"].as_i64(), Some(rate.tick_of(59).0));
        assert_eq!(chapters(&session), [0, 47]);
        // The chapter removed, the timeline is as long as its video.
        let _ = session.execute(
            "timeline.removeChapter",
            &json!({ "timeline": id, "chapter": 1 }),
        )?;
        let clips = session.execute("timeline.clips", &json!({ "timeline": id }))?;
        assert_eq!(clips["duration"].as_i64(), Some(rate.tick_of(30).0));
        Ok(())
    }

    /// M6.1601: a poster frame that an edit of the sound leaves past the end of a timeline whose sound went on past its
    /// video goes, as the layer break there does (M6.1344) and as one on a picture trimmed off does (M6.862): the chapter
    /// shows its own frame. It stayed past the end (one typed into Properties in the black after the video). One still in
    /// the timeline stays, and so does one on a picture; undo gives it back.
    #[test]
    fn a_poster_frame_left_past_the_end_goes() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-poster-past-end")?;
        let video = dir.join("film.m2v");
        fs::write(&video, ntsc_second_of_mpeg2())?;
        // 60 frames of sound (59.94, as Encore counts them: M6.1661) past the video's 30.
        let wav = dir.join("song.wav");
        fs::write(&wav, mono_silence(96_000))?;
        let mut session = Session::new();
        let film = session.execute("asset.import", &json!({ "path": video }))?["asset"].clone();
        let made = session.execute("timeline.create", &json!({ "asset": film }))?;
        let id = made["timeline"].as_u64().ok_or("timeline")?;
        let song = session.execute("asset.import", &json!({ "path": wav }))?["asset"].clone();
        let _ = session.execute(
            "timeline.addAudioTrack",
            &json!({ "timeline": id, "asset": song }),
        )?;
        let rate = session.project.settings.frame_rate();
        let _ = session.execute(
            "timeline.addChapter",
            &json!({ "timeline": id, "time": rate.tick_of(15).0 }),
        )?;
        // The first chapter's poster in the black after the video, the second's on a picture.
        for (chapter, frame) in [(0, 50), (1, 20)] {
            let poster =
                json!({ "timeline": id, "chapter": chapter, "time": rate.tick_of(frame).0 });
            let _ = session.execute("timeline.setPosterFrame", &poster)?;
        }
        let posters = |session: &Session| -> Vec<Option<i64>> {
            let found = session.project.timeline(disccraft_project::TimelineId(id));
            found.map_or_else(Vec::new, |timeline| {
                let chapters = timeline.chapters.iter();
                chapters
                    .map(|chapter| chapter.poster.map(|poster| rate.frame_at(poster)))
                    .collect()
            })
        };
        assert_eq!(posters(&session), [Some(50), Some(20)]);
        let trim = |frame: i64| json!({ "timeline": id, "track": 0, "edge": "out", "time": rate.tick_of(frame).0 });
        // The sound trimmed to frame 55: the poster is still in the timeline.
        let _ = session.execute("timeline.trimAudio", &trim(55))?;
        assert_eq!(posters(&session), [Some(50), Some(20)]);
        // To frame 40: the timeline ends there, and the poster past it goes; the one on a picture stays.
        let _ = session.execute("timeline.trimAudio", &trim(40))?;
        let clips = session.execute("timeline.clips", &json!({ "timeline": id }))?;
        assert_eq!(clips["duration"].as_i64(), Some(rate.tick_of(40).0));
        assert_eq!(posters(&session), [None, Some(20)]);
        session.undo()?;
        assert_eq!(posters(&session), [Some(50), Some(20)]);
        // Without the sound, the same.
        let _ = session.execute(
            "timeline.removeAudioTrack",
            &json!({ "timeline": id, "track": 0 }),
        )?;
        assert_eq!(posters(&session), [None, Some(20)]);

        // A subtitle to 1.8 s (frame 53) makes it as long (M6.1348): a poster and the layer break after the video stay
        // while the track does, and go with it. The layer break stayed past the end, where the build stopped.
        let srt = dir.join("words.srt");
        fs::write(&srt, "1\n00:00:00,500 --> 00:00:01,800\nWords\n")?;
        let words = session.execute("asset.import", &json!({ "path": srt }))?["asset"].clone();
        let _ = session.execute(
            "timeline.addSubtitleTrack",
            &json!({ "timeline": id, "asset": words }),
        )?;
        let clips = session.execute("timeline.clips", &json!({ "timeline": id }))?;
        let frames = clips["duration"]
            .as_i64()
            .map(|ticks| rate.frame_at(disccraft_project::Tick(ticks)));
        assert!(frames.is_some_and(|frames| frames > 45), "{clips}");
        let poster = json!({ "timeline": id, "chapter": 0, "time": rate.tick_of(40).0 });
        let _ = session.execute("timeline.setPosterFrame", &poster)?;
        let point = json!({ "timeline": id, "time": rate.tick_of(45).0 });
        let _ = session.execute("disc.setLayerBreak", &point)?;
        let layer_break = |session: &Session| {
            let point = session.project.settings.layer_break;
            point.map(|point| rate.frame_at(point.time))
        };
        assert_eq!(posters(&session), [Some(40), Some(20)]);
        assert_eq!(layer_break(&session), Some(45));
        let _ = session.execute(
            "timeline.removeSubtitleTrack",
            &json!({ "timeline": id, "track": 0 }),
        )?;
        assert_eq!(posters(&session), [None, Some(20)]);
        assert_eq!(layer_break(&session), None);
        session.undo()?;
        assert_eq!(posters(&session), [Some(40), Some(20)]);
        assert_eq!(layer_break(&session), Some(45));
        Ok(())
    }

    /// The frames of the poster frames of the chapters of `timeline` and of the layer break when it is on `timeline`.
    fn marks_on(session: &Session, timeline: u64) -> (Vec<Option<i64>>, Option<i64>) {
        let rate = session.project.settings.frame_rate();
        let id = disccraft_project::TimelineId(timeline);
        let posters = session.project.timeline(id).map_or_else(Vec::new, |found| {
            let chapters = found.chapters.iter();
            chapters
                .map(|chapter| chapter.poster.map(|poster| rate.frame_at(poster)))
                .collect()
        });
        let point = (session.project.settings.layer_break).filter(|point| point.timeline == id);
        (posters, point.map(|point| rate.frame_at(point.time)))
    }

    /// The frames `timeline` plays (its title).
    fn frames_long(session: &mut Session, timeline: u64) -> Result<i64, Box<dyn Error>> {
        let rate = session.project.settings.frame_rate();
        let clips = session.execute(
            "timeline.clips",
            &serde_json::json!({ "timeline": timeline }),
        )?;
        let ticks = clips["duration"].as_i64().ok_or("duration")?;
        Ok(rate.frame_at(disccraft_project::Tick(ticks)))
    }

    /// M6.1606: a timeline of sound only (here left so by its video taken off, with the layer break set before) loses the
    /// poster frames and the layer break past the end of its sound trimmed or taken off, as one with a video does (M6.1601).
    /// They stayed: the edit of a timeline was looked at only when it had black after its video, which a timeline without
    /// video has not, and a video appended later left them past its end.
    #[test]
    fn a_sound_only_timeline_loses_what_is_past_its_shorter_end() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-sound-only-end")?;
        let video = dir.join("film.m2v");
        fs::write(&video, ntsc_second_of_mpeg2())?;
        // 90 frames of sound (89.91, as Encore counts them: M6.1661; 89 whole ones before).
        let wav = dir.join("song.wav");
        fs::write(&wav, mono_silence(144_000))?;
        let mut session = Session::new();
        let film = session.execute("asset.import", &json!({ "path": video }))?["asset"].clone();
        let song = session.execute("asset.import", &json!({ "path": wav }))?["asset"].clone();
        let made = session.execute("timeline.create", &json!({ "asset": film }))?;
        let id = made["timeline"].as_u64().ok_or("timeline")?;
        let _ = session.execute(
            "timeline.addAudioTrack",
            &json!({ "timeline": id, "asset": song }),
        )?;
        let rate = session.project.settings.frame_rate();
        // The layer break at 75, set while the timeline has its video, comes to 45 when the video's 30 frames go.
        let _ = session.execute(
            "disc.setLayerBreak",
            &json!({ "timeline": id, "time": rate.tick_of(75).0 }),
        )?;
        let _ = session.execute(
            "timeline.removeVideo",
            &json!({ "timeline": id, "clip": 0 }),
        )?;
        let found = session.project.timeline(disccraft_project::TimelineId(id));
        assert!(found.ok_or("timeline")?.is_sound_only());
        assert_eq!(frames_long(&mut session, id)?, 90);
        let _ = session.execute(
            "timeline.addChapter",
            &json!({ "timeline": id, "time": rate.tick_of(15).0 }),
        )?;
        for (chapter, frame) in [(0, 50), (1, 20)] {
            let poster =
                json!({ "timeline": id, "chapter": chapter, "time": rate.tick_of(frame).0 });
            let _ = session.execute("timeline.setPosterFrame", &poster)?;
        }
        let as_set = (vec![Some(50), Some(20)], Some(45));
        assert_eq!(marks_on(&session, id), as_set);
        let trim = |frame: i64| json!({ "timeline": id, "track": 0, "edge": "out", "time": rate.tick_of(frame).0 });
        // The sound trimmed to frame 55: all of them are in it; to frame 40, the poster and the layer break past it go.
        let _ = session.execute("timeline.trimAudio", &trim(55))?;
        assert_eq!(marks_on(&session, id), as_set);
        let _ = session.execute("timeline.trimAudio", &trim(40))?;
        assert_eq!(frames_long(&mut session, id)?, 40);
        let left = (vec![None, Some(20)], None);
        assert_eq!(marks_on(&session, id), left);
        session.undo()?;
        assert_eq!(marks_on(&session, id), as_set);
        // The sound taken off: the title is the 12 frames after the second chapter (M6.1348), and the same go.
        let _ = session.execute(
            "timeline.removeAudioClip",
            &json!({ "timeline": id, "track": 0, "clip": 0 }),
        )?;
        assert_eq!(marks_on(&session, id), left);
        // A video put on it then leaves nothing past its end.
        let _ = session.execute(
            "timeline.appendVideo",
            &json!({ "timeline": id, "asset": film }),
        )?;
        assert_eq!(frames_long(&mut session, id)?, 30);
        assert_eq!(marks_on(&session, id), left);
        session.undo()?;
        session.undo()?;
        assert_eq!(marks_on(&session, id), as_set);
        Ok(())
    }

    /// M6.1606: a timeline as long as its subtitles (M6.1348), the last of them taken off its file (`subtitle.removeCue`
    /// changes the file's cues, not the timeline), loses the poster frame and the layer break past its shorter end. They
    /// stayed (the build stopped at the layer break): the edit was looked at only when the timeline's clips or tracks
    /// changed.
    #[test]
    fn a_subtitle_taken_off_takes_what_is_past_the_shorter_end() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-subtitle-end")?;
        let video = dir.join("film.m2v");
        fs::write(&video, ntsc_second_of_mpeg2())?;
        // To 1.8 s: frame 53.
        let srt = dir.join("words.srt");
        fs::write(&srt, "1\n00:00:00,500 --> 00:00:01,800\nWords\n")?;
        let mut session = Session::new();
        let film = session.execute("asset.import", &json!({ "path": video }))?["asset"].clone();
        let words = session.execute("asset.import", &json!({ "path": srt }))?["asset"].clone();
        let made = session.execute("timeline.create", &json!({ "asset": film }))?;
        let id = made["timeline"].as_u64().ok_or("timeline")?;
        let _ = session.execute(
            "timeline.addSubtitleTrack",
            &json!({ "timeline": id, "asset": words }),
        )?;
        assert!(frames_long(&mut session, id)? > 45);
        let rate = session.project.settings.frame_rate();
        let poster = json!({ "timeline": id, "chapter": 0, "time": rate.tick_of(40).0 });
        let _ = session.execute("timeline.setPosterFrame", &poster)?;
        let _ = session.execute(
            "disc.setLayerBreak",
            &json!({ "timeline": id, "time": rate.tick_of(45).0 }),
        )?;
        let as_set = (vec![Some(40)], Some(45));
        assert_eq!(marks_on(&session, id), as_set);
        let _ = session.execute(
            "subtitle.removeCue",
            &json!({ "asset": words, "cue": 0, "timeline": id, "track": 0 }),
        )?;
        assert_eq!(frames_long(&mut session, id)?, 30);
        assert_eq!(marks_on(&session, id), (vec![None], None));
        session.undo()?;
        assert_eq!(marks_on(&session, id), as_set);
        Ok(())
    }

    /// M6.1606: a chapter left past the end of a timeline (its title goes on 12 frames after it, M6.1348) taken off takes
    /// the poster frame and the layer break in those 12 frames: they stayed past the end, as the chapters were not looked
    /// at.
    #[test]
    fn a_chapter_past_the_end_taken_off_takes_what_was_after_it() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-chapter-tail")?;
        let video = dir.join("film.m2v");
        fs::write(&video, ntsc_second_of_mpeg2())?;
        // 60 frames of sound (59.94, as Encore counts them: M6.1661).
        let wav = dir.join("song.wav");
        fs::write(&wav, mono_silence(96_000))?;
        let mut session = Session::new();
        let film = session.execute("asset.import", &json!({ "path": video }))?["asset"].clone();
        let song = session.execute("asset.import", &json!({ "path": wav }))?["asset"].clone();
        let made = session.execute("timeline.create", &json!({ "asset": film }))?;
        let id = made["timeline"].as_u64().ok_or("timeline")?;
        let _ = session.execute(
            "timeline.addAudioTrack",
            &json!({ "timeline": id, "asset": song }),
        )?;
        let rate = session.project.settings.frame_rate();
        // A chapter at 50, a poster frame at 58 and the layer break at 56, in the sound; the sound trimmed to 40 leaves
        // the chapter there, and the title goes on to 62, with the other two in it.
        let _ = session.execute(
            "timeline.addChapter",
            &json!({ "timeline": id, "time": rate.tick_of(50).0 }),
        )?;
        let poster = json!({ "timeline": id, "chapter": 0, "time": rate.tick_of(58).0 });
        let _ = session.execute("timeline.setPosterFrame", &poster)?;
        let _ = session.execute(
            "disc.setLayerBreak",
            &json!({ "timeline": id, "time": rate.tick_of(56).0 }),
        )?;
        let trim = json!({ "timeline": id, "track": 0, "edge": "out", "time": rate.tick_of(40).0 });
        let _ = session.execute("timeline.trimAudio", &trim)?;
        assert_eq!(frames_long(&mut session, id)?, 62);
        let as_set = (vec![Some(58), None], Some(56));
        assert_eq!(marks_on(&session, id), as_set);
        let _ = session.execute(
            "timeline.removeChapter",
            &json!({ "timeline": id, "chapter": 1 }),
        )?;
        assert_eq!(frames_long(&mut session, id)?, 40);
        assert_eq!(marks_on(&session, id), (vec![None], None));
        session.undo()?;
        assert_eq!(marks_on(&session, id), as_set);
        Ok(())
    }

    /// M6.1335: File ▸ Import ▸ Timeline… of a sound makes, as in Encore, a timeline of its name with no video and the
    /// sound on audio track 1, which the check lets be built (it plays black): as long as the sound's frames (M6.1661:
    /// as Encore counts them), its chapters on any frame of it and none past its end.
    #[test]
    fn a_sound_makes_a_timeline_of_its_own() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-sound-timeline")?;
        let wav = dir.join("song.wav");
        // 10.02 seconds of mono silence at 48 kHz: 300.3 frames of NTSC, so 300 whole ones (as Encore's DVD).
        let samples: u32 = 480_960;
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
        fs::write(&wav, bytes)?;
        let mut session = Session::new();
        let imported = session.execute("timeline.import", &json!({ "paths": [wav] }))?;
        let id =
            disccraft_project::TimelineId(imported["timelines"][0].as_u64().ok_or("timeline")?);
        let timeline = session.project.timeline(id).ok_or("timeline")?;
        assert_eq!(timeline.name, "song");
        assert!(timeline.is_sound_only());
        assert_eq!(timeline.audio.len(), 1);
        assert!(
            session
                .project
                .check()
                .iter()
                .all(|problem| problem.code != "emptyTimeline")
        );
        let rate = session.project.settings.frame_rate();
        let clips = session.execute("timeline.clips", &json!({ "timeline": id.0 }))?;
        assert_eq!(clips["duration"].as_i64(), Some(rate.tick_of(300).0));
        assert_eq!(clips["clips"].as_array().map(Vec::len), Some(0));
        let added = session.execute(
            "timeline.addChapter",
            &json!({ "timeline": id.0, "time": rate.tick_of(97).0 }),
        )?;
        assert_eq!(
            added["time"].as_i64(),
            Some(rate.tick_of(97).0),
            "on its frame"
        );
        assert!(
            session
                .execute(
                    "timeline.addChapter",
                    &json!({ "timeline": id.0, "time": rate.tick_of(320).0 }),
                )
                .is_err(),
            "past the end"
        );
        // M6.1444: a second timeline of the sound takes the next number, as Encore's ("a9 2" in encore-behavior.md 7,
        // 9.113); it took the same name.
        let asset = imported["assets"][0].as_u64().ok_or("asset")?;
        let again = session.execute("timeline.create", &json!({ "asset": asset }))?;
        let again = disccraft_project::TimelineId(again["timeline"].as_u64().ok_or("timeline")?);
        let name = session
            .project
            .timeline(again)
            .map(|found| found.name.clone());
        assert_eq!(name.as_deref(), Some("song 2"));
        Ok(())
    }

    /// M6.1387: Timeline ▸ New Timeline with a sound or a picture chosen (`timeline.create` of that asset) makes the
    /// timeline File ▸ Import ▸ Timeline… makes of its file: of a sound, a timeline of its name with no video and the
    /// sound on audio track 1; of a picture, one still clip of the Still Duration (`stillSeconds`, six seconds unless
    /// asked). The sound was taken for the timeline's video, which could not be read ("the file has no video"), and the
    /// picture made a still clip of ten hours.
    #[test]
    fn a_timeline_created_of_a_sound_or_a_picture_is_as_one_imported() -> Result<(), Box<dyn Error>>
    {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-create-sound-picture")?;
        let wav = dir.join("song.wav");
        // Two seconds of mono silence at 48 kHz.
        let samples: u32 = 96_000;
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
        fs::write(&wav, bytes)?;
        let png = dir.join("photo.png");
        let mut bytes = Vec::new();
        let mut encoder = png::Encoder::new(&mut bytes, 80, 60);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()?
            .write_image_data(&vec![128_u8; 80 * 60 * 3])?;
        fs::write(&png, bytes)?;
        let mut session = Session::new();
        let rate = session.project.settings.frame_rate();
        let sound = session.execute("asset.import", &json!({ "path": wav }))?["asset"].clone();
        let created = session.execute("timeline.create", &json!({ "asset": sound }))?;
        let id = disccraft_project::TimelineId(created["timeline"].as_u64().ok_or("timeline")?);
        let timeline = session.project.timeline(id).ok_or("timeline")?;
        assert_eq!(timeline.name, "song");
        assert!(timeline.is_sound_only());
        assert_eq!(timeline.audio.len(), 1);
        let problems = session.project.check();
        assert!(
            problems
                .iter()
                .all(|problem| problem.code != "unreadableFile"),
            "{problems:?}"
        );
        let clips = session.execute("timeline.clips", &json!({ "timeline": id.0 }))?;
        assert_eq!(clips["clips"].as_array().map(Vec::len), Some(0));
        // (Its 59.94 frames of NTSC, 60 as Encore counts them: M6.1661.)
        assert_eq!(clips["duration"].as_i64(), Some(rate.tick_of(60).0));

        let picture = session.execute("asset.import", &json!({ "path": png }))?["asset"].clone();
        // M6.1444: the second timeline of the picture takes the next number, as in Encore (it was "photo" again).
        for (params, frames, name) in [
            (json!({ "asset": picture }), 180, "photo"),
            (
                json!({ "asset": picture, "stillSeconds": 2 }),
                60,
                "photo 2",
            ),
        ] {
            let created = session.execute("timeline.create", &params)?;
            let id = created["timeline"].as_u64().ok_or("timeline")?;
            let clips = session.execute("timeline.clips", &json!({ "timeline": id }))?;
            assert_eq!(
                clips["duration"].as_i64(),
                Some(rate.tick_of(frames).0),
                "{params}"
            );
            assert_eq!(clips["clips"][0]["still"], json!(true));
            let timeline = session
                .project
                .timeline(disccraft_project::TimelineId(id))
                .ok_or("timeline")?;
            assert_eq!(timeline.name, name);
            assert_eq!(timeline.chapters.len(), 1);
        }
        Ok(())
    }

    /// The video clips of timeline `id` (their asset, first frame and frames), the clips of each audio track (asset, start,
    /// trim start, trim end) and the frames of the chapters.
    #[allow(clippy::type_complexity)]
    fn laid_out(
        session: &mut Session,
        id: u64,
    ) -> Result<
        (
            Vec<(u64, i64, i64)>,
            Vec<Vec<(u64, u32, u32, Option<u32>)>>,
            Vec<i64>,
        ),
        Box<dyn Error>,
    > {
        let rate = session.project.settings.frame_rate();
        let clips = session.execute("timeline.clips", &serde_json::json!({ "timeline": id }))?;
        let frames = |value: &Value| {
            value
                .as_i64()
                .map_or(-1, |ticks| rate.frame_at(disccraft_project::Tick(ticks)))
        };
        let videos = clips["clips"]
            .as_array()
            .ok_or("clips")?
            .iter()
            .map(|clip| {
                (
                    clip["asset"].as_u64().unwrap_or(0),
                    frames(&clip["start"]),
                    frames(&clip["duration"]),
                )
            })
            .collect();
        let timeline = session
            .project
            .timeline(disccraft_project::TimelineId(id))
            .ok_or("timeline")?;
        let sounds = timeline
            .audio
            .iter()
            .map(|track| {
                track
                    .clips()
                    .into_iter()
                    .map(|(_, clip)| (clip.asset.0, clip.start, clip.trim_start, clip.trim_end))
                    .collect()
            })
            .collect();
        let chapters = timeline
            .chapters
            .iter()
            .map(|chapter| rate.frame_at(chapter.time))
            .collect();
        Ok((videos, sounds, chapters))
    }

    /// M6.1603: a file put in the place of a clip's, as Encore CS6's Replace Asset (docs/encore-behavior.md 9.142), leaves
    /// what is on the timeline where it was. A shorter one: the clip keeps its place, black and silence where its file
    /// ends; the next clip, its sound and the chapters stay (before, the next clip moved up 30 frames while its sound stayed,
    /// a second late). A longer one: the clip keeps its length, and so does its sound (before, the next clip moved back 30
    /// frames and the first sound ran 29 frames into the second's on its track). The same length changes nothing; the answer
    /// says what changed; undo gives back the clips as they were.
    #[test]
    fn a_file_put_in_the_place_of_another_leaves_the_clips_where_they_were()
    -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-replaced-in-place")?;
        let write =
            |name: &str, pictures: usize, sound: usize| -> Result<PathBuf, Box<dyn Error>> {
                let path = dir.join(name);
                fs::write(&path, video_with_sound(pictures, sound)?)?;
                Ok(path)
            };
        let (first, second) = (write("first.vob", 60, 62)?, write("second.vob", 60, 62)?);
        let (short, longer, same) = (
            write("short.vob", 30, 32)?,
            write("longer.vob", 90, 93)?,
            write("same.vob", 60, 62)?,
        );
        let mut session = Session::new();
        let one = session.execute("asset.import", &json!({ "path": first }))?["asset"].clone();
        let two = session.execute("asset.import", &json!({ "path": second }))?["asset"].clone();
        let made = session.execute("timeline.create", &json!({ "asset": one }))?;
        let id = made["timeline"].as_u64().ok_or("timeline")?;
        let _ = session.execute(
            "timeline.appendVideo",
            &json!({ "timeline": id, "asset": two }),
        )?;
        let rate = session.project.settings.frame_rate();
        // A chapter on the part of the first clip that a shorter file leaves out, one before it.
        for frame in [12, 48] {
            let at = json!({ "timeline": id, "time": rate.tick_of(frame).0 });
            let _ = session.execute("timeline.addChapter", &at)?;
        }
        let (a, b) = (one.as_u64().ok_or("asset")?, two.as_u64().ok_or("asset")?);
        let as_made = (
            vec![(a, 0, 60), (b, 60, 60)],
            vec![vec![(a, 0, 0, None), (b, 60, 0, None)]],
            vec![0, 12, 48, 60],
        );
        assert_eq!(laid_out(&mut session, id)?, as_made);
        let made = session.project.clone();

        // Shorter: 30 frames of the first clip, then 30 of black; nothing else moves.
        let answer = session.execute("asset.setPath", &json!({ "asset": one, "path": short }))?;
        let shorter = (
            vec![(a, 0, 30), (b, 60, 60)],
            vec![vec![(a, 0, 0, None), (b, 60, 0, None)]],
            vec![0, 12, 48, 60],
        );
        assert_eq!(laid_out(&mut session, id)?, shorter);
        // (M6.1619: its sound keeps the black after it to where it ended, the clip's own. M6.1605 kept where it ended as
        // its out point, past the end of the shorter file.)
        assert_eq!(sound_blacks(&session, id), [vec![30, 0]]);
        assert_eq!(
            answer,
            json!({ "shorter": [{ "timeline": id, "clips": 1, "sounds": 1, "chapters": 1, "empty": 0 }] })
        );
        let clips = session.execute("timeline.clips", &json!({ "timeline": id }))?;
        assert_eq!(clips["duration"].as_i64(), Some(rate.tick_of(120).0));
        let errors = |session: &Session| -> Vec<String> {
            disccraft_check::check_project(&session.project)
                .into_iter()
                .filter(|problem| problem.severity == disccraft_project::Severity::Error)
                .map(|problem| problem.message)
                .collect()
        };
        assert_eq!(errors(&session), Vec::<String>::new());
        session.undo()?;
        assert_eq!(session.project, made);

        // Longer: the first clip ends where it did, and so does its sound, before the second clip's.
        let answer = session.execute("asset.setPath", &json!({ "asset": one, "path": longer }))?;
        let longer = (
            vec![(a, 0, 60), (b, 60, 60)],
            vec![vec![(a, 0, 0, Some(60)), (b, 60, 0, None)]],
            vec![0, 12, 48, 60],
        );
        assert_eq!(laid_out(&mut session, id)?, longer);
        assert_eq!(
            answer,
            json!({ "unused": [{ "timeline": id, "clips": 1, "sounds": 1 }] })
        );
        assert_eq!(errors(&session), Vec::<String>::new());
        session.undo()?;
        assert_eq!(session.project, made);

        // As long: nothing changes but the file (and the name, M6.1661: as Encore's item, the new file's).
        let answer = session.execute("asset.setPath", &json!({ "asset": one, "path": same }))?;
        assert_eq!(answer, json!({}));
        assert_eq!(laid_out(&mut session, id)?, as_made);
        let mut moved = made.clone();
        if let (Some(asset), Some(now)) = (
            moved.assets.get_mut(&disccraft_project::AssetId(a)),
            session.project.assets.get(&disccraft_project::AssetId(a)),
        ) {
            assert_eq!((asset.name.as_str(), now.name.as_str()), ("first", "same"));
            asset.path.clone_from(&now.path);
            asset.name.clone_from(&now.name);
        }
        assert_eq!(session.project, moved);
        session.undo()?;

        // A clip whose in point is past the end of the shorter file has nothing left to play: the check says so.
        let trim = json!({ "timeline": id, "clip": 0, "edge": "in", "time": rate.tick_of(36).0 });
        let _ = session.execute("timeline.trimVideo", &trim)?;
        let answer = session.execute("asset.setPath", &json!({ "asset": one, "path": short }))?;
        assert_eq!(answer["shorter"][0]["empty"], json!(1));
        // (The empty clip has no length: the clip after it starts after the gaps in front of the two, where it was.)
        let found = session
            .project
            .timeline(disccraft_project::TimelineId(id))
            .ok_or("timeline")?;
        assert_eq!(found.video_gap(0) + found.video_gap(1), 60);
        assert!(
            errors(&session)
                .iter()
                .any(|error| error.contains("has nothing left to play")),
            "{:?}",
            errors(&session)
        );
        Ok(())
    }

    /// M6.1603: a sound file put in the place of an audio clip's: a shorter one is silent to where the clip ended, a longer
    /// one ends there, and the clip after it on its track stays where it is (before, the longer sound ran 30 frames into it).
    #[test]
    fn a_sound_put_in_the_place_of_another_keeps_its_clip_where_it_was()
    -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-replaced-sound")?;
        let video = dir.join("film.m2v");
        fs::write(&video, ntsc_second_of_mpeg2())?;
        // 2 seconds (60 frames, as a clip of it is long), 3 seconds and half a second.
        let sound = |name: &str, samples: u32| -> Result<PathBuf, Box<dyn Error>> {
            let path = dir.join(name);
            fs::write(&path, mono_silence(samples))?;
            Ok(path)
        };
        let (song, other, longer, shorter) = (
            sound("song.wav", 96_000)?,
            sound("other.wav", 96_000)?,
            sound("longer.wav", 144_000)?,
            sound("shorter.wav", 24_000)?,
        );
        let mut session = Session::new();
        let film = session.execute("asset.import", &json!({ "path": video }))?["asset"].clone();
        let made = session.execute("timeline.create", &json!({ "asset": film }))?;
        let id = made["timeline"].as_u64().ok_or("timeline")?;
        let one = session.execute("asset.import", &json!({ "path": song }))?["asset"].clone();
        let two = session.execute("asset.import", &json!({ "path": other }))?["asset"].clone();
        let _ = session.execute(
            "timeline.addAudioTrack",
            &json!({ "timeline": id, "asset": one }),
        )?;
        let rate = session.project.settings.frame_rate();
        let at = json!({ "timeline": id, "track": 0, "asset": two, "time": rate.tick_of(60).0 });
        let _ = session.execute("timeline.addAudioClip", &at)?;
        let (a, b) = (one.as_u64().ok_or("asset")?, two.as_u64().ok_or("asset")?);
        let track =
            |session: &mut Session| -> Result<Vec<(u64, u32, u32, Option<u32>)>, Box<dyn Error>> {
                Ok(laid_out(session, id)?
                    .1
                    .first()
                    .cloned()
                    .unwrap_or_default())
            };
        assert_eq!(track(&mut session)?, [(a, 0, 0, None), (b, 60, 0, None)]);
        let made = session.project.clone();
        let answer = session.execute("asset.setPath", &json!({ "asset": one, "path": longer }))?;
        assert_eq!(
            track(&mut session)?,
            [(a, 0, 0, Some(60)), (b, 60, 0, None)]
        );
        assert_eq!(
            answer,
            json!({ "unused": [{ "timeline": id, "clips": 0, "sounds": 1 }] })
        );
        session.undo()?;
        assert_eq!(session.project, made);
        let answer = session.execute("asset.setPath", &json!({ "asset": one, "path": shorter }))?;
        // M6.1619: it keeps where it ended with black after its sound, the clip's own (M6.1605: as its out point, past the
        // end of the shorter file); its 59 whole frames, the 14 of the shorter one and 45 of black...
        assert_eq!(track(&mut session)?, [(a, 0, 0, None), (b, 60, 0, None)]);
        assert_eq!(sound_blacks(&session, id), [vec![45, 0]]);
        assert_eq!(
            answer,
            json!({ "shorter": [{ "timeline": id, "clips": 0, "sounds": 1, "chapters": 0, "empty": 0 }] })
        );
        // ... so that the file it had plays it whole again, as in Encore CS6: the project as it was.
        let answer = session.execute("asset.setPath", &json!({ "asset": one, "path": song }))?;
        assert_eq!(answer, json!({}));
        assert_eq!(session.project, made);
        Ok(())
    }

    /// M6.1603: one file on several timelines, twice on one, and as a still picture: each clip of it stays where it was; a
    /// picture put in the place of another changes no clip.
    #[test]
    fn a_file_on_several_timelines_stays_in_place_on_each() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-replaced-everywhere")?;
        let (first, other, short) = (
            dir.join("first.vob"),
            dir.join("other.vob"),
            dir.join("short.vob"),
        );
        fs::write(&first, video_with_sound(60, 62)?)?;
        fs::write(&other, video_with_sound(60, 62)?)?;
        fs::write(&short, video_with_sound(30, 32)?)?;
        let mut session = Session::new();
        let one = session.execute("asset.import", &json!({ "path": first }))?["asset"].clone();
        let two = session.execute("asset.import", &json!({ "path": other }))?["asset"].clone();
        let a = one.as_u64().ok_or("asset")?;
        let b = two.as_u64().ok_or("asset")?;
        // One timeline plays it, the other, and it again; another plays it and then the other.
        let made = session.execute("timeline.create", &json!({ "asset": one }))?;
        let twice = made["timeline"].as_u64().ok_or("timeline")?;
        for asset in [&two, &one] {
            let _ = session.execute(
                "timeline.appendVideo",
                &json!({ "timeline": twice, "asset": asset }),
            )?;
        }
        let made = session.execute("timeline.create", &json!({ "asset": one }))?;
        let once = made["timeline"].as_u64().ok_or("timeline")?;
        let _ = session.execute(
            "timeline.appendVideo",
            &json!({ "timeline": once, "asset": two }),
        )?;
        let answer = session.execute("asset.setPath", &json!({ "asset": one, "path": short }))?;
        let shorter = answer["shorter"].as_array().ok_or("shorter")?;
        assert_eq!(shorter.len(), 2, "{answer}");
        assert_eq!(
            laid_out(&mut session, twice)?.0,
            [(a, 0, 30), (b, 60, 60), (a, 120, 30)]
        );
        assert_eq!(laid_out(&mut session, once)?.0, [(a, 0, 30), (b, 60, 60)]);
        // (M6.1619: each sound keeps where it ended with black after it, M6.1605 as its out point.)
        let sounds = laid_out(&mut session, twice)?.1;
        assert_eq!(
            sounds,
            [vec![(a, 0, 0, None), (b, 60, 0, None), (a, 120, 0, None)]]
        );
        assert_eq!(sound_blacks(&session, twice), [vec![30, 0, 30]]);
        assert_eq!(sound_blacks(&session, once), [vec![30, 0]]);

        // A still clip's picture has no length of its own: another picture changes nothing.
        let (wide, tall) = (dir.join("wide.png"), dir.join("tall.png"));
        for (path, (width, height)) in [(&wide, (64_u32, 36_u32)), (&tall, (36, 64))] {
            let mut bytes = Vec::new();
            let mut encoder = png::Encoder::new(&mut bytes, width, height);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            let pixels = vec![90; (width * height * 3) as usize];
            encoder.write_header()?.write_image_data(&pixels)?;
            fs::write(path, bytes)?;
        }
        let still = session.execute("asset.import", &json!({ "path": wide }))?["asset"].clone();
        let made = session.execute(
            "timeline.create",
            &json!({ "asset": still, "stillSeconds": 2 }),
        )?;
        let id = made["timeline"].as_u64().ok_or("timeline")?;
        let before = laid_out(&mut session, id)?;
        let answer = session.execute("asset.setPath", &json!({ "asset": still, "path": tall }))?;
        assert_eq!(answer, json!({}));
        assert_eq!(laid_out(&mut session, id)?, before);
        Ok(())
    }

    /// M6.1608: a clip a shorter file left with nothing to play (its in point past that file's end) plays again of a longer
    /// one where it was, in the empty track it left in front of the next clip: the file it had gives back the timeline as
    /// it was, a longer one plays up to the next clip, and nothing after it moves (before, the next clip moved back 24
    /// frames, by what it played again, the empty track still in front of it). Undo and redo take one step each.
    #[test]
    fn a_clip_left_with_nothing_to_play_plays_again_where_it_was() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-replaced-back")?;
        let write =
            |name: &str, pictures: usize, sound: usize| -> Result<PathBuf, Box<dyn Error>> {
                let path = dir.join(name);
                fs::write(&path, video_with_sound(pictures, sound)?)?;
                Ok(path)
            };
        let (first, second) = (write("first.vob", 60, 62)?, write("second.vob", 60, 62)?);
        let (short, longer) = (write("short.vob", 30, 32)?, write("longer.vob", 90, 93)?);
        let mut session = Session::new();
        let one = session.execute("asset.import", &json!({ "path": first }))?["asset"].clone();
        let two = session.execute("asset.import", &json!({ "path": second }))?["asset"].clone();
        let made = session.execute("timeline.create", &json!({ "asset": one }))?;
        let id = made["timeline"].as_u64().ok_or("timeline")?;
        let _ = session.execute(
            "timeline.appendVideo",
            &json!({ "timeline": id, "asset": two }),
        )?;
        let rate = session.project.settings.frame_rate();
        let trim = json!({ "timeline": id, "clip": 0, "edge": "in", "time": rate.tick_of(36).0 });
        let _ = session.execute("timeline.trimVideo", &trim)?;
        let (a, b) = (one.as_u64().ok_or("asset")?, two.as_u64().ok_or("asset")?);
        let trimmed = laid_out(&mut session, id)?;
        assert_eq!(trimmed.0, [(a, 36, 24), (b, 60, 60)]);
        // (Its sound ends with it.)
        assert_eq!(trimmed.1, [vec![(a, 36, 36, Some(60)), (b, 60, 0, None)]]);
        let made = session.project.clone();
        let answer = session.execute("asset.setPath", &json!({ "asset": one, "path": short }))?;
        assert_eq!(answer["shorter"][0]["empty"], json!(1), "{answer}");
        let emptied = session.project.clone();

        // The file it had: the timeline as it was.
        let answer = session.execute("asset.setPath", &json!({ "asset": one, "path": first }))?;
        assert_eq!(laid_out(&mut session, id)?, trimmed);
        assert_eq!(answer, json!({}));
        assert_eq!(session.project, made);
        session.undo()?;
        assert_eq!(session.project, emptied);
        session.redo()?;
        assert_eq!(session.project, made);
        session.undo()?;

        // A longer file: up to the next clip, its sound as it was.
        let answer = session.execute("asset.setPath", &json!({ "asset": one, "path": longer }))?;
        assert_eq!(laid_out(&mut session, id)?, trimmed);
        assert_eq!(
            answer,
            json!({ "unused": [{ "timeline": id, "clips": 1, "sounds": 0 }] })
        );
        session.undo()?;
        assert_eq!(session.project, emptied);
        Ok(())
    }

    /// M6.1608: a file cut in two clips, the second of which a shorter file leaves with nothing to play: the file it had
    /// back, the second clip plays where it was and the clip after the two stays at 60 (before, it moved to 84). (The first
    /// clip ends where the shorter file did, black after it: the clip has no out point of its own to go back to.)
    #[test]
    fn a_file_cut_in_two_clips_comes_back_without_moving_what_follows() -> Result<(), Box<dyn Error>>
    {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-replaced-cut")?;
        let (first, second, short) = (
            dir.join("first.vob"),
            dir.join("second.vob"),
            dir.join("short.vob"),
        );
        fs::write(&first, video_with_sound(60, 62)?)?;
        fs::write(&second, video_with_sound(60, 62)?)?;
        fs::write(&short, video_with_sound(30, 32)?)?;
        let mut session = Session::new();
        let one = session.execute("asset.import", &json!({ "path": first }))?["asset"].clone();
        let two = session.execute("asset.import", &json!({ "path": second }))?["asset"].clone();
        let made = session.execute("timeline.create", &json!({ "asset": one }))?;
        let id = made["timeline"].as_u64().ok_or("timeline")?;
        for asset in [&one, &two] {
            let _ = session.execute(
                "timeline.appendVideo",
                &json!({ "timeline": id, "asset": asset }),
            )?;
        }
        let rate = session.project.settings.frame_rate();
        // The file cut at 36: the first clip to there, the second from there, and the other file after them.
        let edit =
            |session: &mut Session, command: &str, clip: usize, edge: Option<&str>, frame| {
                let mut params =
                    json!({ "timeline": id, "clip": clip, "time": rate.tick_of(frame).0 });
                if let Some(edge) = edge {
                    params["edge"] = json!(edge);
                }
                session.execute(command, &params).map(|_| ())
            };
        edit(&mut session, "timeline.trimVideo", 0, Some("out"), 36)?;
        edit(&mut session, "timeline.trimVideo", 1, Some("in"), 96)?;
        edit(&mut session, "timeline.moveVideo", 1, None, 36)?;
        edit(&mut session, "timeline.moveVideo", 2, None, 60)?;
        let (a, b) = (one.as_u64().ok_or("asset")?, two.as_u64().ok_or("asset")?);
        assert_eq!(
            laid_out(&mut session, id)?.0,
            [(a, 0, 36), (a, 36, 24), (b, 60, 60)]
        );
        let answer = session.execute("asset.setPath", &json!({ "asset": one, "path": short }))?;
        assert_eq!(answer["shorter"][0]["empty"], json!(1), "{answer}");
        let emptied = session.project.clone();
        let found = session
            .project
            .timeline(disccraft_project::TimelineId(id))
            .ok_or("timeline")?;
        assert_eq!((found.video_gap(1), found.video_gap(2)), (6, 24));

        let _ = session.execute("asset.setPath", &json!({ "asset": one, "path": first }))?;
        let back = laid_out(&mut session, id)?;
        assert_eq!(back.0, [(a, 0, 30), (a, 36, 24), (b, 60, 60)]);
        session.undo()?;
        assert_eq!(session.project, emptied);
        session.redo()?;
        assert_eq!(laid_out(&mut session, id)?, back);
        Ok(())
    }

    /// M6.1608: a sound a shorter file left with nothing to play (its in point past that file's end) sounds again of a
    /// longer one up to the next clip on its track, and of the file it had as it did (before, the longer one ran 30 frames
    /// into the next clip).
    #[test]
    fn a_sound_left_with_nothing_to_play_stops_at_the_next_clip() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-replaced-sound-back")?;
        let video = dir.join("film.m2v");
        fs::write(&video, ntsc_second_of_mpeg2())?;
        let sound = |name: &str, samples: u32| -> Result<PathBuf, Box<dyn Error>> {
            let path = dir.join(name);
            fs::write(&path, mono_silence(samples))?;
            Ok(path)
        };
        // 2 seconds (60 frames), 3 seconds and half a second.
        let (song, other, longer, shorter) = (
            sound("song.wav", 96_000)?,
            sound("other.wav", 96_000)?,
            sound("longer.wav", 144_000)?,
            sound("shorter.wav", 24_000)?,
        );
        let mut session = Session::new();
        let film = session.execute("asset.import", &json!({ "path": video }))?["asset"].clone();
        let made = session.execute("timeline.create", &json!({ "asset": film }))?;
        let id = made["timeline"].as_u64().ok_or("timeline")?;
        let one = session.execute("asset.import", &json!({ "path": song }))?["asset"].clone();
        let two = session.execute("asset.import", &json!({ "path": other }))?["asset"].clone();
        let _ = session.execute(
            "timeline.addAudioTrack",
            &json!({ "timeline": id, "asset": one }),
        )?;
        let rate = session.project.settings.frame_rate();
        let at = json!({ "timeline": id, "track": 0, "asset": two, "time": rate.tick_of(60).0 });
        let _ = session.execute("timeline.addAudioClip", &at)?;
        let trim = json!({ "timeline": id, "track": 0, "clip": 0, "edge": "in", "time": rate.tick_of(36).0 });
        let _ = session.execute("timeline.trimAudio", &trim)?;
        let (a, b) = (one.as_u64().ok_or("asset")?, two.as_u64().ok_or("asset")?);
        let track =
            |session: &mut Session| -> Result<Vec<(u64, u32, u32, Option<u32>)>, Box<dyn Error>> {
                Ok(laid_out(session, id)?
                    .1
                    .first()
                    .cloned()
                    .unwrap_or_default())
            };
        let trimmed = [(a, 36, 36, None), (b, 60, 0, None)];
        assert_eq!(track(&mut session)?, trimmed);
        let made = session.project.clone();
        let _ = session.execute("asset.setPath", &json!({ "asset": one, "path": shorter }))?;
        assert_eq!(track(&mut session)?, trimmed);
        // (M6.1619: black where it played, to the 60 frames it ended at: its 59.94 as Encore counts them, M6.1661.)
        assert_eq!(sound_blacks(&session, id), [vec![24, 0]]);
        let emptied = session.project.clone();
        // M6.1619: its in edge drawn in, it ends where it did, the black after its sound to there: it plays a frame of the
        // shorter file, from 14, as M6.1608's did (it moved its end to 37); and it goes back no further than the clip
        // before it ends (it went over it), with nothing to play still then.
        let tick = |frame: i64| rate.tick_of(frame).0;
        let played = |session: &Session| -> Option<(usize, (i64, Option<i64>))> {
            let track = session
                .project
                .timeline(disccraft_project::TimelineId(id))?;
            let (number, clip) =
                (track.audio.first()?.clips().into_iter()).find(|(_, clip)| clip.asset.0 == a)?;
            Some((number, super::audio_clip_span(session, &clip)))
        };
        let inward = |number: usize| json!({ "timeline": id, "track": 0, "clip": number, "edge": "in", "time": tick(40) });
        let _ = session.execute("timeline.trimAudio", &inward(0))?;
        assert_eq!(played(&session), Some((0, (14, Some(60)))));
        session.undo()?;
        let brief = session.execute("asset.import", &json!({ "path": shorter }))?["asset"].clone();
        let before = json!({ "timeline": id, "track": 0, "asset": brief, "time": 0 });
        let _ = session.execute("timeline.addAudioClip", &before)?;
        let number = played(&session).ok_or("clip")?.0;
        let _ = session.execute("timeline.trimAudio", &inward(number))?;
        assert_eq!(played(&session), Some((number, (15, Some(60)))));
        for _ in 0..3 {
            session.undo()?;
        }
        assert_eq!(session.project, emptied);
        let answer = session.execute("asset.setPath", &json!({ "asset": one, "path": longer }))?;
        // (M6.1619: to the 60 frames of the title it ended at, its 59.94 as Encore counts them: M6.1661; 59, its whole
        // frames, before; M6.1608 to 60, the 59.94 it had played to rounded.)
        assert_eq!(
            track(&mut session)?,
            [(a, 36, 36, Some(60)), (b, 60, 0, None)]
        );
        assert_eq!(sound_blacks(&session, id), [vec![0, 0]]);
        assert_eq!(
            answer,
            json!({ "unused": [{ "timeline": id, "clips": 0, "sounds": 1 }] })
        );
        session.undo()?;
        let answer = session.execute("asset.setPath", &json!({ "asset": one, "path": song }))?;
        assert_eq!(answer, json!({}));
        assert_eq!(session.project, made);
        Ok(())
    }

    /// M6.1619: the black each audio clip of `timeline` keeps after its sound, track by track.
    fn sound_blacks(session: &Session, timeline: u64) -> Vec<Vec<u32>> {
        (session
            .project
            .timeline(disccraft_project::TimelineId(timeline)))
        .map_or_else(Vec::new, |found| {
            (found.audio.iter())
                .map(|track| {
                    (track.clips().into_iter())
                        .map(|(_, clip)| clip.end_gap)
                        .collect()
                })
                .collect()
        })
    }

    /// M6.1605: the black a timeline keeps after its last clip.
    fn kept_black(session: &Session, timeline: u64) -> u32 {
        (session
            .project
            .timeline(disccraft_project::TimelineId(timeline)))
        .map_or(0, |t| t.end_gap)
    }

    /// M6.1605: a timeline of two clips of 60 frames (`first.vob` and `last.vob` in `dir`) with a chapter at 96 on the
    /// part of the last clip a shorter file leaves out, its poster frame at 102 and the layer break at 104; then the last
    /// clip's file put in the place of a shorter one (`short.vob`, 30 frames; `again.vob` is one of 60 and `longer.vob` of
    /// 90). The session, the timeline, its two assets, the project before the shorter file and the answer of that.
    fn last_clip_made_shorter(
        dir: &Path,
    ) -> Result<(Session, u64, (u64, u64), disccraft_project::Project, Value), Box<dyn Error>> {
        use serde_json::json;
        let write =
            |name: &str, pictures: usize, sound: usize| -> Result<PathBuf, Box<dyn Error>> {
                let path = dir.join(name);
                fs::write(&path, video_with_sound(pictures, sound)?)?;
                Ok(path)
            };
        let (first, last) = (write("first.vob", 60, 62)?, write("last.vob", 60, 62)?);
        let short = write("short.vob", 30, 32)?;
        let _ = (write("again.vob", 60, 62)?, write("longer.vob", 90, 93)?);
        let mut session = Session::new();
        let one = session.execute("asset.import", &json!({ "path": first }))?["asset"].clone();
        let two = session.execute("asset.import", &json!({ "path": last }))?["asset"].clone();
        let made = session.execute("timeline.create", &json!({ "asset": one }))?;
        let id = made["timeline"].as_u64().ok_or("timeline")?;
        let _ = session.execute(
            "timeline.appendVideo",
            &json!({ "timeline": id, "asset": two }),
        )?;
        let rate = session.project.settings.frame_rate();
        let at = json!({ "timeline": id, "time": rate.tick_of(96).0 });
        let _ = session.execute("timeline.addChapter", &at)?;
        let poster = json!({ "timeline": id, "chapter": 2, "time": rate.tick_of(102).0 });
        let _ = session.execute("timeline.setPosterFrame", &poster)?;
        let point = json!({ "timeline": id, "time": rate.tick_of(104).0 });
        let _ = session.execute("disc.setLayerBreak", &point)?;
        let (a, b) = (one.as_u64().ok_or("asset")?, two.as_u64().ok_or("asset")?);
        assert_eq!(laid_out(&mut session, id)?.0, [(a, 0, 60), (b, 60, 60)]);
        assert_eq!(frames_long(&mut session, id)?, 120);
        assert_eq!(marks_on(&session, id), last_clip_marks());
        let before = session.project.clone();
        let answer = session.execute("asset.setPath", &json!({ "asset": two, "path": short }))?;
        Ok((session, id, (a, b), before, answer))
    }

    /// The poster frames and the layer break of [`last_clip_made_shorter`]'s timeline.
    fn last_clip_marks() -> (Vec<Option<i64>>, Option<i64>) {
        (vec![None, None, Some(102)], Some(104))
    }

    /// M6.1605: a shorter file in the place of the last clip's: as in Encore CS6 (docs/encore-behavior.md 9.142), the clip
    /// keeps its length and the title is as long as before, black after the file's end (the timeline's `endGap`), with the
    /// chapter, the poster frame and the layer break on it. Before, the title ended with the shorter file and they went
    /// (M6.1606) or stayed past its end. The file it had plays it whole again; a longer one as far as the black goes. Each
    /// is undone in one step.
    #[test]
    fn the_last_clip_keeps_its_length_in_black_after_a_shorter_file() -> Result<(), Box<dyn Error>>
    {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-replaced-last")?;
        let (mut session, id, (a, b), made, answer) = last_clip_made_shorter(&dir)?;
        let two = json!(b);
        let trim = |session: &Session| {
            (session.project.timeline(disccraft_project::TimelineId(id)))
                .map(|found| found.video_trim(1))
        };
        // Shorter: 30 frames of it and 30 of black; the title, the chapter, the poster frame and the layer break stay.
        assert_eq!(answer["shorter"][0]["clips"], json!(1));
        assert_eq!(answer["shorter"][0]["chapters"], json!(1));
        assert_eq!(laid_out(&mut session, id)?.0, [(a, 0, 60), (b, 60, 30)]);
        assert_eq!(kept_black(&session, id), 30);
        assert_eq!(frames_long(&mut session, id)?, 120);
        let clips = session.execute("timeline.clips", &json!({ "timeline": id }))?;
        assert_eq!(clips["endGap"], json!(30));
        assert_eq!(marks_on(&session, id), last_clip_marks());
        assert_eq!(laid_out(&mut session, id)?.2, [0, 60, 96]);
        let errors: Vec<String> = disccraft_check::check_project(&session.project)
            .into_iter()
            .filter(|problem| problem.severity == disccraft_project::Severity::Error)
            .map(|problem| problem.message)
            .collect();
        assert_eq!(errors, Vec::<String>::new());
        let shorter = session.project.clone();
        session.undo()?;
        assert_eq!(session.project, made);

        // The file it had (a copy of it) again: the clip plays all of it, with no black (Encore: its out point).
        let short = dir.join("short.vob");
        let _ = session.execute("asset.setPath", &json!({ "asset": two, "path": short }))?;
        let again = dir.join("again.vob");
        let answer = session.execute("asset.setPath", &json!({ "asset": two, "path": again }))?;
        assert_eq!(answer, json!({}));
        assert_eq!(laid_out(&mut session, id)?.0, [(a, 0, 60), (b, 60, 60)]);
        assert_eq!(
            (kept_black(&session, id), trim(&session)),
            (0, Some(disccraft_project::ClipTrim::default()))
        );
        session.undo()?;
        assert_eq!(session.project, shorter);
        // A longer one: as far as the black goes, and no further.
        let longer = dir.join("longer.vob");
        let answer = session.execute("asset.setPath", &json!({ "asset": two, "path": longer }))?;
        assert_eq!(answer["unused"][0]["clips"], json!(1));
        assert_eq!(laid_out(&mut session, id)?.0, [(a, 0, 60), (b, 60, 60)]);
        assert_eq!(kept_black(&session, id), 0);
        Ok(())
    }

    /// M6.1605: the out edge of the last clip is the end of the black kept after it: let go in it, the black ends there;
    /// past it, it does not grow; before the clip's own end, the clip is trimmed and the black goes. Each is undone in one
    /// step.
    #[test]
    fn the_out_edge_of_the_last_clip_trims_the_black_kept_after_it() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-replaced-last-trim")?;
        let (mut session, id, _, _, _) = last_clip_made_shorter(&dir)?;
        let shorter = session.project.clone();
        let rate = session.project.settings.frame_rate();
        let out = |frame: i64| json!({ "timeline": id, "clip": 1, "edge": "out", "time": rate.tick_of(frame).0 });
        let answer = session.execute("timeline.trimVideo", &out(105))?;
        assert_eq!(answer["endGap"], json!(15));
        assert_eq!(
            (kept_black(&session, id), frames_long(&mut session, id)?),
            (15, 105)
        );
        assert_eq!(marks_on(&session, id), last_clip_marks());
        // (Nothing changes: no step to undo.)
        let _ = session.execute("timeline.trimVideo", &out(130))?;
        assert_eq!(
            (kept_black(&session, id), frames_long(&mut session, id)?),
            (15, 105)
        );
        session.undo()?;
        assert_eq!(session.project, shorter);
        let _ = session.execute("timeline.trimVideo", &out(80))?;
        assert_eq!(kept_black(&session, id), 0);
        assert!(laid_out(&mut session, id)?.0[1].2 < 30);
        session.undo()?;
        assert_eq!(session.project, shorter);
        Ok(())
    }

    /// M6.1605: a clip put after the last clip starts after the black kept after it, which is empty track in front of it;
    /// the last clip taken off takes the black and the chapter on it with it. Each is undone in one step.
    #[test]
    fn a_clip_put_after_the_black_or_the_last_clip_taken_off() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-replaced-last-edit")?;
        let (mut session, id, (a, b), _, _) = last_clip_made_shorter(&dir)?;
        let shorter = session.project.clone();
        let _ = session.execute(
            "timeline.appendVideo",
            &json!({ "timeline": id, "asset": a }),
        )?;
        assert_eq!(
            laid_out(&mut session, id)?.0,
            [(a, 0, 60), (b, 60, 30), (a, 120, 60)]
        );
        assert_eq!(kept_black(&session, id), 0);
        session.undo()?;
        assert_eq!(session.project, shorter);
        let _ = session.execute(
            "timeline.removeVideo",
            &json!({ "timeline": id, "clip": 1 }),
        )?;
        assert_eq!(laid_out(&mut session, id)?.0, [(a, 0, 60)]);
        assert_eq!(
            (kept_black(&session, id), frames_long(&mut session, id)?),
            (0, 60)
        );
        assert_eq!(laid_out(&mut session, id)?.2, [0]);
        session.undo()?;
        assert_eq!(session.project, shorter);
        Ok(())
    }

    /// M6.1605: a shorter sound in the place of the one a title is as long as (a timeline of sound alone, and one whose
    /// sound goes on past its video): the title keeps its length, as in Encore CS6, black after the end of the sound; the
    /// file it had plays it whole again. Before, the title ended with the shorter sound, and the file it had played only as
    /// much as the shorter one. M6.1619: the black is the audio clip's own (Encore CS6 draws it on the clip, 9.146), not the
    /// timeline's after its video (M6.1605 kept 59 frames after the 30 of video, the sound's out point past the end of its
    /// file): the end of the black is the out edge of the audio clip, which, let go in the black, changes nothing, and in
    /// its sound trims it, the black going; a video put on a timeline of sound alone plays over it.
    #[test]
    fn a_shorter_sound_keeps_the_length_of_its_title() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-replaced-sound-end")?;
        let video = dir.join("film.m2v");
        fs::write(&video, ntsc_second_of_mpeg2())?;
        // 90 frames of sound as Encore counts them (89.91: M6.1661; 89 whole ones before), a copy, and 30 (29.97).
        let sound = |name: &str, samples: u32| -> Result<PathBuf, Box<dyn Error>> {
            let path = dir.join(name);
            fs::write(&path, mono_silence(samples))?;
            Ok(path)
        };
        let (song, again, short) = (
            sound("song.wav", 144_000)?,
            sound("again.wav", 144_000)?,
            sound("short.wav", 48_000)?,
        );
        let mut session = Session::new();
        let film = session.execute("asset.import", &json!({ "path": video }))?["asset"].clone();
        let tune = session.execute("asset.import", &json!({ "path": song }))?["asset"].clone();
        let made = session.execute("timeline.create", &json!({ "asset": film }))?;
        let id = made["timeline"].as_u64().ok_or("timeline")?;
        let _ = session.execute(
            "timeline.addAudioTrack",
            &json!({ "timeline": id, "asset": tune }),
        )?;
        let rate = session.project.settings.frame_rate();
        // The black after the video, and the black after the sound.
        let kept = |session: &Session| (kept_black(session, id), sound_blacks(session, id));
        assert_eq!(frames_long(&mut session, id)?, 90);
        let made = session.project.clone();

        // Past the video: the title keeps its 90 frames, 60 of black after the 30 of sound.
        let _ = session.execute("asset.setPath", &json!({ "asset": tune, "path": short }))?;
        assert_eq!(kept(&session), (0, vec![vec![60]]));
        assert_eq!(frames_long(&mut session, id)?, 90);
        // The file it had (a copy of it) again: the sound plays to its end, with no black (Encore: its out point), and the
        // timeline is as it was.
        let answer = session.execute("asset.setPath", &json!({ "asset": tune, "path": again }))?;
        assert_eq!(answer, json!({}));
        let track = &laid_out(&mut session, id)?.1[0];
        assert_eq!((track[0].3, kept(&session)), (None, (0, vec![vec![0]])));
        assert_eq!(frames_long(&mut session, id)?, 90);
        let _ = session.execute("asset.setPath", &json!({ "asset": tune, "path": song }))?;
        assert_eq!(session.project, made);
        for _ in 0..3 {
            session.undo()?;
        }
        assert_eq!(session.project, made);

        // Of sound alone: the black from the end of its sound, whose end is the audio clip's out edge.
        let _ = session.execute(
            "timeline.removeVideo",
            &json!({ "timeline": id, "clip": 0 }),
        )?;
        let _ = session.execute("asset.setPath", &json!({ "asset": tune, "path": short }))?;
        assert_eq!(kept(&session), (0, vec![vec![60]]));
        assert_eq!(frames_long(&mut session, id)?, 90);
        let shorter = session.project.clone();
        let out = |frame: i64| json!({ "timeline": id, "track": 0, "clip": 0, "edge": "out", "time": rate.tick_of(frame).0 });
        // In the black, and past it: nothing changes (no step to undo).
        for frame in [40, 120] {
            let answer = session.execute("timeline.trimAudio", &out(frame))?;
            assert_eq!(answer["endGap"], json!(60), "{frame}");
            assert_eq!(session.project, shorter, "{frame}");
        }
        // In its sound: trimmed, the black gone.
        let answer = session.execute("timeline.trimAudio", &out(20))?;
        assert_eq!(answer["trimEnd"], json!(20));
        assert_eq!(kept(&session), (0, vec![vec![0]]));
        assert_eq!(frames_long(&mut session, id)?, 20);
        session.undo()?;
        assert_eq!(session.project, shorter);
        // A video put on it plays over the black: the title as long still.
        let _ = session.execute(
            "timeline.appendVideo",
            &json!({ "timeline": id, "asset": film }),
        )?;
        assert_eq!(kept(&session), (0, vec![vec![60]]));
        assert_eq!(frames_long(&mut session, id)?, 90);
        Ok(())
    }

    /// M6.1613: a timeline of sound alone that keeps black after the end of its sound (M6.1605: a shorter sound put in the
    /// place of the one it was as long as) keeps none once its sound is taken off: it plays nothing, as in Encore CS6, where
    /// that black is the end of the audio clip and goes with it. Before, the timeline left with nothing kept the 89 frames:
    /// `timeline.clips` and the Timeline Viewer had it last that long (drawing its black), while the disc made a moment of
    /// black of it. Undo gives it back; a video put on it next starts a timeline afresh. (M6.1619: the black is the audio
    /// clip's, which goes with it, and moves with it: a sound moved along ends that much later.)
    #[test]
    fn a_timeline_left_with_nothing_keeps_no_black() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-kept-black-emptied")?;
        let video = dir.join("film.m2v");
        fs::write(&video, ntsc_second_of_mpeg2())?;
        let (song, short) = (dir.join("song.wav"), dir.join("short.wav"));
        fs::write(&song, mono_silence(144_000))?;
        fs::write(&short, mono_silence(48_000))?;
        let mut session = Session::new();
        let film = session.execute("asset.import", &json!({ "path": video }))?["asset"].clone();
        let tune = session.execute("asset.import", &json!({ "path": song }))?["asset"].clone();
        let made = session.execute("timeline.create", &json!({ "asset": film }))?;
        let id = made["timeline"].as_u64().ok_or("timeline")?;
        let _ = session.execute(
            "timeline.addAudioTrack",
            &json!({ "timeline": id, "asset": tune }),
        )?;
        let _ = session.execute(
            "timeline.removeVideo",
            &json!({ "timeline": id, "clip": 0 }),
        )?;
        let _ = session.execute("asset.setPath", &json!({ "asset": tune, "path": short }))?;
        let timeline = disccraft_project::TimelineId(id);
        let kept = |session: &Session| {
            let sound = sound_blacks(session, id);
            (kept_black(session, id), sound.concat())
        };
        assert_eq!(kept(&session), (0, vec![60]));
        assert_eq!(frames_long(&mut session, id)?, 90);
        let tracks = session
            .project
            .timeline(timeline)
            .map_or(0, |t| t.audio.len());
        for (command, params) in [
            (
                "timeline.removeAudioTrack",
                json!({ "timeline": id, "track": 0 }),
            ),
            (
                "timeline.removeAudioClip",
                json!({ "timeline": id, "track": 0, "clip": 0 }),
            ),
        ] {
            let _ = session.execute(command, &params)?;
            let found = session.project.timeline(timeline).ok_or("timeline")?;
            assert!(found.plays_nothing(), "{command}");
            assert_eq!(
                (kept_black(&session, id), frames_long(&mut session, id)?),
                (0, 0),
                "{command}"
            );
            session.undo()?;
            assert_eq!(kept(&session), (0, vec![60]), "{command}");
            assert_eq!(frames_long(&mut session, id)?, 90, "{command}");
        }
        assert_eq!(
            session
                .project
                .timeline(timeline)
                .map_or(0, |t| t.audio.len()),
            tracks
        );
        // (Its sound moved along, it keeps the black, which ends as much later: nothing was taken off.)
        let ten = session.project.settings.frame_rate().tick_of(10).0;
        let _ = session.execute(
            "timeline.moveAudio",
            &json!({ "timeline": id, "track": 0, "clip": 0, "time": ten }),
        )?;
        assert_eq!(kept(&session), (0, vec![60]));
        assert_eq!(frames_long(&mut session, id)?, 100);
        Ok(())
    }

    /// M6.1619: a shorter sound in the place of the one a title with a video is as long as keeps black after it to where
    /// it ended, the audio clip's own, as in Encore CS6 (docs/encore-behavior.md 9.146): the clip taken off, or its track,
    /// the title is as long as its video again; the last video clip taken off, the black keeps the title's length; the
    /// clip moved, its black goes with it, and no other clip goes into it; its out edge let go in the black changes
    /// nothing, and in its sound trims it, the black going. The file it had gives back the project as it was, each step
    /// undone in one. The black after the last video clip (M6.1605, the timeline's) beside it goes its own way. Before
    /// (M6.1605), the black was the timeline's after its video: the title kept its 89 frames with the sound taken off, and
    /// a moved sound left it where it was.
    #[test]
    fn a_shorter_sound_keeps_black_of_its_own() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-sound-black")?;
        let ShorterSound {
            mut session,
            id,
            film,
            tune,
            made,
            shorter,
        } = a_sound_put_in_a_shorter_file(&dir)?;
        let rate = session.project.settings.frame_rate();
        let tick = |frame: i64| rate.tick_of(frame).0;

        // The clip taken off, or its track: as long as the video.
        for (command, params) in [
            (
                "timeline.removeAudioClip",
                json!({ "timeline": id, "track": 1, "clip": 0 }),
            ),
            (
                "timeline.removeAudioTrack",
                json!({ "timeline": id, "track": 1 }),
            ),
        ] {
            let _ = session.execute(command, &params)?;
            assert_eq!(frames_long(&mut session, id)?, 60, "{command}");
            session.undo()?;
            assert_eq!(session.project, shorter, "{command}");
        }
        // The last video clip taken off: the sound's black keeps the title's length.
        let _ = session.execute(
            "timeline.removeVideo",
            &json!({ "timeline": id, "clip": 0 }),
        )?;
        assert_eq!(frames_long(&mut session, id)?, 90);
        assert_eq!(sound_blacks(&session, id).last(), Some(&vec![60]));
        session.undo()?;
        assert_eq!(session.project, shorter);

        // Moved along, it ends as much later, black and all; no clip goes into its black (one put after the track's last
        // goes after it).
        let moved = json!({ "timeline": id, "track": 1, "clip": 0, "time": tick(10) });
        let _ = session.execute("timeline.moveAudio", &moved)?;
        assert_eq!(sound_blacks(&session, id)[1], [60]);
        assert_eq!(frames_long(&mut session, id)?, 100);
        session.undo()?;
        let into = json!({ "timeline": id, "track": 1, "asset": tune, "time": tick(50) });
        assert!(session.execute("timeline.addAudioClip", &into).is_err());
        let after = json!({ "timeline": id, "track": 1, "asset": tune });
        let added = session.execute("timeline.addAudioClip", &after)?;
        assert_eq!(added["start"], json!(90));
        session.undo()?;
        assert_eq!(session.project, shorter);

        // Its out edge: in the black, nothing; in its sound, trimmed and the black gone.
        let out = |frame: i64| json!({ "timeline": id, "track": 1, "clip": 0, "edge": "out", "time": tick(frame) });
        let _ = session.execute("timeline.trimAudio", &out(50))?;
        assert_eq!(session.project, shorter);
        let _ = session.execute("timeline.trimAudio", &out(20))?;
        assert_eq!(sound_blacks(&session, id)[1], [0]);
        assert_eq!(frames_long(&mut session, id)?, 60);
        session.undo()?;
        assert_eq!(session.project, shorter);

        // The file it had: as it was.
        let song = dir.join("song.wav");
        let _ = session.execute("asset.setPath", &json!({ "asset": tune, "path": song }))?;
        assert_eq!(session.project, made);
        session.undo()?;
        assert_eq!(session.project, shorter);
        beside_the_black_after_the_video(
            ShorterSound {
                session,
                id,
                film,
                tune,
                made,
                shorter,
            },
            &dir.join("short.vob"),
        )
    }

    /// [`a_shorter_sound_keeps_black_of_its_own`]'s timeline in `dir`: 60 frames of video (`first.vob`; `short.vob` has
    /// 30) and 3 seconds of sound (`song.wav`, 90 frames as Encore counts them, M6.1661), the sound then put in
    /// `brief.wav`'s second, which keeps 60 frames of black after it. `made` is the project before, `shorter` after,
    /// each a step of undo apart.
    struct ShorterSound {
        session: Session,
        id: u64,
        film: Value,
        tune: Value,
        made: disccraft_project::Project,
        shorter: disccraft_project::Project,
    }

    fn a_sound_put_in_a_shorter_file(dir: &Path) -> Result<ShorterSound, Box<dyn Error>> {
        use serde_json::json;
        let (first, short) = (dir.join("first.vob"), dir.join("short.vob"));
        fs::write(&first, video_with_sound(60, 62)?)?;
        fs::write(&short, video_with_sound(30, 32)?)?;
        // 3 seconds of sound (90 frames as Encore counts them: M6.1661) and 1 (30).
        let (song, brief) = (dir.join("song.wav"), dir.join("brief.wav"));
        fs::write(&song, mono_silence(144_000))?;
        fs::write(&brief, mono_silence(48_000))?;
        let mut session = Session::new();
        let film = session.execute("asset.import", &json!({ "path": first }))?["asset"].clone();
        let tune = session.execute("asset.import", &json!({ "path": song }))?["asset"].clone();
        let made = session.execute("timeline.create", &json!({ "asset": film }))?;
        let id = made["timeline"].as_u64().ok_or("timeline")?;
        let _ = session.execute(
            "timeline.addAudioTrack",
            &json!({ "timeline": id, "asset": tune }),
        )?;
        assert_eq!(frames_long(&mut session, id)?, 90);
        let made = session.project.clone();

        let _ = session.execute("asset.setPath", &json!({ "asset": tune, "path": brief }))?;
        assert_eq!(
            (kept_black(&session, id), sound_blacks(&session, id)),
            (0, vec![vec![0], vec![60]])
        );
        assert_eq!(frames_long(&mut session, id)?, 90);
        let shorter = session.project.clone();
        session.undo()?;
        assert_eq!(session.project, made);
        session.redo()?;
        assert_eq!(session.project, shorter);
        Ok(ShorterSound {
            session,
            id,
            film,
            tune,
            made,
            shorter,
        })
    }

    /// The rest of [`a_shorter_sound_keeps_black_of_its_own`]: beside the black after the last video clip (M6.1605, the
    /// timeline's), a shorter video too, its own sound keeping black after it as well, each goes its own way.
    fn beside_the_black_after_the_video(
        sound: ShorterSound,
        short: &Path,
    ) -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let ShorterSound {
            mut session,
            id,
            film,
            made,
            shorter,
            ..
        } = sound;
        let _ = session.execute("asset.setPath", &json!({ "asset": film, "path": short }))?;
        assert_eq!(
            (kept_black(&session, id), sound_blacks(&session, id)),
            (30, vec![vec![30], vec![60]])
        );
        assert_eq!(frames_long(&mut session, id)?, 90);
        let both = session.project.clone();
        let _ = session.execute(
            "timeline.removeAudioClip",
            &json!({ "timeline": id, "track": 1, "clip": 0 }),
        )?;
        assert_eq!(frames_long(&mut session, id)?, 60);
        session.undo()?;
        let _ = session.execute(
            "timeline.removeVideo",
            &json!({ "timeline": id, "clip": 0 }),
        )?;
        assert_eq!(kept_black(&session, id), 0);
        assert_eq!(frames_long(&mut session, id)?, 90);
        session.undo()?;
        assert_eq!(session.project, both);
        session.undo()?;
        assert_eq!(session.project, shorter);
        session.undo()?;
        assert_eq!(session.project, made);
        Ok(())
    }
}
