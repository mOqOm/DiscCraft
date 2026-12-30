//! M6.1033: MPEG-2 with GOPs longer than a DVD allows is converted for one, and every command takes it so: its clips
//! are cut and its chapters put on any frame (M6.1652: its chapters go to its GOPs all the same, as Encore CS6 puts
//! those of an MPEG-2 file that is converted, docs/encore-behavior.md 9.150). Once those GOPs no longer play, it goes
//! there as it is, cut at its GOPs.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use disccraft_engine::Session;
use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
use disccraft_mpeg2venc::{Frame420, Standard};
use disccraft_test_support::TempDir;
use serde_json::{Value, json};

/// The ticks of a frame of 29.97 a second.
const FRAME: i64 = 254_016_000_000 * 1001 / 30_000;

/// An NTSC elementary stream with GOPs of `gops` flat pictures. (The encoder starts one after as many as a DVD allows, so
/// its pictures are put together here.)
fn stream(gops: &[usize]) -> Vec<u8> {
    let frame = Frame420 {
        width: 720,
        height: 480,
        y: vec![100; 720 * 480],
        cb: vec![128; 360 * 240],
        cr: vec![128; 360 * 240],
    };
    let mut encoder = Encoder::new(EncoderConfig {
        standard: Standard::Ntsc,
        gop_size: 2,
        bitrate: 4_000_000,
        max_bitrate: 8_000_000,
        wide: false,
        format: Format::Sd,
        pulldown: false,
    })
    .unwrap();
    let pictures: Vec<Vec<u8>> = (0..4)
        .map(|_| encoder.encode_frame(&frame).unwrap())
        .collect();
    let mut stream = Vec::new();
    for place in gops.iter().flat_map(|length| 0..*length) {
        let mut picture = pictures[2 + place.min(1)].clone();
        // The picture header's temporal_reference: 10 bits behind its start code.
        let start = picture.windows(4).position(|code| code == [0, 0, 1, 0]);
        let header = start.unwrap() + 4;
        picture[header] = u8::try_from(place >> 2).unwrap();
        picture[header + 1] =
            (picture[header + 1] & 0x3F) | (u8::try_from(place & 3).unwrap() << 6);
        stream.extend(picture);
    }
    stream.extend([0, 0, 1, 0xB7]);
    stream
}

/// A DVD with a title of the file `gops` makes, and its asset and timeline.
fn title(dir: &TempDir, gops: &[usize]) -> (Session, Value, Value) {
    let path = dir.join(format!("{}.m2v", gops.len()));
    std::fs::write(&path, stream(gops)).unwrap();
    let mut session = Session::new();
    let asset = session
        .execute("asset.import", &json!({"path": path.to_string_lossy()}))
        .unwrap()["asset"]
        .clone();
    let timeline = session
        .execute("timeline.create", &json!({ "asset": asset }))
        .unwrap()["timeline"]
        .clone();
    (session, asset, timeline)
}

/// Trims the title's clip at `frame` of the timeline; the frames of the file it then plays from and up to.
fn trim(session: &mut Session, timeline: &Value, edge: &str, frame: i64) -> (i64, Option<i64>) {
    let cut = session
        .execute(
            "timeline.trimVideo",
            &json!({"timeline": timeline, "clip": 0, "edge": edge, "time": frame * FRAME}),
        )
        .unwrap();
    (cut["start"].as_i64().unwrap(), cut["end"].as_i64())
}

/// The state of the title's video for a DVD, and why it is converted.
fn status(session: &mut Session) -> (String, Value) {
    let found = session.execute("asset.transcodeStatus", &json!({}));
    let found = found.unwrap()["assets"][0].clone();
    assert_eq!(found["fitsDvd"], json!(found["dvdReason"].is_null()));
    (
        found["status"].as_str().unwrap().to_owned(),
        found["dvdReason"].clone(),
    )
}

/// The codes and messages of the project check.
fn problems(session: &mut Session) -> Vec<(String, String)> {
    let found = session.execute("project.check", &json!({})).unwrap();
    let found = found["problems"].as_array().unwrap().iter();
    let text = |value: &Value| value.as_str().unwrap().to_owned();
    found
        .map(|problem| (text(&problem["code"]), text(&problem["message"])))
        .collect()
}

