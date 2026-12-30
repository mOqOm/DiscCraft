//! M6.1352: edits of several clips of a timeline chosen together, as Encore CS6 makes them (docs/encore-behavior.md
//! 9.94): Clear and Ripple Delete of any of its video, audio and subtitle clips, a drag of them together along their
//! tracks, and a drag of an edge of one of them, which takes that edge of each along. Each is one step of Edit ▸ Undo,
//! named as Encore names it. They are made of the commands that edit one clip, in an order in which each still finds its
//! clip; what DiscCraft already moves, trims or removes with a video clip (its linked sound, M6.379, and on a move the
//! subtitles shown while it plays, M6.820) is left to it.

use std::collections::btree_map::Entry;
use std::collections::{BTreeMap, BTreeSet, VecDeque};

use disccraft_project::{AudioClip, Tick, TimelineId};
use serde_json::{Value, json};

use super::subtitle::{CueTimes, Overlap, set_times, take_cues};
use super::subtitle_pictures::{ONE_BY_ONE, refuse_pictures};
use super::timeline::{
    audio_clip_span, clip_places, clip_spans, is_linked, run_move_audio, run_move_chapter,
    run_move_video, run_remove_audio_clip, run_remove_video, run_trim_audio, run_trim_video,
};
use super::{always_enabled, empty_object};
use crate::params::{req_str, req_u64, req_usize};
use crate::{CommandResult, CommandSpec, Session};

pub(crate) const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "timeline.clearClips",
        label: "Clear Timeline Objects",
        menu: &["Edit"],
        shortcut: None,
        params: r#"{"timeline": id, "clips": [clip] (each {"kind": "video", "clip": number} (0 the first video clip), {"kind": "audio", "track": number, "clip": number} (as timeline.removeAudioClip numbers it) or {"kind": "subtitle", "track": number, "cue": number} (as subtitle.removeCue numbers it on that track), and chapter points chosen with them, {"kind": "chapter", "chapter": number} (0 the first))} → {}. Each clip goes as Edit ▸ Clear takes one: a video clip leaves its place empty (the last one too: the video track is left empty), an audio track whose every clip goes stays, empty; each chapter point goes but the first, which stays (Encore)"#,
        enabled: always_enabled,
        run: run_clear_clips,
        journal: true,
    },
    CommandSpec {
        id: "timeline.rippleDeleteClips",
        label: "Ripple Delete",
        menu: &["Edit"],
        shortcut: None,
        params: r#"{"timeline": id, "clips": [clip] (as timeline.clearClips)} → {}. Each track closes up on its own: the clips after a removed one on its track move up by its length (a video clip as timeline.removeVideo with "ripple" moves the rest, the subtitles of a subtitle clip's track, the clips of an audio clip's track); each chapter point among them goes but the first, and the others stay where they are (Encore)"#,
        enabled: always_enabled,
        run: run_ripple_delete_clips,
        journal: true,
    },
    CommandSpec {
        id: "timeline.moveClips",
        label: "Move Clips",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "clips": [clip] (as timeline.clearClips; the chapter points among them alone are moved too), "by": ticks (later when more than 0, by whole frames)} → {"by": ticks (as far as they all went: they stay together, and stop before the timeline's start and at a clip that is not moved)}. A chapter point among them that a moved video clip does not take along goes as far, to the GOP start at or before it as timeline.moveChapter puts it; the first stays at the start (Encore)"#,
        enabled: always_enabled,
        run: run_move_clips,
        journal: true,
    },
    CommandSpec {
        id: "timeline.trimClips",
        label: "Trim Clips",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"timeline": id, "clips": [clip] (as timeline.clearClips; a chapter point among them is left), "edge": "in" | "out", "by": ticks (later when more than 0, by whole frames)} → {}. That edge of each clip goes that far, or as far as its own trim lets it (a video clip's to a GOP start, as timeline.trimVideo)"#,
        enabled: always_enabled,
        run: run_trim_clips,
        journal: true,
    },
];

/// The most clips one command takes.
const MOST_CLIPS: usize = 100_000;

/// How many times a move is tried again shorter when a clip could not go as far as the others.
const MOVE_TRIES: usize = 8;

/// A clip named in `"clips"`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Pick {
    /// A video clip, by its place among them.
    Video(usize),
    /// An audio clip: its track and its number there.
    Audio(usize, usize),
    /// A subtitle clip: its subtitle track and its number among its file's subtitles.
    Subtitle(usize, usize),
    /// M6.1357: a chapter point chosen with the clips (Encore's Select All and Shift+click choose them too), by its
    /// number (0 the first).
    Chapter(usize),
}

/// The clips of `"clips"`, each once.
fn picks_param(params: &Value) -> Result<Vec<Pick>, String> {
    let list = params
        .get("clips")
        .and_then(Value::as_array)
        .ok_or_else(|| "parameter \"clips\" must be an array of clips".to_string())?;
    if list.is_empty() {
        return Err("parameter \"clips\" names no clip".to_string());
    }
    if list.len() > MOST_CLIPS {
        return Err(format!("at most {MOST_CLIPS} clips are edited together"));
    }
    let mut picks = BTreeSet::new();
    for clip in list {
        let pick = match clip.get("kind").and_then(Value::as_str) {
            Some("video") => Pick::Video(req_usize(clip, "clip")?),
            Some("audio") => Pick::Audio(req_usize(clip, "track")?, req_usize(clip, "clip")?),
            Some("subtitle") => Pick::Subtitle(req_usize(clip, "track")?, req_usize(clip, "cue")?),
            Some("chapter") => Pick::Chapter(req_usize(clip, "chapter")?),
            _ => {
                return Err(
                    "a clip's \"kind\" must be \"video\", \"audio\", \"subtitle\" or \"chapter\""
                        .to_string(),
                );
            }
        };
        let _ = picks.insert(pick);
    }
    Ok(picks.into_iter().collect())
}

/// `"by"`: ticks, as whole frames of the disc's rate (the nearest), later when more than 0.
fn frames_param(session: &Session, params: &Value) -> Result<i64, String> {
    let by = params
        .get("by")
        .and_then(Value::as_i64)
        .ok_or_else(|| "parameter \"by\" must be an integer (ticks)".to_string())?;
    let rate = session.project.settings.frame_rate();
    let frames = rate.frame_at(rate.snap_nearest(Tick(by.saturating_abs())));
    Ok(if by < 0 { -frames } else { frames })
}

/// `frames` (later when more than 0) in ticks.
fn ticks_of(session: &Session, frames: i64) -> i64 {
    let ticks = session
        .project
        .settings
        .frame_rate()
        .tick_of(frames.saturating_abs())
        .0;
    if frames < 0 { -ticks } else { ticks }
}

/// The clips chosen, as they are before the edit.
struct Chosen {
    /// Video clips: place, first frame, frames.
    videos: Vec<(usize, i64, i64)>,
    /// Audio clips that are not linked to a chosen video clip (which takes those with it): track, number, clip.
    sounds: Vec<(usize, usize, AudioClip)>,
    /// Subtitle clips: track, number, where the timeline shows them (start, end).
    cues: Vec<(usize, usize, Tick, Tick)>,
    /// M6.1357: where the chapter points chosen with them are, but the first.
    chapters: Vec<Tick>,
}

