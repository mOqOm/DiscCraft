//! M6.1673: a build leaves no file of its transcode cache open, so that the folder can be moved: by Save As, which takes
//! the project's transcodes along, and by the user (the disc folder with the cache of a project not saved yet in it). On
//! Windows no folder is renamed while a file in it is open, and the black a build made for a sound alone stayed open
//! until the program ended: Save As left the transcodes under the old name (the next build made everything again), and
//! the disc folder could not be moved or deleted.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use disccraft_build::{
    BuildOptions, OutputKind, build, move_project_cache, output_cache_dir, project_cache_dir,
};
use disccraft_project::{AudioTrack, DiscKind, Link, Project};
use disccraft_test_support::{TempDir, made};

/// A disc of the tests' video and, after it, the tests' tone alone (on black that the build makes in its cache).
fn project(dir: &Path, kind: DiscKind) -> Project {
    let (video, tone) = (dir.join("video.m2v"), dir.join("tone.wav"));
    made::video(&video).unwrap();
    made::tone(&tone).unwrap();
    let mut project = Project::default();
    project.settings.kind = kind;
    let video = project.add_asset(&video).unwrap();
    let sound = project.add_asset(&tone).unwrap();
    let title = project
        .add_timeline(video, Some("Main".to_owned()))
        .unwrap();
    let alone = project.add_empty_timeline(Some("Tone".to_owned())).unwrap();
    project
        .timeline_mut(alone)
        .unwrap()
        .audio
        .push(AudioTrack::of(sound));
    project.timeline_mut(title).unwrap().end_action = Link::Timeline {
        id: alone,
        chapter: 0,
    };
    project.settings.first_play = Link::Timeline {
        id: title,
        chapter: 0,
    };
    project
}

/// The kinds of disc the tests build (the black is made for both).
const KINDS: [DiscKind; 2] = [DiscKind::Dvd, DiscKind::BluRay];

/// The files in `folder` and the folders inside it, with when each was written.
fn written(folder: &Path) -> BTreeMap<PathBuf, SystemTime> {
    let mut found = BTreeMap::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let time = std::fs::metadata(&path).unwrap().modified().unwrap();
                let _ = found.insert(path.strip_prefix(&folder).unwrap().to_path_buf(), time);
            }
        }
    }
    found
}

/// Saved under another name after a build, the project takes its transcodes along (the cache was left under the old
/// name, and the window stood still for the 3.3 seconds the move was tried again), and the next build makes nothing
/// again.
#[test]
fn a_cache_moves_with_its_project_after_a_build() {
    for kind in KINDS {
        let dir = TempDir::new("cache-let-go").unwrap();
        let project = project(&dir, kind);
        let (old_file, new_file) = (dir.join("old.dcproj"), dir.join("new.dcproj"));
        let options = BuildOptions {
            output: OutputKind::Folder,
            path: dir.join("disc"),
            cache: None,
            audio_language: None,
            project_cache: Some(project_cache_dir(&old_file, kind)),
        };
        let _ = build(&project, &options).unwrap();
        let old_cache = dir.join("old.cache");
        let made = written(&old_cache);
        assert!(
            made.keys()
                .any(|name| name.to_string_lossy().ends_with(".black.m2v")),
            "{kind:?}: no black in {made:?}"
        );
        assert!(
            move_project_cache(&old_file, &new_file),
            "{kind:?}: the cache did not move"
        );
        let new_cache = dir.join("new.cache");
        assert!(new_cache.is_dir() && !old_cache.exists(), "{kind:?}");
        assert_eq!(written(&new_cache), made, "{kind:?}: moved as it was");

        // The next build of the project saved under the new name finds its transcodes there.
        let options = BuildOptions {
            project_cache: Some(project_cache_dir(&new_file, kind)),
            ..options
        };
        let _ = build(&project, &options).unwrap();
        let again = written(&new_cache);
        for (name, time) in &made {
            assert_eq!(again.get(name), Some(time), "{kind:?}: {name:?} made again");
        }
    }
}

/// The disc folder of a project not saved yet, its cache in it, can be moved once the build has ended.
#[test]
fn a_disc_folder_with_its_cache_in_it_can_be_moved_after_the_build() {
    for kind in KINDS {
        let dir = TempDir::new("disc-let-go").unwrap();
        let project = project(&dir, kind);
        let disc = dir.join("disc");
        let options = BuildOptions {
            output: OutputKind::Folder,
            path: disc.clone(),
            cache: None,
            audio_language: None,
            project_cache: None,
        };
        let _ = build(&project, &options).unwrap();
        assert!(output_cache_dir(&options).is_dir(), "{kind:?}");
        let moved = dir.join("moved");
        std::fs::rename(&disc, &moved).unwrap_or_else(|error| panic!("{kind:?}: {error}"));
        assert!(moved.join("disccraft-cache").is_dir(), "{kind:?}");
    }
}
