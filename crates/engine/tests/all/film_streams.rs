//! M6.812: an MPEG-2 file that goes on the disc as it is is as long on the timeline as its pictures are shown, not as many
//! frames as it has pictures: film with soft pulldown (a film DVD's VOB) has four pictures in five frames, and video of
//! 59.94 pictures a second two in one. A file whose video is converted has no GOPs of the disc's at all. M6.1199: and
//! it is as long converted.

#![allow(clippy::unwrap_used, clippy::expect_used)]

use disccraft_engine::Session;
use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format, FrameRate, GopStart};
use disccraft_mpeg2venc::{Frame420, Standard};
use disccraft_psmux::{es, mux, sink::MemorySink};
use disccraft_test_support::TempDir;
use serde_json::{Value, json};

/// The ticks of a frame of 29.97 a second.
const FRAME: i64 = 254_016_000_000 * 1001 / 30_000;

/// An elementary stream of `pictures` flat pictures, a GOP every `gop_size`.
fn stream(
    (standard, format, pulldown): (Standard, Format, bool),
    pictures: usize,
    gop_size: u16,
) -> Vec<u8> {
    let mut encoder = Encoder::new(EncoderConfig {
        standard,
        gop_size,
        bitrate: 6_000_000,
        max_bitrate: 8_000_000,
        wide: format != Format::Sd,
        format,
        pulldown,
    })
    .unwrap();
    let (width, height): (u16, u16) = match (format, standard) {
        (Format::Hd720, _) => (1280, 720),
        (_, Standard::Pal) => (720, 576),
        _ => (720, 480),
    };
    if format == Format::Hd720 {
        encoder.set_progressive(FrameRate::Fps59_94).unwrap();
    }
    let luma = usize::from(width) * usize::from(height);
    let frame = Frame420 {
        width,
        height,
        y: vec![100; luma],
        cb: vec![128; luma / 4],
        cr: vec![128; luma / 4],
    };
    let mut stream = Vec::new();
    for _ in 0..pictures {
        stream.extend(encoder.encode_frame(&frame).unwrap());
    }
    stream.extend(encoder.finish());
    stream
}

/// `video`, an elementary stream, in a program stream as a DVD holds it (each picture with its time).
fn program_stream(video: &[u8]) -> Vec<u8> {
    let parsed = es::mpeg2v::parse_video(video, 8_100_000).unwrap();
    let mut out = MemorySink::default();
    mux::mux_vobs(
        &mux::MuxInput {
            video: &parsed,
            video_data: &video.to_vec(),
            audio: Vec::new(),
            audio_start_pts: parsed.pictures[0].pts,
            subpictures: Vec::new(),
            cell_starts: vec![0],
            vob_id: 1,
            ntsc: true,
        },
        &mut out,
    )
    .unwrap();
    out.sectors.concat()
}

/// An elementary stream of film that starts with an open GOP: 36 pictures in open GOPs of 12, with two B pictures
/// between the others, from the second GOP on. Its first two pictures are shown before its first I picture, for five
/// fields.
fn opening_film() -> Vec<u8> {
    let mut encoder = Encoder::new(EncoderConfig {
        standard: Standard::Ntsc,
        gop_size: 12,
        bitrate: 6_000_000,
        max_bitrate: 8_000_000,
        wide: false,
        format: Format::Sd,
        pulldown: true,
    })
    .unwrap();
    encoder.set_b_frames(2);
    encoder.set_open_gops(true);
    let frame = |luma: u8| Frame420 {
        width: 720,
        height: 480,
        y: vec![luma; 720 * 480],
        cb: vec![128; 360 * 240],
        cr: vec![128; 360 * 240],
    };
    let mut pictures = Vec::new();
    for index in 0..36_u8 {
        let start = match index {
            0 => GopStart::Closed,
            _ if index % 12 == 0 => GopStart::Open,
            _ => GopStart::Continue,
        };
        pictures.extend(encoder.push(&frame(40 + index * 4), start).unwrap());
    }
    pictures.extend(encoder.flush().unwrap());
    let second = pictures
        .iter()
        .skip(1)
        .position(|picture| picture.gop_start)
        .unwrap()
        + 1;
    let mut stream: Vec<u8> = pictures[second..]
        .iter()
        .flat_map(|picture| picture.data.clone())
        .collect();
    assert_eq!(
        &stream[..4],
        [0, 0, 1, 0xB3],
        "a GOP starts with a sequence header"
    );
    stream.extend(encoder.finish());
    stream
}

