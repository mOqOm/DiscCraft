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
//! M6.1661: Encore's order is Windows' (CompareString of English, without case: encore-behavior.md 9.152). The orders
//! measured in Encore of signs ("~" before "€", "+", "=", "×", "§"), of accents ("ea", "éa", "èa", "ėa", "êa", "ëa",
//! "ěa", "ĕa", "ēa", "ęa", "eb"), of scripts (Latin, Greek, Cyrillic, Armenian, Georgian, the kana, Hebrew, Arabic,
//! Devanagari, Thai, Bopomofo, Hangul, the kanji) and of the hyphen and the apostrophe ("ab", "a'b", "a-b", "ab-c",
//! "a-bc") are all Windows', which the tables below were read from (in the Windows 7 that Encore was measured on,
//! asking CompareString of each character, as a black box): the order of the signs, the plain letters and the accents
//! of the Latin letters, and the order of the scripts. A name of only the hyphen and the apostrophe and their like
//! comes first, a sign of the tables (the soft hyphen) is no letter at all. Before, the signs went by their code
//! points, an accent by its letter's, the scripts other than Latin by their code points between the Latin letters and
//! the kana, the kanji and Hangul by theirs after the kana, and the hyphen and the apostrophe were passed over
//! altogether ("a-b" came before "ab"). The kana and Hangul go as Windows weighs them as well: a voiced kana after its
//! plain one ("か", "が", "き"), a small one before its full-size one, the katakana before the hiragana; a Hangul
//! consonant just before the syllables it begins, the vowels after all the syllables; a full-width form of ASCII and
//! the ideographic space after their narrow ones (checked against Windows with 3,200 random names of these, in Encore's
//! Windows 7 and in Windows 11). Not matched: the conjoining jamo (U+1100 on) are taken for the consonants, which
//! Windows weighs apart ("ᄀ" after "ㄱ", "ᄂ" before "ㄴ"), and the half-width katakana and the other characters of no
//! table go by their code points after the kanji.
//!
//! M6.1583: an accent written as a mark after its letter (a combining mark, as the names of files made on macOS have
//! them: "e" and U+0301 for "é") is an accent too: it was a sign, so that "éb" of a mark came before "ea". (Windows
//! takes the mark and the letter with the accent for the same; here the mark comes first.)

use std::cmp::{Ordering, Reverse};

/// M6.1661: the plain letters of the Latin letters from U+00C0 to U+024F (Latin-1 Supplement, Latin Extended-A and -B),
/// one character each, as Windows weighs them: `*` two letters ([`latin`]), `-` no letter, an upper-case letter a
/// letter of its own after that one (Ŋ after n, Ŧ after t, ſ after s). (Before, Latin-1 and Latin Extended-A alone, Þ
/// no letter, Ŋ, Ŧ and ſ the plain ones.)
const LATIN_PLAIN: &str = concat!(
    "aaaaaa*ceeeeiiiidnooooo-ouuuuy**aaaaaa*ceeeeiiiidnooooo-ouuuuy*y", // U+00C0
    "aaaaaaccccccccddddeeeeeeeeeegggggggghhhhiiiiiiiiii**jjkkklllllll", // U+0100
    "lllnnnnnnnNNoooooo**rrrrrrssssssssttttTTuuuuuuuuuuuuwwyyyzzzzzzS", // U+0140
    "bbbbbbcccDddddeeeffggHiikkllmnnooooopprssssttttuuuvyyzzZZZZ---Zw", // U+0180
    "----*********aaiioouuuuuuuuuueaaaa**ggggkkooooZZj***ggHwnnaa**oo", // U+01C0
    "aaaaeeeeiiiioooorrrruuuusstteehhnDOOzzaaeeooooooooyyLNtjCPacclts", // U+0200
    "zZZbuveejjqqrryy",                                                 // U+0240
);

/// M6.1661: the place of the accent of each letter of [`LATIN_PLAIN`] among the letters of its plain one, in Windows
/// order (0 the plain letter's; one digit each, 0 to 9, a to z, then A to Z). The upper and the lower case have one.
const LATIN_ACCENT: &str = concat!(
    "325a6b0521453256a5325a60g2134100325a6b0521453256a5325a60g2134105", // U+00C0
    "9988cc113322442244887733aa66335522772266aa9988bb4100224411144332", // U+0100
    "2661166448119988cc002255441133554444330088776699bbaa444451122440", // U+0140
    "2366779880655bstr229a0jc5557479fttAA331ccbd6558kks3bb55022300048", // U+0180
    "000011100000077777755ggddffeeskkii22884433bbpp113000110822jj11nn", // U+01C0
    "ooppkkllffggrrss7788iijj8899uu4491006644bbkkoo44jj6600d100d665c9", // U+0200
    "8552c4cc44116699",                                                 // U+0240
);