/// Finds every clip of `picks` on `timeline` (an error for one that is not there).
fn chosen(session: &mut Session, timeline: TimelineId, picks: &[Pick]) -> Result<Chosen, String> {
    let spans = clip_spans(session, timeline)?;
    let places = clip_places(session, timeline)?;
    let rate = session.project.settings.frame_rate();
    let mut found = Chosen {
        videos: Vec::new(),
        sounds: Vec::new(),
        cues: Vec::new(),
        chapters: Vec::new(),
    };
    for pick in picks {
        if let Pick::Video(clip) = *pick {
            let (_, start, length) = spans
                .get(clip)
                .copied()
                .ok_or_else(|| format!("there is no video clip {clip}"))?;
            found
                .videos
                .push((clip, rate.frame_at(start), rate.frame_at(length)));
        }
    }
    let mut shown: BTreeMap<usize, BTreeMap<usize, (Tick, Tick)>> = BTreeMap::new();
    for pick in picks {
        match *pick {
            Pick::Video(_) => {}
            Pick::Chapter(chapter) => {
                let time = session
                    .project
                    .timeline(timeline)
                    .and_then(|found| found.chapters.get(chapter))
                    .map(|found| found.time)
                    .ok_or_else(|| format!("there is no chapter point {chapter}"))?;
                if chapter > 0 {
                    found.chapters.push(time);
                }
            }
            Pick::Audio(track, number) => {
                let clip = session
                    .project
                    .timeline(timeline)
                    .and_then(|found| found.audio.get(track))
                    .and_then(|found| found.clip(number))
                    .ok_or_else(|| format!("there is no clip {number} on audio track {track}"))?;
                let linked = found.videos.iter().any(|(video, _, _)| {
                    places
                        .get(*video)
                        .is_some_and(|place| is_linked(place, &clip))
                });
                if !linked {
                    found.sounds.push((track, number, clip));
                }
            }
            Pick::Subtitle(track, number) => {
                let cues = match shown.entry(track) {
                    Entry::Occupied(cues) => cues.into_mut(),
                    Entry::Vacant(place) => place.insert(cue_places(session, timeline, track)?),
                };
                let (start, end) = cues.get(&number).copied().ok_or_else(|| {
                    format!("subtitle {number} of subtitle track {track} is not on the timeline")
                })?;
                found.cues.push((track, number, start, end));
            }
        }
    }
    Ok(found)
}

/// The subtitles subtitle track `track` of `timeline` shows: each one's number among its file's and where it is on the
/// timeline, in order.
fn shown_cues(
    session: &Session,
    timeline: TimelineId,
    track: usize,
) -> Result<Vec<(usize, Tick, Tick)>, String> {
    let subtitle = session
        .project
        .timeline(timeline)
        .ok_or_else(|| format!("timeline {} does not exist", timeline.0))?
        .subtitles
        .get(track)
        .ok_or_else(|| format!("subtitle track {track} does not exist"))?;
    let asset = session
        .project
        .assets
        .get(&subtitle.asset)
        .ok_or_else(|| "the subtitle track's file is not in the project".to_string())?;
    // M6.1522: (read as text, they stopped at "expected a start and an end timecode").
    refuse_pictures(asset, ONE_BY_ONE)?;
    let cues =
        disccraft_menu::subtitle_file::track_cues(subtitle, asset, &session.project.settings)
            .map_err(|error| error.to_string())?;
    Ok(cues
        .into_iter()
        .map(|(number, cue)| (number, cue.start, cue.end))
        .collect())
}

/// [`shown_cues`] by their numbers.
fn cue_places(
    session: &Session,
    timeline: TimelineId,
    track: usize,
) -> Result<BTreeMap<usize, (Tick, Tick)>, String> {
    Ok(shown_cues(session, timeline, track)?
        .into_iter()
        .map(|(number, start, end)| (number, (start, end)))
        .collect())
}

/// The parameters that name subtitle track `track` of `timeline` to a subtitle command (its file as it is now: an edit can
/// give the track a copy of its own, M6.1242).
fn cue_params(session: &Session, timeline: TimelineId, track: usize) -> Result<Value, String> {
    let asset = session
        .project
        .timeline(timeline)
        .and_then(|found| found.subtitles.get(track))
        .map(|found| found.asset)
        .ok_or_else(|| format!("subtitle track {track} does not exist"))?;
    Ok(json!({ "asset": asset.0, "timeline": timeline.0, "track": track }))
}

/// The subtitle clips `moves` (each: track, where the timeline shows it, where it is to be) go there, those of a track all
/// at once (M6.1368). Whether they did: not when one is no longer where it was or would run into another.
fn put_cues(
    session: &mut Session,
    timeline: TimelineId,
    moves: Vec<CueStep>,
) -> Result<bool, String> {
    let mut tracks: BTreeMap<usize, Vec<CueStep>> = BTreeMap::new();
    for step in moves {
        tracks.entry(step.0).or_default().push(step);
    }
    for (track, steps) in tracks {
        let mut numbers: BTreeMap<(Tick, Tick), VecDeque<usize>> = BTreeMap::new();
        for (number, start, end) in shown_cues(session, timeline, track)? {
            numbers.entry((start, end)).or_default().push_back(number);
        }
        let times: Option<Vec<CueTimes>> = steps
            .into_iter()
            .map(|(_, was, (start, end))| {
                let number = numbers.get_mut(&was)?.pop_front()?;
                Some((number, Some(start), Some(end)))
            })
            .collect();
        let Some(times) = times else {
            return Ok(false);
        };
        let params = cue_params(session, timeline, track)?;
        if set_times(session, &params, &times, Overlap::Neighbours).is_err() {
            return Ok(false);
        }
    }
    Ok(true)
}

/// The number now of `clip` on audio track `track` of `timeline`.
fn sound_now(
    session: &Session,
    timeline: TimelineId,
    track: usize,
    clip: &AudioClip,
) -> Result<usize, String> {
    session
        .project
        .timeline(timeline)
        .and_then(|found| found.audio.get(track))
        .and_then(|found| found.clips().into_iter().find(|(_, other)| other == clip))
        .map(|(number, _)| number)
        .ok_or_else(|| format!("an audio clip of audio track {track} was not found"))
}

/// The subtitle clips `cues` (each: track, number among its file's subtitles) go, those of a track all at once; with
/// `ripple` the subtitles after each on its track move up ([`take_cues`]). One the timeline no longer shows (an edit of
/// the video before took it out) is left.
fn remove_cues(
    session: &mut Session,
    timeline: TimelineId,
    cues: &[(usize, usize, Tick, Tick)],
    ripple: bool,
) -> Result<(), String> {
    let mut tracks: BTreeMap<usize, BTreeSet<usize>> = BTreeMap::new();
    for (track, number, _, _) in cues {
        let _ = tracks.entry(*track).or_default().insert(*number);
    }
    for (track, mut numbers) in tracks {
        let shown = cue_places(session, timeline, track)?;
        numbers.retain(|number| shown.contains_key(number));
        if numbers.is_empty() {
            continue;
        }
        let params = cue_params(session, timeline, track)?;
        let _ = take_cues(session, &params, &numbers, ripple)?;
    }
    Ok(())
}

/// The video clips `videos` go, the last first (`ripple`: those after each move up, timeline.removeVideo). M6.1357: the
/// timeline's last one too, as in Encore CS6: the video track is then empty.
fn remove_videos(
    session: &mut Session,
    timeline: TimelineId,
    videos: &[(usize, i64, i64)],
    ripple: bool,
) -> Result<(), String> {
    let mut order: Vec<usize> = videos.iter().map(|(clip, _, _)| *clip).collect();
    order.sort_unstable_by(|one, other| other.cmp(one));
    for clip in order {
        let _ = run_remove_video(
            session,
            &json!({ "timeline": timeline.0, "clip": clip, "ripple": ripple }),
        )?;
    }
    Ok(())
}

/// Edit ▸ Clear of several clips (Encore's Clear Timeline Objects).
fn run_clear_clips(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let picks = picks_param(params)?;
    let found = chosen(session, timeline, &picks)?;
    remove_cues(session, timeline, &found.cues, false)?;
    // Each audio track's clips from the last, so that each keeps its number until it goes. M6.1357: a track whose every
    // clip goes stays, empty, as in Encore CS6 (it went too).
    let mut tracks: Vec<usize> = found.sounds.iter().map(|(track, _, _)| *track).collect();
    tracks.sort_unstable();
    tracks.dedup();
    for track in tracks {
        let mut numbers: Vec<usize> = found
            .sounds
            .iter()
            .filter(|(on, _, _)| *on == track)
            .map(|(_, number, _)| *number)
            .collect();
        numbers.sort_unstable_by(|one, other| other.cmp(one));
        for number in numbers {
            let _ = run_remove_audio_clip(
                session,
                &json!({ "timeline": timeline.0, "track": track, "clip": number }),
            )?;
        }
    }
    remove_videos(session, timeline, &found.videos, false)?;
    // M6.1357: the chapter points chosen with them, the first left (a cleared video clip's went with it).
    remove_chapters(session, timeline, &found.chapters)?;
    Ok(empty_object())
}

