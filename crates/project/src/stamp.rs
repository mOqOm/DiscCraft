//! M6.1504: what a project file was when this DiscCraft read it or wrote it ([`ProjectStamp`]), so that a save tells
//! whether another program (another DiscCraft, a sync tool, a copy) saved over it since: the last save replaced the
//! other's without a word, and its changes were lost.

use crate::io::MAX_FILE_BYTES;
use serde_json::{Value, json};
use std::fs;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// A project file as this DiscCraft last read or wrote it: its size, its time, and a hash of its bytes (a file whose
/// time alone moved, as a NAS or a sync tool that rounds times leaves one, is the same file).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProjectStamp {
    len: u64,
    modified: Option<SystemTime>,
    hash: u64,
}

/// What became of a project file since its [`ProjectStamp`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SinceStamp {
    /// Its bytes are as they were (its time may have moved).
    Same,
    /// No file is there: it was moved, renamed or deleted.
    Gone,
    /// Other bytes are there (or ones that could not be read to tell): another program saved it.
    Changed {
        /// Its size then.
        was: u64,
        /// Its size now.
        now: u64,
    },
}

impl ProjectStamp {
    /// The stamp of a file of `bytes` whose metadata is `metadata` (taken before the bytes were read, or after they
    /// were written and before anyone else could write: a change in between is then seen as one).
    pub(crate) fn of(bytes: &[u8], metadata: Option<&fs::Metadata>) -> Self {
        Self {
            len: u64::try_from(bytes.len()).unwrap_or(u64::MAX),
            modified: metadata.and_then(|metadata| metadata.modified().ok()),
            hash: hash_of(bytes),
        }
    }

    /// M6.1510: the stamp as an autosave copy keeps it (its time as seconds and nanoseconds after 1970, `null` before it
    /// or when the system gave none; its hash as 16 hex digits), so that the project recovered from the copy tells
    /// another program's save of its file made before the recovery ([`crate::from_recovery_json`]).
    pub(crate) fn to_value(&self) -> Value {
        let modified = self
            .modified
            .and_then(|time| time.duration_since(UNIX_EPOCH).ok())
            .map(|since| json!([since.as_secs(), since.subsec_nanos()]));
        json!({ "size": self.len, "modified": modified, "hash": format!("{:016x}", self.hash) })
    }

    /// M6.1510: the stamp an autosave copy keeps ([`Self::to_value`]); `None` for anything else (the copy is read as an
    /// earlier version's then, which kept none).
    pub(crate) fn from_value(value: &Value) -> Option<Self> {
        let len = value.get("size")?.as_u64()?;
        let modified = match value.get("modified")? {
            Value::Null => None,
            Value::Array(parts) => {
                let [secs, nanos] = parts.as_slice() else {
                    return None;
                };
                let nanos = u32::try_from(nanos.as_u64()?)
                    .ok()
                    .filter(|nanos| *nanos < 1_000_000_000)?;
                Some(UNIX_EPOCH.checked_add(Duration::new(secs.as_u64()?, nanos))?)
            }
            _ => return None,
        };
        let hash = value.get("hash")?.as_str()?;
        let digits = hash.len() == 16 && hash.bytes().all(|byte| byte.is_ascii_hexdigit());
        let hash = digits
            .then(|| u64::from_str_radix(hash, 16).ok())
            .flatten()?;
        Some(Self {
            len,
            modified,
            hash,
        })
    }

    /// Whether `other` is of the same bytes.
    fn same_bytes(&self, other: &Self) -> bool {
        self.len == other.len && self.hash == other.hash
    }

    /// The stamp of the file at `path` as it is now; `None` when it is not there or cannot be read whole.
    pub fn read(path: &Path) -> Option<Self> {
        let metadata = fs::metadata(path).ok()?;
        if !metadata.is_file() || metadata.len() > MAX_FILE_BYTES {
            return None;
        }
        let bytes = fs::read(path).ok()?;
        Some(Self::of(&bytes, Some(&metadata)))
    }