/// M6.1661: the plain letters of Latin Extended Additional, U+1E00 to U+1EFF (as [`LATIN_PLAIN`]).
const LATIN_ADDITIONAL_PLAIN: &str = concat!(
    "aabbbbbbccddddddddddeeeeeeeeeeffgghhhhhhhhhhiiiikkkkkkllllllllmm", // U+1E00
    "mmmmnnnnnnnnoooooooopppprrrrrrrrssssssssssttttttttuuuuuuuuuuvvvv", // U+1E40
    "wwwwwwwwwwxxxxyyzzzzzzhtwyaS----aaaaaaaaaaaaaaaaaaaaaaaaeeeeeeee", // U+1E80
    "eeeeeeeeiiiioooooooooooooooooooooooouuuuuuuuuuuuuuyyyyyyyy------", // U+1EC0
);

/// M6.1661: the places of their accents (as [`LATIN_ACCENT`]).
const LATIN_ADDITIONAL_ACCENT: &str = concat!(
    "tt114455771177993388ggffooppii11661177335588iidd22667788bbaa9911", // U+1E00
    "223333aaccbbjjmmiihh11223399bbaa22775566aa1177bbaammqqppffgg1122", // U+1E40
    "22115533771122333377999268v10000ssnneeffqqlluugghhrrmmwwnnjj99dd", // U+1E80
    "eemmhhqqeehhvvqqddeeuullzzwwxxBByyCCllhhnnoottrruu22ccaa77000000", // U+1EC0
);

/// M6.1661: the signs in Windows' order: spaces, punctuation, brackets, quotes, currencies, symbols (of ASCII, Latin-1
/// Supplement, General Punctuation, the Currency Symbols and CJK Symbols and Punctuation). Before the digits.
const SIGNS: [u16; 174] = [
    0x0020, 0x3000, 0x00A0, 0x2055, 0x2056, 0x2058, 0x2059, 0x205A, 0x205B, 0x0021, 0x203C, 0x2049,
    0x0022, 0x204D, 0x204E, 0x0023, 0x2057, 0x2054, 0x0024, 0x2052, 0x2050, 0x0025, 0x204F, 0x204C,
    0x0026, 0x204B, 0x0028, 0x0029, 0x002A, 0x2051, 0x002C, 0x3001, 0x002E, 0x2024, 0x3002, 0x002F,
    0x003A, 0x003B, 0x003F, 0x2047, 0x2048, 0x0040, 0x005B, 0x2045, 0x005C, 0x005D, 0x2046, 0x005E,
    0x005F, 0x0060, 0x007B, 0x007C, 0x007D, 0x007E, 0x00A1, 0x00A6, 0x00A8, 0x00AF, 0x00B4, 0x00B8,
    0x00BF, 0x2016, 0x2017, 0x2018, 0x2019, 0x201A, 0x201B, 0x201C, 0x201D, 0x201E, 0x201F, 0x2032,
    0x2033, 0x2036, 0x2034, 0x2037, 0x2035, 0x2038, 0x204A, 0x2039, 0x2053, 0x203A, 0x203D, 0x203E,
    0x203F, 0x3008, 0x3009, 0x00A2, 0x300A, 0x00A3, 0x00A4, 0x300B, 0x00A5, 0x20B1, 0x300C, 0x20A0,
    0x300D, 0x20A3, 0x20A4, 0x300E, 0x20A5, 0x20AD, 0x20A6, 0x300F, 0x20A7, 0x20A8, 0x3010, 0x20A9,
    0x20AF, 0x3011, 0x20B0, 0x20AE, 0x20A2, 0x3014, 0x20AC, 0x20A1, 0x3015, 0x3016, 0x3017, 0x3018,
    0x3019, 0x301A, 0x20B2, 0x301B, 0x20B3, 0x301D, 0x20B4, 0x301E, 0x20B5, 0x301F, 0x20AA, 0x20AB,
    0x3003, 0x3006, 0x002B, 0x2044, 0x003C, 0x003D, 0x003E, 0x00B1, 0x00AB, 0x00BB, 0x00D7, 0x00F7,
    0x00A7, 0x00A9, 0x00AC, 0x00AE, 0x00B0, 0x00B5, 0x00B6, 0x00B7, 0x2025, 0x2026, 0x3012, 0x3013,
    0x3020, 0x3036, 0x303F, 0x3004, 0x2020, 0x2021, 0x2022, 0x2023, 0x2030, 0x2031, 0x203B, 0x2040,
    0x2041, 0x2042, 0x205C, 0x205D, 0x205E, 0x3037,
];

