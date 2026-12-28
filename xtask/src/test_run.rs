//! `cargo xtask test` (M6.354): builds every test target, then runs the test binaries several at a time instead of
//! one after another as `cargo test` does. The whole takes about as long as its slowest binary.
//!
//! - **Order:** the slowest binaries of the last run start first (`target/xtask-test-times.tsv`).
//! - **Shared fixtures:** some binaries make the same file under `target/fixtures/` when it is missing. Until a
//!   run has passed with the fixtures there (`target/fixtures/.parallel-ready`), the binaries run one at a time.
//!   A binary that fails among others is run again alone before it counts as failed.
//! - **Hangs:** a binary whose log says nothing new for the timeout (no test of it ended) is stopped and fails
//!   (M6.349's hang held a run for 50 minutes). M6.1342: until then the timeout was for all of its tests together,
//!   which a slow or busy computer needs longer for with nothing wrong ([`Progress`]).
//! - **Output:** one line per binary as it finishes; the whole output of a failing one.
//! - **Temporary folder:** each binary gets `target/xtask-test-tmp` as its temporary folder; a passing run that
//!   leaves something of DiscCraft's there fails (M6.629, [`crate::test_temp`]). What the first run of a binary
//!   that then passed alone left to be looked at again goes beside the logs (M6.726).
//! - **Speed:** Windows is asked not to slow the binaries down to save power (M6.1342: [`FULL_SPEED`]).
//! - **Settings:** `DISCCRAFT_TEST_JOBS` (binaries at once; default a quarter of the logical CPUs, 2 to 8) and
//!   `DISCCRAFT_TEST_TIMEOUT` (seconds without a test ending; default 900).

use std::collections::{HashMap, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Arc, Mutex, mpsc};
use std::time::{Duration, Instant};

use crate::Result;
use crate::cargo_json;

/// One test binary to run.
#[derive(Debug, Clone, PartialEq)]
struct TestBinary {
    executable: PathBuf,
    package_dir: PathBuf,
    /// `package/target (kind)`, as the summary names it.
    label: String,
}

/// How a test binary's run went.
#[derive(Debug)]
struct Outcome {
    binary: TestBinary,
    seconds: f64,
    passed: bool,
    timed_out: bool,
    log: PathBuf,
}

