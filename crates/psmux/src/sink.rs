//! Sector sinks for DVD VOBS output.

use std::fs::{self, File, OpenOptions};
use std::io::{self, BufWriter, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

/// DVD sector size in bytes.
pub const SECTOR: usize = 2048;

/// Maximum sectors kept in one VOB file, keeping each file below 1 GiB.
pub const VOB_FILE_MAX_SECTORS: u32 = 524_287;

/// Output sink that receives complete DVD sectors.
pub trait SectorSink {
    /// Append one sector.
    fn write_sector(&mut self, sector: &[u8; SECTOR]) -> io::Result<()>;

    /// Overwrite one sector by index from the first sector ever written.
    fn overwrite_sector(&mut self, index: u32, sector: &[u8; SECTOR]) -> io::Result<()>;

    /// Take the last `count` sectors back, as if they had not been appended.
    fn take_back(&mut self, count: u32) -> io::Result<()>;

    /// Flush buffered output.
    fn finish(&mut self) -> io::Result<()>;
}

/// In-memory sector sink, mainly for tests.
#[derive(Debug, Default)]
pub struct MemorySink {
    /// Written sectors.
    pub sectors: Vec<[u8; SECTOR]>,
}

impl SectorSink for MemorySink {
    fn write_sector(&mut self, sector: &[u8; SECTOR]) -> io::Result<()> {
        self.sectors.push(*sector);
        Ok(())
    }

    fn overwrite_sector(&mut self, index: u32, sector: &[u8; SECTOR]) -> io::Result<()> {
        let slot = self
            .sectors
            .get_mut(usize::try_from(index).map_err(|_| invalid_input("sector index"))?);
        match slot {
            Some(slot) => {
                *slot = *sector;
                Ok(())
            }
            None => Err(invalid_input("sector index out of range")),
        }
    }

    fn take_back(&mut self, count: u32) -> io::Result<()> {
        let left = usize::try_from(count)
            .ok()
            .and_then(|count| self.sectors.len().checked_sub(count))
            .ok_or_else(|| invalid_input("more sectors than there are"))?;
        self.sectors.truncate(left);
        Ok(())
    }

    fn finish(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// How much of a VOB file is written at once (M6.1010: it was 8 KiB, a million writes for a full DVD-9).
const WRITTEN_AT_ONCE: usize = 1 << 20;

/// File sink that writes `VTS_xx_n.VOB` files.
#[derive(Debug)]
pub struct VobFileSink {
    dir: PathBuf,
    vts: u8,
    current: Option<BufWriter<File>>,
    current_file: u32,
    /// The file a sector was last written over in, and its number: the navigation packs, one after another, are
    /// (M6.1010: the file was opened for each of them, some 14,000 times for a film of two hours).
    overwritten: Option<(u32, File)>,
    /// How many times a file was opened to write over a sector.
    #[cfg(test)]
    opened: u32,
    sectors_written: u32,
    /// Maximum sectors per VOB file. Tests may lower this value.
    pub max_sectors: u32,
    created: Vec<u32>,
}

impl VobFileSink {
    /// Create a sink for title set `vts` in `dir`.
    pub fn new(dir: &Path, vts: u8) -> Self {
        Self {
            dir: dir.to_path_buf(),
            vts,
            current: None,
            current_file: 0,
            overwritten: None,
            #[cfg(test)]
            opened: 0,
            sectors_written: 0,
            max_sectors: VOB_FILE_MAX_SECTORS,
            created: Vec::new(),
        }
    }

    /// Return paths of VOB files created so far, in file-number order.
    pub fn files(&self) -> Vec<PathBuf> {
        self.created.iter().map(|&n| self.path(n)).collect()
    }

    fn path(&self, file_no: u32) -> PathBuf {
        self.dir
            .join(format!("VTS_{:02}_{}.VOB", self.vts, file_no))
    }

    fn file_no_for_sector(&self, index: u32) -> io::Result<u32> {
        file_no_for_sector(self.max_sectors, index)
    }

    fn mark_created(&mut self, file_no: u32) {
        if !self.created.contains(&file_no) {
            self.created.push(file_no);
            self.created.sort_unstable();
        }
    }

    fn open_writer(&mut self, file_no: u32) -> io::Result<()> {
        fs::create_dir_all(&self.dir)?;
        let file = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .open(self.path(file_no))?;
        self.current = Some(BufWriter::with_capacity(WRITTEN_AT_ONCE, file));
        self.current_file = file_no;
        self.mark_created(file_no);
        Ok(())
    }

    fn rotate_to(&mut self, desired: u32) -> io::Result<()> {
        if let Some(writer) = self.current.as_mut() {
            writer.flush()?;
        }
        self.current = None;
        self.open_writer(desired)
    }
}

impl SectorSink for VobFileSink {
    fn write_sector(&mut self, sector: &[u8; SECTOR]) -> io::Result<()> {
        let desired = self.file_no_for_sector(self.sectors_written)?;
        if self.current.is_none() || self.current_file != desired {
            self.rotate_to(desired)?;
        }
        if let Some(writer) = self.current.as_mut() {
            writer.write_all(sector)?;
        } else {
            return Err(invalid_input("missing VOB writer"));
        }
        self.sectors_written = self
            .sectors_written
            .checked_add(1)
            .ok_or_else(|| invalid_input("sector count overflow"))?;
        Ok(())
    }

    fn overwrite_sector(&mut self, index: u32, sector: &[u8; SECTOR]) -> io::Result<()> {
        if let Some(writer) = self.current.as_mut() {
            writer.flush()?;
        }
        let file_no = self.file_no_for_sector(index)?;
        let offset = u64::from(index % self.max_sectors)
            .checked_mul(u64::try_from(SECTOR).map_err(|_| invalid_input("sector size"))?)
            .ok_or_else(|| invalid_input("sector offset overflow"))?;
        let (_, mut file) = match self.overwritten.take() {
            Some(open) if open.0 == file_no => open,
            _ => {
                // M6.1499: a file written before is opened as it is: one taken away meanwhile (its folder deleted) is an
                // error, not made again of the sectors written over, which left a disc whose build said it was made.
                let made = self.created.contains(&file_no);
                if !made {
                    fs::create_dir_all(&self.dir)?;
                }
                let path = self.path(file_no);
                self.mark_created(file_no);
                #[cfg(test)]
                {
                    self.opened += 1;
                }
                let file = OpenOptions::new()
                    .write(true)
                    .create(!made)
                    .truncate(false)
                    .open(&path)
                    .map_err(|error| {
                        io::Error::new(error.kind(), format!("{}: {error}", path.display()))
                    })?;
                (file_no, file)
            }
        };
        file.seek(SeekFrom::Start(offset))?;
        file.write_all(sector)?;
        self.overwritten = Some((file_no, file));
        Ok(())
    }

    fn take_back(&mut self, count: u32) -> io::Result<()> {
        self.finish()?;
        self.sectors_written = self
            .sectors_written
            .checked_sub(count)
            .ok_or_else(|| invalid_input("more sectors than there are"))?;
        let file_no = self.file_no_for_sector(self.sectors_written)?;
        let inside = u64::from(self.sectors_written % self.max_sectors);
        // The files none of whose sectors stay.
        let gone = |created: u32| created > file_no || (created == file_no && inside == 0);
        for created in self.created.iter().filter(|created| gone(**created)) {
            fs::remove_file(self.path(*created))?;
        }
        self.created.retain(|created| !gone(*created));
        if inside > 0 {
            let mut file = OpenOptions::new().write(true).open(self.path(file_no))?;
            let bytes = inside.saturating_mul(SECTOR as u64);
            file.set_len(bytes)?;
            file.seek(SeekFrom::Start(bytes))?;
            self.current = Some(BufWriter::with_capacity(WRITTEN_AT_ONCE, file));
            self.current_file = file_no;
        }
        Ok(())
    }

    fn finish(&mut self) -> io::Result<()> {
        if let Some(writer) = self.current.as_mut() {
            writer.flush()?;
        }
        self.current = None;
        self.overwritten = None;
        Ok(())
    }
}

/// The number (1 to 9) of the `VTS_xx_n.VOB` file that holds sector `index` of a VOBS, `max_sectors` to a file.
fn file_no_for_sector(max_sectors: u32, index: u32) -> io::Result<u32> {
    if max_sectors == 0 {
        return Err(invalid_input("max_sectors must be non-zero"));
    }
    let file_no = index
        .checked_div(max_sectors)
        .and_then(|v| v.checked_add(1))
        .ok_or_else(|| invalid_input("sector index overflow"))?;
    if file_no > 9 {
        return Err(invalid_input("too many VOB files"));
    }
    Ok(file_no)
}

/// M6.1214: a sink that keeps nothing: it counts the sectors of a title's VOBS, for one that is written later where a disc
/// image has it ([`SeekSink`]) and is never in a folder. It refuses what [`VobFileSink`] refuses.
#[derive(Debug)]
pub struct CountingSink {
    sectors: u32,
    /// Maximum sectors per VOB file, as [`VobFileSink::max_sectors`].
    pub max_sectors: u32,
}

impl Default for CountingSink {
    fn default() -> Self {
        Self {
            sectors: 0,
            max_sectors: VOB_FILE_MAX_SECTORS,
        }
    }
}

impl CountingSink {
    /// How many sectors there are.
    #[must_use]
    pub fn sectors(&self) -> u32 {
        self.sectors
    }

    /// The bytes of each of the files [`VobFileSink`] would have written them to, in file-number order.
    #[must_use]
    pub fn file_bytes(&self) -> Vec<u64> {
        let most = self.max_sectors.max(1);
        let mut left = self.sectors;
        let mut files = Vec::new();
        while left > 0 {
            let sectors = left.min(most);
            files.push(u64::from(sectors) * SECTOR as u64);
            left -= sectors;
        }
        files
    }
}

impl SectorSink for CountingSink {
    fn write_sector(&mut self, _sector: &[u8; SECTOR]) -> io::Result<()> {
        file_no_for_sector(self.max_sectors, self.sectors)?;
        self.sectors = self
            .sectors
            .checked_add(1)
            .ok_or_else(|| invalid_input("sector count overflow"))?;
        Ok(())
    }

    fn overwrite_sector(&mut self, index: u32, _sector: &[u8; SECTOR]) -> io::Result<()> {
        if index < self.sectors {
            Ok(())
        } else {
            Err(invalid_input("sector index out of range"))
        }
    }

    fn take_back(&mut self, count: u32) -> io::Result<()> {
        self.sectors = self
            .sectors
            .checked_sub(count)
            .ok_or_else(|| invalid_input("more sectors than there are"))?;
        Ok(())
    }

    fn finish(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// M6.1214: a sink that writes a VOBS where a disc image has it: sector `n` goes `n` sectors after where `out` starts (its
/// position 0), written on at the end a megabyte at a time, and written over where it is.
pub struct SeekSink<'a, W: Write + Seek + ?Sized> {
    out: &'a mut W,
    /// The sectors there are, those in `held` too.
    sectors: u32,
    /// The last sectors appended, not written to `out` yet.
    held: Vec<u8>,
    /// Whether `out` is where the sectors not held yet end.
    at_end: bool,
}

impl<'a, W: Write + Seek + ?Sized> SeekSink<'a, W> {
    /// A sink that writes from the start of `out`.
    pub fn new(out: &'a mut W) -> Self {
        Self {
            out,
            sectors: 0,
            held: Vec::with_capacity(WRITTEN_AT_ONCE),
            at_end: false,
        }
    }

    /// How many sectors there are.
    #[must_use]
    pub fn sectors(&self) -> u32 {
        self.sectors
    }

    /// The sectors that were written to `out`: all but those held.
    fn written(&self) -> u32 {
        let held = u32::try_from(self.held.len() / SECTOR).unwrap_or(u32::MAX);
        self.sectors.saturating_sub(held)
    }

    /// Writes what is held at the end of what was written.
    fn write_held(&mut self) -> io::Result<()> {
        if self.held.is_empty() {
            return Ok(());
        }
        if !self.at_end {
            self.out.seek(SeekFrom::Start(offset_of(self.written())?))?;
            self.at_end = true;
        }
        self.out.write_all(&self.held)?;
        self.held.clear();
        Ok(())
    }
}

impl<W: Write + Seek + ?Sized> SectorSink for SeekSink<'_, W> {
    fn write_sector(&mut self, sector: &[u8; SECTOR]) -> io::Result<()> {
        let sectors = self
            .sectors
            .checked_add(1)
            .ok_or_else(|| invalid_input("sector count overflow"))?;
        self.held.extend_from_slice(sector);
        self.sectors = sectors;
        if self.held.len() >= WRITTEN_AT_ONCE {
            self.write_held()?;
        }
        Ok(())
    }

    fn overwrite_sector(&mut self, index: u32, sector: &[u8; SECTOR]) -> io::Result<()> {
        if index >= self.sectors {
            return Err(invalid_input("sector index out of range"));
        }
        let written = self.written();
        if index >= written {
            let at = usize::try_from(index - written)
                .ok()
                .and_then(|at| at.checked_mul(SECTOR))
                .ok_or_else(|| invalid_input("sector index"))?;
            let held = self
                .held
                .get_mut(at..at.saturating_add(SECTOR))
                .ok_or_else(|| invalid_input("sector index out of range"))?;
            held.copy_from_slice(sector);
            return Ok(());
        }
        self.out.seek(SeekFrom::Start(offset_of(index)?))?;
        self.at_end = false;
        self.out.write_all(sector)
    }

    fn take_back(&mut self, count: u32) -> io::Result<()> {
        self.sectors = self
            .sectors
            .checked_sub(count)
            .ok_or_else(|| invalid_input("more sectors than there are"))?;
        let held = usize::try_from(count)
            .ok()
            .and_then(|count| count.checked_mul(SECTOR))
            .ok_or_else(|| invalid_input("sector count"))?;
        match self.held.len().checked_sub(held) {
            Some(left) => self.held.truncate(left),
            None => {
                // (What was written past the end is written over by the sectors that come next.)
                self.held.clear();
                self.at_end = false;
            }
        }
        Ok(())
    }

    fn finish(&mut self) -> io::Result<()> {
        self.write_held()?;
        self.out.flush()
    }
}

/// Where sector `index` starts, in bytes.
fn offset_of(index: u32) -> io::Result<u64> {
    u64::from(index)
        .checked_mul(SECTOR as u64)
        .ok_or_else(|| invalid_input("sector offset overflow"))
}

fn invalid_input(msg: &str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidInput, msg)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::{CountingSink, MemorySink, SECTOR, SectorSink, SeekSink, VobFileSink};

    /// M6.1010: the sectors written over, file after file and back again, are what they are in memory, and each file is
    /// opened once for those next to each other.
    #[test]
    fn a_file_is_opened_once_for_the_sectors_written_over() {
        let dir = disccraft_test_support::TempDir::new("sink-over").unwrap();
        let mut files = VobFileSink::new(dir.path(), 1);
        files.max_sectors = 4;
        let mut memory = MemorySink::default();
        for sink in [&mut files as &mut dyn SectorSink, &mut memory] {
            for number in 0..10 {
                sink.write_sector(&[number; SECTOR]).unwrap();
            }
            // While the last file is still being written, too.
            sink.overwrite_sector(9, &[50; SECTOR]).unwrap();
            sink.write_sector(&[10; SECTOR]).unwrap();
            sink.finish().unwrap();
            for number in [0, 2, 3, 4, 5, 8, 1] {
                sink.overwrite_sector(number, &[100 + number as u8; SECTOR])
                    .unwrap();
            }
            sink.finish().unwrap();
        }
        let written: Vec<u8> = files
            .files()
            .iter()
            .flat_map(|file| std::fs::read(file).unwrap())
            .step_by(SECTOR)
            .collect();
        let kept: Vec<u8> = memory.sectors.iter().map(|sector| sector[0]).collect();
        assert_eq!(written, kept);
        assert_eq!(written, [100, 101, 102, 103, 104, 105, 6, 7, 108, 50, 10]);
        // Files 3 (as it was written), 1, 2, 3 and 1.
        assert_eq!(files.opened, 5);
    }

    /// M6.1499: a VOB file taken away after it was written (its folder deleted while the disc was built) is an error when a
    /// sector of it is written over. Before, the folder and the file were made again of that sector alone, and the build
    /// said the disc was made.
    #[test]
    fn a_file_taken_away_is_not_made_again_of_a_sector() {
        let dir = disccraft_test_support::TempDir::new("sink-gone").unwrap();
        let folder = dir.join("VIDEO_TS");
        let mut files = VobFileSink::new(&folder, 1);
        for number in 0..4 {
            files.write_sector(&[number; SECTOR]).unwrap();
        }
        files.finish().unwrap();
        std::fs::remove_dir_all(&folder).unwrap();
        let error = files.overwrite_sector(1, &[100; SECTOR]).err();
        assert_eq!(
            error.as_ref().map(std::io::Error::kind),
            Some(std::io::ErrorKind::NotFound)
        );
        let said = error.map(|error| error.to_string()).unwrap_or_default();
        assert!(said.contains("VTS_01_1.VOB"), "{said}");
        assert!(!folder.exists());
    }

    /// M6.919: sectors taken back, also over the end of a file, are written anew.
    #[test]
    fn sectors_are_taken_back() {
        let dir = disccraft_test_support::TempDir::new("sink").unwrap();
        for back in [0_u8, 1, 3, 4, 5, 8, 9] {
            let mut files = VobFileSink::new(dir.path(), 1);
            files.max_sectors = 4;
            let mut memory = MemorySink::default();
            for sink in [&mut files as &mut dyn SectorSink, &mut memory] {
                for number in 0..9 {
                    sink.write_sector(&[number; SECTOR]).unwrap();
                }
                sink.take_back(u32::from(back)).unwrap();
                for number in 0..back / 2 {
                    sink.write_sector(&[100 + number; SECTOR]).unwrap();
                }
                sink.finish().unwrap();
                assert!(sink.take_back(100).is_err());
            }
            let written: Vec<u8> = files
                .files()
                .iter()
                .flat_map(|file| std::fs::read(file).unwrap())
                .step_by(SECTOR)
                .collect();
            let expected: Vec<u8> = (0..9 - back)
                .chain((0..back / 2).map(|n| 100 + n))
                .collect();
            assert_eq!(written, expected);
            let kept: Vec<u8> = memory.sectors.iter().map(|sector| sector[0]).collect();
            assert_eq!(kept, expected);
        }
    }

    /// M6.1214: a VOBS written where an image has it is what it is in memory, whatever was written over, also in what
    /// is held to be written at once and past it, and taken back; the sectors counted come in the files a folder has.
    #[test]
    fn a_vobs_is_written_in_its_place() {
        // More than a megabyte is held at once (512 sectors).
        for (count, back) in [
            (10_u32, 3_u32),
            (600, 100),
            (1300, 900),
            (1300, 1300),
            (2000, 0),
        ] {
            let mut image = std::io::Cursor::new(vec![7_u8; 3]);
            let mut placed = SeekSink::new(&mut image);
            let mut memory = MemorySink::default();
            let mut counted = CountingSink {
                max_sectors: 512,
                ..CountingSink::default()
            };
            for sink in [
                &mut placed as &mut dyn SectorSink,
                &mut memory,
                &mut counted,
            ] {
                let sector = |n: u32| [(n % 251) as u8; SECTOR];
                for n in 0..count {
                    sink.write_sector(&sector(n)).unwrap();
                }
                sink.finish().unwrap();
                for n in [0, count / 2, count - 1] {
                    sink.overwrite_sector(n, &sector(n + 100)).unwrap();
                }
                sink.take_back(back).unwrap();
                for n in 0..back / 2 {
                    sink.write_sector(&sector(n + 50)).unwrap();
                    sink.overwrite_sector(0, &sector(n + 200)).unwrap();
                }
                assert!(sink.overwrite_sector(count * 2, &sector(0)).is_err());
                sink.finish().unwrap();
            }
            let sectors = count - back + back / 2;
            assert_eq!(placed.sectors(), sectors);
            assert_eq!(counted.sectors(), sectors);
            let written = image.into_inner();
            let kept: Vec<u8> = memory.sectors.iter().flatten().copied().collect();
            assert_eq!(written.get(..kept.len()), Some(&kept[..]), "{count} {back}");
            let bytes = counted.file_bytes();
            assert_eq!(
                bytes.iter().sum::<u64>(),
                u64::from(sectors) * SECTOR as u64
            );
            assert!(
                bytes
                    .iter()
                    .rev()
                    .skip(1)
                    .all(|file| *file == 512 * SECTOR as u64)
            );
        }
        // No more than VobFileSink: nine files.
        let mut counted = CountingSink {
            max_sectors: 2,
            ..CountingSink::default()
        };
        for _ in 0..18 {
            counted.write_sector(&[0; SECTOR]).unwrap();
        }
        assert!(counted.write_sector(&[0; SECTOR]).is_err());
    }
}
