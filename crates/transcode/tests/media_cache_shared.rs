//! M6.1457: programs that keep one media cache at the same time (the application and the command line) leave it whole.
//! Several processes, this test binary started again as workers, learn the same files, keep large blobs of their own of
//! them and read the others', while one makes the facts file long enough to be written again at each start and another
//! cleans the cache as Preferences ▸ Media ▸ Clean does. No line of the facts file is torn, no blob is read half written,
//! and nothing is left half written. Besides, nothing is written while writes are held (`NoCacheWrites`), and (M6.1502)
//! the parts that programs which ended while they wrote them left go at the next start and at Clean.

#![allow(clippy::unwrap_used, clippy::panic)]

use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
use disccraft_mpeg2venc::{Frame420, Standard};
use disccraft_test_support::TempDir;
use disccraft_test_support::m2ts::{Pes, m2ts};
use disccraft_transcode::{
    NoCacheWrites, cached_blob, clear_probe_cache, enable_probe_cache, probe_video, store_blob,
    stream_was_misplayed,
};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

/// What tells this binary, started again, which worker it is: `<role>|<number>|<cache folder>|<files' folder>`.
const WORKER: &str = "DISCCRAFT_TEST_CACHE_WORKER";
/// How long a blob is: large enough to take more than one write.
const BLOB: usize = 1 << 18;
/// The blobs' kind.
const KIND: &str = "shared";
/// How many files the workers learn.
const FILES: usize = 24;
/// How long the workers that go on until the others are done go on at most.
const LONGEST: Duration = Duration::from_secs(20);

/// Six flat NTSC pictures of MPEG-2 video, in a transport stream.
fn transport_stream() -> Vec<u8> {
    let frame = Frame420 {
        width: 720,
        height: 480,
        y: vec![90; 720 * 480],
        cb: vec![120; 360 * 240],
        cr: vec![140; 360 * 240],
    };
    let mut encoder = Encoder::new(EncoderConfig {
        standard: Standard::Ntsc,
        gop_size: 6,
        bitrate: 4_000_000,
        max_bitrate: 8_000_000,
        wide: false,
        format: Format::Sd,
        pulldown: false,
    })
    .unwrap();
    let mut payload: Vec<u8> = (0..6)
        .flat_map(|_| encoder.encode_frame(&frame).unwrap())
        .collect();
    payload.extend(encoder.finish());
    let pes = Pes {
        pid: 0x1011,
        stream_id: 0xE0,
        extension: None,
        pts: Some(90_000),
        payload,
    };
    m2ts(&[(0x1011, 0x02)], &[pes])
}

/// The media files in `dir`, sorted.
fn media(dir: &Path) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .flatten()
        .map(|entry| entry.path())
        .filter(|path| path.extension().is_some_and(|ext| ext == "m2ts"))
        .collect();
    files.sort();
    files
}

/// Whether `blob` is one that a worker kept whole: [`BLOB`] bytes, all of them the same.
fn is_whole(blob: &[u8]) -> bool {
    blob.len() == BLOB && blob.iter().all(|byte| Some(byte) == blob.first())
}

/// Reads the blob of each of `files` that is there: each is whole.
fn read_blobs(files: &[PathBuf]) {
    for file in files {
        if let Some(blob) = cached_blob(KIND, file) {
            assert!(
                is_whole(&blob),
                "a blob of {} bytes is not whole",
                blob.len()
            );
        }
    }
}

/// The files under `dir` and its folders.
fn all_files(dir: &Path) -> Vec<PathBuf> {
    let mut found = Vec::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let Ok(entries) = std::fs::read_dir(&folder) else {
            continue;
        };
        for path in entries.flatten().map(|entry| entry.path()) {
            if path.is_dir() {
                folders.push(path);
            } else {
                found.push(path);
            }
        }
    }
    found.sort();
    found
}

