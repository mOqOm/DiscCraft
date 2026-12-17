//! M9.172: every `.rs` file under a crate's `tests/` belongs to a test program. A file at the top of `tests/` is a
//! program of its own; a folder with a `main.rs` is one program whose other files are its modules. A file in such a
//! folder that no `mod` line reaches is never built and never run, without a word: `cargo xtask layers` fails on it.
//!
//! The `mod` lines read are those at the start of a line (as rustfmt leaves the ones at the top of a file), with a
//! `#[path = "…"]` attribute above them if they have one; a module's files are found as rustc finds them.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// The problems of the `.rs` files under `crate_dir/tests` that no test program declares.
pub fn check(crate_dir: &Path) -> Vec<String> {
    let tests = crate_dir.join("tests");
    if !tests.is_dir() {
        return Vec::new();
    }
    let mut files = BTreeMap::new();
    if let Err(problem) = read_all(&tests, "", &mut files) {
        return vec![problem];
    }
    undeclared(&files)
        .into_iter()
        .map(|file| {
            let path = file.split('/').fold(tests.clone(), |path, part| path.join(part));
            format!(
                "{}: no test program declares it, so it never runs (add a `mod` line for it to its folder's main.rs)",
                path.display()
            )
        })
        .collect()
}

/// Reads every `.rs` file under `dir` into `files`, by its path under `tests/` (`all/main.rs`).
fn read_all(dir: &Path, prefix: &str, files: &mut BTreeMap<String, String>) -> Result<(), String> {
    let entries = std::fs::read_dir(dir)
        .map_err(|error| format!("cannot read {}: {error}", dir.display()))?;
    for entry in entries {
        let entry = entry.map_err(|error| format!("cannot read {}: {error}", dir.display()))?;
        let path = entry.path();
        let name = entry.file_name().to_string_lossy().into_owned();
        let relative = format!("{prefix}{name}");
        if path.is_dir() {
            read_all(&path, &format!("{relative}/"), files)?;
        } else if name.ends_with(".rs") {
            let text = std::fs::read_to_string(&path)
                .map_err(|error| format!("cannot read {}: {error}", path.display()))?;
            let _ = files.insert(relative, text);
        }
    }
    Ok(())
}

/// The files of `files` (by their path under `tests/`) that no test program reaches.
fn undeclared(files: &BTreeMap<String, String>) -> Vec<String> {
    let mut reached = BTreeSet::new();
    let mut waiting: Vec<String> = files
        .keys()
        .filter(|file| is_program(file))
        .cloned()
        .collect();
    while let Some(file) = waiting.pop() {
        if !reached.insert(file.clone()) {
            continue;
        }
        let Some(text) = files.get(&file) else {
            continue;
        };
        for module in declared(&file, text) {
            if files.contains_key(&module) && !reached.contains(&module) {
                waiting.push(module);
            }
        }
    }
    files
        .keys()
        .filter(|file| !reached.contains(*file))
        .cloned()
        .collect()
}

/// Whether `file` is a test program's root: a file at the top of `tests/`, or a folder's `main.rs` there.
fn is_program(file: &str) -> bool {
    match file.split_once('/') {
        None => true,
        Some((_, rest)) => rest == "main.rs",
    }
}

/// The files (under `tests/`) of the modules that `file`'s `mod` lines declare.
fn declared(file: &str, text: &str) -> Vec<String> {
    let (folder, name) = file.rsplit_once('/').unwrap_or(("", file));
    // A program's root and a `mod.rs` keep their modules in their own folder, another file in one of its name.
    let own = is_program(file) || name == "mod.rs";
    let children = match name.strip_suffix(".rs") {
        Some(stem) if !own => join(folder, stem),
        _ => folder.to_owned(),
    };
    let mut path = None;
    let mut modules = Vec::new();
    for line in text.lines() {
        if line.starts_with("#[") {
            path = path.or_else(|| path_attribute(line));
            continue;
        }
        if let Some(module) = module_name(line) {
            match path.take() {
                // Relative to the file's own folder, whatever file it is.
                Some(path) => modules.push(normalized(&join(folder, &path))),
                None => {
                    modules.push(join(&children, &format!("{module}.rs")));
                    modules.push(join(&children, &format!("{module}/mod.rs")));
                }
            }
        }
        path = None;
    }
    modules
}