/// The chapter points of `timeline` at `times` go, but the first (one no longer there is passed over).
fn remove_chapters(
    session: &mut Session,
    timeline: TimelineId,
    times: &[Tick],
) -> Result<(), String> {
    for time in times {
        let chapter = session.project.timeline(timeline).and_then(|found| {
            found
                .chapters
                .iter()
                .position(|chapter| chapter.time == *time)
        });
        if let Some(chapter) = chapter.filter(|chapter| *chapter > 0) {
            session
                .project
                .remove_chapter(timeline, chapter)
                .map_err(|error| error.to_string())?;
        }
    }
    Ok(())
}

/// Edit ▸ Ripple Delete of several clips: each track closes up on its own, as Encore's does. A video clip's own sound (its
/// linked sound, M6.379) stays with its clip rather than closing up its audio track, and the subtitle tracks close up with
/// the video track as well (M6.820), as for one video clip.
fn run_ripple_delete_clips(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let picks = picks_param(params)?;
    let found = chosen(session, timeline, &picks)?;
    // M6.1358: the chapter points chosen with them go first, where they are (Encore CS6: a ripple does not move them first).
    remove_chapters(session, timeline, &found.chapters)?;
    let places = clip_places(session, timeline)?;
    let mut tracks: Vec<usize> = found.sounds.iter().map(|(track, _, _)| *track).collect();
    tracks.sort_unstable();
    tracks.dedup();
    // M6.1357: a track whose every clip goes stays, empty, as in Encore CS6 (it went too).
    for track in tracks {
        let mut sounds: Vec<AudioClip> = found
            .sounds
            .iter()
            .filter(|(on, _, _)| *on == track)
            .map(|(_, _, clip)| *clip)
            .collect();
        // From the last clip: what follows one moves up by its length.
        sounds.sort_by_key(|clip| std::cmp::Reverse(clip.start));
        for clip in sounds {
            let (start, end) = audio_clip_span(session, &clip);
            let number = sound_now(session, timeline, track, &clip)?;
            let _ = run_remove_audio_clip(
                session,
                &json!({ "timeline": timeline.0, "track": track, "clip": number }),
            )?;
            // A clip whose length is not known (its file not read) is only taken off.
            let Some(length) = end.map(|end| end.saturating_sub(start)) else {
                continue;
            };
            let later: Vec<AudioClip> = session
                .project
                .timeline(timeline)
                .and_then(|found| found.audio.get(track))
                .map(|found| {
                    found
                        .clips()
                        .into_iter()
                        .map(|(_, other)| other)
                        .filter(|other| {
                            i64::from(other.start) >= start
                                && !places.iter().any(|place| is_linked(place, other))
                        })
                        .collect()
                })
                .unwrap_or_default();
            for other in later {
                let number = sound_now(session, timeline, track, &other)?;
                let time = ticks_of(
                    session,
                    i64::from(other.start).saturating_sub(length).max(0),
                );
                let _ = run_move_audio(
                    session,
                    &json!({ "timeline": timeline.0, "track": track, "clip": number, "time": time }),
                )?;
            }
        }
    }
    remove_videos(session, timeline, &found.videos, true)?;
    // The subtitle clips last: a video clip's ripple takes its stretch out of the subtitle tracks too (M6.820), and the
    // ones after it move up with it.
    remove_cues(session, timeline, &found.cues, true)?;
    Ok(empty_object())
}

/// The subtitles a move of the chosen video clips takes along (M6.820: what is shown while one plays; the last clip's
/// whatever is after it): track, start. One that is only partly shown then counts as taken along too.
fn carried_cues(
    session: &mut Session,
    timeline: TimelineId,
    found: &Chosen,
) -> BTreeSet<(usize, Tick)> {
    let mut carried = BTreeSet::new();
    if found.videos.is_empty() {
        return carried;
    }
    let Ok(spans) = clip_spans(session, timeline) else {
        return carried;
    };
    let last = spans.len().saturating_sub(1);
    let ranges: Vec<(i64, i64)> = found
        .videos
        .iter()
        .filter_map(|(clip, _, _)| {
            let (_, start, length) = spans.get(*clip)?;
            let end = if *clip == last {
                i64::MAX
            } else {
                start.0.saturating_add(length.0)
            };
            Some((start.0, end))
        })
        .collect();
    let tracks = session
        .project
        .timeline(timeline)
        .map_or(0, |found| found.subtitles.len());
    for track in 0..tracks {
        let Ok(cues) = shown_cues(session, timeline, track) else {
            continue;
        };
        for (_, start, end) in cues {
            if ranges
                .iter()
                .any(|(from, to)| start.0 < *to && end.0 > *from)
            {
                let _ = carried.insert((track, start));
            }
        }
    }
    carried
}

/// Where subtitles of a track start and where they end, each in order.
struct CueEdges {
    starts: Vec<Tick>,
    ends: Vec<Tick>,
}

impl CueEdges {
    /// The edges of the subtitles `cues` (start, end).
    fn of(cues: impl Iterator<Item = (Tick, Tick)>) -> Self {
        let (mut starts, mut ends): (Vec<Tick>, Vec<Tick>) = cues.unzip();
        starts.sort_unstable();
        ends.sort_unstable();
        Self { starts, ends }
    }

    /// Where the first subtitle that starts at `time` or after it does.
    fn start_after(&self, time: Tick) -> Option<Tick> {
        let before = self.starts.partition_point(|start| *start < time);
        self.starts.get(before).copied()
    }

    /// Where the last subtitle that ends at `time` or before it does.
    fn end_before(&self, time: Tick) -> Option<Tick> {
        let before = self.ends.partition_point(|end| *end <= time);
        self.ends.get(before.checked_sub(1)?).copied()
    }
}

/// How far (frames, toward `wanted`) the chosen clips can go before one would start before the timeline does or a moved
/// subtitle clip would run into one that is not moved (subtitle.setCue refuses that rather than stopping there).
fn move_room(
    session: &Session,
    timeline: TimelineId,
    found: &Chosen,
    moved_cues: &[(usize, usize, Tick, Tick)],
    carried: &BTreeSet<(usize, Tick)>,
    wanted: i64,
) -> Result<i64, String> {
    let rate = session.project.settings.frame_rate();
    let mut room = wanted.saturating_abs();
    if wanted < 0 {
        let earliest = found
            .videos
            .iter()
            .map(|(_, start, _)| *start)
            .chain(
                found
                    .sounds
                    .iter()
                    .map(|(_, _, clip)| i64::from(clip.start)),
            )
            .chain(
                moved_cues
                    .iter()
                    .map(|(_, _, start, _)| rate.frame_at(*start)),
            )
            .min();
        // (M6.1358: chapter points alone go as far as the start.)
        if let Some(earliest) = earliest {
            room = room.min(earliest.max(0));
        }
    }
    let mut tracks: BTreeMap<usize, Vec<(Tick, Tick)>> = BTreeMap::new();
    for (track, _, start, end) in moved_cues {
        tracks.entry(*track).or_default().push((*start, *end));
    }
    for (track, moved) in tracks {
        let moving: BTreeSet<Tick> = moved.iter().map(|(start, _)| *start).collect();
        let still = CueEdges::of(
            shown_cues(session, timeline, track)?
                .into_iter()
                .filter(|(_, start, _)| {
                    !moving.contains(start) && !carried.contains(&(track, *start))
                })
                .map(|(_, start, end)| (start, end)),
        );
        for (start, end) in moved {
            let gap = if wanted > 0 {
                still
                    .start_after(end)
                    .map(|from| from.0.saturating_sub(end.0))
            } else {
                still
                    .end_before(start)
                    .map(|to| start.0.saturating_sub(to.0))
            };
            if let Some(gap) = gap {
                room = room.min(rate.frame_at(Tick(gap)).max(0));
            }
        }
    }
    Ok(if wanted < 0 { -room } else { room })
}

/// Where video clip `clip` of `timeline` starts (frames).
fn video_start(session: &mut Session, timeline: TimelineId, clip: usize) -> Result<i64, String> {
    let rate = session.project.settings.frame_rate();
    clip_spans(session, timeline)?
        .get(clip)
        .map(|(_, start, _)| rate.frame_at(*start))
        .ok_or_else(|| format!("there is no video clip {clip}"))
}

