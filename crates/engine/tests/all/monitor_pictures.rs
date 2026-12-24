//! M6.846: the monitor and the Project Preview show the pictures the disc does, also of a file whose times are rounded to
//! milliseconds: at 30 frames a second on an NTSC disc (29.97), one picture has to be left out every 33 seconds, and for
//! half a second around it they showed every second or third picture twice and left another out. ffmpeg makes the file;
//! skipped without it.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use disccraft_engine::{FrameLoader, FrameRequest, Player, PlayerFrame, PlayerStatus};
use disccraft_test_support::{TempDir, ffmpeg};
use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const FPS: f64 = 30_000.0 / 1001.0;
const SIZE: (u32, u32) = (64, 48);

/// 34.5 seconds of pictures at 30 a second, each 5 levels brighter than the one before it, 40 times over.
fn brighter_and_brighter(ffmpeg: &Path, video: &Path) {
    let made = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("color=black:size=64x48:rate=30,geq=lum='20+5*mod(N,40)':cb=128:cr=128")
        .args(["-frames:v", "1035", "-c:v", "libx264", "-crf", "4"])
        .args(["-pix_fmt", "yuv420p"])
        .arg(video)
        .status();
    assert!(made.is_ok_and(|status| status.success()));
}

/// Which of the 40 pictures `frame` is.
fn picture(frame: &PlayerFrame) -> i64 {
    let middle = (SIZE.1 / 2 * SIZE.0 + SIZE.0 / 2) as usize * 3;
    let level = f64::from(frame.rgb[middle]) * 219.0 / 255.0 + 16.0;
    ((level - 20.0) / 5.0).round() as i64
}

fn still(loader: &FrameLoader, path: &Path, frame: i64) -> PlayerFrame {
    loader.request(FrameRequest {
        of: disccraft_engine::FrameOf::File(path.to_path_buf()),
        seconds: frame as f64 / FPS,
        size: SIZE,
        fps: FPS,
        key: (1, frame),
    });
    let asked = Instant::now();
    loop {
        if let Some((request, picture)) = loader.take()
            && request.key.1 == frame
        {
            return picture.unwrap();
        }
        assert!(asked.elapsed() < disccraft_test_support::LONGEST_WAIT);
        std::thread::sleep(Duration::from_millis(1));
    }
}

#[test]
fn the_monitor_shows_the_pictures_of_the_disc() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("monitor-pictures").unwrap();
    let video: PathBuf = dir.path().join("30.mkv");
    brighter_and_brighter(&ffmpeg, &video);

    // Frame by frame, as the monitor stands still: from 31.7 seconds to 34.
    let loader = FrameLoader::new();
    let stills: Vec<i64> = (950..1020)
        .map(|frame| picture(&still(&loader, &video, frame)))
        .collect();
    let steps: Vec<i64> = stills
        .windows(2)
        .map(|pair| (pair[1] - pair[0]).rem_euclid(40))
        .collect();
    let others: Vec<i64> = steps.iter().copied().filter(|step| *step != 1).collect();
    assert_eq!(others, [2], "{steps:?}");

    // And as it plays: the same pictures at the same times, every picture of the half second around the one left out
    // among them. A busy computer leaves some out, as the player keeps to the clock (M6.1461: once only 6 of the 85 came
    // in a run of all the tests), so it plays again, from a few pictures before the first of them that has not come yet,
    // until each has.
    let left_out = 950 + steps.iter().position(|step| *step == 2).unwrap() + 1;
    let wanted = (left_out - 8).max(950)..=(left_out + 8).min(950 + stills.len() - 1);
    let mut came = BTreeSet::new();
    let mut plays = 0;
    while let Some(missing) = wanted.clone().find(|at| !came.contains(at)) {
        plays += 1;
        assert!(plays <= 50, "{missing} did not come in 50 plays: {came:?}");
        let from = missing.saturating_sub(3).max(950);
        let player = Player::start_sized(video.clone(), None, from as f64 / FPS, FPS, Some(SIZE));
        let started = Instant::now();
        let mut latest = from;
        while player.status() == PlayerStatus::Playing && latest + 1 < 950 + stills.len() {
            assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
            if let Some(frame) = player.take_frame() {
                latest = (frame.seconds * FPS).round() as usize;
                if let Some(still) = latest.checked_sub(950).and_then(|at| stills.get(at)) {
                    assert_eq!(picture(&frame), *still, "picture {latest}, play {plays}");
                    let _ = came.insert(latest);
                }
            }
            std::thread::sleep(Duration::from_millis(2));
        }
    }
    println!("{} pictures in {plays} plays", came.len());
}

