//! M6.1672: the play of a motion menu (and of a still menu with sound) is kept in the cache by what its encoder is given
//! (the pictures drawn, how many, and the encoder's settings), which the name of the project as it was built points to.
//! An edit the menu does not show (a chapter added to a title, a timeline renamed or added, another menu edited, the
//! black of a sound made again, the cache copied into another folder, the menu renamed) used to make every such play
//! again at the next build, as the play was named after the whole project and its files: the build draws the pictures
//! and finds the play, without coding them. An edit the menu shows makes it again, and a build with the cache writes the
//! disc a build from an empty cache does, whatever was edited before.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use disccraft_build::{BuildOptions, OutputKind, build};
use disccraft_project::{
    AssetId, AudioTrack, BdVideo, ClipTrim, DiscKind, Link, MenuBackground, MenuId, MenuText,
    Project, ThumbnailArea, Tick, TimelineId,
};
use disccraft_test_support::{TempDir, made};

const TICKS_PER_SECOND: i64 = 254_016_000_000;

/// The disc a test builds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Form {
    Dvd,
    /// A Blu-ray disc with SD video, whose menus are a DVD's MPEG-2.
    SdBluRay,
    /// A Blu-ray disc of 720p at 23.976, whose menus are HD H.264.
    Hd720,
}

impl Form {
    fn hd(self) -> bool {
        self == Form::Hd720
    }
}

/// A project with a motion menu, a still menu with sound, a menu that does not move and two titles, and the folders it is
/// built in.
struct Disc {
    dir: TempDir,
    form: Form,
    project: Project,
    /// The cache the builds with a cache use (moved by an edit).
    cache: PathBuf,
    builds: u32,
    title: TimelineId,
    motion: MenuId,
    still: MenuId,
    plain: MenuId,
    /// The video of the motion menu's background with other pictures after its first half second.
    back: AssetId,
}

impl Disc {
    fn new(name: &str, form: Form) -> Disc {
        let dir = TempDir::new(name).unwrap();
        let (video, back, tone) = (
            dir.join("video.m2v"),
            dir.join("back.m2v"),
            dir.join("tone.wav"),
        );
        made::video(&video).unwrap();
        made::video_turned(&back).unwrap();
        made::tone(&tone).unwrap();
        let mut project = Project::default();
        match form {
            Form::Dvd => project.settings.kind = DiscKind::Dvd,
            Form::SdBluRay => project.settings.kind = DiscKind::BluRay,
            Form::Hd720 => {
                project.settings.kind = DiscKind::BluRay;
                project.settings.bd_video = BdVideo::Hd720p23;
            }
        }
        let v = project.add_asset(&video).unwrap();
        let back = project.add_asset(&back).unwrap();
        let sound = project.add_asset(&tone).unwrap();
        let title = project.add_timeline(v, Some("Main".to_owned())).unwrap();
        if form.hd() {
            // (The HD title is coded by the build: two seconds of it.)
            project.timeline_mut(title).unwrap().video_trims = vec![ClipTrim {
                start: 0,
                end: Some(48),
            }];
        }
        project
            .add_chapter(title, Tick(TICKS_PER_SECOND), None)
            .unwrap();
        let play = Link::Timeline {
            id: title,
            chapter: 0,
        };
        // A motion menu of a second over the video, with a button that shows the title's first chapter.
        let motion = project.add_menu(Some("Motion".to_owned())).unwrap();
        project
            .add_button(motion, "Play".to_owned(), None, play.clone())
            .unwrap();
        let found = project.menu_mut(motion).unwrap();
        found.background = MenuBackground::Video {
            asset: v,
            seconds: 1,
            layers: None,
        };
        found.buttons[0].thumbnail = Some(ThumbnailArea::WHOLE);
        // A still menu of two seconds of the tone, with a button that shows the title's second chapter.
        let still = project.add_menu(Some("Still".to_owned())).unwrap();
        let second = Link::Timeline {
            id: title,
            chapter: 1,
        };
        project
            .add_button(still, "Back".to_owned(), None, second)
            .unwrap();
        let found = project.menu_mut(still).unwrap();
        found.buttons[0].thumbnail = Some(ThumbnailArea::WHOLE);
        found.background = MenuBackground::Color {
            color: [20, 40, 120],
        };
        found.audio = Some(sound);
        found.duration_seconds = Some(2);
        // A menu that does not move.
        let plain = project.add_menu(Some("Plain".to_owned())).unwrap();
        project
            .add_button(plain, "Main".to_owned(), None, play)
            .unwrap();
        project.menu_mut(plain).unwrap().background = MenuBackground::Color {
            color: [90, 20, 20],
        };
        // The tone alone, on black the build makes (M6.1647: in the cache). (On an HD disc the build codes it: left out.)
        if !form.hd() {
            let alone = project.add_empty_timeline(Some("Tone".to_owned())).unwrap();
            project
                .timeline_mut(alone)
                .unwrap()
                .audio
                .push(AudioTrack::of(sound));
        }
        project.settings.first_play = Link::Menu {
            id: motion,
            button: None,
        };
        let cache = dir.join("cache");
        Disc {
            dir,
            form,
            project,
            cache,
            builds: 0,
            title,
            motion,
            still,
            plain,
            back,
        }
    }

