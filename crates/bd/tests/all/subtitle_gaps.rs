//! M6.1354: subtitles closer together than the five frames Encore asks of an HD Blu-ray title (Fix Gaps, Check Project's
//! subtitle spacing) are still built so that a player decodes each in time: a display set that starts an epoch clears the
//! graphics plane when its decoding starts, so the one before it is off the screen by then (`disccraft_pgs`'s
//! `time_display_sets`, M6.884 and M6.1088), and none is left out.

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use crate::sound_past_video::grey_video;
use disccraft_project::{DiscKind, Link, Project, SubtitleTrack};
use disccraft_test_support::TempDir;

/// A display set's composition, as the transport stream carries it: when it is decoded and shown (90 kHz), whether it
/// starts an epoch, and how many objects it shows.
#[derive(Debug, Clone, Copy)]
struct Composition {
    dts: u64,
    pts: u64,
    epoch: bool,
    objects: u8,
}

/// A 33-bit time stamp of a PES header.
fn stamp(bytes: &[u8]) -> u64 {
    (u64::from(bytes[0] >> 1) & 7) << 30
        | u64::from(bytes[1]) << 22
        | u64::from(bytes[2] >> 1) << 15
        | u64::from(bytes[3]) << 7
        | u64::from(bytes[4] >> 1)
}

/// The decoding and presentation times of each PES packet of PID `pid` that starts in `m2ts`, and the start of its
/// payload (in that transport packet).
pub(crate) fn pes_heads(m2ts: &[u8], pid: u16) -> Vec<(u64, u64, Vec<u8>)> {
    m2ts.as_chunks::<192>()
        .0
        .iter()
        .filter_map(|packet| {
            let ts = &packet[4..];
            let found = u16::from(ts[1] & 0x1F) << 8 | u16::from(ts[2]);
            if ts[0] != 0x47 || ts[1] & 0x40 == 0 || ts[3] & 0x10 == 0 || found != pid {
                return None;
            }
            let at = if ts[3] & 0x20 != 0 {
                5 + usize::from(ts[4])
            } else {
                4
            };
            let pes = ts.get(at..)?;
            if pes.get(..3)? != [0, 0, 1] || pes.get(7)? & 0x80 == 0 {
                return None;
            }
            let pts = stamp(pes.get(9..14)?);
            let dts = if pes[7] & 0x40 != 0 {
                stamp(pes.get(14..19)?)
            } else {
                pts
            };
            let payload = pes.get(9 + usize::from(pes[8])..)?;
            Some((dts, pts, payload.to_vec()))
        })
        .collect()
}

/// Six subtitles of a text file 0, 1, 2, 3 and 4 frames of 29.97 apart on an HD Blu-ray title (Fix Gaps not used): all
/// six are shown, each display set is decoded before it is shown and after the one before it, and each epoch starts being
/// decoded only once the subtitle before it is off the screen.
#[test]
fn subtitles_closer_than_five_frames_are_decoded_in_time() {
    let dir = TempDir::new("bd-subtitle-gaps").unwrap();
    let video = dir.join("film.m2v");
    grey_video(&video, 90);
    let srt = dir.join("close.srt");
    let cues = [
        (100, 500),
        (500, 900),
        (934, 1300),
        (1367, 1800),
        (1900, 2300),
        (2434, 2800),
    ];
    let time = |ms: u32| format!("00:00:{:02},{:03}", ms / 1000, ms % 1000);
    let text: String = cues
        .iter()
        .enumerate()
        .map(|(at, (start, end))| {
            format!(
                "{}\n{} --> {}\nLine {at}\n\n",
                at + 1,
                time(*start),
                time(*end)
            )
        })
        .collect();
    std::fs::write(&srt, text).unwrap();
    let mut project = Project::default();
    project.settings.kind = DiscKind::BluRay;
    let _ = project.settings.take_blu_ray_defaults();
    let video = project.add_asset(&video).unwrap();
    // (In HD: SD video's titles are SD by themselves, M6.1414, and NTSC SD needs no gap.)
    project.assets.get_mut(&video).unwrap().bluray_video = Some(project.settings.bd_video);
    let timeline = project.add_timeline(video, None).unwrap();
    project.settings.first_play = Link::Timeline {
        id: timeline,
        chapter: 0,
    };
    let asset = project.add_asset(&srt).unwrap();
    project
        .timeline_mut(timeline)
        .unwrap()
        .subtitles
        .push(SubtitleTrack {
            stream: 0,
            asset,
            language: "en".to_owned(),
            group: 0,
            spans: Vec::new(),
        });
    // The five gaps are under five frames: Check Project says so, and Fix Gaps would widen them.
    assert_eq!(disccraft_dvd::streams::close_subtitles(&project).len(), 5);
    let out = dir.join("disc");
    disccraft_bd::build_bdmv_with(&project, &out, &dir.join("cache"), &mut |_, _| {}).unwrap();
    let mut heads = Vec::new();
    for file in std::fs::read_dir(out.join("BDMV/STREAM")).unwrap() {
        heads.extend(pes_heads(
            &std::fs::read(file.unwrap().path()).unwrap(),
            0x1200,
        ));
    }
    assert!(heads.iter().all(|(dts, pts, _)| dts <= pts), "{heads:?}");
    assert!(heads.windows(2).all(|two| two[0].0 <= two[1].0));
    let compositions: Vec<Composition> = heads
        .iter()
        .filter(|(_, _, payload)| payload.first() == Some(&0x16))
        .map(|(dts, pts, payload)| Composition {
            dts: *dts,
            pts: *pts,
            epoch: payload[10] & 0x80 != 0,
            objects: payload[13],
        })
        .collect();
    let shown: Vec<&Composition> = compositions.iter().filter(|set| set.objects > 0).collect();
    assert_eq!(shown.len(), cues.len(), "{compositions:?}");
    // Each shown when its subtitle starts (to a frame), counted from the first.
    let first = shown[0].pts;
    for (set, (start, _)) in shown.iter().zip(cues) {
        let at = (set.pts - first) as f64 / 90.0 + 100.0;
        assert!((at - f64::from(start)).abs() < 34.0, "{at} ms for {start}");
    }
    for two in compositions.windows(2) {
        if two[1].epoch {
            assert!(two[1].dts >= two[0].pts, "{compositions:?}");
        }
    }
}