pub fn run(root: &Path) -> Result<()> {
    let started = Instant::now();
    let build = cargo_json::build(root, &["test", "--workspace", "--all-targets", "--no-run"])?;
    let mut binaries: Vec<TestBinary> = build
        .artifacts
        .iter()
        .filter(|artifact| artifact.test && artifact.target != FULL_SPEED)
        .filter_map(|artifact| {
            let executable = artifact.executable.clone()?;
            let package = artifact
                .package_dir
                .file_name()
                .map(|name| name.to_string_lossy().into_owned())
                .unwrap_or_default();
            Some(TestBinary {
                executable,
                package_dir: artifact.package_dir.clone(),
                label: format!("{package}/{} ({})", artifact.target, artifact.kind),
            })
        })
        .collect();
    let full_speed = build
        .artifacts
        .iter()
        .find(|artifact| artifact.target == FULL_SPEED)
        .and_then(|artifact| artifact.executable.clone())
        .filter(|_| cfg!(windows));
    let built = started.elapsed().as_secs_f64();

    let target = root.join("target");
    let times_path = target.join("xtask-test-times.tsv");
    let times = read_times(&times_path);
    // Slowest first; a binary not seen before may be slow too.
    binaries.sort_by(|a, b| {
        let time = |binary: &TestBinary| times.get(&binary.label).copied().unwrap_or(f64::MAX);
        time(b).total_cmp(&time(a))
    });

    let ffmpeg = ffmpeg_available();
    let marker = target.join("fixtures").join(".parallel-ready");
    let ready = fs::read_to_string(&marker).is_ok_and(|text| text.trim() == marker_text(ffmpeg));
    let jobs = if ready { jobs() } else { 1 };
    let timeout = timeout();
    let logs = target.join("xtask-test-logs");
    fs::create_dir_all(&logs).map_err(|error| format!("{}: {error}", logs.display()))?;
    let temp = target.join("xtask-test-tmp");
    crate::test_temp::prepare(&temp)?;
    let places = Places {
        logs: &logs,
        temp: &temp,
        full_speed: full_speed.as_deref(),
    };
    println!(
        "==> {} test binaries, {jobs} at a time{}",
        binaries.len(),
        if ready {
            ""
        } else {
            " (the fixtures are made first: no run has passed with them yet)"
        }
    );

    let ran = Instant::now();
    let mut outcomes = run_all(&binaries, jobs, timeout, places);
    // A failure among others is tried again alone: two binaries may have made the same fixture at once.
    let mut retried = Vec::new();
    if jobs > 1 {
        for outcome in &mut outcomes {
            if !outcome.passed && !outcome.timed_out {
                println!("again alone: {}", outcome.binary.label);
                // The first log is kept beside the second: a test that fails only among others is worth finding.
                let first = outcome.log.with_extension("first.log");
                let _ = fs::rename(&outcome.log, &first);
                let failed_first = failed_tests(&fs::read_to_string(&first).unwrap_or_default());
                let again = run_one(&outcome.binary, timeout, places);
                if again.passed {
                    retried.push(format!(
                        "{}: {} (log: {})",
                        outcome.binary.label,
                        failed_first.join(", "),
                        first.display()
                    ));
                }
                *outcome = again;
            }
        }
    }
    let wall = ran.elapsed().as_secs_f64();

    write_times(&times_path, &outcomes);
    let failed: Vec<&Outcome> = outcomes.iter().filter(|outcome| !outcome.passed).collect();
    for outcome in &failed {
        println!("\n---- {} ----", outcome.binary.label);
        if outcome.timed_out {
            println!(
                "stopped after {:.0} s: no test ended in the last {} s, or it ran {MOST_TIMEOUTS} times that long",
                outcome.seconds,
                timeout.as_secs()
            );
        }
        println!("{}", fs::read_to_string(&outcome.log).unwrap_or_default());
    }
    let (passed_tests, failed_tests) = outcomes
        .iter()
        .map(|outcome| count_tests(&outcome.log))
        .fold((0, 0), |(p, f), (a, b)| (p + a, f + b));
    let sum: f64 = outcomes.iter().map(|outcome| outcome.seconds).sum();
    // M6.1625: and where ffmpeg is, how many tests looked for it and found none, and how many said they skipped something.
    let (not_found, skipped) = outcomes
        .iter()
        .map(|outcome| tool_notes(&fs::read_to_string(&outcome.log).unwrap_or_default()))
        .fold((0, 0), |(n, s), (a, b)| (n + a, s + b));
    println!(
        "==> tests: {passed_tests} passed, {failed_tests} failed in {} binaries; built in {built:.0} s, ran in \
         {wall:.0} s ({sum:.0} s one after another); ffmpeg: {}, not found by {not_found} tests (at most), \
         {skipped} said they skipped something (at least; docs/testing.md)",
        outcomes.len(),
        ffmpeg_place()
    );
    if !retried.is_empty() {
        println!(
            "warning: passed only when run again alone (a fixture made by two binaries at once, or a test that \
             depends on timing?):"
        );
        for retry in &retried {
            println!("  {retry}");
        }
    }
    if !failed.is_empty() {
        // What the failing tests left stays in the folder to be looked at; the next run empties it.
        return Err(format!("{} test binaries failed", failed.len()));
    }
    if let Some(parent) = marker.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let _ = fs::write(&marker, marker_text(ffmpeg));
    if !retried.is_empty() {
        // What the first runs left to be looked at again (their logs name it in the temporary folder).
        for record in crate::test_temp::keep_records(&temp, &logs) {
            println!(
                "  (what their first runs left to look at again is in {})",
                record.display()
            );
        }
    }
    let (left, others) = crate::test_temp::leftovers(&temp);
    if others > 0 {
        println!(
            "note: {others} files or folders of libraries and tools were left in the temporary folder (removed)"
        );
    }
    if left.is_empty() {
        crate::test_temp::remove(&temp);
        Ok(())
    } else {
        Err(format!(
            "the tests left {} files or folders in the temporary folder ({}): a test removes what it makes \
             (disccraft_test_support::TempDir does it even when the test fails):\n  {}",
            left.len(),
            temp.display(),
            left.join("\n  ")
        ))
    }
}

