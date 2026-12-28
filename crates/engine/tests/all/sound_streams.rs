//! M6.418 check: a video file with several sound streams (an MKV with two languages) gives a timeline made of it an
//! audio track for each stream, a track's stream can be changed to another the file has and not to one it lacks,
//! and `asset.probe` counts them. The file is made with ffmpeg; without it the test is skipped.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_engine::Session;
use disccraft_test_support::ffmpeg;
use serde_json::{Value, json};
use std::process::Command;

#[test]
fn each_sound_stream_of_a_file_becomes_a_track() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = std::env::temp_dir().join(format!("disccraft-sound-streams-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let video = dir.join("two_languages.mkv");
    let made = Command::new(&ffmpeg)
        .args([
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "testsrc2=size=320x240:rate=30000/1001",
        ])
        .args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"])
        .args(["-f", "lavfi", "-i", "sine=frequency=880:sample_rate=48000"])
        .args(["-map", "0:v", "-map", "1:a", "-map", "2:a", "-t", "2"])
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"])
        .args([
            "-metadata:s:a:0",
            "language=jpn",
            "-metadata:s:a:1",
            "language=eng",
        ])
        .arg(&video)
        .status()
        .unwrap();
    assert!(made.success());

    let mut session = Session::new();
    let asset = session
        .execute("asset.import", &json!({"path": video.to_string_lossy()}))
        .unwrap()["asset"]
        .as_u64()
        .unwrap();
    let probe = session
        .execute("asset.probe", &json!({"asset": asset}))
        .unwrap();
    assert_eq!(probe["audioStreams"], 2, "{probe}");
    // M6.421: the languages the file names for its streams.
    assert_eq!(probe["audioLanguages"], json!(["ja", "en"]), "{probe}");
    let timeline = session
        .execute("timeline.create", &json!({"asset": asset}))
        .unwrap()["timeline"]
        .as_u64()
        .unwrap();
    let tracks = &session
        .project
        .timeline(disccraft_project::TimelineId(timeline))
        .unwrap()
        .audio;
    let streams: Vec<u32> = tracks.iter().map(|track| track.stream).collect();
    assert_eq!(streams, [0, 1], "a track for each stream");
    let languages: Vec<&str> = tracks.iter().map(|track| track.language.as_str()).collect();
    assert_eq!(
        languages,
        ["ja", "en"],
        "each track in its stream's language"
    );

    // The first track can play the second stream; there is no third.
    session
        .execute(
            "timeline.setAudioStream",
            &json!({"timeline": timeline, "track": 0, "stream": 1}),
        )
        .unwrap();
    let error = session
        .execute(
            "timeline.setAudioStream",
            &json!({"timeline": timeline, "track": 0, "stream": 2}),
        )
        .unwrap_err();
    assert!(error.contains("no stream 2"), "{error}");
    let added = session
        .execute(
            "timeline.addAudioTrack",
            &json!({"timeline": timeline, "asset": asset, "stream": 1}),
        )
        .unwrap()["track"]
        .as_u64()
        .unwrap();
    let tracks = &session
        .project
        .timeline(disccraft_project::TimelineId(timeline))
        .unwrap()
        .audio;
    assert_eq!(tracks[0].stream, 1);
    assert_eq!(tracks[added as usize].stream, 1);
    let _ = std::fs::remove_dir_all(&dir);
}

/// M6.1531: a video with ten sound streams gives its timeline eight tracks, as before, and the answer names the two
/// streams that got none (`soundStreamsLeftOut`, 0 = the file's first), of a video put on an empty timeline too; one
/// with eight says nothing.
#[test]
fn the_streams_past_eight_tracks_are_told() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = disccraft_test_support::TempDir::new("sound-streams-past-eight").unwrap();
    let make = |name: &str, streams: usize| {
        let video = dir.path().join(name);
        let mut made = Command::new(&ffmpeg);
        made.args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("testsrc2=size=320x240:rate=30000/1001");
        for stream in 0..streams {
            made.args(["-f", "lavfi", "-i"]).arg(format!(
                "sine=frequency={}:sample_rate=48000",
                300 + 100 * stream
            ));
        }
        made.args(["-map", "0:v"]);
        for stream in 0..streams {
            made.args(["-map", &format!("{}:a", stream + 1)]);
        }
        made.args([
            "-t", "1", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac",
        ]);
        assert!(made.arg(&video).status().unwrap().success());
        video
    };
    let ten = make("ten.mkv", 10);
    let eight = make("eight.mkv", 8);

    let mut session = Session::new();
    let import = |session: &mut Session, video: &std::path::Path| {
        session
            .execute("asset.import", &json!({"path": video.to_string_lossy()}))
            .unwrap()["asset"]
            .as_u64()
            .unwrap()
    };
    let streams_of = |session: &Session, timeline: &Value| -> Vec<u32> {
        let id = disccraft_project::TimelineId(timeline.as_u64().unwrap());
        let found = session.project.timeline(id).unwrap();
        found.audio.iter().map(|track| track.stream).collect()
    };
    let asset = import(&mut session, &ten);
    let answer = session
        .execute("timeline.create", &json!({"asset": asset}))
        .unwrap();
    assert_eq!(answer["soundStreamsLeftOut"], json!([8, 9]), "{answer}");
    assert_eq!(
        streams_of(&session, &answer["timeline"]),
        (0..8).collect::<Vec<u32>>()
    );
    // A video put on an empty timeline.
    let empty = session.execute("timeline.create", &json!({})).unwrap();
    let answer = session
        .execute(
            "timeline.appendVideo",
            &json!({"timeline": empty["timeline"], "asset": asset}),
        )
        .unwrap();
    assert_eq!(answer["soundStreamsLeftOut"], json!([8, 9]), "{answer}");
    assert_eq!(streams_of(&session, &empty["timeline"]).len(), 8);
    // Of the files' import as timelines.
    let answer = session
        .execute(
            "timeline.import",
            &json!({"paths": [ten.to_string_lossy()]}),
        )
        .unwrap();
    assert_eq!(answer["soundStreamsLeftOut"], json!([8, 9]), "{answer}");
    // Eight streams: all of them have tracks, and nothing is said.
    let asset = import(&mut session, &eight);
    let answer = session
        .execute("timeline.create", &json!({"asset": asset}))
        .unwrap();
    assert!(answer.get("soundStreamsLeftOut").is_none(), "{answer}");
    assert_eq!(streams_of(&session, &answer["timeline"]).len(), 8);
}