/// A subtitle clip that goes with a move: its track, where it is and where it is to go.
type CueStep = (usize, (Tick, Tick), (Tick, Tick));

/// One step of a move: a video clip (its place, where it starts in frames) or a subtitle clip (its track, where it is
/// and where it is to go).
#[derive(Clone, Copy)]
enum Step {
    Video(usize, i64),
    Cue(CueStep),
}

impl Step {
    /// Where the clip starts now (frames), to put the ones ahead first.
    fn at(&self, session: &Session) -> i64 {
        match *self {
            Step::Video(_, target) => target,
            Step::Cue((_, (start, _), _)) => session.project.settings.frame_rate().frame_at(start),
        }
    }
}

/// The chosen audio clips (each: track, clip as it is now, where it is to start) go toward where they are to start,
/// again and again while one still goes further (one may wait for another to make way). Whether one went.
fn move_sounds(
    session: &mut Session,
    timeline: TimelineId,
    sounds: &mut [(usize, AudioClip, i64)],
    by: i64,
) -> Result<bool, String> {
    let rate = session.project.settings.frame_rate();
    let mut any = false;
    for _ in 0..sounds.len().saturating_add(1).min(64) {
        // The ones ahead first.
        if by > 0 {
            sounds.sort_by_key(|sound| std::cmp::Reverse(sound.1.start));
        } else {
            sounds.sort_by_key(|sound| sound.1.start);
        }
        let mut went = false;
        for (track, clip, target) in sounds.iter_mut() {
            if i64::from(clip.start) == *target {
                continue;
            }
            let number = sound_now(session, timeline, *track, clip)?;
            let moved = run_move_audio(
                session,
                &json!({ "timeline": timeline.0, "track": *track, "clip": number, "time": rate.tick_of((*target).max(0)).0 }),
            )?;
            let frame = moved
                .get("frame")
                .and_then(Value::as_u64)
                .and_then(|frame| u32::try_from(frame).ok())
                .ok_or_else(|| "an audio clip's move gave no frame".to_string())?;
            if frame != clip.start {
                went = true;
                clip.start = frame;
            }
        }
        any |= went;
        if !went {
            break;
        }
    }
    Ok(any)
}

/// The chosen video clips (each: place, where it is to start) go toward where they are to start, the ones ahead first,
/// again and again while one still goes further. Whether one went.
fn move_videos(
    session: &mut Session,
    timeline: TimelineId,
    videos: &[(usize, i64)],
) -> Result<bool, String> {
    let rate = session.project.settings.frame_rate();
    let mut any = false;
    for _ in 0..videos.len().saturating_add(1).min(64) {
        let mut went = false;
        for (clip, target) in videos {
            let now = video_start(session, timeline, *clip)?;
            if now == *target {
                continue;
            }
            let _ = run_move_video(
                session,
                &json!({ "timeline": timeline.0, "clip": clip, "time": rate.tick_of((*target).max(0)).0 }),
            )?;
            went |= video_start(session, timeline, *clip)? != now;
        }
        any |= went;
        if !went {
            break;
        }
    }
    Ok(any)
}

/// Moves the chosen clips `by` frames once. The audio clips first; then the video clips and the subtitle clips that no
/// video clip takes along, the ones ahead first (so that a subtitle clip goes before a video clip lands on it, and after one
/// it would land in has gone); then the video and audio clips again while one still goes further (a video clip's linked
/// sound may have waited for an audio clip). Gives how far they all went (toward `by`), or `None` when a subtitle clip did
/// not end up where it was to go.
fn move_once(
    session: &mut Session,
    timeline: TimelineId,
    found: &Chosen,
    moved_cues: &[(usize, usize, Tick, Tick)],
    by: i64,
) -> Result<Option<i64>, String> {
    let ticks = ticks_of(session, by);
    let mut sounds: Vec<(usize, AudioClip, i64)> = found
        .sounds
        .iter()
        .map(|(track, _, clip)| (*track, *clip, i64::from(clip.start).saturating_add(by)))
        .collect();
    let _ = move_sounds(session, timeline, &mut sounds, by)?;
    let mut steps: Vec<Step> = found
        .videos
        .iter()
        .map(|(clip, start, _)| Step::Video(*clip, *start))
        .chain(moved_cues.iter().map(|(track, _, start, end)| {
            Step::Cue((
                *track,
                (*start, *end),
                (
                    Tick(start.0.saturating_add(ticks)),
                    Tick(end.0.saturating_add(ticks)),
                ),
            ))
        }))
        .collect();
    let starts: Vec<i64> = steps.iter().map(|step| step.at(session)).collect();
    let mut order: Vec<(i64, Step)> = starts.into_iter().zip(steps.drain(..)).collect();
    if by > 0 {
        order.sort_by_key(|step| std::cmp::Reverse(step.0));
    } else {
        order.sort_by_key(|step| step.0);
    }
    let rate = session.project.settings.frame_rate();
    // The subtitle clips between two video clips go together.
    let mut cues = Vec::new();
    for (_, step) in order {
        match step {
            Step::Video(clip, start) => {
                if !put_cues(session, timeline, std::mem::take(&mut cues))? {
                    return Ok(None);
                }
                let _ = run_move_video(
                    session,
                    &json!({ "timeline": timeline.0, "clip": clip, "time": rate.tick_of(start.saturating_add(by).max(0)).0 }),
                )?;
            }
            Step::Cue(cue) => cues.push(cue),
        }
    }
    if !put_cues(session, timeline, cues)? {
        return Ok(None);
    }
    let videos: Vec<(usize, i64)> = found
        .videos
        .iter()
        .map(|(clip, start, _)| (*clip, start.saturating_add(by)))
        .collect();
    for _ in 0..videos
        .len()
        .saturating_add(sounds.len())
        .saturating_add(1)
        .min(64)
    {
        let videos_went = move_videos(session, timeline, &videos)?;
        let sounds_went = move_sounds(session, timeline, &mut sounds, by)?;
        if !videos_went && !sounds_went {
            break;
        }
    }
    // How far each went; the subtitle clips where they were to go.
    let mut least = by.saturating_abs();
    for (clip, start, _) in &found.videos {
        let gone = video_start(session, timeline, *clip)?.saturating_sub(*start);
        least = least.min(if by > 0 { gone } else { -gone });
    }
    for (_, clip, target) in &sounds {
        let gone = i64::from(clip.start).saturating_sub(target.saturating_sub(by));
        least = least.min(if by > 0 { gone } else { -gone });
    }
    let mut there: BTreeSet<(usize, Tick, Tick)> = BTreeSet::new();
    for track in moved_cues
        .iter()
        .map(|(track, ..)| *track)
        .collect::<BTreeSet<_>>()
    {
        let shown = shown_cues(session, timeline, track)?;
        there.extend(shown.into_iter().map(|(_, start, end)| (track, start, end)));
    }
    let later = |time: &Tick| Tick(time.0.saturating_add(ticks));
    if !moved_cues
        .iter()
        .all(|(track, _, start, end)| there.contains(&(*track, later(start), later(end))))
    {
        return Ok(None);
    }
    let least = least.max(0);
    Ok(Some(if by < 0 { -least } else { least }))
}

/// Moves the chosen clips together (Encore: several selected clips dragged along their tracks): each as far, by whole
/// frames, as all of them can go.
fn run_move_clips(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let picks = picks_param(params)?;
    let wanted = frames_param(session, params)?;
    let found = chosen(session, timeline, &picks)?;
    // The subtitles a chosen video clip takes along are not moved again.
    let carried = carried_cues(session, timeline, &found);
    let moved_cues: Vec<(usize, usize, Tick, Tick)> = found
        .cues
        .iter()
        .filter(|(track, _, start, _)| !carried.contains(&(*track, *start)))
        .copied()
        .collect();
    let mut by = move_room(session, timeline, &found, &moved_cues, &carried, wanted)?;
    // M6.1358: the chapter points a moved video clip does not take along (Encore CS6 moves them as far).
    let alone = lone_chapters(session, timeline, &found)?;
    let before = session.project.clone();
    for _ in 0..MOVE_TRIES {
        if by == 0 {
            break;
        }
        match move_once(session, timeline, &found, &moved_cues, by)? {
            Some(went) if went == by => {
                move_chapters(session, timeline, &alone, by);
                return Ok(json!({ "by": ticks_of(session, by) }));
            }
            // One stopped short: all go only as far as it did.
            Some(went) => {
                session.project = before.clone();
                by = went;
            }
            // A subtitle clip went astray: they stay.
            None => break,
        }
    }
    session.project = before;
    Ok(json!({ "by": 0 }))
}

