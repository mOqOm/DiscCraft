//! M6.1780: Dolby Digital with damaged places in it (a recording made where the reception was bad, a file read back from a
//! damaged disk) goes on a DVD and a Blu-ray with silence in those places, its other frames as they are and at their times.
//! A raw AC-3 file whose bytes are wrong or lost somewhere, or whose end is cut off in the middle of a frame, stopped the
//! build ("AC-3 sync word not found", "truncated AC-3 frame"); a frame whose CRCs do not check went on the disc as it was.
//! A file whose every frame has wrong CRCs (a program that writes them so: its sound is right) goes on as it is, as before.
//! Where the titles play damaged sound is told of ([`damaged_sound`]). ffmpeg makes the sound and the recordings; skipped
//! without it.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::{Path, PathBuf};

use disccraft_dvd::{DamagedSound, damaged_sound};
use disccraft_project::{AudioTrack, ClipTrim, DiscKind, Link, Project, VideoStandard};
use disccraft_psmux::es::Ac3Stream;
use disccraft_test_support::{TempDir, ffmpeg};

use crate::changing_ac3::{
    PART, is_not_converted, joined, project_of, recording, sound, stereo, title, tones,
};

/// The bytes of a frame of the sound (stereo at 384 kbit/s), and how long it plays, seconds.
const FRAME: usize = 1536;
const PLAYS: f64 = 0.032;

/// `count` bytes that are no syncframe (none starts a syncword).
fn garbage(count: usize, seed: u32) -> Vec<u8> {
    let mut state = seed;
    (0..count)
        .map(|_| {
            state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
            match (state >> 16) as u8 {
                0x0B => 0,
                byte => byte,
            }
        })
        .collect()
}

/// The sound of three parts one after the other, each of its tone (400, 700, 1000 Hz): 180 frames.
fn three_parts(ffmpeg: &Path, dir: &Path) -> PathBuf {
    joined(
        ffmpeg,
        dir,
        "clean",
        &[stereo(400), stereo(700), stereo(1000)],
    )
}

/// A kind of damage of the sound: its name, its bytes, the frames a disc has silent in its place (the first, how many),
/// and how many frames it has on a disc.
struct Damage {
    name: &'static str,
    bytes: Vec<u8>,
    silent: Vec<(usize, usize)>,
    frames: usize,
}

/// The damaged copies of the sound `clean`: bytes made wrong over 19 frames from the middle of frame 75 (frames 75 to 94
/// are silent), 1000 bytes lost in frame 30, an end cut off in the middle of a frame, and frame 100 with a byte turned over
/// (its CRCs do not check).
fn damages(clean: &[u8]) -> Vec<Damage> {
    let frames = clean.len() / FRAME;
    let mut wrong = clean.to_vec();
    let _ = wrong.splice(75 * FRAME + 700..94 * FRAME + 700, garbage(19 * FRAME, 1));
    let mut lost = clean.to_vec();
    let _ = lost.drain(30 * FRAME + 100..30 * FRAME + 1100);
    let mut inside = clean.to_vec();
    inside[100 * FRAME + 700] ^= 0xFF;
    vec![
        Damage {
            name: "made wrong",
            bytes: wrong,
            silent: vec![(75, 20)],
            frames,
        },
        Damage {
            name: "lost",
            bytes: lost,
            silent: vec![(30, 1)],
            frames,
        },
        Damage {
            name: "cut",
            bytes: clean[..clean.len() - 500].to_vec(),
            silent: Vec::new(),
            frames: frames - 1,
        },
        Damage {
            name: "inside",
            bytes: inside,
            silent: vec![(100, 1)],
            frames,
        },
    ]
}

/// The frames of the Dolby Digital `stream` (its bytes `bytes`).
fn frames_of<'a>(stream: &Ac3Stream, bytes: &'a [u8]) -> Vec<&'a [u8]> {
    (stream.frames.iter())
        .map(|frame| &bytes[frame.offset..frame.offset + frame.len])
        .collect()
}

/// The silent frame of the sound's form.
fn silent() -> Vec<u8> {
    disccraft_ac3enc::silent_frame(2, false, 384).unwrap()
}

