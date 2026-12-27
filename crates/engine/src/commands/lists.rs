//! Slideshow and playlist commands.

use crate::params::{
    opt_str, opt_u64, opt_value, req_link, req_str, req_u64, req_usize, time_param, with_streams,
};
use crate::{CommandResult, CommandSpec, Session};
use disccraft_project::{
    AssetId, LinkStreams, PlaylistItem, SlideAttributes, SlideEffect, SlidePan, SlideScale,
    SlideTransition, SlideZoom, Tick, TimelineId, TransitionAntiAliasing, TransitionDirection,
    TransitionKind, TransitionOptions,
};
use serde::Serialize;
use serde_json::Value;

use super::{always_enabled, empty_object, object};

/// Maximum playlist items accepted by create.
const MAX_PLAYLIST_ITEMS: usize = 99;

/// Slideshow and playlist commands.
pub(crate) const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "slideshow.import",
        label: "Import as Slideshow",
        menu: &["File", "Import"],
        shortcut: None,
        params: r#"{"paths": [string]}"#,
        enabled: always_enabled,
        run: run_import_slideshow,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.create",
        label: "Create Slideshow",
        menu: &["Slideshow"],
        shortcut: None,
        params: r#"{"name"?: string, "slideSeconds"?: number, "assets"?: [id] (what the Project panel has chosen, as Encore's New ▸ Slideshow: the pictures become the slides and the sounds the audio, each in the order of their names, other kinds are left out, and the show is named after the first picture, else the first sound)}"#,
        enabled: always_enabled,
        run: run_create_slideshow,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.addSlide",
        label: "Add Slide",
        menu: &["Slideshow"],
        shortcut: None,
        params: r#"{"slideshow": id, "asset": id, "seconds"?: number}"#,
        enabled: always_enabled,
        run: run_add_slide,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.addSlides",
        label: "Add Slides",
        menu: &["Slideshow"],
        shortcut: None,
        params: r#"{"slideshow": id, "assets": [id] (pictures, added in this order), "before"?: index (the gap they go to: before the slide at it; without it, the end), "seconds"?: number}"#,
        enabled: always_enabled,
        run: run_add_slides,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.setSlideDuration",
        label: "Set Slide Duration",
        menu: &["Slideshow"],
        shortcut: None,
        params: r#"{"slideshow": id, "slide": index, "seconds"?: number, "timecode"?: string, "time"?: ticks}"#,
        enabled: always_enabled,
        run: run_set_slide_duration,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.setSlideScale",
        label: "Set Slide Scale",
        menu: &["Slideshow"],
        shortcut: None,
        params: r#"{"slideshow": id, "slide": index, "scale": "scaleAndMatte" | "scaleAndCrop" | "noScale"}"#,
        enabled: always_enabled,
        run: run_set_slide_scale,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.setSlideSubtitle",
        label: "Create Slide Subtitle",
        menu: &["Slideshow"],
        shortcut: None,
        params: r#"{"slideshow": id, "slide": index, "on"?: bool, "name"?: bool, "description"?: bool, "stroke"?: "none" | "thin" | "medium" | "thick" | "extraThick", "align"?: 0-100, "group"?: 1-3}"#,
        enabled: always_enabled,
        run: run_set_slide_subtitle,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.setSlideText",
        label: "Set Slide Name and Description",
        menu: &["Slideshow"],
        shortcut: None,
        params: r#"{"slideshow": id, "slide": index, "name"?: string, "description"?: string}"#,
        enabled: always_enabled,
        run: run_set_slide_text,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.setSlideTransition",
        label: "Set Slide Transition",
        menu: &["Slideshow"],
        shortcut: None,
        params: r#"{"slideshow": id, "slide": index, "kind": "none" | "crossDissolve" | "dipToBlack" | "wipe" | "gradientWipe" | "clockWipe" | "zoom" | "push" | "slide" | "pageTurn" | "crossStretch" | "stretch" | "stretchIn" | "stretchOut" | "stretchOver" | "cubeSpin" | "tumbleAway" | "irisRound" | null, "seconds"?: number, "timecode"?: string, "time"?: ticks, "direction"?: "westToEast" | "eastToWest" | "northToSouth" | "southToNorth" | "northwestToSoutheast" | "northeastToSouthwest" | "southeastToNorthwest" | "southwestToNortheast", "reverse"?: bool, "borderWidth"?: 0-1000 (pixels), "borderColor"?: [r, g, b], "antiAliasing"?: "off" | "low" | "medium" | "high", "position"?: [x, y] (0-10000 pixels of the frame; Zoom's and Iris Round's centre)}"#,
        enabled: always_enabled,
        run: run_set_slide_transition,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.setTransition",
        label: "Set Slideshow Transition",
        menu: &["Slideshow"],
        shortcut: None,
        params: r#"{"slideshow": id, "kind"?: "none" | "crossDissolve" | "dipToBlack" | "wipe" | "gradientWipe" | "clockWipe" | "zoom" | "push" | "slide" | "pageTurn" | "crossStretch" | "stretch" | "stretchIn" | "stretchOut" | "stretchOver" | "cubeSpin" | "tumbleAway" | "irisRound", "seconds"?: number, "timecode"?: string, "time"?: ticks, "direction"?: "westToEast" | "eastToWest" | "northToSouth" | "southToNorth" | "northwestToSoutheast" | "northeastToSouthwest" | "southeastToNorthwest" | "southwestToNortheast", "reverse"?: bool, "borderWidth"?: 0-1000 (pixels), "borderColor"?: [r, g, b], "antiAliasing"?: "off" | "low" | "medium" | "high", "position"?: [x, y] (0-10000 pixels of the frame; Zoom's and Iris Round's centre)}"#,
        enabled: always_enabled,
        run: run_set_transition,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.setSubtitleColors",
        label: "Set Slideshow Subtitle Color Set",
        menu: &["Slideshow"],
        shortcut: None,
        params: r#"{"slideshow": id, "groups": [{"fill": [r, g, b], "fillOpacity"?: 0-100, "stroke": [r, g, b], "strokeOpacity"?: 0-100, "antialias"?: [r, g, b], "antialiasOpacity"?: 0-100} x 3] | null (the project's Timeline Default), "timelineDefault"?: bool (the groups become the project's Timeline Default, which every timeline and slideshow without a set of its own shows, and this one goes on it)}"#,
        enabled: always_enabled,
        run: run_set_slideshow_colors,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.setSlideEffect",
        label: "Set Slide Pan and Zoom",
        menu: &["Slideshow"],
        shortcut: None,
        params: r#"{"slideshow": id, "slide": index, "on"?: bool, "pan"?: "none" | "left" | "right" | "up" | "down" | "northwestToSoutheast" | "northeastToSouthwest" | "southeastToNorthwest" | "southwestToNortheast" | "northToCenter" | "eastToCenter" | "southToCenter" | "westToCenter" | "northwestToCenter" | "northeastToCenter" | "southeastToCenter" | "southwestToCenter", "zoom"?: "in" | "out" | "none"}"#,
        enabled: always_enabled,
        run: run_set_slide_effect,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.pasteAttributes",
        label: "Paste Attributes",
        menu: &["Slideshow"],
        shortcut: None,
        params: r#"{"slideshow": id, "slides": [index], "transition": {"kind": "none" | "crossDissolve" | "dipToBlack" | "wipe" | "gradientWipe" | "clockWipe" | "zoom" | "push" | "slide" | "pageTurn" | "crossStretch" | "stretch" | "stretchIn" | "stretchOut" | "stretchOver" | "cubeSpin" | "tumbleAway" | "irisRound", "seconds"?: number, "timecode"?: string, "time"?: ticks} | null (null: the slideshow's), "transitionOptions"?: {"direction"?, "reverse"?, "borderWidth"?, "borderColor"?, "antiAliasing"?, "position"?} (as setSlideTransition's; left out, or each one left out: the first), "panZoom": bool, "pan"?: "none" | "left" | "right" | "up" | "down" | "northwestToSoutheast" | "northeastToSouthwest" | "southeastToNorthwest" | "southwestToNortheast" | "northToCenter" | "eastToCenter" | "southToCenter" | "westToCenter" | "northwestToCenter" | "northeastToCenter" | "southeastToCenter" | "southwestToCenter", "zoom"?: "in" | "out" | "none"}"#,
        enabled: always_enabled,
        run: run_paste_slide_attributes,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.setRandomPanZoom",
        label: "Set Slideshow Random Pan and Zoom",
        menu: &["Slideshow"],
        shortcut: None,
        params: r#"{"slideshow": id, "on": bool, "seed"?: number (the same seed, the same picks; without it, new ones each time)}"#,
        enabled: always_enabled,
        run: run_set_random_pan_zoom,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.setManualAdvance",
        label: "Set Slideshow Manual Advance",
        menu: &["Slideshow"],
        shortcut: None,
        params: r#"{"slideshow": id, "manual": bool, "slide"?: index (that slide only; without it, the whole slideshow)}"#,
        enabled: always_enabled,
        run: run_set_manual_advance,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.setDefaultDuration",
        label: "Set Slideshow Slide Duration",
        menu: &["Slideshow"],
        shortcut: None,
        params: r#"{"slideshow": id, "seconds"?: number, "timecode"?: string, "time"?: ticks}"#,
        enabled: always_enabled,
        run: run_set_default_duration,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.removeSlide",
        label: "Delete Slide",
        menu: &["Slideshow"],
        shortcut: None,
        params: r#"{"slideshow": id, "slide": index}"#,
        enabled: always_enabled,
        run: run_remove_slide,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.removeSlides",
        label: "Remove Slides",
        menu: &["Slideshow"],
        shortcut: None,
        params: r#"{"slideshow": id, "slides": [index]}"#,
        enabled: always_enabled,
        run: run_remove_slides,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.moveSlides",
        label: "Reorder Slides",
        menu: &["Slideshow"],
        shortcut: None,
        params: r#"{"slideshow": id, "slides": [index], "before": index}"#,
        enabled: always_enabled,
        run: run_move_slides,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.setAudio",
        label: "Set Audio",
        menu: &["Slideshow"],
        shortcut: None,
        params: r#"{"slideshow": id, "asset"?: id | null}"#,
        enabled: always_enabled,
        run: run_set_audio,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.addAudioClip",
        label: "Add Slideshow Audio",
        menu: &["Slideshow"],
        shortcut: None,
        params: r#"{"slideshow": id, "asset": id}"#,
        enabled: always_enabled,
        run: run_add_audio_clip,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.removeAudioClip",
        label: "Delete Slideshow Audio",
        menu: &["Slideshow"],
        shortcut: None,
        params: r#"{"slideshow": id, "index": n}"#,
        enabled: always_enabled,
        run: run_remove_audio_clip,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.setAudioOptions",
        label: "Slideshow Audio Settings",
        menu: &["Slideshow"],
        shortcut: None,
        params: r#"{"slideshow": id, "loop"?: bool, "fit"?: bool}"#,
        enabled: always_enabled,
        run: run_set_audio_options,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.setParentalLevel",
        label: "Set Parental Level",
        menu: &["Slideshow"],
        shortcut: None,
        params: r#"{"slideshow": id, "level": null (the disc's level) | 0 (none) | 1-8}"#,
        enabled: always_enabled,
        run: run_set_slideshow_parental_level,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.setEndAction",
        label: "Set End Action",
        menu: &["Slideshow"],
        shortcut: None,
        params: r#"{"slideshow": id, "target": Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}"#,
        enabled: always_enabled,
        run: run_set_slideshow_end_action,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.setOverride",
        label: "Set Override",
        menu: &["Slideshow"],
        shortcut: None,
        params: r#"{"slideshow": id, "target"?: Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null} (where to go when the title the end action plays is over)"#,
        enabled: always_enabled,
        run: run_set_slideshow_override,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.setMenuRemote",
        label: "Set Remote Menu",
        menu: &["Slideshow"],
        shortcut: None,
        params: r#"{"slideshow": id, "target": Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null} (DVD; "lastMenu" unless it is set)"#,
        enabled: always_enabled,
        run: run_set_slideshow_menu_remote,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.setUserOps",
        label: "Set User Operations",
        menu: &["Slideshow"],
        shortcut: None,
        params: r#"{"slideshow": id, "prohibited": [op]}"#,
        enabled: always_enabled,
        run: run_set_slideshow_user_ops,
        journal: true,
    },
    CommandSpec {
        id: "slideshow.list",
        label: "List Slideshows",
        menu: &["Slideshow"],
        shortcut: None,
        params: "{}",
        enabled: always_enabled,
        run: run_list_slideshows,
        journal: false,
    },
    CommandSpec {
        id: "playlist.create",
        label: "Create Playlist",
        menu: &["Playlist"],
        shortcut: None,
        params: r#"{"name"?: string, "items"?: [id]}"#,
        enabled: always_enabled,
        run: run_create_playlist,
        journal: true,
    },
    CommandSpec {
        id: "playlist.addItem",
        label: "Add Item",
        menu: &["Playlist"],
        shortcut: None,
        params: r#"{"playlist": id, "timeline"?: id, "chapter"?: index (the timeline's chapter to play from, from 0), "slideshow"?: id, "chapterPlaylist"?: id, "entry"?: index (the chapter playlist's item to play from, from 0), "target"?: Link, "at"?: index, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}"#,
        enabled: always_enabled,
        run: run_add_playlist_item,
        journal: true,
    },
    CommandSpec {
        id: "playlist.moveItem",
        label: "Move Item",
        menu: &["Playlist"],
        shortcut: None,
        params: r#"{"playlist": id, "from": index, "to": index}"#,
        enabled: always_enabled,
        run: run_move_playlist_item,
        journal: true,
    },
    CommandSpec {
        id: "playlist.removeItem",
        label: "Delete Item",
        menu: &["Playlist"],
        shortcut: None,
        params: r#"{"playlist": id, "item": index}"#,
        enabled: always_enabled,
        run: run_remove_playlist_item,
        journal: true,
    },
    CommandSpec {
        id: "playlist.setEndAction",
        label: "Set End Action",
        menu: &["Playlist"],
        shortcut: None,
        params: r#"{"playlist": id, "target": Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}"#,
        enabled: always_enabled,
        run: run_set_playlist_end_action,
        journal: true,
    },
    CommandSpec {
        id: "playlist.list",
        label: "List Playlists",
        menu: &["Playlist"],
        shortcut: None,
        params: "{}",
        enabled: always_enabled,
        run: run_list_playlists,
        journal: false,
    },
];

