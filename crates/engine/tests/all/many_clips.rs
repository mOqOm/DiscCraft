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
    stream_of(30)
}

/// An NTSC elementary stream of `frames` frames, a GOP every half second.
fn stream_of(frames: u8) -> Vec<u8> {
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
    for frame in 0..frames {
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

/// What an edit asks: how many walks through the clips, and how many times the system is asked whether a file has
/// changed (a stat).
fn edited(session: &mut Session, id: &str, params: &Value) -> (u64, u64) {
    let (walks, stats) = (
        disccraft_dvd::clip_walks(),
        disccraft_transcode::file_stats(),
    );
    let answer = session.execute(id, params);
    assert!(answer.is_ok(), "{id} {params}: {answer:?}");
    (
        disccraft_dvd::clip_walks() - walks,
        disccraft_transcode::file_stats() - stats,
    )
}

/// M6.1610: a clip trimmed or moved, or a chapter moved or added, on a timeline of many clips, each of a file of its own,
/// with a chapter at each join (as the clips appended put them), asks of each file once. The chapters such an edit leaves
/// in a clip used as it is go to its GOPs, and each of them asked again of every clip of the timeline, which went through
/// all the clips of the project for each (a second for a trim of six timelines of 60 clips and 60 chapters); and each
/// question of a file asked the system again whether it had changed (some 2,500 times for a trim of the same timelines of
/// 60 files). The walks and the questions are counted, not timed.
#[test]
fn an_edit_among_many_clips_asks_of_each_file_once() {
    let dir = TempDir::new("many-clips-edited").unwrap();
    let mut counted = Vec::new();
    for clips in [4, 24] {
        let mut session = Session::new();
        let mut assets = Vec::new();
        for clip in 0..clips {
            let path = dir.join(format!("clip{clips}-{clip}.m2v"));
            std::fs::write(&path, stream()).unwrap();
            let answer = session
                .execute("asset.import", &json!({ "path": path }))
                .unwrap();
            assets.push(answer["asset"].clone());
        }
        let timeline = session
            .execute("timeline.create", &json!({ "asset": assets[0] }))
            .unwrap()["timeline"]
            .clone();
        for asset in &assets[1..] {
            let _ = session
                .execute(
                    "timeline.appendVideo",
                    &json!({ "timeline": timeline, "asset": asset }),
                )
                .unwrap();
        }
        let chapters = session
            .project
            .timeline(disccraft_project::TimelineId(timeline.as_u64().unwrap()))
            .unwrap()
            .chapters
            .len();
        assert_eq!(chapters, clips);
        // Each clip is a second, a GOP every half second: the clip in the middle and the last one.
        let rate = session.project.settings.frame_rate();
        let tick = |frame: usize| rate.tick_of(i64::try_from(frame).unwrap()).0;
        let (middle, last) = (clips / 2, clips - 1);
        let edits = [
            (
                "timeline.trimVideo",
                json!({ "timeline": timeline, "clip": middle, "edge": "out", "time": tick(middle * 30 + 15) }),
            ),
            (
                "timeline.moveVideo",
                json!({ "timeline": timeline, "clip": last, "time": tick(last * 30 + 15) }),
            ),
            (
                "timeline.moveClips",
                json!({ "timeline": timeline, "clips": [{ "kind": "video", "clip": last }], "by": tick(15) }),
            ),
            (
                "timeline.trimClips",
                json!({ "timeline": timeline, "clips": [{ "kind": "video", "clip": last }], "edge": "out", "by": -tick(15) }),
            ),
            (
                "timeline.moveChapter",
                json!({ "timeline": timeline, "chapter": middle, "time": tick(middle * 30 + 17) }),
            ),
            (
                "timeline.addChapter",
                json!({ "timeline": timeline, "time": tick(middle * 30 + 20) }),
            ),
        ];
        let mut asked = Vec::new();
        for (id, params) in &edits {
            let (walks, stats) = edited(&mut session, id, params);
            eprintln!("{clips} clips: {id}: {walks} walks, {stats} stats");
            // Each file once.
            assert!(
                stats <= u64::try_from(clips).unwrap(),
                "{clips} clips: {id}: {stats} stats"
            );
            asked.push(walks);
            let _ = session.execute("edit.undo", &json!({})).unwrap();
        }
        counted.push(asked);
    }
    // No more walks through the clips for more clips and chapters.
    for (edit, (few, many)) in counted[0].iter().zip(&counted[1]).enumerate() {
        assert!(
            many <= few,
            "edit {edit}: {many} walks of 24 clips, {few} of 4"
        );
    }
}

/// M6.1613: another file put in the place of one among many clips (Replace Asset), each of a file of its own, asks of each
/// file once. M6.1605 read how long each timeline of the file was before and after, which asked of each clip's file four
/// times more, and each question asked the system again whether the file had changed (some 12,700 times, a third of a
/// second, for six timelines of 60 clips of 60 files). The walks and the questions are counted, not timed.
#[test]
fn a_file_put_in_the_place_of_another_among_many_clips_asks_of_each_file_once() {
    let dir = TempDir::new("many-clips-replaced").unwrap();
    let short = dir.join("short.m2v");
    std::fs::write(&short, stream_of(15)).unwrap();
    let mut counted = Vec::new();
    for clips in [4, 24] {
        let mut session = Session::new();
        let (mut assets, mut paths) = (Vec::new(), Vec::new());
        for clip in 0..clips {
            let path = dir.join(format!("clip{clips}-{clip}.m2v"));
            std::fs::write(&path, stream()).unwrap();
            let answer = session
                .execute("asset.import", &json!({ "path": path }))
                .unwrap();
            assets.push(answer["asset"].clone());
            paths.push(path);
        }
        let timeline = session
            .execute("timeline.create", &json!({ "asset": assets[0] }))
            .unwrap()["timeline"]
            .clone();
        for asset in &assets[1..] {
            let _ = session
                .execute(
                    "timeline.appendVideo",
                    &json!({ "timeline": timeline, "asset": asset }),
                )
                .unwrap();
        }
        // The file on two timelines.
        let _ = session
            .execute(
                "project.duplicate",
                &json!({ "kind": "timeline", "id": timeline }),
            )
            .unwrap();
        assert_eq!(session.project.timelines.len(), 2);
        let mut asked = Vec::new();
        // The clip in the middle and the last one, of the shorter file and then of their own again.
        for clip in [clips / 2, clips - 1] {
            for path in [&short, &paths[clip]] {
                let params = json!({ "asset": assets[clip], "path": path });
                let (walks, stats) = edited(&mut session, "asset.setPath", &params);
                eprintln!("{clips} clips: clip {clip} of {path:?}: {walks} walks, {stats} stats");
                // Each file once: the clips' and the shorter one.
                assert!(
                    stats <= u64::try_from(clips + 1).unwrap(),
                    "{clips} clips: clip {clip} of {path:?}: {stats} stats"
                );
                asked.push(walks);
            }
        }
        counted.push(asked);
    }
    // No more walks through the clips for more clips.
    for (edit, (few, many)) in counted[0].iter().zip(&counted[1]).enumerate() {
        assert!(
            many <= few,
            "edit {edit}: {many} walks of 24 clips, {few} of 4"
        );
    }
}

/// M6.1641: a DVD or a Blu-ray quality preset given to a file among many clips, each of a file of its own, on a
/// timeline with a poster frame, or taken from it, asks of each file once. How long the timeline is is read after the
/// edit (M6.1606: a poster frame past its end goes), and each question about a file asked the system again whether it
/// had changed (167 times here, and 0.12 to 0.15 seconds for six timelines of 60 clips of 60 files with poster frames).
/// The questions are counted, not timed.
#[test]
fn a_preset_given_among_many_clips_asks_of_each_file_once() {
    let dir = TempDir::new("many-clips-preset").unwrap();
    let clips = 24;
    for kind in ["dvd", "bluRay"] {
        let mut session = Session::new();
        let _ = session
            .execute("disc.setKind", &json!({ "kind": kind }))
            .unwrap();
        let mut assets = Vec::new();
        for clip in 0..clips {
            let path = dir.join(format!("{kind}-{clip}.m2v"));
            std::fs::write(&path, stream()).unwrap();
            let answer = session
                .execute("asset.import", &json!({ "path": path }))
                .unwrap();
            assets.push(answer["asset"].clone());
        }
        let timeline = session
            .execute("timeline.create", &json!({ "asset": assets[0] }))
            .unwrap()["timeline"]
            .clone();
        for asset in &assets[1..] {
            let _ = session
                .execute(
                    "timeline.appendVideo",
                    &json!({ "timeline": timeline, "asset": asset }),
                )
                .unwrap();
        }
        let rate = session.project.settings.frame_rate();
        let _ = session
            .execute(
                "timeline.setPosterFrame",
                &json!({ "timeline": timeline, "chapter": 0, "time": rate.tick_of(5).0 }),
            )
            .unwrap();
        let middle = &assets[clips / 2];
        let (id, kbps) = if kind == "dvd" {
            (
                "asset.setTranscode",
                json!({ "asset": middle, "kbps": 4000 }),
            )
        } else {
            (
                "asset.setBlurayTranscode",
                json!({ "asset": middle, "kbps": 9000, "maxKbps": 11000 }),
            )
        };
        for params in [kbps, json!({ "asset": middle, "kbps": null })] {
            let (walks, stats) = edited(&mut session, id, &params);
            eprintln!("{kind}: {id} {params}: {walks} walks, {stats} stats");
            assert!(
                stats <= u64::try_from(clips).unwrap(),
                "{kind}: {id} {params}: {stats} stats"
            );
        }
    }
}
