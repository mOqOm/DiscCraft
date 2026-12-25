//! M6.1477: the first estimate of a disc of more program streams than files are kept open (8) reads each of them through once
//! for its index (M6.1480: as many indexes are kept as their room allows; 8 were). In a process of its own, as the readings are counted.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::error::Error;

use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
use disccraft_project::{DiscKind, Project};
use disccraft_psmux::mux::{MuxInput, mux_vobs};

/// More files than are kept open (8).
const FILES: u8 = 12;

/// A program stream of 30 NTSC pictures of the shade `shade`.
fn program(shade: u8) -> Result<Vec<u8>, Box<dyn Error>> {
    let mut encoder = Encoder::new(EncoderConfig {
        standard: disccraft_mpeg2venc::Standard::Ntsc,
        gop_size: 15,
        bitrate: 2_000_000,
        max_bitrate: 8_000_000,
        wide: false,
        format: Format::Sd,
        pulldown: false,
    })?;
    let mut stream = Vec::new();
    for _ in 0..30 {
        stream.extend(encoder.encode_frame(&disccraft_mpeg2venc::Frame420 {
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
fn each_stream_is_indexed_once() -> Result<(), Box<dyn Error>> {
    // (As if their pictures had been read: files only asked what they are stay open, up to 64. M6.1486)
    disccraft_transcode::few_files_stay_open_for_tests();
    let dir = disccraft_test_support::TempDir::new("many-streams")?;
    let kinds = [
        (DiscKind::Dvd, false, "dvd"),
        (DiscKind::BluRay, false, "bluray"),
        (DiscKind::Dvd, true, "opened-dvd"),
        (DiscKind::BluRay, true, "opened-bluray"),
    ];
    for (kind, opened, name) in kinds {
        let mut project = Project::default();
        project.settings.kind = kind;
        for number in 0..FILES {
            let file = dir.join(format!("{name}{number}.mpg"));
            std::fs::write(&file, program(40 + number)?)?;
            let video = project.add_asset(&file)?;
            let _ = project.add_timeline(video, None)?;
        }
        // (As the window has opened a project's files before it asks for the estimate.)
        if opened {
            for video in project.assets.values() {
                let _ = disccraft_transcode::probe_video(&video.media_file())?;
            }
        }
        let before = disccraft_transcode::ts_index::scans();
        let _ = disccraft_dvd::estimate(&project)?;
        let first = disccraft_transcode::ts_index::scans() - before;
        assert_eq!(first, u64::from(FILES), "{name}");
        let _ = disccraft_dvd::estimate(&project)?;
        let both = disccraft_transcode::ts_index::scans() - before;
        assert_eq!(both, first, "{name}");
    }
    Ok(())
}
