//! M6.1399: an edit that needs an MPEG-2 video's GOPs while they are still read on a thread of their own (just after the file
//! is imported) is put off by the window (`disccraft_build::PutOff`): it changes nothing and says `STILL_READING`, naming the
//! file, and is made once they are read. The tools wait for them, as before. The read is held back until the test lets it go
//! (no clock decides).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use disccraft_build::{NoWait, PutOff, slow_group_reads_for_tests, unread};
use disccraft_engine::{STILL_READING, Session};
use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
use disccraft_mpeg2venc::{Frame420, Standard};
use disccraft_test_support::{LONGEST_WAIT, TempDir};
use serde_json::json;
use std::time::Duration;

/// The ticks of a frame of 29.97 a second.
const FRAME: i64 = 254_016_000_000 * 1001 / 30_000;
/// The frames of a GOP of the stream.
const GOP: i64 = 15;

/// An NTSC elementary stream of `frames` flat pictures in GOPs of [`GOP`].
fn stream(frames: usize) -> Vec<u8> {
    let frame = Frame420 {
        width: 720,
        height: 480,
        y: vec![100; 720 * 480],
        cb: vec![128; 360 * 240],
        cr: vec![128; 360 * 240],
    };
    let mut encoder = Encoder::new(EncoderConfig {
        standard: Standard::Ntsc,
        gop_size: u16::try_from(GOP).unwrap(),
        bitrate: 4_000_000,
        max_bitrate: 8_000_000,
        wide: false,
        format: Format::Sd,
        pulldown: false,
    })
    .unwrap();
    let mut stream: Vec<u8> = (0..frames)
        .flat_map(|_| encoder.encode_frame(&frame).unwrap())
        .collect();
    stream.extend(encoder.finish());
    stream
}

#[test]
fn an_edit_that_needs_gops_being_read_is_put_off_and_the_tools_wait() {
    let dir = TempDir::new("put-off").unwrap();
    let path = dir.join("Put off gops.m2v");
    std::fs::write(&path, stream(90)).unwrap();
    // (Until the test lets it go; this long at the most, against a hang.)
    slow_group_reads_for_tests("Put off gops", LONGEST_WAIT);
    let mut session = Session::new();
    let asset = session
        .execute("asset.import", &json!({ "path": path }))
        .unwrap()["asset"]
        .clone();
    // (The window asks what is being opened now and then, which starts reading them; M6.668.)
    let _ = session.execute("asset.pending", &json!({})).unwrap();
    let timeline = session
        .execute("timeline.create", &json!({ "asset": asset }))
        .unwrap()["timeline"]
        .clone();
    assert!(
        disccraft_build::reading_groups(&path),
        "its GOPs are being read"
    );
    let before = session.project.clone();
    let undo = session.undo_labels().len();
    let chapter = json!({ "timeline": timeline, "time": 37 * FRAME });
    let step = json!({ "timeline": timeline, "time": 37 * FRAME, "forward": true });

    // The window's: nothing is changed, and the file is named.
    {
        let _pass = NoWait::begin(true);
        let _edit = PutOff::begin(true);
        let said = session.execute("timeline.addChapter", &chapter);
        assert_eq!(said, Err(STILL_READING.to_owned()));
        assert_eq!(unread(), std::slice::from_ref(&path));
        assert!(session.project == before, "the project is as it was");
        assert_eq!(session.undo_labels().len(), undo, "no step to undo");
        let said = session.execute("timeline.stepGop", &step);
        assert_eq!(said, Err(STILL_READING.to_owned()), "nor asked of them");
        // (One that does not need them is made.)
        let renamed = session.execute(
            "project.rename",
            &json!({ "kind": "timeline", "id": timeline, "name": "Main" }),
        );
        assert!(renamed.is_ok(), "{renamed:?}");
    }
    assert!(
        disccraft_build::reading_groups(&path),
        "nothing waited for them"
    );

    // The tools' commands wait for them, as before: once they are read, the chapter goes to the GOP start before it.
    slow_group_reads_for_tests("Put off gops", Duration::ZERO);
    let added = session.execute("timeline.addChapter", &chapter).unwrap();
    assert_eq!(added["time"].as_i64(), Some(2 * GOP * FRAME), "{added}");
    let stepped = session.execute("timeline.stepGop", &step).unwrap();
    assert_eq!(stepped["time"].as_i64(), Some(3 * GOP * FRAME), "{stepped}");

    // And the window's, now that they are known.
    let _pass = NoWait::begin(true);
    let _edit = PutOff::begin(true);
    let again = json!({ "timeline": timeline, "time": 50 * FRAME });
    let added = session.execute("timeline.addChapter", &again).unwrap();
    assert_eq!(added["time"].as_i64(), Some(3 * GOP * FRAME), "{added}");
    assert!(unread().is_empty());
}
