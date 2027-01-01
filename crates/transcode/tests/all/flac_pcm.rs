//! Compare the original FLAC samples with the LPCM intermediate read by the disc muxer.

use std::{
    path::Path,
    process::Command,
    time::{Duration, Instant},
};

use disccraft_test_support::{LONGEST_WAIT, TempDir, ffmpeg};
use disccraft_transcode::{
    BluRayFlac, NoWait, fail_flac_probes_for_tests, flac_probes_for_tests, look_at_flac,
    looking_at_any_flac, looking_at_flac, not_waited, reads_here_for_tests,
    slow_flac_probes_for_tests,
};

fn make_flac(
    ffmpeg: &Path,
    path: &Path,
    signal: &str,
    format: &str,
) -> Result<(), Box<dyn std::error::Error>> {
    let output = Command::new(ffmpeg)
        .args([
            "-v",
            "error",
            "-f",
            "lavfi",
            "-i",
            signal,
            "-c:a",
            "flac",
            "-sample_fmt",
            format,
        ])
        .arg(path)
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(())
}

fn pcm(ffmpeg: &Path, path: &Path) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let output = Command::new(ffmpeg)
        .args(["-v", "error", "-i"])
        .arg(path)
        .args(["-f", "s24le", "-c:a", "pcm_s24le", "-"])
        .output()?;
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(output.stdout)
}

#[test]
fn preserves_24_bit_multichannel_and_16_bit_stereo_flac() -> Result<(), Box<dyn std::error::Error>>
{
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found: skipped");
        return Ok(());
    };
    let dir = TempDir::new("bd-flac-lpcm")?;
    for (name, signal, format, bitrate) in [
        (
            "surround",
            "aevalsrc=-1|0.99|0.3|-0.2|0.15|-0.125|0.09|-0.055:c=7.1:s=96000:d=0.1",
            "s32",
            18_432_000,
        ),
        (
            "stereo",
            "aevalsrc=-1|0.99:c=stereo:s=48000:d=0.1",
            "s16",
            1_536_000,
        ),
    ] {
        let input = dir.path().join(format!("{name}.flac"));
        let output = input.with_extension("wav");
        make_flac(&ffmpeg, &input, signal, format)?;
        let flac = BluRayFlac::probe(&input).ok_or("compatible FLAC was rejected")?;
        assert_eq!(flac.bitrate(), bitrate);
        // M6.1089: one with another name too, and after a tag of the kind MP3 files have (here 3 bytes of padding).
        let renamed = dir.path().join(format!("{name}.bin"));
        std::fs::copy(&input, &renamed)?;
        assert_eq!(BluRayFlac::probe(&renamed), Some(flac));
        let mut tagged = b"ID3\x04\0\0\0\0\0\x03\0\0\0".to_vec();
        tagged.extend(std::fs::read(&input)?);
        std::fs::write(&renamed, tagged)?;
        assert!(disccraft_transcode::is_flac(&renamed));
        flac.write_wav(&input, &output)?;
        assert!(
            pcm(&ffmpeg, &input)? == pcm(&ffmpeg, &output)?,
            "PCM differs for {name}"
        );
        let bytes = std::fs::read(output)?;
        assert!(disccraft_psmux::es::parse_wav_for_bd(&bytes).is_ok());
    }
    Ok(())
}

#[test]
fn leaves_out_of_profile_flac_to_the_existing_transcoder() -> Result<(), Box<dyn std::error::Error>>
{
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found: skipped");
        return Ok(());
    };
    let dir = TempDir::new("bd-invalid-flac-lpcm")?;
    let input = dir.path().join("44k.flac");
    make_flac(&ffmpeg, &input, "sine=r=44100:d=0.1", "s16")?;
    assert!(BluRayFlac::probe(&input).is_none() && disccraft_transcode::is_flac(&input));
    // What another file is called does not make it one.
    let wav = dir.path().join("sound.flac");
    std::fs::write(&wav, b"RIFF\x04\0\0\0WAVE")?;
    assert!(!disccraft_transcode::is_flac(&wav));
    assert!(!disccraft_transcode::is_flac(&dir.path().join("gone.flac")));
    Ok(())
}