/// M6.1075: of a MOV whose stereo sound is two mono tracks, a timeline has one track, not one for each side; the file's
/// streams keep their numbers.
#[test]
fn two_mono_tracks_of_a_mov_become_one_audio_track() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = disccraft_test_support::TempDir::new("mono-tracks").unwrap();
    for (coding, streams) in [("pcm_s16le", vec![0]), ("aac", vec![0, 1])] {
        let path = dir.join(format!("{coding}.mov"));
        let made = Command::new(&ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("testsrc2=size=320x240:rate=30000/1001:duration=1")
            .args(["-f", "lavfi", "-i", "sine=440:r=48000:d=1"])
            .args(["-f", "lavfi", "-i", "sine=880:r=48000:d=1"])
            .args(["-map", "0:v", "-map", "1:a", "-map", "2:a"])
            .args(["-c:v", "mpeg4", "-c:a", coding])
            .arg(&path)
            .status()
            .unwrap();
        assert!(made.success(), "{coding}");
        let mut session = Session::new();
        let import = json!({"path": path.to_string_lossy()});
        let asset = session.execute("asset.import", &import).unwrap()["asset"].clone();
        let asset = json!({"asset": asset});
        let probe = session.execute("asset.probe", &asset).unwrap();
        assert_eq!(probe["audioStreams"], 2, "{coding}");
        let made = session.execute("timeline.create", &asset).unwrap();
        let timeline = disccraft_project::TimelineId(made["timeline"].as_u64().unwrap());
        let tracks = &session.project.timeline(timeline).unwrap().audio;
        let found: Vec<u32> = tracks.iter().map(|track| track.stream).collect();
        assert_eq!(found, streams, "{coding}");
    }
}

/// M6.1108: of a MOV whose 5.1 is six mono tracks, each named for its speaker, and whose stereo mix is two more, a timeline has
/// two tracks, and the first is converted to 5.1.
#[test]
fn six_mono_tracks_named_for_speakers_become_one_audio_track() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = disccraft_test_support::TempDir::new("mono-speakers").unwrap();
    let path = dir.join("film.mov");
    let mut made = Command::new(&ffmpeg);
    made.args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=size=320x240:rate=30000/1001:duration=1");
    let speakers = ["FL", "FR", "FC", "LFE", "SL", "SR", "DL", "DR"];
    for speaker in speakers {
        let tone = format!("aevalsrc='0.4*sin(2*PI*440*t)':s=48000:d=1:c={speaker}");
        made.args(["-f", "lavfi", "-i", &tone]);
    }
    for input in 0..=speakers.len() {
        made.args(["-map", &input.to_string()]);
    }
    made.args(["-c:v", "mpeg4", "-c:a", "pcm_s24le"]).arg(&path);
    assert!(made.status().unwrap().success());
    let mut session = Session::new();
    let import = json!({"path": path.to_string_lossy()});
    let asset = session.execute("asset.import", &import).unwrap()["asset"].clone();
    let asset = json!({"asset": asset});
    let probe = session.execute("asset.probe", &asset).unwrap();
    assert_eq!(probe["audioStreams"], 8);
    let made = session.execute("timeline.create", &asset).unwrap();
    let timeline = disccraft_project::TimelineId(made["timeline"].as_u64().unwrap());
    let tracks = &session.project.timeline(timeline).unwrap().audio;
    let found: Vec<u32> = tracks.iter().map(|track| track.stream).collect();
    assert_eq!(found, [0, 6]);
    let channels = [0, 6].map(|stream| disccraft_transcode::converted_channels(&path, stream));
    assert_eq!(channels, [6, 2]);
}

/// M6.1076: `asset.probe` counts the sounds of a sound file too: those of a container, and one of any other.
#[test]
fn the_streams_of_a_sound_file_are_counted() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = disccraft_test_support::TempDir::new("sound-file-streams").unwrap();
    let mut session = Session::new();
    for (name, coding, count) in [
        (
            "two.mka",
            &["-map", "0:a", "-map", "1:a", "-c:a", "flac"][..],
            2,
        ),
        ("one.mka", &["-map", "0:a", "-c:a", "flac"], 1),
        ("one.wav", &["-map", "0:a"], 1),
    ] {
        let path = dir.join(name);
        let made = Command::new(&ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .args(["sine=440:r=48000:d=1", "-f", "lavfi", "-i"])
            .arg("sine=880:r=48000:d=1")
            .args(coding)
            .arg(&path)
            .status()
            .unwrap();
        assert!(made.success(), "{name}");
        let import = json!({"path": path.to_string_lossy()});
        let asset = session.execute("asset.import", &import).unwrap()["asset"].clone();
        let probe = session.execute("asset.probe", &json!({"asset": asset}));
        assert_eq!(probe.unwrap()["audioStreams"], count, "{name}");
    }
}

