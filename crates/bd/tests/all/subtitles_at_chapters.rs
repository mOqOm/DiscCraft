//! M6.1552: a player sent to a chapter reads the clip from that picture's entry point on, so a subtitle that starts there is
//! sent after the picture's first packet. It was sent up to a second before it is shown, and so before the picture, which comes
//! half a second before: gone to the chapter (or to the next slide), the player never had it.
//!
//! M6.1555: and a subtitle that is on the screen already at a chapter is sent again behind its picture.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use crate::loops_keep_the_button::starts;
use crate::many_slides::grey_png;
use crate::sound_past_video::grey_video;
use crate::subtitle_gaps::pes_heads;
use disccraft_project::{BdCodec, BdVideo, DiscKind, Link, Project, SubtitleTrack, Tick};
use disccraft_test_support::TempDir;
use std::path::Path;

const TICKS_PER_SECOND: i64 = 254_016_000_000;

/// What a clip has of its subtitles.
struct Subtitle {
    /// When it is shown, in seconds from the clip's start.
    shown: f64,
    /// Its first packet.
    packet: usize,
    /// Its composition's number, and its state: 0x80 starts anew, 0x40 shows again what is on the screen.
    composition: ([u8; 2], u8),
    /// What follows its composition: windows, palette and picture.
    rest: Vec<Vec<u8>>,
}

/// The subtitles that `out`'s first title shows, and its marks: the time, and the packet a player reads from.
fn read(out: &Path) -> (Vec<Subtitle>, Vec<(f64, usize)>) {
    let read = |name: &str| std::fs::read(out.join("BDMV").join(name)).unwrap();
    let clip = read("STREAM/00001.m2ts");
    let info = disccraft_bdmv::clpi::read_clpi(&read("CLIPINF/00001.clpi")).unwrap();
    let list = disccraft_bdmv::mpls::read_mpls(&read("PLAYLIST/00001.mpls")).unwrap();
    let start = f64::from(list.items[0].in_time) / 45_000.0;
    let heads = pes_heads(&clip, 0x1200);
    let places = starts(&clip, 0x1200);
    assert_eq!(heads.len(), places.len());
    for (packet, arrives, decoded) in &places {
        assert!(arrives < decoded, "packet {packet} is late");
    }
    let rest = |at: usize| {
        let after = heads[at + 1..].iter().map(|(_, _, payload)| payload);
        after.take_while(|payload| payload[0] != 0x16).cloned()
    };
    let subtitles = heads
        .iter()
        .zip(&places)
        .enumerate()
        .filter(|(_, ((_, _, payload), _))| payload[0] == 0x16 && payload[13] > 0)
        .map(|(at, ((_, shown, payload), (packet, ..)))| Subtitle {
            shown: *shown as f64 / 90_000.0 - start,
            packet: *packet,
            composition: ([payload[8], payload[9]], payload[10]),
            rest: rest(at).collect(),
        })
        .collect();
    let marks = list.marks.iter().map(|mark| {
        // (An entry point's time is rounded.)
        let entries = info.ep_map.iter();
        let before = entries.filter(|entry| entry.pts / 2 <= u64::from(mark.time) + 300);
        let entry = before.map(|entry| entry.spn as usize).max().unwrap();
        (f64::from(mark.time) / 45_000.0 - start, entry)
    });
    (subtitles, marks.collect())
}

