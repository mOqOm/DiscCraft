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
//!
//! M6.1405: and so is that of film with interlaced video in it (a TV series' DVD, a recording), whose interlaced pictures
//! have their fields in the order they were taken, which cannot change. Such a clip was left as it was: cut where a GOP
//! starts on a frame's second field, it was a field shorter or longer than the timeline has it, so every clip after it was
//! a field early or late, and where it met another clip the same field came twice (the second one in the place of the
//! first: a frame's lines a line too high or too low for a field). Now the clips are paced together, each from the field it
//! starts on: its film pictures before an interlaced one have it start on its own first field, those after the last one
//! end the clip where the timeline does, and the next clip's first field follows its last one (a film clip after it may
//! start on a frame's second field too). Where both are interlaced pictures that do not follow each other, that stays.

use std::fs;
use std::io::{BufReader, Read, Result, Seek, SeekFrom, Write};

/// The bits of a picture coding extension's fourth byte (ISO/IEC 13818-2, 6.2.3.1).
const TOP_FIELD_FIRST: u8 = 0x80;
const REPEAT_FIRST_FIELD: u8 = 0x02;

/// What a picture is, as it is shown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// A frame whose fields are of one moment (a progressive frame): it may be shown for two or three of them, either
    /// first. Where the byte with its flags is in the file, and the byte.
    Film(u64, u8),
    /// M6.1405: a frame whose fields are not (an interlaced one): two of them, the top one first or not.
    Interlaced(bool),
    /// A field picture, or one whose picture coding extension was not found: so many fields, as they are.
    Other(u64),
}

impl Kind {
    /// The fields it is shown for now.
    fn fields(self) -> u64 {
        match self {
            Self::Film(_, byte) => 2 + u64::from(byte & REPEAT_FIRST_FIELD != 0),
            Self::Interlaced(_) => 2,
            Self::Other(fields) => fields,
        }
    }

    /// Whether its top field is first, and whether that cannot change; `None` when that is not known.
    fn first(self) -> Option<(bool, bool)> {
        match self {
            Self::Film(_, byte) => Some((byte & TOP_FIELD_FIRST != 0, false)),
            Self::Interlaced(top) => Some((top, true)),
            Self::Other(_) => None,
        }
    }
}