/// M6.1424: a slideshow played: its frames in order to its end, pictures left out where they take too long; a slide that
/// is not there is black and told, and the show goes on to its end.
#[test]
fn a_slideshow_plays_to_its_end() {
    use std::time::Instant;
    let dir = disccraft_test_support::TempDir::new("engine-show-plays").expect("folder");
    let mut project = disccraft_engine::Session::new().project;
    let show = project.add_slideshow(None).expect("show");
    let second = 254_016_000_000_i64;
    for (name, there) in [("a.png", true), ("gone.png", false), ("c.png", true)] {
        let path = dir.path().join(name);
        if there {
            let file = std::fs::File::create(&path).expect("file");
            let mut encoder = png::Encoder::new(file, 16, 12);
            encoder.set_color(png::ColorType::Rgb);
            let mut writer = encoder.write_header().expect("header");
            writer.write_image_data(&[200; 16 * 12 * 3]).expect("data");
        }
        let asset = project.add_asset(&path).expect("asset");
        project
            .add_slide(show, asset, disccraft_project::Tick(second))
            .expect("slide");
    }
    let found = project.slideshow(show).expect("show");
    let lengths = vec![disccraft_project::Tick(second); 3];
    let viewed = disccraft_engine::viewed_slideshow(
        &project,
        found,
        (lengths, disccraft_project::Tick::ZERO),
    )
    .expect("viewed");
    let end = viewed.seconds();
    let viewed = std::sync::Arc::new(viewed);
    // A busy computer can hold this thread up for as long as the slide that is not there (a second), whose frames it does
    // not see then: it plays again, up to 50 times (M6.1472, as M6.1461).
    for plays in 1.. {
        let shown = std::sync::Arc::clone(&viewed);
        let player = disccraft_engine::Player::start_show(shown, None, 0.5, (64, 48), 1.0);
        let (began, mut last, mut black) = (Instant::now(), 0.0_f64, false);
        loop {
            if let Some(frame) = player.take_frame() {
                assert!(frame.seconds > last && frame.seconds < end);
                assert_eq!((frame.width, frame.height), (64, 48));
                last = frame.seconds;
                black |= player.no_picture().is_some() && frame.rgb.iter().all(|value| *value == 0);
            }
            match player.status() {
                disccraft_engine::PlayerStatus::Playing => {}
                disccraft_engine::PlayerStatus::Ended => break,
                other => panic!("{other:?}"),
            }
            assert!(began.elapsed() < disccraft_test_support::LONGEST_WAIT);
            std::thread::sleep(std::time::Duration::from_millis(3));
        }
        assert!(began.elapsed().as_secs_f64() >= end - 0.6);
        assert!(last > 2.0, "{last}");
        if black {
            break;
        }
        assert!(
            plays < 50,
            "the slide that is not there was never seen black"
        );
    }
}

/// M6.1424: a slideshow's sound from a time on: the clips in turn, over again when it loops, cut at the show's end.
#[test]
fn a_slideshows_sound_starts_where_the_playhead_is() {
    let (a, b) = (std::path::PathBuf::from("a"), std::path::PathBuf::from("b"));
    let clips = [(a.clone(), Some(4.0)), (b.clone(), Some(3.0))];
    let parts = |looped, from, end| {
        disccraft_engine::show_sound_parts(&clips, looped, from, end)
            .into_iter()
            .map(|part| (part.path, part.from, part.until))
            .collect::<Vec<_>>()
    };
    assert_eq!(
        parts(false, 0.0, 20.0),
        [(a.clone(), 0.0, Some(4.0)), (b.clone(), 0.0, Some(3.0))]
    );
    assert_eq!(parts(false, 5.0, 20.0), [(b.clone(), 1.0, Some(3.0))]);
    assert!(parts(false, 8.0, 20.0).is_empty());
    assert_eq!(
        parts(true, 8.0, 12.0),
        [(a.clone(), 1.0, Some(4.0)), (b, 0.0, Some(1.0))]
    );
    // A length not known yet: heard from where it can be.
    let unknown = [(a, None)];
    let heard = disccraft_engine::show_sound_parts(&unknown, true, 2.0, 9.0);
    assert_eq!(heard.len(), 1);
    assert_eq!((heard[0].from, heard[0].until), (2.0, None));
    assert!(disccraft_engine::show_sound_parts(&[], true, 0.0, 9.0).is_empty());
}