/// A project of a PAL disc of `kind` whose title is the pictures `pictures` with the AC-3 file `sound` on its audio track,
/// trimmed to `trim` (frames of 25 a second), and the asset of the sound.
fn with_track(
    pictures: &Path,
    sound: &Path,
    kind: DiscKind,
    trim: Option<ClipTrim>,
) -> (Project, disccraft_project::AssetId) {
    let (mut project, _) = project_of(pictures, kind);
    let audio = project.add_asset(sound).unwrap();
    let mut track = AudioTrack::of(audio);
    if let Some(trim) = trim {
        track.trim_start = trim.start;
        track.trim_end = trim.end;
    }
    project
        .timelines
        .values_mut()
        .next()
        .unwrap()
        .audio
        .push(track);
    (project, audio)
}

/// Whether `told` says the places `silent` (the first frame, how many) of `asset`.
fn told_is(
    told: &[(disccraft_project::AssetId, DamagedSound)],
    asset: disccraft_project::AssetId,
    silent: &[(usize, usize)],
) -> bool {
    if silent.is_empty() {
        return told.is_empty();
    }
    let seconds = silent
        .iter()
        .map(|(_, frames)| *frames as f64 * PLAYS)
        .sum::<f64>();
    match told {
        [(id, damaged)] => {
            *id == asset
                && damaged.places == silent.len()
                && (damaged.seconds - seconds).abs() < 0.001
                && (damaged.first - silent[0].0 as f64 * PLAYS).abs() < 0.001
        }
        _ => false,
    }
}

#[test]
fn a_damaged_ac3_file_goes_on_with_silence_in_its_place() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("damaged-ac3-file").unwrap();
    let clean = three_parts(&ffmpeg, &dir);
    let clean_bytes = std::fs::read(&clean).unwrap();
    assert_eq!(clean_bytes.len(), 180 * FRAME);
    let pictures = recording(&ffmpeg, &dir, "pictures.mpg", None, 3.0 * PART, "dvd");
    let silent = silent();
    for kind in [DiscKind::Dvd, DiscKind::BluRay] {
        // The file without damage goes on as it is, frame for frame, and nothing is told.
        let (project, _) = with_track(&pictures, &clean, kind, None);
        let built = title(&project, &dir).unwrap();
        let (stream, bytes, _) = sound(&ffmpeg, &built, &dir);
        assert_eq!(frames_of(stream, &bytes).concat(), clean_bytes, "{kind:?}");
        assert!(damaged_sound(&project).is_empty(), "{kind:?}");
        for damage in damages(&clean_bytes) {
            let case = format!("{kind:?} {}", damage.name);
            let path = dir.join(format!("{}-{kind:?}.ac3", damage.name.replace(' ', "-")));
            std::fs::write(&path, &damage.bytes).unwrap();
            // On an audio track, all of it: the frames as they were and where they were, silent frames in the damaged
            // places.
            let (project, audio) = with_track(&pictures, &path, kind, None);
            let built = title(&project, &dir).expect(&case);
            assert!(
                told_is(&damaged_sound(&project), audio, &damage.silent),
                "{case}: {:?}",
                damaged_sound(&project)
            );
            let (stream, bytes, heard) = sound(&ffmpeg, &built, &dir);
            let frames = frames_of(stream, &bytes);
            assert_eq!(frames.len(), damage.frames, "{case}");
            let clean_frames: Vec<&[u8]> = clean_bytes.chunks(FRAME).collect();
            for (number, frame) in frames.iter().enumerate() {
                let is_silent = (damage.silent.iter())
                    .any(|(first, count)| (*first..first + count).contains(&number));
                if is_silent {
                    assert_eq!(*frame, &silent[..], "{case}: frame {number}");
                } else {
                    assert_eq!(*frame, clean_frames[number], "{case}: frame {number}");
                }
            }
            // Each part at its time.
            assert_eq!(
                [0.5, PART + 0.06, 2.0 * PART + 0.06].map(|at| tones(&heard, at)),
                [vec![400], vec![700], vec![1000]],
                "{case}"
            );
            if damage.name == "made wrong" {
                assert!(tones(&heard, 2.45).is_empty(), "{case}");
            }
            // Trimmed, from 2.0 seconds to 4.4: what it plays of the damage is silent and told of, and what it does not play
            // is not told.
            let trim = ClipTrim {
                start: 50,
                end: Some(110),
            };
            let (project, audio) = with_track(&pictures, &path, kind, Some(trim));
            let played: Vec<(usize, usize)> = (damage.silent.iter().copied())
                .filter(|(first, _)| (62..137).contains(first))
                .collect();
            assert!(
                told_is(&damaged_sound(&project), audio, &played),
                "{case} trimmed"
            );
            let built = title(&project, &dir).expect(&case);
            let (stream, bytes, heard) = sound(&ffmpeg, &built, &dir);
            assert!(is_not_converted((stream, &bytes), &clean), "{case} trimmed");
            assert_eq!(
                (tones(&heard, 0.06), tones(&heard, 2.0)),
                (vec![700], vec![1000]),
                "{case} trimmed"
            );
            if damage.name == "made wrong" {
                assert!(tones(&heard, 0.45).is_empty(), "{case} trimmed");
            }
            // Two clips of it joined on the track: its first three seconds, then the rest.
            let first = ClipTrim {
                start: 0,
                end: Some(75),
            };
            let (mut project, audio) = with_track(&pictures, &path, kind, Some(first));
            let timeline = project.timelines.values_mut().next().unwrap();
            timeline.audio[0].more.push(disccraft_project::AudioClip {
                asset: audio,
                start: 75,
                trim_start: 75,
                trim_end: None,
                end_gap: 0,
            });
            assert!(
                told_is(&damaged_sound(&project), audio, &damage.silent),
                "{case} joined"
            );
            let built = title(&project, &dir).expect(&case);
            let (stream, bytes, heard) = sound(&ffmpeg, &built, &dir);
            assert!(is_not_converted((stream, &bytes), &clean), "{case} joined");
            assert_eq!(
                [0.5, PART + 0.06, 2.0 * PART + 0.06].map(|at| tones(&heard, at)),
                [vec![400], vec![700], vec![1000]],
                "{case} joined"
            );
        }
    }
}

