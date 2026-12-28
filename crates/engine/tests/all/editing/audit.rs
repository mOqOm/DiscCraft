//! What must hold of a project whatever was done to it. Written from what the parts mean, not with
//! `Project::check`, whose gaps it is there to find too.

use std::collections::{BTreeMap, BTreeSet};

use disccraft_engine::Session;
use disccraft_project::{
    AssetKind, GraphicKind, Link, MenuBackground, PlaylistItem, Project, Rect, Tick, TimelineId,
};
use serde_json::json;

/// The problems found, gathered.
#[derive(Default)]
struct Wrong(Vec<String>);

impl Wrong {
    fn unless(&mut self, holds: bool, what: impl FnOnce() -> String) {
        if !holds && self.0.len() < 8 {
            self.0.push(what());
        }
    }
}

/// What is wrong with the session's project; nothing when it is whole.
pub fn audit(session: &mut Session) -> Vec<String> {
    let mut wrong = Wrong::default();
    let project = &session.project;
    ids(project, &mut wrong);
    links(project, &mut wrong);
    lists(project, &mut wrong);
    menus(project, &mut wrong);
    settings(project, &mut wrong);
    let timelines: Vec<TimelineId> = project.timelines.keys().copied().collect();
    for id in timelines {
        // M6.1603: a clip with nothing left to play (its in point past the end of a shorter file put in its place) leaves
        // the timeline of no length the check can tell, which it names (and the build stops): nothing is past its end.
        let length = match session.execute("timeline.clips", &json!({ "timeline": id.0 })) {
            Ok(clips) => Some(Tick(clips["duration"].as_i64().unwrap_or(0))),
            Err(error) if error.to_string().ends_with(" has no length") => None,
            Err(_) => Some(Tick(0)),
        };
        timeline(&session.project, id, length, &mut wrong);
    }
    wrong.0
}

fn ids(project: &Project, wrong: &mut Wrong) {
    let mut seen = BTreeSet::new();
    let every = (project.assets.keys().map(|id| id.0))
        .chain(project.timelines.keys().map(|id| id.0))
        .chain(project.menus.keys().map(|id| id.0))
        .chain(project.slideshows.keys().copied())
        .chain(project.playlists.keys().copied())
        .chain(project.chapter_playlists.keys().copied())
        .chain(project.folders.keys().copied());
    for id in every {
        wrong.unless(seen.insert(id), || {
            format!("two items have the number {id}")
        });
        wrong.unless(id > 0 && id < project.next_id, || {
            format!("the number {id} is given again (next {})", project.next_id)
        });
    }
    for (item, folder) in &project.placements {
        wrong.unless(seen.contains(item), || {
            format!("a folder holds {item}, which is gone")
        });
        wrong.unless(project.folders.contains_key(folder), || {
            format!("{item} is in folder {folder}, which is gone")
        });
    }
    for (id, folder) in &project.folders {
        let mut up = folder.parent;
        let mut levels = 0;
        while let Some(parent) = up {
            levels += 1;
            wrong.unless(project.folders.contains_key(&parent), || {
                format!("folder {id} is in folder {parent}, which is gone")
            });
            if levels > project.folders.len() {
                wrong.unless(false, || format!("folder {id} is in itself"));
                break;
            }
            up = project
                .folders
                .get(&parent)
                .and_then(|folder| folder.parent);
        }
    }
    for node in project.flowchart.keys() {
        wrong.unless(*node == 0 || seen.contains(node), || {
            format!("the Flowchart has a place for {node}, which is gone")
        });
    }
}