/// A timeline of the file on a new disc, and what runs its commands.
fn timeline_of(session: &mut Session, setup: &[(&str, Value)], path: &std::path::Path) -> Value {
    for (command, params) in setup {
        let _ = session.execute(command, params).unwrap();
    }
    let path = json!({"path": path.to_string_lossy()});
    let asset = session.execute("asset.import", &path).unwrap()["asset"].clone();
    session
        .execute("timeline.create", &json!({ "asset": asset }))
        .unwrap()["timeline"]
        .clone()
}

/// The frame of the timeline a chapter asked for at `frame` goes to, and how many frames the timeline has.
fn chapter_and_length(session: &mut Session, timeline: &Value, frame: i64) -> (i64, i64) {
    let mut run = |command: &str, params: Value| session.execute(command, &params).unwrap();
    let clips = run("timeline.clips", json!({ "timeline": timeline }));
    let chapter = run(
        "timeline.addChapter",
        json!({"timeline": timeline, "time": frame * FRAME}),
    );
    let of = |ticks: &Value| (ticks.as_i64().unwrap() + FRAME / 2) / FRAME;
    (of(&chapter["time"]), of(&clips["duration"]))
}

#[test]
fn film_is_as_long_as_it_is_shown() {
    let dir = TempDir::new("film-streams").unwrap();
    let path = dir.join("film.m2v");
    // 48 pictures in 60 frames, a GOP every 15.
    std::fs::write(&path, stream((Standard::Ntsc, Format::Sd, true), 48, 12)).unwrap();
    let mut session = Session::new();
    let new = [("file.new", json!({"kind": "dvd", "standard": "ntsc"}))];
    let timeline = timeline_of(&mut session, &new, &path);
    assert_eq!(chapter_and_length(&mut session, &timeline, 40), (30, 60));
    let mut trim = |edge: &str, frame: i64| {
        session
            .execute(
                "timeline.trimVideo",
                &json!({"timeline": timeline, "clip": 0, "edge": edge, "time": frame * FRAME}),
            )
            .unwrap()
    };
    assert_eq!(trim("out", 44), json!({"start": 0, "end": 45}));
    assert_eq!(trim("in", 16), json!({"start": 15, "end": 45}));
}

/// M6.1196: film cut inside a GOP while a timeline of another shape had it converted stays converted once the shapes are the
/// same: as it was, the DVD took it from the GOP nearest the cut, and everything after it was that much early. Cut at its GOPs
/// again, it goes on the disc as it is.
#[test]
fn film_cut_inside_a_gop_stays_converted() {
    let dir = TempDir::new("film-cut-inside").unwrap();
    let path = dir.join("film.m2v");
    std::fs::write(&path, stream((Standard::Ntsc, Format::Sd, true), 48, 12)).unwrap();
    let mut session = Session::new();
    let new = [("file.new", json!({"kind": "dvd", "standard": "ntsc"}))];
    let timeline = timeline_of(&mut session, &new, &path);
    let mut run = |command: &str, params: Value| session.execute(command, &params).unwrap();
    let wide = |aspect: &str| json!({"timeline": timeline, "aspect": aspect});
    let trim = |edge: &str, frame: i64| json!({"timeline": timeline, "clip": 0, "edge": edge, "time": frame * FRAME});
    let status = |found: Value| {
        let found = &found["assets"][0];
        (found["status"].clone(), found["dvdReason"]["code"].clone())
    };
    // (The GOPs start on frames 0, 15, 30 and 45 of the file's 60.)
    let _ = run("timeline.setAspect", wide("16:9"));
    assert_eq!(
        run("timeline.trimVideo", trim("out", 43)),
        json!({"start": 0, "end": 43})
    );
    assert_eq!(
        run("timeline.trimVideo", trim("in", 22)),
        json!({"start": 22, "end": 43})
    );
    let _ = run("timeline.setAspect", wide("4:3"));
    let found = run("asset.transcodeStatus", json!({}));
    assert_eq!(status(found), (json!("untranscoded"), json!("cut")));
    // Cut on a frame (30 frames of the timeline in: the file's 30th, the clip staying where it is, M6.1307) while the other
    // end is not at a GOP yet.
    assert_eq!(
        run("timeline.trimVideo", trim("in", 30)),
        json!({"start": 30, "end": 43})
    );
    let found = run("asset.transcodeStatus", json!({}));
    assert_eq!(status(found), (json!("untranscoded"), json!("cut")));
    assert_eq!(
        run("timeline.trimVideo", trim("out", 44)),
        json!({"start": 30, "end": 45})
    );
    let found = run("asset.transcodeStatus", json!({}));
    assert_eq!(status(found), (json!("unneeded"), Value::Null));
}