    /// Builds the disc into a folder of its own with the cache in `cache`.
    fn built_with(&mut self, cache: &Path) -> PathBuf {
        self.builds += 1;
        let disc = self.dir.join(format!("disc-{}", self.builds));
        let options = BuildOptions {
            output: OutputKind::Folder,
            path: disc.clone(),
            cache: Some(cache.to_path_buf()),
            audio_language: None,
            project_cache: None,
        };
        build(&self.project, &options).unwrap_or_else(|error| panic!("{:?}: {error}", self.form));
        disc
    }

    /// Builds the disc with its cache.
    fn built(&mut self) -> PathBuf {
        let cache = self.cache.clone();
        self.built_with(&cache)
    }

    /// Whether a build with the cache writes the disc a build from an empty cache does (both are removed after).
    fn same_as_from_nothing(&mut self, what: &str) {
        let warm = self.built();
        let empty = self.dir.join(format!("empty-cache-{}", self.builds));
        let fresh = self.built_with(&empty);
        let (a, b) = (files(&warm), files(&fresh));
        assert!(!a.is_empty(), "{:?}: no disc", self.form);
        assert_eq!(
            a.keys().collect::<Vec<_>>(),
            b.keys().collect::<Vec<_>>(),
            "{:?} after {what}",
            self.form
        );
        for (name, bytes) in &a {
            assert!(
                b.get(name) == Some(bytes),
                "{:?} after {what}: {name} is not the one from an empty cache",
                self.form
            );
        }
        for folder in [&warm, &fresh, &empty] {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    /// The plays of the menus in the cache, with when each was written.
    fn plays(&self) -> BTreeMap<String, SystemTime> {
        std::fs::read_dir(&self.cache)
            .unwrap()
            .filter_map(Result::ok)
            .filter_map(|entry| {
                let name = entry.file_name().to_string_lossy().into_owned();
                let play = name.starts_with("motion-")
                    && (name.ends_with(".m2v") || name.ends_with(".m2ts"));
                let written = entry.metadata().ok()?.modified().ok()?;
                play.then_some((name, written))
            })
            .collect()
    }
}

/// The files of the disc folder `folder` and the folders in it, by their path in it.
fn files(folder: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![folder.to_path_buf()];
    while let Some(next) = folders.pop() {
        for entry in std::fs::read_dir(&next).unwrap().filter_map(Result::ok) {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let name = path
                    .strip_prefix(folder)
                    .unwrap()
                    .to_string_lossy()
                    .into_owned();
                found.insert(name, std::fs::read(&path).unwrap());
            }
        }
    }
    found
}

/// Copies the folder `from` and the folders in it to `to`, made new.
fn copied(from: &Path, to: &Path) {
    std::fs::create_dir(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap().filter_map(Result::ok) {
        let (path, into) = (entry.path(), to.join(entry.file_name()));
        if path.is_dir() {
            copied(&path, &into);
        } else {
            std::fs::copy(&path, &into).unwrap();
        }
    }
}

/// An edit of [`Disc`]: what it is, and whether the menus show it (`Some(true)`: a play is made again; `Some(false)`:
/// none is; `None`: either).
struct Edit {
    what: &'static str,
    shown: Option<bool>,
    apply: fn(&mut Disc),
}

/// The edits no menu shows.
fn edits_not_shown() -> Vec<Edit> {
    vec![
        Edit {
            what: "a chapter added to the title after those shown",
            shown: Some(false),
            apply: |disc| {
                let at = if disc.form.hd() { 3 } else { 8 };
                let at = Tick(TICKS_PER_SECOND / 2 * at);
                disc.project.add_chapter(disc.title, at, None).unwrap();
            },
        },
        Edit {
            what: "the title renamed",
            shown: Some(false),
            apply: |disc| {
                disc.project.timeline_mut(disc.title).unwrap().name = "Renamed".to_owned();
            },
        },
        Edit {
            what: "a timeline added",
            shown: Some(false),
            apply: |disc| {
                let video = disc.project.timeline(disc.title).unwrap().video;
                let added = disc
                    .project
                    .add_timeline(video, Some("Added".to_owned()))
                    .unwrap();
                if disc.form.hd() {
                    disc.project.timeline_mut(added).unwrap().video_trims = vec![ClipTrim {
                        start: 30,
                        end: Some(50),
                    }];
                }
            },
        },
        Edit {
            what: "the menu that does not move edited",
            shown: Some(false),
            apply: |disc| {
                let plain = disc.project.menu_mut(disc.plain).unwrap();
                plain.text_color = [250, 250, 0];
                plain.buttons[0].label = "Start".to_owned();
            },
        },
        Edit {
            what: "the black of the sound made again",
            shown: Some(false),
            apply: |disc| {
                for entry in std::fs::read_dir(&disc.cache)
                    .unwrap()
                    .filter_map(Result::ok)
                {
                    if entry.file_name().to_string_lossy().ends_with(".black.m2v") {
                        std::fs::remove_file(entry.path()).unwrap();
                    }
                }
            },
        },
        Edit {
            what: "the cache copied into another folder",
            shown: Some(false),
            apply: |disc| {
                let copy = disc.dir.join(format!("cache-copied-{}", disc.builds));
                copied(&disc.cache, &copy);
                disc.cache = copy;
            },
        },
        Edit {
            what: "the motion menu renamed",
            shown: Some(false),
            apply: |disc| disc.project.menu_mut(disc.motion).unwrap().name = "Moving".to_owned(),
        },
    ]
}

/// The edits a menu shows, or may.
fn edits_shown() -> Vec<Edit> {
    vec![
        Edit {
            what: "the motion menu's button relabelled",
            shown: Some(true),
            apply: |disc| {
                disc.project.menu_mut(disc.motion).unwrap().buttons[0].label = "Go".to_owned();
            },
        },
        Edit {
            what: "the motion menu's button moved",
            shown: Some(true),
            apply: |disc| {
                let button = &mut disc.project.menu_mut(disc.motion).unwrap().buttons[0];
                button.rect.x = button.rect.x.saturating_add(48);
            },
        },
        Edit {
            what: "a text put on the motion menu",
            shown: Some(true),
            apply: |disc| {
                let menu = disc.project.menu_mut(disc.motion).unwrap();
                let mut text = MenuText::of_button(&menu.buttons[0]).unwrap();
                text.text = "Hello".to_owned();
                text.y = text.y.saturating_add(120);
                menu.texts.push(text);
            },
        },
        Edit {
            what: "the motion menu's text colour changed",
            shown: Some(true),
            apply: |disc| disc.project.menu_mut(disc.motion).unwrap().text_color = [255, 64, 0],
        },
        Edit {
            what: "the background's later pictures changed (its first is the same)",
            shown: Some(true),
            apply: |disc| {
                let back = disc.back;
                let video = disc.project.timeline(disc.title).unwrap().video;
                let menu = disc.project.menu_mut(disc.motion).unwrap();
                if let MenuBackground::Video { asset, .. } = &mut menu.background {
                    // (Back and forth.)
                    *asset = if *asset == back { video } else { back };
                }
            },
        },
        Edit {
            what: "the motion menu made a second longer",
            shown: Some(true),
            apply: |disc| {
                let menu = disc.project.menu_mut(disc.motion).unwrap();
                if let MenuBackground::Video { seconds, .. } = &mut menu.background {
                    *seconds += 1;
                }
            },
        },
        Edit {
            what: "a loop point given to the motion menu",
            shown: Some(true),
            apply: |disc| {
                let menu = disc.project.menu_mut(disc.motion).unwrap();
                let at = menu.loop_point.map_or(TICKS_PER_SECOND / 2, |at| at.0 / 2);
                menu.loop_point = Some(Tick(at));
            },
        },
        Edit {
            what: "the poster frame of the chapter the button shows moved",
            shown: Some(true),
            apply: |disc| {
                let at = disc.project.timeline(disc.title).unwrap().chapters[0].poster;
                let at = at.map_or(TICKS_PER_SECOND / 2, |at| at.0 / 2);
                disc.project
                    .set_poster_frame(disc.title, 0, Some(Tick(at)))
                    .unwrap();
            },
        },
        Edit {
            what: "the still menu's background changed",
            shown: Some(true),
            apply: |disc| {
                let menu = disc.project.menu_mut(disc.still).unwrap();
                if let MenuBackground::Color { color } = &mut menu.background {
                    color[1] = color[1].wrapping_add(60);
                }
            },
        },
        Edit {
            what: "the still menu made a second longer",
            shown: Some(true),
            apply: |disc| {
                let menu = disc.project.menu_mut(disc.still).unwrap();
                menu.duration_seconds = menu.duration_seconds.map(|seconds| seconds + 1);
            },
        },
        Edit {
            what: "the menus made wide (or not)",
            shown: None,
            apply: |disc| {
                let menu = disc.project.menu_mut(disc.motion).unwrap();
                menu.widescreen = !menu.widescreen;
            },
        },
        Edit {
            what: "a chapter added before the one the still menu's button shows",
            shown: None,
            apply: |disc| {
                // (Once: then there is one there.)
                let _ = disc
                    .project
                    .add_chapter(disc.title, Tick(TICKS_PER_SECOND / 2), None);
            },
        },
        Edit {
            what: "the motion menu's highlight colour changed",
            shown: None,
            apply: |disc| {
                let menu = disc.project.menu_mut(disc.motion).unwrap();
                menu.highlight_color = [0, 255, 128];
            },
        },
        Edit {
            what: "an end action given to the motion menu",
            shown: None,
            apply: |disc| {
                let title = disc.title;
                disc.project.menu_mut(disc.motion).unwrap().end_action = Link::Timeline {
                    id: title,
                    chapter: 0,
                };
            },
        },
    ]
}

/// What `disc` was edited with so far, for the messages.
fn done(steps: &[&str]) -> String {
    steps.join(", then ")
}

/// M6.1672: after each edit no menu shows, the build makes no play of a menu again (it used to make the motion menu's
/// and the still menu's again after every one), and at the end the disc is the one built from an empty cache. A DVD,
/// a Blu-ray disc of SD video and one of 720p.
#[test]
fn an_edit_no_menu_shows_makes_no_menu_again() {
    for form in [Form::Dvd, Form::SdBluRay, Form::Hd720] {
        let mut disc = Disc::new("menu-plays-kept", form);
        let first = disc.built();
        let _ = std::fs::remove_dir_all(first);
        let plays = disc.plays();
        assert_eq!(plays.len(), 2, "{form:?}: {plays:?}");
        let mut steps = Vec::new();
        for edit in edits_not_shown() {
            (edit.apply)(&mut disc);
            steps.push(edit.what);
            let built = disc.built();
            let _ = std::fs::remove_dir_all(built);
            assert_eq!(
                disc.plays(),
                plays,
                "{form:?}: a play was made again after {}",
                done(&steps)
            );
        }
        disc.same_as_from_nothing(&done(&steps));
    }
}

/// The name of a play of the cache without what tells the pictures after the first: `motion-<first>` of
/// `motion-<first>-<all>.m2v`.
fn first_of(play: &str) -> Option<&str> {
    let (name, _) = play.split_once('.')?;
    Some(name.rsplit_once('-')?.0)
}

/// M6.1672: a motion menu whose background has the same first picture, and others after it, is made again. What the
/// build looks at before it draws all the pictures (the encoder's settings, how many pictures, the first of them) is the
/// same, and it finds the play by all of them.
#[test]
fn a_menu_whose_pictures_after_the_first_are_others_is_made_again() {
    for form in [Form::Dvd, Form::Hd720] {
        let mut disc = Disc::new("menu-plays-later", form);
        let first = disc.built();
        let _ = std::fs::remove_dir_all(first);
        let before = disc.plays();
        let back = disc.back;
        if let MenuBackground::Video { asset, .. } =
            &mut disc.project.menu_mut(disc.motion).unwrap().background
        {
            *asset = back;
        }
        disc.same_as_from_nothing("the background's later pictures changed");
        let made: Vec<String> = disc
            .plays()
            .into_keys()
            .filter(|name| !before.contains_key(name))
            .collect();
        assert_eq!(made.len(), 1, "{form:?}: {made:?}");
        // (Its first picture is the one before.)
        assert!(
            before
                .keys()
                .any(|kept| first_of(kept) == first_of(&made[0])),
            "{form:?}: {made:?} of {before:?}"
        );
    }
}

/// The order `count` things are taken in, from `seed` (an LCG).
fn shuffled(count: usize, mut seed: u64) -> Vec<usize> {
    let mut order: Vec<usize> = (0..count).collect();
    for at in (1..count).rev() {
        seed = seed
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        let other = usize::try_from((seed >> 33) % (u64::try_from(at).unwrap() + 1)).unwrap();
        order.swap(at, other);
    }
    order
}

/// M6.1672: the edits a menu shows and those it does not, one after another in an order of chance: after each a build
/// with the cache writes the disc a build from an empty cache does, and makes a play again when the menus show the edit
/// (the background's later pictures too, under a first picture that is the same) and none when they do not. The order
/// is `DISCCRAFT_MENU_PLAYS_SEED`'s (by default the same each run).
#[test]
fn a_disc_built_after_edits_is_the_one_built_from_nothing() {
    let seed = std::env::var("DISCCRAFT_MENU_PLAYS_SEED")
        .ok()
        .and_then(|seed| seed.parse().ok())
        .unwrap_or(1672_u64);
    for form in [Form::Dvd, Form::Hd720] {
        let mut disc = Disc::new("menu-plays-edited", form);
        let first = disc.built();
        let _ = std::fs::remove_dir_all(first);
        let mut edits = edits_shown();
        edits.extend(edits_not_shown());
        let mut steps = Vec::new();
        for at in shuffled(edits.len(), seed ^ u64::from(form.hd())) {
            let edit = &edits[at];
            let before = disc.plays();
            (edit.apply)(&mut disc);
            steps.push(edit.what);
            disc.same_as_from_nothing(&done(&steps));
            let made: Vec<_> = disc
                .plays()
                .into_iter()
                .filter(|(name, written)| before.get(name) != Some(written))
                .map(|(name, _)| name)
                .collect();
            if let Some(shown) = edit.shown {
                assert_eq!(
                    !made.is_empty(),
                    shown,
                    "{form:?} (seed {seed}): {made:?} made after {}",
                    done(&steps)
                );
            }
        }
    }
}
