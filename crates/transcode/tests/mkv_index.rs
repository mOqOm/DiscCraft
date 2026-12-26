//! M12.27 check: with the probe cache on, the sample tables of a Matroska file (craft-media's index, whose scan
//! reads most of the file) are kept in the cache folder, an open in a later run takes them from there, and the
//! cache's Clean removes them. Needs the `h264_1080i.mkv` fixture (made by the Blu-ray tests with ffmpeg); skipped
//! without.
//!
//! M9.174: craft-media knows the tables of a source that says which version of its bytes it holds (a file) by that
//! version. DiscCraft's own reads of the file read the file itself. The media reader's (FilmCraft's, which opens it to show
//! its pictures) gives no version: the fork of craft-libs keeps its tables too, apart (`mkv2u-`), until FilmCraft passes
//! a version.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_test_support::fixtures;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// One test: the cache folder and the index store are the process's.
#[test]
fn matroska_indexes_are_kept_in_the_cache() {
    let fixture = fixtures().join("h264_1080i.mkv");
    if !fixture.is_file() {
        eprintln!("h264_1080i.mkv fixture not found; skipping");
        return;
    }
    let dir = std::env::temp_dir().join(format!("disccraft-mkvindex-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let video = dir.join("camera.mkv");
    std::fs::copy(&fixture, &video).unwrap();
    let cache = dir.join("cache");
    disccraft_transcode::enable_probe_cache(&cache);

    let indexes = || -> Vec<PathBuf> {
        std::fs::read_dir(cache.join("mkv-index"))
            .map(|entries| {
                entries
                    .filter_map(Result::ok)
                    .map(|entry| entry.path())
                    .filter(|path| path.extension().is_some_and(|ext| ext == "idx"))
                    .collect()
            })
            .unwrap_or_default()
    };
    let kept = |prefix: &str| -> PathBuf {
        let named: Vec<PathBuf> = indexes()
            .into_iter()
            .filter(|path| {
                path.file_name()
                    .and_then(|name| name.to_str())
                    .is_some_and(|name| name.starts_with(prefix))
            })
            .collect();
        assert_eq!(named.len(), 1, "{prefix}: {:?}", indexes());
        named[0].clone()
    };
    let written = |path: &Path| std::fs::metadata(path).unwrap().modified().unwrap();

    // Opened as media (FilmCraft's reader, which gives no version of the file): its tables are kept apart.
    disccraft_transcode::warm(&video);
    let start = Instant::now();
    while disccraft_transcode::warming(&video) || !disccraft_transcode::media_open(&video) {
        assert!(
            start.elapsed() < disccraft_test_support::LONGEST_WAIT,
            "never opened"
        );
        std::thread::sleep(Duration::from_millis(20));
    }
    let unversioned = kept("mkv2u-");
    assert_eq!(indexes().len(), 1, "{:?}", indexes());
    // Read by DiscCraft itself (the kinds of its pictures, from its sample tables): its index, known by the file's
    // version, goes to the cache folder too.
    let _ = disccraft_transcode::other_kinds(&video);
    let versioned = kept("mkv2-");
    assert_eq!(indexes().len(), 2, "{:?}", indexes());
    let (media_written, own_written) = (written(&unversioned), written(&versioned));

    // The media reader's own open (a new reader, as the next run's) shows the file's pictures from its kept tables.
    let reader = disccraft_transcode::FrameReader::open_own(&video).unwrap();
    assert!(reader.frame(0.0).is_ok());
    assert_eq!(written(&unversioned), media_written);
    // A later open by DiscCraft takes the tables from there: the same tables, nothing written again.
    let file = std::fs::File::open(&video).unwrap();
    let opened = craft_media::matroska::open(file).unwrap();
    assert!(opened.indexed);
    let video_track = opened
        .tracks
        .iter()
        .find(|track| track.kind == craft_media::matroska::TrackKind::Video)
        .unwrap();
    assert_eq!(video_track.samples.len(), 90);
    assert_eq!(written(&versioned), own_written);
    assert_eq!(indexes().len(), 2, "{:?}", indexes());

    // Clean (Encore's Media Cache Database) takes them away.
    assert!(disccraft_transcode::clear_probe_cache().removed >= 2);
    assert!(indexes().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
