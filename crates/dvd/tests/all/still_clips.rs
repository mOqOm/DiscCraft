//! M6.1336: a timeline of a picture (Encore's still clip) is a title that shows the picture for as long as its clip, with
//! its chapters where they were put.

use disccraft_project::{Link, Project, VideoStandard};
use disccraft_test_support::TempDir;
use std::path::Path;

/// A picture of 96 x 64 as a PNG: red on the left, blue on the right.
fn picture(path: &Path) {
    let mut bytes = Vec::new();
    let mut encoder = png::Encoder::new(&mut bytes, 96, 64);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let pixels: Vec<u8> = (0..96_u32 * 64)
        .flat_map(|index| {
            if index % 96 < 48 {
                [220, 30, 30]
            } else {
                [30, 30, 220]
            }
        })
        .collect();
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&pixels)
        .unwrap();
    std::fs::write(path, bytes).unwrap();
}

/// A DVD of a timeline of two still clips: one title, as long as the two, a chapter at the second and one inside the
/// first; the project keeps the pictures.
#[test]
fn a_still_timeline_is_a_title_of_its_pictures() {
    let dir = TempDir::new("dvd-still-title").unwrap();
    let path = dir.join("photo.png");
    picture(&path);
    let mut project = Project::default();
    project.settings.standard = VideoStandard::Ntsc;
    let still = project.add_asset(&path).unwrap();
    let timeline = project
        .add_empty_timeline(Some("photo".to_owned()))
        .unwrap();
    let rate = project.settings.frame_rate();
    let _ = project
        .append_still_clip(timeline, still, rate.tick_of(0), 60)
        .unwrap();
    let _ = project
        .append_still_clip(timeline, still, rate.tick_of(60), 45)
        .unwrap();
    let _ = project
        .add_chapter(timeline, rate.tick_of(25), None)
        .unwrap();
    project.settings.first_play = Link::Timeline {
        id: timeline,
        chapter: 0,
    };
    assert_eq!(disccraft_dvd::build_stops(&project), []);
    let cache = dir.join("cache");
    let out = dir.join("disc");
    disccraft_dvd::build_video_ts_with(&project, &out, &cache, &mut |_, _| {}).unwrap();
    let disc = disccraft_vm::load_video_ts(&out.join("VIDEO_TS")).unwrap();
    assert_eq!(disc.titles.len(), 1);
    assert_eq!(disc.titles[0].chapters, 3);
    let built = disccraft_dvd::with_rendered_stills(&project, &cache, &|_, _| None).unwrap();
    let videos = built.timeline(timeline).unwrap().videos();
    let pictures: Vec<usize> = videos
        .iter()
        .map(|video| {
            let stream = std::fs::read(&built.assets[video].path).unwrap();
            stream
                .windows(4)
                .filter(|code| *code == [0, 0, 1, 0])
                .count()
        })
        .collect();
    assert_eq!(pictures, [60, 45]);
    assert_eq!(project.timeline(timeline).unwrap().videos(), [still, still]);
}

/// M6.1668: a title that a chapter's end action or its own end action leaves for a menu is resumed from its start, as
/// Encore CS6's DVD is (docs/encore-behavior.md 9.153: its title calls the menu with resume cell 1). DiscCraft wrote
/// cell 0, which a player resumes at the chapter whose end action it was (that ran again at its end), and after the
/// title's end not at all; its preview went back nowhere from either.
#[test]
fn a_title_left_by_an_end_action_is_resumed_from_its_start() {
    use disccraft_vm::{Key, Location, Vm};
    let dir = TempDir::new("dvd-end-resume").unwrap();
    let path = dir.join("photo.png");
    picture(&path);
    let mut project = Project::default();
    project.settings.standard = VideoStandard::Ntsc;
    let still = project.add_asset(&path).unwrap();
    let timeline = project.add_empty_timeline(None).unwrap();
    let rate = project.settings.frame_rate();
    for (at, frames) in [(0, 60), (60, 45)] {
        let _ = project
            .append_still_clip(timeline, still, rate.tick_of(at), frames)
            .unwrap();
    }
    let _ = project
        .add_chapter(timeline, rate.tick_of(25), None)
        .unwrap();
    let menu = project.add_menu(None).unwrap();
    let _ = project
        .add_button(menu, "Resume".to_owned(), None, Link::Resume)
        .unwrap();
    let to_menu = Link::Menu {
        id: menu,
        button: None,
    };
    let found = project.timeline_mut(timeline).unwrap();
    found.chapters[1].end_action = to_menu.clone();
    found.end_action = to_menu;
    project.settings.first_play = Link::Timeline {
        id: timeline,
        chapter: 0,
    };
    let out = dir.join("disc");
    disccraft_dvd::build_video_ts_with(&project, &out, &dir.join("cache"), &mut |_, _| {}).unwrap();
    let disc = disccraft_vm::load_video_ts(&out.join("VIDEO_TS")).unwrap();
    let preview = disccraft_dvd::preview_model(&project).unwrap();
    let at = |chapter| Location::Title { title: 1, chapter };
    for (model, name) in [(&disc, "disc"), (&preview, "preview")] {
        let mut vm = Vm::start(model).unwrap();
        assert_eq!(*vm.location(), at(1), "{name}");
        // Chapter 1 has no end action; chapter 2's leads to the menu, and Resume there.
        vm.end_chapter().unwrap();
        let left = *vm.end_chapter().unwrap();
        let resumed = *vm.press(Key::Enter).unwrap();
        // The title's end in the last chapter.
        vm.jump_chapter(3).unwrap();
        let ended = *vm.finish_title().unwrap();
        let again = *vm.press(Key::Enter).unwrap();
        let in_menu = |location: Location| {
            matches!(location, Location::Menu { .. } | Location::VtsMenu { .. })
        };
        assert!(
            in_menu(left) && in_menu(ended),
            "{name}: {left:?} {ended:?}"
        );
        assert_eq!((resumed, again), (at(1), at(1)), "{name}");
    }
}
