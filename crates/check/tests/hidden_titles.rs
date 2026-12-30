//! M6.1633: the estimate and the Project Check count the titles a build adds as it makes the disc, as the build counts
//! them: a Blu-ray's video that plays in place of a parental chapter (a hidden title of its own) and a button's
//! transition. The check left both out, and the estimate the Blu-ray's. The files are made by DiscCraft's own encoder
//! ([`disccraft_test_support::made`]).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_project::{
    AssetId, BdVideo, Capacity, DiscKind, Link, ParentalChapter, Problem, Project, Tick, TimelineId,
};
use disccraft_test_support::TempDir;

/// Two files of six seconds of video in `dir`.
fn files(dir: &TempDir) -> (std::path::PathBuf, std::path::PathBuf) {
    let (first, second) = (dir.join("first.m2v"), dir.join("second.m2v"));
    disccraft_test_support::made::video(&first).unwrap();
    disccraft_test_support::made::video(&second).unwrap();
    (first, second)
}

/// A title of the file `first` on a disc of `kind`, and the asset of the file `second`.
fn project(
    kind: DiscKind,
    (first, second): (&std::path::Path, &std::path::Path),
) -> (Project, TimelineId, AssetId) {
    let mut project = Project::default();
    project.settings.kind = kind;
    project.settings.bd_video = BdVideo::Hd720p59;
    let asset = project.add_asset(first).unwrap();
    let other = project.add_asset(second).unwrap();
    let timeline = project.add_timeline(asset, None).unwrap();
    project.settings.first_play = Link::Timeline {
        id: timeline,
        chapter: 0,
    };
    (project, timeline, other)
}

/// The capacity errors of the Project Check of `project`.
fn too_large(project: &Project) -> Vec<Problem> {
    let problems = disccraft_check::check_project(project).into_iter();
    problems
        .filter(|problem| problem.code == "capacityExceeded")
        .collect()
}

/// An HD Blu-ray whose title has a video in place of its second chapter: its build adds that video as a hidden title and
/// shares the disc's room with it, so the estimate counts its seconds too (it counted the title's alone, and said 33 MB of
/// a disc that came out at 54 MB), and the check tells of a disc too small for both at the least rate (it let one go whose
/// build stopped at once as too long for it).
#[test]
fn a_blu_ray_s_parental_video_is_counted() {
    let dir = TempDir::new("check-parental").unwrap();
    let (first, second) = files(&dir);
    let (mut project, timeline, other) = project(DiscKind::BluRay, (&first, &second));
    let plain = disccraft_check::usage(&project).unwrap();
    let seconds = plain.transcode_seconds;
    assert!(seconds > 1.0, "{plain:?}");
    project
        .add_chapter(timeline, Tick(254_016_000_000 * 3), None)
        .unwrap();
    let found = project.timelines.get_mut(&timeline).unwrap();
    found.parental_chapters = vec![ParentalChapter {
        chapter: 1,
        level: 4,
        alternative: other,
    }];
    let counted = disccraft_check::usage(&project).unwrap();
    assert!(
        (counted.transcode_seconds - 2.0 * seconds).abs() < 0.01,
        "{counted:?}"
    );
    assert!(
        counted.estimated_bytes > plain.estimated_bytes * 3 / 2,
        "{counted:?}"
    );
    // (H.264's least rate, 3,000 kbit/s, takes 1.5 MB of the four seconds, 3 MB of eight.)
    let bytes = (3_000_000.0 * 1.5 * seconds / 8.0) as u64;
    project.settings.capacity = Capacity::Custom { bytes };
    let told = too_large(&project);
    assert_eq!(told.len(), 1, "{told:?}");
    assert!(told[0].message.contains("too long"), "{told:?}");
    let mut alone = project.clone();
    alone
        .timelines
        .get_mut(&timeline)
        .unwrap()
        .parental_chapters
        .clear();
    assert!(too_large(&alone).is_empty());
    // A DVD's parental video is in its title (M6.868), counted once.
    for disc in [&mut project, &mut alone] {
        disc.settings.kind = DiscKind::Dvd;
        disc.settings.capacity = Capacity::Dvd5;
    }
    let (dvd, alone) = (
        disccraft_check::usage(&project).unwrap(),
        disccraft_check::usage(&alone).unwrap(),
    );
    assert_eq!(
        dvd.passthrough_bytes,
        2 * alone.passthrough_bytes,
        "{dvd:?}"
    );
}

/// A DVD whose menu's button plays a transition before its title: the check holds the disc with the transition against
/// its capacity, as the estimate and the build do (it held it without, and let a disc go that did not fit).
#[test]
fn a_button_s_transition_is_counted_by_the_check() {
    let dir = TempDir::new("check-transition").unwrap();
    let (first, second) = files(&dir);
    let (mut project, timeline, other) = project(DiscKind::Dvd, (&first, &second));
    let menu = project.add_menu(None).unwrap();
    let link = Link::Timeline {
        id: timeline,
        chapter: 0,
    };
    project
        .add_button(menu, "Play".to_string(), None, link)
        .unwrap();
    let without = disccraft_check::usage(&project).unwrap();
    project.menu_mut(menu).unwrap().buttons[0].transition = Some(other);
    let with = disccraft_check::usage(&project).unwrap();
    assert!(
        with.passthrough_bytes > without.passthrough_bytes * 3 / 2,
        "{with:?}"
    );
    let between = (without.estimated_bytes + with.estimated_bytes) / 2;
    project.settings.capacity = Capacity::Custom { bytes: between };
    let told = too_large(&project);
    assert_eq!(told.len(), 1, "{told:?}");
    project.menu_mut(menu).unwrap().buttons[0].transition = None;
    assert!(too_large(&project).is_empty());
}
