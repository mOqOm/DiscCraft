//! Subtitles: the cues of a subtitle asset (for the timeline and the monitor), SRT export, and Encore's subtitle
//! editing in the Monitor (add a subtitle at the current time, trim its in / out point, change its text).
//!
//! A subtitle asset's cues come from its file until the first edit; the edit copies them into the project (the
//! file is left as it is) and from then on the project's cues are the asset's (`Asset::cues`). M6.1242: an edit on a
//! timeline's track whose file another track shows too first gives the track a copy of its own (`own_subtitles`), as
//! Encore's subtitle tracks are each their own.

use std::path::Path;

use crate::params::{opt_bool, opt_str, opt_value, req_str, req_u64, req_usize};
use crate::{CommandResult, CommandSpec, Session};
use disccraft_menu::subtitle::guess_image_colors;
use disccraft_menu::subtitle_file::{
    ImageScriptCue, read_image_script, read_subtitles, track_cues, write_srt, write_text_script,
};
use disccraft_project::{
    Asset, AssetId, AssetKind, CueImage, DiscSettings, ImageCueColors, MAX_SUBTITLE_CUES,
    SubtitleCue, SubtitleTrack, Tick, TimelineId,
};
use serde_json::{Value, json};

use super::always_enabled;

/// Ticks per second (`filmcraft-time`).
const TICKS_PER_SECOND: f64 = 254_016_000_000.0;

/// Subtitle commands.
pub(crate) const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "subtitle.cues",
        label: "List Subtitles",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"asset": id, "timeline"?: id, "track"?: index (the times on that timeline, whose clips may have been trimmed or moved; left out: the file's own)}"#,
        enabled: always_enabled,
        run: run_cues,
        journal: false,
    },
    CommandSpec {
        id: "subtitle.addCue",
        label: "Add Subtitle",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"asset": id, "start": ticks, "end"?: ticks, "text"?: string, "group"?: 1-3, "stroke"?: "none" | "thin" | "medium" | "thick" | "extraThick", "align"?: 0-100, "justify"?: "left" | "center" | "right", "image"?: {"path", "area", "colors"} (a picture subtitle's, as subtitle.cues lists it), "timeline"?: id, "track"?: index (the times are those on that timeline; left out: the file's own; a track whose file another track shows too gets a copy of its own first, the answer's "asset")}"#,
        enabled: always_enabled,
        run: run_add_cue,
        journal: true,
    },
    CommandSpec {
        id: "subtitle.setCue",
        label: "Change Subtitle",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"asset": id, "cue": index, "start"?: ticks, "end"?: ticks, "text"?: string, "group"?: 1-3 | null, "stroke"?: "none" | "thin" | "medium" | "thick" | "extraThick" | null, "align"?: 0-100 | null, "justify"?: "left" | "center" | "right" | null, "timeline"?: id, "track"?: index (the times are those on that timeline; left out: the file's own; a track whose file another track shows too gets a copy of its own first, the answer's "asset")}"#,
        enabled: always_enabled,
        run: run_set_cue,
        journal: true,
    },
    CommandSpec {
        id: "subtitle.removeCue",
        label: "Delete Subtitle",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"asset": id, "cue": index, "ripple"?: bool (Ripple Delete: the subtitles the track shows after it move up by its length on the timeline; needs "timeline" and "track"), "timeline"?: id, "track"?: index (a track whose file another track shows too gets a copy of its own first, the answer's "asset"; left out: the file's subtitles on every track)}"#,
        enabled: always_enabled,
        run: run_remove_cue,
        journal: true,
    },
    CommandSpec {
        id: "subtitle.readImageScript",
        label: "Read Image Script",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"path": string, "fab"?: bool (a FAB image script), "folder"?: string (a FAB script's pictures; default: the script's folder)}"#,
        enabled: always_enabled,
        run: run_read_image_script,
        journal: false,
    },
    CommandSpec {
        id: "subtitle.importImageScript",
        label: "Import Subtitles (Image Script)",
        menu: &["Timeline"],
        shortcut: None,
        params: r##"{"path": string, "fab"?: bool, "folder"?: string, "background"?: "#rrggbb", "fill"?: "#rrggbb", "outline"?: "#rrggbb" (default: guessed from the first picture), "offset"?: ticks (Relative: added to every timecode), "skip"?: bool (Encore's Skip All: a subtitle whose picture is not found, or that starts before the one before it ends, is left out; without it the script is refused)}"##,
        enabled: always_enabled,
        run: run_import_image_script,
        journal: true,
    },
    CommandSpec {
        id: "subtitle.exportSrt",
        label: "Export Subtitles",
        menu: &["Timeline"],
        shortcut: None,
        params: r#"{"asset": id, "path": string (.txt: Encore's text script, otherwise SRT), "timeline"?: id, "track"?: index (the subtitles as that timeline shows them; left out: as the file has them)}"#,
        enabled: always_enabled,
        run: run_export,
        journal: false,
    },
];

/// A subtitle added without an end lasts this long (or up to the next subtitle).
const DEFAULT_CUE_TICKS: i64 = 2 * 254_016_000_000;

/// The longest text one subtitle holds (characters).
const MAX_CUE_TEXT: usize = 2_000;

/// The longest path of a picture subtitle's picture (bytes).
const MAX_IMAGE_PATH: usize = 4_096;

/// A subtitle asset.
fn subtitle_asset<'a>(session: &'a Session, params: &Value) -> Result<&'a Asset, String> {
    let id = req_u64(params, "asset")?;
    let asset = session
        .project
        .assets
        .get(&AssetId(id))
        .ok_or_else(|| format!("unknown asset: {id}"))?;
    if asset.kind != AssetKind::Subtitle {
        return Err("not a subtitle asset".to_string());
    }
    Ok(asset)
}

/// M6.820: the track whose timeline the command's times are on (`"timeline"` and `"track"`); without them one that
/// shows the whole file at its own times.
fn track_param(session: &Session, params: &Value) -> Result<SubtitleTrack, String> {
    let asset = subtitle_asset(session, params)?.id;
    if opt_value(params, "timeline").is_none() {
        return Ok(SubtitleTrack {
            stream: 0,
            asset,
            language: String::new(),
            group: 0,
            spans: Vec::new(),
        });
    }
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let track = req_usize(params, "track")?;
    session
        .project
        .timeline(timeline)
        .ok_or_else(|| format!("timeline {} does not exist", timeline.0))?
        .subtitles
        .get(track)
        .filter(|found| found.asset == asset)
        .cloned()
        .ok_or_else(|| format!("asset {} is not on subtitle track {track}", asset.0))
}

/// Takes the times a track's timeline shows its subtitles at as the subtitles' own (their track then shows the whole
/// of them), for a subtitle that is put where the timeline shows no part of the file: in an empty stretch of the video
/// track. What was cut out of the timeline goes for good. Gives where each subtitle is now (`None`: gone). Refused for
/// a file another track shows too (M6.1242: the edits give such a track a copy of its own first, `own_subtitles`).
fn settle_times(session: &mut Session, params: &Value) -> Result<Vec<Option<usize>>, String> {
    let shown = track_param(session, params)?;
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let track = req_usize(params, "track")?;
    let uses = session
        .project
        .timelines
        .values()
        .flat_map(|timeline| &timeline.subtitles)
        .filter(|other| other.asset == shown.asset)
        .count();
    if uses > 1 {
        return Err(
            "the subtitles are on another track too, so one cannot go where this timeline shows no video"
                .to_string(),
        );
    }
    let cues = editable_cues(session, params)?;
    let mut places = Vec::with_capacity(cues.len());
    let mut kept = 0usize;
    cues.retain_mut(|cue| {
        let times = shown.on_timeline(cue.start, cue.end);
        places.push(times.map(|_| kept));
        if let Some((start, end)) = times {
            (cue.start, cue.end) = (start, end);
            kept += 1;
        }
        times.is_some()
    });
    if let Some(found) = session
        .project
        .timeline_mut(timeline)
        .and_then(|timeline| timeline.subtitles.get_mut(track))
    {
        found.spans.clear();
    }
    Ok(places)
}

/// An optional time parameter (ticks).
fn opt_ticks(params: &Value, name: &str) -> Result<Option<Tick>, String> {
    opt_value(params, name)
        .map(|value| {
            value
                .as_i64()
                .map(Tick)
                .ok_or_else(|| format!("parameter \"{name}\" must be an integer"))
        })
        .transpose()
}

/// An optional subtitle text parameter (at most [`MAX_CUE_TEXT`] characters; `\r\n` becomes `\n`).
fn opt_text(params: &Value) -> Result<Option<String>, String> {
    let Some(text) = opt_str(params, "text")? else {
        return Ok(None);
    };
    if text.chars().count() > MAX_CUE_TEXT {
        return Err(format!(
            "a subtitle holds at most {MAX_CUE_TEXT} characters"
        ));
    }
    Ok(Some(text.replace("\r\n", "\n")))
}

/// The subtitles of `asset`'s file, as the project keeps them.
fn file_cues(asset: &Asset, settings: &DiscSettings) -> Result<Vec<SubtitleCue>, String> {
    Ok(read_subtitles(Path::new(&asset.path), settings)
        .map_err(|error| error.to_string())?
        .into_iter()
        .map(|cue| SubtitleCue {
            start: cue.start,
            end: cue.end,
            text: cue.text,
            look: cue.look,
            image: cue.image,
        })
        .collect())
}