/// Subtitles that start with a chapter, a little before its picture (the chapter is on the next one), a third of a second
/// after and eight tenths after, and over one, in SD MPEG-2 and in H.264. M6.1555: the last one is sent again at the chapter.
#[test]
fn a_subtitle_that_starts_at_a_chapter_is_there_for_it() {
    let dir = TempDir::new("bd-subtitles-at-chapters").unwrap();
    let film = dir.join("film.m2v");
    grey_video(&film, 360);
    let cues = [
        (2_002, 2_900),
        (3_990, 4_900),
        (6_320, 6_900),
        (8_830, 9_200),
        (9_500, 11_000),
    ];
    let srt: String = cues
        .iter()
        .enumerate()
        .map(|(at, (from, to))| {
            let time = |ms: u32| format!("00:00:{:02},{:03}", ms / 1000, ms % 1000);
            format!("{at}\n{} --> {}\nLine {at}\n\n", time(*from), time(*to))
        })
        .collect();
    std::fs::write(dir.join("film.srt"), srt).unwrap();
    for (video, codec) in [
        (BdVideo::Sd, BdCodec::Auto),
        (BdVideo::Hd1080p23, BdCodec::H264),
    ] {
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        project.settings.bd_video = video;
        project.settings.bd_codec = codec;
        let asset = project.add_asset(&film).unwrap();
        project.assets.get_mut(&asset).unwrap().bluray_video = Some(video);
        let timeline = project.add_timeline(asset, None).unwrap();
        for second in [2, 4, 6, 8, 10] {
            let at = Tick(TICKS_PER_SECOND * second * 1001 / 1000);
            let _ = project.add_chapter(timeline, at, None).unwrap();
        }
        project.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        let asset = project.add_asset(&dir.join("film.srt")).unwrap();
        let tracks = &mut project.timeline_mut(timeline).unwrap().subtitles;
        tracks.push(SubtitleTrack {
            stream: 0,
            asset,
            language: "en".to_owned(),
            group: 0,
            spans: Vec::new(),
        });
        let out = dir.join(format!("{video:?}"));
        let _ = disccraft_bd::build_bdmv(&project, &out).unwrap();
        let (subtitles, marks) = read(&out);
        assert_eq!((subtitles.len(), marks.len()), (6, 6), "{video:?}");
        for ((subtitle, (from, _)), (at, entry)) in subtitles.iter().zip(cues).zip(&marks[1..]) {
            // Shown when it was (to a picture).
            let from = f64::from(from) / 1000.0;
            assert!((subtitle.shown - from).abs() < 0.04, "{video:?}: {from}");
            // (The last one starts before its chapter, and is on the screen then.)
            assert_eq!(
                *entry < subtitle.packet,
                subtitle.shown > at - 0.04,
                "{video:?}: shown at {}, the chapter at {at}",
                subtitle.shown
            );
            assert_eq!(subtitle.composition.1, 0x80);
        }
        // (Shown again, as it is, with the chapter's picture.)
        let (over, again) = (&subtitles[4], &subtitles[5]);
        let (at, entry) = marks[5];
        assert!((again.shown - at).abs() < 0.001 && entry < again.packet);
        assert_eq!(again.composition, (over.composition.0, 0x40), "{video:?}");
        assert!(over.rest.len() >= 4 && again.rest == over.rest, "{video:?}");
    }
}

/// A slideshow's: each starts with its slide, a chapter.
#[test]
fn a_slides_subtitle_is_there_for_the_slide() {
    let dir = TempDir::new("bd-slides-subtitles").unwrap();
    let mut project = Project::default();
    project.settings.kind = DiscKind::BluRay;
    let show = project.add_slideshow(Some("Slides".to_string())).unwrap();
    for level in [40, 100, 160] {
        let path = dir.join(format!("{level}.png"));
        grey_png(&path, level);
        let picture = project.add_asset(&path).unwrap();
        let slide = project
            .add_slide(show, picture, Tick(2 * TICKS_PER_SECOND))
            .unwrap();
        project.set_slide_subtitle(show, slide, true).unwrap();
    }
    project.settings.first_play = Link::Slideshow { id: show };
    let out = dir.join("disc");
    let _ = disccraft_bd::build_bdmv(&project, &out).unwrap();
    let (subtitles, marks) = read(&out);
    assert_eq!((subtitles.len(), marks.len()), (3, 3));
    for (subtitle, (at, entry)) in subtitles.iter().zip(marks) {
        assert!((subtitle.shown - at).abs() < 0.04);
        assert!(entry < subtitle.packet, "the slide at {at} has none");
    }
}
