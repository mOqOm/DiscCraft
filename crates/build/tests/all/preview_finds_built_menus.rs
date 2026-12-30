//! M6.1676 check: the project preview finds the motion menu a build made (and plays it) with a timeline of sound alone
//! in the project, when the window gave the audio a language, and on a Blu-ray Disc with a chapter's parental
//! alternative, and the one File ▸ Render made of the last: it said that the menu was not rendered and showed it
//! standing still, as the build makes the menus of the project as it builds it (with a black video for the timeline of
//! sound alone, the language and the title's parental versions).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_build::{BuildOptions, OutputKind, Render, build, render, rendered_motion_menu};
use disccraft_project::{
    AudioTrack, BdVideo, DiscKind, Link, MenuBackground, ParentalChapter, Project, Tick,
    VideoStandard as Standard,
};
use disccraft_test_support::pictures::stored_png;
use disccraft_test_support::{TempDir, made};
use std::path::Path;

/// The motion menus' files in the cache `dir`.
fn motion_files(dir: &Path) -> Vec<String> {
    let mut names: Vec<String> = std::fs::read_dir(dir)
        .unwrap()
        .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
        .filter(|name| name.starts_with("motion-") && !name.ends_with(".made"))
        .collect();
    names.sort();
    names
}

/// A disc's files, by their paths in it.
fn disc_files(disc: &Path) -> Vec<(String, Vec<u8>)> {
    fn walk(dir: &Path, at: &Path, files: &mut Vec<(String, Vec<u8>)>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, at, files);
            } else {
                let name = path
                    .strip_prefix(at)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                files.push((name, std::fs::read(&path).unwrap()));
            }
        }
    }
    let mut files = Vec::new();
    walk(disc, disc, &mut files);
    files.sort();
    files
}

#[test]
fn the_preview_finds_the_motion_menu_a_build_made() {
    let mut missing = Vec::new();
    for (kind, video) in [
        (DiscKind::Dvd, BdVideo::Sd),
        (DiscKind::BluRay, BdVideo::Sd),
        (DiscKind::BluRay, BdVideo::Hd720p23),
    ] {
        let parental = (kind == DiscKind::BluRay).then_some((false, false, true));
        let cases = [
            (false, false, false),
            (true, false, false),
            (false, true, false),
        ];
        for (alone, language, parental) in cases
            .into_iter()
            .chain([(true, true, false)])
            .chain(parental)
        {
            let case = format!(
                "{kind:?} {video:?}, sound alone {alone}, language {language}, parental {parental}"
            );
            let dir = TempDir::new("preview-built-menus").unwrap();
            let (clip, tone, other) = (
                dir.join("video.m2v"),
                dir.join("tone.wav"),
                dir.join("other.m2v"),
            );
            made::video(&clip).unwrap();
            made::tone(&tone).unwrap();
            made::video_turned(&other).unwrap();
            let mut project = Project::default();
            project.settings.kind = kind;
            project.settings.bd_video = video;
            let v = project.add_asset(&clip).unwrap();
            let title = project.add_timeline(v, Some("Main".to_owned())).unwrap();
            if parental {
                // (A version of the title with another video in place of its second chapter, from 3 seconds.)
                let alternative = project.add_asset(&other).unwrap();
                project
                    .add_chapter(title, Tick(3 * 254_016_000_000), None)
                    .unwrap();
                project.timeline_mut(title).unwrap().parental_chapters = vec![ParentalChapter {
                    chapter: 1,
                    level: 4,
                    alternative,
                }];
            }
            if alone {
                let sound = project.add_asset(&tone).unwrap();
                let tone_line = project.add_empty_timeline(Some("Tone".to_owned())).unwrap();
                project
                    .timeline_mut(tone_line)
                    .unwrap()
                    .audio
                    .push(AudioTrack::of(sound));
                project.timeline_mut(title).unwrap().end_action = Link::Timeline {
                    id: tone_line,
                    chapter: 0,
                };
            }
            let menu = project.add_menu(Some("Motion".to_owned())).unwrap();
            project
                .add_button(
                    menu,
                    "Play".to_owned(),
                    None,
                    Link::Timeline {
                        id: title,
                        chapter: 0,
                    },
                )
                .unwrap();
            project.menu_mut(menu).unwrap().background = MenuBackground::Video {
                asset: v,
                seconds: 1,
                layers: None,
            };
            project.settings.first_play = Link::Menu {
                id: menu,
                button: None,
            };
            let options = |name: &str| BuildOptions {
                output: OutputKind::Folder,
                path: dir.join(name),
                cache: Some(dir.join(format!("{name}-cache"))),
                // (As the window gives it.)
                audio_language: language.then(|| "en".to_owned()),
                project_cache: None,
            };

            // File ▸ Render into an empty cache: the preview finds what it made.
            let rendered = options("rendered");
            render(
                &project,
                &rendered,
                Render::MotionMenus(None),
                &mut |_, _| {},
            )
            .unwrap();
            if rendered_motion_menu(&project, &rendered, menu).is_none() {
                missing.push(format!("{case}, rendered"));
            }

            let built = options("disc");
            let cache = dir.join("disc-cache");
            assert_eq!(rendered_motion_menu(&project, &built, menu), None, "{case}");
            build(&project, &built).unwrap();
            let made = motion_files(&cache);
            // The preview finds the play the build made.
            let Some(found) = rendered_motion_menu(&project, &built, menu) else {
                missing.push(case);
                continue;
            };
            assert!(found.is_file(), "{case}: {}", found.display());
            let name = found.file_name().unwrap().to_string_lossy().into_owned();
            assert!(
                made.contains(&name),
                "{case}: {name} is not one of {made:?}"
            );

            // The next build makes no play again, and its disc is the one built from an empty cache.
            let first = disc_files(&dir.join("disc"));
            build(&project, &built).unwrap();
            assert_eq!(motion_files(&cache), made, "{case}");
            build(&project, &options("fresh")).unwrap();
            let (again, fresh) = (
                disc_files(&dir.join("disc")),
                disc_files(&dir.join("fresh")),
            );
            assert!(again == first, "{case}: the disc built again is another");
            assert!(
                again == fresh,
                "{case}: the disc is not the one from an empty cache"
            );
        }
    }
    assert!(
        missing.is_empty(),
        "the preview did not find the menu made: {missing:?}"
    );
}

