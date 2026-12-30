//! One play of an HD Blu-ray disc's motion menu kept in the build's cache (M6.387), so File ▸ Render ▸ Motion Menu
//! makes it before the build, the build takes it as it is, and the project preview plays it.
//!
//! Three files share a name made of everything the play is made of: the pictures as a transport stream of the video
//! alone (`.m2ts`, which the preview's media reader opens: it does not open a bare H.264 stream), the access units'
//! index (`.idx`, as an HD transcode's) and a marker written last (`.ok`). The build reads the pictures back from
//! the transport stream, a picture at a time (M6.1401): one access unit per PES packet, as the multiplexer writes them.

use std::fs::File;
use std::io::{BufReader, BufWriter, Write};
use std::ops::Range;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use disccraft_m2tsmux::{
    EsInput, EsUnit, MuxConfig, PesPlace, StreamKind, UnitData, mux_m2ts_stoppable, pes_payloads,
    pes_places,
};
use disccraft_psmux::mux::{FileBytes, MuxError, VideoBytes};
use disccraft_transcode::hd::{AccessUnit, HdCodec, read_h264_index, write_h264_index};

use super::sources::MenuBytes;

/// The video's PID in the preview's transport stream.
const VIDEO_PID: u16 = 0x1011;
/// Where the stream's times start (90 kHz): the first decoding time stamp of a stream with B pictures is before its
/// first picture's.
const START_90K: i64 = 27_000;

/// Where one play is kept.
pub(super) struct HdMotionCache {
    /// The pictures, as a transport stream of the video alone.
    pub(super) stream: PathBuf,
    /// The access units' index (offsets into the elementary stream the transport stream carries).
    index: PathBuf,
    /// Written last: the play is whole.
    marker: PathBuf,
}

impl HdMotionCache {
    /// The files of the play named `key` in `cache_dir`.
    pub(super) fn new(cache_dir: &Path, key: &str) -> Self {
        Self {
            stream: crate::cache::file(cache_dir, &format!("{key}.m2ts")),
            index: crate::cache::file(cache_dir, &format!("{key}.idx")),
            marker: crate::cache::file(cache_dir, &format!("{key}.ok")),
        }
    }

    /// M6.1691: puts the play kept at `earlier` here too (its files linked, else copied), the marker last; whether it is
    /// here then.
    pub(super) fn take_from(&self, earlier: &Self) -> bool {
        let _ = std::fs::remove_file(&self.marker);
        super::link_or_copy(&earlier.stream, &self.stream).is_ok()
            && super::link_or_copy(&earlier.index, &self.index).is_ok()
            && std::fs::write(&self.marker, b"ok").is_ok()
    }

    /// Whether the play is there, whole.
    pub(super) fn is_ready(&self) -> bool {
        self.marker.is_file() && self.stream.is_file() && self.index.is_file()
    }

    /// The play kept here: its elementary stream, read as it is asked for, and its access units (times from 0). `None` when
    /// it is not there or is not as it was written (the build then encodes it again).
    pub(super) fn read(&self) -> Option<(MenuBytes, Vec<AccessUnit>)> {
        if !self.is_ready() {
            return None;
        }
        let units = read_h264_index(&self.index).ok()?;
        if units.is_empty() || units.len() > super::MOST_FRAMES {
            return None;
        }
        let stream = StreamUnits::open(&self.stream, &units)?;
        Some((Arc::new(stream), units))
    }

    /// Keeps the play of the access units `units` in `data` (each file written whole under another name first, the marker
    /// last). A cache that cannot be written only means the next build encodes it again.
    pub(super) fn store(&self, codec: HdCodec, data: &dyn VideoBytes, units: &[AccessUnit]) {
        let _ = std::fs::remove_file(&self.marker);
        let mut place = 0_u64;
        let one_after_another: Vec<AccessUnit> = units
            .iter()
            .map(|unit| {
                let offset = place;
                place = place.saturating_add(u64::from(unit.len));
                AccessUnit {
                    offset,
                    ..unit.clone()
                }
            })
            .collect();
        let stored = whole(&self.stream, |part| {
            transport_stream(codec, (data, units), part)
        })
        .and_then(|()| {
            whole(&self.index, |part| {
                write_h264_index(part, &one_after_another).ok()
            })
        })
        .and_then(|()| std::fs::write(&self.marker, b"ok").ok());
        if stored.is_none() {
            let _ = std::fs::remove_file(&self.marker);
        }
    }
}