/// The example of disccraft-platform that has Windows not slow a program down to save power (M6.1342). Windows judges by
/// itself which programs to slow down, for minutes at a time, also while somebody uses the computer; what sets it off was
/// not found out. On a computer with two kinds of processors a program then got no time at all on the faster ones and did a
/// tenth of its work, and all of it again once it had asked not to be slowed down. A gate took 1,328 s that way instead of
/// 493, and the UI sweep ran out of its time. (A program of its own, as xtask calls no foreign function.)
const FULL_SPEED: &str = "full_speed";

/// Where a test binary's log and temporary files go, and the program that has it not slowed down.
#[derive(Clone, Copy)]
struct Places<'a> {
    logs: &'a Path,
    temp: &'a Path,
    full_speed: Option<&'a Path>,
}

/// Runs `binaries` `jobs` at a time (in the order given), printing each as it finishes.
fn run_all(
    binaries: &[TestBinary],
    jobs: usize,
    timeout: Duration,
    places: Places<'_>,
) -> Vec<Outcome> {
    let queue = Arc::new(Mutex::new(Queue {
        waiting: binaries.iter().cloned().collect(),
        card_busy: false,
    }));
    let (sender, receiver) = mpsc::channel::<Outcome>();
    std::thread::scope(|scope| {
        for _ in 0..jobs {
            let queue = Arc::clone(&queue);
            let sender = sender.clone();
            scope.spawn(move || {
                loop {
                    let next = queue.lock().map_or(Next::Done, |mut queue| queue.take());
                    let binary = match next {
                        Next::Done => break,
                        Next::Wait => {
                            std::thread::sleep(Duration::from_millis(50));
                            continue;
                        }
                        Next::Run(binary) => binary,
                    };
                    let outcome = run_one(&binary, timeout, places);
                    if on_the_card(&binary)
                        && let Ok(mut queue) = queue.lock()
                    {
                        queue.card_busy = false;
                    }
                    if sender.send(outcome).is_err() {
                        break;
                    }
                }
            });
        }
        drop(sender);
        let mut outcomes = Vec::new();
        for outcome in receiver {
            println!(
                "{} {:6.1} s  {}",
                if outcome.passed { "ok  " } else { "FAIL" },
                outcome.seconds,
                outcome.binary.label
            );
            outcomes.push(outcome);
        }
        outcomes
    })
}

/// The test binaries that use the graphics card (its encoder and decoder, its shaders): they do not run at the same
/// time as one another, the others run beside them (M6.638). Run among the rest, `disccraft_platform` stopped twice
/// with 0xc0000005 in the middle of its card's tests and `gpu_transcode` once in the middle of an encode on the card;
/// alone, or 30 times six at once, they did not.
const ON_THE_CARD: [&str; 4] = [
    "platform/disccraft_platform (lib)",
    "platform/gpu_conversion (test)",
    "platform/gpu_transcode (test)",
    "transcode/hd_hardware (test)",
];

fn on_the_card(binary: &TestBinary) -> bool {
    ON_THE_CARD.contains(&binary.label.as_str())
}

/// The binaries still to run, and whether one of [`ON_THE_CARD`] is running.
struct Queue {
    waiting: VecDeque<TestBinary>,
    card_busy: bool,
}

/// What a worker does next.
#[derive(Debug, PartialEq)]
enum Next {
    Run(TestBinary),
    /// Only binaries on the card are left while one runs.
    Wait,
    Done,
}

