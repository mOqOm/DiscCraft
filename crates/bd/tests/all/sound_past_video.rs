//! M6.1344: a Blu-ray title whose sound goes on past its video lasts to the end of the sound, in frames as Encore
//! counts them (M6.1661: the last one once three quarters of it are in; whole frames before), black after the video
//! (Encore CS6's DVD, docs/encore-behavior.md 9.84, 9.152): an HD title gets the black in its own format, an SD one a
//! DVD's. M6.1348: and to 12 frames after a chapter left past the sound (9.92). M6.1354: and to the end of subtitles
//! that are a disc's own pictures (a `.sup`, a VobSub).

#![allow(clippy::unwrap_used, clippy::indexing_slicing, clippy::panic)]

use disccraft_mpeg2venc::Frame420;
use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
use disccraft_project::{AudioTrack, DiscKind, Link, Project, SubtitleTrack};
use disccraft_test_support::TempDir;
use std::path::Path;

/// `samples` of stereo silence at 48 kHz.
pub(crate) fn silent_wav(path: &Path, samples: u32) {
    let data = samples * 4;
    let mut out = b"RIFF".to_vec();
    out.extend((36 + data).to_le_bytes());
    out.extend(b"WAVEfmt ");
    out.extend(16_u32.to_le_bytes());
    out.extend([1, 0, 2, 0]);
    out.extend(48_000_u32.to_le_bytes());
    out.extend(192_000_u32.to_le_bytes());
    out.extend([4, 0, 16, 0]);
    out.extend(b"data");
    out.extend(data.to_le_bytes());
    out.resize(out.len() + data as usize, 0);
    std::fs::write(path, out).unwrap();
}

/// `frames` grey pictures of NTSC as MPEG-2.
pub(crate) fn grey_video(path: &Path, frames: u32) {
    let mut encoder = Encoder::new(EncoderConfig {
        standard: disccraft_mpeg2venc::Standard::Ntsc,
        gop_size: 15,
        bitrate: 2_000_000,
        max_bitrate: 8_000_000,
        wide: true,
        format: Format::Sd,
        pulldown: false,
    })
    .unwrap();
    let luma = 720 * 480;
    let grey = Frame420 {
        width: 720,
        height: 480,
        y: vec![128; luma],
        cb: vec![128; luma / 4],
        cr: vec![128; luma / 4],
    };
    let mut stream = Vec::new();
    for frame in 0..frames {
        stream.extend(encoder.encode_frame_gop(&grey, frame % 15 == 0).unwrap());
    }
    std::fs::write(path, stream).unwrap();
}

/// 30 frames of video and 3 s of sound with a chapter at frame 60, after the video: an HD and an SD Blu-ray's title is
/// 90 frames long (3 s, 89.91 frames of 29.97, as Encore counts them: M6.1661; 89, its whole frames, before), two
/// chapters.
#[test]
fn sound_past_the_video_plays_over_black_on_a_blu_ray() {
    for hd in [true, false] {
        let dir = TempDir::new("bd-sound-past-video").unwrap();
        let video = dir.join("film.m2v");
        grey_video(&video, 30);
        let sound = dir.join("sound.wav");
        silent_wav(&sound, 3 * 48_000);
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        if hd {
            let _ = project.settings.take_blu_ray_defaults();
        }
        assert_eq!(project.settings.bd_video.hd().is_some(), hd);
        let video = project.add_asset(&video).unwrap();
        let timeline = project.add_timeline(video, None).unwrap();
        let sound = project.add_asset(&sound).unwrap();
        project
            .timeline_mut(timeline)
            .unwrap()
            .audio
            .push(AudioTrack::of(sound));
        let rate = project.settings.frame_rate();
        let _ = project
            .add_chapter(timeline, rate.tick_of(60), None)
            .unwrap();
        project.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        let found = project.timeline(timeline).unwrap();
        assert_eq!(
            disccraft_dvd::black_after_video(&project, found),
            Some((30, 90)),
            "hd {hd}"
        );
        assert_eq!(disccraft_dvd::build_stops(&project), [], "hd {hd}");
        let out = dir.join("disc");
        disccraft_bd::build_bdmv_with(&project, &out, &dir.join("cache"), &mut |_, _| {})
            .unwrap_or_else(|error| panic!("hd {hd}: {error}"));
        let list = disccraft_bdmv::mpls::read_mpls(
            &std::fs::read(out.join("BDMV/PLAYLIST/00001.mpls")).unwrap(),
        )
        .unwrap();
        let item = &list.items[0];
        let seconds = f64::from(item.out_time - item.in_time) / 45_000.0;
        let frame = 1001.0 / 30_000.0;
        assert!(
            (seconds - 90.0 * frame).abs() <= frame,
            "hd {hd}: {seconds} s"
        );
        assert_eq!(list.marks.len(), 2, "hd {hd}: {:?}", list.marks);
        assert_eq!(project.timeline(timeline).unwrap().videos(), [video]);
        // M6.1348: a chapter an edit left past the end of the sound (frame 100) makes the title go on in black to 12
        // frames after it, with its mark there (Encore CS6's DVD, docs/encore-behavior.md 9.92; its Blu-ray left the mark
        // out).
        let _ = project
            .add_chapter(timeline, rate.tick_of(100), None)
            .unwrap();
        let found = project.timeline(timeline).unwrap();
        assert_eq!(
            disccraft_dvd::black_after_video(&project, found),
            Some((30, 112)),
            "hd {hd}"
        );
        assert_eq!(disccraft_dvd::build_stops(&project), [], "hd {hd}");
        let out = dir.join("disc 2");
        disccraft_bd::build_bdmv_with(&project, &out, &dir.join("cache"), &mut |_, _| {})
            .unwrap_or_else(|error| panic!("hd {hd}: {error}"));
        let list = disccraft_bdmv::mpls::read_mpls(
            &std::fs::read(out.join("BDMV/PLAYLIST/00001.mpls")).unwrap(),
        )
        .unwrap();
        let length: u32 = list
            .items
            .iter()
            .map(|item| item.out_time - item.in_time)
            .sum();
        let seconds = f64::from(length) / 45_000.0;
        assert!(
            (seconds - 112.0 * frame).abs() <= frame,
            "hd {hd}: {seconds} s"
        );
        assert_eq!(list.marks.len(), 3, "hd {hd}: {:?}", list.marks);
        let last = list.marks.last().unwrap();
        let item = &list.items[usize::from(last.play_item)];
        let before: u32 = list.items[..usize::from(last.play_item)]
            .iter()
            .map(|item| item.out_time - item.in_time)
            .sum();
        let at = f64::from(before + (last.time - item.in_time)) / 45_000.0;
        assert!(
            (at - 100.0 * frame).abs() <= frame,
            "hd {hd}: mark at {at} s"
        );
    }
}

