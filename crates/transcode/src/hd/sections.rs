//! M6.1300: an H.264 or HEVC slideshow encoded section by section. The encoder starts again on each slide (M6.875), so
//! what it makes of a slide's frames does not depend on the slides around it: each section (from a slide's first frame to
//! the next one the encoder starts on) is kept on its own in the build's cache, and a show that changed in one slide
//! encodes that slide's section again and joins it to the others. The player's buffer is checked over the joined stream,
//! as over one encoded whole ([`super::in_time`]), so the stream is the same to the byte.

use std::path::Path;

use super::{AccessUnit, HdOptions, frame_time_to_90k};
use crate::TranscodeError;

/// The first bytes of a section's file.
const MAGIC: &[u8; 8] = b"DCSECT01";
/// The bytes of an access unit in a section's file: its length, its two times and whether it is a key frame.
const UNIT_BYTES: usize = 4 + 8 + 8 + 1;
/// The largest section's file read (its pictures are held in memory, as a whole show's are when it is encoded).
const MOST_BYTES: u64 = 8 << 30;

/// An access unit of a section, its times in frames from the section's first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct SectionUnit {
    pub(crate) len: u32,
    pub(crate) pts: i64,
    pub(crate) dts: i64,
    pub(crate) keyframe: bool,
}

/// A section of a stream encoded on its own: its access units one after another, and what they are.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct Section {
    pub(crate) data: Vec<u8>,
    pub(crate) units: Vec<SectionUnit>,
}

impl Section {
    /// The section of `frames` frames kept at `path`, when it is there and whole. M6.1363: a damaged one of other pictures,
    /// or whose first is no key frame, is none: it is encoded again.
    pub(crate) fn read(path: &Path, frames: u64) -> Option<Self> {
        if std::fs::metadata(path).ok()?.len() > MOST_BYTES {
            return None;
        }
        let read = Self::from_bytes(&std::fs::read(path).ok()?)?;
        let pictures = u64::try_from(read.units.len()).ok()?;
        (pictures == frames && read.units.first()?.keyframe).then_some(read)
    }

    fn from_bytes(bytes: &[u8]) -> Option<Self> {
        let rest = bytes.strip_prefix(MAGIC)?;
        let (count, rest) = rest.split_first_chunk::<4>()?;
        let count = usize::try_from(u32::from_le_bytes(*count)).ok()?;
        let table = rest.get(..count.checked_mul(UNIT_BYTES)?)?;
        let data = rest.get(table.len()..)?;
        let mut units = Vec::with_capacity(count);
        let mut total = 0_u64;
        for unit in table.as_chunks::<UNIT_BYTES>().0 {
            let (len, unit) = unit.split_first_chunk::<4>()?;
            let (pts, unit) = unit.split_first_chunk::<8>()?;
            let (dts, unit) = unit.split_first_chunk::<8>()?;
            let len = u32::from_le_bytes(*len);
            total = total.checked_add(u64::from(len))?;
            units.push(SectionUnit {
                len,
                pts: i64::from_le_bytes(*pts),
                dts: i64::from_le_bytes(*dts),
                keyframe: unit.first().copied()? != 0,
            });
        }
        (total == u64::try_from(data.len()).ok()?).then(|| Self {
            data: data.to_vec(),
            units,
        })
    }

    fn to_bytes(&self) -> Option<Vec<u8>> {
        let count = u32::try_from(self.units.len()).ok()?;
        let mut bytes =
            Vec::with_capacity(MAGIC.len() + 4 + self.units.len() * UNIT_BYTES + self.data.len());
        bytes.extend_from_slice(MAGIC);
        bytes.extend_from_slice(&count.to_le_bytes());
        for unit in &self.units {
            bytes.extend_from_slice(&unit.len.to_le_bytes());
            bytes.extend_from_slice(&unit.pts.to_le_bytes());
            bytes.extend_from_slice(&unit.dts.to_le_bytes());
            bytes.push(u8::from(unit.keyframe));
        }
        bytes.extend_from_slice(&self.data);
        Some(bytes)
    }