#[test]
fn a_video_with_a_long_gop_is_cut_on_any_frame_until_that_gop_is_left_out() {
    let dir = TempDir::new("engine-long-gops").unwrap();
    // The GOPs start on frames 0, 15, 30, 45, 60 and 75; the last is of 40 frames: too much of the video to be converted
    // alone (M6.1122).
    let (mut session, _, timeline) = title(&dir, &[15, 15, 15, 15, 15, 40]);
    let (state, reason) = status(&mut session);
    assert_eq!(state, "untranscoded");
    assert_eq!(
        (&reason["code"], &reason["frames"], &reason["most"]),
        (&json!("longGop"), &json!(40), &json!(18))
    );
    assert_eq!(reason["timecode"], "00;00;02;15");
    let told = "has a GOP of 40 frames at frame 75, more than the 18 a DVD allows, and is converted for it";
    let mut found = problems(&mut session);
    found.retain(|(code, _)| code == "longGop");
    assert_eq!(found.len(), 1);
    assert!(found[0].1.ends_with(told), "{found:?}");
    // A trim that leaves the long GOP in (more than half of it) stays where it is put. M6.1652: a chapter goes to a GOP
    // of the file all the same (it stayed on frame 50), as in Encore CS6.
    let chapter = session
        .execute(
            "timeline.addChapter",
            &json!({"timeline": timeline, "time": 50 * FRAME}),
        )
        .unwrap();
    assert_eq!(chapter["timecode"], "00;00;01;15");
    assert_eq!(trim(&mut session, &timeline, "out", 110), (0, Some(110)));
    assert_eq!(status(&mut session).1["code"], "longGop");
    // Without it the file goes on the disc as it is: the cut goes to the nearest GOP, and the next one too.
    assert_eq!(trim(&mut session, &timeline, "out", 72), (0, Some(75)));
    assert_eq!(status(&mut session), ("unneeded".to_owned(), Value::Null));
    assert_eq!(trim(&mut session, &timeline, "in", 17), (15, Some(75)));
    let chapter = session
        .execute(
            "timeline.addChapter",
            &json!({"timeline": timeline, "time": 20 * FRAME}),
        )
        .unwrap();
    assert_eq!(chapter["timecode"], "00;00;00;15");
    // Taken in again, it is converted again. (M6.1307: the clip stays where it is on the timeline when its head is
    // trimmed, so the timeline's frames are the file's.)
    assert_eq!(trim(&mut session, &timeline, "out", 108), (15, Some(108)));
    assert_eq!(status(&mut session).0, "untranscoded");
    // Cut on a frame inside a GOP meanwhile, it stays so without the long one: the build would refuse the cut.
    assert_eq!(trim(&mut session, &timeline, "in", 20), (20, Some(108)));
    assert_eq!(trim(&mut session, &timeline, "out", 58), (20, Some(58)));
    let (state, reason) = status(&mut session);
    assert_eq!(
        (state.as_str(), &reason["code"]),
        ("untranscoded", &json!("cut"))
    );
    let found = problems(&mut session);
    let told = |code: &str| found.iter().any(|problem| problem.0 == code);
    assert!(!told("trimNotAtGop") && !told("longGop"), "{found:?}");
}

