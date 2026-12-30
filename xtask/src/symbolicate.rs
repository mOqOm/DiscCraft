//! `cargo xtask symbolicate <crash log> <symbols>...` (M6.1360): the crash log with, under each place in DiscCraft, the
//! function and the line it is in.
//!
//! A crash record names places as `disccraft.exe+0x1a2b3c` (`disccraft_platform::crash`) and says which symbols it needs
//! (`symbols 3322… (disccraft.exe)`). The symbols are the published `disccraft.pdb` (Windows' portable zip has it) and
//! `disccraft-symbols-<version>-<system>` (Linux, macOS), or of a DiscCraft built here the program and its `.pdb` in the
//! target folder. Each argument is such a file or a folder to look in; only symbols with the number the record says are
//! used, as others would name the wrong lines.

use crate::Result;
use object::{Object as _, ObjectSegment as _};
use pdb_addr2line::pdb;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::fs::File;
use std::io::Read as _;
use std::path::{Path, PathBuf};

pub(crate) fn run(args: &[String]) -> Result<()> {
    let [log, symbols @ ..] = args else {
        return Err(usage());
    };
    if symbols.is_empty() {
        return Err(usage());
    }
    let text = std::fs::read(log).map_err(|error| format!("{log}: {error}"))?;
    let mut files = Vec::new();
    for path in symbols {
        look_in(Path::new(path), 0, &mut files)
            .map_err(|error| format!("cannot look in {path}: {error}"))?;
    }
    let known: BTreeMap<String, PathBuf> = files
        .into_iter()
        .filter_map(|path| Some((whole(|| symbols_id(&path)).ok()??, path)))
        .collect();
    if known.is_empty() {
        return Err("no symbols there (.pdb, .debug, .dSYM or a program with its symbols)".into());
    }
    let (named, missing) = named(&String::from_utf8_lossy(&text), &known);
    print!("{named}");
    if missing.is_empty() {
        Ok(())
    } else {
        Err(format!(
            "no symbols with the number {} there; what is there: {}",
            missing.join(", "),
            known
                .iter()
                .map(|(id, path)| format!("{id} ({})", path.display()))
                .collect::<Vec<_>>()
                .join(", ")
        ))
    }
}

fn usage() -> String {
    "usage: cargo xtask symbolicate <crash log> <symbols: a .pdb, a .debug, a .dSYM or a folder>..."
        .to_owned()
}

/// The files at `path` that can be symbols.
fn look_in(path: &Path, depth: usize, files: &mut Vec<PathBuf>) -> std::io::Result<()> {
    if !path.is_dir() {
        // (A path that is not there is said, not passed over.)
        std::fs::metadata(path)?;
        files.push(path.to_owned());
    } else if depth < 8 {
        for entry in std::fs::read_dir(path)? {
            look_in(&entry?.path(), depth + 1, files)?;
        }
    }
    Ok(())
}

/// The number the linker gave the symbols in the file at `path` and the program they are of
/// (`disccraft_platform::crash::symbols_id`); `None` for any other file, and for a Windows program, whose symbols are in
/// its `.pdb`.
fn symbols_id(path: &Path) -> Option<String> {
    let mut start = [0; 4];
    File::open(path).ok()?.read_exact(&mut start).ok()?;
    let id = match &start {
        b"Micr" => pdb::PDB::open(File::open(path).ok()?)
            .ok()?
            .pdb_information()
            .ok()?
            .guid
            .as_bytes()
            .to_vec(),
        [0x7f, b'E', b'L', b'F'] | [0xcf, 0xfa, 0xed, 0xfe] => {
            let data = std::fs::read(path).ok()?;
            let file = object::File::parse(data.as_slice()).ok()?;
            match file.mach_uuid().ok()? {
                Some(uuid) => uuid.to_vec(),
                None => file.build_id().ok()??.to_vec(),
            }
        }
        _ => return None,
    };
    Some(id.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// `log` with the functions and lines under its places, and the numbers of the symbols it needs that are not `known`.
fn named(log: &str, known: &BTreeMap<String, PathBuf>) -> (String, Vec<String>) {
    let mut out = String::new();
    let mut missing: Vec<String> = Vec::new();
    let mut open: BTreeMap<&String, std::result::Result<Symbols, String>> = BTreeMap::new();
    for record in records(log) {
        let Some((id, program)) = build_of(record) else {
            out.push_str(record);
            continue;
        };
        let Some((id, path)) = known.get_key_value(id) else {
            if !missing.iter().any(|other| other == id) {
                missing.push(id.to_owned());
            }
            out.push_str(record);
            continue;
        };
        let places: Vec<u64> = record
            .lines()
            .filter_map(|line| place_in(line, program))
            .collect();
        let symbols = open
            .entry(id)
            .or_insert_with(|| whole(|| Symbols::open(path)).and_then(|opened| opened));
        let found = symbols
            .as_ref()
            .map_err(Clone::clone)
            .and_then(|symbols| whole(|| symbols.look_up(&places)))
            .unwrap_or_else(|error| vec![vec![format!("({error})")]; places.len()]);
        let mut found = found.into_iter();
        for line in record.split_inclusive('\n') {
            out.push_str(line);
            if place_in(line, program).is_none() {
                continue;
            }
            let found = found.next().unwrap_or_default();
            if !line.ends_with('\n') {
                out.push('\n');
            }
            for found in found {
                let _ = writeln!(out, "      {found}");
            }
        }
    }
    (out, missing)
}

/// What `read` makes of symbols. M6.1363: the readers of damaged ones (a file cut short, say) can panic: said of the places
/// of that crash, and the others are looked up all the same.
fn whole<T>(read: impl FnOnce() -> T) -> std::result::Result<T, String> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(read))
        .map_err(|_| "the symbols are damaged".to_owned())
}