    /// Keeps it at `path`: written beside it first, then put in its place. One that cannot be kept is made again the next
    /// time.
    pub(crate) fn keep(&self, path: &Path) {
        let Some(bytes) = self.to_bytes() else {
            return;
        };
        let part = disccraft_project::part_of(path);
        if std::fs::write(&part, bytes).is_err()
            || disccraft_project::finish_file(&part, path).is_err()
        {
            let _ = std::fs::remove_file(&part);
        }
    }
}

/// The stream of `sections`, each with the frame of the show it starts on, one after another, and its access units (times
/// in 90 kHz from the show's first frame): what one encoder started again on each section's first frame makes.
///
/// # Errors
///
/// When the stream is too large or a time is out of range.
pub(crate) fn join(
    sections: Vec<(u64, Section)>,
    options: &HdOptions,
) -> Result<(Vec<u8>, Vec<AccessUnit>), TranscodeError> {
    let size = sections
        .iter()
        .map(|(_, section)| section.data.len())
        .fold(0_usize, usize::saturating_add);
    let mut data = Vec::with_capacity(size);
    let mut units = Vec::new();
    for (first, section) in sections {
        let first = i64::try_from(first)
            .map_err(|_| TranscodeError::Unsupported("stream too long".to_string()))?;
        let mut offset = u64::try_from(data.len())
            .map_err(|_| TranscodeError::Unsupported("stream too large".to_string()))?;
        for unit in &section.units {
            units.push(AccessUnit {
                offset,
                len: unit.len,
                pts: frame_time_to_90k(unit.pts.saturating_add(first), options)?,
                dts: frame_time_to_90k(unit.dts.saturating_add(first), options)?,
                keyframe: unit.keyframe,
            });
            offset = offset.saturating_add(u64::from(unit.len));
        }
        data.extend_from_slice(&section.data);
    }
    Ok((data, units))
}

#[cfg(test)]
mod tests {
    use super::{Section, SectionUnit};

    /// A section is read back as it was kept; a damaged one is not read.
    #[test]
    fn a_section_is_kept_whole() -> std::io::Result<()> {
        let section = Section {
            data: vec![1, 2, 3, 4, 5],
            units: vec![
                SectionUnit {
                    len: 2,
                    pts: 1,
                    dts: -1,
                    keyframe: true,
                },
                SectionUnit {
                    len: 3,
                    pts: 0,
                    dts: 0,
                    keyframe: false,
                },
            ],
        };
        let bytes = section.to_bytes().unwrap_or_default();
        // M6.1363: only for as many frames as it has, the first a key frame (a damaged one was joined to the others).
        let dir = disccraft_test_support::TempDir::new("section")?;
        let path = dir.path().join("section");
        section.keep(&path);
        assert_eq!(Section::read(&path, 2), Some(section.clone()));
        assert_eq!(Section::read(&path, 3), None);
        let mut keyless = section.clone();
        if let Some(unit) = keyless.units.first_mut() {
            unit.keyframe = false;
        }
        keyless.keep(&path);
        assert_eq!(Section::read(&path, 2), None);
        std::fs::write(&path, b"DCSECT01\0\0\0\0")?;
        assert_eq!(Section::read(&path, 0), None);
        assert_eq!(Section::from_bytes(&bytes), Some(section));
        for cut in [0, 8, 12, 20, bytes.len() - 1] {
            assert_eq!(
                Section::from_bytes(bytes.get(..cut).unwrap_or_default()),
                None
            );
        }
        let mut longer = bytes.clone();
        longer.push(9);
        assert_eq!(Section::from_bytes(&longer), None);
        // A count past the table.
        let mut counted = bytes;
        if let Some(count) = counted.get_mut(8) {
            *count = 200;
        }
        assert_eq!(Section::from_bytes(&counted), None);
        Ok(())
    }
}