/// M6.1199: converted, film is as long as on a DVD that takes it as it is: as long as its pictures are shown, the last
/// one for its own fields (a timeline from the pictures' times gave it the two of the one before, of 123 fields 61
/// frames and not 62), and an elementary stream's leading pictures too (a conversion left their five fields out: 30
/// frames and not 33). A clip behind it moved when it was converted, and its chapter, which stayed, went to the next
/// GOP. So does a clip of it that is converted because it is cut inside a GOP (M6.1196), with no out point: as long as
/// it was.
#[test]
fn film_is_as_long_converted() {
    let dir = TempDir::new("film-converted").unwrap();
    let vob = dir.join("film.vob");
    std::fs::write(
        &vob,
        program_stream(&stream((Standard::Ntsc, Format::Sd, true), 49, 12)),
    )
    .unwrap();
    let opening = dir.join("opening.m2v");
    std::fs::write(&opening, opening_film()).unwrap();
    let mut files = vec![(vob.clone(), 62), (opening, 33)];
    // The same film in a transport stream, whose last picture says its fields itself.
    let ts = dir.join("film.ts");
    match disccraft_test_support::ffmpeg() {
        Some(ffmpeg) => {
            let made = std::process::Command::new(ffmpeg)
                .args(["-v", "error", "-y", "-i"])
                .arg(&vob)
                .args(["-c", "copy", "-f", "mpegts"])
                .arg(&ts)
                .status()
                .unwrap();
            assert!(made.success());
            files.push((ts, 62));
        }
        None => eprintln!("ffmpeg not found; the transport stream is skipped"),
    }
    for (path, frames) in &files {
        let frames = *frames;
        let mut session = Session::new();
        let new = [("file.new", json!({"kind": "dvd", "standard": "ntsc"}))];
        let timeline = timeline_of(&mut session, &new, path);
        let asset = *session.project.assets.keys().next().unwrap();
        let length = |session: &mut Session| {
            let mut run = |command: &str, params: Value| session.execute(command, &params).unwrap();
            let clips = run("timeline.clips", json!({ "timeline": timeline }));
            let status = run("asset.transcodeStatus", json!({}));
            let length = (clips["duration"].as_i64().unwrap() + FRAME / 2) / FRAME;
            (length, status["assets"][0]["status"].clone())
        };
        let name = path.display();
        assert_eq!(length(&mut session), (frames, json!("unneeded")), "{name}");
        let convert = json!({"asset": asset.0, "kbps": 6000});
        let _ = session.execute("asset.setTranscode", &convert).unwrap();
        assert_eq!(
            length(&mut session),
            (frames, json!("untranscoded")),
            "{name}"
        );
    }

    // Cut inside a GOP while the timeline had another shape (M6.1196): converted, as long as the part of it as it is.
    let mut session = Session::new();
    let new = [("file.new", json!({"kind": "dvd", "standard": "ntsc"}))];
    let timeline = timeline_of(&mut session, &new, &vob);
    let mut run = |command: &str, params: Value| session.execute(command, &params).unwrap();
    let wide = |aspect: &str| json!({"timeline": timeline, "aspect": aspect});
    let _ = run("timeline.setAspect", wide("16:9"));
    let trim = json!({"timeline": timeline, "clip": 0, "edge": "in", "time": 22 * FRAME});
    assert_eq!(
        run("timeline.trimVideo", trim),
        json!({"start": 22, "end": null})
    );
    let _ = run("timeline.setAspect", wide("4:3"));
    let status = run("asset.transcodeStatus", json!({}));
    assert_eq!(status["assets"][0]["dvdReason"]["code"], json!("cut"));
    // (M6.1307: 22 frames of empty track in front of the clip, which stays where it was, and its 40.)
    let clips = run("timeline.clips", json!({ "timeline": timeline }));
    assert_eq!(
        (clips["duration"].as_i64().unwrap() + FRAME / 2) / FRAME,
        22 + 40
    );
}

