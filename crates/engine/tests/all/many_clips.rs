//! M6.1243: a timeline of more clips than DiscCraft makes (a project written by hand) is checked, sized and laid out in
//! time that grows with its clips, not with their square: what each file's clips make of it was found again for every
//! clip, going through all the clips each time (3,000 clips: 14 seconds for the project check and as much for the disc's
//! size). The walks through the clips are counted, not timed.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use disccraft_engine::Session;
use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
use disccraft_mpeg2venc::{Frame420, Standard};
use disccraft_test_support::TempDir;
use serde_json::{Value, json};

/// An NTSC elementary stream of a second, a GOP every half second.
fn stream() -> Vec<u8> {
    let mut encoder = Encoder::new(EncoderConfig {
        standard: Standard::Ntsc,
        gop_size: 15,
        bitrate: 2_000_000,
        max_bitrate: 8_000_000,
        wide: false,
        format: Format::Sd,
        pulldown: false,
    })
    .unwrap();
    let mut stream = Vec::new();
    for frame in 0..30_u8 {
        stream.extend(
            encoder
                .encode_frame(&Frame420 {
                    width: 720,
                    height: 480,
                    y: vec![40 + frame; 720 * 480],
                    cb: vec![128; 360 * 240],
                    cr: vec![128; 360 * 240],
                })
                .unwrap(),
        );
    }
    stream.extend(encoder.finish());
    stream
}

/// A disc of `kind` with a title of `clips` clips of the video at `path`, and the title.
fn title(path: &std::path::Path, kind: &str, clips: usize) -> (Session, Value) {
    let mut session = Session::new();
    let _ = session
        .execute("disc.setKind", &json!({ "kind": kind }))
        .unwrap();
    let asset = session
        .execute("asset.import", &json!({ "path": path }))
        .unwrap()["asset"]
        .clone();
    let timeline = session
        .execute("timeline.create", &json!({ "asset": asset }))
        .unwrap()["timeline"]
        .clone();
    let _ = session
        .execute(
            "nav.setFirstPlay",
            &json!({ "target": { "timeline": timeline } }),
        )
        .unwrap();
    // (As a file written by hand has them: DiscCraft adds no more than 99.)
    let id = disccraft_project::TimelineId(timeline.as_u64().unwrap());
    let video = disccraft_project::AssetId(asset.as_u64().unwrap());
    session.project.timeline_mut(id).unwrap().more_video = vec![video; clips - 1];
    (session, timeline)
}

/// What the panels ask of the title's project, and how many walks through its clips that took.
fn asked(session: &mut Session, timeline: &Value) -> (Vec<Value>, u64) {
    let before = disccraft_dvd::clip_walks();
    let answers = [
        ("project.check", json!({})),
        ("disc.usage", json!({})),
        ("timeline.clips", json!({ "timeline": timeline })),
    ]
    .into_iter()
    .map(|(id, params)| session.execute(id, &params).unwrap())
    .collect();
    (answers, disccraft_dvd::clip_walks() - before)
}

#[test]
fn many_clips_are_not_each_asked_of_all_the_others() {
    let dir = TempDir::new("many-clips").unwrap();
    let path = dir.join("second.m2v");
    std::fs::write(&path, stream()).unwrap();
    for kind in ["dvd", "bluRay"] {
        let (mut few, timeline) = title(&path, kind, 10);
        let (answers, walks) = asked(&mut few, &timeline);
        let (mut many, timeline) = title(&path, kind, 300);
        let (more_answers, more_walks) = asked(&mut many, &timeline);
        eprintln!("{kind}: {walks} walks of 10 clips, {more_walks} of 300");
        // The same questions, of more clips.
        assert_eq!(answers[0]["errors"], more_answers[0]["errors"], "{kind}");
        let clips = more_answers[2]["clips"].as_array().unwrap();
        assert_eq!(clips.len(), 300, "{kind}");
        assert!(
            more_walks <= walks,
            "{kind}: {more_walks} walks of 300 clips, {walks} of 10"
        );
    }
}