/// Encore's 読み込み ▸ スライドショー…: the images become assets and the slides of one new slideshow, in the order
/// of their file names; the slideshow is named after the first one.
fn run_import_slideshow(session: &mut Session, params: &Value) -> CommandResult {
    let paths = super::timeline::req_paths(params)?;
    let mut assets = Vec::with_capacity(paths.len());
    for path in &paths {
        let file = std::path::Path::new(path);
        if !file.is_file() {
            return Err(format!("slideshow.import: file does not exist: {path}"));
        }
        let asset = session
            .project
            .add_asset(file)
            .map_err(|error| error.to_string())?;
        let kind = session.project.assets.get(&asset).map(|asset| asset.kind);
        if kind != Some(disccraft_project::AssetKind::Image) {
            return Err(format!("slideshow.import: not an image: {path}"));
        }
        assets.push(asset);
    }
    let name = assets
        .first()
        .and_then(|asset| session.project.assets.get(asset))
        .map(|asset| asset.name.clone());
    let id = session
        .project
        .add_slideshow(name)
        .map_err(|error| error.to_string())?;
    let duration = session
        .project
        .slideshow(id)
        .map(|slideshow| slideshow.slide_duration)
        .ok_or_else(|| format!("slideshow {id} does not exist"))?;
    for asset in &assets {
        let _ = session
            .project
            .add_slide(id, *asset, duration)
            .map_err(|error| error.to_string())?;
    }
    Ok(object(&[
        ("slideshow", Value::from(id)),
        (
            "assets",
            Value::Array(assets.iter().map(|asset| Value::from(asset.0)).collect()),
        ),
    ]))
}

fn run_create_slideshow(session: &mut Session, params: &Value) -> CommandResult {
    let name = opt_str(params, "name")?;
    // The show's slide duration when it is not the usual six seconds (Encore's preference "Still Duration").
    // Counted in timecode as Encore does: n seconds are n x 30 frames of an NTSC disc (n x 25 of a PAL one).
    let slide_duration = match opt_value(params, "slideSeconds") {
        Some(value) => {
            let seconds = value
                .as_f64()
                .filter(|seconds| (1.0..=3600.0).contains(seconds))
                .ok_or_else(|| "parameter \"slideSeconds\" must be 1 to 3600".to_string())?;
            let settings = &session.project.settings;
            let nominal = if settings.standard == disccraft_project::VideoStandard::Ntsc {
                30.0
            } else {
                25.0
            };
            // In range, so the cast is exact.
            let frames = (seconds * nominal).round() as i64;
            Some(settings.frame_rate().tick_of(frames))
        }
        None => None,
    };
    let (pictures, sounds) = match opt_value(params, "assets") {
        Some(_) => chosen_for_slideshow(session, params)?,
        None => (Vec::new(), Vec::new()),
    };
    // M6.1562: named after the first picture (the name of its asset, which has no extension), else the first sound, as
    // Encore names it; "Untitled Slideshow" without either. M6.1574: numbered as a new timeline's is when a timeline,
    // slideshow or chapter playlist has that name already ("p001 2", as Encore's "a b 2", encore-behavior.md 9.137).
    let name = name.or_else(|| {
        pictures
            .first()
            .or_else(|| sounds.first())
            .and_then(|asset| session.project.assets.get(asset))
            .map(|asset| session.project.timeline_name(&asset.name))
    });
    let id = session
        .project
        .add_slideshow(name)
        .map_err(|error| error.to_string())?;
    if let Err(error) = fill_new_slideshow(session, id, slide_duration, &pictures, &sounds) {
        // Nothing is left behind of a show that cannot have the duration, the slides or the sounds asked for.
        let _ = session.project.slideshows.remove(&id);
        return Err(error);
    }

    Ok(object(&[("slideshow", Value::from(id))]))
}

/// M6.1562: the pictures and the sounds of "assets" of `slideshow.create` (Encore's New ▸ Slideshow with assets chosen in
/// the Project panel, docs/encore-behavior.md 9.136): each in the order of their names (not the order they were chosen
/// in, nor the panel's), whatever else is chosen (a video, a subtitle file) left out. Every id must be an asset's.
fn chosen_for_slideshow(
    session: &Session,
    params: &Value,
) -> Result<(Vec<AssetId>, Vec<AssetId>), String> {
    let error = || "parameter \"assets\" must be an array of asset ids".to_string();
    let Some(Value::Array(values)) = opt_value(params, "assets") else {
        return Err(error());
    };
    let mut pictures = Vec::new();
    let mut sounds = Vec::new();
    for value in values {
        let id = value.as_u64().map(AssetId).ok_or_else(error)?;
        let asset = session
            .project
            .assets
            .get(&id)
            .ok_or_else(|| format!("asset {} does not exist", id.0))?;
        match asset.kind {
            disccraft_project::AssetKind::Image => pictures.push(id),
            disccraft_project::AssetKind::Audio => sounds.push(id),
            _ => {}
        }
    }
    // M6.1574: the names in Encore's order (docs/encore-behavior.md 9.137: signs, digits, letters, kana, kanji, without
    // case or accents, past hyphens), the same names by their ids.
    let by_name = |list: &mut Vec<AssetId>| {
        let name = |id: &AssetId| {
            session
                .project
                .assets
                .get(id)
                .map_or("", |asset| asset.name.as_str())
        };
        list.sort_by(|a, b| disccraft_project::name_order(name(a), name(b)).then(a.0.cmp(&b.0)));
        // (An asset named twice is one slide.)
        list.dedup();
    };
    by_name(&mut pictures);
    by_name(&mut sounds);
    // M6.1573: with how many are chosen, which a slide or a sound refused below does not know.
    for (chosen, most, what) in [
        (pictures.len(), disccraft_project::MAX_SLIDES, "slides"),
        (sounds.len(), disccraft_project::MAX_SOUNDS, "sounds"),
    ] {
        if chosen > most {
            return Err(format!(
                "a slideshow holds at most {most} {what}: {chosen} are chosen"
            ));
        }
    }
    for sound in &sounds {
        crate::undecoded::refuse_undecoded(&session.project, *sound, 0)?;
    }
    Ok((pictures, sounds))
}

/// The new slideshow `id` of `slideshow.create`: its slide duration, then a slide for each of `pictures` and the sounds
/// `sounds` as its audio, in that order.
fn fill_new_slideshow(
    session: &mut Session,
    id: u64,
    slide_duration: Option<Tick>,
    pictures: &[AssetId],
    sounds: &[AssetId],
) -> Result<(), String> {
    let project = &mut session.project;
    if let Some(duration) = slide_duration {
        project
            .set_slideshow_slide_duration(id, duration)
            .map_err(|error| error.to_string())?;
    }
    if !pictures.is_empty() {
        let duration = project
            .slideshow(id)
            .map(|slideshow| slideshow.slide_duration)
            .ok_or_else(|| format!("slideshow {id} does not exist"))?;
        let _ = project
            .insert_slides(id, pictures, None, duration)
            .map_err(|error| error.to_string())?;
    }
    for sound in sounds {
        let _ = project
            .add_slideshow_audio(id, *sound)
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

fn run_add_slide(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "slideshow")?;
    let asset = req_u64(params, "asset")?;
    // Without "seconds", the slideshow's own slide duration.
    let duration = match opt_value(params, "seconds") {
        Some(value) => seconds_to_tick(value)?,
        None => session
            .project
            .slideshow(id)
            .map(|slideshow| slideshow.slide_duration)
            .ok_or_else(|| format!("slideshow {id} does not exist"))?,
    };

    let index = session
        .project
        .add_slide(id, AssetId(asset), duration)
        .map_err(|error| error.to_string())?;

    let slide = u64::try_from(index).map_err(|_| "slide index is too large".to_string())?;
    Ok(object(&[("slide", Value::from(slide))]))
}

/// M6.1280: pictures dropped on the slideshow viewer, as Encore's: a slide for each of "assets", in that order, in the
/// gap before the slide at "before" (without it, at the end). All of them must be pictures (nothing is added
/// otherwise). Returns the new slides' indices as `slides`.
fn run_add_slides(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "slideshow")?;
    let error = || "parameter \"assets\" must be an array of asset ids".to_string();
    let Some(Value::Array(values)) = opt_value(params, "assets") else {
        return Err(error());
    };
    let assets = values
        .iter()
        .map(|value| value.as_u64().map(AssetId).ok_or_else(error))
        .collect::<Result<Vec<AssetId>, String>>()?;
    let before = match opt_value(params, "before") {
        None => None,
        Some(_) => Some(req_usize(params, "before")?),
    };
    let duration = match opt_value(params, "seconds") {
        Some(value) => seconds_to_tick(value)?,
        None => session
            .project
            .slideshow(id)
            .map(|slideshow| slideshow.slide_duration)
            .ok_or_else(|| format!("slideshow {id} does not exist"))?,
    };
    let added = session
        .project
        .insert_slides(id, &assets, before, duration)
        .map_err(|error| error.to_string())?;
    Ok(object(&[(
        "slides",
        Value::Array(added.into_iter().map(Value::from).collect()),
    )]))
}

/// A duration from "seconds" (number), "timecode" (string) or "time" (ticks). M6.1526: without any of them, the error
/// names all three (it named "timecode" and "time" alone, though the commands' parameters list "seconds" first).
fn duration_param(session: &Session, params: &Value) -> Result<Tick, String> {
    if let Some(value) = opt_value(params, "seconds") {
        return seconds_to_tick(value);
    }
    if opt_value(params, "timecode").is_none() && opt_value(params, "time").is_none() {
        return Err("missing parameter \"seconds\", \"timecode\" or \"time\"".to_string());
    }
    time_param(params, &session.project.settings)
}

fn run_set_slide_duration(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "slideshow")?;
    let slide = req_usize(params, "slide")?;
    let duration = duration_param(session, params)?;
    session
        .project
        .set_slide_duration(id, slide, duration)
        .map_err(|error| error.to_string())?;
    Ok(empty_object())
}

fn run_set_default_duration(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "slideshow")?;
    let duration = duration_param(session, params)?;
    session
        .project
        .set_slideshow_slide_duration(id, duration)
        .map_err(|error| error.to_string())?;
    Ok(empty_object())
}