/// M6.1661: the signs of [`SIGNS`] that Windows weighs as the one before them.
const SIGNS_ALIKE: [u16; 21] = [
    0x204D, 0x2057, 0x2052, 0x204F, 0x204B, 0x2024, 0x204A, 0x2053, 0x300A, 0x300B, 0x300E, 0x20AD,
    0x300F, 0x3010, 0x3011, 0x3014, 0x3015, 0x301B, 0x301D, 0x301E, 0x301F,
];

/// Where a character goes in the order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Class {
    /// A space or another sign.
    Sign,
    Digit,
    /// A letter, of the script at that place ([`SCRIPTS`]: Latin first).
    Letter(u8),
    /// M6.1583: a combining mark, which is no letter but an accent of the letter before it ([`is_mark`]).
    Mark,
}

/// The place of the Latin letters among the scripts.
const LATIN: u8 = 0;
/// M6.1661: the place of the letters of scripts not in [`SCRIPTS`] below U+3000: after those before the kana.
const OTHER_SCRIPT: u8 = 6;
/// The place of the kana.
const KANA: u8 = 7;
/// M6.1661: the place of the Hangul (its syllables and jamo: [`hangul`]).
const HANGUL: u8 = 37;
/// The kanji and everything else from U+3000 on that is not in [`SCRIPTS`] nor a sign of [`SIGNS`].
const WIDE: u8 = u8::MAX;

/// M6.1661: the scripts after the Latin letters in Windows' order (the first and the last code of each block, and the
/// place of its script; read from one letter of each).
const SCRIPTS: [(u32, u32, u8); 41] = [
    (0x0370, 0x03FF, 1), // Greek
    (0x1F00, 0x1FFF, 1),
    (0x0400, 0x052F, 2), // Cyrillic
    (0x0530, 0x058F, 3), // Armenian
    (0x10A0, 0x10FF, 4), // Georgian
    (0x2D00, 0x2D2F, 4),
    (0x2C80, 0x2CFF, 5), // Coptic
    // (6: OTHER_SCRIPT, 7: KANA.)
    (0x0590, 0x05FF, 8), // Hebrew
    (0x0600, 0x06FF, 9), // Arabic
    (0x0750, 0x077F, 9),
    (0x0700, 0x074F, 10), // Syriac
    (0x0780, 0x07BF, 11), // Thaana
    (0x0900, 0x097F, 12), // Devanagari
    (0x0980, 0x09FF, 13), // Bengali
    (0x0A00, 0x0A7F, 14), // Gurmukhi
    (0x0A80, 0x0AFF, 15), // Gujarati
    (0x0B00, 0x0B7F, 16), // Oriya
    (0x0B80, 0x0BFF, 17), // Tamil
    (0x0C00, 0x0C7F, 18), // Telugu
    (0x0C80, 0x0CFF, 19), // Kannada
    (0x0D00, 0x0D7F, 20), // Malayalam
    (0x0D80, 0x0DFF, 21), // Sinhala
    (0x0E00, 0x0E7F, 22), // Thai
    (0x1000, 0x109F, 23), // Myanmar
    (0x1800, 0x18AF, 24), // Mongolian
    (0x0F00, 0x0FFF, 25), // Tibetan
    (0x0E80, 0x0EFF, 26), // Lao
    (0x1780, 0x17FF, 27), // Khmer
    (0x1400, 0x167F, 28), // Canadian syllabics
    (0x13A0, 0x13FF, 29), // Cherokee
    (0x16A0, 0x16FF, 30), // Runic
    (0x1680, 0x169F, 31), // Ogham
    (0x2D30, 0x2D7F, 32), // Tifinagh
    (0x1200, 0x139F, 33), // Ethiopic
    (0x07C0, 0x07FF, 34), // N'Ko
    (0xA000, 0xA4CF, 35), // Yi
    (0x3100, 0x312F, 36), // Bopomofo
    (0x31A0, 0x31BF, 36),
    // (37: HANGUL.)
    (0x4E00, 0x9FFF, 40), // the kanji
    (0xF900, 0xFAFF, 41),
    (0x3400, 0x4DBF, 42),
];

