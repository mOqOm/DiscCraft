//! M6.1660: what the window asks of a media file when it is imported, when it tells what the file is (`asset.probe`) and
//! when it makes a timeline of it, asked ahead on a thread of its own: the window, which does not wait for what is read
//! ([`crate::NoWait`]), then finds it known.
//!
//! The window asked it itself, of the file's headers, each answer a few readings: 35 to 78 to import a file, 70 to 470 to
//! make a timeline of it, and some 50 for a transport stream each time it told what the file is. Each is a moment on a
//! local disk; on a network drive, a USB disk that went to sleep or a disc, it is a tenth of a second or more, and the
//! window was held for all of them: 3.5 to 31 seconds for an import of a 20-second file read a tenth of a second at a
//! time, 5.3 to 45 seconds for a timeline made of it. The answers are kept while the file stays as it is
//! ([`crate::Answers::of_read`]); what is asked ahead of a file is asked once of it as it is.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use std::time::{Duration, Instant};

use crate::media_cache::FileKey;
use crate::read_trouble::Failures;

/// What is asked ahead of a media file ([`ask_ahead`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ahead {
    /// What its import asks (`asset.import`): whether it holds sound alone, or sound that is not decoded, and which
    /// programmes it has.
    Import,
    /// What the window tells of it (`asset.probe`), once it is open: its sound streams, their languages, its subtitles.
    Probe,
    /// What a timeline made of it asks (`timeline.create`, `timeline.import`): all of those, with the file opened first
    /// as [`crate::warm`] opens it, and its chapters and the subtitles that cannot be taken out.
    Timeline,
}

impl Ahead {
    /// Its mark among those asked of a file.
    const fn bit(self) -> u8 {
        match self {
            Self::Import => 1,
            Self::Probe => 2,
            Self::Timeline => 4,
        }
    }

    /// The marks of what is asked with it (a timeline asks what the window tells of the file, which asks what its import
    /// asks).
    const fn bits(self) -> u8 {
        match self {
            Self::Import => 1,
            Self::Probe => 1 | 2,
            Self::Timeline => 1 | 2 | 4,
        }
    }

    /// The kind of [`crate::media_cache::find_fact`] while it is asked.
    const fn kind(self) -> &'static str {
        match self {
            Self::Import => "asked ahead of an import",
            Self::Probe => "asked ahead of what it is",
            Self::Timeline => "asked ahead of a timeline",
        }
    }
}

/// The most files whose asking ahead is kept; past them, all are forgotten (and asked again).
const KEPT: usize = 10_000;

/// What was asked ahead of each file as it is.
static ASKED: Mutex<Option<HashMap<FileKey, Asked>>> = Mutex::new(None);

/// What was asked ahead of a file ([`ASKED`]).
#[derive(Clone, Copy, Debug, Default)]
struct Asked {
    /// Its marks ([`Ahead::bit`]).
    bits: u8,
    /// When it is asked again, and how long that was after it was asked: a reading of the file (or one made for it, M6.1681)
    /// failed while it was asked (a network drive that went on the way), and what was found may be short of what was asked
    /// ([`crate::Answers::of_read`]). As long as [`crate::media_cache`] waits for what it found of such a file.
    again: Option<(Instant, Duration)>,
}

/// Asks ahead what `what` asks of the media file `path`, on a thread of its own ([`crate::warming`] is true of it
/// meanwhile), unless it was asked of the file as it is ([`asked_ahead`]) or is being asked. Nothing of the file is read
/// on this thread. M6.1663: on at most a few threads for the files of a drive or a network share, in the order they are
/// asked ([`crate::media_cache::find_fact_at`]).
pub fn ask_ahead(path: &Path, what: Ahead) {
    if asked_ahead(path, what) {
        return;
    }
    let ask: fn(&Path) = match what {
        Ahead::Import => |path| asked(path, Ahead::Import, ask_import),
        Ahead::Probe => |path| asked(path, Ahead::Probe, ask_probe),
        Ahead::Timeline => |path| asked(path, Ahead::Timeline, ask_timeline),
    };
    let place = crate::media_cache::place_of(path);
    let _ = crate::media_cache::find_fact_at(path, what.kind(), ask, place);
}

/// Whether what `what` asks of the media file `path` was asked ahead of it as it is ([`ask_ahead`]); true of a file that is
/// not there and of a Craft document (nothing is read of them ahead).
#[must_use]
pub fn asked_ahead(path: &Path, what: Ahead) -> bool {
    if crate::session::is_document(path) {
        return true;
    }
    let Some(key) = FileKey::of(path) else {
        return true;
    };
    ASKED.lock().ok().is_some_and(|asked| {
        let asked = asked.as_ref().and_then(|asked| asked.get(&key).copied());
        asked.is_some_and(|asked| {
            asked.bits & what.bit() != 0 && asked.again.is_none_or(|(at, _)| Instant::now() < at)
        })
    })
}