impl Queue {
    /// The first binary that may run now (in the order given).
    fn take(&mut self) -> Next {
        if self.waiting.is_empty() {
            return Next::Done;
        }
        let busy = self.card_busy;
        let Some(at) = self
            .waiting
            .iter()
            .position(|binary| !(busy && on_the_card(binary)))
        else {
            return Next::Wait;
        };
        let Some(binary) = self.waiting.remove(at) else {
            return Next::Wait;
        };
        if on_the_card(&binary) {
            self.card_busy = true;
        }
        Next::Run(binary)
    }
}

/// Runs one test binary in its package's directory (as `cargo test` does), its output to a log file and its
/// temporary files to the run's folder.
fn run_one(binary: &TestBinary, timeout: Duration, places: Places<'_>) -> Outcome {
    let name = binary
        .executable
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    let log = places.logs.join(format!("{name}.log"));
    let started = Instant::now();
    let mut outcome = Outcome {
        binary: binary.clone(),
        seconds: 0.0,
        passed: false,
        timed_out: false,
        log: log.clone(),
    };
    let spawned = fs::File::create(&log).and_then(|file| {
        let errors = file.try_clone()?;
        let mut command = Command::new(&binary.executable);
        crate::test_temp::apply(crate::without_xtask_env(&mut command), places.temp)
            .current_dir(&binary.package_dir)
            .env("CARGO_MANIFEST_DIR", &binary.package_dir)
            .stdin(Stdio::null())
            .stdout(Stdio::from(file))
            .stderr(Stdio::from(errors))
            .spawn()
    });
    let mut child = match spawned {
        Ok(child) => child,
        Err(error) => {
            let _ = fs::write(
                &log,
                format!("could not start {}: {error}", binary.executable.display()),
            );
            return outcome;
        }
    };
    if let Some(full_speed) = places.full_speed {
        // (Not taken: the binary runs as it would have.)
        let _ = Command::new(full_speed)
            .arg(child.id().to_string())
            .stdin(Stdio::null())
            .status();
    }
    let mut progress = Progress::new(started);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                outcome.passed = status.success();
                if !outcome.passed {
                    // A binary that stops without a word (a crash, an abort) leaves its exit code at least.
                    note_exit(&log, &format!("{status}"));
                }
                break;
            }
            Ok(None) if progress.is_stuck(length_of(&log), Instant::now(), timeout) => {
                let _ = child.kill();
                let _ = child.wait();
                outcome.timed_out = true;
                break;
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(50)),
            Err(_) => break,
        }
    }
    outcome.seconds = started.elapsed().as_secs_f64();
    outcome
}

/// How many times the timeout a test binary may run in all, whatever it says.
const MOST_TIMEOUTS: u32 = 4;

/// M6.1342: whether a test binary gets on. Its log gets a line for each test that ends, so one that says nothing new for the
/// timeout hangs; how long all of its tests take together depends on the computer and on what else runs there.
struct Progress {
    started: Instant,
    /// When the log last grew, and its length since.
    grew: Instant,
    length: u64,
}

impl Progress {
    fn new(started: Instant) -> Self {
        Self {
            started,
            grew: started,
            length: 0,
        }
    }

    /// Whether the binary, its log `length` bytes long at `now`, is to be stopped.
    fn is_stuck(&mut self, length: u64, now: Instant, timeout: Duration) -> bool {
        if length != self.length {
            self.length = length;
            self.grew = now;
        }
        now.duration_since(self.grew) > timeout
            || now.duration_since(self.started) > timeout.saturating_mul(MOST_TIMEOUTS)
    }
}

/// How long the file is now (0: it cannot be read).
fn length_of(file: &Path) -> u64 {
    fs::metadata(file).map_or(0, |data| data.len())
}

/// Adds how the binary ended (`exit code: 0xc0000005`) to the end of its log.
fn note_exit(log: &Path, status: &str) {
    use std::io::Write as _;
    if let Ok(mut file) = fs::OpenOptions::new().append(true).open(log) {
        let _ = writeln!(file, "\nxtask: the test binary ended with {status}");
    }
}