/// The access units of a play in its transport stream, read one at a time.
#[derive(Debug)]
struct StreamUnits {
    file: FileBytes,
    /// Where each is in the elementary stream, and its packets in the file.
    units: Vec<(usize, usize, PesPlace)>,
    len: usize,
}

impl StreamUnits {
    /// Those of `units` in the file `path`: `None` when they do not follow one another, or are not in it.
    fn open(path: &Path, units: &[AccessUnit]) -> Option<Self> {
        let mut file = BufReader::new(File::open(path).ok()?);
        let places = pes_places(&mut file, VIDEO_PID).ok()?;
        if places.len() != units.len() {
            return None;
        }
        let mut len = 0_usize;
        let mut found = Vec::with_capacity(units.len());
        for (unit, place) in units.iter().zip(places) {
            let size = usize::try_from(unit.len).ok()?;
            if usize::try_from(unit.offset) != Ok(len) {
                return None;
            }
            found.push((len, size, place));
            len = len.checked_add(size)?;
        }
        Some(Self {
            file: FileBytes::open(path).ok()?.rest(),
            units: found,
            len,
        })
    }

    /// The bytes of a unit of `size` bytes whose packets are at `place`.
    fn unit(&self, size: usize, place: &PesPlace) -> Result<Vec<u8>, MuxError> {
        let at = |byte: u64| usize::try_from(byte).unwrap_or(usize::MAX);
        let packets = self.file.bytes(at(place.start)..at(place.end))?;
        let payloads = pes_payloads(&packets, VIDEO_PID)
            .map_err(|error| MuxError::Invalid(error.to_string()))?;
        let unit = payloads.concat();
        if unit.len() == size {
            Ok(unit)
        } else {
            Err(MuxError::Invalid(
                "a picture kept in the cache is not as it was written".to_string(),
            ))
        }
    }
}

impl VideoBytes for StreamUnits {
    fn len(&self) -> usize {
        self.len
    }

    fn bytes(&self, range: Range<usize>) -> Result<Vec<u8>, MuxError> {
        let mut found = Vec::with_capacity(range.len());
        let first = self
            .units
            .partition_point(|(start, size, _)| start.saturating_add(*size) <= range.start);
        for (start, size, place) in self.units.iter().skip(first) {
            if *start >= range.end {
                break;
            }
            let unit = self.unit(*size, place)?;
            let from = range.start.saturating_sub(*start);
            let to = (range.end - start).min(unit.len());
            found.extend_from_slice(unit.get(from..to).unwrap_or_default());
        }
        if found.len() == range.len() {
            Ok(found)
        } else {
            Err(MuxError::Invalid("menu video out of range".to_string()))
        }
    }

    fn let_go(&self) {
        self.file.let_go();
    }
}

/// The access units of a play where its encoder wrote them.
struct Units<'a> {
    data: &'a dyn VideoBytes,
    units: &'a [AccessUnit],
}

impl UnitData for Units<'_> {
    fn read(&self, unit: usize) -> std::io::Result<Vec<u8>> {
        let outside = || std::io::Error::other("a picture out of range");
        let found = self.units.get(unit).ok_or_else(outside)?;
        let start = usize::try_from(found.offset).map_err(|_| outside())?;
        let end = start.checked_add(self.len(unit)).ok_or_else(outside)?;
        self.data
            .bytes(start..end)
            .map_err(|error| std::io::Error::other(error.to_string()))
    }

    fn len(&self, unit: usize) -> usize {
        self.units
            .get(unit)
            .map_or(0, |unit| usize::try_from(unit.len).unwrap_or(usize::MAX))
    }

    fn size(&self, unit: usize) -> std::io::Result<usize> {
        Ok(self.len(unit))
    }
}