/// Whether what `what` asks of the media file `path` is being asked ahead ([`ask_ahead`]).
#[must_use]
pub fn asking_ahead(path: &Path, what: Ahead) -> bool {
    crate::media_cache::finding(path, what.kind())
}

/// M6.1704: how many askings ahead ([`ask_ahead`]) and openings on a thread of their own ([`crate::warm`]) have ended so
/// far, for [`wait_for_asked`].
#[must_use]
pub fn asked_count() -> u64 {
    crate::media_cache::ends()
}

/// M6.1704: waits until one more asking ahead or opening ended than `seen` ([`asked_count`]), or for `most`: the window,
/// waiting a moment for what is asked ahead of the files of an edit, goes on as soon as one ends (it slept 5 ms at a time,
/// longer than a local file is asked).
pub fn wait_for_asked(seen: u64, most: Duration) {
    crate::media_cache::wait_for_an_end(seen, most);
}

/// Asks `ask` of the file `path`, then notes that `what` was asked of it as it was (also when `ask` panicked: what it
/// found is kept, and the window asks the rest itself).
fn asked(path: &Path, what: Ahead, ask: fn(&Path)) {
    /// Notes it when dropped.
    struct Noted(Option<FileKey>, Ahead, Failures);
    impl Drop for Noted {
        fn drop(&mut self) {
            note(self.0.take(), self.1, self.2);
        }
    }
    let _noted = Noted(
        FileKey::of(path),
        what,
        crate::read_trouble::failures_for(path),
    );
    ask(path);
}

/// Notes that `what` was asked of the file `key`, beginning where the reading failures for it stood at `before`
/// ([`crate::read_trouble::failures_for`]): if one failed since, it is asked again in a while ([`Asked::again`]). (M6.1681:
/// a failure of the file's own, or of a reading this thread made; any failure of any file on any thread was one.)
fn note(key: Option<FileKey>, what: Ahead, before: Failures) {
    let Some(key) = key else {
        return;
    };
    let failed = crate::read_trouble::failures_for(key.path()) != before;
    let wait = failed.then(|| crate::media_cache::again_wait(key.path()));
    if let Ok(mut asked) = ASKED.lock() {
        let asked = asked.get_or_insert_with(HashMap::new);
        if asked.len() >= KEPT && !asked.contains_key(&key) {
            asked.clear();
        }
        let asked = asked.entry(key).or_default();
        match wait {
            Some(first) => {
                let wait = asked.again.map_or(first, |(_, wait)| {
                    wait.saturating_mul(2)
                        .min(crate::media_cache::MOST_FAILED_WAIT)
                });
                let now = Instant::now();
                asked.again = Some((now.checked_add(wait).unwrap_or(now), wait));
                asked.bits |= what.bits();
            }
            // (Asked again once it was read whole: what was asked while it failed is asked again.)
            None if asked.again.is_some() => {
                *asked = Asked {
                    bits: what.bits(),
                    again: None,
                };
            }
            None => asked.bits |= what.bits(),
        }
    }
}

/// Asks what the window tells of the file `path` ([`ask_probe`]) on the thread that opens it ([`crate::warm`]), once it is
/// open (or found not to open), and notes it.
pub(crate) fn ask_while_opened(path: &Path) {
    let before = crate::read_trouble::failures_for(path);
    ask_of_what_it_is(path);
    note(FileKey::of(path), Ahead::Probe, before);
}

/// What an import of the file `path` asks of it (`asset.import`, and the window's look at the files just imported).
fn ask_import(path: &Path) {
    // Whether it is sound that is not decoded, alone in a video's container (the import refuses it).
    let _ = crate::undecoded_alone(path);
    let _ = crate::holds_sound_alone(path);
    // The programmes it tells of, and whether its sound moved to another stream on the way.
    let _ = crate::programmes(path);
    let _ = crate::ts_probe::looks_like_ps(path);
    // Whether its sound may play on after its pictures (that is worked out on a thread of its own).
    let _ = crate::sound_end::may_play_on(path);
    // What its facts are kept under, and whether its header tells them.
    let _ = crate::media_cache::fact("video", path);
    let _ = crate::mkv_probe::quick(path);
    // Whether its GOPs are read (a program stream's, an elementary stream's).
    let _ = crate::mpeg2_groups::is_elementary(path);
}