/// The time stamp (90 kHz) of each PES packet that starts in the transport stream `m2ts` (of 192-byte packets), and its
/// PID.
fn pes_starts(m2ts: &[u8]) -> Vec<(u16, u64)> {
    m2ts.as_chunks::<192>()
        .0
        .iter()
        .filter_map(|packet| {
            let ts = &packet[4..];
            if ts[0] != 0x47 || ts[1] & 0x40 == 0 || ts[3] & 0x10 == 0 {
                return None;
            }
            let pid = u16::from(ts[1] & 0x1F) << 8 | u16::from(ts[2]);
            let at = if ts[3] & 0x20 != 0 {
                5 + usize::from(ts[4])
            } else {
                4
            };
            let pes = ts.get(at..)?;
            if pes.get(..3)? != [0, 0, 1] || pes.get(7)? & 0x80 == 0 {
                return None;
            }
            let [a, b, c, d, e] = *pes.get(9..14)? else {
                return None;
            };
            let pts = (u64::from(a >> 1) & 7) << 30
                | u64::from(b) << 22
                | u64::from(c >> 1) << 15
                | u64::from(d) << 7
                | u64::from(e >> 1);
            Some((pid, pts))
        })
        .collect()
}

/// M6.1363: a title that a chapter with a wrong time, or a gap before its clip, would make twelve hours long (nearly all of
/// it black) is refused at once, with the timeline's name, in HD (it said that a gap must be shorter than three hours) and
/// in SD.
#[test]
fn a_title_twelve_hours_long_is_refused_by_its_name() {
    for (hd, gap) in [(true, false), (false, false), (true, true), (false, true)] {
        let dir = TempDir::new("bd-twelve-hours").unwrap();
        let video = dir.join("film.m2v");
        grey_video(&video, 30);
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        project.settings.capacity = disccraft_project::Capacity::Bd50;
        if hd {
            let _ = project.settings.take_blu_ray_defaults();
        }
        let video = project.add_asset(&video).unwrap();
        let id = project
            .add_timeline(video, Some("Talk".to_owned()))
            .unwrap();
        project.settings.first_play = Link::Timeline { id, chapter: 0 };
        let frames = 12 * 60 * 60 * 30;
        let late = project.settings.frame_rate().tick_of(frames);
        let timeline = project.timeline_mut(id).unwrap();
        if gap {
            timeline.video_gaps = vec![u32::try_from(frames).unwrap()];
        } else {
            timeline.chapters.push(disccraft_project::Chapter {
                time: late,
                ..Default::default()
            });
        }
        let started = std::time::Instant::now();
        let built = disccraft_bd::build_bdmv_with(
            &project,
            &dir.join("disc"),
            &dir.join("cache"),
            &mut |_, _| {},
        );
        let said = built
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();
        assert!(
            said.contains("\"Talk\"") && said.contains("would last 12 hours"),
            "hd {hd}, gap {gap}: {said}"
        );
        assert!(
            started.elapsed() < disccraft_test_support::LONGEST_WAIT,
            "hd {hd}, gap {gap}"
        );
    }
}

