//! Build commands.

use crate::params::{opt_str, req_str};
use crate::{CommandResult, CommandSpec, Session};
use disccraft_build::{BuildOptions, OutputKind, TranscodeStatus};
use serde_json::Value;
use std::path::PathBuf;

use super::{always_enabled, object};

pub(crate) const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "build.start",
        label: "Build",
        menu: &["File"],
        shortcut: None,
        params: r#"{"output": "folder" | "iso" | "ddp" (DVD only), "path": string, "cache"?: string, "projectCache"?: bool (false: the transcodes of a saved project are kept beside the output, not beside the project), "audioLanguage"?: "ja", "fit"?: bool (true: a disc that comes out larger than the capacity is built again, at most twice, with lower rates for the video DiscCraft converts at a rate of its own, when they make it fit; the lower rates stay for the project as it is, see disc.usage's fittedBytes and disc.forgetFit)} → {"output": string, "titles": n, "chapters": n, "totalBytes": n, "seconds": n, "layerBreak": sector or null, "leftOff": [{"kind", "id", "name"}] (what is not on the disc, as nothing leads to it and it would stop the build), "otherDiscs": [string] (a folder's: the other kind's disc made before in the same folder, left as it is: a Blu-ray's BDMV and CERTIFICATE beside a DVD, a DVD's VIDEO_TS and AUDIO_TS beside a Blu-ray), "problems": [{"code", "message"}] (the errors of project.check the disc was built with all the same: a link that leads to nothing, say; ask project.check before a build to have them first; then what the build found making the titles' video that a player may not play right: timelineBitrateTooHigh, a clip DiscCraft converted at a bit rate of its own that a Blu-ray player may not have in time; and discTooLarge: the disc was made, but takes more bytes as it is written, its file system too, than the capacity the project has; and videoKeptOver: a clip's video came out over its bit rate and was not converted again to keep to it, as the cache's drive had no room for another copy of it, so the disc may be larger than estimated (its message says the bytes the drive needs free for that); a later build converts it again once the drive has the room), "fit": {"overBytes", "takenOffBytes", "bitrateBefore", "bitrateAfter"} or null (with discTooLarge: lower rates that would make it fit, what is taken off the room the titles have and the rate of the video DiscCraft converts at a rate of its own before and after, in bit/s; build again with "fit": true to have them; null for a disc that fits, and where lower rates would not make it fit: no video converted at a rate DiscCraft works out, the rates at their least; a DVD image or DDP image larger than a dual-layer DVD is not made: the build ends with an error that says its size, and "fit": true builds it again at lower rates as well when they make it fit), "fittedBytes": n (what the rates were lowered to take off the disc after a build that came out too large; 0: the usual rates), "rebuilt": n (with "fit": how many times the disc was built again at lower rates)}"#,
        enabled: always_enabled,
        run: run_build,
        journal: false,
    },
    CommandSpec {
        id: "build.transcode",
        label: "Transcode Now",
        menu: &["File", "Transcode"],
        shortcut: None,
        params: r#"{"output": "folder" | "iso" | "ddp" (DVD only), "path": string, "cache"?: string, "projectCache"?: bool (as build.start's), "asset"?: id (only the timelines that use that asset; without it, the whole project)}"#,
        enabled: always_enabled,
        run: run_transcode,
        journal: false,
    },
    CommandSpec {
        id: "build.revert",
        label: "Revert to Original",
        menu: &["File", "Transcode"],
        shortcut: None,
        params: r#"{"output": "folder" | "iso" | "ddp" (DVD only), "path": string, "cache"?: string, "projectCache"?: bool (as build.start's), "asset": id, or "assets": [id] (several at once, as Encore's of the assets chosen: the rates are worked out once)} → {"removed": the number of files removed}"#,
        enabled: always_enabled,
        run: run_revert,
        journal: false,
    },
    CommandSpec {
        id: "asset.transcodeStatus",
        label: "Asset Transcode Status",
        menu: &["Assets"],
        shortcut: None,
        params: r#"{"output"?: "folder" | "iso" | "ddp", "path"?: string, "projectCache"?: bool (as build.start's)} → {"assets": [{"asset": id, "status", "madeAgain": bool ("untranscoded" only as the build takes away the HD video that cache has of it, over its bit rate, and encodes it again in its place: a build's room counts none of it), "otherKind": bool (transcoded for the other kind of disc: in the saved project's cache for it, or located), "fits", "fitsDvd", "fitsBluray", "dvdReason", "soundReason": {"code": "dolbyDigitalChanges", "message", "timecode", "from", "to": {"channels": "2.0" | "5.1" | "1+1"…, "kbps", "sampleRate"}} | null (why its Dolby Digital is converted rather than going on as it is: it changes its form where a title plays it, first at that time of the file)}], "takenOutBytes": n (what that build makes in its cache and is not there yet, but for the titles a Blu-ray encodes itself: what it takes out of the videos that go on a DVD as they are, the videos it converts for a DVD (each whole and once) and joins for its titles, the sound it converts, joins, cuts, moves and takes out of its files, and the moving menus; 0 without "path")}"#,
        enabled: always_enabled,
        run: run_transcode_status,
        journal: false,
    },
    CommandSpec {
        id: "slideshow.renderStatus",
        label: "Slideshow Render Status",
        menu: &["File", "Render"],
        shortcut: None,
        params: r#"{"output"?: "folder" | "iso" | "ddp", "path"?: string, "projectCache"?: bool (as build.start's)} → {"slideshows": [{"slideshow": id, "rendered": bool (in that build's cache for the show as it is now: File ▸ Render ▸ Slideshow, or a build; false without "path"), "slides": [bool] (each slide's tile: its Pan & Zoom and the transitions into and out of it rendered there)}]}"#,
        enabled: always_enabled,
        run: run_render_status,
        journal: false,
    },
];

