//! The line ends of DiscCraft's own files (M9.154): every text file git keeps, or would add (a new file that is not
//! ignored), is LF only, as `.gitattributes` stores them and `.editorconfig` has editors write them. A carriage return
//! fails the gate: CR LF line ends from a Windows tool, and a lone CR (a Windows path's `\r` that an escape turned into
//! the character) that also made git take a document for binary and hide its changes.

use std::path::Path;
use std::process::Command;

type Result<T> = std::result::Result<T, String>;

/// Kinds of file kept in git that are not text, by their extension; a file with a NUL byte in it is not text either.
const BINARY_EXTENSIONS: &[&str] = &[
    "png", "jpg", "jpeg", "gif", "webp", "ico", "icns", "ttf", "otf", "woff", "woff2", "pdf",
    "zip", "psd", "wav",
];

pub fn run(root: &Path) -> Result<()> {
    let listed = Command::new("git")
        .arg("-C")
        .arg(root)
        .args([
            "ls-files",
            "-z",
            "--cached",
            "--others",
            "--exclude-standard",
        ])
        .output();
    let names = match listed {
        Ok(output) if output.status.success() => output.stdout,
        // A source archive without git: there is no list of DiscCraft's own files.
        _ => {
            println!("line ends: not a git checkout, skipped");
            return Ok(());
        }
    };
    let names = String::from_utf8_lossy(&names);
    let mut checked = 0usize;
    let mut problems = Vec::new();
    for name in names.split('\0').filter(|name| !name.is_empty()) {
        if has_binary_extension(name) {
            continue;
        }
        // A file deleted from the working tree and not yet from the index has nothing to check.
        let Ok(bytes) = std::fs::read(root.join(name)) else {
            continue;
        };
        checked = checked.saturating_add(1);
        problems.extend(problem(name, &bytes));
    }
    if problems.is_empty() {
        println!("line ends: {checked} text files OK (LF only)");
        Ok(())
    } else {
        for problem in &problems {
            println!("{problem}");
        }
        Err(format!(
            "line ends: {} files with carriage returns (DiscCraft's text files are LF only)",
            problems.len()
        ))
    }
}

fn has_binary_extension(name: &str) -> bool {
    Path::new(name)
        .extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            BINARY_EXTENSIONS
                .iter()
                .any(|binary| binary.eq_ignore_ascii_case(extension))
        })
}

/// What is wrong with a file's line ends: where its first carriage return is, and how many there are of each kind.
/// Nothing for a file without one, or with a NUL byte (not text).
fn problem(name: &str, bytes: &[u8]) -> Option<String> {
    if bytes.contains(&0) {
        return None;
    }
    let first = bytes.iter().position(|byte| *byte == b'\r')?;
    let line = bytes
        .get(..first)
        .unwrap_or_default()
        .iter()
        .filter(|byte| **byte == b'\n')
        .count()
        .saturating_add(1);
    let returns = bytes.iter().filter(|byte| **byte == b'\r').count();
    let crlf = bytes.windows(2).filter(|pair| *pair == b"\r\n").count();
    Some(format!(
        "{name}:{line}: {crlf} CR LF line ends and {} lone CRs",
        returns.saturating_sub(crlf)
    ))
}

#[cfg(test)]
mod tests {
    use super::{has_binary_extension, problem};

    #[test]
    fn carriage_returns_are_found_with_their_line() {
        assert_eq!(problem("a.md", b"one\ntwo\n"), None);
        assert_eq!(
            problem("a.md", b"one\ntwo\r\nthree\r\n"),
            Some("a.md:2: 2 CR LF line ends and 0 lone CRs".to_string())
        );
        // A Windows path whose `\r` became the character.
        assert_eq!(
            problem("b.md", b"x\ny\n`dcrt\rt5.ncor`\n"),
            Some("b.md:3: 0 CR LF line ends and 1 lone CRs".to_string())
        );
        // Not text.
        assert_eq!(problem("c.bin", b"\0\r\n"), None);
    }

    #[test]
    fn pictures_and_fonts_are_not_read() {
        assert!(has_binary_extension("assets/app-icon/icon-256.PNG"));
        assert!(has_binary_extension("assets/fonts/x.ttf"));
        assert!(!has_binary_extension("docs/manual/ja/01-start.md"));
        assert!(!has_binary_extension("Cargo.lock"));
    }
}