/// M6.1368: 45 seconds of black between two clips of an HD title, in H.264 (frames and fields) and in MPEG-2, are made of the
/// same groups of pictures again and again: a player's decoder finds every picture in its buffer in time, with the chapter in
/// the black where it is set. (A quarter of an hour, and 720p at 59.94, pass as well.)
#[test]
fn long_black_on_an_hd_blu_ray_is_what_a_player_takes() {
    use disccraft_project::{BdCodec, BdVideo, Chapter};
    let formats = [
        (BdVideo::Hd1080p23, BdCodec::H264),
        (BdVideo::Hd1080i59, BdCodec::H264),
        (BdVideo::Hd1080p23, BdCodec::Mpeg2),
    ];
    for (format, codec) in formats {
        let dir = TempDir::new("bd-long-black").unwrap();
        let video = dir.join("film.m2v");
        grey_video(&video, 30);
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        let _ = project.settings.take_blu_ray_defaults();
        project.settings.bd_video = format;
        project.settings.bd_codec = codec;
        let video = project.add_asset(&video).unwrap();
        let id = project.add_timeline(video, None).unwrap();
        project.settings.first_play = Link::Timeline { id, chapter: 0 };
        let rate = project.settings.frame_rate();
        let timeline = project.timeline_mut(id).unwrap();
        timeline.more_video = vec![video];
        timeline.video_gaps = vec![0, 45 * 30];
        timeline.chapters.push(Chapter {
            time: rate.tick_of(1_000),
            ..Default::default()
        });
        let out = dir.join("disc");
        disccraft_bd::build_bdmv_with(&project, &out, &dir.join("cache"), &mut |_, _| {})
            .unwrap_or_else(|error| panic!("{format:?} {codec:?}: {error}"));
        let report = disccraft_vm::verify_streams(&out);
        let problems: Vec<String> = report
            .problems
            .iter()
            .map(|problem| format!("{} {}", problem.object, problem.message))
            .collect();
        assert_eq!(problems, [""; 0], "{format:?} {codec:?}");
        let list = disccraft_bdmv::mpls::read_mpls(
            &std::fs::read(out.join("BDMV/PLAYLIST/00001.mpls")).unwrap(),
        )
        .unwrap();
        let length: u32 = list
            .items
            .iter()
            .map(|item| item.out_time - item.in_time)
            .sum();
        let frame = 1001.0 / 30_000.0;
        let seconds = f64::from(length) / 45_000.0;
        assert!(
            (seconds - 1_410.0 * frame).abs() < 0.1,
            "{format:?} {codec:?}: {seconds} s"
        );
        assert_eq!(list.marks.len(), 2, "{format:?} {codec:?}");
    }
}

/// M6.1354: subtitles that are a disc's own pictures past the video and the sound make an HD and an SD Blu-ray's title go
/// on in black to their end, as those of text do (M6.1348; Encore's Blu-ray was not measured: as its DVD): 30 frames of
/// video, 2 s of sound, a `.sup`'s picture from 1.5 s to 3.5 s (104.9 frames). The title is 105 frames long, and the
/// track's display sets are in it up to the one that takes the picture off. (A VobSub's times are read as on a DVD:
/// `disccraft_dvd`'s tests.)
#[test]
fn picture_subtitles_past_the_video_make_a_blu_ray_title_go_on() {
    for hd in [true, false] {
        let dir = TempDir::new("bd-picture-subtitles-past-video").unwrap();
        let video = dir.join("film.m2v");
        grey_video(&video, 30);
        let sound = dir.join("sound.wav");
        silent_wav(&sound, 2 * 48_000);
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        if hd {
            let _ = project.settings.take_blu_ray_defaults();
        }
        let video = project.add_asset(&video).unwrap();
        let timeline = project.add_timeline(video, None).unwrap();
        let sound = project.add_asset(&sound).unwrap();
        project
            .timeline_mut(timeline)
            .unwrap()
            .audio
            .push(AudioTrack::of(sound));
        project.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        let (width, height) = if hd { (1920, 1080) } else { (720, 480) };
        let entry = |id, rgba| disccraft_pgs::rgba_to_entry(id, rgba, height);
        let picture = disccraft_pgs::Subtitle {
            forced: false,
            start: 135_000,
            end: 315_000,
            x: 300,
            y: 400,
            width: 40,
            height: 10,
            pixels: vec![1; 400],
            palette: vec![entry(0, [0; 4]), entry(1, [255, 255, 255, 255])],
        };
        let sup = dir.join("late.sup");
        let segments = disccraft_pgs::encode_subtitles(&[picture], width, height).unwrap();
        std::fs::write(&sup, disccraft_pgs::to_sup(&segments)).unwrap();
        let asset = project.add_asset(&sup).unwrap();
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
        let found = project.timeline(timeline).unwrap();
        assert_eq!(
            disccraft_dvd::black_after_video(&project, found),
            Some((30, 105)),
            "hd {hd}"
        );
        assert_eq!(disccraft_dvd::build_stops(&project), [], "hd {hd}");
        let out = dir.join("disc");
        disccraft_bd::build_bdmv_with(&project, &out, &dir.join("cache"), &mut |_, _| {})
            .unwrap_or_else(|error| panic!("hd {hd}: {error}"));
        let list = disccraft_bdmv::mpls::read_mpls(
            &std::fs::read(out.join("BDMV/PLAYLIST/00001.mpls")).unwrap(),
        )
        .unwrap();
        let length: u32 = list
            .items
            .iter()
            .map(|item| item.out_time - item.in_time)
            .sum();
        let frame = 1001.0 / 30_000.0;
        let seconds = f64::from(length) / 45_000.0;
        assert!(
            (seconds - 105.0 * frame).abs() <= frame,
            "hd {hd}: {seconds} s"
        );
        let mut starts = Vec::new();
        for file in std::fs::read_dir(out.join("BDMV/STREAM")).unwrap() {
            starts.extend(pes_starts(&std::fs::read(file.unwrap().path()).unwrap()));
        }
        let first = starts
            .iter()
            .filter(|(pid, _)| *pid == 0x1011)
            .map(|(_, pts)| *pts)
            .min()
            .unwrap();
        let last = starts
            .iter()
            .filter(|(pid, _)| *pid == 0x1200)
            .map(|(_, pts)| *pts)
            .max()
            .unwrap_or_else(|| panic!("hd {hd}: no subtitles"));
        assert!(
            last.saturating_sub(first) >= 310_000,
            "hd {hd}: the subtitles end at {}",
            last.saturating_sub(first)
        );
    }
}