/// M6.1661: the signs that Windows passes over like the hyphen and the apostrophe, in its order: the apostrophe, the
/// hyphen, its likes and the dashes, the wave dash and the wavy dash.
const PASSED: [u16; 12] = [
    0x0027, 0x002D, 0x2010, 0x2011, 0x2027, 0x2043, 0x2012, 0x2013, 0x2014, 0x2015, 0x301C, 0x3030,
];

/// M6.1661: the plain kana of each kana from U+3041 (ぁ) to U+3096 (ゖ): its sound without the voicing marks, full size.
const KANA_PLAIN: &str = "ああいいううええおおかかききくくけけここささししすすせせそそたたちちつつつててととなにぬねのはははひひひふふふへへへほほほまみむめもややゆゆよよらりるれろわわゐゑをんうかけ";
/// M6.1661: what each kana of [`KANA_PLAIN`] has more: `v` the voicing mark, `p` the half-voicing mark, `s` small, `-`
/// nothing.
const KANA_MARKS: &str =
    "s-s-s-s-s--v-v-v-v-v-v-v-v-v-v-v-vs-v-v-v------vp-vp-vp-vp-vp-----s-s-s------s-----vss";

/// M6.1661: the consonants of Hangul Compatibility Jamo, U+3131 (ㄱ) to U+314E (ㅎ), as twice the initial consonant they
/// go before the syllables of (even), or after (odd: the ones that begin no syllable, ㄳ after the syllables of ㄲ).
const HANGUL_CONSONANTS: [u8; 30] = [
    0, 2, 3, 4, 5, 5, 6, 8, 10, 11, 11, 11, 11, 11, 11, 11, 12, 14, 16, 17, 18, 20, 22, 24, 26, 28,
    30, 32, 34, 36,
];

/// One letter's weights: what it is (compared first, over the whole name), its accent (then), whether it is a
/// full-width form (then), whether a kana is full-size (then: a small kana first), and whether it is a hiragana (last).
#[derive(Clone, Copy, Debug)]
struct Weight {
    class: Class,
    letter: u32,
    accent: u32,
    case: u8,
    size: u8,
    form: u8,
}

/// The plain letters of an accented Latin letter (`None` for one that has none), and the place of its accent among the
/// letters of those (0 the plain letter's). An upper-case letter in the tables is a letter of its own after that one
/// ("Ŋ" after "n"; such letters are one letter here, told apart by their places as accents).
fn latin(c: char) -> Option<(&'static str, u32)> {
    let letters = match c {
        'Æ' | 'æ' | 'Ǣ' | 'ǣ' | 'Ǽ' | 'ǽ' => Some("ae"),
        'Þ' | 'þ' => Some("th"),
        'ß' => Some("ss"),
        'Ĳ' | 'ĳ' => Some("ij"),
        'Œ' | 'œ' => Some("oe"),
        'Ǆ' | 'ǅ' | 'ǆ' | 'Ǳ' | 'ǲ' | 'ǳ' => Some("dz"),
        'Ǉ' | 'ǈ' | 'ǉ' => Some("lj"),
        'Ǌ' | 'ǋ' | 'ǌ' => Some("nj"),
        'ª' => return Some(("a", 1)),
        'º' => return Some(("o", 1)),
        _ => None,
    };
    let code = u32::from(c);
    let (plain, accents, start) = match code {
        0xC0..=0x24F => (LATIN_PLAIN, LATIN_ACCENT, 0xC0),
        0x1E00..=0x1EFF => (LATIN_ADDITIONAL_PLAIN, LATIN_ADDITIONAL_ACCENT, 0x1E00),
        _ => return None,
    };
    let at = usize::try_from(code - start).ok()?;
    // The tables are ASCII: one byte is one character.
    let accent = accents.as_bytes().get(at).copied().and_then(accent_place)?;
    let letters = match letters {
        Some(letters) => letters,
        None => plain
            .get(at..=at)
            .filter(|letter| letter.bytes().all(|byte| byte.is_ascii_alphabetic()))?,
    };
    Some((letters, accent))
}

