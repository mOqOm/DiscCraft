//! M6.1383: pictures that are a part of an H.264 title on their own, numbered apart from the IDR pictures beside them.
//!
//! Since M6.1383 a chapter one picture after the start of a group gets a group of its own ([`super::chapter_gops`]), and
//! so does one on a clip's last picture, or right after another chapter: the picture before such a chapter is encoded
//! alone, an IDR picture, as is a gap of one black picture. Two IDR pictures in a row tell themselves apart by their
//! `idr_pic_id` (ITU-T H.264 7.4.3), and two encodes both start at 0: the picture alone is given a number that neither
//! of the pictures beside it has, kept in the cache beside its encode.

use disccraft_transcode::h264_start::{idr_number, numbered};
use disccraft_transcode::hd::AccessUnit;

use super::chapter_gops::Part;
use super::hd::{HdReader, HdSource};
use super::{BdError, io_error};

/// The numbers a picture alone is given: none that encoders, which count from 0, give their first pictures, nor the one
/// M6.1165 gives a picture added to a recording (`hd::ALONE`, 0x8000).
const NUMBERS: [u16; 3] = [0x8001, 0x8002, 0x8003];

/// The parts of an H.264 title with each picture that is a part on its own (an IDR picture) numbered apart from the IDR
/// pictures beside it, where its own number is the same as one of theirs or cannot be read.
///
/// # Errors
///
/// When a part cannot be read, or the picture numbered anew cannot be written to the cache.
pub(crate) fn told_apart(parts: Vec<Part>) -> Result<Vec<Part>, BdError> {
    let mut out: Vec<Part> = Vec::with_capacity(parts.len());
    let mut next = parts.iter().skip(1).map(Some).chain([None]);
    for part in &parts {
        let after = next.next().flatten();
        let (HdSource::Encoded(es), [unit]) = (&part.0, part.1.as_slice()) else {
            out.push(part.clone());
            continue;
        };
        if !unit.keyframe {
            out.push(part.clone());
            continue;
        }
        let beside = [
            out.last()
                .and_then(|before| number_at(before, before.1.len().checked_sub(1))),
            after.and_then(|after| number_at(after, Some(0))),
        ];
        let bytes = HdReader::of(vec![(0, 0, part.0.clone())], &part.1)
            .read_coded(0)
            .map_err(|error| io_error(es, error))?;
        let own = idr_number(&bytes);
        if own.is_some_and(|own| !beside.contains(&Some(own))) {
            out.push(part.clone());
            continue;
        }
        let Some(id) = NUMBERS
            .into_iter()
            .find(|id| !beside.contains(&Some(u32::from(*id))))
        else {
            out.push(part.clone());
            continue;
        };
        out.push(numbered_part(es, (unit, &bytes), id)?.unwrap_or_else(|| part.clone()));
    }
    Ok(out)
}

/// The number of the IDR picture `unit` of `part` (by its place among the part's units). `None` when it is no IDR picture,
/// or cannot be read.
fn number_at((source, units): &Part, unit: Option<usize>) -> Option<u32> {
    let unit = unit?;
    if !units.get(unit)?.keyframe {
        return None;
    }
    let bytes = HdReader::of(vec![(0, 0, source.clone())], units)
        .read_coded(unit)
        .ok()?;
    idr_number(&bytes)
}