/// The build the status commands speak of, when they are given its output (`output` and `path`): where its cache is.
fn status_options(session: &Session, params: &Value) -> Result<Option<BuildOptions>, String> {
    let Some(path) = opt_str(params, "path")?.filter(|path| !path.trim().is_empty()) else {
        return Ok(None);
    };
    let output =
        parse_output(&opt_str(params, "output")?.unwrap_or_default()).unwrap_or(OutputKind::Folder);
    Ok(Some(BuildOptions {
        output,
        path: PathBuf::from(path),
        cache: None,
        audio_language: None,
        project_cache: project_cache(session, params)?,
    }))
}

/// M6.1290: whether each slideshow is rendered into the cache of the build given (`output` and `path`), for the show as it
/// is now; M6.1300: and each slide's tile, Encore's red or green line over the tiles of its slides that have a transition
/// out of them or Pan & Zoom.
fn run_render_status(session: &mut Session, params: &Value) -> CommandResult {
    let shows = match status_options(session, params)? {
        Some(options) => disccraft_build::rendered_slideshows(&session.project, &options),
        None => (session.project.slideshows.iter())
            .map(|(id, show)| (*id, disccraft_build::RenderedShow::not(show)))
            .collect(),
    };
    let shows = shows
        .into_iter()
        .map(|(show, rendered)| {
            object(&[
                ("slideshow", Value::from(show)),
                ("rendered", Value::from(rendered.whole)),
                // M6.1300: each slide's tile (Encore's line over it).
                ("slides", Value::from(rendered.slides)),
            ])
        })
        .collect();
    Ok(object(&[("slideshows", Value::Array(shows))]))
}

/// Every asset's transcode status. With the build output (`output` and `path`), transcodes already in that
/// build's cache are reported as `"transcoded"`.
fn run_transcode_status(session: &mut Session, params: &Value) -> CommandResult {
    // M6.1431: of the files as they are now, each looked at once, and what each asset's clips make of its file found once
    // for the three questions of each asset.
    let _look = disccraft_transcode::OneLook::new();
    let _same = disccraft_dvd::ProjectLook::new(&session.project);
    let options = status_options(session, params)?;
    // Only an existing cache counts: checking it means probing every timeline for the bitrate budget.
    let cache = (options.as_ref())
        .map(disccraft_build::cache_dir)
        .filter(|dir| dir.is_dir());
    // M6.1478: for the window's check of the room before a build, worked out here off its thread (it reads the files).
    let taken_out = (options.as_ref()).map_or(0, |options| {
        disccraft_build::room::taken_out(&session.project, options)
    });
    let states = disccraft_build::transcode_states(&session.project, cache.as_deref());
    // M6.1798: and for the other kind of disc, whose transcodes a saved project keeps beside its own. (After this kind's:
    // the look keeps the project as it was rated last.)
    let other = disccraft_build::transcoded_for_other_kind(
        &session.project,
        other_kinds_cache(session, params)?.as_deref(),
    );
    let assets = (states.status.iter())
        .map(|(&asset, &status)| {
            object(&[
                ("asset", Value::from(asset.0)),
                ("status", Value::from(status_name(status))),
                // M6.1711: made again in its place (the window's check of the room before a build counts none of it).
                ("madeAgain", Value::from(states.made_again.contains(&asset))),
                ("otherKind", Value::from(other.contains(&asset))),
                // A video that fits the disc as it is (whether or not a preset of its own transcodes it).
                (
                    "fits",
                    Value::from(disccraft_build::video_fits_as_is(&session.project, asset)),
                ),
                // And on each kind of disc (for the column of the other kind).
                (
                    "fitsDvd",
                    Value::from(disccraft_build::video_fits_disc(
                        &session.project,
                        asset,
                        disccraft_project::DiscKind::Dvd,
                    )),
                ),
                (
                    "fitsBluray",
                    Value::from(disccraft_build::video_fits_disc(
                        &session.project,
                        asset,
                        disccraft_project::DiscKind::BluRay,
                    )),
                ),
                // Why MPEG-2 that a DVD would take by its first pictures is converted for one (M6.1033).
                ("dvdReason", dvd_reason(&session.project, asset)),
                // M6.1769: why its Dolby Digital is converted rather than going on as it is.
                ("soundReason", sound_reason(&session.project, asset)),
            ])
        })
        .collect();
    Ok(object(&[
        ("assets", Value::Array(assets)),
        ("takenOutBytes", Value::from(taken_out)),
    ]))
}