/// M6.1122: a GOP that is too long among many others is converted alone. The rest goes on the disc as it is: it is cut, and
/// has its chapters, at its GOPs, and on any frame of the one that is converted.
#[test]
fn a_long_gop_among_others_is_converted_alone() {
    let dir = TempDir::new("engine-one-long-gop").unwrap();
    // The GOPs start on frames 0, 15, 30, 45, 70, 85, 100 and 115.
    let (mut session, _, timeline) = title(&dir, &[15, 15, 15, 25, 15, 15, 15, 15]);
    assert_eq!(status(&mut session), ("unneeded".to_owned(), Value::Null));
    let mut chapter = |frame: i64| {
        let set = session.execute(
            "timeline.addChapter",
            &json!({"timeline": timeline, "time": frame * FRAME}),
        );
        set.unwrap()["timecode"].clone()
    };
    assert_eq!(chapter(20), "00;00;00;15");
    assert_eq!(chapter(52), "00;00;01;22");
    assert_eq!(chapter(69), "00;00;02;09");
    assert_eq!(chapter(75), "00;00;02;10");
    assert_eq!(status(&mut session), ("unneeded".to_owned(), Value::Null));
    assert_eq!(trim(&mut session, &timeline, "in", 17), (15, None));
    // As much of the clip as that is too much for it: the whole is converted. (M6.1307: the clip stays where it is on the
    // timeline when its head is trimmed, so the timeline's frames are the file's.)
    assert_eq!(trim(&mut session, &timeline, "out", 61), (15, Some(61)));
    assert_eq!(status(&mut session).0, "untranscoded");
    assert_eq!(trim(&mut session, &timeline, "out", 52), (15, Some(52)));
    assert_eq!(status(&mut session), ("unneeded".to_owned(), Value::Null));
    let found = problems(&mut session);
    let told = |code: &str| found.iter().any(|problem| problem.0 == code);
    assert!(!told("trimNotAtGop") && !told("longGop"), "{found:?}");
}

#[test]
fn a_video_within_the_limits_is_cut_at_its_gops_as_before() {
    let dir = TempDir::new("engine-short-gops").unwrap();
    let (mut session, _, timeline) = title(&dir, &[15, 18, 18, 18, 18]);
    assert_eq!(status(&mut session), ("unneeded".to_owned(), Value::Null));
    assert_eq!(trim(&mut session, &timeline, "out", 60), (0, Some(51)));
    assert_eq!(trim(&mut session, &timeline, "in", 13), (15, Some(51)));
}

/// Where `a` and `b` first differ, if they do.
fn differ(a: &Value, b: &Value, at: &str) -> Option<String> {
    match (a, b) {
        (Value::Object(one), Value::Object(other)) => {
            one.keys().chain(other.keys()).find_map(|key| {
                let (one, other) = (one.get(key), other.get(key));
                let (one, other) = (one.unwrap_or(&Value::Null), other.unwrap_or(&Value::Null));
                differ(one, other, &format!("{at}.{key}"))
            })
        }
        (Value::Array(one), Value::Array(other)) if one.len() == other.len() => one
            .iter()
            .zip(other)
            .enumerate()
            .find_map(|(place, (one, other))| differ(one, other, &format!("{at}[{place}]"))),
        _ => (a != b).then(|| format!("{at}: {a} and {b}")),
    }
}

/// What the panels ask of `session`'s project, with the project.
fn looked_at(session: &mut Session, timeline: &Value) -> Value {
    let mut asked: serde_json::Map<String, Value> = [
        ("timeline.clips", json!({ "timeline": timeline })),
        ("disc.usage", json!({})),
        ("project.check", json!({})),
        ("asset.transcodeStatus", json!({})),
    ]
    .into_iter()
    .map(|(id, params)| (id.to_owned(), session.execute(id, &params).unwrap()))
    .collect();
    let project = serde_json::to_value(&session.project).unwrap();
    asked.insert("project".to_owned(), project);
    Value::Object(asked)
}

