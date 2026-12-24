//! Which build a program file is, as its symbols say it too ([`symbols_id`]): the linker writes the same number into the
//! program and into its symbols. In Windows' programs (PE/COFF, Microsoft's PE format specification) it is the GUID of the
//! `.pdb`, in Linux' (ELF, the System V ABI, and the `GNU` build ID note) the build ID, in macOS' (Mach-O, Apple's
//! `loader.h`) the UUID of the `.dSYM`.
//!
//! Only the headers are read, whatever the size of the file.

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

/// The number of this program's symbols, in hexadecimal; `None` when it was linked without one. (Read once, at the first
/// call: an update can put another file in its place later.)
#[must_use]
pub fn symbols_id() -> Option<&'static str> {
    static ID: std::sync::OnceLock<Option<String>> = std::sync::OnceLock::new();
    ID.get_or_init(|| read(&mut File::open(std::env::current_exe().ok()?).ok()?))
        .as_deref()
}

/// The most headers, notes and sections looked through: a file says how many it has.
const MOST: usize = 256;

fn read(file: &mut (impl Read + Seek)) -> Option<String> {
    let id = match bytes(file, 0, 4)?.as_slice() {
        [b'M', b'Z', ..] => pe(file),
        [0x7f, b'E', b'L', b'F'] => elf(file),
        [0xcf, 0xfa, 0xed, 0xfe] => mach_o(file, 0),
        [0xca, 0xfe, 0xba, 0xbe] => universal(file),
        _ => None,
    }?;
    Some(id.iter().map(|byte| format!("{byte:02x}")).collect())
}

fn bytes(file: &mut (impl Read + Seek), at: u64, length: usize) -> Option<Vec<u8>> {
    file.seek(SeekFrom::Start(at)).ok()?;
    let mut bytes = vec![0; length];
    file.read_exact(&mut bytes).ok()?;
    Some(bytes)
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    Some(u16::from_le_bytes(
        bytes.get(at..at.checked_add(2)?)?.try_into().ok()?,
    ))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(
        bytes.get(at..at.checked_add(4)?)?.try_into().ok()?,
    ))
}

fn u64_at(bytes: &[u8], at: usize) -> Option<u64> {
    Some(u64::from_le_bytes(
        bytes.get(at..at.checked_add(8)?)?.try_into().ok()?,
    ))
}

/// The GUID in the CodeView entry (`RSDS`) of the debug directory, in the order it is written in: `{0a1b2c3d-4e5f-…}`
/// gives `0a1b2c3d4e5f…`.
fn pe(file: &mut (impl Read + Seek)) -> Option<Vec<u8>> {
    let header = u64::from(u32_at(&bytes(file, 0, 64)?, 60)?);
    let coff = bytes(file, header, 24)?;
    if !coff.starts_with(b"PE\0\0") {
        return None;
    }
    let sections = usize::from(u16_at(&coff, 6)?).min(MOST);
    let optional_size = usize::from(u16_at(&coff, 20)?);
    let optional = bytes(file, header.checked_add(24)?, optional_size)?;
    // PE32+ only: DiscCraft is for 64-bit systems. The debug directory is the seventh of the data directories.
    if u16_at(&optional, 0)? != 0x20b {
        return None;
    }
    let (rva, size) = (u32_at(&optional, 160)?, u32_at(&optional, 164)?);
    let table = bytes(
        file,
        header
            .checked_add(24)?
            .checked_add(u64::try_from(optional_size).ok()?)?,
        sections.checked_mul(40)?,
    )?;
    let directory = table.as_chunks::<40>().0.iter().find_map(|section| {
        let (start, length, raw) = (
            u32_at(section, 12)?,
            u32_at(section, 16)?,
            u32_at(section, 20)?,
        );
        let into = rva.checked_sub(start)?;
        (into < length).then(|| raw.checked_add(into)).flatten()
    })?;
    let entries = (usize::try_from(size).ok()? / 28).min(MOST);
    let entries = bytes(file, u64::from(directory), entries.checked_mul(28)?)?;
    entries.as_chunks::<28>().0.iter().find_map(|entry| {
        // `IMAGE_DEBUG_TYPE_CODEVIEW`
        if u32_at(entry, 12)? != 2 {
            return None;
        }
        let data = bytes(file, u64::from(u32_at(entry, 24)?), 20)?;
        let guid = data.strip_prefix(b"RSDS")?;
        let mut id = Vec::with_capacity(16);
        id.extend(u32_at(guid, 0)?.to_be_bytes());
        id.extend(u16_at(guid, 4)?.to_be_bytes());
        id.extend(u16_at(guid, 6)?.to_be_bytes());
        id.extend(guid.get(8..16)?);
        Some(id)
    })
}