/// M6.1358: the chosen chapter points (but the first) that no chosen video clip takes along when it moves (those within a
/// chosen video clip move with it, timeline.moveVideo).
fn lone_chapters(
    session: &mut Session,
    timeline: TimelineId,
    found: &Chosen,
) -> Result<Vec<Tick>, String> {
    let rate = session.project.settings.frame_rate();
    let spans = clip_spans(session, timeline)?;
    Ok(found
        .chapters
        .iter()
        .copied()
        .filter(|time| {
            let frame = rate.frame_at(*time);
            !found.videos.iter().any(|(clip, _, _)| {
                spans.get(*clip).is_some_and(|(_, start, length)| {
                    let start = rate.frame_at(*start);
                    frame >= start && frame < start.saturating_add(rate.frame_at(*length))
                })
            })
        })
        .collect())
}

/// M6.1358: the chapter points of `timeline` at `times` go `by` frames, each as timeline.moveChapter puts it (at the GOP
/// start at or before it). One that cannot go there (past the timeline's end) stays.
fn move_chapters(session: &mut Session, timeline: TimelineId, times: &[Tick], by: i64) {
    let rate = session.project.settings.frame_rate();
    // The ones ahead first, so that none passes over another not moved yet.
    let mut order = times.to_vec();
    if by > 0 {
        order.sort_by_key(|time| std::cmp::Reverse(*time));
    } else {
        order.sort();
    }
    for time in order {
        let Some(chapter) = session.project.timeline(timeline).and_then(|found| {
            found
                .chapters
                .iter()
                .position(|chapter| chapter.time == time)
        }) else {
            continue;
        };
        if chapter == 0 {
            continue;
        }
        let to = rate
            .tick_of(rate.frame_at(time).saturating_add(by).max(0))
            .0;
        let _ = run_move_chapter(
            session,
            &json!({ "timeline": timeline.0, "chapter": chapter, "time": to }),
        );
    }
}

/// Trims the same edge of every chosen clip by as much (Encore: the edge of one of several selected clips dragged): each
/// as far as its own trim lets it.
fn run_trim_clips(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let picks = picks_param(params)?;
    let out = match req_str(params, "edge")?.as_str() {
        "in" => false,
        "out" => true,
        other => {
            return Err(format!(
                "parameter \"edge\" must be \"in\" or \"out\", not \"{other}\""
            ));
        }
    };
    let by = frames_param(session, params)?;
    if by == 0 {
        return Ok(json!({}));
    }
    let found = chosen(session, timeline, &picks)?;
    let ticks = ticks_of(session, by);
    let frame = session.project.settings.frame_rate().tick_of(1).0.max(1);
    // Subtitle clips: kept off the subtitles beside them, a frame long at least.
    let mut tracks: BTreeMap<usize, Vec<(usize, Tick, Tick)>> = BTreeMap::new();
    for (track, number, start, end) in &found.cues {
        tracks
            .entry(*track)
            .or_default()
            .push((*number, *start, *end));
    }
    for (track, cues) in tracks {
        let shown = shown_cues(session, timeline, track)?;
        let edges = CueEdges::of(shown.into_iter().map(|(_, start, end)| (start, end)));
        let times: Vec<CueTimes> = cues
            .into_iter()
            .filter_map(|(number, start, end)| {
                let now = if out { end } else { start };
                let wanted = now.0.saturating_add(ticks);
                let time = Tick(if out {
                    let next = edges.start_after(end).map_or(i64::MAX, |next| next.0);
                    wanted.min(next).max(start.0.saturating_add(frame))
                } else {
                    let previous = edges.end_before(start).map_or(0, |previous| previous.0);
                    wanted.max(previous).min(end.0.saturating_sub(frame))
                });
                let times = if out {
                    (None, Some(time))
                } else {
                    (Some(time), None)
                };
                (time != now).then_some((number, times.0, times.1))
            })
            .collect();
        if !times.is_empty() {
            let params = cue_params(session, timeline, track)?;
            let _ = set_times(session, &params, &times, Overlap::Neighbours)?;
        }
    }
    let edge = if out { "out" } else { "in" };
    for (track, _, clip) in &found.sounds {
        let (start, end) = audio_clip_span(session, clip);
        let Some(now) = (if out { end } else { Some(start) }) else {
            continue;
        };
        let number = sound_now(session, timeline, *track, clip)?;
        let time = ticks_of(session, now.saturating_add(by).max(0));
        let _ = run_trim_audio(
            session,
            &json!({ "timeline": timeline.0, "track": track, "clip": number, "edge": edge, "time": time }),
        )?;
    }
    // M6.1605: the out edge of the last clip is the end of the black kept after it.
    let (last, kept) = session.project.timeline(timeline).map_or((0, 0), |found| {
        (found.more_video.len(), i64::from(found.end_gap))
    });
    for (clip, start, frames) in &found.videos {
        let now = if out {
            let black = if *clip == last { kept } else { 0 };
            start.saturating_add(*frames).saturating_add(black)
        } else {
            *start
        };
        let time = ticks_of(session, now.saturating_add(by).max(0));
        let _ = run_trim_video(
            session,
            &json!({ "timeline": timeline.0, "clip": clip, "edge": edge, "time": time }),
        )?;
    }
    Ok(json!({}))
}

#[cfg(test)]
mod tests {
    use super::*;
    use disccraft_project::{SubtitleSpan, SubtitleTrack};
    use disccraft_test_support::TempDir;
    use std::error::Error;

    /// `seconds` of 16-bit mono silence at 48 kHz.
    fn wav(seconds: u32) -> Vec<u8> {
        let samples = 48_000_u32 * seconds;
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
        wav
    }

    const SECOND: i64 = 254_016_000_000;

    struct Fixture {
        _dir: TempDir,
        session: Session,
        timeline: TimelineId,
    }

    /// Three video clips of 130 frames (at 0, 130 and 260, with a chapter each); on audio track 1 a sound of two seconds
    /// at 0 and at frame 100, on audio track 2 one at 0; a subtitle track: 1–2 s, 2.5–3 s, 3.5–4 s (under the first
    /// clip) and 10–10.5 s (under the last).
    fn fixture(name: &str) -> Result<Fixture, Box<dyn Error>> {
        let dir = TempDir::new(name)?;
        let video = dir.path().join("clip.m2v");
        std::fs::write(&video, super::super::timeline::tests::ten_gops())?;
        let sound = dir.path().join("two.wav");
        std::fs::write(&sound, wav(2))?;
        let srt = dir.path().join("en.srt");
        std::fs::write(
            &srt,
            "1\n00:00:01,000 --> 00:00:02,000\nOne\n\n2\n00:00:02,500 --> 00:00:03,000\nTwo\n\n\
             3\n00:00:03,500 --> 00:00:04,000\nThree\n\n4\n00:00:10,000 --> 00:00:10,500\nFour\n",
        )?;
        let mut session = Session::new();
        let asset = session.project.add_asset(&video)?;
        let timeline = session.project.add_timeline(asset, None)?;
        for _ in 0..2 {
            session.execute(
                "timeline.appendVideo",
                &json!({ "timeline": timeline.0, "asset": asset.0 }),
            )?;
        }
        let sound = session.project.add_asset(&sound)?;
        for _ in 0..2 {
            session.execute(
                "timeline.addAudioTrack",
                &json!({ "timeline": timeline.0, "asset": sound.0 }),
            )?;
        }
        let at = session.project.settings.frame_rate().tick_of(100).0;
        session.execute(
            "timeline.addAudioClip",
            &json!({ "timeline": timeline.0, "track": 0, "asset": sound.0, "time": at }),
        )?;
        let subtitles = session.project.add_asset(&srt)?;
        session
            .project
            .timeline_mut(timeline)
            .ok_or("no timeline")?
            .subtitles
            .push(SubtitleTrack {
                stream: 0,
                asset: subtitles,
                language: String::new(),
                group: 0,
                spans: vec![SubtitleSpan {
                    start: Tick(0),
                    end: None,
                    offset: Tick(0),
                }],
            });
        Ok(Fixture {
            _dir: dir,
            session,
            timeline,
        })
    }

