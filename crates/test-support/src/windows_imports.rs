//! M6.1607: the libraries a Windows program file loads, read from the file (the layout of Microsoft's "PE Format" page:
//! the optional header's import table and delay-load import table), and the list of those DiscCraft's programs may use
//! (packaging/windows/system-libraries.txt, which packaging/windows/check-imports.ps1 checks the released programs
//! against too). Up to 0.1.0-alpha.30 the programs loaded the Visual C++ runtime and Media Foundation as they started,
//! and did not start without them.

/// The list of the libraries DiscCraft's programs may load (packaging/windows/system-libraries.txt).
const LIST: &str = include_str!("../../../packaging/windows/system-libraries.txt");

/// The most import descriptors read from a table (a program has a few dozen).
const MOST_DESCRIPTORS: usize = 4096;

/// The libraries a program file names: those loaded as it starts, and those loaded when first called.
#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Imports {
    /// The import table's.
    pub at_start: Vec<String>,
    /// The delay-load import table's.
    pub when_called: Vec<String>,
}

fn u16_at(file: &[u8], at: usize) -> Option<u16> {
    let bytes = file.get(at..at.checked_add(2)?)?;
    Some(u16::from_le_bytes([*bytes.first()?, *bytes.get(1)?]))
}

fn u32_at(file: &[u8], at: usize) -> Option<u32> {
    let bytes: [u8; 4] = file.get(at..at.checked_add(4)?)?.try_into().ok()?;
    Some(u32::from_le_bytes(bytes))
}

/// Where in the file the address `rva` is: (virtual address, virtual size, raw size, raw place) of each section.
fn place(sections: &[(u32, u32, u32, u32)], rva: u32) -> Option<usize> {
    sections.iter().find_map(|&(address, size, raw, at)| {
        let end = address.checked_add(size.max(raw))?;
        (address <= rva && rva < end)
            .then(|| (rva - address).checked_add(at))
            .flatten()
            .and_then(|at| usize::try_from(at).ok())
    })
}

/// The NUL-ended name at `rva`.
fn name_at(file: &[u8], sections: &[(u32, u32, u32, u32)], rva: u32) -> Option<String> {
    let at = place(sections, rva)?;
    let rest = file.get(at..)?;
    let end = rest.iter().position(|byte| *byte == 0)?;
    String::from_utf8(rest.get(..end)?.to_vec()).ok()
}

/// The names of the descriptors of the table `directory` (1: imports, 13: delay-load imports) of `size` bytes each,
/// the name's address `name` bytes into each.
fn table(
    file: &[u8],
    sections: &[(u32, u32, u32, u32)],
    directory: Option<u32>,
    (size, name): (usize, usize),
) -> Result<Vec<String>, String> {
    let Some(rva) = directory.filter(|rva| *rva != 0) else {
        return Ok(Vec::new());
    };
    let start = place(sections, rva).ok_or("a table outside the sections")?;
    let mut names = Vec::new();
    for index in 0..MOST_DESCRIPTORS {
        let at = index
            .checked_mul(size)
            .and_then(|offset| start.checked_add(offset))
            .and_then(|at| at.checked_add(name))
            .ok_or("a table past the end")?;
        let name_rva = u32_at(file, at).ok_or("a table past the end of the file")?;
        if name_rva == 0 {
            return Ok(names);
        }
        names.push(name_at(file, sections, name_rva).ok_or("a library's name outside the file")?);
    }
    Err("a table with no end".to_string())
}

/// The libraries the Windows program file `file` loads.
///
/// # Errors
///
/// When it is not a program file of Windows.
pub fn windows_imports(file: &[u8]) -> Result<Imports, String> {
    let pe = u32_at(file, 0x3c)
        .and_then(|at| usize::try_from(at).ok())
        .ok_or("not a program file")?;
    if file.get(pe..pe.saturating_add(4)) != Some(b"PE\0\0".as_slice()) {
        return Err("not a PE file".to_string());
    }
    let count = u16_at(file, pe + 6).ok_or("no file header")?;
    let optional_size = u16_at(file, pe + 20).ok_or("no file header")?;
    let optional = pe + 24;
    let directories = match u16_at(file, optional).ok_or("no optional header")? {
        0x10b => optional + 96,
        0x20b => optional + 112,
        magic => return Err(format!("an optional header of kind {magic:#x}")),
    };
    let first = optional + usize::from(optional_size);
    let sections: Vec<(u32, u32, u32, u32)> = (0..usize::from(count))
        .filter_map(|index| {
            let at = first + 40 * index;
            Some((
                u32_at(file, at + 12)?,
                u32_at(file, at + 8)?,
                u32_at(file, at + 16)?,
                u32_at(file, at + 20)?,
            ))
        })
        .collect();
    let directory = |index: usize| u32_at(file, directories + 8 * index);
    Ok(Imports {
        at_start: table(file, &sections, directory(1), (20, 12))?,
        when_called: table(file, &sections, directory(13), (32, 4))?,
    })
}