/// Every link of the project, with what has it.
fn every_link(project: &Project) -> Vec<(String, &Link)> {
    let mut out: Vec<(String, &Link)> = vec![
        ("first play".to_owned(), &project.settings.first_play),
        (
            "the title button".to_owned(),
            &project.settings.title_remote,
        ),
    ];
    if let Some(link) = &project.settings.first_play_override {
        out.push(("the disc's override".to_owned(), link));
    }
    for (id, menu) in &project.menus {
        out.push((format!("menu {id}'s end action"), &menu.end_action));
        if let Some(link) = &menu.override_link {
            out.push((format!("menu {id}'s override"), link));
        }
        for (index, button) in menu.buttons.iter().enumerate() {
            out.push((format!("menu {id}'s button {index}"), &button.link));
            if let Some(link) = &button.override_link {
                out.push((format!("menu {id}'s button {index}'s override"), link));
            }
        }
    }
    for (id, timeline) in &project.timelines {
        out.push((format!("timeline {id}'s end action"), &timeline.end_action));
        out.push((
            format!("timeline {id}'s menu remote"),
            &timeline.menu_remote,
        ));
        out.push((format!("timeline {id}'s pop-up menu"), &timeline.popup_menu));
        out.push((
            format!("timeline {id}'s parental alternative"),
            &timeline.parental_alternative,
        ));
        if let Some(link) = &timeline.override_link {
            out.push((format!("timeline {id}'s override"), link));
        }
    }
    for (id, slideshow) in &project.slideshows {
        out.push((
            format!("slideshow {id}'s end action"),
            &slideshow.end_action,
        ));
    }
    for (id, playlist) in &project.playlists {
        out.push((format!("playlist {id}'s end action"), &playlist.end_action));
    }
    for (id, playlist) in &project.chapter_playlists {
        out.push((
            format!("chapter playlist {id}'s end action"),
            &playlist.end_action,
        ));
        if let Some(link) = &playlist.override_link {
            out.push((format!("chapter playlist {id}'s override"), link));
        }
    }
    out
}

fn links(project: &Project, wrong: &mut Wrong) {
    for (what, link) in every_link(project) {
        let there = match link {
            Link::NotSet | Link::Stop | Link::LastMenu | Link::Resume => true,
            Link::Timeline { id, chapter } => project
                .timelines
                .get(id)
                .is_some_and(|timeline| (*chapter as usize) < timeline.chapters.len()),
            Link::Menu { id, button } => project
                .menus
                .get(id)
                .is_some_and(|menu| button.is_none_or(|at| (at as usize) < menu.buttons.len())),
            Link::Playlist { id } => project.playlists.contains_key(id),
            Link::ChapterPlaylist { id, entry } => project
                .chapter_playlists
                .get(id)
                .is_some_and(|list| list.has_entry(*entry)),
            Link::Slideshow { id } => project.slideshows.contains_key(id),
        };
        wrong.unless(there, || {
            // Without the numbers, so that failures of one kind are counted together.
            format!(
                "{what} goes to {}, which is not there",
                serde_json::to_string(link).unwrap()
            )
        });
    }
}

fn is(project: &Project, asset: disccraft_project::AssetId, kinds: &[AssetKind]) -> bool {
    project
        .assets
        .get(&asset)
        .is_some_and(|asset| kinds.contains(&asset.kind))
}

fn lists(project: &Project, wrong: &mut Wrong) {
    for (id, playlist) in &project.playlists {
        for item in &playlist.items {
            let there = match item {
                PlaylistItem::Timeline(id) => project.timelines.contains_key(id),
                PlaylistItem::Slideshow(id) => project.slideshows.contains_key(id),
                PlaylistItem::ChapterPlaylist(id) => project.chapter_playlists.contains_key(id),
                // M6.1274: the chapter or the entry it plays from is there too.
                PlaylistItem::TimelineChapter { id, chapter } => project
                    .timelines
                    .get(id)
                    .is_some_and(|timeline| (*chapter as usize) < timeline.chapters.len()),
                PlaylistItem::ChapterPlaylistEntry { id, entry } => project
                    .chapter_playlists
                    .get(id)
                    .is_some_and(|list| (*entry as usize) < list.chapters.len()),
            };
            wrong.unless(there, || {
                format!("playlist {id} plays {item:?}, which is gone")
            });
        }
    }
    for (id, playlist) in &project.chapter_playlists {
        let chapters = project
            .timelines
            .get(&playlist.timeline)
            .map_or(0, |timeline| timeline.chapters.len());
        for chapter in &playlist.chapters {
            wrong.unless((*chapter as usize) < chapters, || {
                format!("chapter playlist {id} plays chapter {chapter} of {chapters}")
            });
        }
    }
    for (id, show) in &project.slideshows {
        wrong.unless(show.slides.len() <= 99, || {
            format!("slideshow {id} has too many slides")
        });
        for slide in &show.slides {
            wrong.unless(is(project, slide.asset, &[AssetKind::Image]), || {
                format!("slideshow {id} has a slide without a picture")
            });
            wrong.unless(slide.duration > Tick(0), || {
                format!("slideshow {id} has a slide of no length")
            });
        }
        for asset in show.audio_list() {
            wrong.unless(is(project, asset, &[AssetKind::Audio]), || {
                format!("slideshow {id} plays a sound that is gone")
            });
        }
    }
}

