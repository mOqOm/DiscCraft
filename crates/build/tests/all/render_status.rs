//! M6.1290 check: whether a slideshow is rendered into the build's cache (the line over the tiles of its slides in the
//! Slideshow viewer): not before File ▸ Render ▸ Slideshow, rendered after it, not once the show is changed, rendered
//! again once the change is undone; a build that makes it leaves it rendered. On a DVD and on an HD Blu-ray. M6.1300:
//! each slide's tile, as Encore's: a change turns red only the tiles of what it changes, a render after it encodes
//! again only the H.264 sections it changed, and a build keeps in its cache the markers and sections the project uses.
//! M6.1387: beside a timeline with nothing on it (a moment of black and silence on the disc, M6.1358), File ▸ Render ▸
//! Slideshow makes the show and a build leaves it rendered.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeSet;
use std::time::{Duration, SystemTime};

use disccraft_build::{
    BuildOptions, OutputKind, Render, RenderedShow, build, render, rendered_slideshows,
};
use disccraft_project::{
    BdVideo, DiscKind, Link, Project, SlideEffect, SlidePan, SlideTransition, SlideZoom, Tick,
    TransitionKind,
};
use disccraft_test_support::{TempDir, pictures::stored_png};

const TICKS_PER_SECOND: i64 = 254_016_000_000;

/// A project of one show of three two-second slides of a picture in `dir`: the first pans and zooms, the second has
/// its own cross dissolve of a second into the third (the show's transition is None).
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
    for _ in 0..3 {
        project
            .add_slide(show, still, Tick(2 * TICKS_PER_SECOND))
            .unwrap();
    }
    let slides = &mut project.slideshow_mut(show).unwrap().slides;
    slides[0].effect = Some(SlideEffect::default());
    slides[1].transition_out = Some(SlideTransition {
        kind: TransitionKind::CrossDissolve,
        duration: Tick(TICKS_PER_SECOND),
    });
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

/// What of `show` is rendered for a build with `options`.
fn rendered(project: &Project, options: &BuildOptions, show: u64) -> RenderedShow {
    let all = rendered_slideshows(project, options);
    assert_eq!(all.len(), project.slideshows.len());
    all[&show].clone()
}

/// The show rendered (`whole`), its tiles rendered as `slides` says.
fn status(whole: bool, slides: [bool; 3]) -> RenderedShow {
    RenderedShow {
        whole,
        slides: slides.to_vec(),
    }
}

/// The files in `dir` whose names start with `prefix`.
fn named(dir: &std::path::Path, prefix: &str) -> BTreeSet<String> {
    std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with(prefix))
        .collect()
}