/// `{"code", "message"}` of what keeps a video that is otherwise a DVD's from going on one as it is, for `"longGop"` with
/// the GOP's `"frames"`, the `"timecode"` it starts at in the file and the `"most"` frames a DVD allows; null when nothing
/// does, or it is other video.
fn dvd_reason(project: &disccraft_project::Project, asset: disccraft_project::AssetId) -> Value {
    let Some(reason) = disccraft_build::dvd_mismatch(project, asset) else {
        return Value::Null;
    };
    let mut fields = vec![
        ("code", Value::from(reason.code())),
        ("message", Value::from(reason.to_string())),
    ];
    if let disccraft_build::DvdMisfit::LongGop(gop) = reason {
        let start = project.settings.frame_rate().tick_of(gop.start);
        let timecode = disccraft_project::format_time(start, &project.settings);
        fields.extend([
            ("frames", Value::from(gop.frames())),
            ("timecode", Value::from(timecode)),
            ("most", Value::from(gop.most_frames())),
        ]);
    }
    object(&fields)
}

/// M6.1769: `{"code": "dolbyDigitalChanges", "message", "timecode", "from", "to"}` of the Dolby Digital of the asset's file
/// that changes its form where a title plays it (a program or transport stream's, an AC-3 file's), which is converted into
/// one rather than going on the disc as it is: the `"timecode"` of the file it first changes at, and the forms before and after
/// it (`{"channels", "kbps", "sampleRate"}`); null when it does not.
fn sound_reason(project: &disccraft_project::Project, asset: disccraft_project::AssetId) -> Value {
    let Some(change) = disccraft_build::ac3_change(project, asset) else {
        return Value::Null;
    };
    let rate = project.settings.frame_rate();
    let frame = (change.seconds.max(0.0) * rate.as_f64()).round() as i64;
    let timecode = disccraft_project::format_time(rate.tick_of(frame), &project.settings);
    let form = |form: disccraft_build::Ac3Form| {
        object(&[
            ("channels", Value::from(form.layout())),
            ("kbps", Value::from(form.kbps)),
            ("sampleRate", Value::from(form.sample_rate)),
        ])
    };
    let told = |form: disccraft_build::Ac3Form| {
        format!(
            "{} channels at {} kbit/s and {} Hz",
            form.layout(),
            form.kbps,
            form.sample_rate
        )
    };
    let message = format!(
        "its Dolby Digital changes from {} to {} at {timecode} of the file: it is converted into one form",
        told(change.from),
        told(change.to)
    );
    object(&[
        ("code", Value::from("dolbyDigitalChanges")),
        ("message", Value::from(message)),
        ("timecode", Value::from(timecode)),
        ("from", form(change.from)),
        ("to", form(change.to)),
    ])
}

/// The system's language as ISO 639-1 (`ja` from `ja_JP.UTF-8`), from the usual environment variables, as the GUI
/// starts its display language; `None` when none says (Windows sets none of them).
fn system_language() -> Option<String> {
    ["LC_ALL", "LC_MESSAGES", "LANG"]
        .iter()
        .find_map(|variable| {
            let value = std::env::var(variable).ok()?;
            let primary = value
                .split(['-', '_', '.', '@'])
                .next()?
                .to_ascii_lowercase();
            (primary.len() == 2 && primary.bytes().all(|b| b.is_ascii_lowercase()))
                .then_some(primary)
        })
}

fn status_name(status: TranscodeStatus) -> &'static str {
    match status {
        TranscodeStatus::NotApplicable => "n/a",
        TranscodeStatus::Unneeded => "unneeded",
        TranscodeStatus::Untranscoded => "untranscoded",
        TranscodeStatus::Transcoded => "transcoded",
    }
}

/// M6.633: the cache of the session's project when it is saved (beside its file), for the build's transcodes; `None`
/// for a project not saved yet (its cache is beside the output), and with `"projectCache": false` (M6.1132: an agent
/// that may not write beside the project).
fn project_cache(session: &Session, params: &Value) -> Result<Option<PathBuf>, String> {
    if crate::params::opt_bool(params, "projectCache")? == Some(false) {
        return Ok(None);
    }
    Ok(session
        .path
        .as_deref()
        .map(|file| disccraft_build::project_cache_dir(file, session.project.settings.kind)))
}

/// M6.1798: [`project_cache`] of the other kind of disc.
fn other_kinds_cache(session: &Session, params: &Value) -> Result<Option<PathBuf>, String> {
    let kind = session.project.settings.kind.other();
    let own = project_cache(session, params)?;
    Ok((own.and(session.path.as_deref()))
        .map(|file| disccraft_build::project_cache_dir(file, kind)))
}

