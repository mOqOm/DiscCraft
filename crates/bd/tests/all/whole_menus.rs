//! M6.1401: a moving menu of a Blu-ray plays all of the video behind it, or of its sound (docs/encore-behavior.md 9.107): a loop
//! was 30 seconds at most, and the sound of a menu without a duration ended after two minutes.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use crate::short_loops::{built, numbered_wav, of_film};
use disccraft_mpeg2venc::Frame420;
use disccraft_project::{BdVideo, DiscKind, Link, MenuBackground, Project};
use disccraft_test_support::TempDir;
use disccraft_transcode::{TranscodeOptions, encode_frames};

/// 34 seconds of pictures behind a menu, and 122 of sound under a still one.
#[test]
fn a_menu_is_as_long_as_its_video_or_its_sound() {
    // Of 29.97 a second.
    const PICTURES: u64 = 1019;
    const SOUND: u32 = 122;
    let dir = TempDir::new("bd-whole-menus").unwrap();
    let grey = |level: u8| Frame420 {
        width: 720,
        height: 480,
        y: vec![level; 720 * 480],
        cb: vec![128; 360 * 240],
        cr: vec![128; 360 * 240],
    };
    let coded = encode_frames(
        PICTURES,
        &mut |take| (0..PICTURES).try_for_each(|at| take(at, &grey((at / 8) as u8 + 60))),
        None,
        &TranscodeOptions::default(),
    )
    .unwrap();
    let path = dir.join("background.m2v");
    std::fs::write(&path, coded).unwrap();
    let wav = dir.join("sound.wav");
    std::fs::write(&wav, numbered_wav(SOUND * 48_000)).unwrap();

    for (video, moves) in [
        (BdVideo::Sd, true),
        (BdVideo::Hd720p23, true),
        (BdVideo::Sd, false),
    ] {
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        project.settings.bd_video = video;
        let asset = project.add_asset(&path).unwrap();
        let sound = project.add_asset(&wav).unwrap();
        let title = project.add_timeline(asset, None).unwrap();
        let menu = project.add_menu(None).unwrap();
        let play = Link::Timeline {
            id: title,
            chapter: 0,
        };
        project
            .add_button(menu, "Play".to_owned(), None, play)
            .unwrap();
        let seconds = disccraft_dvd::loop_seconds(&project, asset).unwrap();
        assert_eq!(seconds, 34);
        let found = project.menu_mut(menu).unwrap();
        found.audio = Some(sound);
        if moves {
            found.background = MenuBackground::Video {
                asset,
                seconds,
                layers: None,
            };
        }
        project.settings.first_play = Link::Menu {
            id: menu,
            button: None,
        };
        let name = format!("{video:?}-{moves}");
        let menu = built(&project, &dir.join(&name));
        let (length, pictures) = match (video, moves) {
            (_, false) => (SOUND * 45_000, u64::from(SOUND) * 30_000 / 1001),
            (BdVideo::Hd720p23, true) => (of_film(815), 815),
            (_, true) => (34 * 45_045, 1019),
        };
        assert!(
            menu.length.abs_diff(length) < 3_100,
            "{name}: {}",
            menu.length
        );
        assert!(
            (menu.pictures.len() as u64).abs_diff(pictures) <= 1,
            "{name}: {}",
            menu.pictures.len()
        );
        // The sound goes on to the end.
        let heard = (menu.length as usize) / 45_000 * 48_000 - 48_000;
        assert!(menu.sound.len() >= heard, "{name}: {}", menu.sound.len());
        for (at, sample) in menu.sound.iter().take(heard).enumerate() {
            assert_eq!(*sample, (at + 1) as u16, "{name} at {at}");
        }
    }
}