/// M6.1242: Encore's subtitle tracks are each their own, so an edit on one never changes another. When the track
/// `params` names (`"timeline"` and `"track"`) shows a subtitle file that another track shows too, it is given a
/// copy of its own first ([`disccraft_project::Project::own_subtitle_asset`]: the subtitles as they are now, edited
/// or the file's; the file stays as it is), and the edit goes to the copy: gives `params` naming the copy as
/// `"asset"`. Without a track, or for a file no other track shows, `params` as they are. In the same command, so
/// one undo takes back both, and a refused edit leaves no copy.
fn own_subtitles(session: &mut Session, params: &Value) -> Result<Value, String> {
    if opt_value(params, "timeline").is_none() {
        return Ok(params.clone());
    }
    let shown = track_param(session, params)?.asset;
    let uses = session
        .project
        .timelines
        .values()
        .flat_map(|timeline| &timeline.subtitles)
        .filter(|other| other.asset == shown)
        .count();
    if uses < 2 {
        return Ok(params.clone());
    }
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let track = req_usize(params, "track")?;
    let asset = subtitle_asset(session, params)?;
    let cues = match &asset.cues {
        Some(cues) => cues.clone(),
        None => file_cues(asset, &session.project.settings)?,
    };
    let copy = session
        .project
        .own_subtitle_asset((timeline, track), cues)
        .map_err(|error| error.to_string())?;
    let mut params = params.clone();
    if let Some(map) = params.as_object_mut() {
        let _ = map.insert("asset".to_string(), json!(copy.0));
    }
    Ok(params)
}

/// The asset's cues to edit: the project's, or (on the first edit) its file's copied into the project.
fn editable_cues<'a>(
    session: &'a mut Session,
    params: &Value,
) -> Result<&'a mut Vec<SubtitleCue>, String> {
    let asset = subtitle_asset(session, params)?;
    let id = asset.id;
    let copied = match &asset.cues {
        Some(_) => None,
        None => Some(file_cues(asset, &session.project.settings)?),
    };
    let asset = session
        .project
        .assets
        .get_mut(&id)
        .ok_or_else(|| format!("unknown asset: {}", id.0))?;
    Ok(asset.cues.get_or_insert_with(|| copied.unwrap_or_default()))
}

/// Adds a subtitle at `start` (Encore's Add Subtitle at the current time): it lasts until `end`, else two seconds
/// or up to the next subtitle. Refused where a subtitle is already shown or when it would run into the next one.
/// `{"cue": index, "start": ticks, "end": ticks}` (the times as given: on the timeline when one is).
fn run_add_cue(session: &mut Session, params: &Value) -> CommandResult {
    let start = opt_ticks(params, "start")?.ok_or("parameter \"start\" is required")?;
    let end = opt_ticks(params, "end")?;
    let text = opt_text(params)?.unwrap_or_default();
    // M6.1230: a pasted or duplicated clip keeps its look and its picture.
    let (group, stroke, align) = look_params(params)?;
    let look = disccraft_project::CueLook {
        group: group.flatten(),
        stroke: stroke.flatten(),
        align: align.flatten(),
        justify: justify_param(params)?.flatten(),
    };
    let image = image_param(params)?;
    if start.0 < 0 {
        return Err("a subtitle cannot start before zero".to_string());
    }
    let params = &own_subtitles(session, params)?;
    let track = track_param(session, params)?;
    let cues = editable_cues(session, params)?;
    if cues.len() >= MAX_SUBTITLE_CUES {
        return Err(format!(
            "a track holds at most {MAX_SUBTITLE_CUES} subtitles"
        ));
    }
    // The others as the timeline shows them: one in a part that was cut out of it is in nobody's way.
    let shown: Vec<(Tick, Tick)> = cues
        .iter()
        .filter_map(|cue| track.on_timeline(cue.start, cue.end))
        .collect();
    if shown
        .iter()
        .any(|(from, to)| from.0 <= start.0 && start.0 < to.0)
    {
        return Err("a subtitle is already shown here".to_string());
    }
    let next = shown
        .iter()
        .map(|(from, _)| from.0)
        .find(|from| *from > start.0);
    let end = match end {
        Some(end) => {
            if end.0 <= start.0 {
                return Err("a subtitle must end after it starts".to_string());
            }
            if next.is_some_and(|next| end.0 > next) {
                return Err("the subtitle would run into the next one".to_string());
            }
            end
        }
        None => {
            let end = start.0.saturating_add(DEFAULT_CUE_TICKS);
            Tick(next.map_or(end, |next| end.min(next)))
        }
    };
    let (from, to) = match track.in_file(start, end) {
        Some(times) => times,
        None => {
            let _ = settle_times(session, params)?;
            (start, end)
        }
    };
    let cues = editable_cues(session, params)?;
    let index = cues
        .iter()
        .position(|cue| cue.start.0 > from.0)
        .unwrap_or(cues.len());
    cues.insert(
        index,
        SubtitleCue {
            start: from,
            end: to,
            text,
            look,
            image,
        },
    );
    Ok(json!({ "cue": index, "start": start.0, "end": end.0, "asset": track.asset.0 }))
}

/// The look parameters of `subtitle.setCue`: for each of `"group"` (1 to 3), `"stroke"` and `"align"` (0 to 100),
/// `None` when it is not given (keep), `Some(None)` for `null` (the track's), `Some(Some(_))` for a value.
#[allow(clippy::type_complexity)]
fn look_params(
    params: &Value,
) -> Result<
    (
        Option<Option<u8>>,
        Option<Option<disccraft_project::SlideStroke>>,
        Option<Option<u8>>,
    ),
    String,
> {
    let group = match params.get("group") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(value) => Some(Some(
            value
                .as_u64()
                .and_then(|group| group.checked_sub(1))
                .and_then(|group| u8::try_from(group).ok())
                .filter(|group| *group < disccraft_project::SubtitleColorSet::GROUPS)
                .ok_or_else(|| "parameter \"group\" must be 1 to 3 or null".to_string())?,
        )),
    };
    let stroke = match params.get("stroke") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(value) => Some(Some(
            value
                .as_str()
                .and_then(disccraft_project::SlideStroke::parse)
                .ok_or_else(|| {
                    "parameter \"stroke\" must be none, thin, medium, thick, extraThick or null"
                        .to_string()
                })?,
        )),
    };
    let align = match params.get("align") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(value) => Some(Some(
            value
                .as_u64()
                .and_then(|percent| u8::try_from(percent).ok())
                .filter(|percent| *percent <= 100)
                .ok_or_else(|| "parameter \"align\" must be 0 to 100 or null".to_string())?,
        )),
    };
    Ok((group, stroke, align))
}

/// The `"justify"` parameter: `None` when it is not given, `Some(None)` for `null` (the default), `Some(Some(_))` for
/// a side.
fn justify_param(
    params: &Value,
) -> Result<Option<Option<disccraft_project::SubtitleJustify>>, String> {
    Ok(match params.get("justify") {
        None => None,
        Some(Value::Null) => Some(None),
        Some(value) => Some(Some(
            value
                .as_str()
                .and_then(disccraft_project::SubtitleJustify::parse)
                .ok_or_else(|| {
                    "parameter \"justify\" must be left, center, right or null".to_string()
                })?,
        )),
    })
}

/// The `"image"` parameter (M6.1230): a picture subtitle's picture, as `subtitle.cues` lists it; `None` when it is not
/// given or `null`.
fn image_param(params: &Value) -> Result<Option<CueImage>, String> {
    let image = match params.get("image") {
        None | Some(Value::Null) => return Ok(None),
        Some(value) => serde_json::from_value::<CueImage>(value.clone()).map_err(|_| {
            "parameter \"image\" must be a picture subtitle's path, area and colors".to_string()
        })?,
    };
    if image.path.is_empty() || image.path.len() > MAX_IMAGE_PATH {
        return Err(format!(
            "a picture subtitle's path has 1 to {MAX_IMAGE_PATH} bytes"
        ));
    }
    Ok(Some(image))
}

/// Changes a subtitle's in point, out point or text (Encore's Trim Subtitle In / Out Point to Here and typing in
/// the Monitor). It must still start before it ends, and a moved point must not run into its neighbour.
fn run_set_cue(session: &mut Session, params: &Value) -> CommandResult {
    let mut index = req_usize(params, "cue")?;
    let start = opt_ticks(params, "start")?;
    let end = opt_ticks(params, "end")?;
    let text = opt_text(params)?;
    let look = look_params(params)?;
    let justify = justify_param(params)?;
    let params = &own_subtitles(session, params)?;
    let track = track_param(session, params)?;
    let cues = editable_cues(session, params)?;
    let count = cues.len();
    let cue = cues
        .get(index)
        .ok_or_else(|| format!("no subtitle {index} (the track has {count})"))?;
    // As in Encore, a picture subtitle is shown as it is drawn: it has no text to change.
    if text.is_some() && cue.image.is_some() {
        return Err("a picture subtitle has no text to change".to_string());
    }
    let file = (cue.start, cue.end);
    // Where the timeline shows it; one that was cut out of it can change in anything but its times.
    let now = track.on_timeline(file.0, file.1);
    if now.is_none() && (start.is_some() || end.is_some()) {
        return Err(format!("subtitle {index} is not shown on the timeline"));
    }
    let now = now.unwrap_or(file);
    // (Times that went through seconds and back are a tick off.)
    let moved = |asked: Option<Tick>, now: Tick| asked.filter(|asked| asked.0.abs_diff(now.0) > 1);
    let (start, end) = (moved(start, now.0), moved(end, now.1));
    let (new_start, new_end) = (start.unwrap_or(now.0), end.unwrap_or(now.1));
    if new_start.0 < 0 {
        return Err("a subtitle cannot start before zero".to_string());
    }
    if new_end.0 <= new_start.0 {
        return Err("a subtitle must end after it starts".to_string());
    }
    // The ones before and after it on the timeline.
    let shown = |cue: &SubtitleCue| track.on_timeline(cue.start, cue.end);
    let previous_end = cues
        .get(..index)
        .and_then(|before| before.iter().rev().find_map(shown))
        .map(|(_, end)| end.0);
    let next_start = cues
        .get(index.saturating_add(1)..)
        .and_then(|after| after.iter().find_map(shown))
        .map(|(start, _)| start.0);
    if start.is_some() && previous_end.is_some_and(|previous| new_start.0 < previous) {
        return Err("the subtitle would run into the one before it".to_string());
    }
    if end.is_some() && next_start.is_some_and(|next| new_end.0 > next) {
        return Err("the subtitle would run into the next one".to_string());
    }
    let times = if start.is_none() && end.is_none() {
        file
    } else if let Some((from, to)) = track.in_file(new_start, new_end) {
        // An end that stays keeps what the timeline does not show of it.
        (
            if start.is_some() { from } else { file.0 },
            if end.is_some() { to } else { file.1 },
        )
    } else {
        let places = settle_times(session, params)?;
        index = places
            .get(index)
            .copied()
            .flatten()
            .ok_or_else(|| format!("subtitle {index} is not shown on the timeline"))?;
        (new_start, new_end)
    };
    let cues = editable_cues(session, params)?;
    let cue = cues
        .get_mut(index)
        .ok_or_else(|| format!("no subtitle {index} (the track has {count})"))?;
    (cue.start, cue.end) = times;
    if let Some(text) = text {
        cue.text = text;
    }
    if let Some(group) = look.0 {
        cue.look.group = group;
    }
    if let Some(stroke) = look.1 {
        cue.look.stroke = stroke;
    }
    if let Some(align) = look.2 {
        cue.look.align = align;
    }
    if let Some(justify) = justify {
        cue.look.justify = justify;
    }
    // In order again when it went past one that the timeline does not show.
    let later = cues.get(index.saturating_add(1)..).map_or(0, |after| {
        after.iter().take_while(|cue| cue.start < times.0).count()
    });
    let earlier = cues.get(..index).map_or(0, |before| {
        before
            .iter()
            .rev()
            .take_while(|cue| cue.start > times.0)
            .count()
    });
    let place = index.saturating_add(later).saturating_sub(earlier);
    if place != index {
        let cue = cues.remove(index);
        cues.insert(place, cue);
        index = place;
    }
    Ok(json!({ "cue": index, "start": new_start.0, "end": new_end.0, "asset": track.asset.0 }))
}

