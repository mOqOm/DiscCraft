//! M6.1760: a Blu-ray's build lets go of the readers of the files that a title's conversions went through as the title is
//! made, with the pictures they decoded ahead, not at the end of the build (M6.1563): they were kept until then, eight of
//! them at most, and the build of ten 20-second 1080p H.264 files, four titles at a time, had 1.2 GB more at its peak
//! (4.7 GB) from the fifth title on. M6.1762: so does a DVD's (and an SD Blu-ray's of MPEG-2) as each of its conversions
//! ends: as many as the computer has threads are converted at a time, and on one of four threads, the build of ten of those
//! files had 0.4 GB more at its peak (3.1 GB).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_build::{BuildOptions, OutputKind, build_with_progress};
use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
use disccraft_mpeg2venc::{Frame420, Standard};
use disccraft_project::{BdCodec, BdVideo, DiscKind, Link, Project};
use disccraft_test_support::TempDir;
use std::path::PathBuf;

/// The most titles a build makes at a time (`MOST_TITLES_AT_ONCE` of disccraft-bd).
const AT_ONCE: usize = 4;

/// Half a second of MPEG-2 (15 pictures of 720 × 480), which an SD Blu-ray of H.264 converts.
fn clip() -> Vec<u8> {
    let frame = Frame420 {
        width: 720,
        height: 480,
        y: vec![90; 720 * 480],
        cb: vec![120; 360 * 240],
        cr: vec![140; 360 * 240],
    };
    let mut encoder = Encoder::new(EncoderConfig {
        standard: Standard::Ntsc,
        gop_size: 15,
        bitrate: 4_000_000,
        max_bitrate: 8_000_000,
        wide: false,
        format: Format::Sd,
        pulldown: false,
    })
    .unwrap();
    let mut stream: Vec<u8> = (0..15)
        .flat_map(|_| encoder.encode_frame(&frame).unwrap())
        .collect();
    stream.extend(encoder.finish());
    stream
}

/// Nine files, each a title of its own of an SD Blu-ray of H.264: while the build goes on, the files whose readers hold
/// pictures are no more than the titles made at a time and one that has just ended (each kept them to the end of the
/// build, and as the last titles were made, eight held them).
#[test]
fn a_titles_files_are_let_go_of_as_it_is_made() {
    let dir = TempDir::new("titles-let-go").unwrap();
    let clip = clip();
    let mut project = Project::default();
    project.settings.kind = DiscKind::BluRay;
    project.settings.bd_video = BdVideo::Sd;
    project.settings.bd_codec = BdCodec::H264;
    let mut files = Vec::new();
    for number in 0..9 {
        let file = dir.join(format!("clip-{number}.m2v"));
        std::fs::write(&file, &clip).unwrap();
        let asset = project.add_asset(&file).unwrap();
        let title = project
            .add_timeline(asset, Some(format!("Clip {number}")))
            .unwrap();
        if number == 0 {
            project.settings.first_play = Link::Timeline {
                id: title,
                chapter: 0,
            };
        }
        files.push(file);
    }
    let options = BuildOptions {
        output: OutputKind::Folder,
        path: dir.join("disc"),
        cache: Some(dir.join("cache")),
        audio_language: None,
        project_cache: None,
    };
    let mut most = 0;
    let report = build_with_progress(&project, &options, &mut |_, _| {
        let holding = (files.iter())
            .filter(|file| disccraft_transcode::media_holds_pictures(file))
            .count();
        most = most.max(holding);
    })
    .unwrap();
    assert_eq!(report.titles, 9);
    assert!(most <= AT_ONCE + 1, "{most} held their pictures at once");
}

/// The most a DVD converts at a time in [`a_dvds_files_are_let_go_of_as_each_is_converted`]: one a thread of the processor,
/// as on a computer of two threads (`DISCCRAFT_THREADS`).
const DVD_AT_ONCE: usize = 2;

/// Nine files, each a title of its own of a DVD, each with a rate of its own (so it is converted), two converted at a time:
/// while the build goes on, the files whose readers hold pictures are no more than those whose conversions have not told
/// that they ended and those converted at a time (each kept them to the end of the build: eight held them when four had
/// ended).
#[test]
fn a_dvds_files_are_let_go_of_as_each_is_converted() {
    const NAME: &str = "a_dvds_files_are_let_go_of_as_each_is_converted";
    if std::env::var_os("DISCCRAFT_THREADS").is_none() {
        // Once more, as on a computer of two threads: two at a time (on this one, all nine are). (The test by its name in
        // the program, with its module's path, and it has to have run.)
        let name = module_path!()
            .split_once("::")
            .map_or_else(|| NAME.to_owned(), |(_, path)| format!("{path}::{NAME}"));
        let again = std::process::Command::new(std::env::current_exe().unwrap())
            .args([name.as_str(), "--exact", "--nocapture"])
            .env("DISCCRAFT_THREADS", DVD_AT_ONCE.to_string())
            .output()
            .unwrap();
        let said = String::from_utf8_lossy(&again.stdout);
        assert!(
            again.status.success() && said.contains("test result: ok. 1 passed"),
            "{said}{}",
            String::from_utf8_lossy(&again.stderr)
        );
        return;
    }
    let dir = TempDir::new("dvd-let-go").unwrap();
    let clip = clip();
    let mut project = Project::default();
    project.settings.kind = DiscKind::Dvd;
    let mut files: Vec<PathBuf> = Vec::new();
    for number in 0..9 {
        let file = dir.join(format!("clip-{number}.m2v"));
        std::fs::write(&file, &clip).unwrap();
        let asset = project.add_asset(&file).unwrap();
        project.assets.get_mut(&asset).unwrap().transcode_kbps = Some(3_000);
        let title = project
            .add_timeline(asset, Some(format!("Clip {number}")))
            .unwrap();
        if number == 0 {
            project.settings.first_play = Link::Timeline {
                id: title,
                chapter: 0,
            };
        }
        files.push(file);
    }
    let options = BuildOptions {
        output: OutputKind::Folder,
        path: dir.join("disc"),
        cache: Some(dir.join("cache")),
        audio_language: None,
        project_cache: None,
    };
    // (One a thread: two, unless the program was run as on another computer.)
    let at_once = disccraft_transcode::threads();
    // The conversions that told they were done (their label, the file's name, at 1), and the first time more held their
    // pictures (how many, how many had ended).
    let mut ended = std::collections::BTreeSet::new();
    let mut over: Option<(usize, usize)> = None;
    let report = build_with_progress(&project, &options, &mut |label, fraction| {
        if label.starts_with("clip-") && fraction >= 1.0 {
            ended.insert(label.to_owned());
        }
        let holding = (files.iter())
            .filter(|file| disccraft_transcode::media_holds_pictures(file))
            .count();
        // (Those of the files whose conversions wait hold the pictures that were looked at before they began.)
        if holding > files.len() - ended.len() + at_once && over.is_none() {
            over = Some((holding, ended.len()));
        }
    })
    .unwrap();
    assert_eq!(report.titles, 9);
    assert_eq!(ended.len(), 9, "{ended:?}");
    assert_eq!(
        over, None,
        "(held their pictures, conversions that had ended)"
    );
}