/// A picture of the stream, in the order it is coded.
struct Picture {
    /// The GOP it is in, and its place there as it is shown: the order the pictures are shown in.
    shown: (u32, u16),
    kind: Kind,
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

/// M6.1405: a stretch of a title's joined video: its bytes, and the frames its film is shown for on the timeline with how
/// its pictures share them; `None` for one that is not film (converted video, black), which stays as it is.
pub(crate) struct Stretch {
    pub(crate) bytes: (u64, u64),
    pub(crate) film: Option<(u64, Share)>,
}

/// The most fields a clip is made longer or shorter by at its end: what its first and last pictures leave of a frame.
const MOST_FIELDS: u64 = 2;
/// M6.1217: the most fields the last pictures of film made 23.976 pictures a second make up for: what rounding its pictures
/// and the clip's frames leaves (a picture is two fields and a half); with more, the pictures share the clip's evenly.
const MOST_MADE_UP: u64 = 4;
/// M6.1405: the bytes of a stretch that is not film read for its first picture: a GOP's.
const FIRST_BYTES: u64 = 4 << 20;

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

/// M6.1405: of `wanted` fields and those next to it, the one nearest to `wanted` that is `odd` or not (any when `None`),
/// and nearer to `own` of two as near.
fn of_parity(wanted: u64, own: u64, odd: Option<bool>) -> u64 {
    match odd {
        Some(odd) if (wanted % 2 == 1) != odd => {
            let (less, more) = (wanted.saturating_sub(1), wanted.saturating_add(1));
            if wanted > 0 && less.abs_diff(own) < more.abs_diff(own) {
                less
            } else {
                more
            }
        }
        _ => wanted,
    }
}

/// Has the film of the `stretches` of the joined video `file` shown for as long as the timeline has each ([`plan`]), one
/// after the other: each from the field the one before it ends on, and ending where the next one's first field follows.
/// For each, whether its film was paced: `false` for one that is not film, or whose pictures cannot be (a film picture
/// is shown for two or three fields).
pub(crate) fn pace_all(file: &mut fs::File, stretches: &[Stretch]) -> Result<Vec<bool>> {
    // (Without film there is nothing to read.)
    if stretches.iter().all(|stretch| stretch.film.is_none()) {
        return Ok(vec![false; stretches.len()]);
    }
    let mut found = Vec::with_capacity(stretches.len());
    for stretch in stretches {
        let pictures = match stretch.film {
            Some(_) => pictures(file, stretch.bytes)?,
            None => {
                let (from, to) = stretch.bytes;
                pictures(file, (from, to.min(from.saturating_add(FIRST_BYTES))))?
            }
        };
        found.push(in_shown_order(pictures));
    }
    // The first field of each that cannot change: of one that is not film, or whose first picture is interlaced.
    let firsts: Vec<Option<bool>> = stretches
        .iter()
        .zip(&found)
        .map(|(stretch, kinds)| {
            let (top, fixed) = kinds.first()?.first()?;
            (fixed
                || stretch.film.is_none()
                || kinds.iter().any(|kind| matches!(kind, Kind::Other(_))))
            .then_some(top)
        })
        .collect();
    // Whether the next field is a bottom one (a frame's second, as a title starts with a top one unless its first picture
    // says otherwise), and how many fields the video so far is longer than the timeline has it.
    let mut odd = firsts.first().copied().flatten().is_some_and(|top| !top);
    let mut late = 0_i64;
    let mut paced = Vec::with_capacity(stretches.len());
    for (index, (stretch, kinds)) in stretches.iter().zip(&found).enumerate() {
        let own_first = kinds
            .first()
            .and_then(|kind| kind.first())
            .map(|(top, _)| !top);
        let Some((frames, share)) = stretch.film else {
            // (Two fields a picture, as many as the timeline has, from its own first one.)
            odd = own_first.unwrap_or(odd);
            paced.push(false);
            continue;
        };
        let timeline = i64::try_from(frames.saturating_mul(2)).unwrap_or(i64::MAX);
        let wanted = u64::try_from(timeline.saturating_sub(late)).unwrap_or(0);
        // Whether it is to end before a bottom field: when the next one starts with one that cannot change.
        let ends_odd = firsts
            .get(index.saturating_add(1))
            .copied()
            .flatten()
            .map(|top| !top);
        let (starts_odd, fields) = match plan(kinds, (odd, wanted, ends_odd), share) {
            Some((starts_odd, shown)) => {
                write(file, kinds, &shown, starts_odd)?;
                paced.push(true);
                (starts_odd, shown.iter().sum::<u64>())
            }
            None => {
                paced.push(false);
                let natural = kinds.iter().map(|kind| kind.fields()).sum::<u64>();
                (own_first.unwrap_or(odd), natural)
            }
        };
        late = late
            .saturating_add(i64::try_from(fields).unwrap_or(i64::MAX))
            .saturating_sub(timeline);
        odd = starts_odd != (fields % 2 == 1);
    }
    Ok(paced)
}

/// Whether the pictures `kinds` (in the order they are shown) start on a frame's second field, and the fields each is shown
/// for: from a bottom field when `odd` (or as the first one is, when it is interlaced), in a clip of `wanted` fields that
/// ends before a bottom field as `ends_odd` says: film pictures as `share` says ([`steadily`], or [`at_the_end`] of those
/// after the last interlaced picture), and before an interlaced picture one of them a field longer or shorter, when it
/// would not start on its own first field. `None` when its pictures cannot be: one that is neither film nor an interlaced
/// frame, too few or too many of them.
fn plan(
    kinds: &[Kind],
    (odd, wanted, ends_odd): (bool, u64, Option<bool>),
    share: Share,
) -> Option<(bool, Vec<u64>)> {
    if kinds.is_empty() || kinds.iter().any(|kind| matches!(kind, Kind::Other(_))) {
        return None;
    }
    let own: Vec<u64> = kinds.iter().map(|kind| kind.fields()).collect();
    let natural: u64 = own.iter().sum();
    // (An interlaced picture starts on its own first field, whatever the field before it.)
    let odd = match kinds.first() {
        Some(Kind::Interlaced(top)) => !top,
        _ => odd,
    };
    // Whether its length is odd: from a bottom field it ends before a top one then.
    let length_odd = ends_odd.map(|ends_odd| ends_odd != odd);
    let all_film = kinds.iter().all(|kind| matches!(kind, Kind::Film(..)));
    if all_film {
        let count = u64::try_from(kinds.len()).ok()?;
        return match share {
            Share::AsFilm => {
                let fields = of_parity(wanted, count.saturating_mul(5) / 2, length_odd);
                steadily(count, fields).map(|shown| (odd, shown))
            }
            Share::AsTheyDo => {
                let fields = of_parity(wanted, natural, length_odd);
                // (Out of reach, as they are, but for a field where the next one needs it.)
                let shown = at_the_end(own, fields, MOST_FIELDS);
                let fields = of_parity(shown.iter().sum(), natural, length_odd);
                Some((odd, at_the_end(shown, fields, 1)))
            }
        };
    }
    let mut shown = own;
    // The film pictures since the last interlaced one, and where they start.
    let (mut run, mut at) = (0_usize, u64::from(odd));
    for (index, kind) in kinds.iter().enumerate() {
        let Kind::Interlaced(top) = kind else {
            continue;
        };
        let pictures = shown.get_mut(run..index)?;
        let before: u64 = pictures.iter().sum();
        // (An even field is a top one.)
        if (at.saturating_add(before) % 2 == 0) != *top && !pictures.is_empty() {
            let total: u64 = shown.iter().sum();
            let longer = total < wanted;
            let pictures = shown.get_mut(run..index)?;
            let (from, to) = match (longer, pictures.contains(&2), pictures.contains(&3)) {
                (true, true, _) | (false, true, false) => (2, 3),
                _ => (3, 2),
            };
            if let Some(picture) = pictures.iter_mut().rev().find(|fields| **fields == from) {
                *picture = to;
            }
        }
        let pictures = shown.get(run..index)?;
        at = at
            .saturating_add(pictures.iter().sum::<u64>())
            .saturating_add(2);
        run = index.saturating_add(1);
    }
    // Those after the last one end the clip where the timeline does.
    let before: u64 = shown.get(..run)?.iter().sum();
    let pictures = shown.get_mut(run..)?;
    if !pictures.is_empty() {
        let theirs: u64 = pictures.iter().sum();
        let length = of_parity(wanted, before.saturating_add(theirs), length_odd);
        let fitted = at_the_end(
            pictures.to_vec(),
            length.saturating_sub(before),
            MOST_FIELDS,
        );
        let all = before.saturating_add(fitted.iter().sum::<u64>());
        let length = of_parity(all, natural, length_odd);
        let fitted = at_the_end(fitted, length.saturating_sub(before), 1);
        for (picture, fields) in pictures.iter_mut().zip(fitted) {
            *picture = fields;
        }
    }
    Some((odd, shown))
}

/// Writes the flags of the film pictures among `kinds` that are shown for the fields `shown` say, from a frame's second
/// field on when `odd`.
fn write(file: &mut fs::File, kinds: &[Kind], shown: &[u64], odd: bool) -> Result<()> {
    let mut field = u64::from(odd);
    let mut changes = Vec::new();
    for (kind, fields) in kinds.iter().zip(shown) {
        if let Kind::Film(at, old) = *kind {
            let mut new = old & !(TOP_FIELD_FIRST | REPEAT_FIRST_FIELD);
            if field.is_multiple_of(2) {
                new |= TOP_FIELD_FIRST;
            }
            if *fields > 2 {
                new |= REPEAT_FIRST_FIELD;
            }
            if new != old {
                changes.push((at, new));
            }
        }
        field = field.saturating_add(*fields);
    }
    for (at, byte) in changes {
        let _ = file.seek(SeekFrom::Start(at))?;
        file.write_all(&[byte])?;
    }
    Ok(())
}

/// What `pictures` are, in the order they are shown.
fn in_shown_order(mut pictures: Vec<Picture>) -> Vec<Kind> {
    pictures.sort_by_key(|picture| picture.shown);
    pictures.into_iter().map(|picture| picture.kind).collect()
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
                        kind: Kind::Other(2),
                    });
                }
                // The picture coding extension: its picture's structure, its flags, and whether it is a progressive frame.
                Some(0xB5) if byte(4).is_some_and(|first| first >> 4 == 8) => {
                    let place = base
                        .saturating_add(u64::try_from(found).unwrap_or(u64::MAX))
                        .saturating_add(7);
                    let structure = byte(6).map(|byte| byte & 0x03);
                    let progressive = byte(8).map(|byte| byte & 0x80 != 0);
                    let kind = match (structure, byte(7), progressive) {
                        (Some(3), Some(flags), Some(true)) => Kind::Film(place, flags),
                        (Some(3), Some(flags), Some(false)) if flags & REPEAT_FIRST_FIELD == 0 => {
                            Kind::Interlaced(flags & TOP_FIELD_FIRST != 0)
                        }
                        (Some(1 | 2), ..) => Kind::Other(1),
                        _ => Kind::Other(2),
                    };
                    if let Some(picture) = pictures.last_mut() {
                        picture.kind = kind;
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

    /// [`pace_all`] of the one stretch `range` of `file`.
    fn pace(file: &mut fs::File, range: (u64, u64), frames: u64, share: Share) -> Result<bool> {
        let stretch = Stretch {
            bytes: range,
            film: Some((frames, share)),
        };
        Ok(pace_all(file, &[stretch])?[0])
    }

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
        let found = in_shown_order(pictures(file, (0, length)).unwrap());
        found
            .iter()
            .map(|kind| {
                let Kind::Film(_, flags) = kind else {
                    panic!("{kind:?}");
                };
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

    /// M6.1405: of film with interlaced pictures in it, a film picture before an interlaced one is a field longer or
    /// shorter (towards the clip's length) when that one would not start on its own first field, the film pictures after
    /// the last one end the clip where the timeline does, and one that starts with an interlaced picture starts on its
    /// own first field.
    #[test]
    fn interlaced_pictures_start_on_their_own_fields() {
        let film = |fields: u64| Kind::Film(0, if fields == 3 { REPEAT_FIRST_FIELD } else { 0 });
        // Five film pictures (13 fields), then four interlaced ones whose bottom field is first.
        let mut kinds: Vec<Kind> = [3, 2, 3, 2, 3].map(film).to_vec();
        kinds.extend([Kind::Interlaced(false); 4]);
        let shown = |kinds: &[Kind], odd, wanted, ends| {
            plan(kinds, (odd, wanted, ends), Share::AsTheyDo).unwrap()
        };
        // On a top field: they follow each other as they are (21 fields, one fewer than the 11 frames).
        assert_eq!(
            shown(&kinds, false, 22, None),
            (false, vec![3, 2, 3, 2, 3, 2, 2, 2, 2])
        );
        // On a bottom one: a film picture a field longer, towards the clip's length; or shorter, when it is long.
        assert_eq!(
            shown(&kinds, true, 22, None),
            (true, vec![3, 2, 3, 3, 3, 2, 2, 2, 2])
        );
        assert_eq!(
            shown(&kinds, true, 20, None),
            (true, vec![3, 2, 3, 2, 2, 2, 2, 2, 2])
        );
        // Film after them ends the clip where the timeline does, and before the field the next clip starts on.
        kinds.extend([2, 3, 2].map(film));
        assert_eq!(shown(&kinds, false, 28, None).1[9..], [2, 3, 2]);
        assert_eq!(shown(&kinds, false, 29, None).1[9..], [2, 3, 3]);
        assert_eq!(shown(&kinds, false, 28, Some(true)).1[9..], [2, 3, 3]);
        assert_eq!(shown(&kinds, false, 28, Some(false)).1[9..], [2, 3, 2]);
        // (Out of reach, as they are, but for the field the next one needs.)
        assert_eq!(shown(&kinds, false, 40, None).1[9..], [2, 3, 2]);
        assert_eq!(shown(&kinds, false, 40, Some(true)).1[9..], [2, 3, 3]);
        // One that starts with an interlaced picture starts on its first field, whatever the field before it.
        let interlaced = [Kind::Interlaced(false), Kind::Interlaced(false), film(2)];
        let first = plan(&interlaced, (false, 6, None), Share::AsTheyDo).unwrap();
        assert_eq!(first, (true, vec![2, 2, 2]));
        // A field picture is not paced.
        assert_eq!(
            plan(
                &[film(2), Kind::Other(1)],
                (false, 4, None),
                Share::AsTheyDo
            ),
            None
        );
    }

    /// (top_field_first, the fields it is shown for) of each picture of the bytes `range` of `file`, in the order they are
    /// shown: a film picture's or an interlaced one's.
    fn fields_of(file: &mut fs::File, range: (u64, u64)) -> Vec<(bool, u64)> {
        let found = in_shown_order(pictures(file, range).unwrap());
        found
            .iter()
            .map(|kind| match *kind {
                Kind::Film(_, flags) => (
                    flags & TOP_FIELD_FIRST != 0,
                    2 + u64::from(flags & REPEAT_FIRST_FIELD != 0),
                ),
                Kind::Interlaced(top) => (top, 2),
                Kind::Other(_) => panic!("{kind:?}"),
            })
            .collect()
    }

    /// M6.1405: film next to video that is not (converted video, here interlaced with its bottom field first) ends before
    /// that video's first field and starts on the field after its last one, a field longer to make up for the field it was
    /// shorter before it. Both started on a top field and were as long as the timeline has them: the same field came twice
    /// at both joints.
    #[test]
    fn film_meets_other_video_on_its_fields() {
        // A GOP of three pictures coded in the order 2, 0, 1, each with the flags `flags` and the progressive_frame
        // `progressive` of its picture coding extension.
        let gop = |flags: u8, progressive: u8| {
            let mut bytes = vec![0, 0, 1, 0xB8, 0, 8, 0, 0x40];
            for reference in [2_u16, 0, 1] {
                let [high, low] = (reference << 6).to_be_bytes();
                bytes.extend_from_slice(&[0, 0, 1, 0x00, high, low, 0, 0]);
                bytes.extend_from_slice(&[0, 0, 1, 0xB5, 0x8F, 0xFF, 0xF3, flags, progressive]);
                bytes.extend_from_slice(&[0, 0, 1, 0x01, 0x55, 0x55]);
            }
            bytes
        };
        let mut bytes = vec![0, 0, 1, 0xB3, 0x2D, 0x01, 0xE0, 0x24];
        let mut ends = vec![0_u64];
        // Film, interlaced video, film: each picture two fields, the bottom one first.
        for progressive in [0x80, 0x00, 0x80] {
            bytes.extend(gop(0x41, progressive));
            ends.push(bytes.len() as u64);
        }
        let dir = disccraft_test_support::TempDir::new("film-pace").unwrap();
        let path = dir.path().join("joined.m2v");
        fs::write(&path, &bytes).unwrap();
        let mut file = fs::File::options()
            .read(true)
            .write(true)
            .open(&path)
            .unwrap();
        let stretch = |index: usize, film| Stretch {
            bytes: (ends[index], ends[index + 1]),
            film,
        };
        let stretches = [
            stretch(0, Some((4, Share::AsTheyDo))),
            stretch(1, None),
            stretch(2, Some((3, Share::AsTheyDo))),
        ];
        assert_eq!(
            pace_all(&mut file, &stretches).unwrap(),
            [true, false, true]
        );
        let stretch = |index: usize| (ends[index], ends[index + 1]);
        // Seven fields for eight from a top field: the video starts on a bottom one, as its first picture says.
        assert_eq!(
            fields_of(&mut file, stretch(0)),
            [(true, 2), (true, 2), (true, 3)]
        );
        assert_eq!(fields_of(&mut file, stretch(1)), [(false, 2); 3]);
        // From the bottom field its last picture leaves, seven fields for six.
        assert_eq!(
            fields_of(&mut file, stretch(2)),
            [(false, 2), (false, 2), (false, 3)]
        );
    }
}