/// Removes a subtitle. With `"ripple"` (M6.1230: Encore's Ripple Delete of a subtitle clip) the subtitles that the
/// track shows after it move up by its length on the timeline, as the clips after a video clip do; the timeline's
/// video, chapters and other tracks stay.
fn run_remove_cue(session: &mut Session, params: &Value) -> CommandResult {
    let index = req_usize(params, "cue")?;
    let ripple = opt_bool(params, "ripple")?.unwrap_or(false);
    if ripple && opt_value(params, "timeline").is_none() {
        return Err("a ripple delete needs \"timeline\" and \"track\"".to_string());
    }
    let params = &own_subtitles(session, params)?;
    let track = track_param(session, params)?;
    let cues = editable_cues(session, params)?;
    let count = cues.len();
    let cue = cues
        .get(index)
        .ok_or_else(|| format!("no subtitle {index} (the track has {count})"))?;
    if !ripple {
        let _ = cues.remove(index);
        return Ok(json!({ "cue": index, "asset": track.asset.0 }));
    }
    let (start, end) = track
        .on_timeline(cue.start, cue.end)
        .ok_or_else(|| format!("subtitle {index} is not shown on the timeline"))?;
    let by = end.0.saturating_sub(start.0);
    // The ones the track shows after it, and where they go on the timeline.
    let after: Vec<(usize, (Tick, Tick))> = cues
        .iter()
        .enumerate()
        .filter(|(at, _)| *at != index)
        .filter_map(|(at, other)| {
            let (from, to) = track
                .on_timeline(other.start, other.end)
                .filter(|(from, _)| from.0 >= end.0)?;
            Some((
                at,
                (
                    Tick(from.0.saturating_sub(by)),
                    Tick(to.0.saturating_sub(by)),
                ),
            ))
        })
        .collect();
    let in_file: Option<Vec<(usize, (Tick, Tick))>> = after
        .iter()
        .map(|&(at, (from, to))| track.in_file(from, to).map(|times| (at, times)))
        .collect();
    let (index, moves) = match in_file {
        Some(moves) => (index, moves),
        None => {
            // One goes where the timeline shows no part of the file: the timeline's times become the subtitles' own,
            // as when one is moved there.
            let places = settle_times(session, params)?;
            let place = |at: usize| places.get(at).copied().flatten();
            let index = place(index)
                .ok_or_else(|| format!("subtitle {index} is not shown on the timeline"))?;
            let moves: Vec<(usize, (Tick, Tick))> = after
                .iter()
                .filter_map(|&(at, times)| place(at).map(|at| (at, times)))
                .collect();
            (index, moves)
        }
    };
    let cues = editable_cues(session, params)?;
    for (at, (from, to)) in moves {
        if let Some(cue) = cues.get_mut(at) {
            (cue.start, cue.end) = (from, to);
        }
    }
    if index < cues.len() {
        let _ = cues.remove(index);
    }
    // In order again (a moved one may have gone past one the timeline does not show); those that start together keep
    // theirs.
    cues.sort_by_key(|cue| cue.start.0);
    Ok(json!({ "cue": index, "by": by, "asset": track.asset.0 }))
}

/// `{"cues": [{"cue": index, "start": seconds, "end": seconds, "text": string}], "edited": bool}`, sorted by start;
/// `edited` when the cues are the project's (edited in the Monitor) rather than the file's. On a timeline's track the
/// subtitles it shows, at their times there; `cue` is the number the other commands take.
fn run_cues(session: &mut Session, params: &Value) -> CommandResult {
    let asset = subtitle_asset(session, params)?;
    let edited = asset.cues.is_some();
    let track = track_param(session, params)?;
    let cues =
        track_cues(&track, asset, &session.project.settings).map_err(|error| error.to_string())?;
    let cues: Vec<Value> = cues
        .iter()
        .map(|(number, cue)| {
            json!({
                "cue": number,
                "start": cue.start.0 as f64 / TICKS_PER_SECOND,
                "end": cue.end.0 as f64 / TICKS_PER_SECOND,
                "text": cue.text,
                "group": cue.look.group.map(|group| u64::from(group) + 1),
                "stroke": cue.look.stroke.map(disccraft_project::SlideStroke::as_str),
                "align": cue.look.align,
                "justify": cue.look.justify.map(disccraft_project::SubtitleJustify::as_str),
                "image": cue.image.as_ref().and_then(|image| serde_json::to_value(image).ok()),
            })
        })
        .collect();
    Ok(json!({ "cues": cues, "edited": edited }))
}

/// `#rrggbb`.
fn hex(color: [u8; 3]) -> String {
    format!("#{:02x}{:02x}{:02x}", color[0], color[1], color[2])
}

/// Map Colors as parameters and results: `{"background", "fill", "outline"}` as `#rrggbb`.
fn colors_json(colors: ImageCueColors) -> Value {
    json!({
        "background": hex(colors.background),
        "fill": hex(colors.fill),
        "outline": hex(colors.outline),
    })
}

/// The subtitles of the image script `params` names (`"fab"`: a FAB image script, whose pictures are in
/// `"folder"`, else beside it). (M6.1132: `disccraft-cli mcp` looks at where the pictures are first.)
pub(crate) fn image_script_cues(
    settings: &DiscSettings,
    params: &Value,
) -> Result<(String, Vec<ImageScriptCue>), String> {
    let path = req_str(params, "path")?;
    let fab = match opt_value(params, "fab") {
        None => false,
        Some(value) => value
            .as_bool()
            .ok_or_else(|| "parameter \"fab\" must be true or false".to_string())?,
    };
    let folder = opt_str(params, "folder")?;
    let cues = read_image_script(
        Path::new(&path),
        fab,
        folder.as_deref().map(Path::new),
        settings,
    )
    .map_err(|error| error.to_string())?;
    if cues.is_empty() {
        return Err(format!("{path}: no subtitles"));
    }
    Ok((path, cues))
}

/// What Encore's import leaves out of an image script when told to skip (M6.1268: it asks Skip, Skip All or Cancel
/// for each): the subtitles whose picture is not found, and those that start before the last one kept ends (Encore:
/// "Timecode overlap found in subtitle script line"). The numbers of those not found and of those overlapping.
fn left_out(cues: &[ImageScriptCue]) -> (Vec<usize>, Vec<usize>) {
    let mut missing = Vec::new();
    let mut overlapping = Vec::new();
    let mut last_end = None;
    for (number, cue) in cues.iter().enumerate() {
        if !cue.picture.is_file() {
            missing.push(number);
        } else if last_end.is_some_and(|end| cue.start < end) {
            overlapping.push(number);
        } else {
            last_end = Some(cue.end);
        }
    }
    (missing, overlapping)
}

/// The colours guessed from the first of `cues`' pictures that can be found.
fn guessed_colors(cues: &[ImageScriptCue]) -> Result<ImageCueColors, String> {
    let picture = cues
        .iter()
        .map(|cue| &cue.picture)
        .find(|picture| picture.is_file())
        .ok_or_else(|| "none of the script's pictures is found".to_string())?;
    guess_image_colors(picture).map_err(|error| error.to_string())
}