/// The build ID: the note `NT_GNU_BUILD_ID` (3) of `GNU` in a `PT_NOTE` segment. Little-endian 64-bit programs, as
/// DiscCraft's all are.
fn elf(file: &mut (impl Read + Seek)) -> Option<Vec<u8>> {
    let header = bytes(file, 0, 64)?;
    if header.get(4..6)? != [2, 1] {
        return None;
    }
    let (start, size, count) = (
        u64_at(&header, 32)?,
        usize::from(u16_at(&header, 54)?),
        usize::from(u16_at(&header, 56)?).min(MOST),
    );
    if size < 56 {
        return None;
    }
    let segments = bytes(file, start, size.checked_mul(count)?)?;
    segments.chunks_exact(size).find_map(|segment| {
        if u32_at(segment, 0)? != 4 {
            return None;
        }
        let length = usize::try_from(u64_at(segment, 32)?).ok()?.min(0x1_0000);
        gnu_build_id(&bytes(file, u64_at(segment, 8)?, length)?)
    })
}

fn gnu_build_id(mut notes: &[u8]) -> Option<Vec<u8>> {
    for _ in 0..MOST {
        let name = usize::try_from(u32_at(notes, 0)?).ok()?;
        let size = usize::try_from(u32_at(notes, 4)?).ok()?;
        let content = 12_usize.checked_add(name.checked_next_multiple_of(4)?)?;
        let end = content.checked_add(size)?;
        if u32_at(notes, 8)? == 3 && notes.get(12..12_usize.checked_add(name)?)? == b"GNU\0" {
            return notes.get(content..end).map(<[u8]>::to_vec);
        }
        notes = notes.get(end.checked_next_multiple_of(4)?..)?;
    }
    None
}

/// The UUID (`LC_UUID`, 0x1b) of the Mach-O program at `start`.
fn mach_o(file: &mut (impl Read + Seek), start: u64) -> Option<Vec<u8>> {
    let header = bytes(file, start, 32)?;
    if header.get(..4)? != [0xcf, 0xfa, 0xed, 0xfe] {
        return None;
    }
    let count = usize::try_from(u32_at(&header, 16)?).ok()?.min(MOST);
    let size = usize::try_from(u32_at(&header, 20)?).ok()?.min(0x10_0000);
    let commands = bytes(file, start.checked_add(32)?, size)?;
    let mut commands = commands.as_slice();
    for _ in 0..count {
        let length = usize::try_from(u32_at(commands, 4)?).ok()?;
        if u32_at(commands, 0)? == 0x1b {
            return commands.get(8..24).map(<[u8]>::to_vec);
        }
        // (A command of no length would be looked at for ever.)
        commands = commands.get(length.max(8)..)?;
    }
    None
}

