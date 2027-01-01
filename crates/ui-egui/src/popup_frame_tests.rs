//! M6.1782: the frame of a video the editor shows in a shape of its own is asked in that shape. A Blu-ray pop-up menu's
//! Background Frame (the Menu Viewer, the Flowchart's and the Project panel's pictures of the menu) was asked without a
//! size, which is the 720 x 480 frame of a 4:3 screen: over an HD or a 16:9 menu a 16:9 video had black bands above and
//! below and was drawn flattened, and a 4:3 one on an HD disc was drawn stretched, with no bars beside it. The Project
//! Preview plays the title fitted into its own frame (HD always 16:9, SD by the timeline), as the disc has it. The
//! Timeline Viewer's last frame of a clip was that 4:3 frame too, beside pictures of the clips' 16:9 size.
//!
//! ffmpeg makes the videos (the test is skipped without it).
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::{Path, PathBuf};
use std::process::Command;

use disccraft_project::MenuId;
use disccraft_test_support::{LONGEST_WAIT, TempDir, ffmpeg};
use serde_json::json;

use crate::ui_test::Window;

/// A red video `width` x `height` (square pixels), two seconds at `rate` (`24000/1001`, `30000/1001`) frames a second.
fn red_video(ffmpeg: &Path, dir: &Path, (width, height): (u32, u32), rate: &str) -> PathBuf {
    let path = dir.join(format!(
        "red-{width}x{height}-{}.mpg",
        rate.replace('/', "-")
    ));
    let made = Command::new(ffmpeg)
        .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"])
        .arg(format!(
            "color=c=red:size={width}x{height}:rate={rate}:duration=2"
        ))
        .args(["-c:v", "mpeg2video", "-q:v", "2", "-g", "12"])
        .args(["-aspect", &format!("{width}:{height}")])
        .arg(&path)
        .status()
        .unwrap();
    assert!(made.success(), "ffmpeg made no {}", path.display());
    path
}

/// What a pixel of the picture is.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Seen {
    Red,
    Black,
    Other([u8; 3]),
}

fn seen(rgb: &[u8], width: usize, (x, y): (usize, usize)) -> Seen {
    let at = (y * width + x) * 3;
    let pixel = [rgb[at], rgb[at + 1], rgb[at + 2]];
    match pixel {
        [r, g, b] if r > 150 && g < 80 && b < 80 => Seen::Red,
        [r, g, b] if r < 40 && g < 40 && b < 40 => Seen::Black,
        other => Seen::Other(other),
    }
}

/// One case: the disc's Blu-ray video (`disc.setBlurayVideo`), its aspect (for an SD one), the video and the timeline's
/// aspect (when not its own).
type Case<'a> = (&'a str, Option<&'a str>, &'a Path, Option<&'a str>);

/// A Blu-ray project of `case` with a timeline of its video and a pop-up menu over it (its Background Timeline, at one
/// second): the menu and the disc's frame.
fn popup_over(window: &mut Window, (video, aspect, file, shape): Case<'_>) -> (MenuId, (u32, u32)) {
    let _ = window.run(
        "file.new",
        json!({ "kind": "bluRay", "discardChanges": true }),
    );
    let _ = window.run("disc.setBlurayVideo", json!({ "video": video }));
    if let Some(aspect) = aspect {
        let _ = window.run("disc.setAspect", json!({ "aspect": aspect }));
    }
    let asset = window.run("asset.import", json!({ "path": file }))["asset"].clone();
    let timeline = window.run("timeline.create", json!({ "asset": asset }))["timeline"].clone();
    if let Some(shape) = shape {
        let _ = window.run(
            "timeline.setAspect",
            json!({ "timeline": timeline, "aspect": shape }),
        );
    }
    let menu = window.run("menu.create", json!({ "name": "Scenes", "popup": true }))["menu"]
        .as_u64()
        .unwrap();
    let frame = disccraft_project::frame_size(&window.app.session.project.settings);
    let (width, height) = (i64::from(frame.0), i64::from(frame.1));
    // (A button low on the left, away from the pixels looked at.)
    let rect = json!({ "x": width / 10, "y": height * 8 / 10, "w": width / 10, "h": height / 12 });
    let _ = window.run(
        "menu.addButton",
        json!({ "menu": menu, "label": "Play", "target": { "timeline": timeline }, "rect": rect }),
    );
    let _ = window.run(
        "menu.setPopupBackground",
        json!({ "menu": menu, "timeline": timeline, "timecode": "00;00;01;00" }),
    );
    let _ = window.settle_media();
    (MenuId(menu), (u32::from(frame.0), u32::from(frame.1)))
}