/// A raw AC-3 file whose last frame is cut off in its middle, as a timeline of its own (Import as Timeline of a sound file:
/// its sound over black) on an NTSC DVD and Blu-ray, the form M6.1791 built: its whole frames go on as they are and the cut
/// one is left out, and nothing is told or stops the build (it stopped: "truncated AC-3 frame"). (On an audio track, whole,
/// trimmed and joined: [`a_damaged_ac3_file_goes_on_with_silence_in_its_place`].)
#[test]
fn an_ac3_file_cut_in_its_last_frame_is_a_title_of_its_own() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("damaged-ac3-cut").unwrap();
    let clean = three_parts(&ffmpeg, &dir);
    let clean_bytes = std::fs::read(&clean).unwrap();
    let cut = dir.join("cut.ac3");
    std::fs::write(&cut, &clean_bytes[..clean_bytes.len() - 300]).unwrap();
    for kind in [DiscKind::Dvd, DiscKind::BluRay] {
        let mut project = Project::default();
        project.settings.kind = kind;
        project.settings.standard = VideoStandard::Ntsc;
        let timeline = project.add_empty_timeline(None).unwrap();
        let audio = project.add_asset(&cut).unwrap();
        let on = project.timeline_mut(timeline).unwrap();
        on.audio.push(AudioTrack::of(audio));
        project.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        assert!(damaged_sound(&project).is_empty(), "{kind:?}");
        assert!(disccraft_dvd::build_stops(&project).is_empty(), "{kind:?}");
        let cache = dir.join(format!("cache-{kind:?}"));
        let black = disccraft_dvd::with_black_for_sound(&project, &cache).unwrap();
        let built = title(&black, &dir).unwrap_or_else(|err| panic!("{kind:?}: {err}"));
        let (stream, bytes, heard) = sound(&ffmpeg, &built, &dir);
        assert_eq!(
            frames_of(stream, &bytes).concat(),
            clean_bytes[..179 * FRAME],
            "{kind:?}"
        );
        assert_eq!(
            [0.5, PART + 0.06, 2.0 * PART + 0.06].map(|at| tones(&heard, at)),
            [vec![400], vec![700], vec![1000]],
            "{kind:?}"
        );
        if kind == DiscKind::Dvd {
            let out = dir.join("disc");
            disccraft_dvd::build_video_ts_with(&project, &out, &cache, &mut |_, _| {}).unwrap();
        }
    }
}

