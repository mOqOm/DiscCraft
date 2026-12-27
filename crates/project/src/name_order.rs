//! The order Encore puts names in (M6.1574, measured in Encore CS6: encore-behavior.md 9.137): the slides and the sounds
//! of New ▸ Slideshow made of the assets chosen in the Project panel, and the Project panel sorted by a column.
//!
//! What Encore showed: names are compared letter by letter without case ("aa", "Ab", "AC"), and digits as digits, not as
//! numbers ("x10" before "x2"). A space and other signs ("_") come before the digits, the digits before the letters, the
//! Latin letters before the kana, and the kana before the kanji. A letter with an accent is its plain letter ("éa"
//! before "eb"), and the hyphen and the apostrophe are passed over ("ac", "a-d", "a'e"). A hiragana and its katakana are
//! the same sound ("ああ" before "アイ"), and where nothing else tells two names apart, the katakana comes first ("ア"
//! before "あ"). Names that differ only in case are the same to Encore; their order among themselves follows no rule
//! that could be seen (the slideshow showed "ab", "AB", "Ab", the panel the order they were imported in), so here they
//! are told apart as they are written, the same way each time.
//!
//! The order of the signs among themselves, of letters with different accents and of the scripts other than Latin and
//! Japanese was not measured: the signs go by their code points, an accented letter after the plain one, the other
//! scripts by their code points between the Latin letters and the kana.
//!
//! M6.1583: an accent written as a mark after its letter (a combining mark, as the names of files made on macOS have
//! them: "e" and U+0301 for "é") is an accent too: it was a sign, so that "éb" of a mark came before "ea".

use std::cmp::Ordering;

/// The plain letters of Latin-1 Supplement from U+00C0 to U+00FF, one character each: `*` an expansion (Æ, ß, æ), `-`
/// no letter (×, Þ, ÷, þ).
const LATIN_1: &str = "aaaaaa*ceeeeiiiidnooooo-ouuuuy-*aaaaaa*ceeeeiiiidnooooo-ouuuuy-y";
/// The plain letters of Latin Extended-A, U+0100 to U+017F: `*` an expansion (Ĳ ĳ, Œ œ).
const LATIN_EXTENDED_A: &str = "aaaaaaccccccccddddeeeeeeeeeegggggggghhhhiiiiiiiiii**jjkkkllllllllllnnnnnnnnnoooooo**rrrrrrssssssssttttttuuuuuuuuuuuuwwyyyzzzzzzs";

/// Where a character goes in the order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Class {
    /// A space or another sign.
    Sign,
    Digit,
    Latin,
    /// A letter of another script below the kana (Greek, Cyrillic, …).
    Other,
    Kana,
    /// The kanji and everything else from U+3000 on.
    Wide,
    /// M6.1583: a combining mark, which is no letter but an accent of the letter before it ([`is_mark`]).
    Mark,
}

/// One letter's weights: what it is (compared first, over the whole name), its accent (then), and whether it is a
/// hiragana or a full-width form (last).
#[derive(Clone, Copy, Debug)]
struct Weight {
    class: Class,
    letter: u32,
    accent: u32,
    form: u8,
}

/// The plain letters of an accented Latin letter (`None` for one that has none).
fn latin_plain(c: char) -> Option<&'static str> {
    match c {
        'Æ' | 'æ' => Some("ae"),
        'ß' => Some("ss"),
        'Ĳ' | 'ĳ' => Some("ij"),
        'Œ' | 'œ' => Some("oe"),
        _ => {
            let code = u32::from(c);
            let (table, start) = match code {
                0xC0..=0xFF => (LATIN_1, 0xC0),
                0x100..=0x17F => (LATIN_EXTENDED_A, 0x100),
                _ => return None,
            };
            let at = usize::try_from(code - start).ok()?;
            // The tables are ASCII: one byte is one character.
            table
                .get(at..=at)
                .filter(|letter| letter.bytes().all(|byte| byte.is_ascii_lowercase()))
        }
    }
}