#[test]
fn video_of_another_rate_is_as_long_as_it_is_shown() {
    let dir = TempDir::new("other-rate-streams").unwrap();
    let new = ("file.new", json!({"kind": "bluRay", "standard": "ntsc"}));
    // 59.94 pictures a second, as they are on a Blu-ray of 720p59.94: 90 pictures are 45 frames, a GOP every 15.
    let path = dir.join("fast.m2v");
    let fast = stream((Standard::Ntsc, Format::Hd720, false), 90, 30);
    std::fs::write(&path, fast).unwrap();
    let mut session = Session::new();
    let setup = [
        new.clone(),
        ("disc.setBlurayVideo", json!({"video": "720p59.94"})),
    ];
    let timeline = timeline_of(&mut session, &setup, &path);
    assert_eq!(chapter_and_length(&mut session, &timeline, 40), (30, 45));

    // 25 pictures a second, converted: two seconds are 60 frames, and a chapter stays where it is put.
    let path = dir.join("pal.m2v");
    let pal = stream((Standard::Pal, Format::Sd, false), 50, 12);
    std::fs::write(&path, pal).unwrap();
    for setup in [
        &[
            new,
            ("disc.setBlurayVideo", json!({"video": "1080p23.976"})),
        ][..],
        &[("file.new", json!({"kind": "dvd", "standard": "ntsc"}))],
    ] {
        let mut session = Session::new();
        let timeline = timeline_of(&mut session, setup, &path);
        assert_eq!(chapter_and_length(&mut session, &timeline, 40), (40, 60));
    }
}

/// `timeline.stepGop` of `timeline` from `frame`: the frame it goes to, `None` where the playhead stays.
fn gop_step(session: &mut Session, timeline: &Value, frame: i64, forward: bool) -> Option<i64> {
    let to = session
        .execute(
            "timeline.stepGop",
            &json!({"timeline": timeline, "time": frame * FRAME, "forward": forward}),
        )
        .unwrap();
    to["time"].as_i64().map(|ticks| (ticks + FRAME / 2) / FRAME)
}

/// M6.1308: Step Backward and Step Forward of the monitor with Alt held go to the previous and the next GOP, as in Encore
/// CS6: those of MPEG-2 that goes on the disc as it is, inside the clip's trim, back to where it starts. M6.1749, as
/// Encore CS6's (docs/encore-behavior.md 9.162): not forward to where it ends, and nowhere (the playhead stays) from its
/// last GOP, from the start back, past its end, in the gap in front of it, and in video converted from another rate,
/// whose GOPs are not the file's (they went to the clip's end, to the start, and stepped one frame).
#[test]
fn alt_steps_go_to_the_gops() {
    let dir = TempDir::new("gop-steps").unwrap();
    let path = dir.join("gops.m2v");
    // 45 frames, a GOP every 15.
    std::fs::write(&path, stream((Standard::Ntsc, Format::Sd, false), 45, 15)).unwrap();
    let mut session = Session::new();
    let new = [("file.new", json!({"kind": "dvd", "standard": "ntsc"}))];
    let timeline = timeline_of(&mut session, &new, &path);
    let mut step = |frame: i64, forward: bool| gop_step(&mut session, &timeline, frame, forward);
    assert_eq!(step(0, true), Some(15));
    assert_eq!(step(15, true), Some(30));
    assert_eq!(step(31, true), None);
    assert_eq!(step(45, true), None);
    assert_eq!(step(31, false), Some(30));
    assert_eq!(step(30, false), Some(15));
    assert_eq!(step(7, false), Some(0));
    assert_eq!(step(0, false), None);
    assert_eq!(step(45, false), None);
    // Trimmed at its second GOP: the file's frames 15 to 45 at 15 to 45 of the timeline, after the gap the trim leaves
    // (M6.1307, as in Encore): nothing in the gap in front of the clip, its GOPs are at 15 and 30.
    let trim = json!({"timeline": timeline, "clip": 0, "edge": "in", "time": 15 * FRAME});
    let _ = session.execute("timeline.trimVideo", &trim).unwrap();
    let mut step = |frame: i64, forward: bool| gop_step(&mut session, &timeline, frame, forward);
    assert_eq!(step(0, true), None);
    assert_eq!(step(15, true), Some(30));
    assert_eq!(step(31, true), None);
    assert_eq!(step(29, false), Some(15));

    // 25 pictures a second on an NTSC DVD: converted from another rate, so the playhead stays.
    let path = dir.join("pal.m2v");
    std::fs::write(&path, stream((Standard::Pal, Format::Sd, false), 50, 12)).unwrap();
    let mut session = Session::new();
    let timeline = timeline_of(&mut session, &new, &path);
    let to = session
        .execute(
            "timeline.stepGop",
            &json!({"timeline": timeline, "time": 20 * FRAME, "forward": true}),
        )
        .unwrap();
    assert_eq!(to, json!({"time": null}));
}