/// The place an accent digit of the tables stands for: `0` to `9`, `a` to `z` (10 to 35), `A` to `Z` (36 on).
fn accent_place(digit: u8) -> Option<u32> {
    match digit {
        b'0'..=b'9' => Some(u32::from(digit - b'0')),
        b'a'..=b'z' => Some(10 + u32::from(digit - b'a')),
        b'A'..=b'Z' => Some(36 + u32::from(digit - b'A')),
        _ => None,
    }
}

/// M6.1661: the place of sign `code` among the signs of the table ([`SIGNS`]; those Windows weighs alike share one).
/// Other signs go after them, by their code points.
fn sign_rank(code: u32) -> u32 {
    let table = u32::try_from(SIGNS.len()).unwrap_or(u32::MAX);
    let Some(mut at) = SIGNS.iter().position(|sign| u32::from(*sign) == code) else {
        return table.saturating_add(code);
    };
    while at > 0 && SIGNS.get(at).is_some_and(|sign| SIGNS_ALIKE.contains(sign)) {
        at -= 1;
    }
    u32::try_from(at).unwrap_or(table)
}

/// M6.1661: the place of `code` among the signs that Windows passes over like the hyphen and the apostrophe
/// ([`PASSED`]), if it is one.
fn passed_rank(code: u32) -> Option<u32> {
    let at = PASSED.iter().position(|sign| u32::from(*sign) == code)?;
    u32::try_from(at).ok()
}

/// M6.1661: the place of the script of letter `code` ([`SCRIPTS`]): letters of other scripts below U+3000 after those
/// before the kana, and the rest after all.
fn script_of(code: u32) -> u8 {
    SCRIPTS
        .iter()
        .find(|(first, last, _)| (*first..=*last).contains(&code))
        .map_or(
            if code < 0x3000 { OTHER_SCRIPT } else { WIDE },
            |(_, _, place)| *place,
        )
}

/// M6.1661: a kana's plain kana (U+3041 on), its voicing (0 none, 1 voiced, 2 half-voiced; weighed as an accent) and
/// whether it is small, from its place from U+3041.
fn kana(at: u32) -> Option<(u32, u32, bool)> {
    let at = usize::try_from(at).ok()?;
    let plain = KANA_PLAIN.chars().nth(at)?;
    let (voicing, small) = match KANA_MARKS.as_bytes().get(at)? {
        b'v' => (1, false),
        b'p' => (2, false),
        b's' => (0, true),
        _ => (0, false),
    };
    Some((u32::from(plain), voicing, small))
}

