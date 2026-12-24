//! M6.1360: what is recorded when a program ends without a panic. Each trial runs in a program of its own: this one,
//! started again with `DISCCRAFT_CRASH_TRIAL`, which tells the file to write to and how to end.
#![cfg(windows)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use disccraft_platform::crash::{Recording, Trial, places, record_faults, symbols_id};
use disccraft_test_support::TempDir;
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};

const TRIAL: &str = "DISCCRAFT_CRASH_TRIAL";

#[global_allocator]
static ALLOCATOR: Recording<std::alloc::System> = Recording(std::alloc::System);

/// What a program that ends as `trial` says has recorded, and that it did end.
fn recorded(trial: &str) -> String {
    let folder = TempDir::new("crash-trial").unwrap();
    let file = folder.path().join("record.txt");
    let ended = Command::new(std::env::current_exe().unwrap())
        .args(["the_program_that_ends", "--exact", "--nocapture"])
        .env(TRIAL, format!("{trial}|{}", file.display()))
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(!ended.success(), "{trial}: {ended}");
    std::fs::read_to_string(&file).unwrap_or_default()
}

/// Not a test of its own: does what [`TRIAL`] says.
#[test]
fn the_program_that_ends() {
    let Ok(trial) = std::env::var(TRIAL) else {
        return;
    };
    let (how, file) = trial.split_once('|').unwrap();
    let file = Path::new(file).to_owned();
    record_faults(move |fault| {
        let mut text = format!("{}\n", fault.what);
        for place in fault.places() {
            text.push_str(&format!("  {place}\n"));
        }
        std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(&file)
            .and_then(|mut out| out.write_all(text.as_bytes()))
            .unwrap();
    });
    // The second is on a thread that has not much of a stack, as the jobs' have.
    if let Some(how) = how.strip_prefix("thread ") {
        let how = Trial::named(how).unwrap();
        let _ = std::thread::Builder::new()
            .stack_size(0x4_0000)
            .spawn(move || how.happen_quietly())
            .unwrap()
            .join();
    } else {
        Trial::named(how).unwrap().happen_quietly();
    }
}

fn this_program() -> String {
    let program = std::env::current_exe().unwrap();
    program.file_name().unwrap().to_str().unwrap().to_owned()
}

#[test]
fn a_bad_address_is_recorded_with_its_place() {
    for trial in ["address", "thread address"] {
        let record = recorded(trial);
        let first = record.lines().next().unwrap_or_default();
        assert!(
            first.starts_with(&format!(
                "access violation (0xc0000005) at {}+0x",
                this_program()
            )) && first.ends_with(", reading 0x8"),
            "{trial}: {record}"
        );
        // The calls begin with the function that read, at that very place, and end with what began the thread.
        let calls: Vec<&str> = record.lines().skip(1).map(str::trim).collect();
        assert!(
            calls
                .first()
                .is_some_and(|call| first.contains(&format!(" at {call},"))),
            "{trial}: {record}"
        );
        assert!(
            calls
                .iter()
                .filter(|call| call.starts_with(&this_program()))
                .count()
                > 3,
            "{trial}: {record}"
        );
        assert!(
            calls
                .last()
                .is_some_and(|call| call.starts_with("ntdll.dll+0x")),
            "{trial}: {record}"
        );
    }
}

#[test]
fn a_full_stack_is_recorded() {
    for trial in ["stack", "thread stack"] {
        let record = recorded(trial);
        assert!(
            record.starts_with("stack overflow (0xc00000fd) at "),
            "{trial}: {record}"
        );
        // The function that called itself, over and over, and who called it first.
        let mut lines: Vec<&str> = record.lines().skip(1).map(str::trim).collect();
        let all = lines.len();
        assert!(
            lines
                .last()
                .is_some_and(|call| call.starts_with("ntdll.dll+0x")),
            "{trial}: {:?}",
            lines.last()
        );
        lines.dedup();
        assert!(all > 150 && lines.len() < 60, "{trial}: {all}, {lines:?}");
    }
}

#[test]
fn refused_memory_is_recorded() {
    let record = recorded("memory");
    let first = record.lines().next().unwrap_or_default();
    assert!(
        first.starts_with("no memory: 4611686018427387903 bytes"),
        "{record}"
    );
    assert!(record.lines().count() > 3, "{record}");
}

/// A program that does not crash records nothing, and is not held up.
#[test]
fn nothing_else_is() {
    assert!(Trial::named("").is_none());
    assert!(!places().is_empty());
    assert!(symbols_id().is_some());
    let mut some: Vec<u8> = Vec::new();
    assert!(some.try_reserve(usize::MAX / 4).is_err());
}