/// M6.1368: two chapters in one frame of the disc are two marks, a frame apart (the build refused them: "chapter playlist
/// entry is empty").
#[test]
fn two_chapters_in_one_frame_are_a_frame_apart_on_a_blu_ray() {
    for hd in [true, false] {
        let dir = TempDir::new("bd-chapters-in-a-frame").unwrap();
        let video = dir.join("film.m2v");
        grey_video(&video, 60);
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        if hd {
            let _ = project.settings.take_blu_ray_defaults();
        }
        let video = project.add_asset(&video).unwrap();
        let timeline = project.add_timeline(video, None).unwrap();
        let rate = project.settings.frame_rate();
        let at = |frame: i64| rate.tick_of(frame);
        // The third a thousandth of a frame after the second.
        let third = disccraft_project::Tick(at(30).0 + at(1).0 / 1_000);
        project.timeline_mut(timeline).unwrap().chapters = [at(0), at(30), third]
            .map(|time| disccraft_project::Chapter {
                time,
                ..Default::default()
            })
            .to_vec();
        assert_eq!(disccraft_dvd::build_stops(&project), [], "hd {hd}");
        let out = dir.join("disc");
        disccraft_bd::build_bdmv_with(&project, &out, &dir.join("cache"), &mut |_, _| {})
            .unwrap_or_else(|error| panic!("hd {hd}: {error}"));
        let list = std::fs::read(out.join("BDMV/PLAYLIST/00001.mpls")).unwrap();
        let list = disccraft_bdmv::mpls::read_mpls(&list).unwrap();
        let first = list.items[0].in_time;
        let marks = list.marks.iter();
        let marks: Vec<f64> = marks
            .map(|mark| f64::from(mark.time - first) / 45_000.0 * 30_000.0 / 1_001.0)
            .collect();
        assert_eq!(marks.len(), 3, "hd {hd}: {marks:?}");
        for (mark, wanted) in marks.iter().zip([0.0, 30.0, 31.0]) {
            assert!((mark - wanted).abs() < 0.6, "hd {hd}: {marks:?}");
        }
    }
}

