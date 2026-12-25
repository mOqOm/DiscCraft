//! M6.1510: the names of the files DiscCraft makes after a name that is not a file's (a menu's, a disc's, a timeline's,
//! a PSD layer's, a FilmCraft sequence's): one place that keeps them names every system takes. A layer named `CON`
//! made `CON.png`, which Windows 10 takes for the console (what is written there is gone, and nothing can be read
//! back); a disc named `Movie.` made a folder Windows names `Movie`, not the `Movie.` DiscCraft kept.

use crate::io::{MOST_NAME_UNITS, name_units};

/// The longest stem [`file_stem_for`] and [`fit_file_stem`] give, as [`name_units`] counts it: what DiscCraft puts
/// after it (a number, `_temp`, a second name, an extension) has the rest of [`MOST_NAME_UNITS`].
pub const MOST_STEM_UNITS: usize = MOST_NAME_UNITS - 32;

/// The names Windows takes for devices, in capital letters (Microsoft's "Naming Files, Paths, and Namespaces").
const DEVICES: [&str; 6] = ["CON", "PRN", "AUX", "NUL", "CONIN$", "CONOUT$"];

/// Whether Windows takes the file name `name` for a device: `CON`, `PRN`, `AUX`, `NUL`, `COM0` to `COM9`, `LPT0` to
/// `LPT9` (also with `¹`, `²` or `³`), `CONIN$` and `CONOUT$`, in small or capital letters, also with spaces after
/// it or an extension (`con.png`, `NUL .txt`, `Com1.1100.sup`): what comes before the first dot is what Windows 10
/// looks at.
pub fn is_device_name(name: &str) -> bool {
    let base = name
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end_matches(' ');
    let base = base.to_uppercase();
    if DEVICES.contains(&base.as_str()) {
        return true;
    }
    let number = base
        .strip_prefix("COM")
        .or_else(|| base.strip_prefix("LPT"));
    let mut digits = number.unwrap_or_default().chars();
    matches!(
        (digits.next(), digits.next()),
        (Some('0'..='9' | '¹' | '²' | '³'), None)
    )
}

/// `stem` as the start of the name of a file DiscCraft makes, for every system it runs on and for a folder taken to
/// Windows: cut at a character to [`MOST_STEM_UNITS`], without the dots and spaces at its end (Windows drops them, so
/// the file had another name than the one DiscCraft kept), with `_` after a name Windows takes for a device
/// ([`is_device_name`]: `CON` is `CON_`, `con.v2` is `con_.v2`), and `fallback` when nothing is left. A stem that needs
/// none of it is as it was, so the files made before keep their names. (The characters a name cannot hold are the
/// caller's: [`file_stem_for`].)
pub fn fit_file_stem(stem: &str, fallback: &str) -> String {
    let mut taken = 0_usize;
    let cut: String = stem
        .chars()
        .take_while(|ch| {
            taken = taken.saturating_add(name_units(ch.encode_utf8(&mut [0; 4])));
            taken <= MOST_STEM_UNITS
        })
        .collect();
    let kept = cut.trim_end_matches(|ch: char| ch == '.' || ch.is_whitespace());
    if kept.is_empty() {
        return fallback.to_owned();
    }
    clear_of_devices(kept)
}

/// The whole file name `name` with `_` after the part Windows looks at (before the first dot, without the spaces at its
/// end) when it takes it for a device ([`is_device_name`]: `CON.iso` is `CON_.iso`); as it was otherwise (`CON_DVD`).
pub fn clear_of_devices(name: &str) -> String {
    if !is_device_name(name) {
        return name.to_owned();
    }
    let dot = name.find('.').unwrap_or(name.len());
    let (base, rest) = name.split_at(dot);
    let trimmed = base.trim_end_matches(' ');
    let spaces = base.get(trimmed.len()..).unwrap_or_default();
    format!("{trimmed}_{spaces}{rest}")
}

/// `name` (a menu's, a disc's, a sequence's: not a file's) as the start of the name of a file DiscCraft makes:
/// [`file_characters`], then as [`fit_file_stem`] makes it (`fallback` when nothing is left).
pub fn file_stem_for(name: &str, fallback: &str) -> String {
    fit_file_stem(&file_characters(name), fallback)
}