    /// What became of the file at `path` since the stamp. Another size is another file; at the same size its bytes are
    /// read: the same bytes are the same file (the stamp takes its time, which may have moved), others are another
    /// program's. M6.1579: also at the same time, which does not tell the same file: a copy that keeps the time of what it
    /// copies, or a save in the same two seconds on a FAT drive, has its size and time and other bytes. A path that is no
    /// file (a folder) is left to the save, which tells why it cannot write there.
    pub fn since(&mut self, path: &Path) -> SinceStamp {
        let metadata = match fs::metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return SinceStamp::Gone,
            Err(_) => return SinceStamp::Same,
        };
        if !metadata.is_file() {
            return SinceStamp::Same;
        }
        let modified = metadata.modified().ok();
        let changed = SinceStamp::Changed {
            was: self.len,
            now: metadata.len(),
        };
        if metadata.len() != self.len {
            return changed;
        }
        // (One larger than a project is read is not read: its time tells.)
        if metadata.len() > MAX_FILE_BYTES {
            return if modified == self.modified {
                SinceStamp::Same
            } else {
                changed
            };
        }
        match fs::read(path) {
            Ok(bytes) if Self::of(&bytes, None).same_bytes(self) => {
                self.modified = modified;
                SinceStamp::Same
            }
            Ok(_) => changed,
            // One that cannot be read (another program holds it so) at its size and time is taken for the same, as it was
            // before it was read at every look: the save says why it cannot replace it. (At another time, one held by a
            // program that writes it now cannot be told from one it wrote.)
            Err(_) if modified == self.modified => SinceStamp::Same,
            Err(_) => changed,
        }
    }
}