    impl Fixture {
        fn run(&mut self, id: &str, extra: Value) -> CommandResult {
            let mut params = json!({ "timeline": self.timeline.0 });
            if let (Some(map), Value::Object(extra)) = (params.as_object_mut(), extra) {
                map.extend(extra);
            }
            self.session.execute(id, &params)
        }

        fn frames(&self, ticks: i64) -> i64 {
            self.session
                .project
                .settings
                .frame_rate()
                .frame_at(Tick(ticks))
        }

        fn ticks(&self, frames: i64) -> i64 {
            ticks_of(&self.session, frames)
        }

        /// Where each video clip starts and how long it is (frames).
        fn videos(&mut self) -> Result<Vec<(i64, i64)>, String> {
            let rate = self.session.project.settings.frame_rate();
            Ok(clip_spans(&mut self.session, self.timeline)?
                .into_iter()
                .map(|(_, start, length)| (rate.frame_at(start), rate.frame_at(length)))
                .collect())
        }

        /// Each audio track's clips: start and end (frames).
        fn sounds(&self) -> Vec<Vec<(i64, i64)>> {
            let Some(timeline) = self.session.project.timeline(self.timeline) else {
                return Vec::new();
            };
            timeline
                .audio
                .iter()
                .map(|track| {
                    track
                        .clips()
                        .into_iter()
                        .map(|(_, clip)| {
                            let (start, end) = audio_clip_span(&self.session, &clip);
                            (start, end.unwrap_or(-1))
                        })
                        .collect()
                })
                .collect()
        }

        /// Where the subtitle track shows its subtitles (ticks).
        fn cues(&self) -> Result<Vec<(i64, i64)>, String> {
            Ok(shown_cues(&self.session, self.timeline, 0)?
                .into_iter()
                .map(|(_, start, end)| (start.0, end.0))
                .collect())
        }

        fn chapters(&self) -> Vec<i64> {
            self.session
                .project
                .timeline(self.timeline)
                .map(|found| {
                    found
                        .chapters
                        .iter()
                        .map(|chapter| self.frames(chapter.time.0))
                        .collect()
                })
                .unwrap_or_default()
        }

        fn undo(&mut self) -> CommandResult {
            self.session.execute("edit.undo", &json!({}))
        }
    }

    fn video(clip: usize) -> Value {
        json!({ "kind": "video", "clip": clip })
    }

    fn audio(track: usize, clip: usize) -> Value {
        json!({ "kind": "audio", "track": track, "clip": clip })
    }

    fn subtitle(cue: usize) -> Value {
        json!({ "kind": "subtitle", "track": 0, "cue": cue })
    }

    fn chapter(chapter: usize) -> Value {
        json!({ "kind": "chapter", "chapter": chapter })
    }

    /// The subtitles as the fixture has them (ticks).
    fn first_cues() -> Vec<(i64, i64)> {
        vec![
            (SECOND, 2 * SECOND),
            (5 * SECOND / 2, 3 * SECOND),
            (7 * SECOND / 2, 4 * SECOND),
            (10 * SECOND, 21 * SECOND / 2),
        ]
    }

    /// Encore's Clear Timeline Objects: each chosen clip goes and leaves its place empty; one Undo brings all of it back.
    /// M6.1357: an audio track whose every clip goes stays, empty, and the timeline's last video clip goes too.
    #[test]
    fn several_clips_are_cleared_in_one_step() -> Result<(), Box<dyn Error>> {
        let mut f = fixture("engine-clear-clips")?;
        let videos = f.videos()?;
        assert_eq!(videos, [(0, 130), (130, 130), (260, 130)]);
        let sounds = f.sounds();
        let length = sounds
            .first()
            .and_then(|track| track.first())
            .map(|(start, end)| end - start)
            .ok_or("no sound")?;
        assert!((59..=60).contains(&length), "{length}");
        assert_eq!(f.cues()?, first_cues());
        assert_eq!(f.chapters(), [0, 130, 260]);
        let _ = f.run(
            "timeline.clearClips",
            json!({ "clips": [video(1), audio(0, 1), audio(1, 0), subtitle(1), video(1)] }),
        )?;
        assert_eq!(f.videos()?, [(0, 130), (260, 130)]);
        assert_eq!(f.sounds(), [vec![(0, length)], vec![]]);
        let mut cues = first_cues();
        let _ = cues.remove(1);
        assert_eq!(f.cues()?, cues);
        assert_eq!(f.chapters(), [0, 260]);
        // One step back.
        f.undo()?;
        assert_eq!(f.videos()?, videos);
        assert_eq!(f.sounds(), sounds);
        assert_eq!(f.cues()?, first_cues());
        assert_eq!(f.chapters(), [0, 130, 260]);
        // M6.1357: every video clip, as in Encore CS6: the video track is left empty, with the first chapter.
        let _ = f.run(
            "timeline.clearClips",
            json!({ "clips": [video(0), video(1), video(2)] }),
        )?;
        assert!(f.videos()?.is_empty());
        assert_eq!(f.chapters(), [0]);
        f.undo()?;
        // M6.1357: chapter points chosen with them go too, but the first (Encore's Select All and Clear).
        let _ = f.run(
            "timeline.clearClips",
            json!({ "clips": [chapter(2), video(0), chapter(0)] }),
        )?;
        assert_eq!(f.videos()?, [(130, 130), (260, 130)]);
        assert_eq!(f.chapters(), [0, 130]);
        f.undo()?;
        assert_eq!(f.chapters(), [0, 130, 260]);
        // A clip that is not there, an empty list, a kind that is not one: refused, and nothing changes.
        for wrong in [
            json!({ "clips": [video(0), video(3)] }),
            json!({ "clips": [audio(2, 0)] }),
            json!({ "clips": [audio(0, 2)] }),
            json!({ "clips": [subtitle(4)] }),
            json!({ "clips": [] }),
            json!({ "clips": [{ "kind": "marker", "clip": 0 }] }),
            json!({ "clips": [video(0), chapter(3)] }),
            json!({}),
        ] {
            assert!(
                f.run("timeline.clearClips", wrong.clone()).is_err(),
                "{wrong}"
            );
        }
        assert_eq!(f.videos()?, videos);
        assert_eq!(f.sounds(), sounds);
        assert_eq!(f.cues()?, first_cues());
        assert_eq!(f.chapters(), [0, 130, 260]);
        Ok(())
    }

    /// Encore's Ripple Delete of several clips: each track closes up on its own, in one step.
    #[test]
    fn several_clips_are_ripple_deleted_in_one_step() -> Result<(), Box<dyn Error>> {
        let mut f = fixture("engine-ripple-clips")?;
        let videos = f.videos()?;
        let sounds = f.sounds();
        let length = sounds
            .first()
            .and_then(|track| track.first())
            .map(|(start, end)| end - start)
            .ok_or("no sound")?;
        let _ = f.run(
            "timeline.rippleDeleteClips",
            json!({ "clips": [video(1), audio(0, 0), subtitle(0)] }),
        )?;
        // The video clip after it moves up, and its chapter.
        assert_eq!(f.videos()?, [(0, 130), (130, 130)]);
        assert_eq!(f.chapters(), [0, 130]);
        // On audio track 1 the clip after the first moves up by its length; track 2 stays.
        assert_eq!(f.sounds(), [vec![(100 - length, 100)], vec![(0, length)]]);
        // The subtitles after the one that went move up by its length; the one under the last clip also moves up with
        // it (M6.820).
        let shift = f.ticks(260) - f.ticks(130);
        assert_eq!(
            f.cues()?,
            [
                (3 * SECOND / 2, 2 * SECOND),
                (5 * SECOND / 2, 3 * SECOND),
                (9 * SECOND - shift, 19 * SECOND / 2 - shift),
            ]
        );
        f.undo()?;
        assert_eq!(f.videos()?, videos);
        assert_eq!(f.sounds(), sounds);
        assert_eq!(f.cues()?, first_cues());
        assert_eq!(f.chapters(), [0, 130, 260]);
        // M6.1357: every clip of an audio track: the track stays, empty, as in Encore CS6.
        f.run(
            "timeline.rippleDeleteClips",
            json!({ "clips": [audio(0, 0), audio(0, 1)] }),
        )?;
        assert_eq!(f.sounds(), [vec![], vec![(0, length)]]);
        Ok(())
    }