/// M6.1583: whether `code` is a combining mark (Unicode's Combining Diacritical Marks, its Extended and Supplement
/// blocks, for Symbols, and the Half Marks).
fn is_mark(code: u32) -> bool {
    matches!(
        code,
        0x0300..=0x036F | 0x1AB0..=0x1AFF | 0x1DC0..=0x1DFF | 0x20D0..=0x20FF | 0xFE20..=0xFE2F
    )
}

/// The weights of one character: none for the hyphen and the apostrophe, two for a letter Encore spells with two.
fn weights_of(c: char) -> [Option<Weight>; 2] {
    let plain = |class, letter, accent, form| Weight {
        class,
        letter,
        accent,
        form,
    };
    // A full-width form of ASCII is its ASCII letter, told apart last.
    let (c, form) = match u32::from(c) {
        code @ 0xFF01..=0xFF5E => match char::from_u32(code - 0xFEE0) {
            Some(narrow) => (narrow, 2),
            None => (c, 0),
        },
        _ => (c, 0),
    };
    if c == '-' || c == '\'' {
        return [None, None];
    }
    let code = u32::from(c);
    if is_mark(code) {
        return [Some(plain(Class::Mark, code, code, 0)), None];
    }
    if c.is_ascii_digit() {
        return [Some(plain(Class::Digit, code, 0, form)), None];
    }
    if c.is_ascii_alphabetic() {
        let lower = u32::from(c.to_ascii_lowercase());
        return [Some(plain(Class::Latin, lower, 0, form)), None];
    }
    if let Some(letters) = latin_plain(c) {
        let accent = c.to_lowercase().next().map_or(code, u32::from);
        let mut letters = letters.bytes();
        let mut next = || {
            letters
                .next()
                .map(|letter| plain(Class::Latin, u32::from(letter), accent, form))
        };
        return [next(), next()];
    }
    // Katakana is the hiragana of its sound, the katakana first of the two.
    if (0x3041..=0x3096).contains(&code) {
        return [Some(plain(Class::Kana, code, 0, 1)), None];
    }
    if (0x30A1..=0x30F6).contains(&code) {
        return [Some(plain(Class::Kana, code - 0x60, 0, 0)), None];
    }
    if code >= 0x3000 {
        return [Some(plain(Class::Wide, code, 0, form)), None];
    }
    if c.is_alphanumeric() {
        let lower = c.to_lowercase().next().map_or(code, u32::from);
        return [Some(plain(Class::Other, lower, 0, form)), None];
    }
    [Some(plain(Class::Sign, code, 0, form)), None]
}

fn weights(name: &str) -> impl Iterator<Item = Weight> + '_ {
    name.chars().flat_map(weights_of).flatten()
}

/// The order of two names as Encore orders them (see the module's notes): the letters without case and accents, then
/// the accents (of the marks too), then hiragana after katakana and full-width forms after the others, then the names
/// as they are written.
#[must_use]
pub fn name_order(a: &str, b: &str) -> Ordering {
    let letters = |name| {
        let letters = weights(name).filter(|weight| weight.class != Class::Mark);
        letters.map(|weight| (weight.class, weight.letter))
    };
    let accents = |name| weights(name).map(|weight| weight.accent);
    let forms = |name| {
        let letters = weights(name).filter(|weight| weight.class != Class::Mark);
        letters.map(|weight| weight.form)
    };
    letters(a)
        .cmp(letters(b))
        .then_with(|| accents(a).cmp(accents(b)))
        .then_with(|| forms(a).cmp(forms(b)))
        .then_with(|| a.cmp(b))
}

#[cfg(test)]
mod tests {
    use super::{LATIN_1, LATIN_EXTENDED_A, latin_plain, name_order};

    fn sorted(names: &[&str]) -> Vec<String> {
        let mut names: Vec<String> = names.iter().map(|name| (*name).to_owned()).collect();
        names.sort_by(|a, b| name_order(a, b));
        names
    }