/// The picture of pop-up menu `menu` the editor draws, once its video's frame is there: (width, height, RGB).
fn menu_picture(window: &mut Window, menu: MenuId) -> (usize, usize, Vec<u8>) {
    let started = std::time::Instant::now();
    loop {
        let found = window
            .app
            .session
            .project
            .menus
            .get(&menu)
            .cloned()
            .unwrap();
        let rendered = window.app.render_menu_picture(&found).unwrap();
        let (width, height) = (usize::from(rendered.width), usize::from(rendered.height));
        if seen(&rendered.rgb, width, (width / 2, height / 2)) == Seen::Red {
            return (width, height, rendered.rgb);
        }
        assert!(
            started.elapsed() < LONGEST_WAIT,
            "no video under the pop-up: {:?}",
            seen(&rendered.rgb, width, (width / 2, height / 2))
        );
        let _ = window.settle_media();
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}

/// The Menu Viewer's (the Flowchart's, the Project panel's) picture of a pop-up menu shows its Background Timeline's
/// title as the disc does: a 16:9 video fills an HD title (1080 and 720, also one an SD Blu-ray keeps HD) and a 16:9 SD
/// one, and is letterboxed in a 4:3 SD one; a 4:3 video fills a 4:3 SD title and has bars beside it in an HD one and a
/// 16:9 SD one. A 4:3 SD Blu-ray's timeline of a 16:9 video is 16:9 (its own shape): its title fills the disc's frame,
/// and the menu's pixels are over it as the player puts them (the Project Preview stretches the menu over the title), so
/// the video fills the menu too. Before, every case was the frame of a 4:3 screen: a 16:9 video had bands above and below
/// over every menu, a 4:3 one none beside it. (What the disc has was seen on folders the command line built of these
/// cases, decoded by ffmpeg: the titles' bars, and the 8 pixels beside the 704 of an SD title, which the samples here keep
/// clear of.)
#[test]
fn a_popup_menu_is_shown_over_its_title_as_the_disc_shows_it() {
    use Seen::{Black, Red};
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("popup-frame").unwrap();
    // (An HD format's, which an SD Blu-ray keeps as it is (M6.1321); and two that are made SD there.)
    let hd = red_video(&ffmpeg, &dir, (1280, 720), "24000/1001");
    let wide = red_video(&ffmpeg, &dir, (1280, 720), "30000/1001");
    let square = red_video(&ffmpeg, &dir, (640, 480), "30000/1001");
    let mut window = Window::new();
    window.app.language = crate::i18n::Language::En;
    // (What is above the picture and beside it.)
    let cases: [(Case<'_>, (Seen, Seen)); 9] = [
        (("1080p23.976", None, &hd, None), (Red, Red)),
        (("720p23.976", None, &hd, None), (Red, Red)),
        (("sd", Some("16:9"), &hd, None), (Red, Red)),
        (("sd", Some("16:9"), &wide, None), (Red, Red)),
        (("sd", Some("4:3"), &wide, Some("4:3")), (Black, Red)),
        (("sd", Some("4:3"), &wide, None), (Red, Red)),
        (("1080p23.976", None, &square, None), (Red, Black)),
        (("sd", Some("16:9"), &square, Some("16:9")), (Red, Black)),
        (("sd", Some("4:3"), &square, None), (Red, Red)),
    ];
    let mut found = Vec::new();
    let mut wanted = Vec::new();
    for (case, expected) in cases {
        let (menu, frame) = popup_over(&mut window, case);
        let (width, height, rgb) = menu_picture(&mut window, menu);
        let frame = (
            usize::try_from(frame.0).unwrap(),
            usize::try_from(frame.1).unwrap(),
        );
        assert_eq!((width, height), frame, "{case:?}");
        let name = case.2.file_name().unwrap().to_string_lossy().into_owned();
        let (top, side) = (height * 4 / 100, width * 4 / 100);
        found.push((
            (case.0, case.1, name.clone(), case.3),
            (
                seen(&rgb, width, (width / 2, top)),
                seen(&rgb, width, (side, height / 2)),
            ),
        ));
        wanted.push(((case.0, case.1, name, case.3), expected));
    }
    assert_eq!(found, wanted);
}

/// The Timeline Viewer's last frame of a clip is of the size and shape of the pictures along it (a 16:9 video's with
/// no bands). Before: the 720 x 480 frame of a 4:3 screen.
#[test]
fn a_clips_last_frame_is_of_the_shape_of_its_other_pictures() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("last-frame").unwrap();
    let wide = red_video(&ffmpeg, &dir, (1280, 720), "24000/1001");
    let mut window = Window::new();
    window.app.language = crate::i18n::Language::En;
    let _ = window.run(
        "file.new",
        json!({ "kind": "bluRay", "discardChanges": true }),
    );
    let asset = window.run("asset.import", json!({ "path": wide }))["asset"]
        .as_u64()
        .unwrap();
    let made = window.run("timeline.create", json!({ "asset": asset }));
    let timeline = made["timeline"].as_u64().unwrap();
    window.app.select(crate::app::Selection::Timeline(
        disccraft_project::TimelineId(timeline),
    ));
    window
        .app
        .show_panel(crate::workspace::Panel::TimelineViewer);
    let _ = window.settle_media();
    assert!(window.settle_timeline(timeline));
    let started = std::time::Instant::now();
    let size = loop {
        let made = window
            .app
            .last_frames
            .iter()
            .find(|((of, _), _)| *of == asset);
        if let Some((_, Some(texture))) = made {
            break texture.size();
        }
        assert!(started.elapsed() < LONGEST_WAIT, "no last frame");
        let _ = window.pass(Vec::new());
        std::thread::sleep(std::time::Duration::from_millis(20));
    };
    let (width, height) = crate::clip_thumbs::THUMB_SIZE;
    let wanted = [
        usize::try_from(width).unwrap(),
        usize::try_from(height).unwrap(),
    ];
    assert_eq!(size, wanted, "{made}");
}
