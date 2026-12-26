//! M6.1480: the program streams of a project are read through once each for their indexes, from being opened in the window
//! to the disc built, however many there are. The last 8 indexes were kept: of the 12 here, the estimate made again those
//! gone since the window opened the files, and the build made them again and again (a Blu-ray Disc's, 11 times a file).
//! M6.1486: and each is opened once (the last 8 were kept open, and the build opened a Blu-ray Disc's 3 to 5 times).
//! In a process of its own, as the readings and the openings are counted.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::error::Error;
use std::time::{Duration, Instant};

use disccraft_build::{BuildOptions, OutputKind, build};
use disccraft_engine::Session;
use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
use disccraft_mpeg2venc::{Frame420, Standard};
use disccraft_project::{DiscKind, Link};
use disccraft_psmux::mux::{MuxInput, mux_vobs};
use disccraft_test_support::{LONGEST_WAIT, TempDir};
use disccraft_transcode::{files_opened, ts_index::scans};
use serde_json::{Value, json};

/// How many streams there are.
const FILES: u8 = 12;

/// A program stream of 30 NTSC pictures of the shade `shade`.
fn program(shade: u8) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut encoder = Encoder::new(EncoderConfig {
        standard: Standard::Ntsc,
        gop_size: 15,
        bitrate: 2_000_000,
        max_bitrate: 8_000_000,
        wide: false,
        format: Format::Sd,
        pulldown: false,
    })?;
    let mut stream = Vec::new();
    for _ in 0..30 {
        stream.extend(encoder.encode_frame(&Frame420 {
            width: 720,
            height: 480,
            y: vec![shade; 720 * 480],
            cb: vec![128; 360 * 240],
            cr: vec![128; 360 * 240],
        })?);
    }
    stream.extend(encoder.finish());
    let parsed = disccraft_psmux::es::parse_video(&stream, 27_000_000)?;
    let mut sink = disccraft_psmux::sink::MemorySink::default();
    let _ = mux_vobs(
        &MuxInput {
            video: &parsed,
            video_data: &stream,
            audio: Vec::new(),
            audio_start_pts: 27_000_000,
            subpictures: Vec::new(),
            cell_starts: vec![0],
            vob_id: 1,
            ntsc: true,
        },
        &mut sink,
    )?;
    Ok(sink.sectors.concat())
}

#[test]
fn many_streams_are_indexed_once_from_opening_to_disc() -> Result<(), Box<dyn Error>> {
    let dir = TempDir::new("many-streams-built")?;
    for (kind, name) in [(DiscKind::Dvd, "dvd"), (DiscKind::BluRay, "bluray")] {
        // A project opened, as `Session::open` has it: its files put in it before any is read.
        let mut session = Session::new();
        session.project.settings.kind = kind;
        let mut timelines = Vec::new();
        for number in 0..FILES {
            let file = dir.join(format!("{name}{number}.mpg"));
            std::fs::write(&file, program(40 + number)?)?;
            let video = session.project.add_asset(&file)?;
            timelines.push(session.project.add_timeline(video, None)?);
        }
        // (Each plays the next, so that all are on the disc.)
        let link = |id| Link::Timeline { id, chapter: 0 };
        session.project.settings.first_play = link(timelines[0]);
        for pair in timelines.windows(2) {
            session.project.timeline_mut(pair[0]).unwrap().end_action = link(pair[1]);
        }
        let before = scans();
        let opened = files_opened();
        let began = Instant::now();
        loop {
            let answer = session.execute("asset.pending", &json!({}))?;
            let empty = |list: &str| answer[list].as_array().is_none_or(Vec::is_empty);
            if empty("pending") && empty("opening") && empty("warming") {
                break;
            }
            assert!(began.elapsed() < LONGEST_WAIT, "still read: {answer}");
            std::thread::sleep(Duration::from_millis(10));
        }
        assert_eq!(scans() - before, u64::from(FILES), "{name}: opened");
        assert_eq!(files_opened() - opened, u64::from(FILES), "{name}: opened");
        let _: Value = session.execute("disc.usage", &json!({}))?;
        let _: Value = session.execute("project.check", &json!({}))?;
        assert_eq!(scans() - before, u64::from(FILES), "{name}: estimated");
        assert_eq!(
            files_opened() - opened,
            u64::from(FILES),
            "{name}: estimated"
        );
        let report = build(
            &session.project,
            &BuildOptions {
                output: OutputKind::Folder,
                path: dir.join(format!("{name} disc")),
                cache: Some(dir.join(format!("{name} cache"))),
                audio_language: None,
                project_cache: None,
            },
        )?;
        assert_eq!(report.titles, usize::from(FILES));
        assert_eq!(scans() - before, u64::from(FILES), "{name}: built");
        assert_eq!(files_opened() - opened, u64::from(FILES), "{name}: built");
    }
    Ok(())
}