/// M6.1661: where Hangul letter `code` goes among the Hangul, in Windows' order: the syllables by their code points,
/// each consonant of Hangul Compatibility Jamo before the syllables it begins (ㄱ before 가, ㄲ before 까), those that
/// begin none after the syllables of the one before (ㄳ before ㄴ), its vowels after the syllables; a conjoining
/// consonant that begins syllables as its compatibility one, the rest of the jamo after the syllables.
fn hangul(code: u32) -> Option<u32> {
    let after = 19 << 16;
    match code {
        0xAC00..=0xD7A3 => Some((((code - 0xAC00) / 588) << 16) + 1 + (code - 0xAC00) % 588),
        0x3131..=0x314E => {
            let slot = u32::from(*HANGUL_CONSONANTS.get(usize::try_from(code - 0x3131).ok()?)?);
            Some(
                ((slot / 2) << 16)
                    + if slot % 2 == 0 {
                        0
                    } else {
                        0xF000 + code - 0x3131
                    },
            )
        }
        0x314F..=0x318F => Some(after + code - 0x3100),
        0x1100..=0x1112 => Some((code - 0x1100) << 16),
        0x1113..=0x11FF => Some(after + 0x100 + code - 0x1100),
        _ => None,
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

/// What one character weighs.
enum Piece {
    /// Weights: one, or two for a letter Encore spells with two.
    Letters([Option<Weight>; 2]),
    /// M6.1661: a sign passed over like the hyphen (its place in [`PASSED`]), weighed last.
    Passed(u32),
    /// The soft hyphen, which weighs nothing.
    Nothing,
}

/// The weights of one character.
fn piece_of(c: char) -> Piece {
    let plain = |class, letter, accent, case| Weight {
        class,
        letter,
        accent,
        case,
        size: 0,
        form: 0,
    };
    let one = |weight| Piece::Letters([Some(weight), None]);
    // A full-width form of ASCII is its ASCII letter, told apart after the accents (M6.1661: and the ideographic space
    // a space).
    let (c, case) = match u32::from(c) {
        code @ 0xFF01..=0xFF5E => match char::from_u32(code - 0xFEE0) {
            Some(narrow) => (narrow, 1),
            None => (c, 0),
        },
        0x3000 => (' ', 1),
        _ => (c, 0),
    };
    let code = u32::from(c);
    if code == 0xAD {
        return Piece::Nothing;
    }
    if let Some(rank) = passed_rank(code) {
        return Piece::Passed(rank);
    }
    if is_mark(code) {
        return one(plain(Class::Mark, code, code, 0));
    }
    if c.is_ascii_digit() {
        return one(plain(Class::Digit, code, 0, case));
    }
    if c.is_ascii_alphabetic() {
        let lower = u32::from(c.to_ascii_lowercase()) << 1;
        return one(plain(Class::Letter(LATIN), lower, 0, case));
    }
    if let Some((letters, accent)) = latin(c) {
        let mut letters = letters.bytes();
        let mut next = || {
            letters.next().map(|letter| {
                // (An upper-case letter of the tables is the letter after its lower-case one.)
                let after = u32::from(letter.is_ascii_uppercase());
                let letter = (u32::from(letter.to_ascii_lowercase()) << 1) | after;
                plain(Class::Letter(LATIN), letter, accent, case)
            })
        };
        return Piece::Letters([next(), next()]);
    }
    // Katakana is the hiragana of its sound, the katakana first of the two. M6.1661: a voiced kana is its plain one
    // with an accent (が after か, before き), a small one its full-size one told apart after the full-width forms (ぁ
    // before あ).
    let (hiragana, katakana) = (0x3041..=0x3096, 0x30A1..=0x30F6);
    let as_kana = if hiragana.contains(&code) {
        kana(code - 0x3041).map(|found| (found, 1))
    } else if katakana.contains(&code) {
        kana(code - 0x30A1).map(|found| (found, 0))
    } else if (0x30F7..=0x30FA).contains(&code) {
        // (ヷ ヸ ヹ ヺ: わ ゐ ゑ を voiced.)
        kana(code - 0x30F7 + 0x4E).map(|(plain, _, small)| ((plain, 1, small), 0))
    } else {
        None
    };
    if let Some(((letter, voicing, small), form)) = as_kana {
        let weight = Weight {
            size: u8::from(!small),
            form,
            ..plain(Class::Letter(KANA), letter, voicing, 0)
        };
        return one(weight);
    }
    if let Some(letter) = hangul(code) {
        return one(plain(Class::Letter(HANGUL), letter, 0, case));
    }
    if SIGNS.iter().any(|sign| u32::from(*sign) == code) {
        return one(plain(Class::Sign, sign_rank(code), 0, case));
    }
    if c.is_alphanumeric() || code >= 0x3000 {
        let lower = c.to_lowercase().next().map_or(code, u32::from);
        return one(plain(Class::Letter(script_of(code)), lower, 0, case));
    }
    one(plain(Class::Sign, sign_rank(code), 0, case))
}

fn weights(name: &str) -> impl Iterator<Item = Weight> + '_ {
    name.chars()
        .filter_map(|c| match piece_of(c) {
            Piece::Letters(weights) => Some(weights),
            Piece::Passed(_) | Piece::Nothing => None,
        })
        .flatten()
        .flatten()
}

/// M6.1661: the signs passed over in `name`, as Windows weighs them last: by where they are (one further in first) and
/// which they are.
fn passed(name: &str) -> impl Iterator<Item = (Reverse<usize>, u32)> + '_ {
    name.chars()
        .enumerate()
        .filter_map(|(at, c)| match piece_of(c) {
            Piece::Passed(rank) => Some((Reverse(at), rank)),
            Piece::Letters(_) | Piece::Nothing => None,
        })
}

