//! M6.811: the clips of a timeline that are transcoded as film (23.976 pictures a second, each shown for two or three
//! fields by its `repeat_first_field`) play as long as the timeline has them, and each starts on a frame's first field.
//!
//! The timeline counts frames of 29.97 a second, five of them four film pictures. A clip's pictures were cut out of the
//! transcode with the pulldown they had there, as long as their number makes: up to a field or two less, or more, than the
//! clip on the timeline, one clip after another, while the sound, the chapters and the subtitles stayed where the timeline
//! has them; and a clip of an odd number of fields was followed by a clip that starts with the wrong field. So the
//! pulldown is written anew where the clips are joined: the pictures share the clip's fields evenly.
//!
//! M6.812: so is that of film used as it is (a film DVD's VOB), as far as the joint needs it: a clip cut out of it may
//! start or end in the middle of a frame.
//!
//! M6.1217: film made 23.976 pictures a second is shown for three fields and two in turn from the clip's first picture on,
//! as the film is, and only its last pictures make up for the field or two the clip has more or less. Shared evenly over
//! the clip, the pictures were up to two fields from their places by its end, and a chapter there, whose GOP was started
//! on the picture of its time in the film, started one picture early: 1.5 frames.

use std::fs;
use std::io::{BufReader, Read, Result, Seek, SeekFrom, Write};

/// The bits of a picture coding extension's fourth byte (ISO/IEC 13818-2, 6.2.3.1).
const TOP_FIELD_FIRST: u8 = 0x80;
const REPEAT_FIRST_FIELD: u8 = 0x02;

/// A picture of the stream, in the order it is coded.
struct Picture {
    /// The GOP it is in, and its place there as it is shown: the order the pictures are shown in.
    shown: (u32, u16),
    /// Where the byte with its flags is in the file, and the byte.
    flags: Option<(u64, u8)>,
}

/// How the pictures of a clip share its fields.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Share {
    /// As film is shown, from the clip's first picture on ([`steadily`]): film made 23.976 pictures a second.
    AsFilm,
    /// As they do already, but for a field or two at the clip's end: film used as it is, which may have stretches of 29.97
    /// pictures a second between those of 23.976.
    AsTheyDo,
}

/// The most fields a clip is made longer or shorter by at its end: what its first and last pictures leave of a frame.
const MOST_FIELDS: u64 = 2;
/// M6.1217: the most fields the last pictures of film made 23.976 pictures a second make up for: what rounding its pictures
/// and the clip's frames leaves (a picture is two fields and a half); with more, the pictures share the clip's evenly.
const MOST_MADE_UP: u64 = 4;

/// The fields picture `index` of `pictures` is shown for when they share `fields` evenly from a frame's first field on:
/// (the first field it is shown in, the first field the next one is).
fn span(index: u64, pictures: u64, fields: u64) -> (u64, u64) {
    let start = |index: u64| {
        let twice = u128::from(index) * u128::from(fields) * 2 + u128::from(pictures);
        u64::try_from(twice / (u128::from(pictures) * 2).max(1)).unwrap_or(u64::MAX)
    };
    (start(index), start(index.saturating_add(1)))
}

/// The fields each of `count` pictures is shown for when they share `fields` evenly; `None` when that is not two or three
/// for each.
fn evenly(count: u64, fields: u64) -> Option<Vec<u64>> {
    if count == 0 || fields < count.saturating_mul(2) || fields > count.saturating_mul(3) {
        return None;
    }
    let spans = (0..count).map(|index| {
        let (start, end) = span(index, count, fields);
        end.saturating_sub(start)
    });
    Some(spans.collect())
}

/// M6.1217: the fields each of `count` pictures of film is shown for in a clip of `fields`: three and two in turn, as the
/// film is ([`disccraft_mpeg2venc::encoder::pulldown_flags`]), so that each is shown at its time in the film (half a field
/// late at the most), the last ones a field shorter or longer to make up for the rest ([`at_the_end`]). Evenly when that
/// is more than [`MOST_MADE_UP`] fields; `None` when there are too few or too many pictures for two or three each.
fn steadily(count: u64, fields: u64) -> Option<Vec<u64>> {
    if count == 0 || fields < count.saturating_mul(2) || fields > count.saturating_mul(3) {
        return None;
    }
    let shown: Vec<u64> = (0..count)
        .map(|index| if index.is_multiple_of(2) { 3 } else { 2 })
        .collect();
    let all: u64 = shown.iter().sum();
    if fields.abs_diff(all) > MOST_MADE_UP {
        return evenly(count, fields);
    }
    Some(at_the_end(shown, fields, MOST_MADE_UP))
}