/// M6.1430: and a slideshow of 2 slides of 1 s with 5 s of sound, on an HD and an SD Blu-ray: 149 frames, two chapters.
/// (Encore's Blu-ray stops with the last slide, 9.105: the sound's end is lost there. Its DVD goes on, as this does.)
#[test]
fn a_slideshow_plays_its_sound_to_the_end_on_a_blu_ray() {
    for hd in [true, false] {
        let dir = TempDir::new("bd-show-black").unwrap();
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        if hd {
            let _ = project.settings.take_blu_ray_defaults();
        }
        let show = project.add_slideshow(None).unwrap();
        for level in [90_u8, 200] {
            let path = dir.join(format!("{level}.png"));
            let mut encoder = png::Encoder::new(std::fs::File::create(&path).unwrap(), 64, 48);
            encoder.set_color(png::ColorType::Grayscale);
            let mut writer = encoder.write_header().unwrap();
            writer.write_image_data(&[level; 64 * 48]).unwrap();
            drop(writer);
            let slide = project.add_asset(&path).unwrap();
            project
                .add_slide(show, slide, disccraft_project::Tick(254_016_000_000))
                .unwrap();
        }
        let sound = dir.join("sound.wav");
        silent_wav(&sound, 5 * 48_000);
        let sound = project.add_asset(&sound).unwrap();
        project.add_slideshow_audio(show, sound).unwrap();
        project.settings.first_play = Link::Slideshow { id: show };
        assert_eq!(disccraft_dvd::build_stops(&project), [], "hd {hd}");
        let out = dir.join("disc");
        disccraft_bd::build_bdmv_with(&project, &out, &dir.join("cache"), &mut |_, _| {})
            .unwrap_or_else(|error| panic!("hd {hd}: {error}"));
        let list = disccraft_bdmv::mpls::read_mpls(
            &std::fs::read(out.join("BDMV/PLAYLIST/00001.mpls")).unwrap(),
        )
        .unwrap();
        let seconds: f64 = list
            .items
            .iter()
            .map(|item| f64::from(item.out_time - item.in_time) / 45_000.0)
            .sum();
        let frame = 1001.0 / 30_000.0;
        assert!(
            (seconds - 149.0 * frame).abs() <= frame,
            "hd {hd}: {seconds} s"
        );
        assert_eq!(list.marks.len(), 2, "hd {hd}: {:?}", list.marks);
    }
}

/// M6.1605: the black a timeline keeps after its last clip (its file put in the place of a longer one) is in an HD and an
/// SD Blu-ray's title: 30 frames of video and 30 kept make a title of 60 frames, a chapter in the black its mark.
#[test]
fn the_black_kept_after_the_last_clip_is_in_a_blu_ray_title() {
    for hd in [true, false] {
        let dir = TempDir::new("bd-kept-black").unwrap();
        let video = dir.join("film.m2v");
        grey_video(&video, 30);
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        if hd {
            let _ = project.settings.take_blu_ray_defaults();
        }
        let video = project.add_asset(&video).unwrap();
        let timeline = project.add_timeline(video, None).unwrap();
        project.timeline_mut(timeline).unwrap().end_gap = 30;
        let rate = project.settings.frame_rate();
        let _ = project
            .add_chapter(timeline, rate.tick_of(45), None)
            .unwrap();
        project.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        let found = project.timeline(timeline).unwrap();
        assert_eq!(
            disccraft_dvd::black_after_video(&project, found),
            Some((30, 60)),
            "hd {hd}"
        );
        assert_eq!(disccraft_dvd::build_stops(&project), [], "hd {hd}");
        let out = dir.join("disc");
        disccraft_bd::build_bdmv_with(&project, &out, &dir.join("cache"), &mut |_, _| {})
            .unwrap_or_else(|error| panic!("hd {hd}: {error}"));
        let list = disccraft_bdmv::mpls::read_mpls(
            &std::fs::read(out.join("BDMV/PLAYLIST/00001.mpls")).unwrap(),
        )
        .unwrap();
        let length: u32 = list
            .items
            .iter()
            .map(|item| item.out_time - item.in_time)
            .sum();
        let seconds = f64::from(length) / 45_000.0;
        let frame = 1001.0 / 30_000.0;
        assert!(
            (seconds - 60.0 * frame).abs() <= frame,
            "hd {hd}: {seconds} s"
        );
        assert_eq!(list.marks.len(), 2, "hd {hd}: {:?}", list.marks);
    }
}

/// M6.1613: the black a timeline of sound alone keeps (`endGap`: its sound put in the place of a longer one, M6.1605) is in
/// an HD and an SD Blu-ray's title once: 3 seconds of sound and 120 frames kept make a title of 120 frames. Before, the
/// black video made for the sound was as long as that, and the title went on 120 frames more.
#[test]
fn the_black_a_timeline_of_sound_alone_keeps_is_in_a_blu_ray_title_once() {
    for hd in [true, false] {
        let dir = TempDir::new("bd-sound-only-kept").unwrap();
        let sound = dir.join("song.wav");
        silent_wav(&sound, 3 * 48_000);
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        if hd {
            let _ = project.settings.take_blu_ray_defaults();
        }
        let timeline = project.add_empty_timeline(Some("song".to_owned())).unwrap();
        let sound = project.add_asset(&sound).unwrap();
        let found = project.timeline_mut(timeline).unwrap();
        found.audio.push(AudioTrack::of(sound));
        found.end_gap = 120;
        project.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        let out = dir.join("disc");
        disccraft_bd::build_bdmv_with(&project, &out, &dir.join("cache"), &mut |_, _| {})
            .unwrap_or_else(|error| panic!("hd {hd}: {error}"));
        let list = disccraft_bdmv::mpls::read_mpls(
            &std::fs::read(out.join("BDMV/PLAYLIST/00001.mpls")).unwrap(),
        )
        .unwrap();
        let length: u32 = list
            .items
            .iter()
            .map(|item| item.out_time - item.in_time)
            .sum();
        let frames = f64::from(length) / 45_000.0 * 30_000.0 / 1_001.0;
        assert!((frames - 120.0).abs() <= 1.0, "hd {hd}: {frames} frames");
        let report = disccraft_vm::verify_streams(&out);
        let problems: Vec<String> = report
            .problems
            .iter()
            .map(|problem| format!("{} {}", problem.object, problem.message))
            .collect();
        assert_eq!(problems, [""; 0], "hd {hd}");
        // (A decoder reads its pictures and its sound to the end without an error.)
        if let Some(ffmpeg) = disccraft_test_support::ffmpeg() {
            let clip = out.join("BDMV/STREAM/00001.m2ts");
            let decoded = std::process::Command::new(&ffmpeg)
                .args(["-v", "error", "-err_detect", "explode", "-i"])
                .arg(&clip)
                .args(["-f", "null", "-"])
                .output()
                .unwrap();
            assert!(decoded.stderr.is_empty(), "hd {hd}: {decoded:?}");
        }
    }
}