/// M6.1658: while it is kept, the estimates count a slideshow rendered into the session's cache (the project's, beside its
/// file; one not saved yet, beside the output it was built to) as large as its pictures came out.
pub(super) fn shows_in(session: &Session) -> disccraft_dvd::ShowsIn {
    let cache = project_cache(session, &Value::Null)
        .ok()
        .flatten()
        .or_else(|| session.unsaved_cache.clone());
    disccraft_dvd::ShowsIn::new(cache.as_deref())
}

/// M6.1356: a project not saved yet keeps its transcodes beside the output, which its first save takes along
/// ([`Session::unsaved_cache`]); not a cache named for builds to share.
fn note_unsaved_cache(session: &mut Session, options: &BuildOptions) {
    if session.path.is_none() && options.cache.is_none() && options.project_cache.is_none() {
        session.unsaved_cache = Some(disccraft_build::output_cache_dir(options));
    }
}

/// The build a transcode command speaks of: where it writes, and so where its cache is.
fn transcode_options(session: &Session, params: &Value) -> Result<BuildOptions, String> {
    let output = parse_output(&req_str(params, "output")?)?;
    Ok(BuildOptions {
        output,
        path: PathBuf::from(req_str(params, "path")?),
        cache: opt_str(params, "cache")?
            .filter(|cache| !cache.trim().is_empty())
            .map(PathBuf::from),
        audio_language: opt_str(params, "audioLanguage")?
            .filter(|code| !code.trim().is_empty())
            .or_else(system_language),
        project_cache: project_cache(session, params)?,
    })
}

/// Encore's Transcode Now: makes the build's transcodes (of one asset's timelines, or all) without writing a disc.
fn run_transcode(session: &mut Session, params: &Value) -> CommandResult {
    let options = transcode_options(session, params)?;
    note_unsaved_cache(session, &options);
    let asset = crate::params::opt_u64(params, "asset")?.map(disccraft_project::AssetId);
    let started = std::time::Instant::now();
    disccraft_build::transcode_now(&session.project, &options, asset, &mut |_, _| {})?;
    Ok(object(&[(
        "seconds",
        Value::from(started.elapsed().as_secs_f64()),
    )]))
}

/// Encore's Revert to Original: takes an asset's transcodes out of the build's cache.
fn run_revert(session: &mut Session, params: &Value) -> CommandResult {
    let options = transcode_options(session, params)?;
    // (M6.1722: or several at once.)
    let assets = match crate::params::opt_value(params, "assets") {
        Some(listed) => {
            let error = || "parameter \"assets\" must be an array of asset ids".to_string();
            let listed = listed.as_array().ok_or_else(error)?;
            let ids = listed
                .iter()
                .map(|id| id.as_u64().map(disccraft_project::AssetId));
            ids.collect::<Option<Vec<_>>>().ok_or_else(error)?
        }
        None => vec![disccraft_project::AssetId(crate::params::req_u64(
            params, "asset",
        )?)],
    };
    let removed = disccraft_build::revert_to_original_of(&session.project, &options, &assets)?;
    Ok(object(&[("removed", Value::from(removed as u64))]))
}

fn run_build(session: &mut Session, params: &Value) -> CommandResult {
    let output_text = req_str(params, "output")?;
    let output = parse_output(&output_text)?;
    let path = PathBuf::from(req_str(params, "path")?);
    let cache = crate::params::opt_str(params, "cache")?
        .filter(|cache| !cache.trim().is_empty())
        .map(PathBuf::from);
    // The language of audio without its own, when the project names none: the one given, else the system's.
    let audio_language = crate::params::opt_str(params, "audioLanguage")?
        .filter(|code| !code.trim().is_empty())
        .or_else(system_language);
    let options = BuildOptions {
        output,
        path,
        cache,
        audio_language,
        project_cache: project_cache(session, params)?,
    };
    note_unsaved_cache(session, &options);

    // M6.1616: a disc that does not fit, built again at lower rates when they make it fit (the window's Build Again to
    // Fit), at most twice; M6.1633: and a DVD image larger than two layers, which is not made.
    let most = if crate::params::opt_bool(params, "fit")? == Some(true) {
        2
    } else {
        0
    };
    let (report, rebuilt) =
        disccraft_build::build_to_fit(&session.project, &options, most, &mut |_, _| {})?;
    // M6.515: a DVD image's layer break goes into the project (saved with it).
    if output == OutputKind::Iso
        && session.project.settings.kind == disccraft_project::DiscKind::Dvd
    {
        session.note_built_image(
            &report.output,
            report.total_bytes,
            report.layer_break.as_ref(),
        );
    }
    let titles =
        u64::try_from(report.titles).map_err(|_| "title count is too large".to_string())?;
    let chapters =
        u64::try_from(report.chapters).map_err(|_| "chapter count is too large".to_string())?;

    Ok(object(&[
        (
            "output",
            Value::String(report.output.to_string_lossy().into_owned()),
        ),
        ("titles", Value::from(titles)),
        ("chapters", Value::from(chapters)),
        ("totalBytes", Value::from(report.total_bytes)),
        ("seconds", Value::from(report.seconds)),
        (
            "layerBreak",
            report
                .layer_break
                .as_ref()
                .map_or(Value::Null, |found| Value::from(found.sector)),
        ),
        (
            "layerBreakDetail",
            report
                .layer_break
                .as_ref()
                .map_or(Value::Null, layer_break_json),
        ),
        (
            "leftOff",
            Value::Array(report.left_off.iter().map(left_off_json).collect()),
        ),
        // M6.1532.
        (
            "otherDiscs",
            Value::Array(
                (report.other_discs.iter())
                    .map(|folder| Value::String(folder.to_string_lossy().into_owned()))
                    .collect(),
            ),
        ),
        (
            "problems",
            Value::Array(built_with(&session.project, &report)),
        ),
        // M6.1616.
        ("fit", report.fit.as_ref().map_or(Value::Null, fit_json)),
        ("fittedBytes", Value::from(report.fitted_bytes)),
        ("rebuilt", Value::from(rebuilt)),
    ]))
}