/// The fields the pictures are shown for now (`shown`), the last ones changed so that there are `fields` in all. When that
/// is more than `most` fields away, they stay as they are.
fn at_the_end(mut shown: Vec<u64>, fields: u64, most: u64) -> Vec<u64> {
    let all: u64 = shown.iter().sum();
    let mut missing = fields.abs_diff(all);
    if missing > most {
        return shown;
    }
    let (from, to) = if fields > all { (2, 3) } else { (3, 2) };
    for picture in shown.iter_mut().rev().filter(|shown| **shown == from) {
        if missing == 0 {
            break;
        }
        *picture = to;
        missing = missing.saturating_sub(1);
    }
    shown
}

/// Has the film pictures of the MPEG-2 video in the bytes `range` of `file` shown for `frames` frames of the disc in all:
/// each for two or three fields, shared as `share` says, from a frame's first field on. Nothing is changed when there are
/// too few or too many pictures for that (a film picture is shown for two or three fields), or when one is not a film
/// picture.
pub(crate) fn pace(
    file: &mut fs::File,
    range: (u64, u64),
    frames: u64,
    share: Share,
) -> Result<bool> {
    let mut pictures = pictures(file, range)?;
    pictures.sort_by_key(|picture| picture.shown);
    let Some(flags) = pictures
        .iter()
        .map(|picture| picture.flags)
        .collect::<Option<Vec<(u64, u8)>>>()
    else {
        return Ok(false);
    };
    let fields = frames.saturating_mul(2);
    let shown = match share {
        Share::AsFilm => steadily(u64::try_from(flags.len()).unwrap_or(u64::MAX), fields),
        Share::AsTheyDo => {
            let now = flags
                .iter()
                .map(|(_, byte)| 2 + u64::from(byte & REPEAT_FIRST_FIELD != 0));
            Some(at_the_end(now.collect(), fields, MOST_FIELDS))
        }
    };
    let Some(shown) = shown else {
        return Ok(false);
    };
    let mut changes = Vec::new();
    let mut field = 0_u64;
    for ((at, old), shown) in flags.into_iter().zip(shown) {
        let mut new = old & !(TOP_FIELD_FIRST | REPEAT_FIRST_FIELD);
        if field.is_multiple_of(2) {
            new |= TOP_FIELD_FIRST;
        }
        if shown > 2 {
            new |= REPEAT_FIRST_FIELD;
        }
        field = field.saturating_add(shown);
        if new != old {
            changes.push((at, new));
        }
    }
    for (at, byte) in changes {
        let _ = file.seek(SeekFrom::Start(at))?;
        file.write_all(&[byte])?;
    }
    Ok(true)
}