/// The order of two names as Encore orders them (see the module's notes): the letters without case and accents, then
/// the accents (of the marks too), then full-width forms after the others, then small kana before full-size ones, then
/// hiragana after katakana, then the signs passed over, then the names as they are written.
#[must_use]
pub fn name_order(a: &str, b: &str) -> Ordering {
    let letters = |name| {
        let letters = weights(name).filter(|weight| weight.class != Class::Mark);
        letters.map(|weight| (weight.class, weight.letter))
    };
    let accents = |name| weights(name).map(|weight| weight.accent);
    let cases = |name| {
        let letters = weights(name).filter(|weight| weight.class != Class::Mark);
        letters.map(|weight| weight.case)
    };
    let sizes = |name| {
        let letters = weights(name).filter(|weight| weight.class != Class::Mark);
        letters.map(|weight| weight.size)
    };
    let forms = |name| {
        let letters = weights(name).filter(|weight| weight.class != Class::Mark);
        letters.map(|weight| weight.form)
    };
    letters(a)
        .cmp(letters(b))
        .then_with(|| accents(a).cmp(accents(b)))
        .then_with(|| cases(a).cmp(cases(b)))
        .then_with(|| sizes(a).cmp(sizes(b)))
        .then_with(|| forms(a).cmp(forms(b)))
        .then_with(|| passed(a).cmp(passed(b)))
        .then_with(|| a.cmp(b))
}

#[cfg(test)]
mod tests {
    use super::{
        LATIN_ACCENT, LATIN_ADDITIONAL_ACCENT, LATIN_ADDITIONAL_PLAIN, LATIN_PLAIN, SIGNS,
        SIGNS_ALIKE, latin, name_order,
    };

    fn sorted(names: &[&str]) -> Vec<String> {
        let mut names: Vec<String> = names.iter().map(|name| (*name).to_owned()).collect();
        names.sort_by(|a, b| name_order(a, b));
        names
    }