/// M6.1749: where two clips meet, as in Encore CS6 (docs/encore-behavior.md 9.162, two MPEG-2 files used as they are):
/// Step Forward with Alt goes from the last GOP of the first clip, and from the start of the second, to the second GOP of
/// the second (not to where it starts); Step Backward goes back to where the second starts, and from there to the last
/// GOP of the first. And in a file the disc converts (set to be transcoded), to the file's GOPs, as Encore's: it stepped
/// one frame.
#[test]
fn alt_steps_go_on_past_where_clips_meet() {
    let dir = TempDir::new("gop-steps-clips").unwrap();
    let path = dir.join("gops.m2v");
    // 45 frames, a GOP every 15: the clips meet at 45, their GOPs at 15, 30, 60 and 75.
    std::fs::write(&path, stream((Standard::Ntsc, Format::Sd, false), 45, 15)).unwrap();
    let mut session = Session::new();
    let new = [("file.new", json!({"kind": "dvd", "standard": "ntsc"}))];
    let timeline = timeline_of(&mut session, &new, &path);
    let asset = session
        .execute("asset.import", &json!({"path": path.to_string_lossy()}))
        .unwrap()["asset"]
        .clone();
    let _ = session
        .execute(
            "timeline.appendVideo",
            &json!({"timeline": timeline, "asset": asset}),
        )
        .unwrap();
    let mut step = |frame: i64, forward: bool| gop_step(&mut session, &timeline, frame, forward);
    let forward = [0, 30, 44, 45, 74, 75, 89, 90].map(|frame| step(frame, true));
    assert_eq!(
        forward,
        [
            Some(15),
            Some(60),
            Some(60),
            Some(60),
            Some(75),
            None,
            None,
            None
        ]
    );
    let back = [5, 45, 46, 60, 61, 90].map(|frame| step(frame, false));
    assert_eq!(
        back,
        [Some(0), Some(30), Some(45), Some(45), Some(60), None]
    );

    // Set to be transcoded: the file's GOPs all the same.
    let mut session = Session::new();
    let timeline = timeline_of(&mut session, &new, &path);
    let clips = session
        .execute("timeline.clips", &json!({"timeline": timeline}))
        .unwrap();
    let asset = clips["clips"][0]["asset"].clone();
    let _ = session
        .execute("asset.setTranscode", &json!({"asset": asset, "kbps": 4000}))
        .unwrap();
    let mut step = |frame: i64, forward: bool| gop_step(&mut session, &timeline, frame, forward);
    assert_eq!(
        [
            step(5, true),
            step(20, false),
            step(20, true),
            step(31, true)
        ],
        [Some(15), Some(15), Some(30), None]
    );
}