    /// Encore's drag of several clips: they all move by as much, and stop together where one of them stops; a subtitle
    /// that a video clip takes along (M6.820) moves once.
    #[test]
    fn several_clips_move_together() -> Result<(), Box<dyn Error>> {
        let mut f = fixture("engine-move-clips")?;
        let sounds = f.sounds();
        let length = sounds
            .first()
            .and_then(|track| track.first())
            .map(|(start, end)| end - start)
            .ok_or("no sound")?;
        let clips = json!([video(2), audio(0, 1), subtitle(0), subtitle(3)]);
        let moved = f.run(
            "timeline.moveClips",
            json!({ "clips": clips.clone(), "by": f.ticks(10) }),
        )?;
        assert_eq!(moved.get("by"), Some(&json!(f.ticks(10))));
        assert_eq!(f.videos()?, [(0, 130), (130, 130), (270, 130)]);
        assert_eq!(
            f.sounds(),
            [vec![(0, length), (110, 110 + length)], vec![(0, length)]]
        );
        let ten = f.ticks(10);
        let mut cues = first_cues();
        for at in [0, 3] {
            if let Some(cue) = cues.get_mut(at) {
                *cue = (cue.0 + ten, cue.1 + ten);
            }
        }
        assert_eq!(f.cues()?, cues);
        assert_eq!(f.chapters(), [0, 130, 270]);
        // Far later: the first subtitle stops at the next, half a second after it, and the others with it.
        let moved = f.run(
            "timeline.moveClips",
            json!({ "clips": clips.clone(), "by": f.ticks(1000) }),
        )?;
        assert_eq!(moved.get("by"), Some(&json!(f.ticks(4))));
        assert_eq!(f.videos()?, [(0, 130), (130, 130), (274, 130)]);
        // Far earlier: the video clip stops at the one before it, and the others with it.
        let moved = f.run(
            "timeline.moveClips",
            json!({ "clips": clips.clone(), "by": -f.ticks(1000) }),
        )?;
        assert_eq!(moved.get("by"), Some(&json!(-f.ticks(14))));
        assert_eq!(f.videos()?, [(0, 130), (130, 130), (260, 130)]);
        assert_eq!(f.sounds(), sounds);
        assert_eq!(f.cues()?, first_cues());
        // Where one cannot go at all, none goes.
        let moved = f.run(
            "timeline.moveClips",
            json!({ "clips": [video(1), audio(0, 0)], "by": f.ticks(5) }),
        )?;
        assert_eq!(moved.get("by"), Some(&json!(0)));
        assert_eq!(f.videos()?, [(0, 130), (130, 130), (260, 130)]);
        assert_eq!(f.sounds(), sounds);
        // Each move is one step (the one that moved nothing is none).
        f.undo()?;
        assert_eq!(f.videos()?, [(0, 130), (130, 130), (274, 130)]);
        f.undo()?;
        assert_eq!(f.videos()?, [(0, 130), (130, 130), (270, 130)]);
        f.undo()?;
        assert_eq!(f.cues()?, first_cues());
        assert_eq!(f.sounds(), sounds);
        Ok(())
    }

    /// M6.1358: chapter points chosen with the clips, as in Encore CS6: a drag moves those no moved video clip takes along
    /// as far, each to the GOP start at or before where it lands (the GOPs are 13 frames), the first staying at the start;
    /// chapter points alone move so too; Ripple Delete takes them away but the first, and the others stay where they are.
    /// Each is one step.
    #[test]
    fn chapter_points_go_with_the_clips_chosen_with_them() -> Result<(), Box<dyn Error>> {
        let mut f = fixture("engine-chapter-picks")?;
        let sounds = f.sounds();
        let length = sounds
            .first()
            .and_then(|track| track.first())
            .map(|(start, end)| end - start)
            .ok_or("no sound")?;
        // An audio clip and the second chapter point: both 13 frames later.
        let moved = f.run(
            "timeline.moveClips",
            json!({ "clips": [audio(0, 1), chapter(1), chapter(0)], "by": f.ticks(13) }),
        )?;
        assert_eq!(moved.get("by"), Some(&json!(f.ticks(13))));
        assert_eq!(
            f.sounds(),
            [vec![(0, length), (113, 113 + length)], vec![(0, length)]]
        );
        assert_eq!(f.chapters(), [0, 143, 260]);
        f.undo()?;
        assert_eq!(f.chapters(), [0, 130, 260]);
        assert_eq!(f.sounds(), sounds);
        // Chapter points alone, 20 frames earlier: each to the GOP start at or before where it lands.
        let moved = f.run(
            "timeline.moveClips",
            json!({ "clips": [chapter(1), chapter(2)], "by": -f.ticks(20) }),
        )?;
        assert_eq!(moved.get("by"), Some(&json!(-f.ticks(20))));
        assert_eq!(f.chapters(), [0, 104, 234]);
        f.undo()?;
        // A video clip's chapter point goes with it once, not again.
        let _ = f.run(
            "timeline.moveClips",
            json!({ "clips": [video(2), chapter(2)], "by": f.ticks(10) }),
        )?;
        assert_eq!(f.chapters(), [0, 130, 270]);
        f.undo()?;
        // Ripple Delete: the chosen chapter point goes (the first stays), the clips after the sound close up, the third
        // chapter point stays where it is.
        let _ = f.run(
            "timeline.rippleDeleteClips",
            json!({ "clips": [audio(0, 0), chapter(1), chapter(0)] }),
        )?;
        assert_eq!(f.chapters(), [0, 260]);
        assert_eq!(f.sounds(), [vec![(100 - length, 100)], vec![(0, length)]]);
        f.undo()?;
        assert_eq!(f.chapters(), [0, 130, 260]);
        assert_eq!(f.sounds(), sounds);
        Ok(())
    }

    /// A session with a timeline of 130 frames and a subtitle track that shows `cues` (start and end, frames) in the
    /// stretches `spans` of its file.
    fn with_subtitles(
        name: &str,
        cues: &[(i64, i64)],
        spans: Vec<SubtitleSpan>,
    ) -> Result<Fixture, Box<dyn Error>> {
        let mut f = fixture(name)?;
        let rate = f.session.project.settings.frame_rate();
        let track = f
            .session
            .project
            .timeline_mut(f.timeline)
            .and_then(|found| found.subtitles.first_mut())
            .ok_or("no subtitle track")?;
        track.spans = spans;
        let asset = track.asset;
        let asset = f.session.project.assets.get_mut(&asset).ok_or("no file")?;
        asset.cues = Some(
            cues.iter()
                .map(|(start, end)| disccraft_project::SubtitleCue {
                    start: rate.tick_of(*start),
                    end: rate.tick_of(*end),
                    text: format!("{start}"),
                    look: disccraft_project::CueLook::default(),
                    image: None,
                })
                .collect(),
        );
        Ok(f)
    }