/// The picture `unit` of the encode `es` (its bytes `bytes`) numbered `id`, in a file of its own beside `es`: made when it
/// is not there yet. `None` when it cannot be numbered.
fn numbered_part(
    es: &std::path::Path,
    (unit, bytes): (&AccessUnit, &[u8]),
    id: u16,
) -> Result<Option<Part>, BdError> {
    let Some(changed) = numbered(bytes, id) else {
        return Ok(None);
    };
    let len = u32::try_from(changed.len()).map_err(|_| super::invalid("HD unit too large"))?;
    let path = es.with_extension(format!("{id:04x}.h264"));
    let made = std::fs::metadata(&path).is_ok_and(|found| found.len() == u64::from(len));
    if !made {
        let part = disccraft_project::part_of(&path);
        std::fs::write(&part, &changed).map_err(|error| io_error(&part, error))?;
        disccraft_project::finish_file(&part, &path).map_err(|error| io_error(&path, error))?;
    }
    Ok(Some((
        HdSource::Encoded(path),
        vec![AccessUnit {
            offset: 0,
            len,
            ..unit.clone()
        }],
    )))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::{NUMBERS, told_apart};
    use crate::chapter_gops::Part;
    use crate::hd::HdSource;
    use disccraft_transcode::hd::{HdCodec, HdOptions, encode_h264_black, read_h264_index};

    /// A black stream of `frames` pictures in `dir`, as a part of a title has it.
    fn black(dir: &std::path::Path, name: &str, frames: u64) -> Part {
        let options = HdOptions {
            width: 320,
            height: 180,
            fps_num: 24_000,
            fps_den: 1001,
            target_kbps: 2_000,
            max_kbps: 4_000,
            codec: HdCodec::H264,
            quality: 5,
            rendering: disccraft_transcode::Rendering::default(),
            mode: disccraft_transcode::RateMode::Cbr,
            interlaced: false,
            wide: true,
            preset: Default::default(),
        };
        let (es, index) = (
            dir.join(format!("{name}.h264")),
            dir.join(format!("{name}.idx")),
        );
        let _ = encode_h264_black(frames, &es, &index, &options).unwrap();
        (HdSource::Encoded(es), read_h264_index(&index).unwrap())
    }

    /// The number of each part's first picture.
    fn numbers(parts: &[Part]) -> Vec<Option<u32>> {
        parts
            .iter()
            .map(|part| super::number_at(part, Some(0)))
            .collect()
    }

    fn file(part: &Part) -> String {
        match &part.0 {
            HdSource::Encoded(es) => es.file_name().unwrap().to_string_lossy().into_owned(),
            _ => String::new(),
        }
    }

    /// Pictures alone between encodes, whose first pictures are numbered 0 as theirs are: each is numbered apart from the
    /// ones beside it, in a file of its own (the encode stays as it is), the same a second time; one that is apart already
    /// stays as it is.
    #[test]
    fn pictures_alone_are_numbered_apart_from_those_beside_them() {
        let dir = disccraft_test_support::TempDir::new("alone-numbers").unwrap();
        let long = black(dir.path(), "long", 30);
        let one = black(dir.path(), "one", 1);
        assert_eq!(numbers(&[long.clone(), one.clone()]), [Some(0), Some(0)]);
        // (The long one ends with a picture that is no IDR picture.)
        assert_eq!(super::number_at(&long, Some(29)), None);
        let [a, b, c] = NUMBERS.map(|id| Some(u32::from(id)));
        let parts = vec![
            long.clone(),
            one.clone(),
            one.clone(),
            one.clone(),
            long.clone(),
        ];
        let made = told_apart(parts.clone()).unwrap();
        assert_eq!(numbers(&made), [Some(0), a, b, a, Some(0)]);
        let files: Vec<String> = made.iter().map(file).collect();
        assert_eq!(
            files,
            [
                "long.h264",
                "one.8001.h264",
                "one.8002.h264",
                "one.8001.h264",
                "long.h264"
            ]
        );
        assert_eq!(numbers(std::slice::from_ref(&one)), [Some(0)]);
        assert_eq!(numbers(&told_apart(parts).unwrap()), numbers(&made));
        // Between the pictures numbered b and a: c.
        let (with_a, with_b) = (made[1].clone(), made[2].clone());
        let three = told_apart(vec![with_b, with_a.clone(), with_a.clone()]).unwrap();
        assert_eq!(numbers(&three), [b, c, a]);
        // Apart from both already.
        let kept = told_apart(vec![long.clone(), with_a, long]).unwrap();
        assert_eq!(file(&kept[1]), "one.8001.h264");
        assert_eq!(numbers(&kept), [Some(0), a, Some(0)]);
    }
}