/// `name` (not a file's) trimmed, with each character a Windows file name cannot hold (`<>:"/\|?*` and the control
/// characters) as `_`: for a name that more comes after ([`clear_of_devices`] then sees the whole).
pub fn file_characters(name: &str) -> String {
    name.trim()
        .chars()
        .map(|ch| {
            if ch.is_control() || matches!(ch, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*')
            {
                '_'
            } else {
                ch
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        MOST_STEM_UNITS, clear_of_devices, file_characters, file_stem_for, fit_file_stem,
        is_device_name,
    };
    use crate::io::name_units;

    /// The names Windows takes for devices, with an extension and spaces after them too, in any case; the names that
    /// only start like one are not.
    #[test]
    fn device_names_are_told() {
        for name in [
            "CON",
            "con",
            "Con.png",
            "NUL .txt",
            "aux.tar.gz",
            "PRN",
            "COM1",
            "com9.1100.sup",
            "LPT0",
            "COM¹",
            "lpt³.psd",
            "CONIN$",
            "conout$.txt",
            "CON ",
        ] {
            assert!(is_device_name(name), "{name}");
        }
        for name in [
            "CONSOLE", "CON_", "con_.png", "COM10", "COM", "LPT", "COMA", "NULL", "Main", "",
            ".CON", "x.CON", "コン", "COM1_",
        ] {
            assert!(!is_device_name(name), "{name}");
        }
    }

    /// A stem that needs nothing is as it was; a device's name gets `_` before its extension; the dots and spaces at the
    /// end go; a long one is cut at a character; nothing left is the fallback.
    #[test]
    fn stems_are_names_every_system_takes() {
        for name in [
            "Main",
            "メイン",
            "Disc 1",
            "a.b",
            ".hidden",
            "CONSOLE",
            "Main_temp",
        ] {
            assert_eq!(fit_file_stem(name, "menu"), name);
        }
        assert_eq!(fit_file_stem("CON", "menu"), "CON_");
        assert_eq!(fit_file_stem("nul.v2", "menu"), "nul_.v2");
        assert_eq!(fit_file_stem("COM1 .1100", "menu"), "COM1_ .1100");
        assert_eq!(fit_file_stem("Movie.", "menu"), "Movie");
        assert_eq!(fit_file_stem("Movie . .", "menu"), "Movie");
        assert_eq!(fit_file_stem("aux .", "menu"), "aux_");
        assert_eq!(fit_file_stem(" . ", "menu"), "menu");
        assert_eq!(fit_file_stem("", ""), "");
        let long = "長".repeat(400);
        let fitted = fit_file_stem(&long, "menu");
        assert!(
            name_units(&fitted) <= MOST_STEM_UNITS,
            "{}",
            name_units(&fitted)
        );
        assert!(long.starts_with(&fitted) && fitted.chars().count() > 60);
        let emoji = "😀".repeat(200);
        let fitted = fit_file_stem(&emoji, "menu");
        assert!(name_units(&fitted) <= MOST_STEM_UNITS && emoji.starts_with(&fitted));
    }

    /// A name that is not a file's: what a Windows file name cannot hold is `_`, then it is fitted.
    #[test]
    fn names_are_made_stems() {
        assert_eq!(file_stem_for(" a/b:c*?\t ", "menu"), "a_b_c__");
        assert_eq!(file_stem_for("メイン", "menu"), "メイン");
        assert_eq!(file_stem_for("Con", "menu"), "Con_");
        assert_eq!(file_stem_for("Scenes...", "menu"), "Scenes");
        assert_eq!(file_stem_for("  ", "menu"), "menu");
        // What more comes after keeps its dots and spaces at the end, and a whole name is a device's only as a whole.
        assert_eq!(file_characters(" Movie. "), "Movie.");
        assert_eq!(file_characters("a/b"), "a_b");
        assert_eq!(clear_of_devices("CON_DVD"), "CON_DVD");
        assert_eq!(clear_of_devices("CON.iso"), "CON_.iso");
        assert_eq!(clear_of_devices("Movie._DVD"), "Movie._DVD");
    }
}
