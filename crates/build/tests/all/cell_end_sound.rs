//! M6.1379 check: the 96 kHz 24-bit LPCM and the MPEG audio of a DVD wait for room in their decoder's buffer (M6.919). At
//! the end of a cell that a chapter playlist leaves for another chapter, and of one with an end action, what is heard
//! before the cell's end is in the cell: ffprobe finds each packet of it that begins before the next cell in the cell's
//! sectors, and ffmpeg's DVD navigation (libdvdnav, an outside oracle) plays the timeline and the playlist with all of
//! their sound, without an error. M6.1440: so too the sound that goes ahead of its buffer's room (Dolby Digital, 16-bit
//! 48 kHz LPCM, DTS), and the next cell's first Dolby Digital or DTS packet starts with a frame (none runs on into it).
//! M6.1488: and at the start of each chapter, where a player may start, of the sound that waits for room.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_build::{BuildOptions, OutputKind, build};
use disccraft_project::{AudioTrack, Link, Project, Tick, TimelineId, VideoStandard};
use disccraft_test_support::{TempDir, ffmpeg_dvd, ffprobe};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Ticks a second (filmcraft-time's).
const TICKS_PER_SECOND: i64 = 254_016_000_000;

/// ffprobe's packets of `stream` (`v:0`, `a:0`) of `vob`: when each is heard (seconds) and where it is (bytes).
fn packets(ffprobe: &Path, vob: &Path, stream: &str) -> Vec<(f64, u64)> {
    let probe = Command::new(ffprobe)
        .args(["-v", "error", "-select_streams", stream, "-show_entries"])
        .args(["packet=pts_time,pos", "-of", "csv=p=0"])
        .arg(vob)
        .output()
        .unwrap();
    assert!(probe.status.success());
    String::from_utf8_lossy(&probe.stdout)
        .lines()
        .filter_map(|line| {
            let (time, pos) = line.trim().split_once(',')?;
            Some((time.parse().ok()?, pos.parse().ok()?))
        })
        .collect()
}

/// How long the sound and the pictures of DVD title `title` of the disc in `disc` play through ffmpeg's DVD navigation
/// (seconds; pictures of `frame` seconds), and the errors it told. From its chapter `chapter` on, which ffmpeg goes to as
/// a chapter menu's button does (M6.1488).
fn played(
    ffmpeg: &Path,
    (disc, frame): (&Path, f64),
    (title, chapter): (&str, &str),
) -> (f64, f64, String) {
    let sound = Command::new(ffmpeg)
        .args(["-v", "error", "-xerror", "-f", "dvdvideo", "-title", title])
        .args(["-chapter_start", chapter, "-i"])
        .arg(disc)
        .args([
            "-map", "0:a:0", "-f", "s16le", "-ac", "2", "-ar", "48000", "-",
        ])
        .output()
        .unwrap();
    let pictures = Command::new(ffmpeg)
        .args(["-v", "error", "-f", "dvdvideo", "-title", title])
        .args(["-chapter_start", chapter, "-i"])
        .arg(disc)
        .args(["-map", "0:v:0", "-f", "framemd5", "-"])
        .output()
        .unwrap();
    let frames = String::from_utf8_lossy(&pictures.stdout)
        .lines()
        .filter(|line| !line.starts_with('#'))
        .count();
    let errors = String::from_utf8_lossy(&sound.stderr)
        .lines()
        .filter(|line| {
            !line.contains("libdvdcss")
                && !line.contains("for reading")
                && !line.contains("CSS auth")
                && !line.contains("device")
        })
        .collect::<Vec<_>>()
        .join("\n");
    (
        sound.stdout.len() as f64 / (48_000.0 * 4.0),
        frames as f64 * frame,
        errors,
    )
}

/// The first access unit pointer of the first Dolby Digital or DTS packet in `vob` from sector `from` on, if there is
/// one: 1 where a frame starts its first byte.
fn first_frame_pointer(vob: &[u8], from: usize) -> Option<u16> {
    vob.as_chunks::<2048>()
        .0
        .iter()
        .skip(from)
        .find_map(|pack| {
            let pes = 14 + usize::from(pack[13] & 7);
            if pack.get(pes..pes + 4)? != [0, 0, 1, 0xBD] {
                return None;
            }
            let at = pes + 9 + usize::from(*pack.get(pes + 8)?);
            if !(0x80..=0x8F).contains(pack.get(at)?) {
                return None;
            }
            Some(u16::from_be_bytes([*pack.get(at + 2)?, *pack.get(at + 3)?]))
        })
}

/// How a case's disc is made: its standard, its pictures (an ffmpeg source) and a picture's length, its sound's file and
/// how ffmpeg codes it.
struct Case {
    standard: VideoStandard,
    pictures: &'static str,
    frame: f64,
    sound: (&'static str, &'static str, &'static [&'static str]),
}