/// M6.1757: a chapter added `"apart"` (the window's Add Chapter Point) keeps 0.4 seconds from the other chapters (12
/// frames of NTSC, 10 of PAL), as Encore CS6 adds one (docs/encore-behavior.md 9.163). In MPEG-2 used as it is (a GOP
/// every 9 frames): on the GOP at or before where it is asked for, or on the next one when that one is nearer than that
/// to a chapter (or has one); none when the next one is too. Where it is not put on a GOP (a timeline of no video):
/// there, or 12 frames after the chapter before when nearer to it, else 12 frames before the one after when nearer to
/// that; none when that place is near another one too. Without `"apart"` (as scripts called it before), as before.
/// (Before, `"apart"` was not read: each went to the GOP at or before it, or where it was asked for.)
#[test]
fn chapters_added_apart_keep_from_the_others() {
    let dir = TempDir::new("chapters-apart").unwrap();
    let path = dir.join("gops.m2v");
    std::fs::write(&path, stream((Standard::Ntsc, Format::Sd, false), 180, 9)).unwrap();
    // The frame a chapter asked for at `frame` (of `ticks`) goes to, or the error.
    let add = |session: &mut Session, timeline: &Value, (frame, ticks): (i64, i64), apart: bool| {
        let params = json!({"timeline": timeline, "time": frame * ticks, "apart": apart});
        (session.execute("timeline.addChapter", &params))
            .map(|added| (added["time"].as_i64().unwrap() + ticks / 2) / ticks)
    };
    // Without "apart", as scripts called it before.
    let as_before = |session: &mut Session, timeline: &Value, frame: i64| {
        let params = json!({"timeline": timeline, "time": frame * FRAME});
        (session.execute("timeline.addChapter", &params))
            .map(|added| (added["time"].as_i64().unwrap() + FRAME / 2) / FRAME)
    };
    let mut session = Session::new();
    let new = [("file.new", json!({"kind": "dvd", "standard": "ntsc"}))];
    let timeline = timeline_of(&mut session, &new, &path);
    let mut on = |frame: i64, apart: bool| add(&mut session, &timeline, (frame, FRAME), apart);
    let near = Err(disccraft_engine::CHAPTER_TOO_NEAR.to_owned());
    assert_eq!(
        [
            // The GOP at or before frame 12 (9) is 9 frames after chapter 1 (at 0): the next one.
            on(12, true),
            on(54, false),
            on(63, false),
            // 72 is 9 after 63.
            on(72, true),
            // 45 is 9 before 54, and the next GOP has a chapter: none.
            on(50, true),
            // 27 is 9 after 18.
            on(30, true),
            // 90 is 9 after 81, 99 is 18 after it.
            on(95, true),
            // As before without it: 9 frames apart.
            on(140, false),
            on(141, false),
        ],
        [
            Ok(18),
            Ok(54),
            Ok(63),
            Ok(81),
            near.clone(),
            Ok(36),
            Ok(99),
            Ok(135),
            Ok(144)
        ]
    );
    // Without it, as before: on the GOP at or before it, near the others or not (the next one when that has a chapter,
    // none when that one has too).
    let taken = Err(disccraft_engine::CHAPTER_GOP_TAKEN.to_owned());
    assert_eq!(
        [12, 50, 73, 64].map(|frame| as_before(&mut session, &timeline, frame)),
        [Ok(9), Ok(45), Ok(72), taken]
    );

    // A timeline of no video, its chapters at 0, 90, 120 and 160.
    let timeline = session.execute("timeline.create", &json!({})).unwrap()["timeline"].clone();
    let mut on = |frame: i64, apart: bool| add(&mut session, &timeline, (frame, FRAME), apart);
    for frame in [90, 120, 160] {
        assert_eq!(on(frame, false), Ok(frame));
    }
    assert_eq!(
        [
            // 5 after 90: 12 after it.
            on(95, true),
            // 5 before 90: 12 before it.
            on(85, true),
            // 12 after 120.
            on(125, true),
            // 11 after 90: to 102, where one is.
            on(101, true),
            // 8 after 102: to 114, 6 before 120.
            on(110, true),
            on(165, true),
            // 12 before 78, and 66 from 0: where it is asked for.
            on(66, true),
            // 11 before 78: to 66, where one is.
            on(67, true),
            on(200, true),
        ],
        [
            Ok(102),
            Ok(78),
            Ok(132),
            near.clone(),
            near.clone(),
            Ok(172),
            Ok(66),
            near,
            Ok(200)
        ]
    );
    // Without it, where it is asked for.
    assert_eq!(as_before(&mut session, &timeline, 95), Ok(95));

    // PAL: 10 frames.
    let pal = 254_016_000_000 / 25;
    let mut session = Session::new();
    let _ = session
        .execute("file.new", &json!({"kind": "dvd", "standard": "pal"}))
        .unwrap();
    let timeline = session.execute("timeline.create", &json!({})).unwrap()["timeline"].clone();
    let mut on = |frame: i64, apart: bool| add(&mut session, &timeline, (frame, pal), apart);
    assert_eq!(
        [on(50, false), on(55, true), on(45, true), on(61, true)],
        [Ok(50), Ok(60), Ok(40), Ok(70)]
    );
}