fn run_set_slide_scale(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "slideshow")?;
    let slide = req_usize(params, "slide")?;
    let scale = SlideScale::parse(&req_str(params, "scale")?).ok_or_else(|| {
        "parameter \"scale\" must be \"scaleAndMatte\", \"scaleAndCrop\" or \"noScale\"".to_string()
    })?;
    session
        .project
        .set_slide_scale(id, slide, scale)
        .map_err(|error| error.to_string())?;
    Ok(empty_object())
}

/// Encore's "Create Subtitle" on a slide: the slide's name is shown as a subtitle while the slide is up.
fn run_set_slide_subtitle(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "slideshow")?;
    let index = req_usize(params, "slide")?;
    let flag = |name: &str| -> Result<Option<bool>, String> {
        match params.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value
                .as_bool()
                .map(Some)
                .ok_or_else(|| format!("parameter \"{name}\" must be true or false")),
        }
    };
    let (on, name, description) = (flag("on")?, flag("name")?, flag("description")?);
    let stroke = match params.get("stroke") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_str()
                .and_then(disccraft_project::SlideStroke::parse)
                .ok_or_else(|| {
                    "parameter \"stroke\" must be none, thin, medium, thick or extraThick"
                        .to_string()
                })?,
        ),
    };
    let align = match params.get("align") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_u64()
                .and_then(|percent| u8::try_from(percent).ok())
                .ok_or_else(|| "parameter \"align\" must be 0 to 100".to_string())?,
        ),
    };
    let group = match params.get("group") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_u64()
                .and_then(|group| group.checked_sub(1))
                .and_then(|group| u8::try_from(group).ok())
                .ok_or_else(|| "parameter \"group\" must be 1 to 3".to_string())?,
        ),
    };
    if let Some(group) = group {
        session
            .project
            .set_slide_subtitle_group(id, index, group)
            .map_err(|error| error.to_string())?;
    }
    if on.is_none()
        && name.is_none()
        && description.is_none()
        && stroke.is_none()
        && align.is_none()
        && group.is_none()
    {
        return Err("give \"on\", \"name\", \"description\", \"stroke\" or \"align\"".to_string());
    }
    if stroke.is_some() || align.is_some() {
        session
            .project
            .set_slide_subtitle_look(id, index, stroke, align)
            .map_err(|error| error.to_string())?;
    }
    if let Some(on) = on {
        session
            .project
            .set_slide_subtitle(id, index, on)
            .map_err(|error| error.to_string())?;
    }
    if name.is_some() || description.is_some() {
        let current = session
            .project
            .slideshow(id)
            .and_then(|show| show.slides.get(index))
            .map(|slide| (!slide.subtitle_without_name, slide.subtitle_description))
            .ok_or_else(|| "slide does not exist".to_string())?;
        session
            .project
            .set_slide_subtitle_parts(
                id,
                index,
                name.unwrap_or(current.0),
                description.unwrap_or(current.1),
            )
            .map_err(|error| error.to_string())?;
    }
    Ok(empty_object())
}

/// A slide's name and description (the subtitle of "Create Subtitle" shows them).
fn run_set_slide_text(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "slideshow")?;
    let index = req_usize(params, "slide")?;
    let text = |name: &str| -> Result<Option<String>, String> {
        match params.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value
                .as_str()
                .map(|text| Some(text.to_owned()))
                .ok_or_else(|| format!("parameter \"{name}\" must be a string")),
        }
    };
    let (name, description) = (text("name")?, text("description")?);
    if name.is_none() && description.is_none() {
        return Err("give \"name\" or \"description\"".to_string());
    }
    session
        .project
        .set_slide_text(id, index, name, description)
        .map_err(|error| error.to_string())?;
    Ok(empty_object())
}

/// One slide's own transition, the cut out of it (M6.1283: as Encore's; the last slide keeps one, but it plays nowhere).
/// `"kind": null` (or no kind) makes the slide follow the show again; without a duration the slide keeps its own, or
/// takes the show's. The options given (M6.1286, [`options_params`]) change the slide's, which it keeps whatever its
/// kind, as Encore's.
fn run_set_slide_transition(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "slideshow")?;
    let slide = req_usize(params, "slide")?;
    let (show_duration, current, current_options) = session
        .project
        .slideshow(id)
        .map(|show| {
            let own = show.slides.get(slide);
            (
                show.transition_duration,
                own.and_then(|slide| slide.transition_out),
                own.map(|slide| slide.transition_options)
                    .unwrap_or_default(),
            )
        })
        .ok_or_else(|| format!("slideshow {id} does not exist"))?;
    let options = options_params(params, current_options)?;
    let transition = match opt_str(params, "kind")? {
        None => None,
        Some(text) => {
            let kind =
                TransitionKind::parse(&text).ok_or_else(|| unknown_transition("\"kind\""))?;
            let given = ["seconds", "timecode", "time"]
                .iter()
                .any(|name| params.get(*name).is_some_and(|value| !value.is_null()));
            let duration = if given {
                duration_param(session, params)?
            } else {
                current.map_or(show_duration, |transition| transition.duration)
            };
            Some(SlideTransition { kind, duration })
        }
    };
    session
        .project
        .set_slide_transition(id, slide, transition)
        .map_err(|error| error.to_string())?;
    if let Some(options) = options {
        session
            .project
            .set_slide_transition_options(id, slide, options)
            .map_err(|error| error.to_string())?;
    }
    Ok(empty_object())
}

/// M6.1283: the error for a transition's kind that is none of Encore's seventeen or "none".
fn unknown_transition(parameter: &str) -> String {
    format!(
        "parameter {parameter} must be one of {}",
        TransitionKind::ALL
            .map(|kind| format!("\"{}\"", kind.as_str()))
            .join(", ")
    )
}

/// The transition and its length; a missing "kind" keeps the kind, a missing duration keeps the length.
fn run_set_transition(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "slideshow")?;
    let current = session
        .project
        .slideshow(id)
        .map(|slideshow| {
            (
                slideshow.transition,
                slideshow.transition_duration,
                slideshow.transition_options,
            )
        })
        .ok_or_else(|| format!("slideshow {id} does not exist"))?;
    let options = options_params(params, current.2)?;
    let kind = match opt_str(params, "kind")? {
        Some(text) => TransitionKind::parse(&text).ok_or_else(|| unknown_transition("\"kind\""))?,
        None => current.0,
    };
    let given = ["seconds", "timecode", "time"]
        .iter()
        .any(|name| params.get(*name).is_some_and(|value| !value.is_null()));
    let duration = if given {
        duration_param(session, params)?
    } else {
        current.1
    };
    session
        .project
        .set_transition(id, kind, duration)
        .map_err(|error| error.to_string())?;
    if let Some(options) = options {
        session
            .project
            .set_transition_options(id, options)
            .map_err(|error| error.to_string())?;
    }
    Ok(empty_object())
}

/// M6.1286: the largest "borderWidth" of a transition, in pixels (wider than any frame).
const MAX_BORDER_WIDTH: u64 = 1000;

/// M6.1286: the largest coordinate of a transition's "position", in pixels (Encore takes points outside the frame).
const MAX_POSITION: u64 = 10_000;

/// One option's parameter: its name and what it changes.
type OptionParam = (
    &'static str,
    fn(&mut TransitionOptions, &Value) -> Result<(), String>,
);

/// M6.1286: Encore's options of a transition from "direction", "reverse", "borderWidth", "borderColor",
/// "antiAliasing" and "position", over `current` (each one left out keeps its value); `None` when none is given.
fn options_params(
    params: &Value,
    current: TransitionOptions,
) -> Result<Option<TransitionOptions>, String> {
    const PARAMS: [OptionParam; 6] = [
        ("direction", set_direction),
        ("reverse", set_reverse),
        ("borderWidth", set_border_width),
        ("borderColor", set_border_color),
        ("antiAliasing", set_anti_aliasing),
        ("position", set_position),
    ];
    let mut options = current;
    let mut given = false;
    for (name, set) in PARAMS {
        if let Some(value) = opt_value(params, name) {
            set(&mut options, value)?;
            given = true;
        }
    }
    Ok(given.then_some(options))
}

fn set_direction(options: &mut TransitionOptions, value: &Value) -> Result<(), String> {
    options.direction = value
        .as_str()
        .and_then(TransitionDirection::parse)
        .ok_or_else(|| {
            let names: Vec<&str> = TransitionDirection::ALL
                .into_iter()
                .map(TransitionDirection::as_str)
                .collect();
            format!(
                "parameter \"direction\" must be one of {}",
                names.join(", ")
            )
        })?;
    Ok(())
}

fn set_reverse(options: &mut TransitionOptions, value: &Value) -> Result<(), String> {
    options.reverse = value
        .as_bool()
        .ok_or_else(|| "parameter \"reverse\" must be true or false".to_string())?;
    Ok(())
}

fn set_border_width(options: &mut TransitionOptions, value: &Value) -> Result<(), String> {
    options.border_width = value
        .as_u64()
        .filter(|width| *width <= MAX_BORDER_WIDTH)
        .and_then(|width| u32::try_from(width).ok())
        .ok_or_else(|| {
            format!("parameter \"borderWidth\" must be a whole number from 0 to {MAX_BORDER_WIDTH}")
        })?;
    Ok(())
}

fn set_border_color(options: &mut TransitionOptions, value: &Value) -> Result<(), String> {
    let error = || "parameter \"borderColor\" must be [r, g, b], each 0 to 255".to_string();
    let parts = value
        .as_array()
        .filter(|parts| parts.len() == 3)
        .ok_or_else(error)?;
    for (slot, part) in options.border_color.iter_mut().zip(parts) {
        *slot = part
            .as_u64()
            .and_then(|part| u8::try_from(part).ok())
            .ok_or_else(error)?;
    }
    Ok(())
}

fn set_anti_aliasing(options: &mut TransitionOptions, value: &Value) -> Result<(), String> {
    options.anti_aliasing = value
        .as_str()
        .and_then(TransitionAntiAliasing::parse)
        .ok_or_else(|| "parameter \"antiAliasing\" must be off, low, medium or high".to_string())?;
    Ok(())
}

fn set_position(options: &mut TransitionOptions, value: &Value) -> Result<(), String> {
    let error = || {
        format!(
            "parameter \"position\" must be [x, y], each a whole number from 0 to {MAX_POSITION}"
        )
    };
    let parts = value
        .as_array()
        .filter(|parts| parts.len() == 2)
        .ok_or_else(error)?;
    for (slot, part) in options.position.iter_mut().zip(parts) {
        *slot = part
            .as_u64()
            .filter(|part| *part <= MAX_POSITION)
            .and_then(|part| u32::try_from(part).ok())
            .ok_or_else(error)?;
    }
    Ok(())
}

/// The colour set of a slideshow's subtitles (the slides choose a group of it with Highlight): its own, or the
/// project's Timeline Default, which `"timelineDefault": true` changes (M6.1320).
fn run_set_slideshow_colors(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "slideshow")?;
    let colors = super::timeline::color_set_param(params)?;
    if session.project.slideshow(id).is_none() {
        return Err(format!("slideshow {id} does not exist"));
    }
    let colors = super::timeline::own_or_shared_colors(session, params, colors)?;
    session
        .project
        .set_slideshow_subtitle_colors(id, colors)
        .map_err(|error| error.to_string())?;
    Ok(empty_object())
}

/// Encore's "Pan & Zoom" of a slide: `on` false turns it off, keeping the values (M6.1280); `pan` / `zoom` set the
/// values (and, without `on`, turn it on).
fn run_set_slide_effect(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "slideshow")?;
    let index = req_usize(params, "slide")?;
    let on = match params.get("on") {
        None | Some(Value::Null) => None,
        Some(value) => Some(
            value
                .as_bool()
                .ok_or_else(|| "parameter \"on\" must be true or false".to_string())?,
        ),
    };
    let (pan, zoom) = pan_zoom_params(params)?;
    if on.is_none() && pan.is_none() && zoom.is_none() {
        return Err("give \"on\", \"pan\" or \"zoom\"".to_string());
    }
    // M6.1280: the values kept while it is off come back when it is turned on, as in Encore.
    let mut values = session
        .project
        .slideshow(id)
        .and_then(|show| show.slides.get(index))
        .ok_or_else(|| "slide index out of range".to_string())?
        .pan_zoom();
    if let Some(pan) = pan {
        values.pan = pan;
    }
    if let Some(zoom) = zoom {
        values.zoom = zoom;
    }
    session
        .project
        .set_slide_pan_zoom(id, index, on.unwrap_or(true), values)
        .map_err(|error| error.to_string())?;
    Ok(empty_object())
}

