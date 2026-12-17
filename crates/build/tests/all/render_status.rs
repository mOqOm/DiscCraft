//! M6.1290 check: whether a slideshow is rendered into the build's cache (the line over the tiles of its slides in the
//! Slideshow viewer): not before File ▸ Render ▸ Slideshow, rendered after it, not once the show is changed, rendered
//! again once the change is undone; a build that makes it leaves it rendered. On a DVD and on an HD Blu-ray.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_build::{BuildOptions, OutputKind, Render, build, render, rendered_slideshows};
use disccraft_project::{BdVideo, DiscKind, Link, Project, SlideEffect, Tick};
use disccraft_test_support::{TempDir, pictures::stored_png};

const TICKS_PER_SECOND: i64 = 254_016_000_000;

/// A project of one show of two one-second slides of a picture in `dir`, the first of them panning and zooming.
fn show_project(dir: &TempDir, kind: DiscKind) -> (Project, u64) {
    let picture = dir.join("slide.png");
    std::fs::write(&picture, stored_png(320, 240, [200, 120, 40])).unwrap();
    let mut project = Project::default();
    project.settings.kind = kind;
    if kind == DiscKind::BluRay {
        project.settings.bd_video = BdVideo::Hd720p23;
    }
    let still = project.add_asset(&picture).unwrap();
    let show = project.add_slideshow(Some("Slides".to_string())).unwrap();
    for _ in 0..2 {
        project
            .add_slide(show, still, Tick(TICKS_PER_SECOND))
            .unwrap();
    }
    project.slideshow_mut(show).unwrap().slides[0].effect = Some(SlideEffect::default());
    project.settings.first_play = Link::Slideshow { id: show };
    (project, show)
}

/// A build into `dir`'s folder `name`, with its cache in `cache`.
fn options(dir: &TempDir, name: &str, cache: &str) -> BuildOptions {
    BuildOptions {
        output: OutputKind::Folder,
        path: dir.join(name),
        cache: Some(dir.join(cache)),
        audio_language: None,
        project_cache: None,
    }
}

/// Whether `show` is rendered for a build with `options`.
fn rendered(project: &Project, options: &BuildOptions, show: u64) -> bool {
    let all = rendered_slideshows(project, options);
    assert_eq!(all.len(), project.slideshows.len());
    all[&show]
}

fn the_line_follows_the_cache(kind: DiscKind) {
    let dir = TempDir::new("render-status").unwrap();
    let (mut project, show) = show_project(&dir, kind);
    let rendering = options(&dir, "rendered", "cache");
    // No cache yet, then a cache without the show.
    assert!(!rendered(&project, &rendering, show));
    std::fs::create_dir_all(dir.join("cache")).unwrap();
    assert!(!rendered(&project, &rendering, show));

    let made = render(
        &project,
        &rendering,
        Render::Slideshows(Some(show)),
        &mut |_, _| {},
    )
    .unwrap();
    assert_eq!(made, 1);
    assert!(rendered(&project, &rendering, show));

    // A change to a slide makes another show, until it is undone.
    let duration = project.slideshow(show).unwrap().slides[1].duration;
    project.slideshow_mut(show).unwrap().slides[1].duration = Tick(2 * TICKS_PER_SECOND);
    assert!(!rendered(&project, &rendering, show));
    project.slideshow_mut(show).unwrap().slides[1].duration = duration;
    assert!(rendered(&project, &rendering, show));

    // A build that makes the show leaves it rendered in its cache.
    let building = options(&dir, "built", "built-cache");
    assert!(!rendered(&project, &building, show));
    build(&project, &building).unwrap();
    assert!(rendered(&project, &building, show));
}

#[test]
fn a_dvd_slideshow_is_rendered_until_it_changes() {
    the_line_follows_the_cache(DiscKind::Dvd);
}

#[test]
fn an_hd_blu_ray_slideshow_is_rendered_until_it_changes() {
    the_line_follows_the_cache(DiscKind::BluRay);
}
