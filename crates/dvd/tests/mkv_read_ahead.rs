//! M6.1718: a Matroska file that goes on a Blu-ray as it is is not read through on a thread that does not wait for what is
//! read on a thread of its own (`disccraft_transcode::NoWait`: the window's): the bytes and frames of its video are read on a
//! thread of their own, what is said meanwhile is not kept, and a thread that waits (the estimate's) takes that reading
//! rather than read the file again. A reading that fails (as of a drive that went away on the way) ends, and only a thread
//! that waits reads the file again. With the media cache (a folder of the test's own), as the program keeps it: a file new to it, and
//! one whose video's bytes alone it remembers (as 0.1.0-alpha.31 left it). In a process of its own. ffmpeg makes the file
//! (skipped without it).

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_project::{BdCodec, BdVideo, DiscKind, Project};
use disccraft_test_support::{LONGEST_WAIT, TempDir, ffmpeg};
use disccraft_transcode::{NoWait, not_waited};
use std::path::Path;
use std::time::{Duration, Instant};

/// An HD Blu-ray of a timeline of two clips of `film` (the pictures the build puts after a clip are counted of a title of
/// more than one: its frames are asked for).
fn project_of(film: &Path) -> Project {
    let mut project = Project::default();
    project.settings.kind = DiscKind::BluRay;
    project.settings.bd_video = BdVideo::Hd1080p23;
    project.settings.bd_codec = BdCodec::H264;
    let video = project.add_asset(film).unwrap();
    let timeline = project.add_timeline(video, None).unwrap();
    project
        .timeline_mut(timeline)
        .unwrap()
        .more_video
        .push(video);
    project
}

/// The estimate of `project`'s disc, bytes.
fn estimated(project: &Project) -> u64 {
    disccraft_dvd::estimate(project).unwrap().estimated_bytes
}

/// The estimate of `project`, on this thread as the window's ([`NoWait`]): whether it was told that something was not
/// waited for.
fn estimated_without_waiting(project: &Project) -> bool {
    let _window = NoWait::begin(true);
    let asked = not_waited();
    let _ = disccraft_dvd::estimate(project);
    not_waited() != asked
}

/// Waits (`LONGEST_WAIT` at the most) until `count` readings of the files marked `mark` have ended.
fn readings_end(mark: &str, count: u64) {
    let started = Instant::now();
    while disccraft_dvd::matroska_reads_for_tests(mark) < count {
        assert!(started.elapsed() < LONGEST_WAIT, "{mark}: not read");
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[test]
fn a_matroska_file_is_read_through_off_a_thread_that_does_not_wait() {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let dir = TempDir::new("mkv-read-ahead").unwrap();
    let source = dir.join("source.mkv");
    let made = std::process::Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-threads", "4", "-f", "lavfi", "-i"])
        .arg("testsrc2=s=1920x1080:r=24000/1001:d=2,noise=alls=16:allf=t,format=yuv420p")
        .args(["-c:v", "libx264", "-preset", "ultrafast"])
        .args(["-profile:v", "high", "-level", "4.1", "-b:v", "6M"])
        .args(["-g", "24", "-bf", "2", "-x264-params"])
        .arg("bluray-compat=1:slices=4:aud=1:vbv-maxrate=8000:vbv-bufsize=8000:open-gop=0:scenecut=0")
        .arg(&source)
        .status();
    if !made.is_ok_and(|status| status.success()) {
        eprintln!("ffmpeg cannot make H.264 (no libx264?); skipping");
        return;
    }
    disccraft_transcode::enable_probe_cache(&dir.join("cache"));
    // A copy of it, estimated on a thread that waits: what the others are to come to.
    let copy = |name: &str| {
        let film = dir.join(format!("{name}.mkv"));
        std::fs::copy(&source, &film).unwrap();
        // (What else is found out of it, as on a thread that waits: whether it goes on as it is.)
        let format = disccraft_dvd::BdVideoFormat::of(&project_of(&film)).unwrap();
        let _ = disccraft_dvd::hrd_rewritten(&film, format);
        film
    };
    let reference = copy("m1718-reference");
    let wanted = estimated(&project_of(&reference));
    let bytes_said = disccraft_transcode::cached_blob("mkvvideo1", &reference).unwrap();

    let mut found = Vec::new();
    for (case, alpha_31) in [("m1718-new", false), ("m1718-bytes-alone", true)] {
        let film = copy(case);
        if alpha_31 {
            disccraft_transcode::store_blob("mkvvideo1", &film, &bytes_said);
        }
        let project = project_of(&film);
        let _ = disccraft_dvd::matroska_reads_for_tests(case);
        // (Held until the thread that waits asks.)
        disccraft_dvd::slow_matroska_reads_for_tests(case, LONGEST_WAIT);
        let mine = disccraft_dvd::matroska_read_throughs();
        let told = estimated_without_waiting(&project);
        let being_read = disccraft_dvd::file_still_looked_at(&film);
        let waiting = std::thread::spawn({
            let project = project.clone();
            move || {
                let its = disccraft_dvd::matroska_read_throughs();
                let estimate = estimated(&project);
                (estimate, disccraft_dvd::matroska_read_throughs() - its)
            }
        });
        // (Let it come to the reading under way.)
        std::thread::sleep(Duration::from_millis(300));
        disccraft_dvd::slow_matroska_reads_for_tests(case, Duration::ZERO);
        let (its_estimate, its_reads) = waiting.join().unwrap();
        readings_end(case, 1);
        let told_again = estimated_without_waiting(&project);
        let remembered = ["mkvvideo1", "mkvpictures1"]
            .map(|blob| disccraft_transcode::cached_blob(blob, &film).is_some());
        found.push((
            case,
            (told, being_read),
            (its_estimate == wanted, its_reads),
            disccraft_dvd::matroska_read_throughs() - mine,
            disccraft_dvd::matroska_reads_for_tests(case),
            (told_again, estimated(&project) == wanted, remembered),
        ));
    }
    let as_wanted = |case| {
        (
            case,
            (true, true),
            (true, 0),
            0,
            1,
            (false, true, [true, true]),
        )
    };
    assert_eq!(
        found,
        [as_wanted("m1718-new"), as_wanted("m1718-bytes-alone")]
    );

    // A reading that fails (as of a drive that went away on the way): it ends, a thread that does not wait does not read the
    // file again (nor is told to look again), and one that waits does.
    let film = copy("m1718-away");
    let project = project_of(&film);
    let mark = "m1718-away";
    let _ = disccraft_dvd::matroska_reads_for_tests(mark);
    disccraft_dvd::fail_matroska_reads_for_tests(mark, true);
    let told = estimated_without_waiting(&project);
    readings_end(mark, 1);
    disccraft_dvd::fail_matroska_reads_for_tests(mark, false);
    // (What else that estimate looked into of the file on threads of their own.)
    let started = Instant::now();
    while disccraft_dvd::any_still_looked_at() {
        assert!(started.elapsed() < LONGEST_WAIT, "still looked at");
        std::thread::sleep(Duration::from_millis(10));
    }
    let after = (
        disccraft_dvd::file_still_looked_at(&film),
        estimated_without_waiting(&project),
        disccraft_dvd::matroska_reads_for_tests(mark),
    );
    let waited = estimated(&project);
    assert_eq!(
        (
            told,
            after,
            waited == wanted,
            disccraft_dvd::matroska_reads_for_tests(mark)
        ),
        (true, (false, false, 1), true, 2)
    );
}