/// A hash of `bytes`: FNV-1a of 64 bits, which is the same in every version of DiscCraft (M6.1510: an autosave copy keeps
/// the stamp past the run that made it; the standard library's hash before may change from one Rust to the next).
fn hash_of(bytes: &[u8]) -> u64 {
    bytes.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::{ProjectStamp, SinceStamp};
    use std::error::Error;
    use std::fs;
    use std::time::{Duration, SystemTime};

    fn write_at(
        path: &std::path::Path,
        bytes: &[u8],
        time: SystemTime,
    ) -> Result<(), Box<dyn Error>> {
        fs::write(path, bytes)?;
        fs::File::options()
            .write(true)
            .open(path)?
            .set_modified(time)?;
        Ok(())
    }

    /// M6.1504: a file as it was is the same; one whose time alone moved (a NAS, a sync tool) is the same and the stamp
    /// takes its time; other bytes of the same size at another time, or another size, are another program's; a file taken
    /// away is gone.
    #[test]
    fn a_stamp_tells_another_programs_save_from_a_moved_time() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("project-stamp")?;
        let file = dir.path().join("disc.dcproj");
        let then = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        write_at(&file, b"{\"one\": 1}", then)?;
        let mut stamp = ProjectStamp::read(&file).ok_or("no stamp")?;
        assert_eq!(stamp.since(&file), SinceStamp::Same);

        // The time alone moves: the same, and the stamp has the new time.
        let later = then + Duration::from_secs(2);
        write_at(&file, b"{\"one\": 1}", later)?;
        assert_eq!(stamp.since(&file), SinceStamp::Same);
        assert_eq!(stamp, ProjectStamp::read(&file).ok_or("no stamp")?);

        // Other bytes of the same size at another time: another program's.
        let again = later + Duration::from_secs(2);
        write_at(&file, b"{\"one\": 2}", again)?;
        assert_eq!(stamp.since(&file), SinceStamp::Changed { was: 10, now: 10 });
        // M6.1579: and at the time the stamp has (a copy that keeps the time of what it copies, a save in the same two
        // seconds of a FAT drive): it was taken for the same without reading it.
        write_at(&file, b"{\"one\": 3}", later)?;
        assert_eq!(stamp.since(&file), SinceStamp::Changed { was: 10, now: 10 });
        // And at another size, at the time the stamp has.
        write_at(&file, b"{\"one\": 22}", later)?;
        assert_eq!(stamp.since(&file), SinceStamp::Changed { was: 10, now: 11 });

        fs::remove_file(&file)?;
        assert_eq!(stamp.since(&file), SinceStamp::Gone);
        // A folder in its place is left to the save to tell.
        fs::create_dir(&file)?;
        assert_eq!(stamp.since(&file), SinceStamp::Same);
        assert!(ProjectStamp::read(&file).is_none());
        Ok(())
    }

    /// M6.1579: a file another program holds so that it cannot be read is, at its size and time, the same file (the save
    /// says why it cannot replace it: the bytes are read at every look since M6.1579, and it was asked as another
    /// program's save); at another time it is another program's.
    #[cfg(windows)]
    #[test]
    fn a_file_held_so_that_it_cannot_be_read_is_told_by_its_time() -> Result<(), Box<dyn Error>> {
        use disccraft_test_support::held::hold;
        let dir = disccraft_test_support::TempDir::new("project-stamp-held")?;
        let file = dir.path().join("disc.dcproj");
        let then = SystemTime::UNIX_EPOCH + Duration::from_secs(1_700_000_000);
        write_at(&file, b"{\"one\": 1}", then)?;
        let mut stamp = ProjectStamp::read(&file).ok_or("no stamp")?;
        // (Shared with nobody.)
        let held = hold(&file, 0, Duration::from_secs(30))?;
        let since = stamp.since(&file);
        held.release();
        assert_eq!(since, SinceStamp::Same);
        write_at(&file, b"{\"one\": 2}", then + Duration::from_secs(2))?;
        let held = hold(&file, 0, Duration::from_secs(30))?;
        let since = stamp.since(&file);
        held.release();
        assert_eq!(since, SinceStamp::Changed { was: 10, now: 10 });
        Ok(())
    }

    /// M6.1510: a stamp an autosave copy keeps is the stamp again, also before 1970 (no time then: the bytes tell),
    /// with the same hash in every run (FNV-1a); what is not one reads as none.
    #[test]
    fn a_stamp_is_kept_in_a_copy() -> Result<(), Box<dyn Error>> {
        assert_eq!(super::hash_of(b""), 0xcbf2_9ce4_8422_2325);
        assert_eq!(super::hash_of(b"a"), 0xaf63_dc4c_8601_ec8c);
        let dir = disccraft_test_support::TempDir::new("project-stamp-kept")?;
        let file = dir.path().join("disc.dcproj");
        let then = SystemTime::UNIX_EPOCH + Duration::new(1_700_000_000, 123_456_789);
        write_at(&file, b"{\"one\": 1}", then)?;
        let stamp = ProjectStamp::read(&file).ok_or("no stamp")?;
        let kept = ProjectStamp::from_value(&stamp.to_value()).ok_or("not kept")?;
        assert_eq!(kept, stamp);
        let mut old = stamp.clone();
        old.modified = SystemTime::UNIX_EPOCH.checked_sub(Duration::from_secs(5));
        let mut kept = ProjectStamp::from_value(&old.to_value()).ok_or("not kept")?;
        assert_eq!(kept.modified, None);
        assert_eq!(
            kept.since(&file),
            SinceStamp::Same,
            "the bytes are the same"
        );
        for not in [
            serde_json::json!(null),
            serde_json::json!({ "size": 10, "modified": null }),
            serde_json::json!({ "size": -1, "modified": null, "hash": "0000000000000000" }),
            serde_json::json!({ "size": 10, "modified": [1, 1_000_000_000_u64], "hash": "0000000000000000" }),
            serde_json::json!({ "size": 10, "modified": [u64::MAX, 0], "hash": "0000000000000000" }),
            serde_json::json!({ "size": 10, "modified": [1], "hash": "0000000000000000" }),
            serde_json::json!({ "size": 10, "modified": null, "hash": "00" }),
            serde_json::json!({ "size": 10, "modified": null, "hash": "+000000000000000" }),
            serde_json::json!({ "size": 10, "modified": null, "hash": "zzzzzzzzzzzzzzzz" }),
        ] {
            assert_eq!(ProjectStamp::from_value(&not), None, "{not}");
        }
        Ok(())
    }
}