/// The "pan" and "zoom" of a slide's Pan & Zoom, each when given.
fn pan_zoom_params(params: &Value) -> Result<(Option<SlidePan>, Option<SlideZoom>), String> {
    let pan = match opt_value(params, "pan") {
        None => None,
        Some(value) => Some(value.as_str().and_then(SlidePan::parse).ok_or_else(|| {
            let names: Vec<&str> = SlidePan::ALL.into_iter().map(SlidePan::as_str).collect();
            format!("parameter \"pan\" must be one of {}", names.join(", "))
        })?),
    };
    let zoom = match opt_value(params, "zoom") {
        None => None,
        Some(value) => Some(
            value
                .as_str()
                .and_then(SlideZoom::parse)
                .ok_or_else(|| "parameter \"zoom\" must be in, out or none".to_string())?,
        ),
    };
    Ok((pan, zoom))
}

/// M6.1280: Encore's Paste Attributes on the slides at "slides": the transition ("transition": its kind and length, or
/// null for the slideshow's; "transitionOptions": its options, M6.1286) and the Pan & Zoom ("panZoom" on or off, with
/// the values "pan" and "zoom", kept while it is off) a slide's Copy Attributes took. The last slide, which cannot have
/// a transition (a slide's is the cut out of it, M6.1283), is left as it is, as Encore leaves it. Returns the slides
/// changed as `slides`.
fn run_paste_slide_attributes(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "slideshow")?;
    let slides = slide_indexes(params)?;
    let transition = match opt_value(params, "transition") {
        None => None,
        Some(given) => {
            let kind = given
                .get("kind")
                .and_then(Value::as_str)
                .and_then(TransitionKind::parse)
                .ok_or_else(|| unknown_transition("\"transition\" \"kind\""))?;
            let duration = duration_param(session, given)?;
            Some(SlideTransition { kind, duration })
        }
    };
    let pan_zoom = params
        .get("panZoom")
        .and_then(Value::as_bool)
        .ok_or_else(|| "parameter \"panZoom\" must be true or false".to_string())?;
    let (pan, zoom) = pan_zoom_params(params)?;
    let values = SlideEffect {
        pan: pan.unwrap_or_default(),
        zoom: zoom.unwrap_or_default(),
    };
    // M6.1286: the transition's options, as Encore pastes them (all of them; left out, the first ones).
    let options = match opt_value(params, "transitionOptions") {
        None => TransitionOptions::default(),
        Some(given) => options_params(given, TransitionOptions::default())?.unwrap_or_default(),
    };
    let attributes = SlideAttributes {
        transition,
        options,
        pan_zoom,
        values,
    };
    let changed = session
        .project
        .paste_slide_attributes(id, &slides, attributes)
        .map_err(|error| error.to_string())?;
    Ok(object(&[(
        "slides",
        Value::Array(changed.into_iter().map(Value::from).collect()),
    )]))
}

/// Encore's "Random Pan & Zoom" of a slideshow. M6.1276, as Encore's: turned on, it writes a random pan and zoom into
/// every slide (picked from "seed"; without it, new picks each time, as Encore's), turned off it turns every slide's
/// pan and zoom off.
fn run_set_random_pan_zoom(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "slideshow")?;
    let on = params
        .get("on")
        .and_then(Value::as_bool)
        .ok_or_else(|| "parameter \"on\" must be a boolean".to_string())?;
    let seed = match params.get("seed") {
        None | Some(Value::Null) => fresh_seed(),
        Some(value) => value
            .as_u64()
            .ok_or_else(|| "parameter \"seed\" must be a whole number from 0".to_string())?,
    };
    session
        .project
        .set_slideshow_random_pan_zoom(id, on, seed)
        .map_err(|error| error.to_string())?;
    Ok(empty_object())
}

/// A seed for new random picks: the clock's nanoseconds, with a count so two in the same moment differ.
fn fresh_seed() -> u64 {
    static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let count = COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |since| since.as_nanos() as u64);
    nanos ^ count.wrapping_mul(0x9E37_79B9_7F4A_7C15)
}

fn run_set_manual_advance(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "slideshow")?;
    let manual = params
        .get("manual")
        .and_then(Value::as_bool)
        .ok_or_else(|| "parameter \"manual\" must be a boolean".to_string())?;
    // One slide's own Manual Advance, or the show's (which holds every slide).
    let slide = match params.get("slide") {
        None | Some(Value::Null) => None,
        Some(_) => Some(req_usize(params, "slide")?),
    };
    match slide {
        Some(slide) => session.project.set_slide_manual_advance(id, slide, manual),
        None => session.project.set_manual_advance(id, manual),
    }
    .map_err(|error| error.to_string())?;
    Ok(empty_object())
}

fn run_remove_slide(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "slideshow")?;
    let slide = req_usize(params, "slide")?;

    session
        .project
        .remove_slide(id, slide)
        .map_err(|error| error.to_string())?;

    Ok(empty_object())
}

/// M6.1276: Delete with several slides chosen in the slideshow viewer (Encore's Remove Slides, one undo step).
fn run_remove_slides(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "slideshow")?;
    let slides = slide_indexes(params)?;
    session
        .project
        .remove_slides(id, &slides)
        .map_err(|error| error.to_string())?;
    Ok(empty_object())
}

/// The slide indices of the parameter "slides".
fn slide_indexes(params: &Value) -> Result<Vec<usize>, String> {
    let error = || "parameter \"slides\" must be an array of slide indexes".to_string();
    let Some(Value::Array(values)) = opt_value(params, "slides") else {
        return Err(error());
    };
    values
        .iter()
        .map(|value| {
            value
                .as_u64()
                .and_then(|index| usize::try_from(index).ok())
                .ok_or_else(error)
        })
        .collect()
}

/// M6.1273: dragging slides in the slideshow viewer. The slides at `slides` go, in the show's order, to the gap before
/// the slide now at `before` (the number of slides for the end). Returns their new indices as `slides`.
fn run_move_slides(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "slideshow")?;
    let slides = slide_indexes(params)?;
    let before = req_usize(params, "before")?;

    let places = session
        .project
        .move_slides(id, &slides, before)
        .map_err(|error| error.to_string())?;
    Ok(object(&[(
        "slides",
        Value::Array(places.into_iter().map(Value::from).collect()),
    )]))
}

fn run_set_audio(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "slideshow")?;
    let asset = opt_u64(params, "asset")?;
    if let Some(asset) = asset {
        crate::undecoded::refuse_undecoded(&session.project, AssetId(asset), 0)?;
    }

    let Some(slideshow) = session.project.slideshow_mut(id) else {
        return Err(format!("slideshow {id} does not exist"));
    };

    slideshow.audio = asset.map(AssetId);
    // One asset replaces the whole list.
    slideshow.audio_clips.clear();
    Ok(empty_object())
}

fn run_add_audio_clip(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "slideshow")?;
    let asset = req_u64(params, "asset")?;
    crate::undecoded::refuse_undecoded(&session.project, AssetId(asset), 0)?;
    let index = session
        .project
        .add_slideshow_audio(id, AssetId(asset))
        .map_err(|error| error.to_string())?;
    let index = u64::try_from(index).map_err(|_| "audio clip index is too large".to_string())?;
    Ok(object(&[("index", Value::from(index))]))
}

fn run_remove_audio_clip(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "slideshow")?;
    let index = req_usize(params, "index")?;
    session
        .project
        .remove_slideshow_audio(id, index)
        .map_err(|error| error.to_string())?;
    Ok(empty_object())
}

/// Encore's "Loop Audio" and "Fit Slideshow to Audio Duration".
fn run_set_audio_options(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "slideshow")?;
    let flag = |name: &str| -> Result<Option<bool>, String> {
        match params.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Bool(flag)) => Ok(Some(*flag)),
            Some(_) => Err(format!("parameter \"{name}\" must be a boolean")),
        }
    };
    let looped = flag("loop")?;
    let fit = flag("fit")?;
    let Some(slideshow) = session.project.slideshow_mut(id) else {
        return Err(format!("slideshow {id} does not exist"));
    };
    if let Some(looped) = looped {
        slideshow.loop_audio = looped;
    }
    if let Some(fit) = fit {
        slideshow.fit_to_audio = fit;
    }
    Ok(empty_object())
}

fn run_set_slideshow_end_action(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "slideshow")?;
    let target = req_link(params, "target")?;

    let Some(slideshow) = session.project.slideshow_mut(id) else {
        return Err(format!("slideshow {id} does not exist"));
    };

    // M6.1256: the audio and subtitle it selects, when they are given.
    slideshow.end_action_streams = with_streams(slideshow.end_action_streams, params)?;
    slideshow.end_action = target;
    Ok(empty_object())
}

/// Where to go when the title that the slideshow's end action plays is over (Encore's Override). `null` or a link
/// that is not set removes it.
fn run_set_slideshow_override(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "slideshow")?;
    let target = match params.get("target") {
        None | Some(Value::Null) => None,
        Some(_) => Some(req_link(params, "target")?).filter(|link| !link.is_not_set()),
    };
    if let Some(link) = &target
        && !session.project.link_resolves(link)
    {
        return Err("the override target does not exist".to_string());
    }
    let Some(slideshow) = session.project.slideshow_mut(id) else {
        return Err(format!("slideshow {id} does not exist"));
    };
    // M6.1256: its audio and subtitle, when they are given; an override that is removed takes them with it.
    slideshow.override_streams = match target {
        Some(_) => with_streams(slideshow.override_streams, params)?,
        None => LinkStreams::default(),
    };
    slideshow.override_link = target;
    Ok(empty_object())
}

/// Where the remote's MENU key goes while the slideshow plays (DVD: its title set's root menu).
fn run_set_slideshow_menu_remote(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "slideshow")?;
    let target = req_link(params, "target")?;
    let Some(slideshow) = session.project.slideshow_mut(id) else {
        return Err(format!("slideshow {id} does not exist"));
    };
    // M6.1262: the audio and subtitle it selects (Encore's Specify Link), when they are given.
    slideshow.menu_remote_streams = with_streams(slideshow.menu_remote_streams, params)?;
    slideshow.menu_remote = target;
    Ok(empty_object())
}

/// The remote operations the slideshow prohibits (an empty list allows everything the disc allows).
fn run_set_slideshow_user_ops(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "slideshow")?;
    let ops = super::user_ops_param(params)?;
    let Some(slideshow) = session.project.slideshow_mut(id) else {
        return Err(format!("slideshow {id} does not exist"));
    };
    slideshow.prohibited_ops = ops;
    Ok(empty_object())
}

/// The slideshow's own parental level (M6.363).
fn run_set_slideshow_parental_level(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "slideshow")?;
    let level = super::timeline::parental_level_param(params)?;
    let Some(slideshow) = session.project.slideshow_mut(id) else {
        return Err(format!("slideshow {id} does not exist"));
    };
    slideshow.parental_level = level;
    Ok(empty_object())
}

fn run_list_slideshows(session: &mut Session, _params: &Value) -> CommandResult {
    let mut list = Vec::new();

    for slideshow in session.project.slideshows.values() {
        list.push(to_json_value(slideshow)?);
    }

    Ok(Value::Array(list))
}

fn run_create_playlist(session: &mut Session, params: &Value) -> CommandResult {
    let name = opt_str(params, "name")?;
    let items = parse_timeline_ids(params)?;

    if items.len() > MAX_PLAYLIST_ITEMS {
        return Err("playlist has too many items".to_string());
    }

    for item in &items {
        if !session.project.timelines.contains_key(&TimelineId(*item)) {
            return Err(format!("timeline {item} does not exist"));
        }
    }

    let id = session
        .project
        .add_playlist(name)
        .map_err(|error| error.to_string())?;

    for item in items {
        session
            .project
            .add_playlist_item(id, TimelineId(item))
            .map_err(|error| error.to_string())?;
    }

    Ok(object(&[("playlist", Value::from(id))]))
}