/// M6.1763: a chapter added `"apart"` that goes 12 frames after the one before, out of the empty stretch in front of a clip
/// of MPEG-2 used as it is (or out of a clip that is transcoded) into that clip, goes on one of its GOPs, as every chapter
/// in it: the last at or before that place, or the next when that one is nearer than 12 frames. It went between them, where
/// the disc has no chapter (its build puts it on a GOP beside).
#[test]
fn a_chapter_added_apart_into_the_next_clip_goes_on_a_gop() {
    let dir = TempDir::new("chapters-apart-clips").unwrap();
    let path = dir.join("gops.m2v");
    // GOPs every 9 frames, the clip put 40 frames in: 40, 49, 58 …
    std::fs::write(&path, stream((Standard::Ntsc, Format::Sd, false), 90, 9)).unwrap();
    let mut session = Session::new();
    let new = [("file.new", json!({"kind": "dvd", "standard": "ntsc"}))];
    let timeline = timeline_of(&mut session, &new, &path);
    let gap = json!({"timeline": timeline, "clip": 0, "time": 40 * FRAME});
    let _ = session.execute("timeline.moveVideo", &gap).unwrap();
    let mut add = |frame: i64| {
        let params = json!({"timeline": timeline, "time": frame * FRAME, "apart": true});
        (session.execute("timeline.addChapter", &params))
            .map(|added| (added["time"].as_i64().unwrap() + FRAME / 2) / FRAME)
    };
    // 30 in the empty stretch; 35 is 5 after it: to 42, between the GOPs at 40 (10 after 30) and 49.
    assert_eq!([add(30), add(35)], [Ok(30), Ok(49)]);
}

