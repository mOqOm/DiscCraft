//! M6.1571: a build again of a project whose clips are of one file, with nothing changed: what the clips of a title
//! make of the file is found once for the title on whichever thread it is made, and the pictures of a title's clips ask
//! about the file once. A title of 99 clips of one file went through every clip of the project for each of its clips,
//! and asked about the file for each.

use std::error::Error;
use std::path::Path;

use disccraft_dvd::{TitleSource, TitleStreams};
use disccraft_project::{BdVideo, ClipTrim, DiscKind, Project, TimelineId};
use disccraft_test_support::TempDir;
use disccraft_test_support::pins::movie;

use crate::BdError;

/// A 1080p 23.976 Blu-ray of `titles` titles of `clips` clips each of the file at `path` (a second of 29.97 frames),
/// each clip a half of it in turn.
fn project(path: &Path, (titles, clips): (usize, u32)) -> Result<Project, Box<dyn Error>> {
    let mut project = Project::default();
    project.settings.kind = DiscKind::BluRay;
    project.settings.bd_video = BdVideo::Hd1080p23;
    let asset = project.add_asset(path)?;
    for _ in 0..titles {
        let id = project.add_timeline(asset, None)?;
        let timeline = project.timeline_mut(id).ok_or("no timeline")?;
        timeline.more_video = vec![asset; usize::try_from(clips)?.saturating_sub(1)];
        timeline.video_trims = (0..clips)
            .map(|clip| ClipTrim {
                start: 15 * (clip % 2),
                end: Some(15 * (clip % 2) + 15),
            })
            .collect();
    }
    Ok(project)
}

/// M6.1571: what the clips of one file make of it (whether it plays clips of other kinds, which goes through the clips
/// of the project) is found once for each title, also when titles are made side by side on threads of their own (as on
/// the build's own thread, M6.1243): before, it went through every clip for each clip of the title.
#[test]
fn each_title_goes_through_the_clips_once() -> Result<(), Box<dyn Error>> {
    let dir = TempDir::new("bd-looked-once-titles")?;
    let path = dir.join("movie.avi");
    let _ = movie(&path, 30, (640, 360))?;
    let project = project(&path, (3, 8))?;
    let cache = dir.join("cache");
    std::fs::create_dir_all(&cache)?;
    let titles: Vec<TitleStreams> = project
        .timelines
        .values()
        .map(|timeline| disccraft_dvd::load_timeline_for_hd(&project, timeline, &cache))
        .collect::<Result<_, _>>()?;
    let walks = |title: &TitleStreams, _: &mut dyn FnMut(&str, f32)| -> Result<u64, BdError> {
        let TitleSource::Timeline(id) = title.source else {
            return Ok(u64::MAX);
        };
        let timeline = project
            .timeline(TimelineId(id))
            .ok_or(BdError::Invalid(String::new()))?;
        let before = disccraft_dvd::clip_walks();
        for video in timeline.videos() {
            let asset = project
                .assets
                .get(&video)
                .ok_or(BdError::Invalid(String::new()))?;
            let _ = disccraft_dvd::plays_other_kinds(&project, &asset.media_file());
        }
        Ok(disccraft_dvd::clip_walks() - before)
    };
    let walked = super::several_titles(&project, &titles, &walks, &mut |_, _| ())?;
    assert_eq!(walked.len(), 3);
    assert!(
        walked.iter().all(|walks| *walks <= 1),
        "walks of each title's clips: {walked:?}"
    );
    Ok(())
}

/// M6.1571: the pictures of a title's clips ([`super::clip_pictures`]) ask about each file once: before, a title of 24
/// clips of one file asked about it 48 times, one of 2 clips 4 times.
#[test]
fn a_titles_clip_pictures_ask_about_its_file_once() -> Result<(), Box<dyn Error>> {
    let dir = TempDir::new("bd-looked-once-pictures")?;
    let path = dir.join("movie.avi");
    let _ = movie(&path, 30, (640, 360))?;
    let mut counted = [0; 2];
    for (clips, count) in [2, 24].into_iter().zip(&mut counted) {
        let project = project(&path, (1, clips))?;
        let timeline = project.timelines.values().next().ok_or("no timeline")?;
        let pictures = || super::clip_pictures(&project, timeline, (1920, 1080));
        assert_eq!(pictures().len(), usize::try_from(clips)?);
        let before = disccraft_transcode::file_stats();
        let _ = pictures();
        *count = disccraft_transcode::file_stats() - before;
    }
    let [few, many] = counted;
    assert!(many < few + 22, "{few} times for 2 clips, {many} for 24");
    Ok(())
}