#[test]
fn a_cells_sound_is_in_it_where_a_chapter_playlist_leaves_it() {
    let (Some(ffmpeg), Some(ffprobe)) = (ffmpeg_dvd(), ffprobe()) else {
        eprintln!("ffmpeg with DVD navigation / ffprobe not found; skipping");
        return;
    };
    // Six seconds of moving pictures (not so busy that the sound has to be sent ahead of its buffer's room anyway: there,
    // a cell's end goes as before), and of a tone: 96 kHz 24-bit LPCM on NTSC, and MPEG audio on PAL (where it goes on
    // the disc as it is), at 224 kbit/s (at 384 its 4 KiB buffer leaves the next cell's first picture of such video too
    // little time, about 40 ms, and the cells go as before). M6.1440: and the sounds that go 0.2 s ahead of when they
    // are heard: 448 kbit/s Dolby Digital and 768 kbit/s DTS on NTSC, and 16-bit 48 kHz LPCM on PAL.
    let cases = [
        Case {
            standard: VideoStandard::Ntsc,
            pictures: "testsrc=size=720x480:rate=30000/1001:duration=6",
            frame: 1001.0 / 30_000.0,
            sound: (
                "tone.wav",
                "sine=frequency=440:sample_rate=96000:duration=6",
                &["-ac", "2", "-c:a", "pcm_s24le"],
            ),
        },
        Case {
            standard: VideoStandard::Pal,
            pictures: "testsrc=size=720x576:rate=25:duration=6",
            frame: 0.04,
            sound: (
                "tone.mp2",
                "sine=frequency=440:sample_rate=48000:duration=6",
                &["-ac", "2", "-c:a", "mp2", "-b:a", "224k"],
            ),
        },
        Case {
            standard: VideoStandard::Ntsc,
            pictures: "testsrc=size=720x480:rate=30000/1001:duration=6",
            frame: 1001.0 / 30_000.0,
            sound: (
                "tone.ac3",
                "sine=frequency=440:sample_rate=48000:duration=6",
                &["-ac", "2", "-c:a", "ac3", "-b:a", "448k"],
            ),
        },
        Case {
            standard: VideoStandard::Pal,
            pictures: "testsrc=size=720x576:rate=25:duration=6",
            frame: 0.04,
            sound: (
                "tone16.wav",
                "sine=frequency=440:sample_rate=48000:duration=6",
                &["-ac", "2", "-c:a", "pcm_s16le"],
            ),
        },
        Case {
            standard: VideoStandard::Ntsc,
            pictures: "testsrc=size=720x480:rate=30000/1001:duration=6",
            frame: 1001.0 / 30_000.0,
            sound: (
                "tone.dts",
                "sine=frequency=440:sample_rate=48000:duration=6",
                &["-ac", "2", "-c:a", "dca", "-strict", "-2", "-b:a", "768k"],
            ),
        },
    ];
    for case in &cases {
        if !sound_in_cells(&ffmpeg, &ffprobe, case) {
            return;
        }
    }
}

/// The pictures and the sound of `case` made in `dir`: `None` when ffmpeg cannot make its video.
fn sources(ffmpeg: &Path, case: &Case, dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let (name, tone, coding) = case.sound;
    let (video, sound) = (dir.join("moving.mp4"), dir.join(name));
    let made = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(case.pictures)
        .args(["-c:v", "libx264", "-pix_fmt", "yuv420p"])
        .arg(&video)
        .status()
        .unwrap();
    if !made.success() {
        eprintln!("ffmpeg cannot make the video (no libx264?); skipping");
        return None;
    }
    let made = Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg(tone)
        .args(coding)
        .arg(&sound)
        .status()
        .unwrap();
    assert!(made.success());
    Some((video, sound))
}

