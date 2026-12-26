//! M6.1367: what is worked out of a project's videos on threads of their own, which the window does not wait for: whether
//! H.264 goes on a Blu-ray as it is ([`crate::kept_hrd`], seconds to a minute for a long recording whose pictures are all
//! read) and where an MPEG-2 video's GOPs are (M6.668, read when the file is imported or the project opened). What the user
//! asks to be checked now (Check Project, Refresh Usage, the check before a build) is answered once they are known,
//! while the window goes on; the window's own questions are answered as the file's headers say until then. M6.1408: and
//! what the titles' subtitles take of the stream (`crate::subtitle_load`: thousands of subtitles are drawn for it). M6.1420: and
//! what the video of a menu whose picture stands still under its sound is coded in (a few seconds of it are coded). M6.1503:
//! and whether a video's pictures change on the way, and its long GOPs ([`disccraft_transcode::look_at_kinds`]).

use super::played_parts;
use crate::BdVideoFormat;
use disccraft_project::{AssetKind, DiscKind, Project};
use std::collections::HashSet;
use std::path::PathBuf;

/// The files of `project`'s videos that its titles play whose answers are still being worked out on threads of their own
/// (those not started yet are started now): what the project's check, its estimate and its build ask of them waits for those
/// otherwise. Empty when everything is known.
#[must_use]
pub fn still_looked_at(project: &Project) -> Vec<PathBuf> {
    // M6.1519: each file looked at once, many of them a few at a time, and the clips that play each found in one walk
    // through them (the window asks this in a pass of its own when the project is checked: each file was looked at 12
    // times, 36 for the three of the test below, read for what it is by its first bytes, and found with a walk through
    // every clip).
    let _look = disccraft_transcode::OneLook::new();
    let _same = crate::ProjectLook::new(project);
    let videos = || {
        project
            .assets
            .values()
            .filter(|asset| asset.kind == AssetKind::Video)
    };
    let files: Vec<_> = videos().map(|asset| asset.media_file()).collect();
    disccraft_transcode::look_at_files(files.iter().map(AsRef::as_ref));
    let mut looked_at: Vec<PathBuf> = Vec::new();
    // (Those in it.)
    let mut listed: HashSet<PathBuf> = HashSet::new();
    for asset in videos() {
        let path = asset.media_file().into_owned();
        // (The file is not looked into when no title plays it.)
        if listed.contains(&path) || played_parts(project, &path).is_empty() {
            continue;
        }
        disccraft_transcode::read_groups_ahead(&path);
        let mut looking = disccraft_transcode::reading_groups(&path);
        // M6.1503: and whether its pictures change on the way, and its long GOPs (every key picture of an MP4 or Matroska
        // file is looked at: seconds for a long recording that is not in the memory).
        looking |= disccraft_transcode::look_at_kinds(&path);
        // M6.1394: and how long the sound plays of a video marked (or to be marked) as one whose sound plays on after its
        // pictures (M6.1380).
        if asset.sound_past_pictures || asset.sound_unknown {
            looking |= disccraft_transcode::look_at_sound_end(&path);
        }
        if project.settings.kind == DiscKind::BluRay {
            let formats = [
                BdVideoFormat::of_file(project, &path),
                BdVideoFormat::of_path(project, &path),
            ];
            for format in formats.into_iter().flatten() {
                looking |= crate::kept_hrd::look_ahead(&path, format);
            }
        }
        if looking && listed.insert(path.clone()) {
            looked_at.push(path);
        }
    }
    // M6.1420: and what the video of a menu whose picture stands still is coded in (its sound file's name is said).
    let menus = crate::menus::still_menus_worked_out(project);
    for path in crate::subtitle_load::still_worked_out(project)
        .into_iter()
        .chain(menus)
    {
        if listed.insert(path.clone()) {
            looked_at.push(path);
        }
    }
    looked_at
}

/// Whether the file at `path` is still being looked at ([`still_looked_at`]): its GOPs being read, or what is known of its
/// H.264 being worked out (M6.1394: or how long its sound plays).
#[must_use]
pub fn file_still_looked_at(path: &std::path::Path) -> bool {
    disccraft_transcode::reading_groups(path)
        || disccraft_transcode::looking_at_kinds(path)
        || crate::kept_hrd::working_out_for(path)
        || disccraft_transcode::looking_at_sound_end(path)
        || crate::subtitle_load::working_out_for(path)
        || crate::menus::still_menu_working_out_for(path)
}

/// Whether any file is being looked at ([`file_still_looked_at`]): the window looks again shortly.
#[must_use]
pub fn any_still_looked_at() -> bool {
    disccraft_transcode::reading_any_groups()
        || disccraft_transcode::looking_at_any_kinds()
        || crate::kept_hrd::working_out()
        || disccraft_transcode::looking_at_sound_ends()
        || crate::subtitle_load::working_out()
        || crate::menus::still_menus_working_out()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use super::still_looked_at;
    use disccraft_project::{DiscKind, Project};
    use std::error::Error;

    /// M6.1519: each video file of the project is looked at once (the system asked what it is), however many questions are
    /// asked of it, with a few of them shared by two assets; and as many times again when it is asked again (a file may
    /// have changed between).
    #[test]
    fn each_file_is_looked_at_once() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("looked-at-once")?;
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        for file in 0..3 {
            let path = dir.join(format!("clip-{file}.m2v"));
            std::fs::write(&path, [0_u8, 0, 1, 0xB3, 0x2D, 0x01, 0xE0, 0x24])?;
            let video = project.add_asset(&path)?;
            let _ = project.add_timeline(video, None)?;
        }
        // (A second asset of the first file.)
        let again = project.add_asset(&dir.join("clip-0.m2v"))?;
        let _ = project.add_timeline(again, None)?;
        for _ in 0..2 {
            let stats = disccraft_transcode::file_stats();
            let _ = still_looked_at(&project);
            assert_eq!(disccraft_transcode::file_stats() - stats, 3);
        }
        Ok(())
    }
}