/// M6.1614: the black of a timeline of sound alone on an HD Blu-ray is made as a gap's black is
/// ([`long_black_on_an_hd_blu_ray_is_what_a_player_takes`]), in H.264 and in MPEG-2, with a group of pictures at its
/// chapter, and with Keep Source Video on it is built too. It was the DVD's black video converted picture by picture
/// (the build's progress named it as a clip, "HD: ….black": five minutes of sound took half a minute, a quarter of an
/// hour of the processor's time and 2.4 GB), and Keep Source Video stopped the build at a "clip 1" the timeline does
/// not have ("plays at 29.970 frames a second, not at its title's 23.976", "cannot go on the disc as it is"). 3 s of
/// sound and a chapter at frame 45: a title of 90 frames of 29.97 (M6.1661: 89 before), two marks.
#[test]
fn the_black_of_a_timeline_of_sound_alone_is_made_as_a_gaps_on_an_hd_blu_ray() {
    use disccraft_project::{BdCodec, BdVideo};
    let formats = [
        (BdVideo::Hd1080p23, BdCodec::H264, false),
        (BdVideo::Hd1080p23, BdCodec::H264, true),
        (BdVideo::Hd1080i59, BdCodec::Mpeg2, true),
    ];
    for (format, codec, keep) in formats {
        let dir = TempDir::new("bd-sound-only-hd-black").unwrap();
        let sound = dir.join("song.wav");
        silent_wav(&sound, 3 * 48_000);
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        let _ = project.settings.take_blu_ray_defaults();
        project.settings.bd_video = format;
        project.settings.bd_codec = codec;
        project.settings.bd_source_video_only = keep;
        let timeline = project.add_empty_timeline(Some("song".to_owned())).unwrap();
        let sound = project.add_asset(&sound).unwrap();
        project
            .timeline_mut(timeline)
            .unwrap()
            .audio
            .push(AudioTrack::of(sound));
        let rate = project.settings.frame_rate();
        let _ = project
            .add_chapter(timeline, rate.tick_of(45), None)
            .unwrap();
        project.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        let case = format!("{format:?} {codec:?}, keep {keep}");
        assert_eq!(disccraft_dvd::build_stops(&project), [], "{case}");
        let out = dir.join("disc");
        let mut labels = Vec::new();
        disccraft_bd::build_bdmv_with(&project, &out, &dir.join("cache"), &mut |label, _| {
            labels.push(label.to_owned());
        })
        .unwrap_or_else(|error| panic!("{case}: {error}"));
        let converted: Vec<String> = labels
            .into_iter()
            .filter(|label| label.contains(".black"))
            .collect();
        assert_eq!(converted, [""; 0], "{case}");
        let list = disccraft_bdmv::mpls::read_mpls(
            &std::fs::read(out.join("BDMV/PLAYLIST/00001.mpls")).unwrap(),
        )
        .unwrap();
        let length: u32 = list
            .items
            .iter()
            .map(|item| item.out_time - item.in_time)
            .sum();
        let frames = f64::from(length) / 45_000.0 * 30_000.0 / 1_001.0;
        assert!((frames - 90.0).abs() <= 1.0, "{case}: {frames} frames");
        assert_eq!(list.marks.len(), 2, "{case}: {:?}", list.marks);
        let report = disccraft_vm::verify_streams(&out);
        let problems: Vec<String> = report
            .problems
            .iter()
            .map(|problem| format!("{} {}", problem.object, problem.message))
            .collect();
        assert_eq!(problems, [""; 0], "{case}");
        // (A decoder reads its pictures and its sound to the end without an error.)
        if let Some(ffmpeg) = disccraft_test_support::ffmpeg() {
            let clip = out.join("BDMV/STREAM/00001.m2ts");
            let decoded = std::process::Command::new(&ffmpeg)
                .args(["-v", "error", "-err_detect", "explode", "-i"])
                .arg(&clip)
                .args(["-f", "null", "-"])
                .output()
                .unwrap();
            assert!(decoded.stderr.is_empty(), "{case}: {decoded:?}");
        }
    }
}