/// The names of the section `[name]` of the list.
fn section(name: &str) -> Vec<String> {
    let mut inside = false;
    let mut names = Vec::new();
    for line in LIST.lines().map(str::trim) {
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        if let Some(title) = line
            .strip_prefix('[')
            .and_then(|rest| rest.strip_suffix(']'))
        {
            inside = title == name;
        } else if inside {
            names.push(line.to_ascii_lowercase());
        }
    }
    names
}

/// Whether `name` is one of `names` (any case; a name ending in `*` stands for every name that starts so).
fn listed(name: &str, names: &[String]) -> bool {
    let name = name.to_ascii_lowercase();
    names.iter().any(|listed| match listed.strip_suffix('*') {
        Some(start) => name.starts_with(start),
        None => name == *listed,
    })
}

/// What of `imports` packaging/windows/system-libraries.txt does not allow: a library loaded as the program starts
/// that is not in `[start]`, or one loaded when first called in neither `[start]` nor `[when-called]`. With
/// `dynamic_crt` (a build without the target feature crt-static, as the tests' are), the C runtime of `[dynamic-crt]`
/// too.
#[must_use]
pub fn not_allowed(imports: &Imports, dynamic_crt: bool) -> Vec<String> {
    let mut start = section("start");
    if dynamic_crt {
        start.extend(section("dynamic-crt"));
    }
    let mut called = start.clone();
    called.extend(section("when-called"));
    let at_start = (imports.at_start.iter())
        .filter(|name| !listed(name, &start))
        .map(|name| format!("{name} (as it starts)"));
    let when_called = (imports.when_called.iter())
        .filter(|name| !listed(name, &called))
        .map(|name| format!("{name} (when first called)"));
    at_start.chain(when_called).collect()
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::{Imports, listed, not_allowed, section, windows_imports};

    /// The list has its three sections, and a name ending in * stands for the names that start so.
    #[test]
    fn the_list_is_read() {
        let start = section("start");
        assert!(start.contains(&"kernel32.dll".to_string()), "{start:?}");
        assert_eq!(section("when-called"), ["mfplat.dll"]);
        let crt = section("dynamic-crt");
        assert!(listed("VCRUNTIME140.dll", &crt));
        assert!(listed("api-ms-win-crt-heap-l1-1-0.dll", &crt));
        assert!(!listed("mfplat.dll", &start));
        let imports = Imports {
            at_start: vec![
                "KERNEL32.dll".into(),
                "VCRUNTIME140.dll".into(),
                "mfplat.dll".into(),
            ],
            when_called: vec!["mfplat.dll".into(), "mf.dll".into()],
        };
        assert_eq!(
            not_allowed(&imports, false),
            [
                "VCRUNTIME140.dll (as it starts)",
                "mfplat.dll (as it starts)",
                "mf.dll (when first called)"
            ]
        );
        assert_eq!(
            not_allowed(&imports, true),
            ["mfplat.dll (as it starts)", "mf.dll (when first called)"]
        );
    }

    /// What is not a program file is told so, without a panic.
    #[test]
    fn what_is_not_a_program_is_refused() {
        assert!(windows_imports(b"").is_err());
        assert!(windows_imports(&[0; 0x40]).is_err());
        let mut file = vec![0_u8; 0x200];
        file[0x3c] = 0x80;
        file[0x80..0x84].copy_from_slice(b"PE\0\0");
        assert!(windows_imports(&file).is_err(), "no optional header kind");
        file[0x98] = 0x0b;
        file[0x99] = 0x02;
        assert_eq!(windows_imports(&file), Ok(Imports::default()));
        // An import table where no section is.
        file[0x98 + 112 + 8] = 0x10;
        assert!(windows_imports(&file).is_err());
    }

    /// The test program itself (on Windows): it names kernel32.dll.
    #[cfg(windows)]
    #[test]
    fn this_program_names_its_libraries() {
        let me = std::env::current_exe().unwrap();
        let imports = windows_imports(&std::fs::read(me).unwrap()).unwrap();
        assert!(
            (imports.at_start.iter()).any(|name| name.eq_ignore_ascii_case("kernel32.dll")),
            "{imports:?}"
        );
    }
}