/// M6.1723: what is found of a FLAC file for a Blu-ray ([`BluRayFlac::probe`]) is found once while the file stays as it is,
/// on a thread of its own for a thread that does not wait (the window's pass, which decoded all of it at each estimate and
/// at the start of the Project Preview: 7.5 times the file in one pass); a thread that waits for it meanwhile waits for that
/// finding; what could not be found is not kept (found again for a thread that waits, not for one that does not); and the
/// media cache remembers it for the next run of the program, whose window has it at once.
#[test]
fn a_flac_file_is_found_once_and_not_on_a_thread_that_does_not_wait()
-> Result<(), Box<dyn std::error::Error>> {
    const NAME: &str = "a_flac_file_is_found_once_and_not_on_a_thread_that_does_not_wait";
    if let Some(file) = std::env::var_os("DISCCRAFT_M1723_FLAC") {
        return in_another_run(Path::new(&file));
    }
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found: skipped");
        return Ok(());
    };
    let dir = TempDir::new("m1723-flac")?;
    let flac = dir.path().join("m1723-flac.flac");
    make_flac(
        &ffmpeg,
        &flac,
        "aevalsrc=-1|0.99:c=stereo:s=48000:d=4",
        "s16",
    )?;
    let failing = dir.path().join("m1723-flac-fails.flac");
    std::fs::copy(&flac, &failing)?;
    let (mark, fails) = ("m1723-flac.flac", "m1723-flac-fails.flac");
    let _ = (flac_probes_for_tests(mark), flac_probes_for_tests(fails));
    disccraft_transcode::count_reads_for_tests();
    // While it is found (slowly: a long file on a hard disk), a thread that does not wait is told none, reads no more than its
    // first bytes, and is told it did not wait; a thread that waits waits for that finding, and is told what it found.
    slow_flac_probes_for_tests(mark, LONGEST_WAIT);
    let unwaited = {
        let _wait = NoWait::begin(true);
        let (before, read) = (not_waited(), reads_here_for_tests().bytes);
        let found = BluRayFlac::probe(&flac);
        (
            found,
            reads_here_for_tests().bytes - read < 1024,
            not_waited() != before,
            looking_at_flac(&flac),
            looking_at_any_flac(),
        )
    };
    let waiting = {
        let flac = flac.clone();
        std::thread::spawn(move || BluRayFlac::probe(&flac))
    };
    std::thread::sleep(Duration::from_millis(300));
    let waited_for = !waiting.is_finished();
    slow_flac_probes_for_tests(mark, Duration::ZERO);
    let waited = waiting.join().map_err(|_| "the thread that waits ended")?;
    let found = waited.ok_or("compatible FLAC was rejected")?;
    // Known from now on, also to a thread that does not wait (which reads nothing of it).
    let known = {
        let _wait = NoWait::begin(true);
        let (before, read) = (not_waited(), reads_here_for_tests().bytes);
        (
            BluRayFlac::probe(&flac),
            reads_here_for_tests().bytes - read,
            not_waited() == before,
            look_at_flac(&flac),
        )
    };
    assert_eq!(
        (
            unwaited,
            waited_for,
            found.bitrate(),
            known,
            flac_probes_for_tests(mark)
        ),
        (
            (None, true, true, true, true),
            true,
            1_536_000,
            (Some(found), 0, true, false),
            1
        )
    );
    // One that could not be read (a drive that went away on the way): not kept, found again for a thread that waits.
    fail_flac_probes_for_tests(fails, true);
    let failed = BluRayFlac::probe(&failing);
    let not_again = {
        let _wait = NoWait::begin(true);
        let before = not_waited();
        (BluRayFlac::probe(&failing), not_waited() == before)
    };
    let counted = flac_probes_for_tests(fails);
    // (What the user asks to be checked now finds it again, on a thread of its own.)
    let looked_again = look_at_flac(&failing);
    let started = Instant::now();
    while looking_at_flac(&failing) && started.elapsed() < LONGEST_WAIT {
        std::thread::sleep(Duration::from_millis(10));
    }
    fail_flac_probes_for_tests(fails, false);
    let again = BluRayFlac::probe(&failing);
    assert_eq!(
        (
            failed,
            not_again,
            counted,
            looked_again,
            again,
            flac_probes_for_tests(fails)
        ),
        (None, (None, true), 1, true, Some(found), 3)
    );
    // The next runs of the program, with the media cache of the first.
    let cache = dir.path().join("cache");
    let name = module_path!()
        .split_once("::")
        .map_or_else(|| NAME.to_owned(), |(_, path)| format!("{path}::{NAME}"));
    for run in ["first", "next"] {
        let again = Command::new(std::env::current_exe()?)
            .args([name.as_str(), "--exact", "--nocapture"])
            .env("DISCCRAFT_M1723_FLAC", &flac)
            .env("DISCCRAFT_M1723_CACHE", &cache)
            .env("DISCCRAFT_M1723_RUN", run)
            .output()?;
        let said = String::from_utf8_lossy(&again.stdout);
        assert!(
            again.status.success() && said.contains("test result: ok. 1 passed"),
            "{run}: {said}{}",
            String::from_utf8_lossy(&again.stderr)
        );
    }
    Ok(())
}

/// [`a_flac_file_is_found_once_and_not_on_a_thread_that_does_not_wait`] in a run of its own, with the media cache: the first
/// finds the FLAC file `file` (waiting for it), the next has it at once on a thread that does not wait, without finding it.
fn in_another_run(file: &Path) -> Result<(), Box<dyn std::error::Error>> {
    let cache = std::env::var_os("DISCCRAFT_M1723_CACHE").ok_or("no cache")?;
    disccraft_transcode::enable_probe_cache(Path::new(&cache));
    let mark = "m1723-flac.flac";
    let _ = flac_probes_for_tests(mark);
    if std::env::var("DISCCRAFT_M1723_RUN").is_ok_and(|run| run == "first") {
        assert!(BluRayFlac::probe(file).is_some());
        assert_eq!(flac_probes_for_tests(mark), 1);
        return Ok(());
    }
    let _wait = NoWait::begin(true);
    let before = not_waited();
    let found = BluRayFlac::probe(file);
    assert_eq!(
        (
            found.map(BluRayFlac::bitrate),
            not_waited() == before,
            flac_probes_for_tests(mark)
        ),
        (Some(1_536_000), true, 0)
    );
    Ok(())
}