/// M6.421: an MP4's sound tracks name their languages (`mdhd`) too; a file that names none (a Matroska file's default
/// English on every stream) gives the tracks none, so they take the disc's own.
#[test]
fn a_files_stream_languages_become_its_tracks_languages() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir =
        std::env::temp_dir().join(format!("disccraft-stream-languages-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let make = |name: &str, tags: &[&str]| {
        let path = dir.join(name);
        let made = Command::new(&ffmpeg)
            .args([
                "-v",
                "error",
                "-y",
                "-f",
                "lavfi",
                "-i",
                "testsrc2=size=320x240:rate=30000/1001",
            ])
            .args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"])
            .args(["-f", "lavfi", "-i", "sine=frequency=880:sample_rate=48000"])
            .args(["-map", "0:v", "-map", "1:a", "-map", "2:a", "-t", "1"])
            .args(["-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac"])
            .args(tags)
            .arg(&path)
            .status()
            .unwrap();
        assert!(made.success());
        path
    };
    let languages_of = |path: &std::path::Path| -> Vec<String> {
        let mut session = Session::new();
        let asset = session
            .execute("asset.import", &json!({"path": path.to_string_lossy()}))
            .unwrap()["asset"]
            .as_u64()
            .unwrap();
        let timeline = session
            .execute("timeline.create", &json!({"asset": asset}))
            .unwrap()["timeline"]
            .as_u64()
            .unwrap();
        session
            .project
            .timeline(disccraft_project::TimelineId(timeline))
            .unwrap()
            .audio
            .iter()
            .map(|track| track.language.clone())
            .collect()
    };
    let mp4 = make(
        "two_languages.mp4",
        &[
            "-metadata:s:a:0",
            "language=fra",
            "-metadata:s:a:1",
            "language=tha",
        ],
    );
    assert_eq!(languages_of(&mp4), ["fr", "th"]);
    // M6.423: a transport stream's PMT names them too.
    let ts = make(
        "two_languages.ts",
        &[
            "-metadata:s:a:0",
            "language=spa",
            "-metadata:s:a:1",
            "language=kor",
        ],
    );
    assert_eq!(languages_of(&ts), ["es", "ko"]);
    let untagged = make("untagged.mkv", &[]);
    assert_eq!(
        languages_of(&untagged),
        ["", ""],
        "no language named: the disc's own"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// M6.1152: a video whose only sound does not decode (an old telephone's AMR) was an error of Project Check, and no disc
/// could be made of it. Its title is silent: the timeline says what was left out, and so does Project Check, as a warning.
/// Another video's sound behind it is heard at its place.
#[test]
fn a_video_whose_only_sound_does_not_decode_is_silent() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = disccraft_test_support::TempDir::new("sound-silent").unwrap();
    let make = |name: &str, coding: &str| {
        let path = dir.join(name);
        let made = Command::new(&ffmpeg)
            .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi"])
            .args(["-i", "testsrc2=size=320x240:rate=30000/1001:duration=2"])
            .args(["-f", "lavfi", "-i", "sine=440:sample_rate=48000:duration=2"])
            .args(coding.split(' '))
            .args(["-strict", "-2"])
            .arg(&path)
            .status()
            .unwrap();
        made.success().then(|| path.to_string_lossy().into_owned())
    };
    let sounding = make("ac3.mkv", "-c:v mpeg2video -c:a ac3 -ac 2").unwrap();
    for (name, coding, kind) in [
        (
            "amr.3gp",
            "-c:v libx264 -c:a libopencore_amrnb -ar 8000 -ac 1",
            "AMR",
        ),
        (
            "thd.mkv",
            "-c:v mpeg2video -c:a truehd -ac 2",
            "Dolby TrueHD",
        ),
    ] {
        let Some(video) = make(name, coding) else {
            eprintln!("skipped {name}: an ffmpeg without its encoder");
            continue;
        };
        let mut session = Session::new();
        let mut run = |command: &str, parameters: Value| session.execute(command, &parameters);
        let video = run("asset.import", json!({ "path": video })).unwrap()["asset"].clone();
        let probe = run("asset.probe", json!({ "asset": video })).unwrap();
        assert_eq!(probe["audio"], false, "{name}: {probe}");
        let answer = run("timeline.create", json!({ "asset": video })).unwrap();
        assert_eq!(answer["soundLeftOut"], json!([kind]), "{name}: {answer}");
        let timeline = answer["timeline"].clone();

        let check = run("project.check", json!({})).unwrap();
        let problems = check["problems"].as_array().unwrap();
        let errors = problems.iter().filter(|one| one["severity"] == "error");
        assert_eq!(errors.count(), 0, "{name}: {check}");
        let is_named = |one: &Value| {
            one["code"] == "soundLeftOut" && one["message"].as_str().unwrap().contains(kind)
        };
        assert!(problems.iter().any(is_named), "{name}: {check}");

        // What it is, is also said where that sound is asked for.
        let track = json!({ "timeline": timeline, "asset": video });
        let error = run("timeline.addAudioTrack", track).unwrap_err();
        assert!(error.contains(kind), "{name}: {error}");

        let other = run("asset.import", json!({ "path": sounding })).unwrap()["asset"].clone();
        let of_title = |session: &Session, cache: &str| {
            let cache = dir.join(format!("{name}-{cache}"));
            let titles =
                disccraft_dvd::load_title_streams(&session.project, &cache, &mut |_, _| {});
            let title = titles.unwrap().remove(0);
            (title.video.pictures.len(), title.audio.len())
        };
        assert_eq!(of_title(&session, "alone"), (60, 0), "{name}");
        let answer = session
            .execute(
                "timeline.appendVideo",
                &json!({ "timeline": timeline, "asset": other }),
            )
            .unwrap();
        assert_eq!(answer["audioTrack"], 0, "{name}: {answer}");
        let id = disccraft_project::TimelineId(timeline.as_u64().unwrap());
        let tracks = &session.project.timeline(id).unwrap().audio;
        assert_eq!(tracks.len(), 1, "{name}");
        assert_eq!(Value::from(tracks[0].asset.0), other, "{name}");
        assert!(tracks[0].start > 0, "{name}: beside its own picture");
        assert_eq!(of_title(&session, "joined"), (120, 1), "{name}");
    }
}

/// M6.962: sound DiscCraft has no decoder for stopped the build at the very end. It is refused where it is chosen, with
/// what it is; a timeline made from a video takes the streams that decode and says what it left out, and so does Project
/// Check. DTS is an audio track, as it was, and never beside other sound on one.
#[test]
fn sound_that_cannot_be_decoded_is_refused_when_it_is_chosen() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = disccraft_test_support::TempDir::new("sound-refused").unwrap();
    let make = |name: &str, arguments: &[&str]| {
        let path = dir.join(name);
        let made = Command::new(&ffmpeg)
            .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi"])
            .args(["-i", "testsrc2=size=320x240:rate=30000/1001:duration=2"])
            .args(["-f", "lavfi", "-i", "sine=440:sample_rate=48000:duration=2"])
            .args(arguments)
            .args(["-ac", "2", "-strict", "-2"])
            .arg(&path)
            .status()
            .unwrap();
        assert!(made.success(), "{name}");
        path.to_string_lossy().into_owned()
    };
    let streams = "-map 0:v -map 1:a -map 1:a -c:v mpeg2video -c:a:0 truehd -c:a:1 ac3";
    let video = make("a.mkv", &streams.split(' ').collect::<Vec<_>>());
    let other = make("b.mkv", &streams.split(' ').collect::<Vec<_>>());
    let dts = make("a.dts", &["-map", "1:a", "-c:a", "dca"]);
    let wav = make("a.wav", &["-map", "1:a"]);
    let true_hd = make("a.thd", &["-map", "1:a", "-c:a", "truehd"]);

    // M6.1115: in a transport stream of its own too, which came in as a video without a picture.
    let alone = make("b.ts", &["-map", "1:a", "-c:a", "truehd"]);

    let mut session = Session::new();
    for true_hd in [true_hd, alone] {
        let error = session
            .execute("asset.import", &json!({ "path": true_hd }))
            .unwrap_err();
        assert!(error.contains("Dolby TrueHD"), "{error}");
    }
    let mut import = |path: &str| {
        let answer = session.execute("asset.import", &json!({ "path": path }));
        answer.unwrap()["asset"].as_u64().unwrap()
    };
    let (video, other) = (import(&video), import(&other));
    let (dts, wav) = (import(&dts), import(&wav));

    let answer = session
        .execute("timeline.create", &json!({ "asset": video }))
        .unwrap();
    assert_eq!(answer["soundLeftOut"], json!(["Dolby TrueHD"]), "{answer}");
    let timeline = answer["timeline"].as_u64().unwrap();
    let tracks = |session: &Session| -> Vec<u32> {
        let id = disccraft_project::TimelineId(timeline);
        let timeline = session.project.timeline(id).unwrap();
        timeline.audio.iter().map(|track| track.stream).collect()
    };
    assert_eq!(tracks(&session), [1], "the stream that decodes");
    let check = session.execute("project.check", &json!({})).unwrap();
    let said = |code: &str| {
        let problems = check["problems"].as_array().unwrap();
        problems.iter().any(|problem| problem["code"] == code)
    };
    assert!(said("soundLeftOut") && !said("undecodedSound"), "{check}");
    // A second video's sound goes behind it on that track.
    let answer = session
        .execute(
            "timeline.appendVideo",
            &json!({ "timeline": timeline, "asset": other }),
        )
        .unwrap();
    assert_eq!(answer["soundLeftOut"], json!(["Dolby TrueHD"]), "{answer}");
    assert_eq!(answer["audioTrack"], 0, "{answer}");
    // On a track of the stream that does not decode, as earlier versions made, nothing goes.
    let id = disccraft_project::TimelineId(timeline);
    let mut earlier = session.project.clone();
    earlier.timeline_mut(id).unwrap().audio[0].stream = 0;
    let mut earlier = Session::of(earlier, None);
    let answer = earlier
        .execute(
            "timeline.appendVideo",
            &json!({ "timeline": timeline, "asset": other }),
        )
        .unwrap();
    assert!(answer["audioTrack"].is_null(), "{answer}");

    let menu = session.execute("menu.create", &json!({})).unwrap()["menu"].clone();
    let slideshow = session.execute("slideshow.create", &json!({})).unwrap()["slideshow"].clone();
    let whole = session
        .execute(
            "timeline.addAudioTrack",
            &json!({ "timeline": timeline, "asset": dts }),
        )
        .unwrap()["track"]
        .clone();
    let pcm = session
        .execute(
            "timeline.addAudioTrack",
            &json!({ "timeline": timeline, "asset": wav }),
        )
        .unwrap()["track"]
        .clone();
    let before = tracks(&session);
    for (command, params) in [
        ("menu.setAudio", json!({ "menu": menu, "asset": dts })),
        (
            "slideshow.setAudio",
            json!({ "slideshow": slideshow, "asset": dts }),
        ),
        (
            "slideshow.addAudioClip",
            json!({ "slideshow": slideshow, "asset": dts }),
        ),
        (
            "timeline.setAudioStream",
            json!({ "timeline": timeline, "track": 0, "stream": 0 }),
        ),
        (
            "timeline.addAudioTrack",
            json!({ "timeline": timeline, "asset": video, "stream": 0 }),
        ),
        (
            "timeline.addAudioClip",
            json!({ "timeline": timeline, "track": pcm, "asset": dts }),
        ),
        (
            "timeline.addAudioClip",
            json!({ "timeline": timeline, "track": whole, "asset": wav }),
        ),
    ] {
        let error = session.execute(command, &params).unwrap_err();
        let known = disccraft_engine::undecoded_message(&error);
        let named = error.contains("DTS") || error.contains("Dolby TrueHD");
        assert!(known.is_some() && named, "{command}: {error}");
    }
    assert_eq!(tracks(&session), before);
}

