//! M6.1401: what a moving menu's pictures and sound are read from as they are multiplexed: their files in the cache, a piece
//! at a time, so that a menu as long as its music takes no more memory than a short one. The plays of a short loop that are
//! there several times in a row ([`super::run`]) are the same bytes read again.

use std::io::Read;
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use disccraft_psmux::es::{LpcmStream, open_wav};
use disccraft_psmux::mux::{FileBytes, MuxError, VideoBytes};

use crate::DvdError;

/// The bytes of a menu's pictures or sound, read as they are asked for.
pub type MenuBytes = Arc<dyn VideoBytes + Send + Sync>;

/// A menu's sound: 48 kHz 16-bit stereo LPCM, in whole frames of a 1/600 s.
#[derive(Clone, Debug)]
pub struct MenuSound {
    /// What it is; its samples are not in it.
    pub stream: LpcmStream,
    /// Its samples, as [`LpcmStream::data`] has them.
    pub samples: MenuBytes,
}

impl MenuSound {
    /// The sound in the WAV file `path`, gone on with silence to a whole frame, as [`disccraft_psmux::es::parse_wav`]
    /// has it.
    pub(super) fn open(path: &Path) -> Result<Self, DvdError> {
        let file = FileBytes::open(path).map_err(|err| crate::io_error(path, err))?;
        let (stream, samples) =
            open_wav(file, false).map_err(|err| DvdError::Invalid(err.to_string()))?;
        let whole = samples.len().next_multiple_of(stream.frame_bytes.max(1));
        let samples = resized(&(Arc::new(samples.rest()) as MenuBytes), whole);
        Ok(Self { stream, samples })
    }
}

/// `path`'s bytes. The file is opened when they are asked for.
pub(super) fn in_file(path: &Path) -> Result<MenuBytes, DvdError> {
    let file = FileBytes::open(path).map_err(|err| crate::io_error(path, err))?;
    Ok(Arc::new(file.rest()))
}

/// The bytes of the file `path`, which goes with them: one that could not be put in the cache.
pub(super) fn in_passing_file(path: PathBuf) -> Result<MenuBytes, DvdError> {
    let file = FileBytes::open(&path).map_err(|err| crate::io_error(&path, err))?;
    Ok(Arc::new(Passing {
        file: file.rest(),
        path,
    }))
}

/// A file that is removed when nothing reads it any more.
#[derive(Debug)]
struct Passing {
    file: FileBytes,
    path: PathBuf,
}

impl VideoBytes for Passing {
    fn len(&self) -> usize {
        self.file.len()
    }

    fn bytes(&self, range: Range<usize>) -> Result<Vec<u8>, MuxError> {
        self.file.bytes(range)
    }

    fn let_go(&self) {
        self.file.let_go();
    }
}

impl Drop for Passing {
    fn drop(&mut self) {
        self.file.let_go();
        let _ = std::fs::remove_file(&self.path);
    }
}

/// So many zeros.
#[derive(Debug)]
struct Zeros(usize);

impl VideoBytes for Zeros {
    fn len(&self) -> usize {
        self.0
    }

    fn bytes(&self, range: Range<usize>) -> Result<Vec<u8>, MuxError> {
        if range.end > self.0 {
            return Err(outside());
        }
        Ok(vec![0; range.len()])
    }
}

/// Parts of streams, one after another.
#[derive(Debug, Default)]
struct Joined {
    /// Where each starts, and what it is.
    parts: Vec<(usize, MenuBytes, Range<usize>)>,
    len: usize,
}

impl VideoBytes for Joined {
    fn len(&self) -> usize {
        self.len
    }

    fn bytes(&self, range: Range<usize>) -> Result<Vec<u8>, MuxError> {
        if range.start > range.end || range.end > self.len {
            return Err(outside());
        }
        let mut found = Vec::with_capacity(range.len());
        let first = self
            .parts
            .partition_point(|(at, _, part)| at.saturating_add(part.len()) <= range.start);
        for (at, bytes, part) in self.parts.iter().skip(first) {
            let start = range.start.max(*at);
            let end = range.end.min(at.saturating_add(part.len()));
            if start >= end {
                break;
            }
            let place = |here: usize| part.start.saturating_add(here - at);
            found.extend(bytes.bytes(place(start)..place(end))?);
        }
        if found.len() == range.len() {
            Ok(found)
        } else {
            Err(outside())
        }
    }

