//! M6.1419: the pictures of a video asked for without waiting (the window's), however many other files are opened between
//! the questions: its thumbnail is made on a thread of its own and kept, and a file opened ahead for a frame stays open
//! until the frame is asked for again. They were made only by a question that found the file still open, and only a few
//! files stay open: in a project of many files, the window's check and transcode status opened the others between its
//! questions, so the picture stayed "pending" and the window asked about every file in every pass. And `asset.pending`,
//! which the window asks in each pass while a file is read, looks at each file once.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use disccraft_engine::Session;
use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
use disccraft_mpeg2venc::{Frame420, Standard};
use disccraft_test_support::{LONGEST_WAIT, TempDir};
use serde_json::{Value, json};
use std::time::{Duration, Instant};

/// More files than are kept open (`disccraft_transcode`'s `MAX_OPEN`, 8).
const FILES: usize = 12;
/// How many times a picture is asked for, the other files opened between.
const ROUNDS: usize = 5;

/// A few flat NTSC pictures of MPEG-2 video.
fn stream() -> Vec<u8> {
    // (As if their pictures had been read: files only asked what they are stay open, up to 64. M6.1486)
    disccraft_transcode::few_files_stay_open_for_tests();
    let frame = Frame420 {
        width: 720,
        height: 480,
        y: vec![100; 720 * 480],
        cb: vec![128; 360 * 240],
        cr: vec![128; 360 * 240],
    };
    let mut encoder = Encoder::new(EncoderConfig {
        standard: Standard::Ntsc,
        gop_size: 6,
        bitrate: 4_000_000,
        max_bitrate: 8_000_000,
        wide: false,
        format: Format::Sd,
        pulldown: false,
    })
    .unwrap();
    let mut stream: Vec<u8> = (0..6)
        .flat_map(|_| encoder.encode_frame(&frame).unwrap())
        .collect();
    stream.extend(encoder.finish());
    stream
}

/// A session of [`FILES`] videos, read.
fn many_files(dir: &TempDir) -> (Session, Vec<Value>) {
    let bytes = stream();
    let mut session = Session::new();
    let assets: Vec<Value> = (0..FILES)
        .map(|n| {
            let path = dir.join(format!("many {n:02}.m2v"));
            std::fs::write(&path, &bytes).unwrap();
            session
                .execute("asset.import", &json!({ "path": path }))
                .unwrap()["asset"]
                .clone()
        })
        .collect();
    until_read(&mut session);
    (session, assets)
}

/// The files of `others` are opened, more than stay open, as the window's check and transcode status open them (a frame
/// asked for by one that waits is made of the file, opened as everything shares it).
fn open_others(session: &mut Session, others: &[Value]) {
    for other in others {
        let frame = json!({ "asset": other, "seconds": 0.0 });
        let _ = session.execute("asset.frame", &frame).unwrap();
    }
}

/// Asks for `what` of `params` without waiting, the other files opened before each question, until it is had: the
/// answer, or `None` after [`ROUNDS`].
fn asked_meanwhile(
    session: &mut Session,
    (what, params): (&str, Value),
    others: &[Value],
) -> Option<Value> {
    for round in 0..ROUNDS {
        open_others(session, others);
        let answer = session.execute(what, &params).unwrap();
        if answer.get("rgb").is_some() {
            return Some(answer);
        }
        assert_eq!(answer["pending"], json!(true), "{round}: {answer}");
        until_read(session);
    }
    None
}

/// Waits until `asset.pending` says nothing is being opened or made.
fn until_read(session: &mut Session) {
    let began = Instant::now();
    loop {
        let answer = session.execute("asset.pending", &json!({})).unwrap();
        let empty = |list: &str| answer[list].as_array().is_none_or(Vec::is_empty);
        if empty("pending") && empty("opening") {
            return;
        }
        assert!(began.elapsed() < LONGEST_WAIT, "still read: {answer}");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_videos_thumbnail_is_made_however_many_files_are_opened_meanwhile() {
    let dir = TempDir::new("thumbnails-of-many").unwrap();
    let (mut session, assets) = many_files(&dir);

    // Each file looked at once (it was three times).
    let stats = disccraft_transcode::file_stats();
    let _ = session.execute("asset.pending", &json!({})).unwrap();
    let asked = disccraft_transcode::file_stats() - stats;
    assert!(
        asked <= u64::try_from(FILES).unwrap(),
        "{asked} looks at {FILES} files' sizes and times"
    );

    let ask = json!({ "asset": assets[0], "wait": false });
    let answer = asked_meanwhile(&mut session, ("asset.thumbnail", ask), &assets[1..])
        .expect("the thumbnail is made");
    assert_eq!(answer["width"], json!(128));
}

#[test]
fn a_videos_frame_is_made_however_many_files_are_opened_meanwhile() {
    let dir = TempDir::new("frames-of-many").unwrap();
    let (mut session, assets) = many_files(&dir);
    let ask = json!({ "asset": assets[0], "seconds": 0.0, "wait": false });
    let answer = asked_meanwhile(&mut session, ("asset.frame", ask), &assets[1..])
        .expect("the frame is made");
    assert_eq!(answer["width"], json!(720));
}