fn inside(rect: Rect, (width, height): (u16, u16)) -> bool {
    u32::from(rect.x) + u32::from(rect.w) <= u32::from(width)
        && u32::from(rect.y) + u32::from(rect.h) <= u32::from(height)
        && rect.w > 0
        && rect.h > 0
}

fn menus(project: &Project, wrong: &mut Wrong) {
    let frame = disccraft_project::frame_size(&project.settings);
    for (id, menu) in &project.menus {
        let count = menu.buttons.len();
        wrong.unless(count <= disccraft_project::MOST_MENU_BUTTONS, || {
            format!("menu {id} has {count} buttons")
        });
        wrong.unless((menu.default_button as usize) < count.max(1), || {
            format!(
                "menu {id}'s default button is {} of {count}",
                menu.default_button
            )
        });
        for (index, button) in menu.buttons.iter().enumerate() {
            for route in button.routes.into_iter().flatten() {
                wrong.unless(usize::from(route) <= count, || {
                    format!("menu {id}'s button {index} leads to button {route} of {count}")
                });
            }
            wrong.unless(inside(button.rect, frame), || {
                format!("menu {id}'s button {index} is out of the frame")
            });
            wrong.unless((1..=3).contains(&button.highlight_group), || {
                format!(
                    "menu {id}'s button {index} has highlight group {}",
                    button.highlight_group
                )
            });
            if let Some(asset) = button.transition {
                wrong.unless(is(project, asset, &[AssetKind::Video]), || {
                    format!("menu {id}'s button {index} has a transition that is gone")
                });
            }
        }
        if let Some(first) = menu.page_of {
            let root = project.menus.get(&first);
            wrong.unless(root.is_some_and(|menu| menu.page_of.is_none()), || {
                format!("menu {id} is a page of menu {first}, which is no first page")
            });
        }
        let background = match &menu.background {
            MenuBackground::Color { .. } => true,
            MenuBackground::Image { asset, bottom, .. } => {
                is(project, *asset, &[AssetKind::Image])
                    && bottom.is_none_or(|bottom| is(project, bottom, &[AssetKind::Image]))
            }
            MenuBackground::Video { asset, layers, .. } => {
                is(project, *asset, &[AssetKind::Video])
                    && layers.is_none_or(|layers| is(project, layers, &[AssetKind::Image]))
            }
        };
        wrong.unless(background, || format!("menu {id}'s background is gone"));
        if let Some(asset) = menu.audio {
            wrong.unless(
                is(project, asset, &[AssetKind::Audio, AssetKind::Video]),
                || format!("menu {id}'s sound is gone"),
            );
        }
        for (index, graphic) in menu.graphics.iter().enumerate() {
            if let GraphicKind::Image { asset } = graphic.kind {
                wrong.unless(is(project, asset, &[AssetKind::Image]), || {
                    format!("menu {id}'s graphic {index} is gone")
                });
            }
            wrong.unless(inside(graphic.rect, frame), || {
                format!("menu {id}'s graphic {index} is out of the frame")
            });
        }
        if let Some(background) = menu.popup_background {
            wrong.unless(project.timelines.contains_key(&background.timeline), || {
                format!("menu {id} is shown over a timeline that is gone")
            });
        }
        // M6.1345: a frame scale of a text or a button's text is one that is drawn as it is.
        let drawn = |scale: Option<u16>| {
            scale.is_none_or(|scale| {
                (disccraft_project::MIN_FRAME_SCALE..=disccraft_project::MAX_FRAME_SCALE)
                    .contains(&scale)
            })
        };
        for (index, text) in menu.texts.iter().enumerate() {
            wrong.unless(text.x < frame.0 && text.y < frame.1, || {
                format!("menu {id}'s text {index} is out of the frame")
            });
            wrong.unless(drawn(text.frame_scale), || {
                format!(
                    "menu {id}'s text {index} has the frame scale {:?}",
                    text.frame_scale
                )
            });
        }
        for (index, button) in menu.buttons.iter().enumerate() {
            wrong.unless(drawn(button.label_frame_scale), || {
                format!(
                    "menu {id}'s button {index} has the frame scale {:?}",
                    button.label_frame_scale
                )
            });
        }
        // The frames of a threaded text: each part once, from 0 on, in one text.
        let mut threads: BTreeMap<u32, Vec<u16>> = BTreeMap::new();
        for thread in menu.texts.iter().filter_map(|text| text.thread) {
            threads.entry(thread.id).or_default().push(thread.part);
        }
        for (thread, mut parts) in threads {
            parts.sort_unstable();
            let whole = parts
                .iter()
                .enumerate()
                .all(|(at, part)| at == usize::from(*part));
            wrong.unless(whole && parts.len() > 1, || {
                format!("menu {id}'s text thread {thread} has the parts {parts:?}")
            });
        }
    }
}