/// M6.1430: a slideshow's sound and pictures stay together from its start to its end, over the black after its slides too: the
/// sound handed out up to a moment (counted as an output takes it, every 10 ms) ends at the time of the picture shown then.
/// The sound says its own time: sample `n` of it is `n` seconds times a level.
#[test]
fn a_slideshows_sound_stays_with_its_pictures() {
    const RATE: u32 = 48_000;
    const LENGTH: u32 = 8;
    let dir = TempDir::new("engine-show-in-time").unwrap();
    let mut project = disccraft_engine::Session::new().project;
    let show = project.add_slideshow(None).unwrap();
    let second = 254_016_000_000_i64;
    for level in [40_u8, 90, 140, 190] {
        let path = dir.path().join(format!("{level}.png"));
        let mut encoder = png::Encoder::new(std::fs::File::create(&path).unwrap(), 16, 12);
        encoder.set_color(png::ColorType::Rgb);
        let mut writer = encoder.write_header().unwrap();
        writer.write_image_data(&[level; 16 * 12 * 3]).unwrap();
        drop(writer);
        let asset = project.add_asset(&path).unwrap();
        let _ = project
            .add_slide(show, asset, disccraft_project::Tick(second * 3 / 2))
            .unwrap();
    }
    let sound = dir.path().join("times.wav");
    let samples = RATE * LENGTH;
    let mut wav = b"RIFF".to_vec();
    wav.extend((36 + samples * 2).to_le_bytes());
    wav.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    wav.extend(RATE.to_le_bytes());
    wav.extend((RATE * 2).to_le_bytes());
    wav.extend(b"\x02\0\x10\0data");
    wav.extend((samples * 2).to_le_bytes());
    // 1 to 32001: 1/4000 of a second a level.
    wav.extend((0..samples).flat_map(|at| (1 + (at / (RATE / 4000)) as i16).to_le_bytes()));
    std::fs::write(&sound, wav).unwrap();
    let found = project.slideshow(show).unwrap();
    let black = disccraft_engine::show_black(&project, found, Some(f64::from(LENGTH)));
    assert!(black.0 > second);
    let lengths = vec![disccraft_project::Tick(second * 3 / 2); 4];
    let viewed = disccraft_engine::viewed_slideshow(&project, found, (lengths, black)).unwrap();
    let end = viewed.seconds();
    for from in [0.0, 2.25] {
        let parts = disccraft_engine::show_sound_parts(
            &[(sound.clone(), Some(f64::from(LENGTH)))],
            false,
            from,
            end,
        );
        let audio = disccraft_engine::PlayerAudio {
            path: sound.clone(),
            rate: RATE,
            from: None,
            until: None,
            parts,
            stream: 0,
        };
        let player = Player::start_show(
            std::sync::Arc::new(viewed.clone()),
            Some(audio),
            from,
            SIZE,
            1.0,
        );
        let feed = player.audio().unwrap();
        let began = Instant::now();
        let mut buffer = vec![0.0_f32; RATE as usize / 100];
        // The output: a device that plays 10 ms of sound at a time on its own clock, from the start of the playback, and
        // asks for each as it comes to play it. When this thread is held up (a busy computer), the device has run dry
        // meanwhile: what it did not play is lost, and it asks for the next 10 ms, not for those it missed, as an output
        // does. (M6.1472: asked for those too, after the feed had skipped to the clock, they put the sound ahead of the
        // pictures by as long as the thread was held up, 109 to 235 ms, and it stayed there.)
        let (mut heard, mut played) = (None, 0_u64);
        let (mut apart, mut last) = (Vec::new(), 0.0_f64);
        while player.status() == PlayerStatus::Playing {
            assert!(began.elapsed() < disccraft_test_support::LONGEST_WAIT);
            let due = (began.elapsed().as_secs_f64() * 100.0) as u64;
            if played <= due {
                feed.fill(&mut buffer, 1);
                played = due + 1;
                let level = f64::from(buffer[buffer.len() - 1]) * 32_768.0;
                heard = (level >= 1.0).then(|| (level - 1.0) / 4000.0);
            }
            if let Some(frame) = player.take_frame() {
                last = frame.seconds;
                if let Some(heard) = heard {
                    apart.push(heard - frame.seconds);
                }
            }
            std::thread::sleep(Duration::from_millis(1));
        }
        apart.sort_by(f64::total_cmp);
        let (least, middle, most) = (apart[0], apart[apart.len() / 2], apart[apart.len() - 1]);
        println!(
            "from {from}: {} pictures to {last:.2} s; the sound is {:.1} ms ahead of its picture (from {:.1} to {:.1})",
            apart.len(),
            middle * 1000.0,
            least * 1000.0,
            most * 1000.0
        );
        // Within what the player lets it be late, and a picture's length. (Most of the pictures: a busy computer stops
        // this test's own output for a moment.)
        assert!(apart.len() > 30, "{}", apart.len());
        assert!(middle.abs() < 0.08, "{middle}");
        assert!(last > 7.0, "{last}");
    }
}