/// What the window tells of the file `path` (`asset.probe`), once it is open (opened by [`crate::warm`] meanwhile, it is
/// asked after that).
fn ask_probe(path: &Path) {
    crate::media_cache::while_warmed(path);
    ask_of_what_it_is(path);
}

/// [`ask_probe`] now.
fn ask_of_what_it_is(path: &Path) {
    ask_import(path);
    let _ = crate::ts_stream_types(path);
    let _ = crate::audio_stream_languages(path);
    let _ = crate::embedded_subtitles(path);
    // What its thumbnail is kept under (`asset.thumbnail`).
    let _ = crate::colours_read_otherwise(path);
    let _ = crate::is_bright_film(path);
    let _ = crate::has_wide_colours(path);
    let _ = crate::is_mirrored(path);
    if crate::probe_video(path).is_ok() {
        let _ = crate::audio_stream_count(path);
        let _ = crate::joined_streams(path);
    } else if crate::probe_audio_seconds(path).is_ok() {
        let _ = crate::audio_stream_count(path);
    }
}

/// What a timeline made of the file `path` asks of it, the file opened first.
fn ask_timeline(path: &Path) {
    crate::media_cache::warm_here(path);
    ask_probe(path);
    let _ = crate::unusable_subtitles(path);
    crate::embedded_subtitles::take_out_ahead(path);
    let _ = crate::file_chapters(path);
    let _ = crate::undecoded_streams(path);
    let _ = crate::unlisted_sound(path);
    // Which of its sound streams take a track of their own.
    for stream in 0..crate::audio_stream_count(path) {
        let _ = crate::is_heard_with_another(path, stream);
        let _ = crate::starts_after_the_pictures(path, stream);
        let _ = crate::is_heard_in_another(path, stream);
        let _ = crate::converted_channels(path, stream);
    }
    // M6.1725: whether its Dolby Digital goes on a disc as it is (of all its sound streams at once), which what a build
    // leaves off asks of each title's sound: the window's status after an edit worked it out on the window's thread when no
    // other thread had yet, reading all of a program stream, a transport stream or a Matroska file (after a Replace, on a
    // busy computer: 5.4 times a 12-second program stream).
    let _ = crate::ac3_sound(path, 0);
    // M6.1769: where its Dolby Digital changes its form, which has it converted rather than put on the disc as it is (of a
    // program or transport stream, what its index saw of its frames; of an AC-3 file, its frames' headers).
    let _ = crate::ac3_runs(path, 0);
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::{Ahead, ask_ahead, asked_ahead, asked_count, asking_ahead, wait_for_asked};
    use crate::read_trouble::{troubled_reads_for_tests, troubled_reads_here_for_tests};
    use std::path::Path;
    use std::time::{Duration, Instant};

    /// What the window asks of a video file's headers, each question once; how many readings of it this thread made.
    fn asked_of(file: &Path) -> u64 {
        let read = troubled_reads_here_for_tests();
        let _ = crate::undecoded_alone(file);
        let _ = crate::holds_sound_alone(file);
        let _ = crate::programmes(file);
        let _ = crate::sound_end::may_play_on(file);
        let _ = crate::mkv_probe::quick(file);
        let _ = crate::ts_stream_types(file);
        let _ = crate::audio_stream_languages(file);
        let _ = crate::embedded_subtitles(file);
        let _ = crate::unusable_subtitles(file);
        let _ = crate::file_chapters(file);
        troubled_reads_here_for_tests() - read
    }

    /// A file of 64 KiB that is no media at `path`: each question reads its head to find that.
    fn no_media(path: &Path) {
        std::fs::write(path, vec![0x5a_u8; 64 * 1024]).unwrap();
    }

    /// M6.1660: what the window asks of a file's headers is read once while the file stays as it is: it was read again for
    /// each question (whether it holds sound alone, its sound streams' languages, its subtitles, its chapters, whether it
    /// is Matroska), on the window's thread, a tenth of a second or more for each reading on a network drive.
    #[test]
    fn what_is_asked_of_a_files_headers_is_read_once() {
        let mark = "headers-asked-once";
        let dir = disccraft_test_support::TempDir::new(mark).unwrap();
        let file = dir.path().join(format!("{mark}.mkv"));
        no_media(&file);
        troubled_reads_for_tests(mark, Duration::ZERO, Some(u64::MAX));
        let (first, second) = (asked_of(&file), asked_of(&file));
        // (A file that changed is another: it is read again.)
        std::fs::write(&file, vec![0x5b_u8; 32 * 1024]).unwrap();
        let changed = asked_of(&file);
        troubled_reads_for_tests(mark, Duration::ZERO, None);
        assert!(first > 0 && changed > 0, "{first}, {changed}");
        assert_eq!(second, 0, "readings when asked again");
    }

    /// M6.1681: what is asked of a file's headers, and ahead of it, is kept while the readings of another file fail on another
    /// thread (a drive that is going, while the files of the others are read): asked again, nothing of the file is read, and
    /// what was asked ahead of it is not asked again in a while. (A failure of any file on any thread was taken for one of its:
    /// what was found was not kept, and was read again, 22 readings in a test run beside the others' failing ones, and what
    /// was asked ahead of it was asked again.)
    #[test]
    fn what_is_asked_of_a_file_is_kept_while_another_files_readings_fail() {
        let (mark, going) = ("kept-while-another-fails", "readings-of-a-drive-going");
        let (dir, other_dir) = (
            disccraft_test_support::TempDir::new(mark).unwrap(),
            disccraft_test_support::TempDir::new(going).unwrap(),
        );
        let (file, other) = (
            dir.path().join(format!("{mark}.mkv")),
            other_dir.path().join("other.ts"),
        );
        no_media(&file);
        no_media(&other);
        // (Its readings counted, each a little later, while the other's fail all the while.)
        troubled_reads_for_tests(mark, Duration::from_millis(2), Some(u64::MAX));
        troubled_reads_for_tests(going, Duration::ZERO, Some(0));
        let wait = Duration::from_millis(200);
        crate::again_waits_for_tests(mark, Some(wait));
        let stop = std::sync::atomic::AtomicBool::new(false);
        let failed_before = crate::read_trouble::failures();
        let ((first, second, kept), failed) = std::thread::scope(|scope| {
            let failing = scope.spawn(|| {
                while !stop.load(std::sync::atomic::Ordering::Relaxed) {
                    let _ = crate::read_trouble::read_file(&other);
                    std::thread::sleep(Duration::from_millis(1));
                }
            });
            let (first, second) = (asked_of(&file), asked_of(&file));
            ask_ahead(&file, Ahead::Import);
            let began = Instant::now();
            while asking_ahead(&file, Ahead::Import) {
                assert!(began.elapsed() < disccraft_test_support::LONGEST_WAIT);
                std::thread::sleep(Duration::from_millis(5));
            }
            std::thread::sleep(wait + wait / 2);
            let kept = asked_ahead(&file, Ahead::Import);
            stop.store(true, std::sync::atomic::Ordering::Relaxed);
            let _ = failing.join();
            (
                (first, second, kept),
                crate::read_trouble::failures() - failed_before,
            )
        });
        troubled_reads_for_tests(mark, Duration::ZERO, None);
        troubled_reads_for_tests(going, Duration::ZERO, None);
        crate::again_waits_for_tests(mark, None);
        assert!(
            first > 0 && failed > 10,
            "{first} readings, {failed} failures of the other"
        );
        assert_eq!(
            (second, kept),
            (0, true),
            "readings when asked again, asked ahead kept"
        );
    }

    /// M6.1660: what is found of a file while a reading of it fails (a network drive that went on the way) is not kept: a
    /// thread that waits asks again, and what is found then is kept. The window's thread (which does not wait) is given what
    /// was found, without reading the file again.
    #[test]
    fn what_is_found_while_a_reading_fails_is_asked_again() {
        let mark = "found-while-failing";
        let dir = disccraft_test_support::TempDir::new(mark).unwrap();
        let file = dir.path().join(format!("{mark}.ts"));
        no_media(&file);
        let asked = || {
            let read = troubled_reads_here_for_tests();
            let found = (
                crate::holds_sound_alone(&file),
                crate::embedded_subtitles(&file).len(),
            );
            (found, troubled_reads_here_for_tests() - read)
        };
        // Its first 16 bytes are read, the rest fails.
        troubled_reads_for_tests(mark, Duration::ZERO, Some(16));
        let failing = asked();
        troubled_reads_for_tests(mark, Duration::ZERO, Some(u64::MAX));
        let window = {
            let _pass = crate::NoWait::begin(true);
            asked()
        };
        let (again, then) = (asked(), asked());
        troubled_reads_for_tests(mark, Duration::ZERO, None);
        assert_eq!(window, (failing.0, 0), "the window's");
        assert!(failing.1 > 0 && again.1 > 0, "{failing:?}, {again:?}");
        assert_eq!(then, (again.0, 0), "asked once read whole");
    }

    /// M6.1660: what is asked ahead of a file while a reading of it fails is asked again in a while; once it is read whole,
    /// it is not.
    #[test]
    fn what_is_asked_ahead_while_a_reading_fails_is_asked_again() {
        let mark = "asked-ahead-while-failing";
        let dir = disccraft_test_support::TempDir::new(mark).unwrap();
        let file = dir.path().join(format!("{mark}.ts"));
        no_media(&file);
        let wait = Duration::from_millis(500);
        crate::again_waits_for_tests(mark, Some(wait));
        let asked = || {
            ask_ahead(&file, Ahead::Import);
            let began = Instant::now();
            while asking_ahead(&file, Ahead::Import) {
                assert!(began.elapsed() < disccraft_test_support::LONGEST_WAIT);
                std::thread::sleep(Duration::from_millis(5));
            }
            asked_ahead(&file, Ahead::Import)
        };
        troubled_reads_for_tests(mark, Duration::ZERO, Some(16));
        let failing = asked();
        std::thread::sleep(wait + wait / 2);
        let later = asked_ahead(&file, Ahead::Import);
        troubled_reads_for_tests(mark, Duration::ZERO, None);
        let read = asked();
        std::thread::sleep(wait + wait / 2);
        let kept = asked_ahead(&file, Ahead::Import);
        crate::again_waits_for_tests(mark, None);
        assert_eq!(
            (failing, later, read, kept),
            (true, false, true, true),
            "asked while it failed, its time up, asked again, kept"
        );
    }

    /// M6.1660: once what the window asks of a file is asked ahead of it, on a thread of its own, the window's thread (which
    /// does not wait) finds it known: it reads nothing of the file. Asked once of the file as it is.
    #[test]
    fn what_is_asked_ahead_is_not_read_on_the_windows_thread() {
        let mark = "not-read-on-the-window";
        let dir = disccraft_test_support::TempDir::new(mark).unwrap();
        let file = dir.path().join(format!("{mark}.m2ts"));
        no_media(&file);
        assert!(!asked_ahead(&file, Ahead::Timeline));
        ask_ahead(&file, Ahead::Timeline);
        let began = Instant::now();
        while asking_ahead(&file, Ahead::Timeline) || crate::warming(&file) {
            assert!(began.elapsed() < disccraft_test_support::LONGEST_WAIT);
            std::thread::sleep(Duration::from_millis(5));
        }
        let all = [Ahead::Import, Ahead::Probe, Ahead::Timeline];
        let asked = all.map(|what| asked_ahead(&file, what));
        troubled_reads_for_tests(mark, Duration::ZERO, Some(u64::MAX));
        let read = {
            let _window = crate::NoWait::begin(true);
            asked_of(&file)
        };
        // (Asked again, it is not begun again.)
        ask_ahead(&file, Ahead::Timeline);
        let again = asking_ahead(&file, Ahead::Timeline);
        troubled_reads_for_tests(mark, Duration::ZERO, None);
        assert_eq!(asked, [true; 3], "asked ahead: import, probe, timeline");
        assert_eq!(
            (read, again),
            (0, false),
            "readings on the window's thread, asked again"
        );
    }

    /// M6.1704: a wait for what is asked ahead ([`wait_for_asked`]) ends as soon as an asking ends: the window, waiting a
    /// moment for what is asked ahead of the files of a drop, slept 5 ms at a time, longer than a local file is asked.
    #[test]
    fn a_wait_for_what_is_asked_ends_as_soon_as_it_is() {
        let mark = "wait-for-asked";
        let dir = disccraft_test_support::TempDir::new(mark).unwrap();
        let file = dir.path().join(format!("{mark}.mkv"));
        no_media(&file);
        let delay = Duration::from_millis(200);
        crate::slow_opens_for_tests(mark, delay);
        let began = Instant::now();
        ask_ahead(&file, Ahead::Import);
        // (Others' askings may end meanwhile: it waits again until this one has ended.)
        loop {
            let seen = asked_count();
            if !asking_ahead(&file, Ahead::Import) {
                break;
            }
            assert!(began.elapsed() < disccraft_test_support::LONGEST_WAIT);
            wait_for_asked(seen, Duration::from_secs(60));
        }
        let waited = began.elapsed();
        crate::slow_opens_for_tests(mark, Duration::ZERO);
        assert!(asked_ahead(&file, Ahead::Import));
        assert!(
            waited >= delay && waited < Duration::from_secs(30),
            "waited {waited:?} for an asking of {delay:?}"
        );
    }
}