/// How many HD encodes (of a clip, of black) a build left in `cache`.
fn hd_files(cache: &Path) -> usize {
    std::fs::read_dir(cache)
        .map(|files| {
            files
                .filter_map(Result::ok)
                .filter(|file| {
                    let name = file.file_name().to_string_lossy().into_owned();
                    name.starts_with("hd-") && name.ends_with(".h264")
                })
                .count()
        })
        .unwrap_or(0)
}

/// M6.1620: black with a chapter in it on an HD Blu-ray (a gap between two clips, the black after the video, a timeline of
/// sound alone) is made once, in its two pieces: it was made whole first, and then again in pieces at the chapter (b09 of
/// scripts/release-compare: 672 pictures, then 432 and 240). The chapter makes one encode more than the same title without
/// it, and the title is as long, with its chapter, and plays to its end. 30 frames of video, then three seconds of black
/// (a gap before 30 frames more, or to the end of four seconds of sound) with the chapter at frame 70; three seconds of
/// sound alone with the chapter at frame 40. (Not in the middle: two pieces of one length are one encode.)
#[test]
fn black_with_a_chapter_in_it_is_made_once_on_an_hd_blu_ray() {
    use disccraft_project::{BdCodec, BdVideo, Chapter};
    let formats = [
        (BdVideo::Hd1080p23, BdCodec::H264),
        (BdVideo::Hd1080i59, BdCodec::H264),
        (BdVideo::Hd1080i59, BdCodec::Mpeg2),
    ];
    for (format, codec) in formats {
        for black in ["gap", "after", "sound alone"] {
            let case = format!("{format:?} {codec:?}, {black}");
            let mut made = Vec::new();
            for chapter in [false, true] {
                let dir = TempDir::new("bd-black-on-chapters").unwrap();
                let mut project = Project::default();
                project.settings.kind = DiscKind::BluRay;
                let _ = project.settings.take_blu_ray_defaults();
                project.settings.bd_video = format;
                project.settings.bd_codec = codec;
                let rate = project.settings.frame_rate();
                let (id, length, at) = if black == "sound alone" {
                    let sound = dir.join("song.wav");
                    silent_wav(&sound, 3 * 48_000);
                    let id = project.add_empty_timeline(Some("song".to_owned())).unwrap();
                    let sound = project.add_asset(&sound).unwrap();
                    project
                        .timeline_mut(id)
                        .unwrap()
                        .audio
                        .push(AudioTrack::of(sound));
                    (id, 90.0, 40)
                } else {
                    let video = dir.join("film.m2v");
                    grey_video(&video, 30);
                    let video = project.add_asset(&video).unwrap();
                    let id = project.add_timeline(video, None).unwrap();
                    if black == "gap" {
                        let timeline = project.timeline_mut(id).unwrap();
                        timeline.more_video = vec![video];
                        timeline.video_gaps = vec![0, 90];
                        (id, 150.0, 70)
                    } else {
                        let sound = dir.join("sound.wav");
                        silent_wav(&sound, 4 * 48_000);
                        let sound = project.add_asset(&sound).unwrap();
                        project
                            .timeline_mut(id)
                            .unwrap()
                            .audio
                            .push(AudioTrack::of(sound));
                        (id, 119.0, 70)
                    }
                };
                if chapter {
                    project.timeline_mut(id).unwrap().chapters.push(Chapter {
                        time: rate.tick_of(at),
                        ..Default::default()
                    });
                }
                project.settings.first_play = Link::Timeline { id, chapter: 0 };
                let out = dir.join("disc");
                let cache = dir.join("cache");
                disccraft_bd::build_bdmv_with(&project, &out, &cache, &mut |_, _| {})
                    .unwrap_or_else(|error| panic!("{case}, chapter {chapter}: {error}"));
                made.push(hd_files(&cache));
                let list = disccraft_bdmv::mpls::read_mpls(
                    &std::fs::read(out.join("BDMV/PLAYLIST/00001.mpls")).unwrap(),
                )
                .unwrap();
                let ticks: u32 = list
                    .items
                    .iter()
                    .map(|item| item.out_time - item.in_time)
                    .sum();
                let frames = f64::from(ticks) / 45_000.0 * 30_000.0 / 1_001.0;
                assert!(
                    (frames - length).abs() <= 1.0,
                    "{case}, chapter {chapter}: {frames} frames"
                );
                assert_eq!(
                    list.marks.len(),
                    1 + usize::from(chapter),
                    "{case}, chapter {chapter}: {:?}",
                    list.marks
                );
                let report = disccraft_vm::verify_streams(&out);
                let problems: Vec<String> = report
                    .problems
                    .iter()
                    .map(|problem| format!("{} {}", problem.object, problem.message))
                    .collect();
                assert_eq!(problems, [""; 0], "{case}, chapter {chapter}");
                if let Some(ffmpeg) = disccraft_test_support::ffmpeg() {
                    let decoded = std::process::Command::new(&ffmpeg)
                        .args(["-v", "error", "-err_detect", "explode", "-i"])
                        .arg(out.join("BDMV/STREAM/00001.m2ts"))
                        .args(["-f", "null", "-"])
                        .output()
                        .unwrap();
                    assert!(
                        decoded.stderr.is_empty(),
                        "{case}, chapter {chapter}: {decoded:?}"
                    );
                }
            }
            // (The black in two pieces, and nothing else, more than without the chapter.)
            assert_eq!(made[1], made[0] + 1, "{case}: {made:?} encodes");
        }
    }
}

