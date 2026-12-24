//! M6.1336: a timeline of a picture (Encore's still clip) on a Blu-ray: an HD disc makes its stills at the title's HD
//! format, an SD one as a DVD's, and both are titles as long as their still clips.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use disccraft_project::{DiscKind, Link, Project};
use disccraft_test_support::TempDir;
use disccraft_vm::load_bdmv;
use std::path::Path;

fn grey_png(path: &Path, level: u8) {
    let file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let mut encoder = png::Encoder::new(file, 64, 48);
    encoder.set_color(png::ColorType::Grayscale);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&vec![level; 64 * 48]).unwrap();
}

/// A still timeline of two clips (40 and 20 frames) with a chapter at the second, built as an HD and an SD Blu-ray.
#[test]
fn a_still_timeline_is_a_blu_ray_title() {
    for hd in [true, false] {
        let dir = TempDir::new("bd-still-title").unwrap();
        let path = dir.join("photo.png");
        grey_png(&path, 180);
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        if hd {
            let _ = project.settings.take_blu_ray_defaults();
        }
        assert_eq!(project.settings.bd_video.hd().is_some(), hd);
        let still = project.add_asset(&path).unwrap();
        let timeline = project
            .add_empty_timeline(Some("photo".to_owned()))
            .unwrap();
        let rate = project.settings.frame_rate();
        let _ = project
            .append_still_clip(timeline, still, rate.tick_of(0), 40)
            .unwrap();
        let _ = project
            .append_still_clip(timeline, still, rate.tick_of(40), 20)
            .unwrap();
        project.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        let out = dir.join("disc");
        disccraft_bd::build_bdmv_with(&project, &out, &dir.join("cache"), &mut |_, _| {})
            .unwrap_or_else(|error| panic!("hd {hd}: {error}"));
        let disc = load_bdmv(&out.join("BDMV")).unwrap();
        assert_eq!(disc.titles.len(), 1, "hd {hd}");
        assert_eq!(project.timeline(timeline).unwrap().videos(), [still, still]);
    }
}