/// The item of `playlist.addItem`: one of "timeline" (M6.1274: from "chapter", zero-based) / "slideshow" /
/// "chapterPlaylist" (M6.1274: from "entry", zero-based), or "target" (a link that plays a title, as the pick whip, the
/// link menu and the dialog give it: from its chapter or entry too).
fn playlist_item_param(params: &Value) -> Result<PlaylistItem, String> {
    let chapter = opt_index(params, "chapter")?;
    let entry = opt_index(params, "entry")?;
    let timeline = opt_u64(params, "timeline")?;
    let list = opt_u64(params, "chapterPlaylist")?;
    if chapter.is_some() && timeline.is_none() {
        return Err("parameter \"chapter\" goes with \"timeline\"".to_string());
    }
    if entry.is_some() && (list.is_none() || timeline.is_some()) {
        return Err("parameter \"entry\" goes with \"chapterPlaylist\"".to_string());
    }
    if let Some(timeline) = timeline {
        return Ok(PlaylistItem::timeline_chapter(
            TimelineId(timeline),
            chapter.unwrap_or(0),
        ));
    }
    if let Some(slideshow) = opt_u64(params, "slideshow")? {
        return Ok(PlaylistItem::Slideshow(slideshow));
    }
    if let Some(list) = list {
        return Ok(match entry {
            Some(entry) => PlaylistItem::ChapterPlaylistEntry { id: list, entry },
            None => PlaylistItem::ChapterPlaylist(list),
        });
    }
    if opt_value(params, "target").is_some() {
        let link = req_link(params, "target")?;
        return PlaylistItem::from_link(&link).ok_or_else(|| {
            "parameter \"target\" must play a timeline, slideshow or chapter playlist".to_string()
        });
    }
    Err(
        "one of \"timeline\", \"slideshow\", \"chapterPlaylist\" or \"target\" is required"
            .to_string(),
    )
}

/// An optional index parameter that fits a `u32` (a chapter's or an entry's).
fn opt_index(params: &Value, name: &str) -> Result<Option<u32>, String> {
    opt_u64(params, name)?
        .map(|index| u32::try_from(index).map_err(|_| format!("parameter \"{name}\" is too large")))
        .transpose()
}

fn run_add_playlist_item(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "playlist")?;
    let item = playlist_item_param(params)?;
    let at = opt_u64(params, "at")?
        .map(|at| usize::try_from(at).map_err(|_| "parameter \"at\" is too large".to_string()))
        .transpose()?;
    // M6.1262: the audio and subtitle the item selects before it plays (Encore's Specify Link of a playlist's item).
    let streams = with_streams(LinkStreams::default(), params)?;

    let index = session
        .project
        .add_playlist_entry_with(id, item, at, streams)
        .map_err(|error| error.to_string())?;

    let item = u64::try_from(index).map_err(|_| "item index is too large".to_string())?;
    Ok(object(&[("item", Value::from(item))]))
}

fn run_move_playlist_item(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "playlist")?;
    let from = req_usize(params, "from")?;
    let to = req_usize(params, "to")?;
    session
        .project
        .move_playlist_item(id, from, to)
        .map_err(|error| error.to_string())?;
    Ok(empty_object())
}

fn run_remove_playlist_item(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "playlist")?;
    let item = req_usize(params, "item")?;

    session
        .project
        .remove_playlist_item(id, item)
        .map_err(|error| error.to_string())?;

    Ok(empty_object())
}

fn run_set_playlist_end_action(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "playlist")?;
    let target = req_link(params, "target")?;

    let Some(playlist) = session.project.playlist_mut(id) else {
        return Err(format!("playlist {id} does not exist"));
    };

    // M6.1256: the audio and subtitle it selects, when they are given.
    playlist.end_action_streams = with_streams(playlist.end_action_streams, params)?;
    playlist.end_action = target;
    Ok(empty_object())
}

fn run_list_playlists(session: &mut Session, _params: &Value) -> CommandResult {
    let mut list = Vec::new();

    for playlist in session.project.playlists.values() {
        list.push(to_json_value(playlist)?);
    }

    Ok(Value::Array(list))
}

/// Seconds (JSON number) → ticks, through whole milliseconds (254_016_000 ticks per millisecond).
fn seconds_to_tick(value: &Value) -> Result<Tick, String> {
    let seconds = finite_seconds(value)?;
    if !(0.0..=86_400.0).contains(&seconds) {
        return Err("parameter \"seconds\" must be between 0 and 86400".to_string());
    }
    // In range, so the cast is exact for whole milliseconds.
    let millis = (seconds * 1000.0).round() as i64;
    millis
        .checked_mul(254_016_000)
        .map(Tick)
        .ok_or_else(|| "parameter \"seconds\" is too large".to_string())
}

fn finite_seconds(value: &Value) -> Result<f64, String> {
    let seconds = value
        .as_f64()
        .ok_or_else(|| "parameter \"seconds\" must be a number".to_string())?;

    if !seconds.is_finite() {
        return Err("parameter \"seconds\" must be a finite number".to_string());
    }

    if seconds < 0.0 {
        return Err("parameter \"seconds\" must not be negative".to_string());
    }

    Ok(seconds)
}

fn parse_timeline_ids(params: &Value) -> Result<Vec<u64>, String> {
    match opt_value(params, "items") {
        Some(Value::Array(values)) => values
            .iter()
            .map(|value| value_u64(value, "items"))
            .collect(),
        Some(_) => Err("parameter \"items\" must be an array".to_string()),
        None => Ok(Vec::new()),
    }
}

fn value_u64(value: &Value, name: &str) -> Result<u64, String> {
    value
        .as_u64()
        .ok_or_else(|| format!("parameter \"{name}\" must contain non-negative integers"))
}