/// The program for this processor in a file with several (`fat_header`, big-endian).
fn universal(file: &mut (impl Read + Seek)) -> Option<Vec<u8>> {
    // `CPU_TYPE_ARM64` or `CPU_TYPE_X86_64`
    let wanted: u32 = if cfg!(target_arch = "aarch64") {
        0x0100_000c
    } else {
        0x0100_0007
    };
    let be = |bytes: &[u8], at: usize| {
        Some(u32::from_be_bytes(
            bytes.get(at..at.checked_add(4)?)?.try_into().ok()?,
        ))
    };
    let count = usize::try_from(be(&bytes(file, 4, 4)?, 0)?).ok()?.min(8);
    let programs = bytes(file, 8, count.checked_mul(20)?)?;
    let start = programs
        .as_chunks::<20>()
        .0
        .iter()
        .find(|program| be(program.as_slice(), 0) == Some(wanted))
        .and_then(|program| be(program, 8))?;
    mach_o(file, u64::from(start))
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::{read, symbols_id};
    use std::io::Cursor;

    fn put(into: &mut Vec<u8>, at: usize, bytes: &[u8]) {
        let end = at + bytes.len();
        if into.len() < end {
            into.resize(end, 0);
        }
        into[at..end].copy_from_slice(bytes);
    }

    /// The sixteen bytes 00 11 22 … ff.
    fn sixteen() -> Vec<u8> {
        (0..16).map(|n| n * 0x11).collect()
    }

    fn a_pe() -> Vec<u8> {
        let mut file = Vec::new();
        put(&mut file, 0, b"MZ");
        put(&mut file, 60, &0x80_u32.to_le_bytes());
        put(&mut file, 0x80, b"PE\0\0");
        put(&mut file, 0x86, &1_u16.to_le_bytes());
        put(&mut file, 0x94, &240_u16.to_le_bytes());
        put(&mut file, 0x98, &0x20b_u16.to_le_bytes());
        put(&mut file, 0x98 + 160, &0x2010_u32.to_le_bytes());
        put(&mut file, 0x98 + 164, &56_u32.to_le_bytes());
        // The section: loaded at 0x2000, 0x100 long, in the file at 0x400.
        let section = 0x98 + 240;
        for (at, value) in [(12, 0x2000_u32), (16, 0x100), (20, 0x400), (36, 0)] {
            put(&mut file, section + at, &value.to_le_bytes());
        }
        // Two entries, the second the CodeView one.
        put(&mut file, 0x410 + 12, &13_u32.to_le_bytes());
        put(&mut file, 0x410 + 28 + 12, &2_u32.to_le_bytes());
        put(&mut file, 0x410 + 28 + 24, &0x480_u32.to_le_bytes());
        put(&mut file, 0x480, b"RSDS");
        put(&mut file, 0x484, &sixteen());
        file
    }

    fn an_elf() -> Vec<u8> {
        let mut file = Vec::new();
        put(&mut file, 0, &[0x7f, b'E', b'L', b'F', 2, 1]);
        put(&mut file, 32, &64_u64.to_le_bytes());
        put(&mut file, 54, &56_u16.to_le_bytes());
        put(&mut file, 56, &2_u16.to_le_bytes());
        put(&mut file, 64, &1_u32.to_le_bytes());
        put(&mut file, 120, &4_u32.to_le_bytes());
        put(&mut file, 120 + 8, &0x200_u64.to_le_bytes());
        put(&mut file, 120 + 32, &80_u64.to_le_bytes());
        // Another note first, of a name that is not a multiple of four.
        for (at, value) in [(0, 6_u32), (4, 2), (8, 1)] {
            put(&mut file, 0x200 + at, &value.to_le_bytes());
        }
        put(&mut file, 0x200 + 12, b"Linux\0\0\0\x01\x02\0\0");
        for (at, value) in [(0, 4_u32), (4, 16), (8, 3)] {
            put(&mut file, 0x218 + at, &value.to_le_bytes());
        }
        put(&mut file, 0x218 + 12, b"GNU\0");
        put(&mut file, 0x218 + 16, &sixteen());
        put(&mut file, 0x200 + 80, &[0]);
        file
    }

    fn a_mach_o(into: &mut Vec<u8>, start: usize) {
        put(into, start, &[0xcf, 0xfa, 0xed, 0xfe]);
        put(into, start + 16, &2_u32.to_le_bytes());
        put(into, start + 20, &40_u32.to_le_bytes());
        for (at, value) in [(32, 0x32_u32), (36, 16), (48, 0x1b), (52, 24)] {
            put(into, start + at, &value.to_le_bytes());
        }
        put(into, start + 56, &sixteen());
    }

    fn id_of(file: &[u8]) -> Option<String> {
        read(&mut Cursor::new(file))
    }

    #[test]
    fn each_systems_program_says_its_symbols() {
        assert_eq!(
            id_of(&a_pe()).as_deref(),
            Some("33221100554477668899aabbccddeeff")
        );
        let plain = "00112233445566778899aabbccddeeff";
        assert_eq!(id_of(&an_elf()).as_deref(), Some(plain));
        let mut thin = Vec::new();
        a_mach_o(&mut thin, 0);
        assert_eq!(id_of(&thin).as_deref(), Some(plain));
        // Two programs in one: this processor's.
        let mut universal = Vec::new();
        put(&mut universal, 0, &[0xca, 0xfe, 0xba, 0xbe, 0, 0, 0, 2]);
        let (mine, other) = if cfg!(target_arch = "aarch64") {
            (0x0100_000c_u32, 0x0100_0007_u32)
        } else {
            (0x0100_0007, 0x0100_000c)
        };
        for (n, (kind, start)) in [(other, 0x100_u32), (mine, 0x200)].iter().enumerate() {
            put(&mut universal, 8 + n * 20, &kind.to_be_bytes());
            put(&mut universal, 16 + n * 20, &start.to_be_bytes());
        }
        a_mach_o(&mut universal, 0x200);
        assert_eq!(id_of(&universal).as_deref(), Some(plain));
    }

    /// A program cut short, or with other numbers in its headers, has no number or some number; none is a panic.
    #[test]
    fn a_broken_file_has_none() {
        assert_eq!(id_of(b""), None);
        assert_eq!(id_of(b"a text"), None);
        let mut thin = Vec::new();
        a_mach_o(&mut thin, 0);
        for whole in [a_pe(), an_elf(), thin] {
            for length in 0..whole.len() {
                let _ = id_of(&whole[..length]);
            }
            for at in 0..whole.len() {
                for value in [0, 0x7f, 0xff] {
                    let mut broken = whole.clone();
                    broken[at] = value;
                    let _ = id_of(&broken);
                }
            }
        }
    }

    /// The linker gives this test's program one, on every system it is made for.
    #[test]
    fn this_program_has_one() {
        let id = symbols_id().unwrap();
        assert!(
            id.len() >= 32 && id.chars().all(|c| c.is_ascii_hexdigit()),
            "{id}"
        );
    }
}