/// A project of `case`'s `video` and `sound` in a timeline with chapters at 2 and 4 seconds, and that timeline.
fn with_chapters(case: &Case, (video, sound): (&Path, &Path)) -> (Project, TimelineId) {
    let mut project = Project::default();
    project.settings.standard = case.standard;
    let v = project.add_asset(video).unwrap();
    let a = project.add_asset(sound).unwrap();
    let t = project.add_timeline(v, Some("Main".to_string())).unwrap();
    project.timeline_mut(t).unwrap().audio.push(AudioTrack {
        more: Vec::new(),
        asset: a,
        stream: 0,
        language: String::new(),
        start: 0,
        trim_start: 0,
        trim_end: None,
        end_gap: 0,
    });
    for seconds in [2, 4] {
        project
            .add_chapter(t, Tick(seconds * TICKS_PER_SECOND), None)
            .unwrap();
    }
    project.settings.first_play = Link::Timeline { id: t, chapter: 0 };
    (project, t)
}

/// Builds `project` into a DVD folder `out`.
fn built(project: &Project, out: &Path) {
    build(
        project,
        &BuildOptions {
            output: OutputKind::Folder,
            path: out.to_path_buf(),
            cache: None,
            audio_language: None,
            project_cache: None,
        },
    )
    .unwrap();
}

/// The check of one case; `false` when ffmpeg cannot make its video.
fn sound_in_cells(ffmpeg: &Path, ffprobe: &Path, case: &Case) -> bool {
    let dir = TempDir::new("cell-end-sound").unwrap();
    let Some((video, sound)) = sources(ffmpeg, case, &dir) else {
        return false;
    };
    let name = case.sound.0;
    let (mut project, t) = with_chapters(case, (&video, &sound));
    // The second chapter goes on to the third by its end action: the second cell is left too (and the playlist does not
    // come into the third cell with the end of the second's sound, which ffmpeg would play there).
    let timeline = project.timeline_mut(t).unwrap();
    assert_eq!(timeline.chapters.len(), 3);
    timeline.chapters[1].end_action = Link::Timeline { id: t, chapter: 2 };
    // The first and the last chapter: the first cell is left for the third.
    let playlist = project.add_chapter_playlist(t, None).unwrap();
    for chapter in [0, 2] {
        project
            .add_chapter_playlist_entry(playlist, chapter, None)
            .unwrap();
    }
    let out = dir.join("disc");
    built(&project, &out);

    let video_ts = out.join("VIDEO_TS");
    let ifo = std::fs::read(video_ts.join("VTS_01_0.IFO")).unwrap();
    let vtsi = disccraft_ifo::read_vtsi(&ifo).unwrap();
    let cells = &vtsi.pgcs[0].cells;
    assert_eq!(cells.len(), 3);
    let vob = video_ts.join("VTS_01_1.VOB");
    let (pictures, sound) = (packets(ffprobe, &vob, "v:0"), packets(ffprobe, &vob, "a:0"));
    let bytes = std::fs::read(&vob).unwrap();
    for cell in [1, 2] {
        // Where the next cell starts, and when: its first picture.
        let next = u64::from(cells[cell].first_sector) * 2048;
        let (starts, _) = *pictures.iter().find(|(_, pos)| *pos >= next).unwrap();
        let after: Vec<_> = sound
            .iter()
            .filter(|(time, pos)| *time < starts - 0.0005 && *pos >= next)
            .collect();
        assert!(
            after.is_empty(),
            "{name}: cell {cell}, {starts} s: {after:?}"
        );
        assert!(sound.iter().any(|(_, pos)| *pos >= next));
        let pointer = first_frame_pointer(&bytes, cells[cell].first_sector as usize);
        assert!(
            pointer.is_none_or(|pointer| pointer == 1),
            "{name}: cell {cell}: {pointer:?}"
        );
    }

    // The playlist plays as long a sound as its pictures; the timeline too.
    for title in ["1", "2"] {
        let (heard, seen, errors) = played(ffmpeg, (&out, case.frame), (title, "1"));
        assert!(errors.is_empty(), "{name}, {title}: {errors}");
        assert!(
            heard > seen - 0.04,
            "{name}, {title}: {heard} s of sound, {seen} s of pictures"
        );
    }
    true
}