    /// Encore CS6 (encore-behavior.md 9.137): New ▸ Slideshow of these pictures, chosen together, and the Project panel
    /// sorted by name, both put them in these orders.
    #[test]
    fn names_go_in_encores_order() {
        assert_eq!(
            sorted(&[
                "亜", "あ", "ア", "z", "x9", "x2", "x10", "AC", "Ab", "aa", "1", "_u"
            ]),
            [
                "_u", "1", "aa", "Ab", "AC", "x10", "x2", "x9", "z", "ア", "あ", "亜"
            ]
        );
        assert_eq!(
            sorted(&[
                "アイ", "ああ", "f", "eb", "éa", "a'e", "a-d", "ac", "Ab", "a1", "a b"
            ]),
            [
                "a b", "a1", "Ab", "ac", "a-d", "a'e", "éa", "eb", "f", "ああ", "アイ"
            ]
        );
        assert_eq!(
            sorted(&["Zeta", "s9", "s10", "Beta", "alpha"]),
            ["alpha", "Beta", "s10", "s9", "Zeta"]
        );
    }

    /// What Encore did not show is kept the same each time: names that differ only in case, or only by a hyphen, go as
    /// they are written; a plain letter before its accented ones; the letters Encore spells with two (Æ, ß, Œ, Ĳ) as
    /// those two; full-width letters and digits as their ASCII ones, after them.
    #[test]
    fn what_was_not_measured_is_one_order() {
        assert_eq!(sorted(&["ab", "Ab", "AB"]), ["AB", "Ab", "ab"]);
        assert_eq!(sorted(&["ab", "a-b"]), ["a-b", "ab"]);
        assert_eq!(sorted(&["é", "e", "è", "f"]), ["e", "è", "é", "f"]);
        assert_eq!(sorted(&["af", "Æ", "ad"]), ["ad", "Æ", "af"]);
        assert_eq!(
            sorted(&["sr", "ß", "st", "Œ", "of"]),
            ["Œ", "of", "sr", "ß", "st"]
        );
        assert_eq!(sorted(&["ｂ", "a", "b", "１"]), ["１", "a", "b", "ｂ"]);
        assert_eq!(sorted(&["ω", "z", "あ", "Ω"]), ["z", "Ω", "ω", "あ"]);
        assert_eq!(sorted(&["", "a", " "]), ["", " ", "a"]);
    }

    /// M6.1583: an accent written as a mark after its letter (a name of decomposed letters, as macOS makes them) is the
    /// plain letter, as the letter with the accent is, and comes before that one (it was a sign, before the digits and
    /// the letters: "éb" of a mark came before "ea").
    #[test]
    fn an_accent_of_a_mark_is_an_accent() {
        let marked = "e\u{301}b";
        assert_eq!(
            sorted(&["ec", marked, "éb", "ea"]),
            ["ea", marked, "éb", "ec"]
        );
        assert_eq!(sorted(&["e1", "e\u{301}", "e"]), ["e", "e\u{301}", "e1"]);
        assert_eq!(name_order(marked, marked), std::cmp::Ordering::Equal);
    }

    /// The tables of plain letters cover their blocks, one letter each, at the right places.
    #[test]
    fn accented_letters_have_their_plain_ones() {
        assert_eq!((LATIN_1.len(), LATIN_EXTENDED_A.len()), (64, 128));
        for (accented, plain) in [
            ('À', Some("a")),
            ('Ç', Some("c")),
            ('é', Some("e")),
            ('Ñ', Some("n")),
            ('×', None),
            ('Ø', Some("o")),
            ('Þ', None),
            ('ÿ', Some("y")),
            ('Ā', Some("a")),
            ('đ', Some("d")),
            ('ı', Some("i")),
            ('ĸ', Some("k")),
            ('ł', Some("l")),
            ('ŋ', Some("n")),
            ('ő', Some("o")),
            ('ŧ', Some("t")),
            ('ų', Some("u")),
            ('Ÿ', Some("y")),
            ('ž', Some("z")),
            ('ſ', Some("s")),
            ('Ƀ', None),
            ('a', None),
        ] {
            assert_eq!(latin_plain(accented), plain, "{accented}");
        }
    }
}