fn to_json_value<T: Serialize>(value: &T) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use crate::Session;
    use disccraft_project::{
        PlaylistItem, SlideScale, SlideTransition, Tick, TransitionAntiAliasing,
        TransitionDirection, TransitionKind, TransitionOptions, has_errors,
    };
    use disccraft_test_support::TempDir;
    use serde_json::{Map, Value};
    use std::error::Error;
    use std::fs::{self, File};
    use std::path::Path;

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

    fn run_slideshow_and_playlist(dir: &Path) -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();

        let slide1 = dir.join("slide1.png");
        let slide2 = dir.join("slide2.png");
        File::create(&slide1)?;
        File::create(&slide2)?;

        let asset1 = session.project.add_asset(&slide1)?;
        let asset2 = session.project.add_asset(&slide2)?;

        let video1 = dir.join("movie1.mp4");
        let video2 = dir.join("movie2.mp4");
        File::create(&video1)?;
        File::create(&video2)?;

        let video_asset1 = session.project.add_asset(&video1)?;
        let timeline1 = session.project.add_timeline(video_asset1, None)?;
        let video_asset2 = session.project.add_asset(&video2)?;
        let timeline2 = session.project.add_timeline(video_asset2, None)?;

        let created = session.execute("slideshow.create", &obj(&[]))?;
        let slideshow = value_u64(&created, "slideshow")?;

        session.execute(
            "slideshow.addSlide",
            &obj(&[
                ("slideshow", Value::from(slideshow)),
                ("asset", Value::from(asset1.0)),
                ("seconds", Value::from(2)),
            ]),
        )?;

        session.execute(
            "slideshow.addSlide",
            &obj(&[
                ("slideshow", Value::from(slideshow)),
                ("asset", Value::from(asset2.0)),
            ]),
        )?;

        let playlist_created = session.execute(
            "playlist.create",
            &obj(&[(
                "items",
                Value::Array(vec![Value::from(timeline1.0), Value::from(timeline2.0)]),
            )]),
        )?;

        let playlist = value_u64(&playlist_created, "playlist")?;

        // A slideshow and a chapter link join the timelines; the slideshow is moved to the front.
        session.execute(
            "playlist.addItem",
            &obj(&[
                ("playlist", Value::from(playlist)),
                ("slideshow", Value::from(slideshow)),
            ]),
        )?;
        session.execute(
            "playlist.addItem",
            &obj(&[
                ("playlist", Value::from(playlist)),
                (
                    "target",
                    serde_json::json!({ "timeline": timeline1.0, "chapter": 0 }),
                ),
                ("at", Value::from(0)),
            ]),
        )?;
        session.execute(
            "playlist.moveItem",
            &obj(&[
                ("playlist", Value::from(playlist)),
                ("from", Value::from(3)),
                ("to", Value::from(0)),
            ]),
        )?;
        let items = session
            .project
            .playlist(playlist)
            .map(|list| list.items.clone())
            .ok_or("missing playlist")?;
        assert_eq!(
            items,
            vec![
                PlaylistItem::Slideshow(slideshow),
                PlaylistItem::Timeline(timeline1),
                PlaylistItem::Timeline(timeline1),
                PlaylistItem::Timeline(timeline2),
            ]
        );
        assert!(
            session
                .execute(
                    "playlist.addItem",
                    &obj(&[
                        ("playlist", Value::from(playlist)),
                        ("target", Value::from("stop")),
                    ]),
                )
                .is_err()
        );

        let problems = session.project.check();
        assert!(!has_errors(&problems));

        Ok(())
    }

    /// M6.1274: `playlist.addItem` adds a timeline from a chapter ("chapter", or a chapter link as "target") and a
    /// chapter playlist from an entry ("entry", or a link to it), each in one undo step; a chapter or an entry that is
    /// not there, or one without its title, is refused.
    #[test]
    fn a_playlist_item_plays_from_a_chapter_or_an_entry() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let mut session = Session::new();
        let asset = session.project.add_asset(Path::new("movie.m2v"))?;
        let timeline = session.project.add_timeline(asset, None)?;
        for seconds in [10, 20] {
            let _ = session
                .project
                .add_chapter(timeline, Tick(254_016_000_000 * seconds), None)?;
        }
        let list = session.project.add_chapter_playlist(timeline, None)?;
        for chapter in [2, 1] {
            let _ = session
                .project
                .add_chapter_playlist_entry(list, chapter, None)?;
        }
        let playlist = session.project.add_playlist(None)?;
        let t = timeline.0;
        for params in [
            json!({ "timeline": t, "chapter": 2 }),
            json!({ "chapterPlaylist": list, "entry": 1 }),
            json!({ "timeline": t, "chapter": 0 }),
            json!({ "target": { "timeline": t, "chapter": 1 } }),
            json!({ "target": { "chapterPlaylist": list, "entry": 0 } }),
            json!({ "target": { "chapterPlaylist": list } }),
        ] {
            let mut params = params;
            params["playlist"] = Value::from(playlist);
            let _ = session.execute("playlist.addItem", &params)?;
        }
        let items = |session: &Session| {
            session
                .project
                .playlist(playlist)
                .map(|found| found.items.clone())
                .unwrap_or_default()
        };
        let chapter = |chapter| PlaylistItem::TimelineChapter {
            id: timeline,
            chapter,
        };
        let entry = |entry| PlaylistItem::ChapterPlaylistEntry { id: list, entry };
        assert_eq!(
            items(&session),
            vec![
                chapter(2),
                entry(1),
                PlaylistItem::Timeline(timeline),
                chapter(1),
                entry(0),
                PlaylistItem::ChapterPlaylist(list),
            ]
        );
        session.undo()?;
        assert_eq!(items(&session).len(), 5);
        for wrong in [
            json!({ "timeline": t, "chapter": 3 }),
            json!({ "chapterPlaylist": list, "entry": 2 }),
            json!({ "chapter": 1 }),
            json!({ "slideshow": 5, "chapter": 1 }),
            json!({ "entry": 0 }),
            json!({ "timeline": t, "entry": 0 }),
            json!({ "timeline": t, "chapter": 5_000_000_000_u64 }),
        ] {
            let mut params = wrong.clone();
            params["playlist"] = Value::from(playlist);
            assert!(
                session.execute("playlist.addItem", &params).is_err(),
                "{wrong}"
            );
        }
        assert_eq!(items(&session).len(), 5);
        Ok(())
    }

    /// M6.1526: a slideshow command's length given by none of "seconds", "timecode" and "time" names all three (it
    /// named "timecode" and "time" only); Paste Attributes takes a transition's length as a timecode too, as its
    /// parameters now say.
    #[test]
    fn a_missing_length_names_its_three_parameters() -> Result<(), Box<dyn Error>> {
        use serde_json::json;
        let mut session = Session::new();
        let picture = session.project.add_asset(Path::new("a.png"))?;
        let show = session.project.add_slideshow(None)?;
        for _ in 0..2 {
            let _ = session
                .project
                .add_slide(show, picture, Tick(5 * 254_016_000_000))?;
        }
        let missing = "missing parameter \"seconds\", \"timecode\" or \"time\"";
        let paste = |transition: Value| json!({"slideshow": show, "slides": [0], "transition": transition, "panZoom": false});
        for (command, params) in [
            (
                "slideshow.setSlideDuration",
                json!({"slideshow": show, "slide": 0}),
            ),
            ("slideshow.setDefaultDuration", json!({"slideshow": show})),
            ("slideshow.pasteAttributes", paste(json!({"kind": "wipe"}))),
        ] {
            let error = session.execute(command, &params).err();
            assert_eq!(error.as_deref(), Some(missing), "{command}");
        }
        let timecode = json!({"kind": "wipe", "timecode": "00;00;01;00"});
        let _ = session.execute("slideshow.pasteAttributes", &paste(timecode))?;
        let pasted = session
            .project
            .slideshow(show)
            .and_then(|found| found.slides.first())
            .and_then(|slide| slide.transition_out);
        assert_eq!(pasted.map(|found| found.kind), Some(TransitionKind::Wipe));
        // 30 frames at NTSC's 29.97 (Session::new's disc).
        let second = Tick(254_016_000_000 * 1001 / 1000);
        assert_eq!(pasted.map(|found| found.duration), Some(second));
        Ok(())
    }

    #[test]
    fn audio_clips_are_listed_and_undone() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("lists-audio-clips")?;
        let first = dir.join("a.wav");
        let second = dir.join("b.wav");
        File::create(&first)?;
        File::create(&second)?;
        let mut session = Session::new();
        let a = session.project.add_asset(&first)?;
        let b = session.project.add_asset(&second)?;
        let slideshow = session.project.add_slideshow(None)?;
        // An older single audio becomes the first clip when a second one is added.
        session.execute(
            "slideshow.setAudio",
            &obj(&[
                ("slideshow", Value::from(slideshow)),
                ("asset", Value::from(a.0)),
            ]),
        )?;
        session.execute(
            "slideshow.addAudioClip",
            &obj(&[
                ("slideshow", Value::from(slideshow)),
                ("asset", Value::from(b.0)),
            ]),
        )?;
        let clips = |session: &Session| {
            session
                .project
                .slideshow(slideshow)
                .map(|show| show.audio_list())
                .unwrap_or_default()
        };
        assert_eq!(clips(&session), vec![a, b]);
        session.execute(
            "slideshow.setAudioOptions",
            &obj(&[
                ("slideshow", Value::from(slideshow)),
                ("loop", Value::Bool(true)),
                ("fit", Value::Bool(true)),
            ]),
        )?;
        let show = session.project.slideshow(slideshow).ok_or("missing")?;
        assert!(show.loop_audio && show.fit_to_audio);
        session.execute(
            "slideshow.removeAudioClip",
            &obj(&[
                ("slideshow", Value::from(slideshow)),
                ("index", Value::from(0)),
            ]),
        )?;
        assert_eq!(clips(&session), vec![b]);
        assert_eq!(
            session
                .project
                .slideshow(slideshow)
                .and_then(|show| show.audio),
            Some(b)
        );
        session.undo()?;
        assert_eq!(clips(&session), vec![a, b]);
        Ok(())
    }

    /// M6.1573: a new slideshow has every sound chosen for it, 105 as in Encore CS6 (99 were the most: nothing was made).
    /// More than there may be are refused with the most and how many are chosen.
    #[test]
    fn a_new_slideshow_has_all_of_105_sounds() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("lists-slideshow-many-sounds")?;
        let mut session = Session::new();
        let mut assets = Vec::new();
        for number in 0..1_005 {
            let path = dir.join(format!("s{number:04}.wav"));
            File::create(&path)?;
            assets.push(Value::from(session.project.add_asset(&path)?.0));
        }
        let picture = dir.join("p.png");
        File::create(&picture)?;
        assets.push(Value::from(session.project.add_asset(&picture)?.0));
        let create = |session: &mut Session, assets: &[Value]| {
            let assets = Value::Array(assets.to_vec());
            session.execute("slideshow.create", &obj(&[("assets", assets)]))
        };
        let before = session.project.slideshows.len();
        assert_eq!(
            create(&mut session, &assets).err().as_deref(),
            Some("a slideshow holds at most 999 sounds: 1005 are chosen")
        );
        assert_eq!(session.project.slideshows.len(), before);
        for count in [105, 999] {
            let made = create(&mut session, assets.get(..count).ok_or("no sounds")?)?;
            let id = value_u64(&made, "slideshow")?;
            let show = session.project.slideshow(id).ok_or("no slideshow")?;
            let sounds: Vec<Value> = show.audio_list().iter().map(|id| id.0.into()).collect();
            assert_eq!(Some(&sounds[..]), assets.get(..count));
            // One more, added on its own.
            let last = assets.get(1_000).and_then(Value::as_u64).ok_or("none")?;
            let more = session
                .project
                .add_slideshow_audio(id, disccraft_project::AssetId(last));
            let refused = more.err().map(|error| error.to_string());
            let full = "invalid project: a slideshow holds at most 999 sounds";
            assert_eq!(refused.as_deref(), (count == 999).then_some(full));
        }
        Ok(())
    }

    /// M6.1562 (docs/encore-behavior.md 9.136): Encore's New ▸ Slideshow with assets chosen in the Project panel makes a
    /// show of them in one step: the pictures are its slides, each the show's slide duration long, in the order of their
    /// names (not the order they were chosen in), the sounds its audio, a video is left out, and the show is named after
    /// the first picture (its asset's name, which has no extension), else the first sound. One undo takes it away.
    #[test]
    fn a_slideshow_is_made_of_the_chosen_assets() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("lists-slideshow-of-chosen")?;
        let mut session = Session::new();
        let mut asset = |name: &str| -> Result<disccraft_project::AssetId, Box<dyn Error>> {
            let path = dir.join(name);
            File::create(&path)?;
            Ok(session.project.add_asset(&path)?)
        };
        let p003 = asset("p003.png")?;
        let p001 = asset("p001.png")?;
        let upper = asset("P002.png")?;
        let wav = asset("a.wav")?;
        let video = asset("v.m2v")?;
        let chosen = |ids: &[disccraft_project::AssetId]| {
            Value::Array(ids.iter().map(|id| Value::from(id.0)).collect())
        };
        let shows_before = session.project.slideshows.len();
        let created = session.execute(
            "slideshow.create",
            &obj(&[
                ("assets", chosen(&[p003, wav, video, p001, upper, p003])),
                ("slideSeconds", Value::from(4)),
            ]),
        )?;
        let id = value_u64(&created, "slideshow")?;
        let show = session.project.slideshow(id).ok_or("no slideshow")?;
        assert_eq!(show.name, "p001");
        let slides: Vec<_> = show.slides.iter().map(|slide| slide.asset).collect();
        assert_eq!(slides, vec![p001, upper, p003]);
        assert!(
            show.slides
                .iter()
                .all(|slide| slide.duration == show.slide_duration)
        );
        assert_eq!(show.audio_list(), vec![wav]);

        // One undo takes the show away; the assets stay.
        session.undo()?;
        assert_eq!(session.project.slideshows.len(), shows_before);
        assert!(session.project.assets.contains_key(&p001));

        // Only a sound: an empty show named after it, with it as its audio. Only a video, or nothing: the empty
        // "Untitled Slideshow". A name asked for wins.
        let sound = session.execute("slideshow.create", &obj(&[("assets", chosen(&[wav]))]))?;
        let show = session
            .project
            .slideshow(value_u64(&sound, "slideshow")?)
            .ok_or("no slideshow")?;
        assert_eq!((show.name.as_str(), show.slides.len()), ("a", 0));
        assert_eq!(show.audio_list(), vec![wav]);
        for assets in [vec![video], Vec::new()] {
            let made = session.execute("slideshow.create", &obj(&[("assets", chosen(&assets))]))?;
            let show = session
                .project
                .slideshow(value_u64(&made, "slideshow")?)
                .ok_or("no slideshow")?;
            assert!(show.name.starts_with("Untitled Slideshow"), "{}", show.name);
            assert!(show.slides.is_empty() && show.audio_list().is_empty());
        }
        let named = session.execute(
            "slideshow.create",
            &obj(&[("assets", chosen(&[p001])), ("name", Value::from("Trip"))]),
        )?;
        let show = session
            .project
            .slideshow(value_u64(&named, "slideshow")?)
            .ok_or("no slideshow")?;
        assert_eq!((show.name.as_str(), show.slides.len()), ("Trip", 1));

        // An id that is no asset's, or not an id, is refused, and nothing is made.
        let shows = session.project.slideshows.len();
        for assets in [Value::from(vec![p001.0, 999_999]), Value::from("p001")] {
            assert!(
                session
                    .execute("slideshow.create", &obj(&[("assets", assets)]))
                    .is_err()
            );
        }
        assert_eq!(session.project.slideshows.len(), shows);
        Ok(())
    }

    /// M6.1574 (docs/encore-behavior.md 9.137): New ▸ Slideshow puts the chosen pictures and sounds in Encore's order of
    /// names: a sign before the digits, the digits as digits ("x10" before "x2"), the letters without case or accents
    /// and past a hyphen or an apostrophe, a katakana before its hiragana, the kana before the kanji. A show named after
    /// an asset is numbered when a timeline or a show has that name, as Encore's second "a b" was "a b 2". (The names
    /// went in their lower-case order, "1" before "_u" and "éa" after "f", and a second show of them had the same name.)
    #[test]
    fn a_slideshow_goes_in_encores_order_of_names() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("lists-slideshow-name-order")?;
        let mut session = Session::new();
        let mut assets =
            |names: &[&str]| -> Result<Vec<disccraft_project::AssetId>, Box<dyn Error>> {
                let mut ids = Vec::new();
                for name in names {
                    let path = dir.join(name);
                    File::create(&path)?;
                    ids.push(session.project.add_asset(&path)?);
                }
                Ok(ids)
            };
        let first = assets(&[
            "亜.png",
            "あ.png",
            "ア.png",
            "z.png",
            "x9.png",
            "x2.png",
            "x10.png",
            "AC.png",
            "Ab.png",
            "aa.png",
            "1.png",
            "_u.png",
            "Zeta.wav",
            "s9.wav",
            "s10.wav",
            "Beta.wav",
            "alpha.wav",
        ])?;
        let second = assets(&[
            "アイ.png",
            "ああ.png",
            "f.png",
            "eb.png",
            "éa.png",
            "a'e.png",
            "a-d.png",
            "ac.png",
            "a1.png",
            "a b.png",
        ])?;
        let chosen = |ids: &[disccraft_project::AssetId]| {
            Value::Array(ids.iter().map(|id| Value::from(id.0)).collect())
        };
        let named = |session: &Session, ids: Vec<disccraft_project::AssetId>| -> Vec<String> {
            ids.iter()
                .filter_map(|id| session.project.assets.get(id))
                .map(|asset| asset.name.clone())
                .collect()
        };
        let made = |session: &mut Session,
                    ids: &[disccraft_project::AssetId]|
         -> Result<u64, Box<dyn Error>> {
            let created = session.execute("slideshow.create", &obj(&[("assets", chosen(ids))]))?;
            value_u64(&created, "slideshow")
        };
        let id = made(&mut session, &first)?;
        let show = session.project.slideshow(id).ok_or("no slideshow")?;
        let (name, slides, sounds) = (
            show.name.clone(),
            show.slides.iter().map(|slide| slide.asset).collect(),
            show.audio_list(),
        );
        assert_eq!(
            named(&session, slides),
            [
                "_u", "1", "aa", "Ab", "AC", "x10", "x2", "x9", "z", "ア", "あ", "亜"
            ]
        );
        assert_eq!(
            named(&session, sounds),
            ["alpha", "Beta", "s10", "s9", "Zeta"]
        );
        assert_eq!(name, "_u");
        let id = made(&mut session, &second)?;
        let show = session.project.slideshow(id).ok_or("no slideshow")?;
        let slides = show.slides.iter().map(|slide| slide.asset).collect();
        assert_eq!(
            named(&session, slides),
            [
                "a b", "a1", "ac", "a-d", "a'e", "éa", "eb", "f", "ああ", "アイ"
            ]
        );

        // The same pictures again: "_u 2"; the sounds alone: "alpha", then "alpha 2". A name asked for is kept as it is.
        let again = made(&mut session, &first)?;
        let name =
            |session: &Session, id| session.project.slideshow(id).map(|show| show.name.clone());
        assert_eq!(name(&session, again).as_deref(), Some("_u 2"));
        let sounds = first.get(12..).ok_or("no sounds")?;
        let alone = made(&mut session, sounds)?;
        assert_eq!(name(&session, alone).as_deref(), Some("alpha"));
        let after = made(&mut session, sounds)?;
        assert_eq!(name(&session, after).as_deref(), Some("alpha 2"));
        let typed = session.execute(
            "slideshow.create",
            &obj(&[("assets", chosen(sounds)), ("name", Value::from("alpha"))]),
        )?;
        let typed = value_u64(&typed, "slideshow")?;
        assert_eq!(name(&session, typed).as_deref(), Some("alpha"));
        Ok(())
    }

    /// M6.1273: slides dragged in the viewer go to the gap together, in the show's order, with one undo; a slide pans
    /// in any of Encore's sixteen ways, and a pan it does not know is refused with the names it does.
    #[test]
    fn slides_are_reordered_and_pan_every_way() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("lists-slide-order")?;
        let mut session = Session::new();
        let slideshow = session.project.add_slideshow(None)?;
        let mut assets = Vec::new();
        for name in ["a.png", "b.png", "c.png", "d.png"] {
            let image = dir.join(name);
            File::create(&image)?;
            let asset = session.project.add_asset(&image)?;
            session
                .project
                .add_slide(slideshow, asset, Tick(254_016_000_000))?;
            assets.push(asset);
        }
        let order = |session: &Session| -> Vec<usize> {
            session
                .project
                .slideshow(slideshow)
                .map(|show| {
                    show.slides
                        .iter()
                        .filter_map(|slide| assets.iter().position(|asset| *asset == slide.asset))
                        .collect()
                })
                .unwrap_or_default()
        };
        let moved = session.execute(
            "slideshow.moveSlides",
            &obj(&[
                ("slideshow", Value::from(slideshow)),
                ("slides", serde_json::json!([3, 0])),
                ("before", Value::from(2)),
            ]),
        )?;
        assert_eq!(order(&session), vec![1, 0, 3, 2]);
        assert_eq!(moved.get("slides"), Some(&serde_json::json!([1, 2])));
        session.undo()?;
        assert_eq!(order(&session), vec![0, 1, 2, 3]);
        for wrong in [
            serde_json::json!([4]),
            serde_json::json!([1, 1]),
            serde_json::json!("1"),
        ] {
            let refused = session.execute(
                "slideshow.moveSlides",
                &obj(&[
                    ("slideshow", Value::from(slideshow)),
                    ("slides", wrong),
                    ("before", Value::from(0)),
                ]),
            );
            assert!(refused.is_err());
        }
        assert_eq!(order(&session), vec![0, 1, 2, 3]);

        let effect = |session: &Session| {
            session
                .project
                .slideshow(slideshow)
                .and_then(|show| show.slides.first())
                .and_then(|slide| slide.effect)
        };
        for pan in disccraft_project::SlidePan::ALL {
            session.execute(
                "slideshow.setSlideEffect",
                &obj(&[
                    ("slideshow", Value::from(slideshow)),
                    ("slide", Value::from(0)),
                    ("pan", Value::from(pan.as_str())),
                ]),
            )?;
            assert_eq!(effect(&session).map(|effect| effect.pan), Some(pan));
        }
        let refused = session.execute(
            "slideshow.setSlideEffect",
            &obj(&[
                ("slideshow", Value::from(slideshow)),
                ("slide", Value::from(0)),
                ("pan", Value::from("sideways")),
            ]),
        );
        let message = refused.err().unwrap_or_default();
        assert!(message.contains("northwestToCenter"), "{message}");
        Ok(())
    }

    /// M6.1276, as in Encore: slides chosen together are removed in one step (Remove Slides); Random Pan & Zoom writes
    /// a pan and zoom into every slide, over its own, and one undo gives the slides theirs back; off turns them all off.
    #[test]
    fn slides_are_removed_together_and_take_random_pan_and_zoom() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("lists-slide-random")?;
        let mut session = Session::new();
        let slideshow = session.project.add_slideshow(None)?;
        let mut assets = Vec::new();
        for name in ["a.png", "b.png", "c.png", "d.png"] {
            let image = dir.join(name);
            File::create(&image)?;
            let asset = session.project.add_asset(&image)?;
            session
                .project
                .add_slide(slideshow, asset, Tick(254_016_000_000))?;
            assets.push(asset);
        }
        let order = |session: &Session| -> Vec<usize> {
            session
                .project
                .slideshow(slideshow)
                .map(|show| {
                    show.slides
                        .iter()
                        .filter_map(|slide| assets.iter().position(|asset| *asset == slide.asset))
                        .collect()
                })
                .unwrap_or_default()
        };
        let show = Value::from(slideshow);
        session.execute(
            "slideshow.removeSlides",
            &obj(&[
                ("slideshow", show.clone()),
                ("slides", serde_json::json!([3, 1])),
            ]),
        )?;
        assert_eq!(order(&session), vec![0, 2]);
        assert_eq!(session.undo_label(), Some("Remove Slides"));
        session.undo()?;
        assert_eq!(order(&session), vec![0, 1, 2, 3]);
        let refused = session.execute(
            "slideshow.removeSlides",
            &obj(&[
                ("slideshow", show.clone()),
                ("slides", serde_json::json!([0, 4])),
            ]),
        );
        assert!(refused.is_err());
        assert_eq!(order(&session), vec![0, 1, 2, 3]);

        let effects = |session: &Session| -> Vec<Option<disccraft_project::SlideEffect>> {
            session
                .project
                .slideshow(slideshow)
                .map(|show| show.slides.iter().map(|slide| slide.effect).collect())
                .unwrap_or_default()
        };
        session.execute(
            "slideshow.setSlideEffect",
            &obj(&[
                ("slideshow", show.clone()),
                ("slide", Value::from(1)),
                ("pan", Value::from("up")),
            ]),
        )?;
        let own = effects(&session);
        let random = |on: bool, seed: Option<u64>| {
            let mut params = vec![("slideshow", show.clone()), ("on", Value::from(on))];
            params.extend(seed.map(|seed| ("seed", Value::from(seed))));
            obj(&params)
        };
        session.execute("slideshow.setRandomPanZoom", &random(true, Some(5)))?;
        let picked = effects(&session);
        assert!(picked.iter().all(Option::is_some), "{picked:?}");
        assert_ne!(picked, own);
        session.undo()?;
        assert_eq!(effects(&session), own);
        session.execute("slideshow.setRandomPanZoom", &random(true, Some(5)))?;
        assert_eq!(effects(&session), picked, "the same seed, the same picks");
        session.execute("slideshow.setRandomPanZoom", &random(false, None))?;
        assert!(effects(&session).iter().all(Option::is_none));
        session.execute("slideshow.setRandomPanZoom", &random(true, None))?;
        assert!(effects(&session).iter().all(Option::is_some));
        assert!(
            session
                .execute(
                    "slideshow.setRandomPanZoom",
                    &obj(&[
                        ("slideshow", show),
                        ("on", Value::from(true)),
                        ("seed", Value::from(-1))
                    ]),
                )
                .is_err()
        );
        Ok(())
    }

    /// M6.1280: pictures dropped on the slideshow go in at the gap as one step ("Add Slides"); Paste Attributes gives
    /// the chosen slides the copied transition and Pan & Zoom as one step, the last slide left as it is (M6.1283: a
    /// slide's transition is the cut out of it); a slide's Pan & Zoom turned off keeps its values, and on again plays
    /// them.
    #[test]
    fn pictures_are_added_at_a_gap_and_attributes_pasted() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("lists-slide-paste")?;
        let mut session = Session::new();
        let slideshow = session.project.add_slideshow(None)?;
        let mut assets = Vec::new();
        for name in ["a.png", "b.png", "c.png", "d.png", "e.wav"] {
            let file = dir.join(name);
            File::create(&file)?;
            assets.push(session.project.add_asset(&file)?);
        }
        for asset in assets.iter().take(2) {
            session
                .project
                .add_slide(slideshow, *asset, Tick(254_016_000_000))?;
        }
        let order = |session: &Session| -> Vec<usize> {
            session
                .project
                .slideshow(slideshow)
                .map(|show| {
                    show.slides
                        .iter()
                        .filter_map(|slide| assets.iter().position(|asset| *asset == slide.asset))
                        .collect()
                })
                .unwrap_or_default()
        };
        let show = Value::from(slideshow);
        let ids = |picks: &[usize]| -> Value {
            Value::Array(
                picks
                    .iter()
                    .filter_map(|pick| assets.get(*pick))
                    .map(|asset| Value::from(asset.0))
                    .collect(),
            )
        };
        let added = session.execute(
            "slideshow.addSlides",
            &obj(&[
                ("slideshow", show.clone()),
                ("assets", ids(&[2, 3])),
                ("before", Value::from(1)),
            ]),
        )?;
        assert_eq!(added["slides"], serde_json::json!([1, 2]));
        assert_eq!(order(&session), vec![0, 2, 3, 1]);
        assert_eq!(session.undo_label(), Some("Add Slides"));
        session.undo()?;
        assert_eq!(order(&session), vec![0, 1]);
        // A sound among them: nothing is added.
        let refused = session.execute(
            "slideshow.addSlides",
            &obj(&[("slideshow", show.clone()), ("assets", ids(&[2, 4]))]),
        );
        assert!(refused.is_err());
        let added = session.execute(
            "slideshow.addSlides",
            &obj(&[("slideshow", show.clone()), ("assets", ids(&[2, 3]))]),
        )?;
        assert_eq!(added["slides"], serde_json::json!([2, 3]));

        let slide = |session: &Session, index: usize| {
            session
                .project
                .slideshow(slideshow)
                .and_then(|show| show.slides.get(index))
                .cloned()
        };
        let pasted = session.execute(
            "slideshow.pasteAttributes",
            &obj(&[
                ("slideshow", show.clone()),
                ("slides", serde_json::json!([0, 2, 3])),
                (
                    "transition",
                    serde_json::json!({ "kind": "wipe", "seconds": 1 }),
                ),
                ("panZoom", Value::from(false)),
                ("pan", Value::from("southToCenter")),
                ("zoom", Value::from("out")),
            ]),
        )?;
        assert_eq!(pasted["slides"], serde_json::json!([0, 2]));
        assert_eq!(session.undo_label(), Some("Paste Attributes"));
        let last = slide(&session, 3).ok_or("slide")?;
        assert_eq!(
            (last.transition_out, last.effect, last.kept_effect),
            (None, None, None)
        );
        for index in [0, 2] {
            let pasted = slide(&session, index).ok_or("slide")?;
            assert_eq!(
                pasted.transition_out.map(|transition| transition.kind),
                Some(TransitionKind::Wipe)
            );
            assert_eq!(pasted.effect, None);
            assert_eq!(
                pasted.pan_zoom().pan,
                disccraft_project::SlidePan::SouthToCenter
            );
        }
        // Turned on, the kept values play.
        session.execute(
            "slideshow.setSlideEffect",
            &obj(&[
                ("slideshow", show.clone()),
                ("slide", Value::from(2)),
                ("on", Value::from(true)),
            ]),
        )?;
        let on = slide(&session, 2).ok_or("slide")?;
        assert_eq!(
            on.effect.map(|effect| (effect.pan, effect.zoom)),
            Some((
                disccraft_project::SlidePan::SouthToCenter,
                disccraft_project::SlideZoom::Out
            ))
        );
        // The slideshow's transition again, and Pan & Zoom on with the default values.
        session.execute(
            "slideshow.pasteAttributes",
            &obj(&[
                ("slideshow", show.clone()),
                ("slides", serde_json::json!([2])),
                ("transition", Value::Null),
                ("panZoom", Value::from(true)),
            ]),
        )?;
        let reset = slide(&session, 2).ok_or("slide")?;
        assert_eq!(
            (reset.transition_out, reset.effect),
            (None, Some(disccraft_project::SlideEffect::default()))
        );
        let bad = session.execute(
            "slideshow.pasteAttributes",
            &obj(&[
                ("slideshow", show),
                ("slides", serde_json::json!([2])),
                (
                    "transition",
                    serde_json::json!({ "kind": "wipe", "seconds": 60 }),
                ),
                ("panZoom", Value::from(true)),
            ]),
        );
        assert!(bad.is_err());
        Ok(())
    }

    #[test]
    fn slide_scales_are_set_and_undone() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("lists-slide-scales")?;
        let image = dir.join("slide.png");
        File::create(&image)?;
        let mut session = Session::new();
        let asset = session.project.add_asset(&image)?;
        let slideshow = session.project.add_slideshow(None)?;
        session
            .project
            .add_slide(slideshow, asset, Tick(254_016_000_000))?;
        let current = |session: &Session| {
            session
                .project
                .slideshow(slideshow)
                .and_then(|show| show.slides.first())
                .map(|slide| slide.scale)
        };
        session.execute(
            "slideshow.setSlideScale",
            &obj(&[
                ("slideshow", Value::from(slideshow)),
                ("slide", Value::from(0)),
                ("scale", Value::from("scaleAndCrop")),
            ]),
        )?;
        assert_eq!(current(&session), Some(SlideScale::ScaleAndCrop));
        session.undo()?;
        assert_eq!(current(&session), Some(SlideScale::ScaleAndMatte));

        // A slide's own transition: the show's length unless given; null follows the show again.
        let own = |session: &Session| {
            session
                .project
                .slideshow(slideshow)
                .and_then(|show| show.slides.first())
                .and_then(|slide| slide.transition_out)
        };
        session.execute(
            "slideshow.setSlideTransition",
            &obj(&[
                ("slideshow", Value::from(slideshow)),
                ("slide", Value::from(0)),
                ("kind", Value::from("wipe")),
            ]),
        )?;
        let show_length = session
            .project
            .slideshow(slideshow)
            .map(|show| show.transition_duration)
            .ok_or("slideshow")?;
        assert_eq!(
            own(&session),
            Some(SlideTransition {
                kind: TransitionKind::Wipe,
                duration: show_length,
            })
        );
        session.execute(
            "slideshow.setSlideTransition",
            &obj(&[
                ("slideshow", Value::from(slideshow)),
                ("slide", Value::from(0)),
                ("kind", Value::from("wipe")),
                ("seconds", Value::from(1)),
            ]),
        )?;
        assert_eq!(
            own(&session).map(|t| t.duration),
            Some(Tick(254_016_000_000))
        );
        session.execute(
            "slideshow.setSlideTransition",
            &obj(&[
                ("slideshow", Value::from(slideshow)),
                ("slide", Value::from(0)),
                ("kind", Value::Null),
            ]),
        )?;
        assert_eq!(own(&session), None);
        session.undo()?;
        assert!(own(&session).is_some());
        assert!(
            session
                .execute(
                    "slideshow.setSlideScale",
                    &obj(&[
                        ("slideshow", Value::from(slideshow)),
                        ("slide", Value::from(0)),
                        ("scale", Value::from("stretch")),
                    ]),
                )
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn transitions_are_set_and_undone() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let created = session.execute("slideshow.create", &obj(&[]))?;
        let slideshow = value_u64(&created, "slideshow")?;
        let current = |session: &Session| {
            session
                .project
                .slideshow(slideshow)
                .map(|show| (show.transition, show.transition_duration))
        };
        session.execute(
            "slideshow.setTransition",
            &obj(&[
                ("slideshow", Value::from(slideshow)),
                ("kind", Value::from("crossDissolve")),
                ("seconds", Value::from(1)),
            ]),
        )?;
        assert_eq!(
            current(&session),
            Some((TransitionKind::CrossDissolve, Tick(254_016_000_000)))
        );
        // Only the kind: the length stays.
        session.execute(
            "slideshow.setTransition",
            &obj(&[
                ("slideshow", Value::from(slideshow)),
                ("kind", Value::from("wipe")),
            ]),
        )?;
        assert_eq!(
            current(&session),
            Some((TransitionKind::Wipe, Tick(254_016_000_000)))
        );
        session.undo()?;
        assert_eq!(
            current(&session),
            Some((TransitionKind::CrossDissolve, Tick(254_016_000_000)))
        );
        // M6.1283: Encore's other fourteen too; an unknown one is refused with the list.
        for kind in ["gradientWipe", "pageTurn", "cubeSpin", "irisRound"] {
            session.execute(
                "slideshow.setTransition",
                &obj(&[
                    ("slideshow", Value::from(slideshow)),
                    ("kind", Value::from(kind)),
                ]),
            )?;
            assert_eq!(current(&session).map(|(kind, _)| kind.as_str()), Some(kind));
        }
        let unknown = session.execute(
            "slideshow.setTransition",
            &obj(&[
                ("slideshow", Value::from(slideshow)),
                ("kind", Value::from("random")),
            ]),
        );
        assert!(unknown.is_err_and(|error| error.contains("\"tumbleAway\"")));
        session.execute(
            "slideshow.setManualAdvance",
            &obj(&[
                ("slideshow", Value::from(slideshow)),
                ("manual", Value::Bool(true)),
            ]),
        )?;
        assert_eq!(
            session
                .project
                .slideshow(slideshow)
                .map(|show| show.manual_advance),
            Some(true)
        );
        session.undo()?;
        assert_eq!(
            session
                .project
                .slideshow(slideshow)
                .map(|show| show.manual_advance),
            Some(false)
        );
        // One slide's own Manual Advance: only that slide is held; the show's holds them all.
        let dir = TempDir::new("slide-manual")?;
        let mut pictures = Vec::new();
        for name in ["a.png", "b.png", "c.png"] {
            let path = dir.join(name);
            fs::write(&path, b"fake")?;
            let asset = value_u64(
                &session.execute(
                    "asset.import",
                    &obj(&[("path", Value::String(path.to_string_lossy().into_owned()))]),
                )?,
                "asset",
            )?;
            session.execute(
                "slideshow.addSlide",
                &obj(&[
                    ("slideshow", Value::from(slideshow)),
                    ("asset", Value::from(asset)),
                ]),
            )?;
            pictures.push(asset);
        }
        let held = |session: &Session| {
            session
                .project
                .slideshow(slideshow)
                .map(|show| show.held_slides(99))
        };
        assert_eq!(held(&session), Some(vec![false, false, false]));
        session.execute(
            "slideshow.setManualAdvance",
            &obj(&[
                ("slideshow", Value::from(slideshow)),
                ("slide", Value::from(1)),
                ("manual", Value::Bool(true)),
            ]),
        )?;
        assert_eq!(held(&session), Some(vec![false, true, false]));
        assert_eq!(
            session
                .project
                .slideshow(slideshow)
                .map(|show| show.manual_advance),
            Some(false)
        );
        // A slide that is not there is an error and changes nothing.
        assert!(
            session
                .execute(
                    "slideshow.setManualAdvance",
                    &obj(&[
                        ("slideshow", Value::from(slideshow)),
                        ("slide", Value::from(9)),
                        ("manual", Value::Bool(true)),
                    ]),
                )
                .is_err()
        );
        session.execute(
            "slideshow.setManualAdvance",
            &obj(&[
                ("slideshow", Value::from(slideshow)),
                ("manual", Value::Bool(true)),
            ]),
        )?;
        assert_eq!(held(&session), Some(vec![true, true, true]));
        session.undo()?;
        session.undo()?;
        assert_eq!(held(&session), Some(vec![false, false, false]));
        for params in [
            obj(&[
                ("slideshow", Value::from(slideshow)),
                ("kind", Value::from("spin")),
            ]),
            obj(&[
                ("slideshow", Value::from(slideshow)),
                ("seconds", Value::from(60)),
            ]),
        ] {
            assert!(session.execute("slideshow.setTransition", &params).is_err());
        }
        Ok(())
    }

    /// M6.1286: Encore's options of a transition, a slide's and the show's, kept whatever the kind, pasted, undone.
    #[test]
    fn transition_options_are_set_pasted_and_undone() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("lists-transition-options")?;
        let mut session = Session::new();
        let slideshow = session.project.add_slideshow(None)?;
        for name in ["a.png", "b.png", "c.png"] {
            let file = dir.join(name);
            File::create(&file)?;
            let asset = session.project.add_asset(&file)?;
            session
                .project
                .add_slide(slideshow, asset, Tick(254_016_000_000))?;
        }
        let show = Value::from(slideshow);
        let slide_options = |session: &Session, index: usize| {
            session
                .project
                .slideshow(slideshow)
                .and_then(|show| show.slides.get(index))
                .map(|slide| slide.transition_options)
        };
        session.execute(
            "slideshow.setSlideTransition",
            &obj(&[
                ("slideshow", show.clone()),
                ("slide", Value::from(0)),
                ("kind", Value::from("wipe")),
                ("direction", Value::from("northwestToSoutheast")),
                ("borderWidth", Value::from(12)),
                ("borderColor", serde_json::json!([255, 0, 255])),
                ("antiAliasing", Value::from("medium")),
            ]),
        )?;
        let set = TransitionOptions {
            direction: TransitionDirection::NorthwestToSoutheast,
            border_width: 12,
            border_color: [255, 0, 255],
            anti_aliasing: TransitionAntiAliasing::Medium,
            ..TransitionOptions::default()
        };
        assert_eq!(slide_options(&session, 0), Some(set));
        // Another kind, and only one option: the others stay, as Encore keeps them.
        session.execute(
            "slideshow.setSlideTransition",
            &obj(&[
                ("slideshow", show.clone()),
                ("slide", Value::from(0)),
                ("kind", Value::from("irisRound")),
                ("reverse", Value::from(true)),
                ("position", serde_json::json!([1000, 600])),
            ]),
        )?;
        let reversed = TransitionOptions {
            reverse: true,
            position: [1000, 600],
            ..set
        };
        assert_eq!(slide_options(&session, 0), Some(reversed));
        session.undo()?;
        assert_eq!(slide_options(&session, 0), Some(set));
        // Copy and paste: all of them; left out, the first ones.
        session.execute(
            "slideshow.pasteAttributes",
            &obj(&[
                ("slideshow", show.clone()),
                ("slides", serde_json::json!([1])),
                (
                    "transition",
                    serde_json::json!({ "kind": "zoom", "seconds": 1 }),
                ),
                (
                    "transitionOptions",
                    serde_json::json!({ "borderColor": [255, 0, 255], "position": [360, 240] }),
                ),
                ("panZoom", Value::from(false)),
            ]),
        )?;
        let pasted = TransitionOptions {
            border_color: [255, 0, 255],
            position: [360, 240],
            ..TransitionOptions::default()
        };
        assert_eq!(slide_options(&session, 1), Some(pasted));
        session.execute(
            "slideshow.pasteAttributes",
            &obj(&[
                ("slideshow", show.clone()),
                ("slides", serde_json::json!([0])),
                ("transition", Value::Null),
                ("panZoom", Value::from(false)),
            ]),
        )?;
        assert_eq!(
            slide_options(&session, 0),
            Some(TransitionOptions::default())
        );
        // The show's own.
        session.execute(
            "slideshow.setTransition",
            &obj(&[
                ("slideshow", show.clone()),
                ("direction", Value::from("southToNorth")),
            ]),
        )?;
        assert_eq!(
            session
                .project
                .slideshow(slideshow)
                .map(|show| show.transition_options.direction),
            Some(TransitionDirection::SouthToNorth)
        );
        for (name, value) in [
            ("direction", Value::from("up")),
            ("reverse", Value::from(1)),
            ("borderWidth", Value::from(1001)),
            ("borderWidth", Value::from(-1)),
            ("borderColor", serde_json::json!([256, 0, 0])),
            ("borderColor", serde_json::json!([0, 0])),
            ("antiAliasing", Value::from("ultra")),
            ("position", serde_json::json!([10_001, 0])),
            ("position", serde_json::json!([0, 0, 0])),
        ] {
            let params = obj(&[
                ("slideshow", show.clone()),
                ("slide", Value::from(0)),
                ("kind", Value::from("wipe")),
                (name, value),
            ]);
            assert!(
                session
                    .execute("slideshow.setSlideTransition", &params)
                    .is_err(),
                "{params}"
            );
        }
        Ok(())
    }

    #[test]
    fn slideshow_and_playlist_commands() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("lists-slideshow-playlist")?;
        run_slideshow_and_playlist(&dir)
    }

    #[test]
    fn unknown_asset_rejected() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let created = session.execute("slideshow.create", &obj(&[]))?;
        let slideshow = value_u64(&created, "slideshow")?;

        let result = session.execute(
            "slideshow.addSlide",
            &obj(&[
                ("slideshow", Value::from(slideshow)),
                ("asset", Value::from(999_999)),
                ("seconds", Value::from(5)),
            ]),
        );

        assert!(result.is_err());
        Ok(())
    }
}