/// `bytes` (frames of the sound) with byte `at` of each frame whose number `is_wrong` says turned over: its CRCs do not
/// check (byte 1000 is in the last 3/8 of it, which the second CRC alone checks), and it is where it is meant to be.
fn wrong_crcs(bytes: &[u8], at: usize, is_wrong: impl Fn(usize) -> bool) -> Vec<u8> {
    let mut bytes = bytes.to_vec();
    for (number, frame) in bytes.chunks_mut(FRAME).enumerate() {
        if is_wrong(number) {
            frame[at] ^= 0x55;
        }
    }
    bytes
}

/// A file (and a recording of it) whose frames all have wrong CRCs, as a program that writes them so makes it, goes on as it
/// is: nothing silent, nothing told. So does one with a run of such frames longer than damage makes.
#[test]
fn a_file_whose_crcs_are_all_wrong_goes_on_as_it_is() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("damaged-ac3-crcs").unwrap();
    let clean = three_parts(&ffmpeg, &dir);
    let clean_bytes = std::fs::read(&clean).unwrap();
    let pictures = recording(&ffmpeg, &dir, "pictures.mpg", None, 3.0 * PART, "dvd");
    let cases = [
        ("all", wrong_crcs(&clean_bytes, 1000, |_| true)),
        (
            "all but the first",
            wrong_crcs(&clean_bytes, 1000, |number| number > 0),
        ),
        (
            "a run of 9",
            wrong_crcs(&clean_bytes, 1000, |number| (60..69).contains(&number)),
        ),
        (
            "one in ten",
            wrong_crcs(&clean_bytes, 1000, |number| number % 10 == 3),
        ),
    ];
    for kind in [DiscKind::Dvd, DiscKind::BluRay] {
        for (name, bytes) in &cases {
            let case = format!("{kind:?} {name}");
            let path = dir.join(format!("crcs-{}-{kind:?}.ac3", name.replace(' ', "-")));
            std::fs::write(&path, bytes).unwrap();
            let (project, _) = with_track(&pictures, &path, kind, None);
            assert!(damaged_sound(&project).is_empty(), "{case}");
            let built = title(&project, &dir).expect(&case);
            let (stream, got, _) = sound(&ffmpeg, &built, &dir);
            assert_eq!(frames_of(stream, &got).concat(), *bytes, "{case}");
            // In a transport stream and a program stream: its frames as they are.
            for format in ["mpegts", "dvd"] {
                let case = format!("{case} {format}");
                let name = format!("crcs-{}-{kind:?}.{format}", name.replace(' ', "-"));
                let rec = recording(&ffmpeg, &dir, &name, Some(&path), 3.0 * PART, format);
                let (project, _) = project_of(&rec, kind);
                assert!(damaged_sound(&project).is_empty(), "{case}");
                let built = title(&project, &dir).expect(&case);
                let (stream, got, _) = sound(&ffmpeg, &built, &dir);
                let own: Vec<&[u8]> = bytes.chunks(FRAME).collect();
                let frames = frames_of(stream, &got);
                assert!(frames.iter().all(|frame| own.contains(frame)), "{case}");
            }
        }
    }
}

/// Where in `recording` the bytes `own` (of a frame of its sound) are, one of the 24 from byte `from` on that lie together in
/// it (a packet's end may part them).
fn find_in(recording: &[u8], own: &[u8], from: usize) -> usize {
    (from..from + 200)
        .step_by(8)
        .find_map(|at| {
            let wanted = &own[at..at + 24];
            let found = recording.windows(24).position(|window| window == wanted)?;
            Some(found)
        })
        .expect("the frame's bytes in the recording")
}

/// The packets of a transport stream `bytes` whose PID is that of its Dolby Digital (the PES packets that start in them are
/// of stream 0xBD): where each starts.
fn sound_packets(bytes: &[u8]) -> Vec<usize> {
    let pid = |at: usize| (usize::from(bytes[at + 1] & 0x1F) << 8) | usize::from(bytes[at + 2]);
    let payload = |at: usize| {
        let control = bytes[at + 3] >> 4 & 3;
        let start = if control & 2 == 2 {
            at + 5 + usize::from(bytes[at + 4])
        } else {
            at + 4
        };
        (control & 1 == 1 && start < at + 188).then_some(start)
    };
    let starts = (0..bytes.len() / 188).map(|packet| packet * 188);
    let sound = starts.clone().find_map(|at| {
        let start = payload(at)?;
        let starts_pes =
            bytes[at + 1] & 0x40 != 0 && bytes.get(start..start + 4) == Some(&[0, 0, 1, 0xBD]);
        starts_pes.then(|| pid(at))
    });
    let sound = sound.expect("a Dolby Digital stream");
    starts.filter(|at| pid(*at) == sound).collect()
}