/// M6.1616: lower rates that would make a disc that came out too large fit, as `build.start` says them.
fn fit_json(fit: &disccraft_dvd::DiscFit) -> Value {
    object(&[
        ("overBytes", Value::from(fit.over_bytes)),
        ("takenOffBytes", Value::from(fit.taken_off)),
        ("bitrateBefore", Value::from(fit.bitrate_before)),
        ("bitrateAfter", Value::from(fit.bitrate_after)),
    ])
}

/// M6.1375: the errors of the project's check a disc was built with all the same, as the window's Ignore and Continue
/// builds it (a link that leads to nothing, a button outside the frame), as `project.check` has them. M6.1398: then what
/// the build found when it made the titles' video, which `project.check` cannot tell before (a clip DiscCraft converted at
/// a bit rate it worked out itself that a player may not have in time: `timelineBitrateTooHigh`). M6.1569: and that the disc
/// came out larger than the project's holds (`discTooLarge`). M6.1679: and a clip's video kept over its bit rate for want
/// of room (`videoKeptOver`).
fn built_with(
    project: &disccraft_project::Project,
    report: &disccraft_build::BuildReport,
) -> Vec<Value> {
    let built = disccraft_dvd::without(project, &report.left_off);
    let errors = built.check().into_iter();
    let errors = errors.filter(|problem| problem.severity == disccraft_project::Severity::Error);
    errors
        .chain(report.warnings.iter().cloned())
        .map(|problem| {
            object(&[
                ("code", Value::from(problem.code)),
                ("message", Value::from(problem.message)),
            ])
        })
        .collect()
}

/// M6.1143: an item a build leaves off the disc, as nothing leads to it and it would stop the build.
pub(super) fn left_off_json(left: &disccraft_build::LeftOff) -> Value {
    use disccraft_build::StopItem;
    let (kind, id) = match left.item {
        StopItem::Timeline(id) => ("timeline", id.0),
        StopItem::Slideshow(id) => ("slideshow", id),
        StopItem::Menu(id) => ("menu", id.0),
        StopItem::Asset(id) => ("asset", id.0),
        StopItem::Disc => ("disc", 0),
    };
    object(&[
        ("kind", Value::from(kind)),
        ("id", Value::from(id)),
        ("name", Value::from(left.name.clone())),
    ])
}

/// The layer break as read back from the image: the sectors, the mode, where it is and whether it is where asked.
fn layer_break_json(found: &disccraft_build::LayerBreak) -> Value {
    let place = found.place.as_ref().map_or(Value::Null, |place| {
        object(&[
            ("timeline", Value::from(place.timeline)),
            ("title", Value::from(place.title)),
            ("vts", Value::from(place.vts)),
            ("cell", Value::from(place.cell)),
            ("time90k", Value::from(place.time_90k)),
            (
                "milliseconds",
                Value::from(disccraft_build::millis(place.time_90k)),
            ),
        ])
    });
    object(&[
        ("sector", Value::from(found.sector)),
        ("totalSectors", Value::from(found.total_sectors)),
        ("layer0Sectors", Value::from(found.sector)),
        ("layer1Sectors", Value::from(found.layer1_sectors())),
        ("manual", Value::from(found.manual)),
        ("place", place),
        (
            "requested90k",
            found.requested_90k.map_or(Value::Null, Value::from),
        ),
        (
            "asRequested",
            found.as_requested().map_or(Value::Null, Value::from),
        ),
    ])
}

fn parse_output(text: &str) -> Result<OutputKind, String> {
    match text {
        "folder" | "dvdFolder" => Ok(OutputKind::Folder),
        "iso" => Ok(OutputKind::Iso),
        "ddp" => Ok(OutputKind::Ddp),
        _ => Err(format!("unknown build output: {text}")),
    }
}

#[cfg(test)]
mod tests {
    use crate::Session;
    use serde_json::{Map, Value};
    use std::error::Error;