/// M6.1040: the DTS of a video gets its audio track like any other sound of it (it was left out), can be moved, trimmed
/// and followed by DTS of the same form, and is never on one track with other sound. What goes on the disc without being
/// heard before, and what could not be joined, is said.
#[test]
fn the_dts_of_a_video_gets_its_track() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = disccraft_test_support::TempDir::new("sound-dts-inside").unwrap();
    let mut session = Session::new();
    let mut import = |name: &str, sounds: &[&str]| {
        let path = dir.join(name);
        let mut command = Command::new(&ffmpeg);
        command
            .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi"])
            .args(["-i", "testsrc2=size=320x240:rate=30000/1001:duration=2"])
            .args(["-f", "lavfi", "-i", "sine=440:sample_rate=48000:duration=2"])
            .args([
                "-map",
                "0:v",
                "-c:v",
                "mpeg2video",
                "-ac",
                "2",
                "-strict",
                "-2",
            ]);
        for (number, sound) in sounds.iter().enumerate() {
            command.args(["-map", "1:a", &format!("-c:a:{number}"), sound]);
        }
        assert!(command.arg(&path).status().unwrap().success(), "{name}");
        let params = json!({ "path": path.to_string_lossy() });
        session.execute("asset.import", &params).unwrap()["asset"]
            .as_u64()
            .unwrap()
    };
    let both = import("a.mkv", &["dca", "ac3"]);
    let same = import("b.mkv", &["dca", "ac3"]);
    let recorded = import("c.ts", &["ac3", "dca"]);
    let plain = import("d.mp4", &["ac3"]);
    let dts_only = import("e.mp4", &["dca"]);
    let of_a_dvd = import("f.vob", &["dca", "ac3"]);
    let run = |session: &mut Session, command: &str, params: serde_json::Value| {
        let answer = session.execute(command, &params);
        answer.unwrap_or_else(|error| panic!("{command}: {error}"))
    };

    let answer = run(&mut session, "timeline.create", json!({ "asset": both }));
    assert_eq!(answer["soundAsItIs"], json!(["DTS"]), "{answer}");
    assert!(answer["soundLeftOut"].is_null(), "{answer}");
    let timeline = answer["timeline"].as_u64().unwrap();
    let tracks = |session: &Session, timeline: u64| -> Vec<(u32, usize)> {
        let id = disccraft_project::TimelineId(timeline);
        let tracks = session.project.timeline(id).unwrap().audio.iter();
        tracks
            .map(|track| (track.stream, track.clips().len()))
            .collect()
    };
    assert_eq!(tracks(&session, timeline), [(0, 1), (1, 1)]);
    // The sound of a second clip goes on behind it.
    let append = json!({ "timeline": timeline, "asset": same });
    let answer = run(&mut session, "timeline.appendVideo", append);
    assert_eq!(answer["audioTrack"], 0, "{answer}");
    assert_eq!(answer["soundAsItIs"], json!(["DTS"]), "{answer}");
    assert_eq!(tracks(&session, timeline), [(0, 2), (1, 2)]);
    let check = run(&mut session, "project.check", json!({}));
    let problems = check["problems"].as_array().unwrap();
    let of_sound = |code: &str| ["soundLeftOut", "undecodedSound", "partOfDts"].contains(&code);
    let of_sound = problems
        .iter()
        .find(|problem| of_sound(problem["code"].as_str().unwrap()));
    assert!(of_sound.is_none(), "{check}");

    // A transport stream's comes behind the sound that was listed before, and so does a DVD's (M6.1113: it was dropped).
    let mut of_recorded = 0;
    for asset in [of_a_dvd, recorded] {
        let answer = run(&mut session, "timeline.create", json!({ "asset": asset }));
        of_recorded = answer["timeline"].as_u64().unwrap();
        assert_eq!(tracks(&session, of_recorded), [(0, 1), (1, 1)]);
        assert_eq!(answer["soundAsItIs"], json!(["DTS"]), "{answer}");
    }

    // A clip with other sound cannot go on: it is said, and the picture has joined.
    let answer = run(
        &mut session,
        "timeline.create",
        json!({ "asset": dts_only }),
    );
    let alone = answer["timeline"].as_u64().unwrap();
    let append = json!({ "timeline": alone, "asset": plain });
    let answer = run(&mut session, "timeline.appendVideo", append);
    assert!(answer["audioTrack"].is_null(), "{answer}");
    assert_eq!(answer["soundNotJoined"], true, "{answer}");
    assert_eq!(tracks(&session, alone), [(0, 1)]);

    // Moved and trimmed; another file's sound is refused beside it, its own kind is not.
    let at = |track: usize, more: serde_json::Value| {
        let mut params = json!({ "timeline": of_recorded, "track": track });
        for (name, value) in more.as_object().unwrap() {
            params[name] = value.clone();
        }
        params
    };
    let trimmed = at(1, json!({ "edge": "out", "timecode": "00:00:01;00" }));
    let _ = run(&mut session, "timeline.trimAudio", trimmed);
    let moved = at(1, json!({ "timecode": "00:00:00;15" }));
    let _ = run(&mut session, "timeline.moveAudio", moved);
    let beside = at(1, json!({ "asset": plain, "timecode": "00:00:01;20" }));
    let error = session
        .execute("timeline.addAudioClip", &beside)
        .unwrap_err();
    let known = disccraft_engine::undecoded_message(&error);
    let mixed = |known| {
        matches!(
            known,
            Some(disccraft_engine::UndecodedMessage::Mixed { .. })
        )
    };
    assert!(mixed(known), "{error}");
    let stream = session.execute("timeline.setAudioStream", &at(1, json!({ "stream": 0 })));
    assert!(stream.is_ok(), "{stream:?}");
}