/// In a recording, a frame whose CRCs do not check is silent on the disc (it went on as it was), and it is not told of;
/// frames lost (packets of the sound missing) are silent, as before, and now told of.
#[test]
fn a_recordings_damaged_frames_are_silent() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("damaged-ac3-recording").unwrap();
    let clean = three_parts(&ffmpeg, &dir);
    let clean_bytes = std::fs::read(&clean).unwrap();
    let clean_frames: Vec<&[u8]> = clean_bytes.chunks(FRAME).collect();
    let silent = silent();
    for format in ["mpegts", "dvd"] {
        let made = recording(
            &ffmpeg,
            &dir,
            &format!("clean.{format}"),
            Some(&clean),
            3.0 * PART,
            format,
        );
        let made = std::fs::read(made).unwrap();
        // A byte of frame 100 turned over, in the first 5/8 of it.
        let mut inside = made.clone();
        inside[find_in(&made, clean_frames[100], 600)] ^= 0xFF;
        let path = dir.join(format!("inside.{format}"));
        std::fs::write(&path, &inside).unwrap();
        for kind in [DiscKind::Dvd, DiscKind::BluRay] {
            let case = format!("{format} {kind:?}");
            let (project, _) = project_of(&path, kind);
            assert!(damaged_sound(&project).is_empty(), "{case}");
            let built = title(&project, &dir).expect(&case);
            let (stream, bytes, heard) = sound(&ffmpeg, &built, &dir);
            let frames = frames_of(stream, &bytes);
            let silents: Vec<usize> = (0..frames.len())
                .filter(|at| frames[*at] == &silent[..])
                .collect();
            assert_eq!(silents.len(), 1, "{case}");
            let at = silents[0];
            assert_eq!(
                (frames[at - 1], frames[at + 1]),
                (clean_frames[99], clean_frames[101]),
                "{case}"
            );
            assert!(is_not_converted((stream, &bytes), &clean), "{case}");
            assert_eq!(
                [0.5, PART + 0.06, 2.0 * PART + 0.06].map(|at| tones(&heard, at)),
                [vec![400], vec![700], vec![1000]],
                "{case}"
            );
        }
    }
    // Packets of the sound lost from a transport stream, after 2.5 seconds: silent and told of.
    let made = std::fs::read(dir.join("clean.mpegts")).unwrap();
    let packets = sound_packets(&made);
    let lost: Vec<usize> = packets
        .iter()
        .copied()
        .filter(|at| *at * 100 > made.len() * 65)
        .take(12)
        .collect();
    let mut left = Vec::new();
    for (number, packet) in made.chunks(188).enumerate() {
        if !lost.contains(&(number * 188)) {
            left.extend_from_slice(packet);
        }
    }
    let path = dir.join("lost.ts");
    std::fs::write(&path, &left).unwrap();
    for kind in [DiscKind::Dvd, DiscKind::BluRay] {
        let (project, video) = project_of(&path, kind);
        let told = damaged_sound(&project);
        assert_eq!(told.len(), 1, "{kind:?}: {told:?}");
        let (asset, damaged) = told[0];
        assert_eq!(asset, video);
        assert!(
            (3.5..4.5).contains(&damaged.first) && damaged.seconds < 0.5,
            "{kind:?}: {damaged:?}"
        );
        let built = title(&project, &dir).unwrap();
        let (_, _, heard) = sound(&ffmpeg, &built, &dir);
        assert_eq!(
            [0.5, PART + 0.06, 2.0 * PART + 0.06, 2.0 * PART + 1.5].map(|at| tones(&heard, at)),
            [vec![400], vec![700], vec![1000], vec![1000]],
            "{kind:?}"
        );
        // Not where the title does not play it.
        let (mut project, video) = project_of(&path, kind);
        project.timelines.values_mut().next().unwrap().video_trims = vec![ClipTrim {
            start: 0,
            end: Some(75),
        }];
        assert!(damaged_sound(&project).is_empty(), "{kind:?} {video:?}");
    }
}
