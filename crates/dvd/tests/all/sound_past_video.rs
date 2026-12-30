//! M6.1344: as in Encore CS6 (docs/encore-behavior.md 9.84), a timeline whose sound goes on past its video is a title
//! as long as its sound, in frames as Encore counts them (M6.1661, 9.152: the last one once three quarters of it are
//! in; whole frames before): black after the video, with a GOP at each chapter there. Sound less than three quarters of
//! a frame longer, such as the end of a Dolby Digital frame, adds none. M6.1348: after a clip that goes on the disc as
//! it is 352 or 704 wide, or as MPEG-1, the black is in its shape (ffmpeg makes those clips and checks the disc;
//! skipped without it). And the title goes on to the end of its subtitles, and to 12 frames after a chapter left past
//! the rest (9.80, 9.92). M6.1354: also of its subtitles that are a disc's own pictures (a VobSub, a `.sup`).

use disccraft_mpeg2venc::Frame420;
use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
use disccraft_project::{AudioTrack, Link, Project, SubtitleTrack, VideoStandard};
use disccraft_test_support::{TempDir, ffmpeg, ffprobe};
use std::path::Path;
use std::process::Command;

/// `samples` of stereo silence at 48 kHz.
fn silent_wav(path: &Path, samples: u32) {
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

/// `frames` grey pictures of `standard` as a DVD's MPEG-2 elementary stream, which goes on the disc as it is.
pub(crate) fn grey_video(path: &Path, frames: u32, standard: VideoStandard) {
    let (coded, height, gop_size) = match standard {
        VideoStandard::Ntsc => (disccraft_mpeg2venc::Standard::Ntsc, 480_u16, 15_u16),
        VideoStandard::Pal => (disccraft_mpeg2venc::Standard::Pal, 576, 12),
    };
    let mut encoder = Encoder::new(EncoderConfig {
        standard: coded,
        gop_size,
        bitrate: 2_000_000,
        max_bitrate: 8_000_000,
        wide: false,
        format: Format::Sd,
        pulldown: false,
    })
    .unwrap();
    let luma = usize::from(height) * 720;
    let grey = Frame420 {
        width: 720,
        height,
        y: vec![128; luma],
        cb: vec![128; luma / 4],
        cr: vec![128; luma / 4],
    };
    let mut stream = Vec::new();
    for frame in 0..frames {
        let starts = frame % u32::from(gop_size) == 0;
        stream.extend(encoder.encode_frame_gop(&grey, starts).unwrap());
    }
    std::fs::write(path, stream).unwrap();
}

/// A project of one timeline: `frames` of video and the WAV of `samples` on its first audio track.
fn project_of(dir: &Path, standard: VideoStandard, frames: u32, samples: u32) -> Project {
    let video = dir.join("film.m2v");
    grey_video(&video, frames, standard);
    let sound = dir.join(format!("sound-{samples}.wav"));
    silent_wav(&sound, samples);
    let mut project = Project::default();
    project.settings.standard = standard;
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
    project
}

/// Encore's case (6 s of video, 20 s of sound, a chapter at 10;00): a DVD title as long as the sound's whole frames, black
/// after the video with a GOP at the chapter, two chapters; the project keeps its one clip.
#[test]
fn sound_past_the_video_plays_over_black() {
    for (standard, frames, rate) in [
        (VideoStandard::Ntsc, 180_u32, 30_000.0_f64 / 1_001.0),
        (VideoStandard::Pal, 150, 25.0),
    ] {
        let dir = TempDir::new("dvd-sound-past-video").unwrap();
        let mut project = project_of(&dir, standard, frames, 20 * 48_000);
        let timeline = *project.timelines.keys().next().unwrap();
        let ticks = project.settings.frame_rate();
        let chapter = (10.0 * rate) as i64;
        let _ = project
            .add_chapter(timeline, ticks.tick_of(chapter), None)
            .unwrap();
        let sound = (20.0 * rate + 0.001).floor() as u32;
        let found = project.timeline(timeline).unwrap();
        assert_eq!(
            disccraft_dvd::black_after_video(&project, found),
            Some((frames, sound)),
            "{standard:?}"
        );
        assert_eq!(disccraft_dvd::build_stops(&project), [], "{standard:?}");

        let cache = dir.join("cache");
        let built = disccraft_dvd::with_black_after_video(&project, &cache).unwrap();
        let clips = built.timeline(timeline).unwrap().videos();
        assert_eq!(clips.len(), 2, "{standard:?}: the clip, then black");
        let black = std::fs::read(&built.assets[&clips[1]].path).unwrap();
        let pictures = |stream: &[u8]| {
            stream
                .windows(4)
                .filter(|code| *code == [0, 0, 1, 0])
                .count()
        };
        assert_eq!(pictures(&black), (sound - frames) as usize, "{standard:?}");
        let gops: Vec<usize> = black
            .windows(4)
            .enumerate()
            .filter(|(_, code)| *code == [0, 0, 1, 0xB8])
            .map(|(at, _)| pictures(&black[..at]))
            .collect();
        let inside = (chapter - i64::from(frames)) as usize;
        assert!(
            gops.contains(&inside),
            "{standard:?}: a GOP at the chapter: {gops:?}"
        );

        let out = dir.join("disc");
        let report =
            disccraft_dvd::build_video_ts_with(&project, &out, &cache, &mut |_, _| {}).unwrap();
        let title = &report.titles[0];
        let frame_90k = 90_000.0 / rate;
        let seconds = f64::from(title.duration_90k) / 90_000.0;
        assert!(
            (f64::from(title.duration_90k) - f64::from(sound) * frame_90k).abs() <= frame_90k,
            "{standard:?}: {seconds} s"
        );
        let disc = disccraft_vm::load_video_ts(&out.join("VIDEO_TS")).unwrap();
        assert_eq!(disc.titles[0].chapters, 2, "{standard:?}");
        assert_eq!(project.timeline(timeline).unwrap().videos().len(), 1);
        // The estimate counts the sound to its end too (20 s of the WAV's 192 000 bytes a second; it counted the video's 6).
        let estimate = disccraft_dvd::estimate(&project).unwrap();
        assert!(
            estimate.passthrough_bytes > 19 * 192_000,
            "{standard:?}: {}",
            estimate.passthrough_bytes
        );
    }
}

/// Sound less than three quarters of a frame longer than the video adds no black (as Encore CS6 counts the frames of a
/// sound: docs/encore-behavior.md 9.152): 20 ms or 24 ms past an NTSC frame's 33.4 ms; the end of a Dolby Digital frame
/// (32 ms) and 34 ms add a frame. (M6.1661: 32 ms added none, a frame's whole frames.)
#[test]
fn less_than_a_frame_more_sound_adds_no_black() {
    let dir = TempDir::new("dvd-sound-past-video-frame").unwrap();
    // 180 frames of NTSC: 6.006 s, 288 288 samples.
    for (more, black) in [
        (0_u32, false),
        (960, false),
        (1_152, false),
        (1_536, true),
        (1_632, true),
    ] {
        let project = project_of(&dir, VideoStandard::Ntsc, 180, 288_288 + more);
        let timeline = project.timelines.values().next().unwrap();
        assert_eq!(
            disccraft_dvd::black_after_video(&project, timeline),
            black.then_some((180, 181)),
            "{more} samples more"
        );
        let built = disccraft_dvd::with_black_after_video(&project, &dir.join("cache")).unwrap();
        assert_eq!(
            built.timelines.values().next().unwrap().videos().len(),
            if black { 2 } else { 1 },
            "{more} samples more"
        );
    }
}

/// M6.1348: 3 s of a clip that goes on the disc as it is (352 x 480 or 704 x 480 MPEG-2, 352 x 240 MPEG-1) and 6 s of
/// sound: black of the clip's size and coding after it, the DVD's title 6 s long, which a decoder reads without an
/// error, black at its end. (M6.1661: 180 frames, 179.82 as Encore CS6 counts the frames of a sound; it was 179.)
#[test]
fn black_after_a_clip_of_another_shape_is_of_its_shape() {
    let (Some(ffmpeg), Some(ffprobe)) = (ffmpeg(), ffprobe()) else {
        eprintln!("skipped: no ffmpeg");
        return;
    };
    for (size, codec, rate) in [
        ("352x480", "mpeg2video", "2500k"),
        ("704x480", "mpeg2video", "4000k"),
        ("352x240", "mpeg1video", "1150k"),
    ] {
        let dir = TempDir::new("dvd-black-like").unwrap();
        let clip = dir.join("clip.m2v");
        let picture = format!("testsrc2=s={size}:r=30000/1001:d=3");
        let made = Command::new(&ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i", &picture])
            .args([
                "-c:v", codec, "-b:v", rate, "-maxrate", rate, "-bufsize", "300k",
            ])
            .args(["-g", "15", "-bf", "2", "-aspect", "4:3", "-f", codec])
            .arg(&clip)
            .status()
            .unwrap();
        assert!(made.success(), "{size}");
        let sound = dir.join("sound.wav");
        silent_wav(&sound, 6 * 48_000);
        let mut project = Project::default();
        let video = project.add_asset(&clip).unwrap();
        assert!(disccraft_dvd::asset_goes_as_is(&project, video), "{size}");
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
        let found = project.timeline(timeline).unwrap();
        assert_eq!(
            disccraft_dvd::black_after_video(&project, found),
            Some((90, 180)),
            "{size}"
        );

        let cache = dir.join("cache");
        let built = disccraft_dvd::with_black_after_video(&project, &cache).unwrap();
        let clips = built.timeline(timeline).unwrap().videos();
        let black = std::fs::read(&built.assets[&clips[1]].path).unwrap();
        let shape = |stream: &[u8]| {
            let at = stream
                .windows(4)
                .position(|code| code == [0, 0, 1, 0xB3])
                .unwrap();
            let size = &stream[at + 4..at + 7];
            let width = (u16::from(size[0]) << 4) | u16::from(size[1] >> 4);
            let height = (u16::from(size[1] & 0x0F) << 8) | u16::from(size[2]);
            let mpeg2 = stream.windows(4).any(|code| code == [0, 0, 1, 0xB5]);
            (width, height, mpeg2)
        };
        assert_eq!(
            shape(&black),
            shape(&std::fs::read(&clip).unwrap()),
            "{size}"
        );

        let out = dir.join("disc");
        let report =
            disccraft_dvd::build_video_ts_with(&project, &out, &cache, &mut |_, _| {}).unwrap();
        let seconds = f64::from(report.titles[0].duration_90k) / 90_000.0;
        assert!(
            (seconds - 180.0 * 1_001.0 / 30_000.0).abs() < 0.04,
            "{size}: {seconds} s"
        );
        let vob = out.join("VIDEO_TS/VTS_01_1.VOB");
        let decoded = Command::new(&ffmpeg)
            .args(["-v", "error", "-err_detect", "explode", "-i"])
            .arg(&vob)
            .args(["-map", "0:v", "-f", "null", "-"])
            .output()
            .unwrap();
        assert!(decoded.stderr.is_empty(), "{size}: {decoded:?}");
        let probed = Command::new(&ffprobe)
            .args(["-v", "error", "-select_streams", "v:0", "-count_frames"])
            .args([
                "-show_entries",
                "stream=width,height,codec_name,nb_read_frames",
            ])
            .args(["-of", "csv=p=0"])
            .arg(&vob)
            .output()
            .unwrap();
        // (ffprobe may end the line with a comma.)
        let probed = String::from_utf8_lossy(&probed.stdout)
            .trim()
            .trim_end_matches(',')
            .to_owned();
        let (width, height) = size.split_once('x').unwrap();
        assert_eq!(probed, format!("{codec},{width},{height},180"), "{size}");
        // The last picture is black (every picture made small: the last one's bytes).
        let small = Command::new(&ffmpeg)
            .args(["-v", "error", "-i"])
            .arg(&vob)
            .args([
                "-map",
                "0:v",
                "-vf",
                "scale=88:60",
                "-f",
                "rawvideo",
                "-pix_fmt",
                "gray",
                "-",
            ])
            .output()
            .unwrap();
        assert_eq!(small.stdout.len(), 180 * 88 * 60, "{size}");
        let last = &small.stdout[179 * 88 * 60..];
        assert!(last.iter().all(|luma| *luma <= 20), "{size}");
    }
}

/// M6.1348: a subtitle shown past the video and the sound makes the title go on in black to its end (a frame it shows a
/// part of counts), as Encore CS6's DVD (docs/encore-behavior.md 9.80); a chapter an edit left past that, to 12 frames
/// after it, as one there (9.92). 30 frames of NTSC video, 2 s of sound (59 frames), a subtitle from 1 s to 3.5 s (104.9
/// frames).
#[test]
fn subtitles_and_a_chapter_past_the_rest_make_the_title_go_on() {
    let dir = TempDir::new("dvd-subtitle-past-video").unwrap();
    let mut project = project_of(&dir, VideoStandard::Ntsc, 30, 2 * 48_000);
    let timeline = *project.timelines.keys().next().unwrap();
    let srt = dir.join("late.srt");
    std::fs::write(&srt, "1\n00:00:01,000 --> 00:00:03,500\nLate\n").unwrap();
    let srt = project.add_asset(&srt).unwrap();
    project
        .timeline_mut(timeline)
        .unwrap()
        .subtitles
        .push(SubtitleTrack {
            stream: 0,
            asset: srt,
            language: "en".to_owned(),
            group: 0,
            spans: Vec::new(),
        });
    let found = project.timeline(timeline).unwrap();
    assert_eq!(disccraft_dvd::content_end_frame(&project, found), Some(105));
    assert_eq!(
        disccraft_dvd::black_after_video(&project, found),
        Some((30, 105))
    );
    assert_eq!(disccraft_dvd::build_stops(&project), []);
    let frame_90k = 90_000.0 * 1_001.0 / 30_000.0;
    let built = |project: &Project, name: &str| {
        let out = dir.join(name);
        let report =
            disccraft_dvd::build_video_ts_with(project, &out, &dir.join("cache"), &mut |_, _| {})
                .unwrap();
        let disc = disccraft_vm::load_video_ts(&out.join("VIDEO_TS")).unwrap();
        (
            f64::from(report.titles[0].duration_90k) / frame_90k,
            disc.titles[0].chapters,
        )
    };
    let (frames, chapters) = built(&project, "disc");
    assert!((frames - 105.0).abs() <= 1.0, "{frames} frames");
    assert_eq!(chapters, 1);
    // A chapter past them (an edit of the sound or the subtitles leaves one there: none can be put there).
    let ticks = project.settings.frame_rate();
    let _ = project
        .add_chapter(timeline, ticks.tick_of(110), None)
        .unwrap();
    let found = project.timeline(timeline).unwrap();
    assert_eq!(
        disccraft_dvd::black_after_video(&project, found),
        Some((30, 122))
    );
    assert_eq!(
        disccraft_dvd::title_end_frame(&project, found, 30),
        110 + disccraft_dvd::CHAPTER_TAIL_FRAMES
    );
    assert_eq!(disccraft_dvd::build_stops(&project), []);
    let (frames, chapters) = built(&project, "disc 2");
    assert!((frames - 122.0).abs() <= 1.0, "{frames} frames");
    assert_eq!(chapters, 2);
}

/// A subpicture unit of 8 x 2 pixels, shown `stop` tenths of a second when it has a stop time.
fn unit(stop: Option<u32>) -> Vec<u8> {
    disccraft_spu::encode_spu(
        &disccraft_spu::Bitmap {
            width: 8,
            height: 2,
            pixels: vec![1; 16],
        },
        &disccraft_spu::SpuParams {
            x: 320,
            y: 400,
            colors: [0, 1, 2, 3],
            alpha: [0, 15, 8, 0],
            forced: false,
            stop_delay: stop.map(|tenths| disccraft_spu::spu_delay_from_90k(tenths * 9_000)),
        },
    )
    .unwrap()
}

/// The sub stream of each subpicture unit that starts in the VOB `vob` (a pack of one private stream 1 packet whose header
/// has a time stamp), and its time stamp (90 kHz).
fn subpicture_starts(vob: &[u8]) -> Vec<(u8, u64)> {
    vob.as_chunks::<2048>()
        .0
        .iter()
        .filter(|sector| sector[14..18] == [0, 0, 1, 0xBD] && sector[21] & 0x80 != 0)
        .filter_map(|sector| {
            let sub = sector[23 + usize::from(sector[22])];
            let [a, b, c, d, e] = sector[23..28] else {
                return None;
            };
            let pts = (u64::from(a >> 1) & 7) << 30
                | u64::from(b) << 22
                | u64::from(c >> 1) << 15
                | u64::from(d) << 7
                | u64::from(e >> 1);
            (0x20..0x40).contains(&sub).then_some((sub, pts))
        })
        .collect()
}

/// M6.1354: subtitles that are a disc's own pictures past the video and the sound make the title go on in black to their
/// end, as those of text do (M6.1348): 30 frames of NTSC video, 2 s of sound (59 frames), a VobSub's unit from 1.5 s shown
/// 2 s (its stop time a whole number of 1024 / 90000 s: 3.491 s, 104.6 frames) and a `.sup`'s picture from 1.5 s to 3.5 s
/// (104.9 frames). Both are on the disc in the black (they were left off past the video before).
#[test]
fn picture_subtitles_past_the_video_make_the_title_go_on() {
    let dir = TempDir::new("dvd-picture-subtitles-past-video").unwrap();
    let mut project = project_of(&dir, VideoStandard::Ntsc, 30, 2 * 48_000);
    let timeline = *project.timelines.keys().next().unwrap();
    let black = ", 000000".repeat(13);
    let header = format!("size: 720x480\npalette: 000000, ffffff, ff0000{black}\n");
    let (idx, sub) =
        disccraft_transcode::vobsub_files(&header, Some("en"), &[(1.5, unit(Some(20)))]);
    let idx_path = dir.join("late.idx");
    std::fs::write(&idx_path, idx).unwrap();
    std::fs::write(idx_path.with_extension("sub"), sub).unwrap();
    let entry = |id, rgba| disccraft_pgs::rgba_to_entry(id, rgba, 480);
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
    let sup_path = dir.join("late.sup");
    let segments = disccraft_pgs::encode_subtitles(&[picture], 720, 480).unwrap();
    std::fs::write(&sup_path, disccraft_pgs::to_sup(&segments)).unwrap();
    let only = |path: &Path, project: &mut Project| {
        let asset = project.add_asset(path).unwrap();
        project.timeline_mut(timeline).unwrap().subtitles = vec![SubtitleTrack {
            stream: 0,
            asset,
            language: "en".to_owned(),
            group: 0,
            spans: Vec::new(),
        }];
    };
    for path in [&idx_path, &sup_path] {
        only(path, &mut project);
        let found = project.timeline(timeline).unwrap();
        assert_eq!(
            disccraft_dvd::content_end_frame(&project, found),
            Some(105),
            "{path:?}"
        );
        assert_eq!(disccraft_dvd::build_stops(&project), [], "{path:?}");
    }
    // Both tracks: the VobSub's first.
    let sup_track = project.timeline(timeline).unwrap().subtitles[0].clone();
    only(&idx_path, &mut project);
    project
        .timeline_mut(timeline)
        .unwrap()
        .subtitles
        .push(sup_track);
    let found = project.timeline(timeline).unwrap();
    assert_eq!(
        disccraft_dvd::black_after_video(&project, found),
        Some((30, 105))
    );
    let out = dir.join("disc");
    let report =
        disccraft_dvd::build_video_ts_with(&project, &out, &dir.join("cache"), &mut |_, _| {})
            .unwrap();
    let frame_90k = 90_000.0 * 1_001.0 / 30_000.0;
    let frames = f64::from(report.titles[0].duration_90k) / frame_90k;
    assert!((frames - 105.0).abs() <= 1.0, "{frames} frames");
    let vob = std::fs::read(out.join("VIDEO_TS").join("VTS_01_1.VOB")).unwrap();
    let starts = subpicture_starts(&vob);
    let streams: Vec<u8> = starts.iter().map(|(sub, _)| *sub).collect();
    assert!(
        streams.contains(&0x20) && streams.contains(&0x21),
        "{starts:?}"
    );
}

/// M6.1368: a disc made of NTSC first and PAL since can have two chapters in one of its frames. The build refused it
/// ("chapter times must be strictly increasing") with nothing said in Project Check: the later one starts a frame on now.
#[test]
fn two_chapters_in_one_frame_are_a_frame_apart() {
    let dir = TempDir::new("dvd-chapters-in-a-frame").unwrap();
    let mut project = project_of(&dir, VideoStandard::Pal, 50, 48_000 * 2);
    let timeline = *project.timelines.keys().next().unwrap();
    let ntsc = |frame: i64| disccraft_project::Tick(frame * 8_475_667_200);
    let found = project.timeline_mut(timeline).unwrap();
    // (Frames 24 and 25 of NTSC are both in frame 20 of PAL.)
    found.chapters = [ntsc(0), ntsc(24), ntsc(25)]
        .map(|time| disccraft_project::Chapter {
            time,
            ..Default::default()
        })
        .to_vec();
    // Made for the disc, it has a GOP at each.
    for asset in project.assets.values_mut() {
        asset.transcode_kbps = Some(4_000);
    }
    assert_eq!(disccraft_dvd::build_stops(&project), []);
    let mut progress = |_: &str, _: f32| {};
    let titles =
        disccraft_dvd::load_title_streams(&project, &dir.join("cache"), &mut progress).unwrap();
    let starts = &titles[0].chapter_starts;
    let frame = |start: &i64| (*start as f64 * 25.0 / 27_000_000.0).round() as i64;
    let starts: Vec<i64> = starts.iter().map(frame).collect();
    assert_eq!(starts, [0, 20, 21]);
}

/// M6.1605: the black a timeline keeps after its last clip (its file put in the place of a longer one: Encore's empty part
/// of the clip, docs/encore-behavior.md 9.142) is in the title, as the black after the video is: 30 frames of video and
/// 30 kept make a title of 60, black after the video with a GOP at a chapter in it, the sound (15 frames) shorter.
#[test]
fn the_black_kept_after_the_last_clip_is_in_the_title() {
    let dir = TempDir::new("dvd-kept-black").unwrap();
    let mut project = project_of(&dir, VideoStandard::Ntsc, 30, 24_000);
    let timeline = *project.timelines.keys().next().unwrap();
    project.timeline_mut(timeline).unwrap().end_gap = 30;
    let ticks = project.settings.frame_rate();
    let _ = project
        .add_chapter(timeline, ticks.tick_of(45), None)
        .unwrap();
    let found = project.timeline(timeline).unwrap();
    assert_eq!(
        disccraft_dvd::black_after_video(&project, found),
        Some((30, 60))
    );
    assert_eq!(disccraft_dvd::build_stops(&project), []);
    let cache = dir.join("cache");
    let built = disccraft_dvd::with_black_after_video(&project, &cache).unwrap();
    let clips = built.timeline(timeline).unwrap().videos();
    assert_eq!(clips.len(), 2, "the clip, then black");
    let black = std::fs::read(&built.assets[&clips[1]].path).unwrap();
    let pictures = |stream: &[u8]| {
        stream
            .windows(4)
            .filter(|code| *code == [0, 0, 1, 0])
            .count()
    };
    assert_eq!(pictures(&black), 30);
    let gops: Vec<usize> = black
        .windows(4)
        .enumerate()
        .filter(|(_, code)| *code == [0, 0, 1, 0xB8])
        .map(|(at, _)| pictures(&black[..at]))
        .collect();
    assert!(gops.contains(&15), "a GOP at the chapter: {gops:?}");
    let out = dir.join("disc");
    let report =
        disccraft_dvd::build_video_ts_with(&project, &out, &cache, &mut |_, _| {}).unwrap();
    let frame_90k = 90_000.0 * 1_001.0 / 30_000.0;
    let duration = f64::from(report.titles[0].duration_90k);
    assert!(
        (duration - 60.0 * frame_90k).abs() <= frame_90k,
        "{} s",
        duration / 90_000.0
    );
    let disc = disccraft_vm::load_video_ts(&out.join("VIDEO_TS")).unwrap();
    assert_eq!(disc.titles[0].chapters, 2);
    assert_eq!(project.timeline(timeline).unwrap().videos().len(), 1);
}

/// M6.1613: the project as the build makes it, the black kept after the last clip (M6.1605) a clip of black behind it, has
/// no black left to make: the build's budget, which reads that copy, counts the 30 frames once, and the copy is made so
/// again as it is (an SD Blu-ray's Transcode Now makes it twice). Before, the copy still kept the 30 frames after its new
/// last clip: 30 more of black after the black.
#[test]
fn the_black_kept_after_the_last_clip_is_made_once() {
    let dir = TempDir::new("dvd-kept-black-once").unwrap();
    let mut project = project_of(&dir, VideoStandard::Ntsc, 30, 24_000);
    let timeline = *project.timelines.keys().next().unwrap();
    project.timeline_mut(timeline).unwrap().end_gap = 30;
    let cache = dir.join("cache");
    let built = disccraft_dvd::as_built(&project, &cache, &|_, _| None).unwrap();
    let found = built.timeline(timeline).unwrap();
    assert_eq!(found.videos().len(), 2, "the clip, then black");
    assert_eq!(disccraft_dvd::black_after_video(&built, found), None);
    let again = disccraft_dvd::as_built(&built, &cache, &|_, _| None).unwrap();
    assert!(
        matches!(again, std::borrow::Cow::Borrowed(_)),
        "{:?}",
        again
            .timeline(timeline)
            .map(disccraft_project::Timeline::videos)
    );
}

/// M6.1613: a timeline of one whole clip that plays its file's own sound (MPEG audio, with no audio track of its own) and
/// keeps black after it (M6.1605: a shorter file put in its place) plays that sound on the DVD, then silence over the
/// black. The build makes the black a clip behind it, a title of clips joined, whose video brings no sound of its own: it
/// gets a track of its clip's sound, as a trimmed one's title does (M6.409). Before, the title had no sound.
#[test]
fn a_clip_of_its_own_sound_with_black_kept_after_it_is_heard() {
    let (Some(ffmpeg), Some(ffprobe)) = (ffmpeg(), ffprobe()) else {
        eprintln!("skipped: no ffmpeg");
        return;
    };
    let dir = TempDir::new("dvd-kept-black-own-sound").unwrap();
    let clip = dir.join("clip.mpg");
    let made = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=s=720x480:r=30000/1001:d=1")
        .args([
            "-f",
            "lavfi",
            "-i",
            "sine=frequency=500:sample_rate=48000:duration=1",
        ])
        .args([
            "-c:v",
            "mpeg2video",
            "-b:v",
            "4000k",
            "-g",
            "15",
            "-aspect",
            "4:3",
        ])
        .args(["-c:a", "mp2", "-b:a", "192k", "-f", "vob"])
        .arg(&clip)
        .status()
        .unwrap();
    assert!(made.success());
    let mut project = Project::default();
    let video = project.add_asset(&clip).unwrap();
    let timeline = project.add_timeline(video, None).unwrap();
    project.timeline_mut(timeline).unwrap().end_gap = 30;
    project.settings.first_play = Link::Timeline {
        id: timeline,
        chapter: 0,
    };
    // (As the build sees it: a title of clips joined plays their own sound on a track, M6.378.)
    let project = disccraft_dvd::with_clip_sounds(&project);
    let out = dir.join("disc");
    let report =
        disccraft_dvd::build_video_ts_with(&project, &out, &dir.join("cache"), &mut |_, _| {})
            .unwrap();
    let frames = f64::from(report.titles[0].duration_90k) / (90_000.0 * 1_001.0 / 30_000.0);
    assert!((frames - 60.0).abs() <= 1.0, "{frames} frames");
    let vob = out.join("VIDEO_TS/VTS_01_1.VOB");
    let probed = Command::new(&ffprobe)
        .args(["-v", "error", "-select_streams", "a"])
        .args(["-show_entries", "stream=codec_name", "-of", "csv=p=0"])
        .arg(&vob)
        .output()
        .unwrap();
    let sounds = String::from_utf8_lossy(&probed.stdout).trim().to_owned();
    assert!(!sounds.is_empty(), "no sound on the disc: {probed:?}");
    let decoded = Command::new(&ffmpeg)
        .args(["-v", "error", "-err_detect", "explode", "-i"])
        .arg(&vob)
        .args(["-f", "null", "-"])
        .output()
        .unwrap();
    assert!(decoded.stderr.is_empty(), "{decoded:?}");
}

/// M6.1619: the black an audio clip keeps after its sound (`AudioClip::end_gap`: a shorter sound put in the place of
/// the one the title was as long as, as Encore CS6's audio clip keeps its out point, docs/encore-behavior.md 9.146) is
/// in the title as the black after the video is, on NTSC and PAL: 30 frames of video and a second of sound that keeps
/// 60 (NTSC) or 50 (PAL) frames of black make a title of 90 (M6.1661: 89.97 frames, as Encore CS6 counts a sound's
/// frames; it was 89) or 75 frames, black after the video, and the estimate counts the black; the same clip on a
/// timeline of sound alone makes a title as long. Each title plays its sound (ffmpeg reads it without an error). (The
/// field is new: a build that does not read it makes titles of 30 frames and of the second of sound.)
#[test]
fn the_black_an_audio_clip_keeps_is_in_the_title() {
    for (standard, gap, end, rate) in [
        (VideoStandard::Ntsc, 60, 90_u32, 30_000.0_f64 / 1_001.0),
        (VideoStandard::Pal, 50, 75, 25.0),
    ] {
        let dir = TempDir::new("dvd-sound-black").unwrap();
        let mut project = project_of(&dir, standard, 30, 48_000);
        let timeline = *project.timelines.keys().next().unwrap();
        let without = disccraft_dvd::estimate(&project).unwrap();
        project.timeline_mut(timeline).unwrap().audio[0].end_gap = gap;
        let found = project.timeline(timeline).unwrap();
        assert_eq!(
            disccraft_dvd::black_after_video(&project, found),
            Some((30, end)),
            "{standard:?}"
        );
        assert_eq!(disccraft_dvd::build_stops(&project), [], "{standard:?}");
        let estimate = disccraft_dvd::estimate(&project).unwrap();
        assert!(
            estimate.estimated_bytes > without.estimated_bytes,
            "{standard:?}: {} {}",
            estimate.estimated_bytes,
            without.estimated_bytes
        );
        // The same clip on a timeline of sound alone.
        let sound = project.timeline(timeline).unwrap().audio[0].clone();
        let alone = project.add_empty_timeline(Some("song".to_owned())).unwrap();
        project.timeline_mut(alone).unwrap().audio.push(sound);
        let found = project.timeline(alone).unwrap();
        assert_eq!(
            disccraft_dvd::title_end_frame(&project, found, 0),
            end,
            "{standard:?}"
        );
        let out = dir.join("disc");
        let report =
            disccraft_dvd::build_video_ts_with(&project, &out, &dir.join("cache"), &mut |_, _| {})
                .unwrap();
        assert_eq!(report.titles.len(), 2, "{standard:?}");
        let frame_90k = 90_000.0 / rate;
        for title in &report.titles {
            let frames = f64::from(title.duration_90k) / frame_90k;
            assert!(
                (frames - f64::from(end)).abs() <= 1.0,
                "{standard:?}: {frames} frames"
            );
        }
        let (Some(ffmpeg), Some(ffprobe)) = (ffmpeg(), ffprobe()) else {
            eprintln!("skipped the sound: no ffmpeg");
            continue;
        };
        let mut vobs: Vec<_> = std::fs::read_dir(out.join("VIDEO_TS"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .filter(|path| {
                let name = path.file_name().unwrap().to_string_lossy().into_owned();
                name.starts_with("VTS_") && name.ends_with(".VOB") && !name.ends_with("_0.VOB")
            })
            .collect();
        vobs.sort();
        assert!(!vobs.is_empty(), "{standard:?}");
        for vob in vobs {
            let probed = Command::new(&ffprobe)
                .args(["-v", "error", "-select_streams", "a"])
                .args(["-show_entries", "stream=codec_name", "-of", "csv=p=0"])
                .arg(&vob)
                .output()
                .unwrap();
            let sounds = String::from_utf8_lossy(&probed.stdout).trim().to_owned();
            assert!(!sounds.is_empty(), "{standard:?}: no sound: {probed:?}");
            let decoded = Command::new(&ffmpeg)
                .args(["-v", "error", "-err_detect", "explode", "-i"])
                .arg(&vob)
                .args(["-f", "null", "-"])
                .output()
                .unwrap();
            assert!(decoded.stderr.is_empty(), "{standard:?}: {decoded:?}");
        }
    }
}
