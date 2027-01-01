//! M6.1769: `asset.transcodeStatus` says why the Dolby Digital of a recording whose sound changes its form on the way (stereo,
//! then 5.1) is converted (`"soundReason"`): where it changes in the file, and from what to what; of an AC-3 file whose frames
//! change so too, whose status is "untranscoded". Of a part of one form that a title plays, and of a file of one form, it
//! says nothing. ffmpeg makes the recording; skipped without it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::{Path, PathBuf};
use std::process::Command;

use disccraft_engine::Session;
use disccraft_test_support::{TempDir, ffmpeg};
use serde_json::{Value, json};

/// How long a part is, seconds: 60 frames of 48 kHz Dolby Digital, 48 pictures of PAL.
const PART: f64 = 1.92;

fn run(ffmpeg: &Path, args: &[&str]) {
    let status = Command::new(ffmpeg)
        .args(["-v", "error", "-nostdin", "-y"])
        .args(args)
        .status();
    assert!(status.unwrap().success(), "{args:?}");
}

/// Stereo, then 5.1, then stereo, all at 384 kbit/s, as an AC-3 file in `dir`, and a PAL recording of it (MPEG-2 pictures
/// that a DVD takes as they are).
fn recording(ffmpeg: &Path, dir: &Path) -> (PathBuf, PathBuf) {
    let mut bytes = Vec::new();
    for (number, channels) in ["2", "6", "2"].into_iter().enumerate() {
        let part = dir.join(format!("part{number}.ac3"));
        let tone = format!("sine=f=400:r=48000:d={PART}");
        let out = part.to_str().unwrap();
        run(
            ffmpeg,
            &[
                "-f", "lavfi", "-i", &tone, "-ac", channels, "-b:a", "384k", "-c:a", "ac3", "-f",
                "ac3", out,
            ],
        );
        bytes.extend(std::fs::read(&part).unwrap());
    }
    let sound = dir.join("changes.ac3");
    std::fs::write(&sound, bytes).unwrap();
    let picture = format!("testsrc2=s=720x576:r=25:d={}", 3.0 * PART);
    let path = dir.join("changes.ts");
    let coded = "-map 0:v -map 1:a -c:a copy -c:v mpeg2video -b:v 6M -maxrate 8M -bufsize 1835k -g 1 -bf 0 -aspect 4:3";
    let mut args = vec!["-f", "lavfi", "-i", &picture, "-i", sound.to_str().unwrap()];
    args.extend(coded.split(' '));
    args.extend(["-f", "mpegts", path.to_str().unwrap()]);
    run(ffmpeg, &args);
    (path, sound)
}

/// The status and `"soundReason"` of each asset.
fn reasons(session: &mut Session) -> Vec<(String, Value)> {
    let found = session
        .execute("asset.transcodeStatus", &json!({}))
        .unwrap();
    let assets = found["assets"].as_array().unwrap();
    (assets.iter())
        .map(|entry| {
            (
                entry["status"].as_str().unwrap().to_owned(),
                entry["soundReason"].clone(),
            )
        })
        .collect()
}

#[test]
fn the_dolby_digital_that_changes_is_said_to_be_converted() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("changing-ac3-reason").unwrap();
    let (path, sound) = recording(&ffmpeg, &dir);
    let mut session = Session::new();
    let _ = session
        .execute("disc.setStandard", &json!({ "standard": "pal" }))
        .unwrap();
    let video = session
        .execute("asset.import", &json!({ "path": path }))
        .unwrap()["asset"]
        .clone();
    let timeline = session
        .execute("timeline.create", &json!({ "asset": video }))
        .unwrap()["timeline"]
        .clone();
    let changes = json!({
        "code": "dolbyDigitalChanges",
        "message": "its Dolby Digital changes from 2.0 channels at 384 kbit/s and 48000 Hz to 5.1 channels at 384 kbit/s \
                    and 48000 Hz at 00:00:01:23 of the file: it is converted into one form",
        "timecode": "00:00:01:23",
        "from": { "channels": "2.0", "kbps": 384, "sampleRate": 48_000 },
        "to": { "channels": "5.1", "kbps": 384, "sampleRate": 48_000 },
    });
    assert_eq!(
        reasons(&mut session),
        [("unneeded".to_owned(), changes.clone())]
    );
    // A title of its first part alone: nothing to say.
    let _ = session
        .execute(
            "timeline.trimVideo",
            &json!({ "timeline": timeline, "clip": 0, "edge": "out", "timecode": "00:00:01:10" }),
        )
        .unwrap();
    assert_eq!(
        reasons(&mut session),
        [("unneeded".to_owned(), Value::Null)]
    );
    // The AC-3 file, on an audio track: converted.
    let audio = session
        .execute("asset.import", &json!({ "path": sound }))
        .unwrap()["asset"]
        .clone();
    let _ = session
        .execute(
            "timeline.addAudioTrack",
            &json!({ "timeline": timeline, "asset": audio }),
        )
        .unwrap();
    let found = reasons(&mut session);
    assert_eq!(found[1], ("untranscoded".to_owned(), changes), "{found:?}");
}