/// M6.1619: the black an audio clip keeps after its sound (`AudioClip::end_gap`: a shorter sound put in the place of
/// the one the title was as long as, docs/encore-behavior.md 9.146) is in an HD and an SD Blu-ray's title as the black
/// after the video is: 30 frames of video and a second of sound that keeps 60 frames of black make a title of 90 frames
/// (the second's 29.97 frames 30 as Encore counts them, M6.1661), and the same clip on a timeline of sound alone one as
/// long. The streams are as a player takes them, and ffmpeg reads the pictures and the sound without an error. (The
/// field is new: a build that does not read it makes titles of 30 frames and of the second of sound.)
#[test]
fn the_black_an_audio_clip_keeps_is_in_a_blu_ray_title() {
    for hd in [true, false] {
        let dir = TempDir::new("bd-sound-black").unwrap();
        let video = dir.join("film.m2v");
        grey_video(&video, 30);
        let sound = dir.join("sound.wav");
        silent_wav(&sound, 48_000);
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        if hd {
            let _ = project.settings.take_blu_ray_defaults();
        }
        let video = project.add_asset(&video).unwrap();
        let timeline = project.add_timeline(video, None).unwrap();
        let sound = project.add_asset(&sound).unwrap();
        let mut track = AudioTrack::of(sound);
        track.end_gap = 60;
        project
            .timeline_mut(timeline)
            .unwrap()
            .audio
            .push(track.clone());
        let alone = project.add_empty_timeline(Some("song".to_owned())).unwrap();
        project.timeline_mut(alone).unwrap().audio.push(track);
        project.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        let found = project.timeline(timeline).unwrap();
        assert_eq!(
            disccraft_dvd::black_after_video(&project, found),
            Some((30, 90)),
            "hd {hd}"
        );
        assert_eq!(disccraft_dvd::build_stops(&project), [], "hd {hd}");
        let out = dir.join("disc");
        disccraft_bd::build_bdmv_with(&project, &out, &dir.join("cache"), &mut |_, _| {})
            .unwrap_or_else(|error| panic!("hd {hd}: {error}"));
        for list in ["00001.mpls", "00002.mpls"] {
            let list = disccraft_bdmv::mpls::read_mpls(
                &std::fs::read(out.join("BDMV/PLAYLIST").join(list)).unwrap(),
            )
            .unwrap();
            let length: u32 = list
                .items
                .iter()
                .map(|item| item.out_time - item.in_time)
                .sum();
            let frames = f64::from(length) / 45_000.0 * 30_000.0 / 1_001.0;
            assert!((frames - 90.0).abs() <= 1.0, "hd {hd}: {frames} frames");
        }
        // (An SD one's MPEG-2 goes on as it is before the black: another sequence header there is the warning of every SD
        // Blu-ray where a clip that goes on as it is meets converted video, since alpha.30, M6.1614.)
        let report = disccraft_vm::verify_streams(&out);
        let problems: Vec<String> = report
            .problems
            .iter()
            .map(|problem| format!("{} {}", problem.object, problem.message))
            .filter(|problem| hd || !problem.contains("another sequence header than before it"))
            .collect();
        assert_eq!(problems, [""; 0], "hd {hd}");
        if let Some(ffmpeg) = disccraft_test_support::ffmpeg() {
            for clip in std::fs::read_dir(out.join("BDMV/STREAM")).unwrap() {
                let clip = clip.unwrap().path();
                let decoded = std::process::Command::new(&ffmpeg)
                    .args(["-v", "error", "-err_detect", "explode", "-i"])
                    .arg(&clip)
                    .args(["-f", "null", "-"])
                    .output()
                    .unwrap();
                assert!(decoded.stderr.is_empty(), "hd {hd}: {clip:?} {decoded:?}");
            }
        }
    }
}