/// The sound packets that are heard before the second and the third cell of the first title of the DVD folder `out`
/// starts (its first picture) and are in the cell, each cell's.
fn heard_before_in(ffprobe: &Path, out: &Path) -> Vec<Vec<(f64, u64)>> {
    let video_ts = out.join("VIDEO_TS");
    let ifo = std::fs::read(video_ts.join("VTS_01_0.IFO")).unwrap();
    let vtsi = disccraft_ifo::read_vtsi(&ifo).unwrap();
    let cells = &vtsi.pgcs[0].cells;
    assert_eq!(cells.len(), 3);
    let vob = video_ts.join("VTS_01_1.VOB");
    let (pictures, sound) = (packets(ffprobe, &vob, "v:0"), packets(ffprobe, &vob, "a:0"));
    [1, 2]
        .iter()
        .map(|&cell| {
            let next = u64::from(cells[cell].first_sector) * 2048;
            let (starts, _) = *pictures.iter().find(|(_, pos)| *pos >= next).unwrap();
            let heard = sound
                .iter()
                .filter(|(time, pos)| *time < starts - 0.0005 && *pos >= next);
            heard.copied().collect()
        })
        .collect()
}

/// M6.1488: a chapter that a chapter menu's button goes to starts with its own sound, also where no chapter playlist or
/// end action leaves the chapter before it, of the 96 kHz 24-bit LPCM and the 224 kbit/s MPEG audio that wait for room in
/// their decoder's buffers: none of what is heard before the chapter is in its cell, and ffmpeg's DVD navigation plays as
/// long a sound as pictures from each chapter on. Before, the next cell had 0.13 s of the LPCM before it and 0.05 s of
/// the MPEG audio, which VLC played first when it started at the chapter (ffmpeg leaves it off there).
#[test]
fn a_chapter_starts_with_its_own_sound() {
    let (Some(ffmpeg), Some(ffprobe)) = (ffmpeg_dvd(), ffprobe()) else {
        eprintln!("ffmpeg with DVD navigation / ffprobe not found; skipping");
        return;
    };
    let cases = [
        Case {
            standard: VideoStandard::Ntsc,
            pictures: "testsrc=size=720x480:rate=30000/1001:duration=6",
            frame: 1001.0 / 30_000.0,
            sound: (
                "tone.wav",
                "sine=frequency=440:sample_rate=96000:duration=6",
                &["-ac", "2", "-c:a", "pcm_s24le"],
            ),
        },
        Case {
            standard: VideoStandard::Pal,
            pictures: "testsrc=size=720x576:rate=25:duration=6",
            frame: 0.04,
            sound: (
                "tone.mp2",
                "sine=frequency=440:sample_rate=48000:duration=6",
                &["-ac", "2", "-c:a", "mp2", "-b:a", "224k"],
            ),
        },
    ];
    for case in &cases {
        let dir = TempDir::new("chapter-sound").unwrap();
        let Some((video, sound)) = sources(&ffmpeg, case, &dir) else {
            return;
        };
        let (project, _) = with_chapters(case, (&video, &sound));
        let out = dir.join("disc");
        built(&project, &out);
        let name = case.sound.0;
        for (cell, heard) in heard_before_in(&ffprobe, &out).iter().enumerate() {
            assert!(heard.is_empty(), "{name}: cell {}: {heard:?}", cell + 2);
        }
        for chapter in ["1", "2", "3"] {
            let (heard, seen, errors) = played(&ffmpeg, (&out, case.frame), ("1", chapter));
            assert!(errors.is_empty(), "{name}, {chapter}: {errors}");
            assert!(
                (heard - seen).abs() < 0.04,
                "{name}, from chapter {chapter}: {heard} s of sound, {seen} s of pictures"
            );
        }
    }
}