    fn object(entries: &[(&str, Value)]) -> Value {
        let mut map = Map::new();
        for (key, value) in entries {
            map.insert((*key).to_string(), (*value).clone());
        }
        Value::Object(map)
    }

    #[test]
    fn build_start_on_empty_project_fails() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let path = std::env::temp_dir().join(format!(
            "disccraft-engine-build-empty-{}",
            std::process::id()
        ));

        let params = object(&[
            ("output", Value::String("folder".to_string())),
            ("path", Value::String(path.to_string_lossy().into_owned())),
        ]);

        match session.execute("build.start", &params) {
            Ok(_) => Err("expected build failure".to_string().into()),
            Err(message) => {
                if message.is_empty() {
                    Err("expected non-empty build error".to_string().into())
                } else {
                    Ok(())
                }
            }
        }
    }
    #[test]
    fn transcode_status_lists_every_asset() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let _ = session
            .project
            .add_asset(std::path::Path::new("movie.mp4"))?;
        let _ = session
            .project
            .add_asset(std::path::Path::new("cover.png"))?;

        let result = session.execute("asset.transcodeStatus", &object(&[]))?;
        let statuses: Vec<&str> = result
            .get("assets")
            .and_then(Value::as_array)
            .ok_or("missing assets")?
            .iter()
            .filter_map(|entry| entry.get("status").and_then(Value::as_str))
            .collect();
        assert_eq!(statuses, ["untranscoded", "n/a"]);
        // M6.1711: none made again in its place, without a cache.
        let again: Vec<Option<bool>> = (result.get("assets").and_then(Value::as_array))
            .ok_or("missing assets")?
            .iter()
            .map(|entry| entry.get("madeAgain").and_then(Value::as_bool))
            .collect();
        assert_eq!(again, [Some(false), Some(false)]);
        Ok(())
    }

    /// M6.1290: every slideshow is listed; none is rendered into a build's cache that is not there. M6.1300: nor any of
    /// its slides' tiles.
    #[test]
    fn render_status_lists_every_slideshow() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-render-status")?;
        let picture = dir.join("slide.png");
        std::fs::write(
            &picture,
            disccraft_test_support::pictures::stored_png(16, 16, [10, 20, 30]),
        )?;
        let mut session = Session::new();
        let shows = [
            session.project.add_slideshow(None)?,
            session.project.add_slideshow(None)?,
        ];
        let asset = session.project.add_asset(&picture)?;
        for _ in 0..2 {
            session
                .project
                .add_slide(shows[1], asset, disccraft_project::Tick(254_016_000_000))?;
        }
        let shows_of = |result: &Value| -> Vec<(u64, bool, Vec<bool>)> {
            let listed = result.get("slideshows").and_then(Value::as_array);
            listed
                .into_iter()
                .flatten()
                .filter_map(|entry| {
                    let show = entry.get("slideshow").and_then(Value::as_u64)?;
                    let slides = entry.get("slides").and_then(Value::as_array)?;
                    let slides = slides.iter().filter_map(Value::as_bool).collect();
                    Some((
                        show,
                        entry.get("rendered").and_then(Value::as_bool)?,
                        slides,
                    ))
                })
                .collect()
        };
        let none = vec![(shows[0], false, vec![]), (shows[1], false, vec![false; 2])];
        let result = session.execute("slideshow.renderStatus", &object(&[]))?;
        assert_eq!(shows_of(&result), none);
        let params = json!({ "output": "folder", "path": dir.join("disc") });
        let result = session.execute("slideshow.renderStatus", &params)?;
        assert_eq!(shows_of(&result), none);
        Ok(())
    }

    /// M6.1532: a DVD built in the folder of a Blu-ray made before names that disc's folders in `otherDiscs`, which the
    /// build leaves as they are, and the preview of the folder opens the DVD; one built in a folder of its own names none.
    #[test]
    fn a_build_names_the_other_disc_it_leaves() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-other-discs")?;
        let picture = dir.join("slide.png");
        std::fs::write(
            &picture,
            disccraft_test_support::pictures::stored_png(16, 16, [10, 20, 30]),
        )?;
        let mut session = Session::new();
        let show = session.project.add_slideshow(None)?;
        let asset = session.project.add_asset(&picture)?;
        session
            .project
            .add_slide(show, asset, disccraft_project::Tick(254_016_000_000))?;
        let disc = dir.join("disc");
        std::fs::create_dir_all(disc.join("BDMV"))?;
        std::fs::write(disc.join("BDMV").join("index.bdmv"), b"INDX0200")?;
        std::fs::create_dir_all(disc.join("CERTIFICATE"))?;
        let others = |result: &Value| -> Vec<String> {
            let listed = result.get("otherDiscs").and_then(Value::as_array);
            let listed = listed.into_iter().flatten();
            listed
                .filter_map(Value::as_str)
                .map(str::to_owned)
                .collect()
        };
        let result =
            session.execute("build.start", &json!({ "output": "folder", "path": disc }))?;
        let names = [disc.join("BDMV"), disc.join("CERTIFICATE")];
        let names = names.map(|folder| folder.to_string_lossy().into_owned());
        assert_eq!(others(&result), names);
        assert!(disc.join("VIDEO_TS").join("VIDEO_TS.IFO").is_file());
        assert_eq!(
            std::fs::read(disc.join("BDMV").join("index.bdmv"))?,
            b"INDX0200"
        );
        // The preview of the folder opens the DVD, the project's kind (it took the Blu-ray, which cannot be read here).
        let opened = session.execute("preview.open", &json!({ "path": disc }));
        assert!(opened.is_ok(), "{opened:?}");
        session.execute("preview.close", &json!({}))?;
        let alone = dir.join("alone");
        let result =
            session.execute("build.start", &json!({ "output": "folder", "path": alone }))?;
        assert!(result.get("otherDiscs").is_some_and(Value::is_array));
        assert!(others(&result).is_empty());
        Ok(())
    }

    /// M6.1569: a disc that came out larger than the project's capacity is made, and `problems` says so with both sizes; one
    /// that fits has no such problem.
    #[test]
    fn a_build_says_that_the_disc_is_too_large() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-too-large")?;
        let mut session = Session::new();
        let picture = dir.join("slide.png");
        std::fs::write(
            &picture,
            disccraft_test_support::pictures::stored_png(16, 16, [10, 20, 30]),
        )?;
        let show = session.project.add_slideshow(None)?;
        let asset = session.project.add_asset(&picture)?;
        let second = disccraft_project::Tick(254_016_000_000);
        session.project.add_slide(show, asset, second)?;
        // (A file beside the video, so that the disc takes more than the least capacity there is.)
        let rom = dir.join("rom");
        std::fs::create_dir_all(&rom)?;
        std::fs::write(rom.join("booklet.pdf"), vec![b'a'; 400_000])?;
        session.project.settings.rom_content = Some(rom.to_string_lossy().into_owned());
        for (capacity, large) in [
            (json!("dvd5"), false),
            (json!({ "custom": { "bytes": 1_000_000 } }), true),
        ] {
            session.execute("disc.setCapacity", &json!({ "capacity": capacity }))?;
            let path = dir.join(format!("{large}.iso"));
            let result =
                session.execute("build.start", &json!({ "output": "iso", "path": path }))?;
            let bytes = std::fs::metadata(&path)?.len();
            let problems = result.get("problems").and_then(Value::as_array);
            let found = problems.into_iter().flatten().find(|problem| {
                problem.get("code").and_then(Value::as_str) == Some("discTooLarge")
            });
            let message = found.and_then(|problem| problem.get("message")?.as_str());
            assert_eq!(message.is_some(), large, "{bytes}: {result}");
            if let Some(message) = message {
                assert!(message.contains(&bytes.to_string()), "{message}");
                assert!(message.contains("1000000 bytes"), "{message}");
            }
        }
        Ok(())
    }

    /// M6.636: Save As to another name or folder takes the project's transcodes along.
    #[test]
    fn save_as_takes_the_cache_along() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-cache-along")?;
        let mut session = Session::new();
        session.execute("file.saveAs", &json!({ "path": dir.join("Trip.dcproj") }))?;
        let kept = dir.join("Trip.cache").join("DVD").join("aaaa.m2v");
        std::fs::create_dir_all(kept.parent().ok_or("parent")?)?;
        std::fs::write(&kept, b"m2v")?;
        let new = dir.join("later").join("Journey.dcproj");
        std::fs::create_dir_all(new.parent().ok_or("parent")?)?;
        session.execute("file.saveAs", &json!({ "path": new }))?;
        assert!(!kept.exists());
        assert!(
            dir.join("later")
                .join("Journey.cache")
                .join("DVD")
                .join("aaaa.m2v")
                .is_file()
        );
        assert_eq!(
            super::project_cache(&session, &Value::Null)?,
            Some(dir.join("later").join("Journey.cache").join("DVD"))
        );
        Ok(())
    }

    /// M6.1356: the first `file.save` / `file.saveAs` takes the transcodes the builds and Transcode Now of the project
    /// not saved yet kept beside their output into its own cache, as the window's first save does (M6.636): the next
    /// build of the saved project converted everything again. Not with `"moveCache": false`, not a cache named for
    /// builds to share, and only at the first save (a new project starts afresh).
    #[test]
    fn the_first_save_takes_the_transcodes_beside_the_output() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let dir = disccraft_test_support::TempDir::new("engine-first-save-cache")?;
        let kept = |folder: &std::path::Path| -> Result<std::path::PathBuf, Box<dyn Error>> {
            let file = folder.join("disccraft-cache").join("aaaa.m2v");
            std::fs::create_dir_all(file.parent().ok_or("parent")?)?;
            std::fs::write(&file, b"m2v")?;
            Ok(file)
        };
        for (command, output) in [("build.start", "folder"), ("build.transcode", "iso")] {
            let mut session = Session::new();
            let name = format!("{output}-{}", command.len());
            let path = match output {
                "folder" => dir.join(&name).join("disc"),
                _ => dir.join(&name).join("disc.iso"),
            };
            // (An empty project builds nothing; what counts is where its transcodes go.)
            let _ = session.execute(command, &json!({ "output": output, "path": path }));
            let options = disccraft_build::BuildOptions {
                output: super::parse_output(output)?,
                path: path.clone(),
                cache: None,
                audio_language: None,
                project_cache: None,
            };
            let beside = disccraft_build::output_cache_dir(&options);
            assert_eq!(session.unsaved_cache(), Some(beside.as_path()));
            let file = kept(beside.parent().ok_or("parent")?)?;
            let saved = dir.join(&name).join("Trip.dcproj");
            session.execute("file.saveAs", &json!({ "path": saved }))?;
            assert!(!file.exists(), "{command}");
            let own = dir
                .join(&name)
                .join("Trip.cache")
                .join("DVD")
                .join("aaaa.m2v");
            assert!(own.is_file(), "{command}");
            assert_eq!(session.unsaved_cache(), None);
        }
        // Told to leave them, or a cache named for builds to share: they stay.
        for (params, shared) in [(json!({ "moveCache": false }), false), (json!({}), true)] {
            let mut session = Session::new();
            let folder = dir.join(format!("stays-{shared}"));
            let shared_cache = folder.join("shared");
            let mut build = json!({ "output": "folder", "path": folder.join("disc") });
            if shared {
                build["cache"] = json!(shared_cache);
            }
            let _ = session.execute("build.start", &build);
            let file = if shared {
                std::fs::create_dir_all(&shared_cache)?;
                let file = shared_cache.join("aaaa.m2v");
                std::fs::write(&file, b"m2v")?;
                file
            } else {
                kept(&folder.join("disc"))?
            };
            let mut params = params;
            params["path"] = json!(folder.join("Trip.dcproj"));
            session.execute("file.saveAs", &params)?;
            assert!(file.is_file(), "{params}");
            assert!(!folder.join("Trip.cache").exists(), "{params}");
        }
        // A new project after a build forgets where that build kept its transcodes.
        let mut session = Session::new();
        let folder = dir.join("new");
        let _ = session.execute(
            "build.start",
            &json!({ "output": "folder", "path": folder.join("disc") }),
        );
        let file = kept(&folder.join("disc"))?;
        session.execute("file.new", &json!({ "kind": "dvd", "standard": "ntsc" }))?;
        session.execute(
            "file.saveAs",
            &json!({ "path": folder.join("Trip.dcproj") }),
        )?;
        assert!(file.is_file());
        Ok(())
    }

    /// M6.633: a saved project's build keeps its transcodes beside the project file, so the output gets only the
    /// disc image; a project not saved yet keeps them beside the output. Uses the tests' video, made without ffmpeg
    /// (M6.1617: the one the Blu-ray tests make, when it was there).
    #[test]
    fn a_saved_projects_image_is_alone_in_its_folder() -> Result<(), Box<dyn Error>> {
        use disccraft_project::Link;
        use serde_json::json;
        let videos = disccraft_test_support::TempDir::new("engine-project-cache-video")?;
        let video = videos.join("video.m2v");
        disccraft_test_support::made::video(&video)?;
        let dir = disccraft_test_support::TempDir::new("engine-project-cache")?;
        let mut session = Session::new();
        let asset = session.project.add_asset(&video)?;
        let timeline = session.project.add_timeline(asset, None)?;
        session.project.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        let names = |folder: &std::path::Path| -> Result<Vec<String>, Box<dyn Error>> {
            let mut names = std::fs::read_dir(folder)?
                .map(|entry| entry.map(|entry| entry.file_name().to_string_lossy().into_owned()))
                .collect::<Result<Vec<_>, _>>()?;
            names.sort();
            Ok(names)
        };
        // Not saved yet: the cache is beside the output, as before (this video needs no transcode: none is left).
        let unsaved = dir.join("unsaved");
        session.execute(
            "build.start",
            &json!({ "output": "iso", "path": unsaved.join("disc.iso") }),
        )?;
        assert!(names(&unsaved)?.contains(&"disc.iso".to_string()));
        assert_eq!(super::project_cache(&session, &Value::Null)?, None);

        session.execute("file.saveAs", &json!({ "path": dir.join("Trip.dcproj") }))?;
        let out = dir.join("out");
        session.execute(
            "build.start",
            &json!({ "output": "iso", "path": out.join("disc.iso") }),
        )?;
        assert_eq!(names(&out)?, ["disc.iso"]);
        // The cache the build used (empty here: this video needs no transcode).
        assert_eq!(
            super::project_cache(&session, &Value::Null)?,
            Some(dir.join("Trip.cache").join("DVD"))
        );
        // The status the Project panel shows reads the same cache.
        let status = session.execute(
            "asset.transcodeStatus",
            &json!({ "output": "iso", "path": out.join("disc.iso") }),
        )?;
        assert!(status.get("assets").and_then(Value::as_array).is_some());
        Ok(())
    }
}