/// Writes the pictures `units` of `data` to `path` as a transport stream of the video alone.
fn transport_stream(
    codec: HdCodec,
    (data, units): (&dyn VideoBytes, &[AccessUnit]),
    path: &Path,
) -> Option<()> {
    let at = |time: i64| u64::try_from(START_90K.checked_add(time)?).ok();
    let mut es = Vec::with_capacity(units.len());
    for unit in units {
        es.push(EsUnit {
            pts: at(unit.pts)?,
            dts: at(unit.dts)?,
            data: Vec::new(),
            random_access: unit.keyframe,
        });
    }
    let input = EsInput {
        pid: VIDEO_PID,
        kind: match codec {
            HdCodec::H264 => StreamKind::H264Video,
            HdCodec::Mpeg2 => StreamKind::Mpeg2Video,
            // A menu's video is H.264 or MPEG-2 (M12.43: HEVC is a title's, for Ultra HD).
            HdCodec::Hevc => return None,
        },
        units: es,
    };
    let mut out = BufWriter::with_capacity(1 << 20, File::create(path).ok()?);
    let reader = Units { data, units };
    let layout = mux_m2ts_stoppable(
        &[input],
        &[Some(&reader)],
        &MuxConfig::default(),
        disccraft_transcode::stop_requested,
        &mut out,
    )
    .ok()?;
    out.flush().ok()?;
    (layout.late_packets == 0).then_some(())
}

/// Writes `path` whole with `write`: under another name first, then renamed.
fn whole(path: &Path, write: impl FnOnce(&Path) -> Option<()>) -> Option<()> {
    let part = path.with_extension(format!("{}.part", crate::prepare::part_tag()));
    let written = write(&part).and_then(|()| disccraft_project::finish_file(&part, path).ok());
    if written.is_none() {
        let _ = std::fs::remove_file(&part);
    }
    written
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_stored_play_is_read_back_as_it_was() -> Result<(), Box<dyn std::error::Error>> {
        let dir = disccraft_test_support::TempDir::new("hd-cache")?;
        let cache = HdMotionCache::new(dir.path(), "motion-hd-test");
        // Three "pictures", the second larger than a transport packet, the third larger than a PES packet's length
        // field can say; M6.1401: with bytes between them that are in none.
        let mut data = Vec::new();
        let mut all = Vec::new();
        let mut units = Vec::new();
        for (index, size) in [10_usize, 1000, 70_000].into_iter().enumerate() {
            let picture: Vec<u8> = (0..size).map(|byte| (byte % 251) as u8).collect();
            units.push(AccessUnit {
                offset: data.len() as u64,
                len: size as u32,
                pts: index as i64 * 3003 + 3003,
                dts: index as i64 * 3003,
                keyframe: index == 0,
            });
            data.extend_from_slice(&picture);
            data.extend_from_slice(&[0; 7]);
            all.extend(picture);
        }
        assert!(cache.read().is_none());
        cache.store(HdCodec::H264, &data, &units);
        assert!(cache.is_ready());
        let (read, read_units) = cache.read().ok_or("nothing is kept")?;
        assert_eq!(read.len(), all.len());
        assert!(read.bytes(0..all.len())? == all);
        for part in [0..10, 3..8, 10..1010, 9..1011, 1010..71_010, 71_010..71_010] {
            assert!(read.bytes(part.clone())? == all.get(part).ok_or("range")?);
        }
        assert!(read.bytes(0..71_011).is_err());
        units[1].offset = 10;
        units[2].offset = 1010;
        assert_eq!(read_units, units);
        // An index of another stream is not taken.
        let kept = std::fs::read(&cache.index)?;
        write_h264_index(&cache.index, &units[..2])?;
        assert!(cache.read().is_none());
        std::fs::write(&cache.index, kept)?;
        assert!(cache.read().is_some());
        // Without its marker it is not taken.
        std::fs::remove_file(&cache.marker)?;
        assert!(cache.read().is_none());
        Ok(())
    }
}