fn settings(project: &Project, wrong: &mut Wrong) {
    if let Some(point) = project.settings.layer_break {
        wrong.unless(project.timelines.contains_key(&point.timeline), || {
            "the layer break is in a timeline that is gone".to_owned()
        });
    }
}

fn timeline(project: &Project, id: TimelineId, length: Option<Tick>, wrong: &mut Wrong) {
    let timeline = &project.timelines[&id];
    let rate = project.settings.frame_rate();
    let frames = length.map_or(i64::MAX, |length| rate.frame_at(rate.snap_nearest(length)));
    if let Some(point) = project.settings.layer_break
        && point.timeline == id
    {
        let frame = rate.frame_at(point.time);
        let on_one = rate.tick_of(frame) == point.time;
        wrong.unless(on_one && (0..frames.max(1)).contains(&frame), || {
            format!("the layer break is at frame {frame} of {frames}")
        });
    }
    for video in timeline.videos() {
        // (M6.1336: or a picture, as a still clip.)
        wrong.unless(
            is(project, video, &[AssetKind::Video, AssetKind::Image]),
            || format!("timeline {id} plays a video that is gone"),
        );
    }
    let clips = timeline.videos().len();
    wrong.unless(
        timeline.video_trims.len() <= clips
            && timeline.video_gaps.len() <= clips
            && timeline.still_scales.len() <= clips,
        || format!("timeline {id} has trims, gaps or scales of clips it does not have"),
    );
    // M6.1336: a still clip is as long as it is trimmed to: it always has an end.
    for (clip, video) in timeline.videos().into_iter().enumerate() {
        if is(project, video, &[AssetKind::Image]) {
            wrong.unless(timeline.video_trim(clip).end.is_some(), || {
                format!("timeline {id}'s still clip {clip} has no end")
            });
        }
    }
    for trim in &timeline.video_trims {
        wrong.unless(trim.end.is_none_or(|end| end > trim.start), || {
            format!("timeline {id} has a clip of no length")
        });
    }
    wrong.unless(
        timeline.chapters.first().map(|chapter| chapter.time) == Some(Tick(0)),
        || format!("timeline {id} has no chapter at its start"),
    );
    for pair in timeline.chapters.windows(2) {
        wrong.unless(pair[0].time < pair[1].time, || {
            format!("timeline {id}'s chapters are out of order")
        });
    }
    if !timeline.is_empty() {
        for (index, chapter) in timeline.chapters.iter().enumerate() {
            let frame = rate.frame_at(rate.snap_nearest(chapter.time));
            wrong.unless(frame < frames.max(1), || {
                format!("timeline {id}'s chapter {index} is at frame {frame} of {frames}")
            });
            // (A tick or two of rounding.)
            wrong.unless((rate.tick_of(frame).0 - chapter.time.0).abs() <= 2, || {
                format!("timeline {id}'s chapter {index} is between two frames")
            });
            if let Some(poster) = chapter.poster {
                let frame = rate.frame_at(poster);
                wrong.unless(poster.0 >= 0 && frame < frames.max(1), || {
                    format!("timeline {id}'s chapter {index} has its poster at frame {frame} of {frames}")
                });
            }
        }
    }
    for parental in &timeline.parental_chapters {
        wrong.unless(parental.chapter < timeline.chapters.len(), || {
            format!("timeline {id} has a parental level for a chapter that is gone")
        });
        wrong.unless(
            is(project, parental.alternative, &[AssetKind::Video]),
            || format!("timeline {id} has a parental alternative that is gone"),
        );
    }
    for (index, track) in timeline.audio.iter().enumerate() {
        let mut end = 0_i64;
        for (number, clip) in track.clips() {
            wrong.unless(
                is(project, clip.asset, &[AssetKind::Audio, AssetKind::Video]),
                || format!("timeline {id}'s sound {index} is gone"),
            );
            let start = i64::from(clip.start);
            wrong.unless(start >= end, || {
                format!(
                    "timeline {id}'s audio track {index}: clip {number} starts at {start}, the one before ends at {end}"
                )
            });
            let file = project
                .assets
                .get(&clip.asset)
                .and_then(|asset| {
                    disccraft_transcode::probe_audio_seconds(&asset.media_file()).ok()
                })
                .map_or(i64::MAX, |seconds| (seconds * rate.as_f64()).round() as i64);
            let last = clip.trim_end.map_or(file, i64::from);
            // M6.1605: an out point past the end of the file is where the clip ended before a shorter file was put in its
            // place (it ends with the file, M6.1368, and plays to it again of a longer one); the clip is on its track up
            // to the end of the file, as the engine has it (at least its first frame).
            // M6.1603 / M6.1608: one whose in point a shorter file left past its end, with no out point of its own, has
            // nothing left to play (it plays again of a longer file; M6.1619: black to where it ended, in whole frames,
            // after it). It was taken for a broken trim (session 60378: an in point at 89, a file of 30), M6.1605 giving an
            // out point only to one that still played.
            let nothing_left = clip.trim_end.is_none() && i64::from(clip.trim_start) >= file;
            wrong.unless(i64::from(clip.trim_start) < last || nothing_left, || {
                format!(
                    "timeline {id}'s audio track {index}: clip {number} plays {} to {last} of {file}",
                    clip.trim_start
                )
            });
            let played = last.min(file).saturating_sub(i64::from(clip.trim_start));
            end = start.saturating_add(played.max(1));
            // M6.1619: and the black it keeps after its sound, to the title's whole frame it ends at (the engine's, no
            // later than its sound and the black in the file's frames).
            if clip.end_gap > 0 {
                let kept =
                    disccraft_dvd::audio_clip_end_frame(project, &clip).map_or(end, i64::from);
                end = kept.max(start.saturating_add(1));
            }
        }
    }
    for (index, track) in timeline.subtitles.iter().enumerate() {
        wrong.unless(is(project, track.asset, &[AssetKind::Subtitle]), || {
            format!("timeline {id}'s subtitles {index} are gone")
        });
        wrong.unless(track.group < 3, || {
            format!(
                "timeline {id}'s subtitles {index} have colour group {}",
                track.group
            )
        });
    }
}