/// M6.1043: every sound track goes on when a video is joined behind another: only the first did, and the second language
/// was silent from the join on. A file with fewer streams plays its first on the others; one with more gets its track.
#[test]
fn every_sound_of_a_joined_video_goes_on() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = disccraft_test_support::TempDir::new("sound-joined").unwrap();
    let make = |name: &str, sounds: usize| {
        let path = dir.join(name);
        let mut command = Command::new(&ffmpeg);
        command.args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"]);
        command.args(["testsrc2=size=320x240:rate=30000/1001:duration=1"]);
        command.args(["-f", "lavfi", "-i", "sine=440:sample_rate=48000:duration=1"]);
        command.args(["-map", "0:v", "-c:v", "mpeg2video", "-c:a", "ac3"]);
        for number in 0..sounds {
            let language = ["jpn", "eng", "fra"][number];
            command.args(["-map", "1:a", &format!("-metadata:s:a:{number}")]);
            command.arg(format!("language={language}"));
        }
        assert!(command.arg(&path).status().unwrap().success(), "{name}");
        path
    };
    let files = [
        make("none.mkv", 0),
        make("one.mkv", 1),
        make("two.mkv", 2),
        make("three.mkv", 3),
    ];
    // The files joined, by how many sound streams they have; then each track: its stream, its language, its clips' files.
    type Track<'a> = (u32, &'a str, &'a [usize]);
    let cases: [(&[usize], &[Track<'_>]); 6] = [
        (&[2, 2], &[(0, "ja", &[2, 2]), (1, "en", &[2, 2])]),
        (&[2, 1], &[(0, "ja", &[2, 1]), (1, "en", &[2, 1])]),
        (&[1, 2], &[(0, "ja", &[1, 2]), (1, "en", &[1, 2])]),
        (&[0, 2], &[(0, "ja", &[2]), (1, "en", &[2])]),
        (&[2, 0, 2], &[(0, "ja", &[2, 2]), (1, "en", &[2, 2])]),
        (
            &[2, 3],
            &[(0, "ja", &[2, 3]), (1, "en", &[2, 3]), (2, "fr", &[2, 3])],
        ),
    ];
    for (joined, expected) in cases {
        let mut session = Session::new();
        let mut timeline = None;
        let mut asset_of = std::collections::BTreeMap::new();
        for number in joined {
            let params = json!({ "path": files[*number].to_string_lossy() });
            let asset = session.execute("asset.import", &params).unwrap()["asset"].clone();
            let _ = asset_of.insert(asset.as_u64().unwrap(), *number);
            let (command, params) = match &timeline {
                None => ("timeline.create", json!({ "asset": asset })),
                Some(timeline) => (
                    "timeline.appendVideo",
                    json!({ "timeline": timeline, "asset": asset }),
                ),
            };
            let answer = session.execute(command, &params).unwrap();
            let _ = timeline.get_or_insert_with(|| answer["timeline"].clone());
        }
        let id = disccraft_project::TimelineId(timeline.unwrap().as_u64().unwrap());
        let made = session.project.timeline(id).unwrap();
        let tracks: Vec<(u32, &str, Vec<usize>)> = made
            .audio
            .iter()
            .map(|track| {
                let clips = track.clips().into_iter();
                let files = clips.map(|(_, clip)| asset_of[&clip.asset.0]);
                (track.stream, track.language.as_str(), files.collect())
            })
            .collect();
        let expected: Vec<(u32, &str, Vec<usize>)> = expected
            .iter()
            .map(|(stream, language, files)| (*stream, *language, files.to_vec()))
            .collect();
        assert_eq!(tracks, expected, "{joined:?}");
    }
}

/// M6.1600: a video joined behind clips whose track was left empty (its every clip taken off, M6.1357) puts its sound on
/// that track, as its only clip, at the join. The track kept a first clip of no file (`NO_SOUND`) from the start of the
/// timeline in front of it, the sound of a file that is not there (the random editing's session 7001 found it).
#[test]
fn a_video_joined_behind_an_emptied_track_is_its_only_clip() {
    let dir = disccraft_test_support::TempDir::new("sound-emptied").unwrap();
    let files = crate::editing::files::write(dir.path());
    let talk = files
        .iter()
        .find(|file| file.ends_with("talk.vob"))
        .unwrap();
    let mut session = Session::new();
    let params = json!({ "path": talk.to_string_lossy() });
    let asset = session.execute("asset.import", &params).unwrap()["asset"].clone();
    let params = json!({ "asset": asset });
    let timeline = session.execute("timeline.create", &params).unwrap()["timeline"].clone();
    let id = disccraft_project::TimelineId(timeline.as_u64().unwrap());
    // Each track's clips: file, start (frames), in and out points.
    let tracks = |session: &Session| -> Vec<Vec<(u64, u32, u32, Option<u32>)>> {
        let made = session.project.timeline(id).unwrap();
        made.audio
            .iter()
            .map(|track| {
                let clips = track.clips().into_iter().map(|(_, clip)| clip);
                let clip = |clip: disccraft_project::AudioClip| {
                    (clip.asset.0, clip.start, clip.trim_start, clip.trim_end)
                };
                clips.map(clip).collect()
            })
            .collect()
    };
    let file = asset.as_u64().unwrap();
    assert_eq!(tracks(&session), [vec![(file, 0, 0, None)]]);
    let params = json!({ "timeline": timeline, "track": 0, "clip": 0 });
    let _ = session
        .execute("timeline.removeAudioClip", &params)
        .unwrap();
    assert_eq!(tracks(&session), [vec![]]);

    let params = json!({ "timeline": timeline, "asset": asset });
    let _ = session.execute("timeline.appendVideo", &params).unwrap();
    let clips = session
        .execute("timeline.clips", &json!({ "timeline": timeline }))
        .unwrap();
    let join = clips.pointer("/clips/1/start").and_then(Value::as_i64);
    let rate = session.project.settings.frame_rate();
    let join = u32::try_from(rate.frame_at(disccraft_project::Tick(join.unwrap()))).unwrap();
    assert!(join > 0);
    assert_eq!(tracks(&session), [vec![(file, join, 0, None)]]);
    // Every clip is the sound of a file there is.
    let made = session.project.timeline(id).unwrap();
    for track in &made.audio {
        for (number, clip) in track.clips() {
            let there = session.project.assets.contains_key(&clip.asset);
            assert!(there, "clip {number} plays asset {}", clip.asset.0);
        }
    }
    // One step back: the empty track.
    session.undo().unwrap();
    assert_eq!(tracks(&session), [vec![]]);

    // A project saved with the clip of no file (by the DiscCraft before) is opened with the sound as the track's first
    // clip, and Project Check finds nothing wrong: it said "referenced asset does not exist", where the build stopped.
    let track = &mut session.project.timeline_mut(id).unwrap().audio[0];
    track.more.push(disccraft_project::AudioClip {
        asset: disccraft_project::AssetId(file),
        start: join,
        trim_start: 0,
        trim_end: None,
        end_gap: 0,
    });
    assert_eq!(
        tracks(&session),
        [vec![(0, 0, 0, None), (file, join, 0, None)]]
    );
    let check = session.execute("project.check", &json!({})).unwrap();
    assert_eq!(check["errors"], 1, "{check}");
    let path = dir.path().join("saved.dcproj");
    disccraft_project::save(&session.project, &path).unwrap();
    let mut opened = Session::open(&path).unwrap();
    assert_eq!(tracks(&opened), [vec![(file, join, 0, None)]]);
    let check = opened.execute("project.check", &json!({})).unwrap();
    assert_eq!(check["errors"], 0, "{check}");
}

/// M6.1600: DTS goes on a track left empty, as on a new track (M6.1040: it goes on the disc as it is): it was refused as
/// sound DiscCraft cannot decode, the track taken for one with a clip of no file in front of it. Other sound still goes
/// on it.
#[test]
fn dts_goes_on_an_emptied_track_as_on_a_new_one() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = disccraft_test_support::TempDir::new("sound-dts-emptied").unwrap();
    let mut session = Session::new();
    let mut import = |name: &str, sound: &str| {
        let path = dir.join(name);
        let mut command = Command::new(&ffmpeg);
        command
            .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi"])
            .args(["-i", "testsrc2=size=320x240:rate=30000/1001:duration=2"])
            .args(["-f", "lavfi", "-i", "sine=440:sample_rate=48000:duration=2"])
            .args([
                "-map",
                "0:v",
                "-c:v",
                "mpeg2video",
                "-ac",
                "2",
                "-strict",
                "-2",
            ])
            .args(["-map", "1:a", "-c:a", sound]);
        assert!(command.arg(&path).status().unwrap().success(), "{name}");
        let params = json!({ "path": path.to_string_lossy() });
        session.execute("asset.import", &params).unwrap()["asset"]
            .as_u64()
            .unwrap()
    };
    let dts = import("dts.mp4", "dca");
    let plain = import("plain.mp4", "ac3");
    for asset in [dts, plain] {
        let params = json!({ "asset": asset });
        let timeline = session.execute("timeline.create", &params).unwrap()["timeline"].clone();
        let params = json!({ "timeline": timeline, "track": 0, "clip": 0 });
        let _ = session
            .execute("timeline.removeAudioClip", &params)
            .unwrap();
        let params = json!({ "timeline": timeline, "track": 0, "asset": asset });
        let added = session.execute("timeline.addAudioClip", &params);
        assert!(added.is_ok(), "{asset}: {added:?}");
        let id = disccraft_project::TimelineId(timeline.as_u64().unwrap());
        let made = session.project.timeline(id).unwrap();
        let clips: Vec<(u64, u32)> = made.audio[0]
            .clips()
            .into_iter()
            .map(|(_, clip)| (clip.asset.0, clip.start))
            .collect();
        assert_eq!(clips, [(asset, 0)], "{asset}");
    }
}