/// One worker, when this binary was started as one ([`WORKER`]).
#[test]
fn cache_worker() {
    let Ok(job) = std::env::var(WORKER) else {
        return;
    };
    let mut parts = job.split('|');
    let (Some(role), Some(number), Some(cache), Some(files)) =
        (parts.next(), parts.next(), parts.next(), parts.next())
    else {
        panic!("{job}");
    };
    let number: u8 = number.parse().unwrap();
    let (cache, files) = (Path::new(cache), media(Path::new(files)));
    let done = Path::new(cache).with_extension("done");
    let start = Instant::now();
    let go_on = || !done.exists() && start.elapsed() < LONGEST;
    enable_probe_cache(cache);
    match role {
        // Learns every file (its facts and its transport stream's index) and keeps a blob of each, reading the others'.
        "user" => {
            for round in 0..3_u8 {
                // (Each from a file of its own on.)
                for at in 0..files.len() {
                    let file = &files[(at + usize::from(number) * 5) % files.len()];
                    let _ = probe_video(file).unwrap();
                    let _ = stream_was_misplayed(file);
                    store_blob(KIND, file, &vec![number * 16 + round; BLOB]);
                    read_blobs(&files);
                    // Starts again (as another run would), reading the facts kept so far: a fact read half written
                    // fails the next look at its file.
                    enable_probe_cache(cache);
                }
            }
        }
        // Makes the facts file long (lines of its own, each written whole), so that each start writes it again.
        "lengthener" => {
            let facts = cache.join("media-facts.tsv");
            let dir = files.first().unwrap().parent().unwrap().to_path_buf();
            let mut line = 0_u32;
            while go_on() {
                use std::io::Write;
                for _ in 0..50 {
                    let mut block = String::new();
                    for _ in 0..50 {
                        line += 1;
                        let path = dir.join(format!("long-{number}-{line}.m2ts"));
                        block.push_str(&format!("video\t{}\t{line}\t{line}\t0\n", path.display()));
                    }
                    // (As the cache's own lines: not added while the file is being put in place by another.)
                    let opened = std::fs::OpenOptions::new()
                        .create(true)
                        .append(true)
                        .open(&facts);
                    if let Ok(mut file) = opened {
                        file.write_all(block.as_bytes()).unwrap();
                    }
                }
                enable_probe_cache(cache);
                read_blobs(&files);
            }
        }
        "leftovers" => leftovers(cache),
        // Cleans the cache over and over.
        "cleaner" => {
            while go_on() {
                let _ = clear_probe_cache();
                read_blobs(&files);
                std::thread::sleep(Duration::from_millis(15));
            }
        }
        other => panic!("{other}"),
    }
}

/// M6.1502: the worker of [`parts_that_ended_programs_left_go`], in the cache folder `cache` (a process of its own: the
/// cache's folder is the process's).
fn leftovers(cache: &Path) {
    std::fs::create_dir_all(cache.join("ts-index")).unwrap();
    let an_hour_ago = std::time::SystemTime::now() - Duration::from_secs(3_600);
    let made = |name: &str, old: bool| {
        let path = cache.join(name);
        std::fs::write(&path, b"part").unwrap();
        if old {
            let file = std::fs::File::options().write(true).open(&path).unwrap();
            file.set_modified(an_hour_ago).unwrap();
        }
        path
    };
    // Left by programs that were killed while they wrote them: the sound taken out of a transport stream, an index, the
    // facts written again, a thumbnail, the look at whether the folder can be written.
    let left = [
        made("ts-audio-0123456789abcdef.ac3.4242-0.part", true),
        made("ts-index/mpegts2-1-2.idx.4242-1.part", true),
        made("media-facts.tsv.4242-2.part", true),
        made("thumb-0123456789abcdef.bin.4242-3.part", true),
        made("written.4242-4.part", true),
    ];
    // Written now (by another DiscCraft keeping the cache), one that is new, and what is not the cache's.
    let open = made("ts-audio-0123456789abcded.ac3.4444-0.part", true);
    let writing = std::fs::File::options().append(true).open(&open).unwrap();
    let kept = [
        open.clone(),
        made("ts-audio-0123456789abcdee.ac3.4343-0.part", false),
        made("notes.txt.4242-5.part", true),
        made("thumb-0123456789abcdef.bin.x-1.part", true),
    ];
    enable_probe_cache(cache);
    for path in &left {
        // (Elsewhere, where whether one is open cannot be told, a day.)
        assert_eq!(path.exists(), !cfg!(windows), "{}", path.display());
    }
    for path in &kept {
        assert!(path.exists(), "{}", path.display());
    }
    drop(writing);
    let again = made("ts-audio-0123456789abcdef.ac3.4242-6.part", true);
    // The sound another DiscCraft takes out now (Clean took it away, and that DiscCraft went without it).
    let taking_out = made("ts-audio-0123456789abcdec.ac3.4545-0.part", false);
    let still_writing = std::fs::File::options()
        .append(true)
        .open(&taking_out)
        .unwrap();
    let thumbnail = made("thumb-0123456789abcdef.bin", false);
    #[cfg(windows)]
    let held = {
        use std::os::windows::fs::OpenOptionsExt as _;
        let held = made("tiny-0123456789abcdef.bin", false);
        std::fs::OpenOptions::new()
            .read(true)
            .share_mode(0)
            .open(held)
            .unwrap()
    };
    let cleaned = clear_probe_cache();
    assert!(!thumbnail.exists());
    assert!(taking_out.exists());
    drop(still_writing);
    assert_eq!(again.exists(), !cfg!(windows));
    if cfg!(windows) {
        // The thumbnail, the part left and the one let go now; the one held stays, and is told.
        assert_eq!((cleaned.removed, cleaned.kept), (3, 1), "{cleaned:?}");
        assert!(
            cleaned
                .why
                .as_deref()
                .is_some_and(|why| why.contains("(os error 32)")),
            "{cleaned:?}"
        );
    } else {
        assert_eq!((cleaned.removed, cleaned.kept, cleaned.why), (1, 0, None));
    }
    #[cfg(windows)]
    drop(held);
}