fn the_line_follows_the_cache(kind: DiscKind) {
    let dir = TempDir::new("render-status").unwrap();
    let (mut project, show) = show_project(&dir, kind);
    let rendering = options(&dir, "rendered", "cache");
    let cache = dir.join("cache");
    let none = status(false, [false; 3]);
    let all = status(true, [true; 3]);
    // No cache yet, then a cache without the show.
    assert_eq!(rendered(&project, &rendering, show), none);
    std::fs::create_dir_all(&cache).unwrap();
    assert_eq!(rendered(&project, &rendering, show), none);

    let made = render(
        &project,
        &rendering,
        Render::Slideshows(Some(show)),
        &mut |_, _| {},
    )
    .unwrap();
    assert_eq!(made, 1);
    assert_eq!(rendered(&project, &rendering, show), all);

    // A slide's transition: its tile and the next one's, until it is undone.
    let transition = project.slideshow(show).unwrap().slides[1].transition_out;
    project.slideshow_mut(show).unwrap().slides[1].transition_out = Some(SlideTransition {
        kind: TransitionKind::DipToBlack,
        duration: Tick(TICKS_PER_SECOND),
    });
    assert_eq!(
        rendered(&project, &rendering, show),
        status(false, [true, false, false])
    );
    project.slideshow_mut(show).unwrap().slides[1].transition_out = transition;
    assert_eq!(rendered(&project, &rendering, show), all);

    // A slide's pan and zoom: its own tile (no transition joins it to another).
    project.slideshow_mut(show).unwrap().slides[0].effect = Some(SlideEffect {
        pan: SlidePan::Left,
        zoom: SlideZoom::None,
    });
    assert_eq!(
        rendered(&project, &rendering, show),
        status(false, [false, true, true])
    );
    project.slideshow_mut(show).unwrap().slides[0].effect = Some(SlideEffect::default());

    // A still slide's length: no tile, but the show is another one to build.
    project.slideshow_mut(show).unwrap().slides[1].duration = Tick(3 * TICKS_PER_SECOND);
    assert_eq!(
        rendered(&project, &rendering, show),
        status(false, [true; 3])
    );

    // Rendered again: an HD Blu-ray's H.264 encodes again the section of that slide alone.
    let sections = named(&cache, "section-");
    std::fs::write(cache.join("piece-00000000000000ff.drawn"), b"drawn").unwrap();
    render(
        &project,
        &rendering,
        Render::Slideshows(Some(show)),
        &mut |_, _| {},
    )
    .unwrap();
    assert_eq!(rendered(&project, &rendering, show), all);
    let now = named(&cache, "section-");
    if kind == DiscKind::BluRay {
        assert_eq!(sections.len(), 3, "{sections:?}");
        assert_eq!(now.difference(&sections).count(), 1, "{sections:?} {now:?}");
    } else {
        assert!(sections.is_empty() && now.is_empty(), "{now:?}");
    }

    // A build with that cache as its own takes the show as it is and keeps the markers and sections it uses: the
    // section of the slide's old length and a marker of no piece of the project go (made before it, the marker an hour).
    let new: Vec<String> = now.difference(&sections).cloned().collect();
    let stale = "piece-00000000000000ff.drawn".to_string();
    std::fs::File::options()
        .write(true)
        .open(cache.join(&stale))
        .unwrap()
        .set_modified(SystemTime::now() - Duration::from_secs(3600))
        .unwrap();
    let markers = named(&cache, "piece-");
    // (The project's own cache, which a build keeps to what it uses, M6.630.)
    let here = BuildOptions {
        cache: None,
        project_cache: Some(cache.clone()),
        ..options(&dir, "built-here", "cache")
    };
    build(&project, &here).unwrap();
    assert_eq!(rendered(&project, &rendering, show), all);
    let kept_markers = named(&cache, "piece-");
    assert!(!kept_markers.contains(&stale));
    assert_eq!(
        kept_markers.len(),
        markers.len() - 1,
        "{markers:?} {kept_markers:?}"
    );
    let kept_sections = named(&cache, "section-");
    assert!(kept_sections.is_subset(&now), "{kept_sections:?}");
    assert!(
        new.iter().all(|name| kept_sections.contains(name)),
        "{kept_sections:?}"
    );
    let shown = if kind == DiscKind::BluRay { 3 } else { 0 };
    assert_eq!(kept_sections.len(), shown, "{now:?} {kept_sections:?}");

    // A build that makes the show leaves it rendered in its cache.
    let building = options(&dir, "built", "built-cache");
    assert_eq!(rendered(&project, &building, show), none);
    build(&project, &building).unwrap();
    assert_eq!(rendered(&project, &building, show), all);
}

#[test]
fn a_dvd_slideshow_is_rendered_until_it_changes() {
    the_line_follows_the_cache(DiscKind::Dvd);
}

#[test]
fn an_hd_blu_ray_slideshow_is_rendered_until_it_changes() {
    the_line_follows_the_cache(DiscKind::BluRay);
}

/// M6.1387: a timeline with nothing on it beside the show. File ▸ Render ▸ Slideshow stopped at it on a DVD (the rates were
/// worked out of the project as it is, not as the build makes it), and the show's line stayed red after a build that made it.
fn beside_an_empty_timeline(kind: DiscKind) {
    let dir = TempDir::new("render-status-empty").unwrap();
    let (mut project, show) = show_project(&dir, kind);
    project
        .add_empty_timeline(Some("Nothing".to_string()))
        .unwrap();
    let all = status(true, [true; 3]);
    let rendering = options(&dir, "rendered", "cache");
    let made = render(
        &project,
        &rendering,
        Render::Slideshows(Some(show)),
        &mut |_, _| {},
    )
    .unwrap();
    assert_eq!(made, 1);
    assert_eq!(rendered(&project, &rendering, show), all);
    let building = options(&dir, "built", "built-cache");
    build(&project, &building).unwrap();
    assert_eq!(rendered(&project, &building, show), all);
}

#[test]
fn a_dvd_slideshow_beside_an_empty_timeline_is_rendered() {
    beside_an_empty_timeline(DiscKind::Dvd);
}

#[test]
fn an_hd_blu_ray_slideshow_beside_an_empty_timeline_is_rendered() {
    beside_an_empty_timeline(DiscKind::BluRay);
}