/// The log cut before each `=== ` line, one crash each.
fn records(log: &str) -> Vec<&str> {
    let mut starts: Vec<usize> = log.match_indices("\n=== ").map(|(at, _)| at + 1).collect();
    starts.insert(0, 0);
    starts.push(log.len());
    starts
        .windows(2)
        .filter_map(|ends| match ends {
            [start, end] => log.get(*start..*end),
            _ => None,
        })
        .collect()
}

/// The number of the symbols and the program's file name that the record's `build:` line says.
fn build_of(record: &str) -> Option<(&str, &str)> {
    let line = record.lines().find(|line| line.starts_with("build: "))?;
    let (_, symbols) = line.rsplit_once(", symbols ")?;
    let (id, program) = symbols.trim_end().split_once(" (")?;
    Some((id, program.strip_suffix(')')?))
}

/// How far into `program` the place on `line` is.
fn place_in(line: &str, program: &str) -> Option<u64> {
    let place = line
        .split([' ', ',', '\r', '\n'])
        .find_map(|word| word.strip_prefix(program)?.strip_prefix("+0x"))?;
    u64::from_str_radix(place, 16).ok()
}

/// Symbols, ready to look places up in.
enum Symbols {
    Pdb(Box<pdb_addr2line::ContextPdbData<'static, 'static, File>>),
    /// With the address the program's file starts at, as its symbols count.
    Dwarf(Box<addr2line::Loader>, u64),
}

impl Symbols {
    fn open(path: &Path) -> std::result::Result<Self, String> {
        let say = |error: &dyn std::fmt::Display| format!("{}: {error}", path.display());
        if path.extension().is_some_and(|extension| extension == "pdb") {
            let file = File::open(path).map_err(|error| say(&error))?;
            let pdb = pdb::PDB::open(file).map_err(|error| say(&error))?;
            return pdb_addr2line::ContextPdbData::try_from_pdb(pdb)
                .map(|data| Self::Pdb(Box::new(data)))
                .map_err(|error| say(&error));
        }
        let data = std::fs::read(path).map_err(|error| say(&error))?;
        let file = object::File::parse(data.as_slice()).map_err(|error| say(&error))?;
        // A program for macOS starts at its `__TEXT` (4 GB), one for Linux at its first segment (0).
        let start = file
            .segments()
            .filter(|segment| !matches!(segment.name(), Ok(Some("__PAGEZERO"))))
            .map(|segment| segment.address())
            .min()
            .unwrap_or(0);
        addr2line::Loader::new(path)
            .map(|loader| Self::Dwarf(Box::new(loader), start))
            .map_err(|error| say(&error))
    }

    /// For each of `places`, how far into the program it is, the functions there, the innermost first: that one and those it
    /// was made part of. M6.1363: one that cannot be looked up says so in its own place (the others lost their names too).
    fn look_up(&self, places: &[u64]) -> Vec<Vec<String>> {
        let context = match self {
            Self::Pdb(data) => match data.make_context() {
                Ok(context) => Some(context),
                Err(error) => return vec![vec![format!("({error})")]; places.len()],
            },
            Self::Dwarf(..) => None,
        };
        places
            .iter()
            .map(|place| {
                // (No program is 4 GB large: such a place is a damaged one.)
                let found = match (u32::try_from(*place), self, &context) {
                    (Ok(place), Self::Pdb(_), Some(context)) => in_pdb(context, place),
                    (Ok(place), Self::Dwarf(loader, start), _) => {
                        in_dwarf(loader, start.saturating_add(u64::from(place)))
                    }
                    _ => Ok(Vec::new()),
                };
                match found {
                    Ok(found) if found.is_empty() => vec!["(not in the symbols)".to_owned()],
                    Ok(found) => found,
                    Err(error) => vec![format!("({error})")],
                }
            })
            .collect()
    }
}

fn in_pdb(
    symbols: &pdb_addr2line::Context<'_, '_>,
    place: u32,
) -> std::result::Result<Vec<String>, String> {
    let found = symbols
        .find_frames(place)
        .map_err(|error| error.to_string())?;
    Ok(found
        .into_iter()
        .flat_map(|found| found.frames)
        .map(|frame| {
            // (Lines alone do not say what a function takes.)
            let name = frame.function.as_deref();
            let name = name.map(|name| name.strip_suffix("()").unwrap_or(name));
            told(name, frame.file.as_deref(), frame.line)
        })
        .collect())
}