/// The name of the module that line `line` declares in a file of its own (`mod name;`, `pub mod name;`).
fn module_name(line: &str) -> Option<&str> {
    let line = line.trim_end();
    let rest = match line.strip_prefix("pub") {
        Some(rest) if rest.starts_with(' ') => rest.trim_start(),
        Some(rest) if rest.starts_with('(') => rest.split_once(')')?.1.trim_start(),
        _ => line,
    };
    let name = rest.strip_prefix("mod ")?.strip_suffix(';')?.trim();
    (!name.is_empty()
        && name
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '_'))
    .then_some(name)
}

/// The path of a `#[path = "…"]` attribute.
fn path_attribute(line: &str) -> Option<String> {
    let rest = line
        .strip_prefix("#[path")?
        .trim_start()
        .strip_prefix('=')?
        .trim_start();
    let rest = rest.strip_prefix('"')?;
    Some(rest.get(..rest.find('"')?)?.to_owned())
}

fn join(folder: &str, name: &str) -> String {
    if folder.is_empty() {
        name.to_owned()
    } else {
        format!("{folder}/{name}")
    }
}

/// `path` with its `.` and `..` worked out (what goes above `tests/` keeps its `..`, and is no file there).
fn normalized(path: &str) -> String {
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." if parts.last().is_some_and(|last| *last != "..") => {
                let _ = parts.pop();
            }
            _ => parts.push(part),
        }
    }
    parts.join("/")
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::undeclared;
    use std::collections::BTreeMap;

    fn files(list: &[(&str, &str)]) -> BTreeMap<String, String> {
        list.iter()
            .map(|(path, text)| ((*path).to_owned(), (*text).to_owned()))
            .collect()
    }

    /// The files no program reaches are named, and only those: programs at the top and in folders, modules in files
    /// of their own and in folders, modules of modules, `#[path]`, a helper shared by a program at the top.
    #[test]
    fn a_file_no_program_declares_is_named() {
        let tree = files(&[
            ("alone.rs", "//! A program.\nmod common;\n"),
            ("common/mod.rs", "pub mod data;\n"),
            ("common/data.rs", ""),
            (
                "all/main.rs",
                "//! The program.\n\nmod first;\nmod helpers;\npub(crate) mod second;\n",
            ),
            ("all/first.rs", "use crate::helpers;\nmod inner;\n"),
            ("all/first/inner.rs", ""),
            (
                "all/helpers/mod.rs",
                "#[path = \"../shared.rs\"]\n#[allow(dead_code)]\nmod shared;\n",
            ),
            ("all/shared.rs", ""),
            (
                "all/second.rs",
                "#[cfg(test)]\nmod tests {\n    mod nested;\n}\n",
            ),
            ("all/forgotten.rs", "#[test]\nfn never_runs() {}\n"),
            ("all/commented.rs", ""),
            ("all/main_too.rs", "// mod commented;\n"),
            ("other/helper.rs", ""),
        ]);
        assert_eq!(
            undeclared(&tree),
            [
                "all/commented.rs",
                "all/forgotten.rs",
                "all/main_too.rs",
                "other/helper.rs"
            ]
        );
    }

    /// Every file reached: nothing to say.
    #[test]
    fn a_program_that_declares_its_files_passes() {
        let tree = files(&[
            ("all/main.rs", "mod a;\nmod b;\n"),
            ("all/a.rs", ""),
            ("all/b/mod.rs", ""),
            ("own.rs", ""),
        ]);
        assert!(undeclared(&tree).is_empty());
    }
}