/// M6.1691: the motion menu, and the menu whose still picture plays under a sound, that an earlier version rendered into
/// the cache and a build takes as they are, are found by the project preview too, when the preview names the menu
/// otherwise than the build (a timeline of sound alone, the window's audio language): the build names them by what they
/// are made of, as it names what it makes. The preview said they were not rendered (and so did File ▸ Render, which took
/// them as they are) until an edit had the menu rendered again; a project of alpha.31 built with this version showed its
/// menus standing still in the preview.
#[test]
fn the_preview_finds_a_motion_menu_an_earlier_version_rendered() {
    let mut missing = Vec::new();
    for (kind, video, standard, prefix) in [
        (DiscKind::Dvd, BdVideo::Sd, Standard::Ntsc, "motion-"),
        (DiscKind::Dvd, BdVideo::Sd, Standard::Pal, "motion-"),
        (DiscKind::BluRay, BdVideo::Sd, Standard::Ntsc, "motion-"),
        (
            DiscKind::BluRay,
            BdVideo::Hd720p23,
            Standard::Ntsc,
            "motion-hd-",
        ),
    ] {
        let case = format!("{kind:?} {video:?} {standard:?}");
        let dir = TempDir::new("preview-earlier-menus").unwrap();
        let (clip, tone, picture) = (
            dir.join("video.m2v"),
            dir.join("tone.wav"),
            dir.join("picture.png"),
        );
        made::video(&clip).unwrap();
        made::tone(&tone).unwrap();
        std::fs::write(&picture, stored_png(64, 48, [40, 90, 160])).unwrap();
        let mut project = Project::default();
        project.settings.kind = kind;
        project.settings.bd_video = video;
        project.settings.standard = standard;
        let v = project.add_asset(&clip).unwrap();
        let title = project.add_timeline(v, Some("Main".to_owned())).unwrap();
        let sound = project.add_asset(&tone).unwrap();
        let still = project.add_asset(&picture).unwrap();
        let tone_line = project.add_empty_timeline(Some("Tone".to_owned())).unwrap();
        project
            .timeline_mut(tone_line)
            .unwrap()
            .audio
            .push(AudioTrack::of(sound));
        project.timeline_mut(title).unwrap().end_action = Link::Timeline {
            id: tone_line,
            chapter: 0,
        };
        let mut menus = Vec::new();
        for (name, background, audio) in [
            (
                "Motion",
                MenuBackground::Video {
                    asset: v,
                    seconds: 1,
                    layers: None,
                },
                None,
            ),
            ("Still", MenuBackground::image(still), Some(sound)),
        ] {
            let menu = project.add_menu(Some(name.to_owned())).unwrap();
            project
                .add_button(
                    menu,
                    "Play".to_owned(),
                    None,
                    Link::Timeline {
                        id: title,
                        chapter: 0,
                    },
                )
                .unwrap();
            let found = project.menu_mut(menu).unwrap();
            found.background = background;
            found.audio = audio;
            menus.push(menu);
        }
        project.settings.first_play = Link::Menu {
            id: menus[0],
            button: None,
        };
        let cache = dir.join("disc-cache");
        let options = BuildOptions {
            output: OutputKind::Folder,
            path: dir.join("disc"),
            cache: Some(cache.clone()),
            audio_language: Some("en".to_owned()),
            project_cache: None,
        };
        build(&project, &options).unwrap();
        let first = disc_files(&dir.join("disc"));

        // The cache as an earlier version left it: each play under the name of the build's project alone.
        let pointers: Vec<(String, String)> = std::fs::read_dir(&cache)
            .unwrap()
            .map(|entry| entry.unwrap().file_name().to_string_lossy().into_owned())
            .filter(|name| name.starts_with(prefix) && name.ends_with(".made"))
            .map(|name| {
                let made = std::fs::read_to_string(cache.join(&name)).unwrap();
                (name, made.trim().to_owned())
            })
            .collect();
        assert_eq!(pointers.len(), 4, "{case}: {pointers:?}");
        let mut earlier = Vec::new();
        for menu in &menus {
            let found = rendered_motion_menu(&project, &options, *menu).unwrap();
            let name = found.file_stem().unwrap().to_string_lossy().into_owned();
            let made = name.strip_prefix(prefix).unwrap().to_owned();
            let its: Vec<&String> = pointers
                .iter()
                .filter(|(_, to)| *to == made)
                .map(|(pointer, _)| pointer)
                .collect();
            assert_eq!(its.len(), 2, "{case}: {made} {pointers:?}");
            let previewed: Vec<&&String> = its
                .iter()
                .filter(|pointer| {
                    let kept = std::fs::read(cache.join(pointer)).unwrap();
                    std::fs::remove_file(cache.join(pointer)).unwrap();
                    let found = rendered_motion_menu(&project, &options, *menu).is_some();
                    std::fs::write(cache.join(pointer), kept).unwrap();
                    !found
                })
                .collect();
            assert_eq!(previewed.len(), 1, "{case}: {its:?}");
            let built = its
                .iter()
                .find(|pointer| **pointer != *previewed[0])
                .unwrap();
            earlier.push((made, built.strip_suffix(".made").unwrap().to_owned()));
        }
        for (pointer, _) in &pointers {
            std::fs::remove_file(cache.join(pointer)).unwrap();
        }
        for entry in std::fs::read_dir(&cache).unwrap() {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            for (made, earlier) in &earlier {
                if let Some(extension) = name.strip_prefix(&format!("{prefix}{made}.")) {
                    std::fs::rename(
                        cache.join(&name),
                        cache.join(format!("{earlier}.{extension}")),
                    )
                    .unwrap();
                }
            }
        }
        for menu in &menus {
            assert_eq!(
                rendered_motion_menu(&project, &options, *menu),
                None,
                "{case}: as an earlier version left it"
            );
        }

        // The build takes them as they are, and the preview finds them.
        build(&project, &options).unwrap();
        assert!(
            disc_files(&dir.join("disc")) == first,
            "{case}: another disc"
        );
        for (menu, name) in menus.iter().zip(["Motion", "Still"]) {
            match rendered_motion_menu(&project, &options, *menu) {
                Some(found) => assert!(found.is_file(), "{case}"),
                None => missing.push(format!("{case} {name}")),
            }
        }
        // And the next build makes no play again.
        let kept = motion_files(&cache);
        build(&project, &options).unwrap();
        assert_eq!(motion_files(&cache), kept, "{case}");
    }
    assert!(
        missing.is_empty(),
        "the preview did not find the menu an earlier version made: {missing:?}"
    );
}