    /// M6.1368: thousands of subtitle clips chosen together are moved, trimmed and taken away as fast as a few (each was
    /// looked for in the whole track: the square of their number). Every other one of 20,000, the most a track holds.
    #[test]
    fn thousands_of_subtitle_clips_are_edited_at_once() -> Result<(), Box<dyn Error>> {
        const MOST: usize = disccraft_project::MAX_SUBTITLE_CUES;
        let cues: Vec<(i64, i64)> = (0..i64::try_from(MOST)?)
            .map(|at| (at * 20 + 10, at * 20 + 20))
            .collect();
        let mut f = with_subtitles("engine-many-cues", &cues, Vec::new())?;
        let chosen: Vec<Value> = (0..MOST).step_by(2).map(subtitle).collect();
        let effort = disccraft_test_support::Effort::start();
        let by = f.ticks(5);
        let moved = f.run("timeline.moveClips", json!({ "clips": chosen, "by": by }))?;
        assert_eq!(moved.get("by"), Some(&json!(by)));
        f.run(
            "timeline.trimClips",
            json!({ "clips": chosen, "edge": "out", "by": f.ticks(100) }),
        )?;
        let frames = |f: &Fixture| -> Result<Vec<(i64, i64)>, String> {
            let ticks = f.cues()?;
            Ok(ticks
                .into_iter()
                .map(|(start, end)| (f.frames(start), f.frames(end)))
                .collect())
        };
        // Each chosen one five frames later, and up to the next (the last but one: that one was not chosen).
        let expected: Vec<(i64, i64)> = cues
            .iter()
            .enumerate()
            .map(|(at, (start, end))| {
                if at % 2 == 0 {
                    (start + 5, end + 10)
                } else {
                    (*start, *end)
                }
            })
            .collect();
        assert_eq!(frames(&f)?, expected);
        f.run("timeline.rippleDeleteClips", json!({ "clips": chosen }))?;
        // Each of those left moves up by the 15 frames of each one before it.
        let left: Vec<(i64, i64)> = cues
            .iter()
            .skip(1)
            .step_by(2)
            .zip(1_i64..)
            .map(|((start, end), gone)| (start - gone * 15, end - gone * 15))
            .collect();
        assert_eq!(frames(&f)?, left);
        f.undo()?;
        f.run("timeline.clearClips", json!({ "clips": chosen }))?;
        assert_eq!(f.cues()?.len(), MOST / 2);
        // (One at a time they took a minute and more in this build.)
        effort.assert_within(std::time::Duration::from_secs(20), "editing them");
        Ok(())
    }

    /// M6.1368: subtitle clips edited together end up where the same edits of one after another put them (as they were
    /// made before), on a track that shows its whole file and on one that shows parts of it.
    #[test]
    fn subtitle_clips_edited_together_go_as_one_by_one() -> Result<(), Box<dyn Error>> {
        let mut seed = 0x9E37_79B9_7F4A_7C15_u64;
        let mut next = |below: u64| {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed % below.max(1)
        };
        let mut moved_any = 0;
        for round in 0..60_u32 {
            let mut at = 0_i64;
            let cues: Vec<(i64, i64)> = (0..4 + next(8))
                .map(|_| {
                    let start = at + i64::try_from(next(12)).unwrap_or(0);
                    at = start + 1 + i64::try_from(next(15)).unwrap_or(0);
                    (start, at)
                })
                .collect();
            let rate = Session::new().project.settings.frame_rate();
            let spans = if round % 2 == 0 {
                Vec::new()
            } else {
                // Its head left out, and a stretch in the middle further along.
                let cut = rate.tick_of(at / 2);
                vec![
                    SubtitleSpan {
                        start: rate.tick_of(6),
                        end: Some(cut),
                        offset: Tick(-rate.tick_of(6).0),
                    },
                    SubtitleSpan {
                        start: cut,
                        end: None,
                        offset: rate.tick_of(9),
                    },
                ]
            };
            let mut f = with_subtitles("engine-cues-together", &cues, spans)?;
            let shown = shown_cues(&f.session, f.timeline, 0)?;
            let chosen: Vec<(usize, Tick, Tick)> =
                shown.iter().copied().filter(|_| next(3) > 0).collect();
            if chosen.is_empty() {
                continue;
            }
            let clips: Vec<Value> = chosen
                .iter()
                .map(|(number, ..)| subtitle(*number))
                .collect();
            let wanted = i64::try_from(next(30)).unwrap_or(0) - 15;
            let result = f.run(
                "timeline.moveClips",
                json!({ "clips": clips, "by": f.ticks(wanted) }),
            )?;
            let by = result
                .get("by")
                .and_then(Value::as_i64)
                .ok_or("no \"by\"")?;
            assert!(by.abs() <= f.ticks(wanted).abs());
            moved_any += i32::from(by != 0);
            let mut expected: Vec<(i64, i64)> = shown
                .iter()
                .map(|cue| {
                    let by = if chosen.contains(cue) { by } else { 0 };
                    (cue.1.0 + by, cue.2.0 + by)
                })
                .collect();
            assert_eq!(f.cues()?, expected, "round {round}");
            // Nothing runs into another, and one frame further something would (or start before the timeline).
            let free = |cues: &[(i64, i64)]| {
                cues.first().is_none_or(|first| first.0 >= 0)
                    && cues.windows(2).all(|pair| match pair {
                        [one, next] => one.1 <= next.0,
                        _ => true,
                    })
            };
            assert!(free(&expected), "round {round}: {expected:?}");
            if by != f.ticks(wanted) {
                let further = f.ticks(1) * wanted.signum();
                let beyond: Vec<(i64, i64)> = expected
                    .iter()
                    .zip(&shown)
                    .map(|(cue, was)| {
                        let by = if chosen.contains(was) { further } else { 0 };
                        (cue.0 + by, cue.1 + by)
                    })
                    .collect();
                assert!(!free(&beyond), "round {round}: {beyond:?}");
            }
            // Taken away together, the ones after each move up by its length.
            let now = shown_cues(&f.session, f.timeline, 0)?;
            let gone: Vec<Value> = now
                .iter()
                .zip(&shown)
                .filter(|(_, was)| chosen.contains(was))
                .map(|((number, ..), _)| subtitle(*number))
                .collect();
            f.run("timeline.rippleDeleteClips", json!({ "clips": gone }))?;
            let mut up = 0;
            let mut left = Vec::new();
            for (cue, was) in expected.drain(..).zip(&shown) {
                if chosen.contains(was) {
                    up += cue.1 - cue.0;
                } else {
                    left.push((cue.0 - up, cue.1 - up));
                }
            }
            assert_eq!(f.cues()?, left, "round {round}");
        }
        assert!(moved_any > 20, "{moved_any}");
        Ok(())
    }

    /// Encore's drag of an edge of one of several clips: that edge of each goes as far, as its own trim lets it.
    #[test]
    fn several_clips_are_trimmed_together() -> Result<(), Box<dyn Error>> {
        let mut f = fixture("engine-trim-clips")?;
        let sounds = f.sounds();
        let length = sounds
            .first()
            .and_then(|track| track.first())
            .map(|(start, end)| end - start)
            .ok_or("no sound")?;
        let clips = json!([video(2), audio(0, 1), subtitle(0)]);
        f.run(
            "timeline.trimClips",
            json!({ "clips": clips.clone(), "edge": "out", "by": -f.ticks(26) }),
        )?;
        assert_eq!(f.videos()?, [(0, 130), (130, 130), (260, 104)]);
        assert_eq!(
            f.sounds(),
            [
                vec![(0, length), (100, 100 + length - 26)],
                vec![(0, length)]
            ]
        );
        let mut cues = first_cues();
        if let Some(cue) = cues.first_mut() {
            cue.1 -= f.ticks(26);
        }
        assert_eq!(f.cues()?, cues);
        f.run(
            "timeline.trimClips",
            json!({ "clips": clips.clone(), "edge": "in", "by": f.ticks(13) }),
        )?;
        assert_eq!(f.videos()?, [(0, 130), (130, 130), (273, 91)]);
        assert_eq!(
            f.sounds(),
            [
                vec![(0, length), (113, 100 + length - 26)],
                vec![(0, length)]
            ]
        );
        // The subtitle, a few frames long now, keeps one.
        if let Some(cue) = cues.first_mut() {
            cue.0 = cue.1 - f.ticks(1);
        }
        assert_eq!(f.cues()?, cues);
        assert!(
            f.run(
                "timeline.trimClips",
                json!({ "clips": clips.clone(), "edge": "middle", "by": 1 }),
            )
            .is_err()
        );
        f.undo()?;
        f.undo()?;
        assert_eq!(f.videos()?, [(0, 130), (130, 130), (260, 130)]);
        assert_eq!(f.sounds(), sounds);
        assert_eq!(f.cues()?, first_cues());
        Ok(())
    }
}