/// M6.1502: the parts of the cache's files that programs which ended while they wrote them (killed while they waited for
/// another program to let go of the file they replace) left stayed for good, also after Clean. They go at the next start
/// and at Clean when they have not changed for a minute and nobody has them open (elsewhere for a day); one written now,
/// a new one and what is not the cache's stay. Clean tells the files it could not remove.
#[test]
fn parts_that_ended_programs_left_go() {
    if std::env::var_os(WORKER).is_some() {
        return;
    }
    let dir = TempDir::new("left-parts").unwrap();
    let (cache, files) = (dir.join("cache"), dir.join("files"));
    std::fs::create_dir_all(&files).unwrap();
    let mut worker = start("leftovers", 0, &cache, &files);
    assert!(
        worker.wait().unwrap().success(),
        "the leftovers worker failed"
    );
}

/// Starts this binary again as the worker `role`.
fn start(role: &str, number: u8, cache: &Path, files: &Path) -> std::process::Child {
    let job = format!("{role}|{number}|{}|{}", cache.display(), files.display());
    Command::new(std::env::current_exe().unwrap())
        .args(["cache_worker", "--exact", "--nocapture", "--test-threads=1"])
        .env(WORKER, job)
        // What the test binary says of its one test (a failure's message comes on the standard error).
        .stdout(Stdio::null())
        .spawn()
        .unwrap()
}

#[test]
fn programs_side_by_side_keep_one_cache_whole() {
    if std::env::var_os(WORKER).is_some() {
        return;
    }
    let dir = TempDir::new("shared-cache").unwrap();
    let (cache, files) = (dir.join("cache"), dir.join("files"));
    std::fs::create_dir_all(&files).unwrap();
    let stream = transport_stream();
    for number in 0..FILES {
        std::fs::write(files.join(format!("clip-{number:02}.m2ts")), &stream).unwrap();
    }
    let others = [
        start("lengthener", 8, &cache, &files),
        start("lengthener", 9, &cache, &files),
        start("cleaner", 10, &cache, &files),
    ];
    let users: Vec<_> = (0..4)
        .map(|number| start("user", number, &cache, &files))
        .collect();
    for mut user in users {
        assert!(user.wait().unwrap().success(), "a user failed");
    }
    std::fs::write(cache.with_extension("done"), b"").unwrap();
    for mut other in others {
        assert!(
            other.wait().unwrap().success(),
            "the lengthener or the cleaner failed"
        );
    }

    // Every line of the facts is one a worker wrote whole: a kind, a file of the files' folder, its size and time, and
    // a value.
    let folder = std::path::absolute(&files).unwrap().display().to_string();
    let facts = std::fs::read_to_string(cache.join("media-facts.tsv")).unwrap_or_default();
    for line in facts.lines() {
        let fields: Vec<&str> = line.split('\t').collect();
        let whole = fields.len() == 5
            && !fields[0].is_empty()
            && fields[1].starts_with(&folder)
            && fields[1].ends_with(".m2ts")
            && fields[2].parse::<u64>().is_ok()
            && fields[3].parse::<u128>().is_ok()
            && !fields[4].is_empty();
        assert!(whole, "a torn line: {line:?}");
    }
    let kept = all_files(&cache);
    assert!(
        !kept
            .iter()
            .any(|path| path.to_string_lossy().ends_with(".part")),
        "left half written: {kept:?}"
    );
    for path in kept
        .iter()
        .filter(|path| path.extension().is_some_and(|ext| ext == "bin"))
    {
        assert!(
            is_whole(&std::fs::read(path).unwrap()),
            "{}",
            path.display()
        );
    }
}

/// While writes are held, what is learnt of a file is known and nothing is written to the cache; afterwards it is.
#[test]
fn nothing_is_written_while_writes_are_held() {
    if std::env::var_os(WORKER).is_some() {
        return;
    }
    let dir = TempDir::new("unwritten-cache").unwrap();
    let cache = dir.join("cache");
    let file = dir.join("clip.m2ts");
    std::fs::write(&file, transport_stream()).unwrap();
    enable_probe_cache(&cache);
    let before = all_files(&cache);
    {
        let _held = NoCacheWrites::new();
        let probe = probe_video(&file).unwrap();
        assert_eq!((probe.width, probe.height), (720, 480));
        let _ = stream_was_misplayed(&file);
        store_blob(KIND, &file, &vec![7; BLOB]);
        assert_eq!(cached_blob(KIND, &file), None);
        assert_eq!(all_files(&cache), before, "written while held");
        assert!(disccraft_transcode::probe_ready(&file));
    }
    store_blob(KIND, &file, &vec![7; BLOB]);
    assert!(cached_blob(KIND, &file).is_some_and(|blob| is_whole(&blob)));
    let _ = clear_probe_cache();
}