/// M6.1044: a file of sound alone in a container made for video (an "audio only" download in a `.webm`) is a sound file:
/// it was a video that no title could be made of, and whose sound nothing took.
#[test]
fn sound_alone_in_a_videos_container_is_a_sound_file() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = disccraft_test_support::TempDir::new("sound-alone-file").unwrap();
    let make = |name: &str, has_video: bool, has_sound: bool| {
        let path = dir.join(name);
        let mut command = Command::new(&ffmpeg);
        command.args(["-v", "error", "-nostdin", "-y"]);
        if has_video {
            command.args(["-f", "lavfi", "-i"]);
            command.args(["testsrc2=size=320x240:rate=30000/1001:duration=1"]);
            command.args(["-c:v", "mpeg2video"]);
        }
        if has_sound {
            command.args(["-f", "lavfi", "-i", "sine=440:sample_rate=48000:duration=1"]);
            let codec = if name.ends_with("webm") {
                "libopus"
            } else {
                "ac3"
            };
            command.args(["-c:a", codec]);
        }
        assert!(command.arg(&path).status().unwrap().success(), "{name}");
        path.to_string_lossy().into_owned()
    };
    let (webm, mkv) = (make("a.webm", false, true), make("b.mkv", false, true));
    let (silent, film) = (make("c.mkv", true, false), make("d.mkv", true, true));

    let mut session = Session::new();
    session.path = Some(dir.join("project.dcproj"));
    let mut import = |path: &str| {
        let answer = session.execute("asset.import", &json!({ "path": path }));
        answer.unwrap()["asset"].as_u64().unwrap()
    };
    let (sound, video) = (import(&webm), import(&silent));
    let kind = |session: &Session, asset: u64| {
        let asset = &session.project.assets[&disccraft_project::AssetId(asset)];
        asset.kind
    };
    use disccraft_project::AssetKind;
    assert_eq!(kind(&session, sound), AssetKind::Audio);
    assert_eq!(kind(&session, video), AssetKind::Video);
    let answer = session.execute("timeline.create", &json!({ "asset": video }));
    let timeline = answer.unwrap()["timeline"].clone();
    let track = json!({ "timeline": timeline, "asset": sound });
    let added = session.execute("timeline.addAudioTrack", &track);
    assert!(added.is_ok(), "{added:?}");
    // M6.1335: the sound alone makes a timeline of sound only, as Encore's Import ▸ Timeline… of a sound file.
    let imported = session
        .execute("timeline.import", &json!({ "paths": [webm] }))
        .unwrap();
    let made = disccraft_project::TimelineId(imported["timelines"][0].as_u64().unwrap());
    let made = session.project.timeline(made).unwrap();
    assert!(made.is_sound_only());
    assert_eq!(made.audio.len(), 1);
    // Another file of its kind takes its place, a film does not.
    let replace = |path: &str| json!({ "asset": sound, "path": path });
    let replaced = session.execute("asset.setPath", &replace(&mkv));
    assert!(replaced.is_ok(), "{replaced:?}");
    assert_eq!(kind(&session, sound), AssetKind::Audio);
    let error = session
        .execute("asset.setPath", &replace(&film))
        .unwrap_err();
    assert!(error.contains("same kind"), "{error}");
}