fn in_dwarf(loader: &addr2line::Loader, address: u64) -> std::result::Result<Vec<String>, String> {
    let mut frames = loader
        .find_frames(address)
        .map_err(|error| error.to_string())?;
    let mut found = Vec::new();
    while let Some(frame) = frames.next().map_err(|error| error.to_string())? {
        let name = frame
            .function
            .and_then(|function| function.raw_name().ok().map(|name| name.into_owned()));
        let (file, line) = frame
            .location
            .map_or((None, None), |place| (place.file, place.line));
        found.push((name, file, line));
    }
    // The function itself, the last, has its whole name (with its modules) only in the table of symbols, and a library
    // DiscCraft uses, whose lines are not kept, is only there.
    if let Some(symbol) = loader.find_symbol(address) {
        let place = found
            .pop()
            .map_or((None, None), |(_, file, line)| (file, line));
        found.push((Some(symbol.to_owned()), place.0, place.1));
    }
    Ok(found
        .iter()
        .map(|(name, file, line)| told(name.as_deref(), *file, *line))
        .collect())
}

fn told(function: Option<&str>, file: Option<&str>, line: Option<u32>) -> String {
    let mut text = function.map_or_else(
        || "(a function without a name)".to_owned(),
        |name| format!("{:#}", rustc_demangle::demangle(name)),
    );
    if let Some(file) = file {
        let _ = write!(text, " at {file}");
        if let Some(line) = line {
            let _ = write!(text, ":{line}");
        }
    }
    text
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::{build_of, named, place_in, records};
    use std::collections::BTreeMap;

    #[test]
    fn a_log_is_cut_into_its_crashes() {
        let first = "=== DiscCraft 1 (unix 5)\nboom\nbuild: DiscCraft 1 on windows (x86_64), symbols 00ff (disccraft.exe)\nplaces:\n  disccraft.exe+0x10\n";
        let second = "=== DiscCraft 1 (unix 9)\nboom\n";
        let log = format!("{first}{second}");
        assert_eq!(records(&log), ["", first, second][1..]);
        assert_eq!(records(""), [""]);
        assert_eq!(build_of(first), Some(("00ff", "disccraft.exe")));
        assert_eq!(build_of(second), None);
        for (line, offset) in [
            ("  disccraft.exe+0x1a2b\r\n", Some(0x1a2b)),
            (
                "access violation (0xc0000005) at disccraft.exe+0xF, reading 0x8",
                Some(15),
            ),
            ("  ntdll.dll+0x10", None),
            ("  old-disccraft.exe+0x10", None),
            ("  disccraft.exe+0x", None),
            ("  disccraft.exe+0xffffffffffffffffff", None),
        ] {
            assert_eq!(place_in(line, "disccraft.exe"), offset, "{line}");
        }
        // Without those symbols nothing is named, and which are missing is said once.
        let (same, missing) = named(&format!("{log}{log}"), &BTreeMap::new());
        assert_eq!(same, format!("{log}{log}"));
        assert_eq!(missing, ["00ff"]);
    }

    /// A record of this very program, looked up in its own symbols: the number is the one the program says itself, and the
    /// place is in this function, at this line.
    #[test]
    #[cfg(any(windows, target_os = "linux"))]
    fn a_place_in_this_program_has_its_line() {
        // (M6.1697: used here only, so that macOS, which does not run this, has no unused import.)
        use super::symbols_id;
        use std::path::PathBuf;
        let program = std::env::current_exe().unwrap();
        let symbols: PathBuf = if cfg!(windows) {
            program.with_extension("pdb")
        } else {
            program.clone()
        };
        let (places, line) = (disccraft_platform::crash::places(), line!());
        let id = symbols_id(&symbols).unwrap();
        assert_eq!(Some(id.as_str()), disccraft_platform::crash::symbols_id());
        let name = program.file_name().unwrap().to_str().unwrap();
        // (M6.1363: a place no program has, as in a damaged log, took the names of all the others.)
        let mut log = format!(
            "=== DiscCraft\nbuild: x, symbols {id} ({name})\nplaces:\n  {name}+0xffffffffffffffff\n"
        );
        for place in &places {
            log.push_str(&format!("  {place}\n"));
        }
        let (text, missing) = named(&log, &BTreeMap::from([(id, symbols)]));
        assert!(missing.is_empty());
        assert!(
            text.contains("+0xffffffffffffffff\n      (not in the symbols)\n"),
            "{text}"
        );
        let here = text
            .lines()
            .find(|text| text.contains("a_place_in_this_program_has_its_line"))
            .unwrap_or_else(|| panic!("{text}"));
        assert!(
            here.contains("symbolicate.rs") && here.ends_with(&format!(":{line}")),
            "{here}\n{text}"
        );
    }
}