/// M6.1641: what an edit finds out about the files is kept no longer than the edit, or for as long as each file stays
/// as it is: edits mixed with changes to what those answers depend on (an asset's preset, the kind of disc, the
/// standard) and with a file changed between two of them make what the same edit makes of the same project in a session
/// that saw nothing of what came before. (Each edit looks at each file once, M6.1610; the GOPs it found of a file
/// changed while it looked were kept for the file as it was afterwards, and so the next edits took them for its own.)
#[test]
fn edits_among_changes_make_what_they_make_in_a_new_session() {
    enum Step {
        Edit(&'static str, Value),
        File(Vec<usize>),
    }
    let dir = TempDir::new("engine-long-gops-order").unwrap();
    // The GOPs start on frames 0, 15, 30, 45, 60 and 75; the last is of 40 frames.
    let (long, short) = (dir.join("long.m2v"), dir.join("short.m2v"));
    std::fs::write(&long, stream(&[15, 15, 15, 15, 15, 40])).unwrap();
    std::fs::write(&short, stream(&[15; 6])).unwrap();
    let mut session = Session::new();
    let mut import = |path: &std::path::Path| {
        let imported = session.execute("asset.import", &json!({"path": path.to_string_lossy()}));
        imported.unwrap()["asset"].clone()
    };
    let (asset, other) = (import(&long), import(&short));
    let timeline = session
        .execute("timeline.create", &json!({ "asset": asset }))
        .unwrap()["timeline"]
        .clone();
    let _ = session
        .execute(
            "timeline.appendVideo",
            &json!({ "timeline": timeline, "asset": other }),
        )
        .unwrap();
    let trim = |edge: &str, frame: i64| {
        let params = json!({"timeline": timeline, "clip": 0, "edge": edge, "time": frame * FRAME});
        Step::Edit("timeline.trimVideo", params)
    };
    let preset = |id: &'static str, kbps: Value| {
        let params = json!({ "asset": asset, "kbps": kbps, "maxKbps": kbps });
        Step::Edit(id, params)
    };
    let set = |id: &'static str, params: Value| Step::Edit(id, params);
    let steps = [
        // Left out, the long GOP goes as it is: the cut goes to the nearest GOP.
        trim("out", 72),
        trim("out", 110),
        // A preset converts the file: a cut on any frame.
        preset("asset.setTranscode", json!(4000)),
        trim("out", 72),
        set(
            "timeline.addChapter",
            json!({"timeline": timeline, "time": 20 * FRAME}),
        ),
        preset("asset.setTranscode", Value::Null),
        trim("out", 100),
        set("disc.setKind", json!({ "kind": "bluRay" })),
        trim("out", 72),
        preset("asset.setBlurayTranscode", json!(11000)),
        trim("out", 60),
        preset("asset.setBlurayTranscode", Value::Null),
        set("disc.setKind", json!({ "kind": "dvd" })),
        trim("out", 110),
        // A file of the other standard is converted.
        set("disc.setStandard", json!({ "standard": "pal" })),
        trim("out", 72),
        set("disc.setStandard", json!({ "standard": "ntsc" })),
        trim("out", 110),
        // The file without its long GOP: cut at its GOPs.
        Step::File(vec![15; 8]),
        trim("out", 110),
        set(
            "timeline.moveClips",
            json!({"timeline": timeline, "clips": [{ "kind": "video", "clip": 1 }], "by": 15 * FRAME}),
        ),
        // And with it again.
        Step::File(vec![15, 15, 15, 15, 15, 40, 15]),
        set(
            "timeline.trimClips",
            json!({"timeline": timeline, "clips": [{ "kind": "video", "clip": 0 }], "edge": "out", "by": -5 * FRAME}),
        ),
        trim("out", 108),
    ];
    let mut ends = Vec::new();
    for (place, step) in steps.into_iter().enumerate() {
        let (id, params) = match step {
            Step::Edit(id, params) => (id, params),
            Step::File(gops) => {
                std::fs::write(&long, stream(&gops)).unwrap();
                continue;
            }
        };
        let mut new = Session::of(session.project.clone(), None);
        let (made, made_anew) = (session.execute(id, &params), new.execute(id, &params));
        assert_eq!(made, made_anew, "step {place}: {id} {params}");
        if id == "timeline.trimVideo" {
            ends.push(made.unwrap()["end"].clone());
        }
        let (found, found_anew) = (
            looked_at(&mut session, &timeline),
            looked_at(&mut new, &timeline),
        );
        let differs = differ(&found, &found_anew, "");
        assert!(
            differs.is_none(),
            "step {place}: {id} {params}: {differs:?}"
        );
    }
    // The steps did what they were for: the long GOP left out and in, the presets, the other standard, the file
    // changed.
    assert_eq!(ends[..4], [json!(75), json!(110), json!(72), json!(100)]);
    assert_eq!(ends[9..], [json!(105), json!(108)]);
}