/// Reads an image script ahead of importing it (Encore shows Map Colors over its first picture):
/// `{"cues": count, "first": the first picture, "missing": [pictures not found, the first 20], "missingCount": n,
/// "overlapping": [the pictures of subtitles that start before the one before them ends, the first 20],
/// "overlappingCount": n, "colors": the colours guessed from the first picture found}`. What `"skip"` leaves out of
/// the import is those not found and those overlapping.
fn run_read_image_script(session: &mut Session, params: &Value) -> CommandResult {
    let (_, cues) = image_script_cues(&session.project.settings, params)?;
    let (missing, overlapping) = left_out(&cues);
    let pictures = |numbers: &[usize]| -> Vec<String> {
        numbers
            .iter()
            .take(20)
            .filter_map(|number| cues.get(*number))
            .map(|cue| cue.picture.to_string_lossy().into_owned())
            .collect()
    };
    let first = cues
        .iter()
        .find(|cue| cue.picture.is_file())
        .map(|cue| cue.picture.to_string_lossy().into_owned());
    Ok(json!({
        "cues": cues.len(),
        "first": first,
        "missing": pictures(&missing),
        "missingCount": missing.len(),
        "overlapping": pictures(&overlapping),
        "overlappingCount": overlapping.len(),
        "colors": colors_json(guessed_colors(&cues)?),
    }))
}

/// Timeline ▸ Import Subtitles ▸ Image Script / FAB Image Script: the script becomes a subtitle asset whose
/// subtitles are its pictures, with the colours mapped as given (else guessed from the first picture). A picture
/// that is not found, or a subtitle that starts before the one before it ends, refuses the script, or with
/// `"skip"` (Encore's Skip All, M6.1268) is left out. `"offset"` (Encore's Relative) moves every subtitle; those
/// that then end before zero are left out. `{"asset": id, "cues": count, "colors": {...}}`.
fn run_import_image_script(session: &mut Session, params: &Value) -> CommandResult {
    let (path, cues) = image_script_cues(&session.project.settings, params)?;
    let (missing, overlapping) = left_out(&cues);
    if !opt_bool(params, "skip")?.unwrap_or(false) {
        if let Some(cue) = missing.first().and_then(|number| cues.get(*number)) {
            return Err(format!("picture not found: {}", cue.picture.display()));
        }
        if let Some(cue) = overlapping.first().and_then(|number| cues.get(*number)) {
            return Err(format!(
                "{} starts before the subtitle before it ends",
                cue.picture.display()
            ));
        }
    }
    let cues: Vec<ImageScriptCue> = cues
        .into_iter()
        .enumerate()
        .filter(|(number, _)| !missing.contains(number) && !overlapping.contains(number))
        .map(|(_, cue)| cue)
        .collect();
    if cues.is_empty() {
        return Err(format!("{path}: no subtitles"));
    }
    let guessed = guessed_colors(&cues)?;
    let color = |name: &str, guess: [u8; 3]| -> Result<[u8; 3], String> {
        match opt_str(params, name)? {
            Some(text) => super::menu::parse_color(&text),
            None => Ok(guess),
        }
    };
    let colors = ImageCueColors {
        background: color("background", guessed.background)?,
        fill: color("fill", guessed.fill)?,
        outline: color("outline", guessed.outline)?,
    };
    let offset = opt_ticks(params, "offset")?.unwrap_or(Tick(0)).0;
    let subtitles: Vec<SubtitleCue> = cues
        .into_iter()
        .filter_map(|cue| {
            let end = cue.end.0.saturating_add(offset);
            (end > 0).then(|| SubtitleCue {
                start: Tick(cue.start.0.saturating_add(offset).max(0)),
                end: Tick(end),
                text: String::new(),
                look: disccraft_project::CueLook::default(),
                image: Some(CueImage {
                    path: cue.picture.to_string_lossy().into_owned(),
                    area: cue.area,
                    colors,
                }),
            })
        })
        .collect();
    if subtitles.is_empty() {
        return Err("every subtitle ends before the start".to_string());
    }
    if subtitles.len() > MAX_SUBTITLE_CUES {
        return Err(format!(
            "a track holds at most {MAX_SUBTITLE_CUES} subtitles"
        ));
    }
    let count = subtitles.len();
    let id = session
        .project
        .add_asset(Path::new(&path))
        .map_err(|error| error.to_string())?;
    let asset = session
        .project
        .assets
        .get_mut(&id)
        .ok_or_else(|| format!("unknown asset: {}", id.0))?;
    asset.kind = AssetKind::Subtitle;
    asset.cues = Some(subtitles);
    Ok(json!({ "asset": id.0, "cues": count, "colors": colors_json(colors) }))
}

/// Writes the asset's cues (as edited, or its file's in any supported format; on a timeline's track as it shows them)
/// to `path` as SRT in UTF-8.
fn run_export(session: &mut Session, params: &Value) -> CommandResult {
    let asset = subtitle_asset(session, params)?;
    let target = req_str(params, "path")?;
    let track = track_param(session, params)?;
    let cues: Vec<disccraft_menu::subtitle::Cue> =
        track_cues(&track, asset, &session.project.settings)
            .map_err(|error| error.to_string())?
            .into_iter()
            .map(|(_, cue)| cue)
            .collect();
    // A `.txt` path asks for Encore's text script (what Encore exports and imports); anything else is SRT.
    let script = std::path::Path::new(&target)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("txt"));
    let bytes = if script {
        write_text_script(&cues, &session.project.settings)
    } else {
        write_srt(&cues).into_bytes()
    };
    std::fs::write(&target, bytes).map_err(|error| format!("{target}: {error}"))?;
    Ok(json!({ "path": target, "cues": cues.len() }))
}

#[cfg(test)]
mod tests {
    use crate::Session;
    use serde_json::{Value, json};
    use std::error::Error;

    /// A subtitle's own colour group, stroke and place (Encore's subtitle clip properties): set, listed, and put
    /// back to the track's with `null`; values outside the set and the frame are refused.
    #[test]
    fn a_subtitle_takes_its_own_look() -> Result<(), Box<dyn std::error::Error>> {
        let file =
            std::env::temp_dir().join(format!("disccraft-engine-look-{}.srt", std::process::id()));
        std::fs::write(
            &file,
            "1
00:00:01,000 --> 00:00:03,000
Hello

",
        )?;
        let mut session = Session::default();
        let asset = session.project.add_asset(&file)?;
        let cues = |session: &mut Session| -> Result<Value, String> {
            session.execute("subtitle.cues", &json!({ "asset": asset.0 }))
        };
        session.execute(
            "subtitle.setCue",
            &json!({ "asset": asset.0, "cue": 0, "group": 3, "stroke": "thick", "align": 0 }),
        )?;
        let listed = cues(&mut session)?;
        let cue = listed
            .get("cues")
            .and_then(|cues| cues.get(0))
            .ok_or("no cue")?;
        assert_eq!(cue.get("group"), Some(&json!(3)));
        assert_eq!(cue.get("stroke"), Some(&json!("thick")));
        assert_eq!(cue.get("align"), Some(&json!(0)));
        session.execute(
            "subtitle.setCue",
            &json!({ "asset": asset.0, "cue": 0, "justify": "left" }),
        )?;
        let justified = cues(&mut session)?;
        assert_eq!(
            justified
                .get("cues")
                .and_then(|cues| cues.get(0))
                .and_then(|cue| cue.get("justify")),
            Some(&json!("left"))
        );
        assert!(
            session
                .execute(
                    "subtitle.setCue",
                    &json!({ "asset": asset.0, "cue": 0, "justify": "middle" })
                )
                .is_err()
        );
        for bad in [
            json!({ "group": 4 }),
            json!({ "align": 101 }),
            json!({ "stroke": "huge" }),
        ] {
            let mut params = json!({ "asset": asset.0, "cue": 0 });
            if let (Some(map), Some(bad)) = (params.as_object_mut(), bad.as_object()) {
                map.extend(bad.clone());
            }
            assert!(
                session.execute("subtitle.setCue", &params).is_err(),
                "{params}"
            );
        }
        session.execute(
            "subtitle.setCue",
            &json!({ "asset": asset.0, "cue": 0, "group": null, "stroke": null, "align": null }),
        )?;
        let listed = cues(&mut session)?;
        let cue = listed
            .get("cues")
            .and_then(|cues| cues.get(0))
            .ok_or("no cue")?;
        assert_eq!(cue.get("group"), Some(&Value::Null));
        assert_eq!(cue.get("stroke"), Some(&Value::Null));
        let _ = std::fs::remove_file(&file);
        Ok(())
    }

