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