/// M6.1777, as Encore CS6 adds a chapter (its Add Chapter Point, `"apart"`) in a PAL DVD and a Blu-ray Disc
/// (docs/encore-behavior.md 9.164): on a GOP, the one at or before where it is asked for, or the next when that one has a
/// chapter; then, when that is less than 0.4 seconds from a chapter, the GOP after it; none when that one has a chapter
/// or is near one too; and where there is no GOP after it, the first one stays. (The next GOP was taken only for the one
/// at or before: 25 went nowhere, as 27 is 9 frames after 18, and so did 139 below.) And the 0.4 seconds are counted in
/// the frames of the timeline's timecode: 10 of a 1080p23.976 Blu-ray's (0.417 seconds), where chapters were kept 12
/// frames of 29.97 apart (0.4004 seconds, as the TV standard's) and one put that far from another went a frame of 23.976
/// early or late; 24 of 59.94 (as before).
#[test]
fn chapters_added_apart_go_as_in_encore_at_each_rate() {
    let dir = TempDir::new("chapters-apart-rates").unwrap();
    // The frame a chapter asked for at `frame` (of `ticks`) goes to, or the error.
    let add = |session: &mut Session, timeline: &Value, (frame, ticks): (i64, i64), apart: bool| {
        let params = json!({"timeline": timeline, "time": frame * ticks, "apart": apart});
        (session.execute("timeline.addChapter", &params))
            .map(|added| (added["time"].as_i64().unwrap() + ticks / 2) / ticks)
    };
    let near = Err(disccraft_engine::CHAPTER_TOO_NEAR.to_owned());

    // PAL, 150 frames, a GOP every 9, as in Encore.
    let pal = 254_016_000_000 / 25;
    let path = dir.join("pal.m2v");
    std::fs::write(&path, stream((Standard::Pal, Format::Sd, false), 150, 9)).unwrap();
    let new = [("file.new", json!({"kind": "dvd", "standard": "pal"}))];
    let mut session = Session::new();
    let timeline = timeline_of(&mut session, &new, &path);
    let mut on = |frame: i64| add(&mut session, &timeline, (frame, pal), true);
    let gops = [12, 25, 30, 47, 64, 82, 100, 125, 116, 139].map(&mut on);
    // 135 has one, and 144, 9 after it, the last GOP: there.
    let mut session = Session::new();
    let timeline = timeline_of(&mut session, &new, &path);
    let mut on = |frame: i64, apart: bool| add(&mut session, &timeline, (frame, pal), apart);
    let last = [on(135, false), on(139, true)];

    // A Blu-ray of 1080p23.976, a timeline of no video: 10 frames of 23.976.
    let film = 254_016_000_000 * 1001 / 24_000;
    let bd = |video: &str| {
        let mut session = Session::new();
        for (command, params) in [
            ("file.new", json!({"kind": "bluRay", "standard": "ntsc"})),
            ("disc.setBlurayVideo", json!({ "video": video })),
        ] {
            let _ = session.execute(command, &params).unwrap();
        }
        let made = session.execute("timeline.create", &json!({})).unwrap();
        (session, made["timeline"].clone())
    };
    let (mut session, timeline) = bd("1080p23.976");
    let mut on = |frame: i64, apart: bool| add(&mut session, &timeline, (frame, film), apart);
    let apart_23 = [
        on(49, false),
        on(91, false),
        // 6 after 49: 10 after it (it was 58).
        on(55, true),
        // 4 before 91: 10 before it (it was 82).
        on(87, true),
        // 10 after 59: there.
        on(69, true),
        // 9 after 69.
        on(78, true),
    ];
    // 720p59.94: 24 frames of it, 12 of 29.97 (as before).
    let fast = 254_016_000_000 * 1001 / 60_000;
    let (mut session, timeline) = bd("720p59.94");
    let mut on = |frame: i64, apart: bool| add(&mut session, &timeline, (frame, fast), apart);
    let apart_59 = [on(30, false), on(50, true), on(100, true), on(101, true)];

    // MPEG-2 of 1080p23.976 used as it is, a GOP every 9 of its frames: 18 is 9 after 9 (they were 12 frames of 29.97
    // apart, as its GOPs were counted in them): 27.
    let path = dir.join("film.m2v");
    std::fs::write(&path, film_stream(48, 9)).unwrap();
    let setup = [
        ("file.new", json!({"kind": "bluRay", "standard": "ntsc"})),
        ("disc.setBlurayVideo", json!({"video": "1080p23.976"})),
    ];
    let mut session = Session::new();
    let timeline = timeline_of(&mut session, &setup, &path);
    let mut on = |frame: i64, apart: bool| add(&mut session, &timeline, (frame, film), apart);
    let gops_23 = [on(9, false), on(20, true)];

    assert_eq!(
        (gops, last, apart_23, apart_59, gops_23),
        (
            [
                Ok(18),
                Ok(36),
                near.clone(),
                Ok(54),
                Ok(72),
                Ok(90),
                Ok(108),
                Ok(126),
                near.clone(),
                // (6 before the end: it is put where the playhead is 11 before it.)
                Ok(144)
            ],
            [Ok(135), Ok(144)],
            [Ok(49), Ok(91), Ok(59), Ok(81), Ok(69), near],
            [Ok(30), Ok(54), Ok(100), Ok(124)],
            [Ok(9), Ok(27)]
        )
    );
}

/// An elementary stream of `pictures` flat pictures of 1080p23.976, a GOP every `gop_size`.
fn film_stream(pictures: usize, gop_size: u16) -> Vec<u8> {
    let mut encoder = Encoder::new(EncoderConfig {
        standard: Standard::Ntsc,
        gop_size,
        bitrate: 6_000_000,
        max_bitrate: 8_000_000,
        wide: true,
        format: Format::Hd1080,
        pulldown: false,
    })
    .unwrap();
    encoder.set_progressive(FrameRate::Fps23_976).unwrap();
    let luma = 1920 * 1088;
    let frame = Frame420 {
        width: 1920,
        height: 1088,
        y: vec![100; luma],
        cb: vec![128; luma / 4],
        cr: vec![128; luma / 4],
    };
    let mut stream = Vec::new();
    for _ in 0..pictures {
        stream.extend(encoder.encode_frame(&frame).unwrap());
    }
    stream.extend(encoder.finish());
    stream
}
