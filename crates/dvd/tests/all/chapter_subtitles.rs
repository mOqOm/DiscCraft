//! M6.1560: a subtitle that is on the screen where a chapter starts is there for a player that goes to that chapter.

use disccraft_project::{DiscKind, Link, Project, SubtitleTrack, VideoStandard};
use disccraft_spu::{DecodedSpu, decode_spu};
use disccraft_test_support::TempDir;

/// 8 seconds of grey NTSC, a chapter at 2, 4 and 6 s, and two subtitle tracks.
fn project(dir: &TempDir, first: &str, second: &str) -> Project {
    let video = dir.join("film.m2v");
    crate::sound_past_video::grey_video(&video, 240, VideoStandard::Ntsc);
    let mut project = Project::default();
    project.settings.kind = DiscKind::Dvd;
    project.settings.standard = VideoStandard::Ntsc;
    let video = project.add_asset(&video).unwrap();
    let timeline = project.add_timeline(video, None).unwrap();
    for (stream, cues) in [first, second].into_iter().enumerate() {
        let path = dir.join(format!("{stream}.srt"));
        std::fs::write(&path, cues).unwrap();
        let asset = project.add_asset(&path).unwrap();
        let track = SubtitleTrack {
            stream: 0,
            asset,
            language: "en".to_owned(),
            group: 0,
            spans: Vec::new(),
        };
        project
            .timeline_mut(timeline)
            .unwrap()
            .subtitles
            .push(track);
    }
    let rate = project.settings.frame_rate();
    for frame in [60, 120, 180] {
        let _ = project
            .add_chapter(timeline, rate.tick_of(frame), None)
            .unwrap();
    }
    project.settings.first_play = Link::Timeline {
        id: timeline,
        chapter: 0,
    };
    project
}

/// A subpicture unit of a title.
struct Sent {
    stream: u8,
    /// 90 kHz.
    pts: u64,
    /// When the first picture of the VOBU it starts in is shown (90 kHz).
    vobu: u64,
    unit: DecodedSpu,
}

/// The subpicture units of the title made of `project`, in order.
fn sent(project: &Project, dir: &TempDir) -> Vec<Sent> {
    let out = dir.join("disc");
    let _ = disccraft_dvd::build_video_ts_with(project, &out, &dir.join("cache"), &mut |_, _| {})
        .unwrap();
    let vob = std::fs::read(out.join("VIDEO_TS").join("VTS_01_1.VOB")).unwrap();
    let mut vobu = 0;
    let mut found: Vec<(u8, u64, u64, Vec<u8>)> = Vec::new();
    for sector in vob.as_chunks::<2048>().0 {
        if sector[14..18] == [0, 0, 1, 0xBB] {
            // The PCI's VOBU_S_PTM.
            vobu = u64::from(u32::from_be_bytes(sector[57..61].try_into().unwrap()));
        }
        if sector[14..18] != [0, 0, 1, 0xBD] {
            continue;
        }
        let end = 20 + usize::from(u16::from_be_bytes([sector[18], sector[19]]));
        let from = 23 + usize::from(sector[22]);
        let (stream, data) = (sector[from], &sector[from + 1..end]);
        if !(0x20..0x40).contains(&stream) {
            continue;
        }
        if sector[21] & 0x80 != 0 {
            let [a, b, c, d, e] = [23, 24, 25, 26, 27].map(|at| u64::from(sector[at]));
            let pts = ((a >> 1) & 7) << 30 | b << 22 | (c >> 1) << 15 | d << 7 | e >> 1;
            found.push((stream, pts, vobu, data.to_vec()));
        } else if let Some(unit) = found.iter_mut().rev().find(|unit| unit.0 == stream) {
            unit.3.extend(data);
        }
    }
    let unit = |(stream, pts, vobu, data): (u8, u64, u64, Vec<u8>)| {
        let size = usize::from(u16::from_be_bytes([data[0], data[1]]));
        Sent {
            stream,
            pts,
            vobu,
            unit: decode_spu(&data[..size]).unwrap(),
        }
    };
    found.into_iter().map(unit).collect()
}

/// The first subtitle is up from 1 s to 5.5 s, over the chapters at 2 s and 4 s; the second track's from 5 s to 7 s, over the
/// one at 6 s. (Each was sent once, before the chapter: nothing showed after a jump to it.)
#[test]
fn a_subtitle_over_a_chapter_is_there_for_it() {
    let dir = TempDir::new("dvd-chapter-subtitles").unwrap();
    let project = project(
        &dir,
        "1\n00:00:01,000 --> 00:00:05,500\nOver two chapters\n",
        "1\n00:00:05,000 --> 00:00:07,000\nOver one\n\n2\n00:00:07,200 --> 00:00:07,800\nOver none\n",
    );
    let sent = sent(&project, &dir);
    let origin = sent[0].pts - 90_000;
    let mut last = 0;
    for (stream, wanted) in [
        (0x20, vec![(1.0, 2.002), (2.002, 4.004), (4.004, 5.5)]),
        (0x21, vec![(5.0, 6.006), (6.006, 7.0), (7.2, 7.8)]),
    ] {
        let units: Vec<&Sent> = sent.iter().filter(|sent| sent.stream == stream).collect();
        let times: Vec<(f64, f64)> = units
            .iter()
            .map(|sent| {
                let stop = u64::from(sent.unit.params.stop_delay.unwrap()) * 1024;
                let seconds = |pts: u64| (pts - origin) as f64 / 90_000.0;
                (seconds(sent.pts), seconds(sent.pts + stop))
            })
            .collect();
        assert_eq!(times.len(), wanted.len(), "{stream:#x}: {times:?}");
        for ((start, stop), (from, to)) in times.iter().zip(&wanted) {
            let near = (start - from).abs() < 0.001 && (stop - to).abs() < 0.0125;
            assert!(near, "{stream:#x}: {times:?}");
        }
        // One sent again is in the VOBU that a player going to the chapter reads first, with the same picture.
        for (number, unit) in units.iter().enumerate().skip(1) {
            if wanted[number].0 == wanted[number - 1].1 {
                assert_eq!(unit.pts, unit.vobu, "{stream:#x}: {times:?}");
                assert_eq!(unit.unit.bitmap, units[number - 1].unit.bitmap);
                last += 1;
            }
        }
    }
    assert_eq!(last, 3);
}