/// Passed and failed tests in a test binary's log (its `test result:` lines).
fn count_tests(log: &Path) -> (u64, u64) {
    let text = fs::read_to_string(log).unwrap_or_default();
    let mut counts = (0, 0);
    for line in text.lines().filter(|line| line.starts_with("test result:")) {
        let number = |word: &str| {
            line.split(';')
                .find(|part| part.trim_end().ends_with(word))
                .and_then(|part| part.split_whitespace().rev().nth(1))
                .and_then(|count| count.parse::<u64>().ok())
                .unwrap_or(0)
        };
        counts.0 += number("passed");
        counts.1 += number("failed");
    }
    counts
}

/// The names of the tests a test binary's log says failed (`test <name> ... FAILED`, or `<name> --- FAILED` when
/// the output is terse).
fn failed_tests(log: &str) -> Vec<String> {
    let mut names: Vec<String> = log
        .lines()
        .filter_map(|line| {
            line.strip_prefix("test ")
                .and_then(|rest| rest.strip_suffix(" ... FAILED"))
                .or_else(|| line.strip_suffix(" --- FAILED"))
                .map(|name| name.trim().to_string())
        })
        .collect();
    names.dedup();
    names
}

fn read_times(path: &Path) -> HashMap<String, f64> {
    fs::read_to_string(path)
        .unwrap_or_default()
        .lines()
        .filter_map(|line| {
            let (label, seconds) = line.split_once('\t')?;
            Some((label.to_string(), seconds.parse().ok()?))
        })
        .collect()
}

fn write_times(path: &Path, outcomes: &[Outcome]) {
    let text: String = outcomes
        .iter()
        .map(|outcome| format!("{}\t{:.1}\n", outcome.binary.label, outcome.seconds))
        .collect();
    let _ = fs::write(path, text);
}

/// Whether the tests that compare with ffmpeg run (and make their fixtures): ffmpeg found as the tests find it
/// (disccraft-test-support, M9.67).
fn ffmpeg_available() -> bool {
    disccraft_test_support::ffmpeg_found().is_some()
}

/// M6.1625: where ffmpeg is, as the tests find it (`none`).
fn ffmpeg_place() -> String {
    disccraft_test_support::ffmpeg_found()
        .map_or_else(|| "none".to_owned(), |tool| tool.display().to_string())
}

/// M6.1625: how many tests a test binary's `log` says looked for ffmpeg (or ffprobe) and found none, and how many said they
/// skipped something: the lines of disccraft-test-support ([`disccraft_test_support::NOT_FOUND_IN`],
/// [`disccraft_test_support::SKIPPED_IN`]), each test once. Such a line may follow libtest's own words on a line (`test
/// <name> ... `, when the tests run one at a time).
fn tool_notes(log: &str) -> (usize, usize) {
    let tests = |begins: &str| {
        log.lines()
            .filter_map(|line| {
                let (_, rest) = line.split_once(begins)?;
                rest.split_once(": ").map(|(test, _)| test)
            })
            .collect::<std::collections::BTreeSet<&str>>()
            .len()
    };
    (
        tests(disccraft_test_support::NOT_FOUND_IN),
        tests(disccraft_test_support::SKIPPED_IN),
    )
}

fn marker_text(ffmpeg: bool) -> &'static str {
    if ffmpeg { "ffmpeg" } else { "no ffmpeg" }
}

fn jobs() -> usize {
    std::env::var("DISCCRAFT_TEST_JOBS")
        .ok()
        .and_then(|jobs| jobs.parse::<usize>().ok())
        .filter(|jobs| *jobs > 0)
        .unwrap_or_else(|| {
            let cpus = std::thread::available_parallelism().map_or(4, |cpus| cpus.get());
            (cpus / 4).clamp(2, 8)
        })
}

fn timeout() -> Duration {
    Duration::from_secs(
        std::env::var("DISCCRAFT_TEST_TIMEOUT")
            .ok()
            .and_then(|seconds| seconds.parse().ok())
            .unwrap_or(900),
    )
}

