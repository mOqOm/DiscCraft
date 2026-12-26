//! M12.31 check: with the probe cache on, the index of a transport stream (craft-media's, built by reading the
//! whole file) is kept in the cache folder, an open in a later run takes it from there, and the cache's Clean
//! removes it. Needs the `h264_1080i_short.m2ts` fixture (made by the Blu-ray tests with ffmpeg); skipped without.
//!
//! M9.174: craft-media knows the index of a source that says which version of its bytes it holds (a file) by that
//! version. DiscCraft's own reads of the stream (`ts_index`: what goes on a disc as it is, its sound and subtitles) read
//! the file itself. The media reader's (FilmCraft's, which asks about the file and shows its pictures) gives no version:
//! the fork of craft-libs keeps its index too, apart (`mpegts2u-`), until FilmCraft passes a version.

#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_test_support::fixtures;
use std::path::{Path, PathBuf};

fn open(path: &Path) -> craft_media::mpegts::File {
    // (A file, as DiscCraft reads one: its version is what the index store knows it by. M9.174)
    let source = std::fs::File::open(path).unwrap();
    craft_media::mpegts::open(&source).unwrap()
}

/// What an open gives that DiscCraft reads: each stream's units.
fn units(file: &craft_media::mpegts::File) -> Vec<usize> {
    file.streams
        .iter()
        .map(|stream| stream.units.len())
        .collect()
}

/// One test: the cache folder and the index store are the process's.
#[test]
fn transport_stream_indexes_are_kept_in_the_cache() {
    let fixture = fixtures().join("h264_1080i_short.m2ts");
    if !fixture.is_file() {
        eprintln!("h264_1080i_short.m2ts fixture not found; skipping");
        return;
    }
    let dir = std::env::temp_dir().join(format!("disccraft-tsindex-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let video = dir.join("camera.m2ts");
    std::fs::copy(&fixture, &video).unwrap();
    // Read through, as without the cache.
    let scanned = units(&open(&video));
    assert!(scanned.iter().any(|count| *count > 0), "{scanned:?}");

    let cache = dir.join("cache");
    disccraft_transcode::enable_probe_cache(&cache);
    let indexes = || -> Vec<PathBuf> {
        std::fs::read_dir(cache.join("ts-index"))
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
    // Asked about by the media reader (FilmCraft's, which gives no version of the file): its index is kept apart.
    assert!(disccraft_transcode::probe_video(&video).is_ok());
    let unversioned = kept("mpegts2u-");
    assert_eq!(indexes().len(), 1, "{:?}", indexes());
    // Read by DiscCraft itself: its index, known by the file's version, goes to the cache folder too.
    assert!(disccraft_transcode::ts_index::open(&video).is_some());
    let versioned = kept("mpegts2-");
    assert_eq!(indexes().len(), 2, "{:?}", indexes());
    let (media_written, own_written) = (written(&unversioned), written(&versioned));

    // Later opens (as the next run's) take them from there: the same units, nothing written again. The media reader's
    // own open (a new reader, not the one the probe left open) shows the file's pictures from its kept index.
    assert_eq!(units(&open(&video)), scanned);
    let reader = disccraft_transcode::FrameReader::open_own(&video).unwrap();
    assert!(reader.frame(0.0).is_ok());
    assert_eq!(written(&versioned), own_written);
    assert_eq!(written(&unversioned), media_written);
    assert_eq!(indexes().len(), 2, "{:?}", indexes());

    // Clean (Encore's Media Cache Database) takes them away.
    assert!(disccraft_transcode::clear_probe_cache().removed >= 2);
    assert!(indexes().is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}
