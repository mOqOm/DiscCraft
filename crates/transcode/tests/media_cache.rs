//! M12.13 check: a media file is opened once and shared, what it was found to be is remembered on disk between
//! runs, and a file can be opened ahead on its own thread while the caller asks whether it is ready. Needs the
//! `ntsc.m2v` fixture (made by the other tests with ffmpeg); skipped without.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_test_support::fixtures;
use disccraft_transcode::{
    cached_blob, enable_probe_cache, media_open, probe_ready, probe_video, store_blob, warm,
    warming,
};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

fn fixture() -> Option<PathBuf> {
    let path = fixtures().join("ntsc.m2v");
    path.is_file().then_some(path)
}

fn wait_until(what: &str, done: &dyn Fn() -> bool) {
    let start = Instant::now();
    while !done() {
        assert!(
            start.elapsed() < disccraft_test_support::LONGEST_WAIT,
            "{what}"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
}

/// One test: the cache folder is the process's.
#[test]
fn media_is_opened_once_remembered_and_warmed() {
    let Some(fixture) = fixture() else {
        eprintln!("ntsc.m2v fixture not found; skipping");
        return;
    };
    let dir = std::env::temp_dir().join(format!("disccraft-mediacache-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let video = dir.join("clip.m2v");
    std::fs::copy(&fixture, &video).unwrap();

    // Nothing is known of a file that was never opened; a file that is not there has nothing to wait for.
    assert!(!probe_ready(&video) && !media_open(&video));
    assert!(probe_ready(&dir.join("missing.mkv")));

    // Opened ahead on its own thread: ready a moment later, and then asked about at once.
    warm(&video);
    warm(&video);
    wait_until("the file was never ready", &|| probe_ready(&video));
    wait_until("the opening never ended", &|| !warming(&video));
    assert!(media_open(&video));
    let effort = disccraft_test_support::Effort::start();
    let first = probe_video(&video).unwrap();
    let again = probe_video(&video).unwrap();
    assert_eq!(first, again);
    assert!((first.width, first.height) == (720, 480) && first.seconds > 1.0);
    effort.assert_within(Duration::from_secs(2), "asking twice about an open file");

    // With a cache folder, what the file is goes to disk, keyed by its path, size and time...
    let cache = dir.join("cache");
    enable_probe_cache(&cache);
    let copy = dir.join("copy.m2v");
    std::fs::copy(&fixture, &copy).unwrap();
    let probed = probe_video(&copy).unwrap();
    let facts = std::fs::read_to_string(cache.join("media-facts.tsv")).unwrap();
    let line = facts
        .lines()
        .find(|line| line.starts_with("video\t") && line.contains("copy.m2v"))
        .unwrap_or_else(|| panic!("{facts}"));
    assert!(
        line.ends_with(&format!(",{},{},", 720, 480)) || line.contains(",720,480,"),
        "{line}"
    );
    // ...and is read back by the next run (here: the folder named again) without opening the file.
    enable_probe_cache(&cache);
    let never_opened = dir.join("moved.m2v");
    std::fs::rename(&copy, &never_opened).unwrap();
    assert!(!probe_ready(&never_opened), "another path is another file");
    std::fs::rename(&never_opened, &copy).unwrap();
    assert!(probe_ready(&copy));
    assert_eq!(probe_video(&copy).unwrap(), probed);
    assert_eq!(
        disccraft_transcode::probe_seconds(&copy).unwrap(),
        probed.seconds
    );
    // A changed file is not the file that was remembered.
    let mut bytes = std::fs::read(&copy).unwrap();
    bytes.extend_from_slice(&[0, 0, 1, 0xB7]);
    std::fs::write(&copy, bytes).unwrap();
    assert!(disccraft_transcode::cached_blob("thumb", &copy).is_none());

    // Thumbnails are kept beside the facts.
    assert_eq!(cached_blob("thumb", &video), None);
    store_blob("thumb", &video, &[1, 2, 3]);
    assert_eq!(cached_blob("thumb", &video), Some(vec![1, 2, 3]));
    store_blob("../evil", &video, &[9]);
    assert!(!dir.join("evil").exists() && cached_blob("../evil", &video).is_none());

    // Cleaning the cache (Preferences ▸ Media) forgets the facts and the thumbnails, and nothing else in the
    // folder; the file is read again when next asked about.
    assert_eq!(disccraft_transcode::probe_cache_dir(), Some(cache.clone()));
    let foreign = cache.join("notes.txt");
    std::fs::write(&foreign, b"kept").unwrap();
    assert!(disccraft_transcode::clear_probe_cache().removed >= 2);
    assert!(!cache.join("media-facts.tsv").exists());
    assert_eq!(cached_blob("thumb", &video), None);
    assert!(foreign.is_file());
    assert_eq!(disccraft_transcode::clear_probe_cache().removed, 0);
    store_blob("thumb", &video, &[4]);
    assert_eq!(cached_blob("thumb", &video), Some(vec![4]));

    // A file that is no media is given up on once: it counts as ready (asking fails at once, as before).
    let junk = dir.join("junk.mkv");
    std::fs::write(&junk, b"this is not a movie").unwrap();
    assert!(!probe_ready(&junk));
    warm(&junk);
    wait_until("the junk file was never given up on", &|| {
        probe_ready(&junk)
    });
    assert!(probe_video(Path::new(&junk)).is_err());

    many_threads_write_whole_lines(&dir, &fixture, &cache);
    a_line_cut_short_is_not_taken(&dir.join("cut"));
    let _ = std::fs::remove_dir_all(&dir);
}

/// M6.1566: a last line cut short (the disk was full, the program was killed) in the facts' file of the cache folder
/// `cache` is not taken for the fact it is the start of: here the pictures of a GOP, 18 cut to 1, which had a menu counted
/// eighteen times as large. The lines before it are, and the next one kept is on a line of its own.
fn a_line_cut_short_is_not_taken(cache: &Path) {
    use disccraft_transcode::{remember_answer, remembered_answer};
    let answer = |about: &str| remembered_answer("cut", about);
    enable_probe_cache(cache);
    remember_answer("cut", "before", "82135 149383 133827 16 18");
    remember_answer("cut", "last", "80891 158518 142500 16 18");
    let facts = cache.join("media-facts.tsv");
    let text = std::fs::read_to_string(&facts).unwrap();
    std::fs::write(&facts, text.strip_suffix("8\n").unwrap()).unwrap();
    enable_probe_cache(cache);
    let before = Some("82135 149383 133827 16 18".to_owned());
    assert_eq!(answer("before"), before);
    assert_eq!(answer("last"), None);
    remember_answer("cut", "after", "1 2 3 4 5");
    remember_answer("cut", "last", "80891 158518 142500 16 18");
    enable_probe_cache(cache);
    assert_eq!(answer("before"), before);
    assert_eq!(answer("after").as_deref(), Some("1 2 3 4 5"));
    assert_eq!(answer("last").as_deref(), Some("80891 158518 142500 16 18"));
    // (A whole file is added to as it was.)
    let text = std::fs::read_to_string(&facts).unwrap();
    remember_answer("cut", "more", "1");
    let more = std::fs::read_to_string(&facts).unwrap();
    assert_eq!(more, format!("{text}answer cut\tmore\t1\n"));
}

/// M6.1519: what many threads find at once is all written to the facts' file in `cache`, each line whole (written while
/// other threads keep more, without the facts held meanwhile): copies of `fixture` in `dir`.
fn many_threads_write_whole_lines(dir: &Path, fixture: &Path, cache: &Path) {
    let copies: Vec<PathBuf> = (0..16)
        .map(|copy| {
            let path = dir.join(format!("many-{copy}.m2v"));
            std::fs::copy(fixture, &path).unwrap();
            path
        })
        .collect();
    std::thread::scope(|scope| {
        for copy in &copies {
            let _ = scope.spawn(move || probe_video(copy).unwrap());
        }
    });
    let facts = std::fs::read_to_string(cache.join("media-facts.tsv")).unwrap();
    assert!(facts.ends_with('\n'), "{facts}");
    for line in facts.lines() {
        assert_eq!(line.matches('\t').count(), 4, "a torn line: {line:?}");
    }
    for copy in &copies {
        let name = copy.file_name().unwrap().to_string_lossy();
        let line = facts
            .lines()
            .find(|line| line.starts_with("video\t") && line.contains(&*name));
        assert!(line.is_some(), "{name} in {facts}");
    }
}