/// M6.1397: a program stream of sound alone (an `.mpg` of radio from a DVD recorder or a capture card) is a sound file, as
/// sound alone is in the other containers made for video (M6.1044): it was taken as a video, the check said that it could
/// not be read, and it could not be a timeline's sound. Its sound is read, and a timeline made of it is of sound only.
#[test]
fn sound_alone_in_a_program_stream_is_a_sound_file() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = disccraft_test_support::TempDir::new("sound-alone-ps").unwrap();
    let make = |name: &str, has_video: bool| {
        let path = dir.join(name);
        let mut command = Command::new(&ffmpeg);
        command.args(["-v", "error", "-nostdin", "-y"]);
        if has_video {
            command.args(["-f", "lavfi", "-i"]);
            command.args(["testsrc2=size=720x480:rate=30000/1001:duration=2"]);
            command.args(["-c:v", "mpeg2video"]);
        }
        command.args(["-f", "lavfi", "-i", "sine=440:sample_rate=48000:duration=2"]);
        command.args(["-c:a", "mp2", "-f", "mpeg"]);
        assert!(command.arg(&path).status().unwrap().success(), "{name}");
        path.to_string_lossy().into_owned()
    };
    let (radio, film) = (make("radio.mpg", false), make("film.mpg", true));

    let mut session = Session::new();
    session.path = Some(dir.join("project.dcproj"));
    let mut import = |path: &str| {
        let answer = session.execute("asset.import", &json!({ "path": path }));
        answer.unwrap()["asset"].as_u64().unwrap()
    };
    let (sound, video) = (import(&radio), import(&film));
    let kind = |session: &Session, asset: u64| {
        let asset = &session.project.assets[&disccraft_project::AssetId(asset)];
        asset.kind
    };
    use disccraft_project::AssetKind;
    assert_eq!(kind(&session, sound), AssetKind::Audio);
    assert_eq!(kind(&session, video), AssetKind::Video);
    let probe = session
        .execute("asset.probe", &json!({ "asset": sound }))
        .unwrap();
    let seconds = probe["seconds"].as_f64().unwrap();
    assert!((1.9..2.1).contains(&seconds), "{probe}");
    let answer = session.execute("timeline.create", &json!({ "asset": video }));
    let timeline = answer.unwrap()["timeline"].clone();
    let track = json!({ "timeline": timeline, "asset": sound });
    let added = session.execute("timeline.addAudioTrack", &track);
    assert!(added.is_ok(), "{added:?}");
    let imported = session
        .execute("timeline.import", &json!({ "paths": [radio] }))
        .unwrap();
    let made = disccraft_project::TimelineId(imported["timelines"][0].as_u64().unwrap());
    assert!(session.project.timeline(made).unwrap().is_sound_only());
    let check = session.execute("project.check", &json!({})).unwrap();
    let problems = check["problems"].as_array().unwrap();
    let unread = problems.iter().find(|problem| {
        let code = problem["code"].as_str().unwrap_or_default();
        ["unreadableFile", "undecodableVideo", "unsupportedMedia"].contains(&code)
    });
    assert!(unread.is_none(), "{check}");
}