    /// Timeline ▸ Import Subtitles ▸ FAB Image Script / Image Script: the script is read ahead (count, first
    /// picture, guessed colours), then imported as a subtitle asset whose subtitles are pictures; the Relative
    /// offset moves them, given colours win over the guess, a missing picture or a subtitle that starts before the
    /// one before it ends is refused or, told to skip, left out (M6.1268, Encore's Skip All), and a picture
    /// subtitle has no text to change.
    #[test]
    fn image_scripts_are_imported_as_picture_subtitles() -> Result<(), Box<dyn Error>> {
        let temp = disccraft_test_support::TempDir::new("engine-image-script")?;
        let dir = temp.path();
        let pictures = dir.join("pictures");
        std::fs::create_dir_all(&pictures)?;
        // 4 x 2: three white pixels on blue... and one black.
        for name in ["one.png", "two.png"] {
            let file = std::fs::File::create(pictures.join(name))?;
            let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), 4, 2);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            encoder.write_header()?.write_image_data(&[
                0, 0, 255, 0, 0, 255, 0, 0, 255, 0, 0, 255, //
                0, 0, 255, 255, 255, 255, 255, 255, 255, 0, 0, 0,
            ])?;
        }
        let fab = dir.join("fab.txt");
        std::fs::write(
            &fab,
            "one.png 00;00;01;00 00;00;02;00 0 400 720 470\r\ntwo.png 00;00;03;00 00;00;04;00 0 0 720 480\r\n",
        )?;
        let script = dir.join("script.txt");
        std::fs::write(
            &script,
            "Display_Area (0 0 720 480)\nDirectory pictures\n1 00;00;01;00 00;00;02;00 one.png\n2 00;00;05;00 00;00;06;00 two.png\n",
        )?;
        let mut session = Session::new();

        let read = session.execute(
            "subtitle.readImageScript",
            &json!({ "path": fab, "fab": true, "folder": pictures }),
        )?;
        assert_eq!(read.get("cues").and_then(Value::as_u64), Some(2));
        assert_eq!(read.get("missingCount").and_then(Value::as_u64), Some(0));
        assert_eq!(
            read.get("colors"),
            Some(&json!({ "background": "#0000ff", "fill": "#ffffff", "outline": "#000000" }))
        );

        // Imported with a Relative offset of one second back.
        let second = 254_016_000_000_i64;
        let imported = session.execute(
            "subtitle.importImageScript",
            &json!({ "path": fab, "fab": true, "folder": pictures, "offset": -second, "outline": "#ff0000" }),
        )?;
        let asset = imported
            .get("asset")
            .and_then(Value::as_u64)
            .ok_or("asset")?;
        assert_eq!(imported.get("cues").and_then(Value::as_u64), Some(2));
        let cues = session.execute("subtitle.cues", &json!({ "asset": asset }))?;
        let first = cues.pointer("/cues/0").ok_or("cue")?;
        // 00;00;01;00 is 30 frames at 29.97 fps (1.001 s), one second before that is 0.001 s.
        let start = first.get("start").and_then(Value::as_f64).ok_or("start")?;
        assert!((start - 0.001).abs() < 1e-6, "{start}");
        assert_eq!(
            first.pointer("/image/area"),
            Some(&json!([0, 400, 720, 470]))
        );
        assert_eq!(
            first.pointer("/image/colors"),
            Some(
                &json!({ "background": [0, 0, 255], "fill": [255, 255, 255], "outline": [255, 0, 0] })
            )
        );
        assert!(
            first
                .pointer("/image/path")
                .and_then(Value::as_str)
                .is_some_and(|path| path.ends_with("one.png"))
        );
        assert!(
            session
                .execute(
                    "subtitle.setCue",
                    &json!({ "asset": asset, "cue": 0, "text": "x" })
                )
                .is_err()
        );
        // Its times can still change.
        session.execute(
            "subtitle.setCue",
            &json!({ "asset": asset, "cue": 0, "end": second / 2 }),
        )?;

        // An image script: the folder from its Directory line, beside the script.
        let imported = session.execute("subtitle.importImageScript", &json!({ "path": script }))?;
        assert_eq!(imported.get("cues").and_then(Value::as_u64), Some(2));
        // A picture that is not there is refused, or left out when told to skip.
        std::fs::remove_file(pictures.join("two.png"))?;
        assert!(
            session
                .execute("subtitle.importImageScript", &json!({ "path": script }))
                .is_err()
        );
        let read = session.execute("subtitle.readImageScript", &json!({ "path": script }))?;
        assert_eq!(read.get("missingCount").and_then(Value::as_u64), Some(1));
        let skipped = session.execute(
            "subtitle.importImageScript",
            &json!({ "path": script, "skip": true }),
        )?;
        assert_eq!(skipped.get("cues").and_then(Value::as_u64), Some(1));

        // A subtitle that starts before the one before it ends: the same. The third starts where the first ends.
        let overlap = dir.join("overlap.txt");
        std::fs::write(
            &overlap,
            "one.png 00;00;01;00 00;00;03;00 0 0 720 480\none.png 00;00;02;00 00;00;04;00 0 0 720 480\none.png 00;00;03;00 00;00;05;00 0 0 720 480\n",
        )?;
        let fab = json!({ "path": overlap, "fab": true, "folder": pictures });
        let read = session.execute("subtitle.readImageScript", &fab)?;
        assert_eq!(
            read.get("overlappingCount").and_then(Value::as_u64),
            Some(1)
        );
        assert_eq!(read.get("missingCount").and_then(Value::as_u64), Some(0));
        assert!(session.execute("subtitle.importImageScript", &fab).is_err());
        let skipped = session.execute(
            "subtitle.importImageScript",
            &json!({ "path": overlap, "fab": true, "folder": pictures, "skip": true }),
        )?;
        assert_eq!(skipped.get("cues").and_then(Value::as_u64), Some(2));
        Ok(())
    }

    #[test]
    fn cues_and_export() -> Result<(), Box<dyn Error>> {
        let dir =
            std::env::temp_dir().join(format!("disccraft-engine-subs-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let vtt = dir.join("en.vtt");
        std::fs::write(&vtt, "WEBVTT\n\n00:01.000 --> 00:02.500\nHello\n")?;
        let mut session = Session::new();
        let imported = session.execute("asset.import", &json!({ "path": vtt }))?;
        let asset = imported
            .get("asset")
            .and_then(Value::as_u64)
            .ok_or("asset")?;

        let cues = session.execute("subtitle.cues", &json!({ "asset": asset }))?;
        let first = cues.get("cues").and_then(|cues| cues.get(0)).ok_or("cue")?;
        assert_eq!(first.get("text").and_then(Value::as_str), Some("Hello"));
        assert_eq!(first.get("end").and_then(Value::as_f64), Some(2.5));

        let srt = dir.join("en.srt");
        session.execute(
            "subtitle.exportSrt",
            &json!({ "asset": asset, "path": srt }),
        )?;
        assert!(std::fs::read_to_string(&srt)?.contains("00:00:01,000 --> 00:00:02,500"));

        // A .txt path writes Encore's text script: UTF-16 LE, `number start end text`.
        let script = dir.join("en.txt");
        session.execute(
            "subtitle.exportSrt",
            &json!({ "asset": asset, "path": script }),
        )?;
        let bytes = std::fs::read(&script)?;
        assert_eq!(bytes.get(..2), Some(&[0xFF, 0xFE][..]));
        let units: Vec<u16> = bytes
            .get(2..)
            .unwrap_or_default()
            .chunks(2)
            .filter_map(|pair| Some(u16::from_le_bytes([*pair.first()?, *pair.get(1)?])))
            .collect();
        assert_eq!(
            String::from_utf16(&units)?,
            "1 00;00;01;00 00;00;02;15 Hello\r\n"
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    const SECOND: i64 = 254_016_000_000;

    /// (start, end, text) of each cue, in seconds.
    fn cues(session: &mut Session, asset: u64) -> Result<Vec<(f64, f64, String)>, Box<dyn Error>> {
        let value = session.execute("subtitle.cues", &json!({ "asset": asset }))?;
        Ok(value
            .get("cues")
            .and_then(Value::as_array)
            .ok_or("cues")?
            .iter()
            .filter_map(|cue| {
                Some((
                    cue.get("start")?.as_f64()?,
                    cue.get("end")?.as_f64()?,
                    cue.get("text")?.as_str()?.to_owned(),
                ))
            })
            .collect())
    }

    /// Encore's Monitor subtitle editing: a subtitle added at the current time lasts two seconds or up to the next
    /// one, its in and out points trim to a time, its text changes; each edit undoes; the file is left alone and
    /// the edited cues are what the asset gives (and exports) from then on.
    #[test]
    fn subtitles_are_added_trimmed_and_typed() -> Result<(), Box<dyn Error>> {
        let dir =
            std::env::temp_dir().join(format!("disccraft-engine-edit-subs-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let srt = dir.join("ja.srt");
        let original =
            "1\n00:00:01,000 --> 00:00:02,000\nOne\n\n2\n00:00:05,000 --> 00:00:06,000\nTwo\n";
        std::fs::write(&srt, original)?;
        let mut session = Session::new();
        let imported = session.execute("asset.import", &json!({ "path": srt }))?;
        let asset = imported
            .get("asset")
            .and_then(Value::as_u64)
            .ok_or("asset")?;
        let edited = |session: &mut Session| -> Result<bool, Box<dyn Error>> {
            let value = session.execute("subtitle.cues", &json!({ "asset": asset }))?;
            Ok(value.get("edited").and_then(Value::as_bool) == Some(true))
        };
        assert!(!edited(&mut session)?);

        // At 4 s: two seconds would run into "Two" at 5 s, so it ends there.
        let added = session.execute(
            "subtitle.addCue",
            &json!({ "asset": asset, "start": 4 * SECOND }),
        )?;
        assert_eq!(added.get("cue").and_then(Value::as_u64), Some(1));
        assert_eq!(
            cues(&mut session, asset)?,
            vec![
                (1.0, 2.0, "One".to_owned()),
                (4.0, 5.0, String::new()),
                (5.0, 6.0, "Two".to_owned())
            ]
        );
        assert!(edited(&mut session)?);
        assert_eq!(std::fs::read_to_string(&srt)?, original);
        // Not where a subtitle is shown, nor running into the next.
        assert!(
            session
                .execute(
                    "subtitle.addCue",
                    &json!({ "asset": asset, "start": SECOND * 3 / 2 })
                )
                .is_err()
        );
        assert!(
            session
                .execute(
                    "subtitle.addCue",
                    &json!({ "asset": asset, "start": 3 * SECOND, "end": 9 * SECOND / 2 })
                )
                .is_err()
        );

        // Type it, trim its in point to 4.5 s and the first one's out point to 1.5 s.
        session.execute(
            "subtitle.setCue",
            &json!({ "asset": asset, "cue": 1, "text": "Hello\r\nthere", "start": 9 * SECOND / 2 }),
        )?;
        session.execute(
            "subtitle.setCue",
            &json!({ "asset": asset, "cue": 0, "end": 3 * SECOND / 2 }),
        )?;
        assert_eq!(
            cues(&mut session, asset)?,
            vec![
                (1.0, 1.5, "One".to_owned()),
                (4.5, 5.0, "Hello\nthere".to_owned()),
                (5.0, 6.0, "Two".to_owned())
            ]
        );
        // An in point at or after the out point, or an out point into the next subtitle, is refused.
        for bad in [
            json!({ "asset": asset, "cue": 1, "start": 5 * SECOND }),
            json!({ "asset": asset, "cue": 1, "end": 11 * SECOND / 2 }),
            json!({ "asset": asset, "cue": 2, "start": 9 * SECOND / 2 }),
            json!({ "asset": asset, "cue": 9, "text": "x" }),
        ] {
            assert!(session.execute("subtitle.setCue", &bad).is_err(), "{bad}");
        }

        // Export writes the edited cues.
        let out = dir.join("out.srt");
        session.execute(
            "subtitle.exportSrt",
            &json!({ "asset": asset, "path": out }),
        )?;
        let written = std::fs::read_to_string(&out)?.replace("\r\n", "\n");
        assert!(
            written.contains("00:00:04,500 --> 00:00:05,000\nHello\nthere"),
            "{written}"
        );

        // Remove, then undo everything back to the file's cues.
        session.execute("subtitle.removeCue", &json!({ "asset": asset, "cue": 2 }))?;
        assert_eq!(cues(&mut session, asset)?.len(), 2);
        for _ in 0..4 {
            session.execute("edit.undo", &json!({}))?;
        }
        assert!(!edited(&mut session)?);
        assert_eq!(cues(&mut session, asset)?.len(), 2);
        assert_eq!(
            cues(&mut session, asset)?.get(1).map(|cue| cue.0),
            Some(5.0)
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
    /// M6.820: on a timeline whose clips were trimmed or moved the times are the timeline's: the subtitles are listed,
    /// added, trimmed and exported where it shows them, and the file's own times follow from that.
    #[test]
    fn a_tracks_subtitles_are_edited_on_its_timeline() -> Result<(), Box<dyn Error>> {
        const SECOND: i64 = 254_016_000_000;
        let dir = disccraft_test_support::TempDir::new("engine-track-times")?;
        let srt = dir.path().join("en.srt");
        std::fs::write(
            &srt,
            "1\n00:00:01,000 --> 00:00:02,000\nOne\n\n2\n00:00:04,000 --> 00:00:06,000\nTwo\n\n3\n00:00:08,000 --> 00:00:09,000\nThree\n",
        )?;
        let mut session = Session::new();
        let asset = session.project.add_asset(&srt)?;
        let timeline = session.project.add_empty_timeline(None)?;
        let other = session.project.add_empty_timeline(None)?;
        let track = |start: i64, offset: i64| disccraft_project::SubtitleTrack {
            stream: 0,
            asset,
            language: String::new(),
            group: 0,
            spans: vec![disccraft_project::SubtitleSpan {
                start: disccraft_project::Tick(start * SECOND),
                end: None,
                offset: disccraft_project::Tick(offset * SECOND),
            }],
        };
        // The first five seconds were trimmed off.
        session
            .project
            .timeline_mut(timeline)
            .ok_or("timeline")?
            .subtitles
            .push(track(5, -5));
        let on = |extra: Value| -> Value {
            let mut params = json!({ "asset": asset.0, "timeline": timeline.0, "track": 0 });
            if let (Some(map), Some(extra)) = (params.as_object_mut(), extra.as_object()) {
                map.extend(extra.clone());
            }
            params
        };
        let shown = |session: &mut Session,
                     params: &Value|
         -> Result<Vec<(u64, f64, f64)>, Box<dyn Error>> {
            let value = session.execute("subtitle.cues", params)?;
            let cues = value.get("cues").and_then(Value::as_array).ok_or("cues")?;
            Ok(cues
                .iter()
                .filter_map(|cue| {
                    Some((
                        cue.get("cue")?.as_u64()?,
                        cue.get("start")?.as_f64()?,
                        cue.get("end")?.as_f64()?,
                    ))
                })
                .collect())
        };
        let file = json!({ "asset": asset.0 });
        assert_eq!(
            shown(&mut session, &on(json!({})))?,
            [(1, 0.0, 1.0), (2, 3.0, 4.0)]
        );
        // One added where nothing is shown, up to the next; the end of one that began before the cut moves alone.
        let added = session.execute("subtitle.addCue", &on(json!({ "start": 3 * SECOND / 2 })))?;
        assert_eq!(added.get("cue").and_then(Value::as_u64), Some(2));
        assert_eq!(added.get("end").and_then(Value::as_i64), Some(3 * SECOND));
        session.execute(
            "subtitle.setCue",
            &on(json!({ "cue": 1, "start": 0, "end": SECOND / 2 })),
        )?;
        assert_eq!(
            shown(&mut session, &file)?,
            [(0, 1.0, 2.0), (1, 4.0, 5.5), (2, 6.5, 8.0), (3, 8.0, 9.0)]
        );
        // One that was cut out has no time to change here, but a text; a start before zero is refused.
        for bad in [
            json!({ "cue": 0, "start": SECOND }),
            json!({ "cue": 1, "start": -SECOND }),
            json!({ "cue": 2, "start": 0 }),
            json!({ "cue": 2, "track": 1, "text": "x" }),
        ] {
            assert!(
                session
                    .execute("subtitle.setCue", &on(bad.clone()))
                    .is_err(),
                "{bad}"
            );
        }
        session.execute("subtitle.setCue", &on(json!({ "cue": 0, "text": "First" })))?;
        let out = dir.path().join("out.srt");
        session.execute("subtitle.exportSrt", &on(json!({ "path": out })))?;
        let written = std::fs::read_to_string(&out)?.replace("\r\n", "\n");
        assert!(
            written.contains("00:00:03,000 --> 00:00:04,000\nThree") && !written.contains("First"),
            "{written}"
        );

        // The only clip moved two seconds on: in the black before it the timeline shows no part of the file. A
        // subtitle put there makes the timeline's times the subtitles' own.
        for found in [timeline, other] {
            session
                .project
                .timeline_mut(found)
                .ok_or("timeline")?
                .subtitles = vec![track(0, 2)];
        }
        let title = on(json!({ "start": 0, "end": SECOND, "text": "Title" }));
        let expected = [
            (0, 0.0, 1.0),
            (1, 3.0, 4.0),
            (2, 6.0, 7.5),
            (3, 8.5, 10.0),
            (4, 10.0, 11.0),
        ];
        // M6.1242: while another timeline shows the file too, on a copy of the track's own; the other keeps the
        // file's times. (It was refused.)
        let copied = session.execute("subtitle.addCue", &title)?;
        let copy = copied.get("asset").and_then(Value::as_u64).ok_or("asset")?;
        assert_ne!(copy, asset.0);
        let on_copy = json!({ "asset": copy, "timeline": timeline.0, "track": 0 });
        assert_eq!(shown(&mut session, &on_copy)?, expected);
        let on_other = json!({ "asset": asset.0, "timeline": other.0, "track": 0 });
        assert_eq!(
            shown(&mut session, &on_other)?,
            [
                (0, 3.0, 4.0),
                (1, 6.0, 7.5),
                (2, 8.5, 10.0),
                (3, 10.0, 11.0)
            ]
        );
        session.execute("edit.undo", &json!({}))?;
        assert!(
            !session
                .project
                .assets
                .contains_key(&disccraft_project::AssetId(copy))
        );
        session
            .project
            .timeline_mut(other)
            .ok_or("timeline")?
            .subtitles
            .clear();
        session.execute("subtitle.addCue", &title)?;
        assert_eq!(shown(&mut session, &on(json!({})))?, expected);
        assert_eq!(shown(&mut session, &file)?, expected);
        // One step back.
        session.execute("edit.undo", &json!({}))?;
        assert_eq!(shown(&mut session, &on(json!({})))?.len(), 4);
        assert_eq!(shown(&mut session, &file)?.first(), Some(&(0, 1.0, 2.0)));
        Ok(())
    }

    /// M6.1230's subtitles: "Hello" 1 to 2.5 s, "Again" 3 to 5 s and "Third" 6 to 8 s, on track 0 of a timeline whose
    /// track shows the file through `spans`, and another timeline without subtitles.
    struct Three {
        session: Session,
        asset: disccraft_project::AssetId,
        timeline: disccraft_project::TimelineId,
        other: disccraft_project::TimelineId,
    }

    impl Three {
        fn new(dir: &disccraft_test_support::TempDir) -> Result<Self, Box<dyn Error>> {
            let srt = dir.path().join("en.srt");
            std::fs::write(
                &srt,
                "1\n00:00:01,000 --> 00:00:02,500\nHello\n\n2\n00:00:03,000 --> 00:00:05,000\nAgain\n\n3\n00:00:06,000 --> 00:00:08,000\nThird\n",
            )?;
            let mut session = Session::new();
            let asset = session.project.add_asset(&srt)?;
            let timeline = session.project.add_empty_timeline(None)?;
            let other = session.project.add_empty_timeline(None)?;
            let mut three = Self {
                session,
                asset,
                timeline,
                other,
            };
            three.show(three.timeline, Some(Vec::new()));
            Ok(three)
        }

        /// Puts a track of the file showing it through `spans` on `timeline` (`None`: no subtitle track).
        fn show(
            &mut self,
            timeline: disccraft_project::TimelineId,
            spans: Option<Vec<disccraft_project::SubtitleSpan>>,
        ) {
            let asset = self.asset;
            if let Some(found) = self.session.project.timeline_mut(timeline) {
                found.subtitles = spans
                    .map(|spans| disccraft_project::SubtitleTrack {
                        stream: 0,
                        asset,
                        language: String::new(),
                        group: 0,
                        spans,
                    })
                    .into_iter()
                    .collect();
            }
        }

        /// The asset track 0 of `timeline` shows (M6.1242: an edit may have given it a copy of its own).
        fn asset_of(
            &self,
            timeline: disccraft_project::TimelineId,
        ) -> Option<disccraft_project::AssetId> {
            let project = &self.session.project;
            let track = project.timeline(timeline)?.subtitles.first()?;
            Some(track.asset)
        }

        /// The parameters naming the track (with the asset it shows now), with `extra`.
        fn on(&self, extra: Value) -> Value {
            let asset = self.asset_of(self.timeline).unwrap_or(self.asset);
            let mut params = json!({ "asset": asset.0, "timeline": self.timeline.0, "track": 0 });
            if let (Some(map), Some(extra)) = (params.as_object_mut(), extra.as_object()) {
                map.extend(extra.clone());
            }
            params
        }

        /// The subtitles the track shows (`file`: as the first asset has them): text, start and end in seconds.
        fn shown(&mut self, file: bool) -> Result<Vec<(String, f64, f64)>, Box<dyn Error>> {
            let params = if file {
                json!({ "asset": self.asset.0 })
            } else {
                self.on(json!({}))
            };
            listed(&mut self.session, &params)
        }

        /// The texts the track shows.
        fn track_texts(&mut self) -> Result<Vec<String>, Box<dyn Error>> {
            let params = self.on(json!({}));
            texts(&mut self.session, &params)
        }

        /// Ripple Delete of subtitle `cue` of the track.
        fn ripple(&mut self, cue: u64) -> Result<Value, String> {
            let params = self.on(json!({ "cue": cue, "ripple": true }));
            self.session.execute("subtitle.removeCue", &params)
        }

        fn undo(&mut self) -> Result<(), String> {
            self.session.execute("edit.undo", &json!({})).map(|_| ())
        }
    }

    /// What `subtitle.cues` lists for `params`: text, start and end in seconds.
    fn listed(
        session: &mut Session,
        params: &Value,
    ) -> Result<Vec<(String, f64, f64)>, Box<dyn Error>> {
        let value = session.execute("subtitle.cues", params)?;
        let cues = value.get("cues").and_then(Value::as_array).ok_or("cues")?;
        Ok(cues
            .iter()
            .filter_map(|cue| {
                Some((
                    cue.get("text")?.as_str()?.to_owned(),
                    cue.get("start")?.as_f64()?,
                    cue.get("end")?.as_f64()?,
                ))
            })
            .collect())
    }

    /// The three as the file has them.
    fn three() -> Vec<(String, f64, f64)> {
        vec![
            ("Hello".to_owned(), 1.0, 2.5),
            ("Again".to_owned(), 3.0, 5.0),
            ("Third".to_owned(), 6.0, 8.0),
        ]
    }

    /// A stretch of the file from `start` to `end` shown `offset` later (ticks).
    fn span(start: i64, end: Option<i64>, offset: i64) -> disccraft_project::SubtitleSpan {
        disccraft_project::SubtitleSpan {
            start: disccraft_project::Tick(start),
            end: end.map(disccraft_project::Tick),
            offset: disccraft_project::Tick(offset),
        }
    }

    /// M6.1230: a subtitle added with a look and a picture (a pasted or duplicated subtitle clip) keeps them; a picture
    /// that is not one is refused.
    #[test]
    fn a_pasted_subtitle_keeps_its_look_and_picture() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("engine-subtitle-paste")?;
        let mut three_on = Three::new(&dir)?;
        let image = json!({
            "path": "one.png",
            "area": [72, 48, 648, 432],
            "colors": { "background": [0, 0, 255], "fill": [255, 255, 255], "outline": [0, 0, 0] },
        });
        let pasted = three_on.on(json!({
            "start": 9 * SECOND, "end": 10 * SECOND, "text": "Copy", "group": 2, "stroke": "thick",
            "align": 40, "justify": "right", "image": image,
        }));
        three_on.session.execute("subtitle.addCue", &pasted)?;
        let listed = three_on
            .session
            .execute("subtitle.cues", &three_on.on(json!({})))?;
        let cue = listed
            .get("cues")
            .and_then(|cues| cues.get(3))
            .ok_or("no copy")?;
        assert_eq!(cue.get("text"), Some(&json!("Copy")));
        assert_eq!(cue.get("group"), Some(&json!(2)));
        assert_eq!(cue.get("stroke"), Some(&json!("thick")));
        assert_eq!(cue.get("align"), Some(&json!(40)));
        assert_eq!(cue.get("justify"), Some(&json!("right")));
        assert_eq!(cue.get("image"), Some(&image));
        three_on.undo()?;
        let colors = json!({ "background": [0, 0, 0], "fill": [0, 0, 0], "outline": [0, 0, 0] });
        for bad in [
            json!({ "path": "" }),
            json!("one.png"),
            json!({ "path": "x".repeat(5000), "area": [0, 0, 1, 1], "colors": colors }),
        ] {
            let params = three_on.on(json!({ "start": 9 * SECOND, "image": bad }));
            assert!(
                three_on
                    .session
                    .execute("subtitle.addCue", &params)
                    .is_err(),
                "{params}"
            );
        }
        assert_eq!(three_on.shown(false)?, three());
        Ok(())
    }

    /// M6.1230: Ripple Delete of a subtitle clip moves the clips after it on its track up by its length, where the
    /// track shows them (a trimmed track's file times follow), and makes the timeline's times the subtitles' own when
    /// one would go where the timeline shows no part of the file (M6.1242: on a copy of the track's own when the file is
    /// on another track too); it needs the track, and one Undo puts it all back.
    #[test]
    fn a_ripple_delete_moves_the_subtitles_after_it_up() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("engine-subtitle-ripple")?;
        let mut three_on = Three::new(&dir)?;
        // Ripple Delete of "Again" (2 s): "Third" moves up 2 s.
        let gone = three_on.ripple(1)?;
        assert_eq!(gone.get("by").and_then(Value::as_i64), Some(2 * SECOND));
        let rippled = [
            ("Hello".to_owned(), 1.0, 2.5),
            ("Third".to_owned(), 4.0, 6.0),
        ];
        assert_eq!(three_on.shown(false)?, rippled);
        three_on.undo()?;
        assert_eq!(three_on.shown(true)?, three());
        // Not without the track; not one that is not there.
        let alone = json!({ "asset": three_on.asset.0, "cue": 1, "ripple": true });
        assert!(
            three_on
                .session
                .execute("subtitle.removeCue", &alone)
                .is_err()
        );
        assert!(three_on.ripple(3).is_err());

        // The video's head trimmed off up to 2.8 s: the track shows "Again" and "Third" 2 s earlier. Ripple Delete
        // of "Again" moves "Third" up to 2 s on the timeline, 4 s in the file; "Hello", cut off, stays.
        let timeline = three_on.timeline;
        three_on.show(
            timeline,
            Some(vec![span(SECOND * 28 / 10, None, -2 * SECOND)]),
        );
        let trimmed = [
            ("Again".to_owned(), 1.0, 3.0),
            ("Third".to_owned(), 4.0, 6.0),
        ];
        assert_eq!(three_on.shown(false)?, trimmed);
        three_on.ripple(1)?;
        assert_eq!(three_on.shown(false)?, [("Third".to_owned(), 2.0, 4.0)]);
        let file = [
            ("Hello".to_owned(), 1.0, 2.5),
            ("Third".to_owned(), 4.0, 6.0),
        ];
        assert_eq!(three_on.shown(true)?, file);
        three_on.undo()?;

        // The file's first 3 s at 2 s, and from 5 s on at 8 s: between 5 s and 8 s the timeline shows none of it.
        // Ripple Delete of "Hello" (1.5 s) takes "Third" (at 9 s) to 7.5 s, into that stretch.
        let apart = vec![
            span(0, Some(3 * SECOND), 2 * SECOND),
            span(5 * SECOND, None, 3 * SECOND),
        ];
        three_on.show(timeline, Some(apart.clone()));
        let shown = [
            ("Hello".to_owned(), 3.0, 4.5),
            ("Third".to_owned(), 9.0, 11.0),
        ];
        assert_eq!(three_on.shown(false)?, shown);
        // M6.1242: while another track shows the file too, the track gets a copy of its own, and the file's
        // subtitles stay as they are. (It was refused.)
        let other = three_on.other;
        three_on.show(other, Some(Vec::new()));
        three_on.ripple(0)?;
        let moved = [("Third".to_owned(), 7.5, 9.5)];
        assert_eq!(three_on.shown(false)?, moved);
        assert_eq!(three_on.shown(true)?, three());
        three_on.undo()?;
        three_on.show(other, None);
        three_on.ripple(0)?;
        assert_eq!(three_on.shown(false)?, moved);
        assert_eq!(three_on.shown(true)?, moved);
        three_on.undo()?;
        assert_eq!(three_on.shown(true)?, three());
        let spans = three_on
            .session
            .project
            .timeline(timeline)
            .and_then(|found| found.subtitles.first())
            .map(|found| found.spans.clone());
        assert_eq!(spans, Some(apart));
        Ok(())
    }

    /// The texts `params`' subtitles show.
    fn texts(session: &mut Session, params: &Value) -> Result<Vec<String>, Box<dyn Error>> {
        Ok(listed(session, params)?
            .into_iter()
            .map(|(text, _, _)| text)
            .collect())
    }

    /// `list` as owned strings.
    fn words(list: &[&str]) -> Vec<String> {
        list.iter().map(|word| (*word).to_owned()).collect()
    }

    /// M6.1242: Encore's subtitle tracks are each their own. An edit on a track whose file another track shows too (a
    /// duplicated timeline's) gives the track a copy of its own first: the subtitles as they are, named as a copied
    /// item, showing the same file (which is not changed); the other track keeps the original. One Undo takes back the
    /// edit with the copy, and the next edit on the track goes to its copy. (Clear took the subtitle off every track
    /// that showed the file, and so did Ripple Delete.)
    #[test]
    fn an_edit_gives_a_track_its_own_copy_of_a_shared_file() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("engine-subtitle-own")?;
        let mut three_on = Three::new(&dir)?;
        let (timeline, other, original) = (three_on.timeline, three_on.other, three_on.asset);
        three_on.show(other, Some(Vec::new()));
        let on_other = json!({ "asset": original.0, "timeline": other.0, "track": 0 });
        let all = words(&["Hello", "Again", "Third"]);

        // Clear "Again" on the first timeline: the other still shows it, and the file's subtitles are as they were.
        let cleared = three_on
            .session
            .execute("subtitle.removeCue", &three_on.on(json!({ "cue": 1 })))?;
        let copy = disccraft_project::AssetId(
            cleared
                .get("asset")
                .and_then(Value::as_u64)
                .ok_or("asset")?,
        );
        assert_ne!(copy, original);
        assert_eq!(three_on.asset_of(timeline), Some(copy));
        assert_eq!(three_on.asset_of(other), Some(original));
        let without = words(&["Hello", "Third"]);
        assert_eq!(three_on.track_texts()?, without);
        assert_eq!(texts(&mut three_on.session, &on_other)?, all);
        assert_eq!(three_on.shown(true)?, three());
        let assets = &three_on.session.project.assets;
        let (made, kept) = (
            assets.get(&copy).ok_or("copy")?,
            assets.get(&original).ok_or("original")?,
        );
        assert_eq!(made.name, "en 2");
        assert_eq!(made.path, kept.path);
        assert!(kept.cues.is_none(), "the original still shows the file");
        // The next edit goes to the copy.
        let typed = three_on.session.execute(
            "subtitle.setCue",
            &three_on.on(json!({ "cue": 0, "text": "Hi" })),
        )?;
        assert_eq!(typed.get("asset").and_then(Value::as_u64), Some(copy.0));
        assert_eq!(three_on.session.project.assets.len(), 2);
        assert_eq!(texts(&mut three_on.session, &on_other)?, all);
        // One Undo for each: the copy goes with the first edit.
        three_on.undo()?;
        three_on.undo()?;
        assert!(!three_on.session.project.assets.contains_key(&copy));
        assert_eq!(three_on.asset_of(timeline), Some(original));
        assert_eq!(three_on.shown(false)?, three());

        // Ripple Delete and Add on the first timeline: the other keeps the file's.
        three_on.ripple(1)?;
        let pasted = three_on.on(json!({ "start": 9 * SECOND, "text": "More" }));
        three_on.session.execute("subtitle.addCue", &pasted)?;
        assert_eq!(
            three_on.shown(false)?,
            [
                ("Hello".to_owned(), 1.0, 2.5),
                ("Third".to_owned(), 4.0, 6.0),
                ("More".to_owned(), 9.0, 11.0),
            ]
        );
        assert_eq!(listed(&mut three_on.session, &on_other)?, three());
        three_on.undo()?;
        three_on.undo()?;
        assert_eq!(three_on.session.project.assets.len(), 1);
        Ok(())
    }

    /// M6.1268: Encore's Edit ▸ Duplicate in the Timeline panel ("Duplicate Track"): a copy of the subtitle track goes
    /// after the last one, with its file, language, colour group and clips; an edit on the copy gives it a file of
    /// its own (M6.1242) and leaves the original's; one Undo takes the copy back; there is no copy of a track that is
    /// not there, nor a 33rd track.
    #[test]
    fn a_subtitle_track_is_duplicated() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("engine-subtitle-duplicate")?;
        let mut three_on = Three::new(&dir)?;
        let timeline = three_on.timeline;
        if let Some(track) = three_on
            .session
            .project
            .timeline_mut(timeline)
            .and_then(|found| found.subtitles.first_mut())
        {
            track.language = "en".to_owned();
            track.group = 2;
        }
        let duplicate = json!({ "timeline": timeline.0, "track": 0 });
        let duplicated = three_on
            .session
            .execute("timeline.duplicateSubtitleTrack", &duplicate)?;
        assert_eq!(duplicated.get("track").and_then(Value::as_u64), Some(1));
        let tracks = &three_on
            .session
            .project
            .timeline(timeline)
            .ok_or("timeline")?
            .subtitles;
        assert_eq!(tracks.len(), 2);
        assert_eq!(tracks.first(), tracks.get(1));
        // Clear "Again" on the copy: the first track still shows it.
        let on_copy =
            json!({ "asset": three_on.asset.0, "timeline": timeline.0, "track": 1, "cue": 1 });
        three_on.session.execute("subtitle.removeCue", &on_copy)?;
        assert_eq!(three_on.track_texts()?, words(&["Hello", "Again", "Third"]));
        three_on.undo()?;
        three_on.undo()?;
        let count = |three_on: &Three| {
            three_on
                .session
                .project
                .timeline(timeline)
                .map_or(0, |found| found.subtitles.len())
        };
        assert_eq!(count(&three_on), 1);
        let missing = json!({ "timeline": timeline.0, "track": 1 });
        assert!(
            three_on
                .session
                .execute("timeline.duplicateSubtitleTrack", &missing)
                .is_err()
        );
        for _ in 1..32 {
            three_on
                .session
                .execute("timeline.duplicateSubtitleTrack", &duplicate)?;
        }
        assert_eq!(count(&three_on), 32);
        assert!(
            three_on
                .session
                .execute("timeline.duplicateSubtitleTrack", &duplicate)
                .is_err()
        );
        Ok(())
    }

    /// M6.1242: a refused edit makes no copy; an edit without a track still changes the file's subtitles on every
    /// track; edited subtitles are copied as they are; of two tracks of one timeline, the one edited gets the copy.
    #[test]
    fn a_shared_file_is_copied_only_for_an_edit_on_a_track() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("engine-subtitle-own-when")?;
        let mut three_on = Three::new(&dir)?;
        let (timeline, other, original) = (three_on.timeline, three_on.other, three_on.asset);
        three_on.show(other, Some(Vec::new()));
        let on_other = json!({ "asset": original.0, "timeline": other.0, "track": 0 });
        let all = words(&["Hello", "Again", "Third"]);

        // A refused edit makes no copy.
        let bad = three_on.on(json!({ "cue": 7, "text": "x" }));
        assert!(three_on.session.execute("subtitle.setCue", &bad).is_err());
        assert_eq!(three_on.session.project.assets.len(), 1);
        // Without a track, the file's subtitles change on every track that shows it, as before.
        let everywhere = json!({ "asset": original.0, "cue": 0, "text": "Hi" });
        three_on.session.execute("subtitle.setCue", &everywhere)?;
        let edited = words(&["Hi", "Again", "Third"]);
        assert_eq!(texts(&mut three_on.session, &on_other)?, edited);
        assert_eq!(three_on.track_texts()?, edited);
        // Edited subtitles are copied as they are.
        three_on
            .session
            .execute("subtitle.removeCue", &three_on.on(json!({ "cue": 2 })))?;
        assert_eq!(three_on.track_texts()?, words(&["Hi", "Again"]));
        assert_eq!(texts(&mut three_on.session, &on_other)?, edited);
        three_on.undo()?;
        three_on.undo()?;

        // Two tracks of one timeline: the one edited gets the copy.
        three_on.show(other, None);
        let track = three_on
            .session
            .project
            .timeline(timeline)
            .and_then(|found| found.subtitles.first())
            .cloned()
            .ok_or("track")?;
        three_on
            .session
            .project
            .timeline_mut(timeline)
            .ok_or("timeline")?
            .subtitles
            .push(track);
        let second = json!({ "asset": original.0, "timeline": timeline.0, "track": 1, "cue": 0 });
        let cleared = three_on.session.execute("subtitle.removeCue", &second)?;
        let copy = cleared
            .get("asset")
            .and_then(Value::as_u64)
            .ok_or("asset")?;
        let tracks: Vec<u64> = three_on
            .session
            .project
            .timeline(timeline)
            .map(|found| found.subtitles.iter().map(|track| track.asset.0).collect())
            .unwrap_or_default();
        assert_eq!(tracks, [original.0, copy]);
        assert_eq!(three_on.track_texts()?, all);
        Ok(())
    }

    /// M6.1242: a track's own copy is saved and opened again with the project, and when the file moved, finding the
    /// original finds the copy too (it shows the same file).
    #[test]
    fn a_tracks_own_copy_is_saved_and_found_again() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("engine-subtitle-own-saved")?;
        let mut three_on = Three::new(&dir)?;
        let (timeline, other, original) = (three_on.timeline, three_on.other, three_on.asset);
        three_on.show(other, Some(Vec::new()));
        three_on
            .session
            .execute("subtitle.removeCue", &three_on.on(json!({ "cue": 1 })))?;
        let copy = three_on.asset_of(timeline).ok_or("copy")?;
        assert_ne!(copy, original);
        let saved = dir.path().join("own.dcproj");
        three_on
            .session
            .execute("file.saveAs", &json!({ "path": saved }))?;
        three_on
            .session
            .execute("file.open", &json!({ "path": saved }))?;
        assert_eq!(three_on.asset_of(timeline), Some(copy));
        assert_eq!(three_on.asset_of(other), Some(original));
        let on_other = json!({ "asset": original.0, "timeline": other.0, "track": 0 });
        assert_eq!(listed(&mut three_on.session, &on_other)?, three());
        assert_eq!(
            three_on.shown(false)?,
            [
                ("Hello".to_owned(), 1.0, 2.5),
                ("Third".to_owned(), 6.0, 8.0)
            ]
        );

        // The file moved into a folder: finding the original finds the copy too.
        let moved = dir.path().join("moved");
        std::fs::create_dir(&moved)?;
        let file = moved.join("en.srt");
        std::fs::rename(dir.path().join("en.srt"), &file)?;
        let found = three_on.session.execute(
            "asset.setPath",
            &json!({ "asset": original.0, "path": file, "others": true }),
        )?;
        assert_eq!(found.get("found"), Some(&json!([copy.0])));
        let path = std::path::absolute(&file)?.to_string_lossy().into_owned();
        for asset in [original, copy] {
            let found = three_on.session.project.assets.get(&asset).ok_or("asset")?;
            assert_eq!(found.path, path);
        }
        assert_eq!(listed(&mut three_on.session, &on_other)?, three());
        Ok(())
    }
}