#[cfg(test)]
mod tests {
    use super::{Next, Progress, Queue, TestBinary, failed_tests, tool_notes};
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    /// M6.1342: a binary whose tests go on ending is let run, one that says nothing more is stopped, and so is one that
    /// never comes to an end.
    #[test]
    fn a_binary_that_gets_on_is_not_stopped() {
        let timeout = Duration::from_secs(900);
        let start = Instant::now();
        let at = |seconds: u64| start + Duration::from_secs(seconds);
        let mut progress = Progress::new(start);
        assert!(!progress.is_stuck(0, at(899), timeout));
        assert!(!progress.is_stuck(40, at(900), timeout));
        assert!(
            !progress.is_stuck(40, at(1_800), timeout),
            "a test ended at 900"
        );
        assert!(progress.is_stuck(40, at(1_801), timeout));
        assert!(!progress.is_stuck(80, at(1_802), timeout));
        assert!(!progress.is_stuck(120, at(2_700), timeout));
        assert!(!progress.is_stuck(160, at(3_600), timeout));
        assert!(
            progress.is_stuck(200, at(3_601), timeout),
            "no end in sight"
        );
        let mut silent = Progress::new(start);
        assert!(silent.is_stuck(0, at(901), timeout));
    }

    /// M6.638: a binary on the card waits while another runs; the others go past it.
    #[test]
    fn binaries_on_the_card_run_one_at_a_time() {
        let binary = |label: &str| TestBinary {
            executable: PathBuf::from(label),
            package_dir: PathBuf::new(),
            label: label.to_owned(),
        };
        let mut queue = Queue {
            waiting: [
                "platform/disccraft_platform (lib)",
                "transcode/hd_hardware (test)",
                "build/disc_video (test)",
            ]
            .into_iter()
            .map(binary)
            .collect(),
            card_busy: false,
        };
        assert_eq!(
            queue.take(),
            Next::Run(binary("platform/disccraft_platform (lib)"))
        );
        assert_eq!(queue.take(), Next::Run(binary("build/disc_video (test)")));
        assert_eq!(queue.take(), Next::Wait);
        queue.card_busy = false;
        assert_eq!(
            queue.take(),
            Next::Run(binary("transcode/hd_hardware (test)"))
        );
        assert_eq!(queue.take(), Next::Done);
    }

    #[test]
    fn failed_tests_are_named_from_the_log() {
        let log = "running 3 tests\n\
                   test a::works ... ok\n\
                   test a::flaky ... FAILED\n\
                   b::terse --- FAILED\n\
                   \n\
                   failures:\n\
                   \x20   a::flaky\n\
                   test result: FAILED. 1 passed; 2 failed\n";
        assert_eq!(failed_tests(log), ["a::flaky", "b::terse"]);
        assert!(failed_tests("test a::works ... ok\n").is_empty());
    }

    /// M6.1625: the tests that found no ffmpeg, and those that said they skipped something, each once, also after libtest's
    /// own words on a line; a test's own words about ffmpeg are not counted.
    #[test]
    fn the_tests_that_found_no_ffmpeg_are_counted_from_the_log() {
        use disccraft_test_support::{NOT_FOUND_IN, SKIPPED_IN};
        let log = format!(
            "running 4 tests\n\
             test a::one ... {NOT_FOUND_IN}a::one: ffmpeg\n\
             ok\n\
             {NOT_FOUND_IN}a::one: ffprobe\n\
             {NOT_FOUND_IN}a::two: ffmpeg that plays DVDs\n\
             {SKIPPED_IN}a::two: the H.264 file\n\
             {SKIPPED_IN}a::three: the AAC file\n\
             ffmpeg not found; skipping\n\
             test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n"
        );
        assert_eq!(tool_notes(&log), (2, 2));
        assert_eq!(tool_notes("running 1 test\ntest a ... ok\n"), (0, 0));
    }
}