/// The pictures of the MPEG-2 video in the bytes `from..to` of `file`.
fn pictures(file: &mut fs::File, (from, to): (u64, u64)) -> Result<Vec<Picture>> {
    /// The bytes of a header that are looked at: a start code's own four and five after it.
    const HEAD: usize = 9;
    let _ = file.seek(SeekFrom::Start(from))?;
    let mut input = BufReader::with_capacity(1 << 20, &mut *file).take(to.saturating_sub(from));
    let mut pictures: Vec<Picture> = Vec::new();
    let mut gops = 0_u32;
    let mut buffer = Vec::new();
    // Where the buffer's first byte is in the file.
    let mut base = from;
    loop {
        let read = (&mut input).take(1 << 20).read_to_end(&mut buffer)?;
        let last = read == 0;
        let usable = if last {
            buffer.len()
        } else {
            buffer.len().saturating_sub(HEAD)
        };
        let mut at = 0_usize;
        while at < usable {
            // The next start code from here on.
            let Some(found) = buffer
                .get(at..)
                .and_then(|rest| rest.windows(3).position(|bytes| bytes == [0, 0, 1]))
                .map(|found| at.saturating_add(found))
                .filter(|found| *found < usable)
            else {
                break;
            };
            let byte = |offset: usize| buffer.get(found.saturating_add(offset)).copied();
            match byte(3) {
                Some(0xB8) => gops = gops.saturating_add(1),
                Some(0x00) => {
                    let reference = byte(4)
                        .zip(byte(5))
                        .map_or(0, |(high, low)| u16::from(high) << 2 | u16::from(low >> 6));
                    pictures.push(Picture {
                        shown: (gops, reference),
                        flags: None,
                    });
                }
                // The picture coding extension: of a frame picture that is a progressive frame.
                Some(0xB5) if byte(4).is_some_and(|first| first >> 4 == 8) => {
                    let film = byte(6).is_some_and(|byte| byte & 0x03 == 0x03)
                        && byte(8).is_some_and(|byte| byte & 0x80 != 0);
                    let place = base
                        .saturating_add(u64::try_from(found).unwrap_or(u64::MAX))
                        .saturating_add(7);
                    if let (Some(picture), true, Some(flags)) = (pictures.last_mut(), film, byte(7))
                    {
                        picture.flags = Some((place, flags));
                    }
                }
                _ => {}
            }
            at = found.saturating_add(3);
        }
        if last {
            return Ok(pictures);
        }
        let _ = buffer.drain(..usable);
        base = base.saturating_add(u64::try_from(usable).unwrap_or(u64::MAX));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A stream of `gops` GOPs of three pictures, coded in the order 2, 0, 1 of their turns to be shown.
    fn stream(gops: u16) -> Vec<u8> {
        let mut bytes = vec![0, 0, 1, 0xB3, 0x2D, 0x01, 0xE0, 0x24];
        for _ in 0..gops {
            bytes.extend_from_slice(&[0, 0, 1, 0xB8, 0, 8, 0, 0x40]);
            for reference in [2_u16, 0, 1] {
                let [high, low] = (reference << 6).to_be_bytes();
                bytes.extend_from_slice(&[0, 0, 1, 0x00, high, low, 0, 0]);
                bytes.extend_from_slice(&[0, 0, 1, 0xB5, 0x8F, 0xFF, 0xF3, 0x41, 0x80]);
                bytes.extend_from_slice(&[0, 0, 1, 0x01, 0x55, 0x55]);
            }
        }
        bytes
    }

    /// (top_field_first, the fields it is shown for) of each picture, in the order they are shown.
    fn shown(file: &mut fs::File, length: u64) -> Vec<(bool, u64)> {
        let mut found = pictures(file, (0, length)).unwrap();
        found.sort_by_key(|picture| picture.shown);
        found
            .iter()
            .map(|picture| {
                let flags = picture.flags.unwrap().1;
                (
                    flags & TOP_FIELD_FIRST != 0,
                    2 + u64::from(flags & REPEAT_FIRST_FIELD != 0),
                )
            })
            .collect()
    }

    #[test]
    fn pictures_share_the_fields_of_their_clip() {
        let dir = disccraft_test_support::TempDir::new("film-pace").unwrap();
        let path = dir.path().join("film.m2v");
        let bytes = stream(10);
        // 30 pictures: the film's own 37.5 frames and up to a frame and a half around it; as many frames as pictures, and
        // three fields each.
        for frames in [36_u64, 37, 38, 39, 30, 45] {
            fs::write(&path, &bytes).unwrap();
            let mut file = fs::File::options()
                .read(true)
                .write(true)
                .open(&path)
                .unwrap();
            let length = bytes.len() as u64;
            assert!(
                pace(&mut file, (0, length), frames, Share::AsFilm).unwrap(),
                "{frames}"
            );
            let shown = shown(&mut file, length);
            assert_eq!(shown.len(), 30);
            // M6.1217: as film is shown, but for the last pictures, which make up for the fields the clip has more or less.
            let made_up = (frames * 2).abs_diff(75);
            let as_film = made_up <= MOST_MADE_UP;
            let mut field = 0_u64;
            for (index, (top, fields)) in shown.into_iter().enumerate() {
                assert_eq!(top, field.is_multiple_of(2), "{frames}: picture {index}");
                let late = field as f64 - index as f64 * 2.5;
                if !as_film {
                    // Evenly: never further from its time than half a field.
                    let time = index as f64 * frames as f64 * 2.0 / 30.0;
                    assert!((field as f64 - time).abs() <= 0.5, "{frames}: {index}");
                } else if (index as u64) + made_up * 2 <= 30 {
                    // At its time in the film, or half a field later.
                    assert!(
                        (0.0..=0.5).contains(&late),
                        "{frames}: {index} is {late} late"
                    );
                } else {
                    assert!(late.abs() <= made_up as f64 + 0.5, "{frames}: {index}");
                }
                field += fields;
            }
            assert_eq!(field, frames * 2);
            assert_eq!(fs::metadata(&path).unwrap().len(), length);
        }
        // No pulldown makes these of them.
        let mut file = fs::File::options()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        for frames in [0, 29, 46] {
            assert!(!pace(&mut file, (0, bytes.len() as u64), frames, Share::AsFilm).unwrap());
        }
    }

    /// M6.1217: the pictures of film made 23.976 a second are shown for three fields and two in turn, as the film is, and
    /// the last ones make up for the rest: 480 pictures of 20 s of video on a timeline of its 599 frames (1198 fields for
    /// 1200) are each at the time of the film up to the last four, which are shown for two fields. Shared evenly, picture
    /// 470 was shown in field 1173, two before its time.
    #[test]
    fn film_is_shown_at_its_times_up_to_its_last_pictures() {
        let shown = steadily(480, 1198).unwrap();
        let mut field = 0;
        let mut starts = Vec::new();
        for fields in &shown {
            starts.push(field);
            field += fields;
        }
        assert_eq!(field, 1198);
        assert_eq!(starts[470], 1175);
        assert_eq!(starts[471], 1178);
        assert!((0..476).all(|picture| starts[picture] == (picture as u64 * 5).div_ceil(2)));
        assert_eq!(&shown[476..], [2, 2, 2, 2]);
        assert_eq!(evenly(480, 1198).unwrap()[..470].iter().sum::<u64>(), 1173);
        // A clip of the film's own fields: as before, three and two in turn (the stream is the same byte for byte).
        assert_eq!(steadily(30, 75), evenly(30, 75));
        assert_eq!(steadily(30, 75).unwrap()[..4], [3, 2, 3, 2]);
        // A clip much shorter or longer than its film: evenly.
        assert_eq!(steadily(30, 60), evenly(30, 60));
        assert_eq!(steadily(4, 7), None);
    }

    /// M6.812: film used as it is keeps its pulldown, but for the field or two its clip has too many or too few, and
    /// starts on a frame's first field.
    #[test]
    fn film_as_it_is_keeps_its_pulldown() {
        let dir = disccraft_test_support::TempDir::new("film-pace-own").unwrap();
        let path = dir.path().join("film.m2v");
        // Nine pictures of 29.97 a second, then film; the first picture starts on a second field.
        let mut bytes = stream(6);
        let mut field = 1_u64;
        let places: Vec<usize> = bytes
            .windows(5)
            .enumerate()
            .filter(|(_, code)| *code == [0, 0, 1, 0xB5, 0x8F])
            .map(|(at, _)| at + 7)
            .collect();
        // (Shown in the order 1, 2, 0 of a group's pictures as they are coded.)
        for shown in 0..18 {
            let coded = shown / 3 * 3 + [1, 2, 0][shown % 3];
            let long = shown >= 9 && shown % 2 == 0;
            let top = field.is_multiple_of(2);
            bytes[places[coded]] = 0x41 | u8::from(top) << 7 | u8::from(long) << 1;
            field += 2 + u64::from(long);
        }
        let own: Vec<u64> = (0..18)
            .map(|at| 2 + u64::from(at >= 9 && at % 2 == 0))
            .collect();
        assert_eq!(own.iter().sum::<u64>(), 40);
        for (frames, changed) in [
            (20_u64, &[][..]),
            (21, &[(17, 3), (15, 3)]),
            (19, &[(16, 2), (14, 2)]),
        ] {
            fs::write(&path, &bytes).unwrap();
            let mut file = fs::File::options()
                .read(true)
                .write(true)
                .open(&path)
                .unwrap();
            let length = bytes.len() as u64;
            assert!(pace(&mut file, (0, length), frames, Share::AsTheyDo).unwrap());
            let mut expected = own.clone();
            for (at, fields) in changed {
                expected[*at] = *fields;
            }
            let mut field = 0_u64;
            for ((top, fields), expected) in shown(&mut file, length).into_iter().zip(expected) {
                assert_eq!(
                    (top, fields),
                    (field.is_multiple_of(2), expected),
                    "{frames}"
                );
                field += fields;
            }
            assert_eq!(field, frames * 2);
        }
        // A clip that is much longer on the timeline than its pictures stays as it is.
        assert_eq!(at_the_end(own.clone(), 60, MOST_FIELDS), own);
    }
}