    /// `names` (in Encore's order) are in that order however they were.
    fn in_order(names: &[&str]) {
        let mut turned: Vec<&str> = names.to_vec();
        turned.reverse();
        assert_eq!(sorted(&turned), names);
        let mut mixed: Vec<&str> = names
            .iter()
            .step_by(2)
            .chain(names.iter().skip(1).step_by(2))
            .copied()
            .collect();
        mixed.rotate_left(names.len() / 3);
        assert_eq!(sorted(&mixed), names);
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

    /// M6.1661: the orders Encore CS6 put more names in (the Project panel sorted by name both ways, and New ▸
    /// Slideshow of the first four sets; encore-behavior.md 9.152): the signs among themselves, the accents, the
    /// letters spelled with two, the scripts, and the hyphen and the apostrophe. Before, the signs went by their code
    /// points ("+" after "*"), the accents too ("è" before "é"), the scripts other than Latin by theirs before the kana
    /// and the kanji and Hangul after it ("亜" before "한"), and "a-b" and "a'b" before "ab".
    #[test]
    fn more_names_go_in_encores_order() {
        in_order(&[
            "!x", "#x", "$x", "%x", "&x", "(x", ")x", ",x", ".x", ";x", "@x", "[x", "]x", "^x",
            "_x", "`x", "{x", "}x", "~x", "€x", "+x", "=x", "×x", "§x", "0x", "a x", "ax", "'x",
            "-x",
        ]);
        in_order(&[
            "ea", "éa", "èa", "ėa", "êa", "ëa", "ěa", "ĕa", "ēa", "ęa", "eb", "oa", "óa", "òa",
            "ôa", "öa", "ōa", "õa", "őa", "øa", "ob",
        ]);
        in_order(&[
            "ad", "æ", "af", "ca", "ça", "cb", "ia", "ıa", "ib", "na", "ña", "nb", "sr", "ß", "st",
            "ua", "üa", "ub",
        ]);
        in_order(&[
            "Ａ", "z", "α", "ω", "а", "ж", "я", "Ա", "ა", "ア", "א", "ا", "क", "ก", "ㄅ", "ㄱ",
            "한", "亜",
        ]);
        in_order(&[
            "、a", "「a", "0a", "ab", "a'b", "a-b", "ab-c", "a-bc", "ea", "éa", "èa", "nz", "ŋa",
            "oa", "sz", "ſa", "ta", "tha", "þb", "thc",
        ]);
    }

    /// M6.1661: names of the signs, letters and scripts of the tables in Windows' order (CompareString of English,
    /// without case, in the Windows 7 Encore was measured on: one of the sets of random names it sorted), and more of
    /// the hyphen and the apostrophe and their likes: one passed over further in comes first, more of them later, a
    /// name of them alone first of all.
    #[test]
    fn names_go_in_windows_order() {
        in_order(&[
            "'",
            "-",
            "‐",
            "　。βdx",
            "！1",
            "！ß",
            "\u{ad}！xDy",
            "#",
            "%D6ACã",
            "&òいＡ",
            "(",
            "（",
            "（-",
            "（|C",
            "（4xY",
            "(B‐-",
            "（ŧ",
            "*が",
            ",",
            "‐,Α",
            "、‐",
            ".9š",
            ":3１7",
            ";",
            "?",
            "@Béd",
            "@ガzб",
            "]C1",
            "-]CÆａî",
        ]);
        in_order(&["ab", "ab-", "a-b", "a--b", "a–b", "-ab"]);
        in_order(&["a-bc", "a-b-c"]);
        in_order(&["a'b-c", "a-b'c"]);
        in_order(&["ạa", "ếa", "ệa", "ờa", "ựa", "ẏa"]);
    }

    /// M6.1661: kana, Hangul and the ideographic space go in Windows' order (CompareStringW, the order Encore's panels
    /// and slideshows take): a voiced kana after its plain one, a small one before its full-size one, katakana before
    /// hiragana; a Hangul consonant before the syllables it begins, its vowels after all of them; the ideographic space
    /// a space, after the narrow one. (These came out of the random names Encore's Windows sorted, encore-behavior.md
    /// 9.152, and Windows sorts these lists so.)
    #[test]
    fn kana_and_hangul_go_in_windows_order() {
        in_order(&[
            "abぁ", "abあ", "ァ", "ぁ", "ア", "あ", "う", "ヴ", "ゔ", "ヵ", "ゕ", "カ", "か", "ガ",
            "が", "き", "ハ", "は", "ば", "ぱ", "ヮ", "ゎ", "わ", "ヷ",
        ]);
        in_order(&[
            "ㄱ", "가", "각", "ㄲ", "까", "ㄳ", "ㄴ", "나", "ㅎ", "하", "힣", "ㅏ",
        ]);
        in_order(&["\u{3000}1c$", " 4", " a", "\u{3000}a", "a"]);
    }

    /// What Windows does not tell apart is kept the same each time, as it is written: names that differ only in case,
    /// a letter spelled with two and those two, a name with the soft hyphen and the one without it.
    #[test]
    fn what_windows_takes_for_the_same_goes_as_written() {
        assert_eq!(sorted(&["ab", "Ab", "AB"]), ["AB", "Ab", "ab"]);
        assert_eq!(sorted(&["æ", "ae", "Æ"]), ["ae", "Æ", "æ"]);
        assert_eq!(sorted(&["ß", "ss"]), ["ss", "ß"]);
        assert_eq!(sorted(&["a\u{ad}b", "ab"]), ["ab", "a\u{ad}b"]);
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

    /// The tables cover their blocks, one character each, at the right places.
    #[test]
    fn accented_letters_have_their_plain_ones() {
        assert_eq!((LATIN_PLAIN.len(), LATIN_ACCENT.len()), (400, 400));
        assert_eq!(
            (LATIN_ADDITIONAL_PLAIN.len(), LATIN_ADDITIONAL_ACCENT.len()),
            (256, 256)
        );
        assert!(SIGNS_ALIKE.iter().all(|sign| SIGNS.contains(sign)));
        assert!(SIGNS.first() != SIGNS_ALIKE.first());
        for (accented, plain) in [
            ('À', Some(("a", 3))),
            ('Ç', Some(("c", 5))),
            ('é', Some(("e", 1))),
            ('è', Some(("e", 2))),
            ('Ñ', Some(("n", 5))),
            ('×', None),
            ('Ø', Some(("o", 16))),
            ('Þ', Some(("th", 0))),
            ('ÿ', Some(("y", 5))),
            ('Ā', Some(("a", 9))),
            ('đ', Some(("d", 4))),
            ('ı', Some(("i", 1))),
            ('ĸ', Some(("k", 1))),
            ('ł', Some(("l", 6))),
            ('ŋ', Some(("N", 1))),
            ('ő', Some(("o", 12))),
            ('ŧ', Some(("T", 0))),
            ('ų', Some(("u", 10))),
            ('Ÿ', Some(("y", 5))),
            ('ž', Some(("z", 4))),
            ('ſ', Some(("S", 0))),
            ('Ƀ', Some(("b", 2))),
            ('ǅ', Some(("dz", 1))),
            ('ª', Some(("a", 1))),
            ('ạ', Some(("a", 28))),
            ('ỹ', Some(("y", 7))),
            ('a', None),
        ] {
            assert_eq!(latin(accented), plain, "{accented}");
        }
    }
}