    fn let_go(&self) {
        for (_, bytes, _) in &self.parts {
            bytes.let_go();
        }
    }
}

/// The `parts` of streams one after another. A part ends where its stream does.
pub(super) fn joined(parts: impl IntoIterator<Item = (MenuBytes, Range<usize>)>) -> MenuBytes {
    let mut all = Joined::default();
    for (bytes, part) in parts {
        let part = part.start.min(bytes.len())..part.end.min(bytes.len());
        if part.is_empty() {
            continue;
        }
        let at = all.len;
        all.len = at.saturating_add(part.len());
        all.parts.push((at, bytes, part));
    }
    Arc::new(all)
}

/// The first `len` of `bytes`, and zeros where there are fewer.
pub(super) fn resized(bytes: &MenuBytes, len: usize) -> MenuBytes {
    match len.checked_sub(bytes.len()) {
        Some(0) => Arc::clone(bytes),
        Some(more) => joined([
            (Arc::clone(bytes), 0..bytes.len()),
            (Arc::new(Zeros(more)) as MenuBytes, 0..more),
        ]),
        None => joined([(Arc::clone(bytes), 0..len)]),
    }
}

/// `bytes` from their start on, for what reads a stream through.
pub(super) struct Through<'a> {
    bytes: &'a dyn VideoBytes,
    at: usize,
}

impl<'a> Through<'a> {
    pub(super) fn new(bytes: &'a dyn VideoBytes) -> Self {
        Self { bytes, at: 0 }
    }
}

impl Read for Through<'_> {
    fn read(&mut self, into: &mut [u8]) -> std::io::Result<usize> {
        let end = self.at.saturating_add(into.len()).min(self.bytes.len());
        let read = self
            .bytes
            .bytes(self.at..end)
            .map_err(|error| std::io::Error::other(error.to_string()))?;
        for (to, from) in into.iter_mut().zip(&read) {
            *to = *from;
        }
        self.at = end;
        Ok(read.len())
    }
}

fn outside() -> MuxError {
    MuxError::Invalid("menu data out of range".to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bytes(range: Range<u8>) -> MenuBytes {
        Arc::new(range.collect::<Vec<u8>>())
    }

    #[test]
    fn parts_one_after_another_are_read_as_one() -> Result<(), Box<dyn std::error::Error>> {
        let (first, second) = (bytes(0..10), bytes(100..105));
        let all = joined([
            (Arc::clone(&first), 0..10),
            (Arc::clone(&first), 4..4),
            (Arc::clone(&first), 7..10),
            (Arc::clone(&second), 1..99),
        ]);
        let whole = [0, 1, 2, 3, 4, 5, 6, 7, 8, 9, 7, 8, 9, 101, 102, 103, 104];
        assert_eq!(all.len(), whole.len());
        for start in 0..=whole.len() {
            for end in start..=whole.len() {
                assert_eq!(all.bytes(start..end)?, whole[start..end], "{start}..{end}");
            }
        }
        assert!(all.bytes(3..18).is_err());
        let mut read = Vec::new();
        let _ = Through::new(all.as_ref()).read_to_end(&mut read)?;
        assert_eq!(read, whole);
        // Shorter, longer, the same.
        for len in [0, 4, 17, 20] {
            let mut expected = whole.to_vec();
            expected.resize(len, 0);
            assert_eq!(resized(&all, len).bytes(0..len)?, expected);
        }
        Ok(())
    }

    #[test]
    fn a_passing_file_goes_with_its_last_reader() -> Result<(), Box<dyn std::error::Error>> {
        let dir = disccraft_test_support::TempDir::new("passing")?;
        let path = dir.path().join("play.part");
        std::fs::write(&path, [1, 2, 3])?;
        let bytes = in_passing_file(path.clone())?;
        let again = joined([(Arc::clone(&bytes), 0..3), (Arc::clone(&bytes), 0..3)]);
        assert_eq!(again.bytes(2..5)?, [3, 1, 2]);
        drop(bytes);
        assert!(path.is_file());
        drop(again);
        assert!(!path.exists());
        Ok(())
    }
}