/// M6.1466: a clip whose out point is trimmed plays up to it: its last picture is the one before it, and its file's own sound
/// ends there. Both went on to the file's end. The same shown a field at a time, at another speed, and of a movie whose last
/// picture is held (its clip cut before that).
#[test]
fn a_trimmed_clip_ends_at_its_out_point() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("trimmed-out-point").unwrap();
    let video = dir.join("clip.mov");
    // 3 seconds with a tone all along.
    let made = Command::new(&ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=size=64x48:rate=30000/1001:duration=3")
        .args(["-f", "lavfi", "-i", "sine=frequency=400:sample_rate=48000"])
        .args(["-t", "3", "-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .args(["-c:a", "pcm_s16le"])
        .arg(&video)
        .status();
    assert!(made.is_ok_and(|status| status.success()));
    let sound = || {
        Some(disccraft_engine::PlayerAudio {
            path: video.clone(),
            rate: 48_000,
            from: None,
            until: None,
            parts: Vec::new(),
            stream: 0,
        })
    };
    let (from, until) = (15.0 / FPS, 45.0 / FPS);
    let file = || (video.clone(), sound());
    let (cut, size) = ((from, Some(until)), Some(SIZE));
    // (Each started when its turn comes: its clock runs from its first picture.)
    let start = |which: usize| match which {
        0 => (Player::start_at_speed(file(), cut, FPS, size, 1.0), 44.0),
        1 => (Player::start_at_speed(file(), cut, FPS, size, 2.0), 44.0),
        2 => {
            let fields = Player::start_fields(file(), cut, FPS, size, Some(true));
            (fields, 44.5)
        }
        _ => {
            let held = Player::start_held(file(), (from, until), (FPS, None), (size, 1.0));
            (held, 44.0)
        }
    };
    for which in 0..4 {
        // A busy computer can hold this thread up until the clip has played (its late sound is skipped to the clock, so
        // none is left to hear): then it plays again, up to 50 times (M6.1472, as M6.1461).
        for plays in 1.. {
            let (player, last) = start(which);
            let feed = player.audio().unwrap();
            let mut out = vec![0.0_f32; 480 * 2];
            let (mut shown, mut heard) = (None, 0_usize);
            let began = Instant::now();
            let mut ended = None;
            // For a second after the end too: nothing more may be heard.
            while ended.is_none_or(|at: Instant| at.elapsed() < Duration::from_secs(1)) {
                let (frame, status) = player.poll();
                shown = frame.map(|frame| frame.seconds).or(shown);
                match status {
                    PlayerStatus::Playing => {}
                    PlayerStatus::Ended => {
                        let _ = ended.get_or_insert_with(Instant::now);
                    }
                    PlayerStatus::Failed(message) => panic!("{message}"),
                }
                feed.fill(&mut out, 2);
                heard += out.chunks(2).filter(|both| both[0].abs() > 1e-4).count();
                assert!(began.elapsed() < disccraft_test_support::LONGEST_WAIT);
                std::thread::sleep(Duration::from_millis(4));
            }
            let shown = shown.unwrap();
            assert!(
                (shown - last / FPS).abs() < 1e-6,
                "{which}: {}",
                shown * FPS
            );
            // A second of it (half of that at twice the speed), or less on a computer too busy to take it all.
            assert!(heard <= 48_100, "{which}: {heard}");
            if heard > 0 {
                break;
            }
            assert!(plays < 50, "{which}: nothing heard");
        }
    }
}
