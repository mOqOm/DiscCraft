//! A finished file put in its place (M6.1183).
//!
//! What DiscCraft makes (a transcode, a cut of sound, a menu, a disc image, the project itself) is written under a
//! part name beside its own and renamed over that when it is whole, so a file is never seen half written and the
//! one there before stays whole until the new one takes its place. On Windows such a rename is answered "access
//! denied" (os error 5: the file already there is open in another program that did not let it be deleted) or "used
//! by another process" (32 or 33: the part is) while somebody reads one of the two: a virus scanner or the search
//! indexer looking at a new file does, for a moment. The rename is tried again for a few seconds then; a file still
//! held after that is reported as "used by another process" (32), which says what to do (close it, build again),
//! not as a missing right.
//!
//! M6.1189: so are the files written in place, where no part is put (a disc folder's: removed at the start of a build,
//! and written again), and the folders renamed (a project's transcodes moved, a DDP image's layers, a settings file
//! put aside): [`retried`] and [`rename`]. A folder cannot be renamed while any file in it is open, whoever opened it
//! and however.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::Duration;

/// What makes a part file's name its writer's own (M6.1188): the process's ID and a number of the process. Two writers
/// never share a part, also when two DiscCraft programs (the window and `disccraft-cli`) make the same file of one cache
/// at the same time: a number alone was the process's own only.
#[must_use]
pub fn part_tag() -> String {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    let number = NEXT.fetch_add(1, Ordering::Relaxed);
    format!("{}-{number}", std::process::id())
}

/// The part file `path` is written under until it is whole: `<its name>.<`[`part_tag`]`>.part` beside it.
#[must_use]
pub fn part_of(path: &Path) -> PathBuf {
    let mut name = path.file_name().unwrap_or_default().to_os_string();
    name.push(format!(".{}.part", part_tag()));
    path.with_file_name(name)
}

/// The pauses between the tries while a file is held, growing: 3.3 seconds in all.
const PAUSES_MS: [u64; 9] = [10, 20, 40, 80, 160, 320, 640, 1_000, 1_000];

/// Renames `part` over `path`. The file at `path` before, if any, is replaced at once (it stays whole until then).
/// On Windows another program holding one of the two for a moment is waited out (a few seconds at most); one that
/// holds it longer is the error "used by another process" (os error 32). `part` stays where it is on an error:
/// the caller removes it.
///
/// # Errors
///
/// The rename's, but for the hold of another program that lasts, os error 32.
pub fn finish_file(part: &Path, path: &Path) -> io::Result<()> {
    finished(
        part,
        path,
        Keep::Neither,
        &mut std::thread::sleep,
        &pauses(),
    )
}

/// Renames the file or folder `from` to `to` (a file at `to` is replaced), as [`finish_file`] does: another program
/// holding the file, or a file in the folder, for a moment is waited out (M6.1189).
///
/// # Errors
///
/// The rename's, but for the hold of another program that lasts on a file, os error 32.
pub fn rename(from: &Path, to: &Path) -> io::Result<()> {
    finish_file(from, to)
}

/// Runs `change`, which removes the file `path` or writes it in place (or removes the folder `path` and all in it), again
/// while another program holds the file (one in the folder) for a moment, as [`finish_file`] does (M6.1189): a disc
/// folder's files of the last build, removed and written again, which a virus scanner, the search indexer or a player
/// may be reading. A hold that lasts is "used by another process" (os error 32).
///
/// # Errors
///
/// `change`'s, but for the hold of another program that lasts, os error 32.
pub fn retried<T>(path: &Path, mut change: impl FnMut() -> io::Result<T>) -> io::Result<T> {
    retried_with(path, &mut change, &mut std::thread::sleep, &pauses())
}

/// M6.1499: whether the file `path` can be removed now. On Windows another program may hold it so that it cannot be (a
/// player that opened it without letting it be deleted): it is waited out for a few seconds, as [`retried`] does, and a hold
/// that lasts is "used by another process" (os error 32). Before a build takes away the disc it made before, every file of
/// it is asked this first, so that a file held does not leave half of that disc. Elsewhere a file is removed whoever has it
/// open; one that is not there can be.
///
/// # Errors
///
/// The hold that lasts, and what else keeps the file from being opened to be deleted.
pub fn removable(path: &Path) -> io::Result<()> {
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        /// The right to delete it, and the sharing of reading, writing and deleting with whoever has it open.
        const DELETE: u32 = 0x0001_0000;
        const SHARE_ALL: u32 = 0x7;
        let opened = retried(path, || {
            fs::OpenOptions::new()
                .access_mode(DELETE)
                .share_mode(SHARE_ALL)
                .open(path)
                .map(drop)
        });
        match opened {
            Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
            other => other,
        }
    }
    #[cfg(not(windows))]
    {
        let _ = path;
        Ok(())
    }
}

/// M6.1502: how long a file that its program may still have open is kept where whether one has it open cannot be told
/// ([`left_by_its_writer`] on Linux and macOS): a day.
const KEPT_A_DAY: Duration = Duration::from_secs(24 * 60 * 60);

/// M6.1502: whether the file `path`, one that a writer makes under another name before it puts it in place (a [`part_of`]
/// file, a project's temporary file), was left there by a writer that ended with its program (killed, a power cut): it
/// is a file of this user's, not a link (M6.1222), that has not changed for `left` and that no program has open (a writer
/// that is still at it has its file open, or puts it in place within seconds after it lets it go). Where whether a
/// program has it open cannot be told (Linux, macOS), it must not have changed for a day.
#[must_use]
pub fn left_by_its_writer(path: &Path, left: Duration) -> bool {
    let Ok(metadata) = fs::symlink_metadata(path) else {
        return false;
    };
    let age = metadata
        .modified()
        .ok()
        .and_then(|modified| std::time::SystemTime::now().duration_since(modified).ok());
    let wait = if cfg!(windows) {
        left
    } else {
        left.max(KEPT_A_DAY)
    };
    metadata.is_file() && age.is_some_and(|age| age >= wait) && nobody_has_open(path)
}

/// Whether `path` is a file of this user's, not a link, that no program has open: on Windows it opens shared with nobody
/// (elsewhere that is not asked).
fn nobody_has_open(path: &Path) -> bool {
    let mut options = fs::OpenOptions::new();
    let _ = options.read(true);
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt as _;
        let _ = options.share_mode(0);
    }
    crate::open_own_file(path, &options).is_some()
}

/// [`retried`], waiting with `wait` for each of `pauses` while the file is held.
fn retried_with<T>(
    path: &Path,
    change: &mut dyn FnMut() -> io::Result<T>,
    wait: &mut dyn FnMut(Duration),
    pauses: &[Duration],
) -> io::Result<T> {
    let mut pauses = pauses.iter();
    loop {
        let error = match change() {
            Ok(done) => return Ok(done),
            Err(error) => error,
        };
        if !held_for_now(&error, path) {
            return Err(error);
        }
        match pauses.next() {
            Some(pause) => wait(*pause),
            None => return Err(still_held(error, path, path)),
        }
    }
}

/// [`finish_file`] for a file named after what it is made from (a cache's), so that one already at `path` (made by
/// another job of the build meanwhile, from the same input) is as good as `part`: that one is kept and `part` is
/// removed. `part` is removed on an error too.
///
/// # Errors
///
/// As [`finish_file`]: when neither file is at `path` afterwards.
pub fn finish_cached(part: &Path, path: &Path) -> io::Result<()> {
    let result = finished(part, path, Keep::There, &mut std::thread::sleep, &pauses());
    if result.is_err() {
        let _ = fs::remove_file(part);
    }
    result
}

/// Which file a rename keeps when one is already at its name.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Keep {
    /// The new one replaces it.
    Neither,
    /// The one there stays, and the part is removed.
    There,
}

fn pauses() -> Vec<Duration> {
    PAUSES_MS.into_iter().map(Duration::from_millis).collect()
}

/// [`finish_file`] and [`finish_cached`], waiting with `wait` for each of `pauses` while a file is held.
fn finished(
    part: &Path,
    path: &Path,
    keep: Keep,
    wait: &mut dyn FnMut(Duration),
    pauses: &[Duration],
) -> io::Result<()> {
    let kept_there = || {
        let there = keep == Keep::There && path.is_file();
        if there {
            let _ = fs::remove_file(part);
        }
        there
    };
    if kept_there() {
        return Ok(());
    }
    let mut pauses = pauses.iter();
    loop {
        let Err(error) = fs::rename(part, path) else {
            return Ok(());
        };
        // Made meanwhile by another job (and perhaps read by somebody already, which is why it could not be
        // replaced).
        if kept_there() {
            return Ok(());
        }
        if !held_for_now(&error, path) && !folder_held(&error, part, path) {
            return Err(error);
        }
        match pauses.next() {
            Some(pause) => wait(*pause),
            None => return Err(still_held(error, part, path)),
        }
    }
}

/// Whether the `error` of a change of `path` (a rename over it, its removal, its writing) is what Windows answers while
/// another program has it (or the part) open for a moment: access denied (5) for the file to be replaced (or written: one
/// removed while it was open is there until it is let go), a sharing violation (32) or a lock (33). Never elsewhere:
/// there a file is not refused for being open.
#[cfg(windows)]
fn held_for_now(error: &io::Error, path: &Path) -> bool {
    match error.raw_os_error() {
        Some(32 | 33) => true,
        // Also the answer for a folder or a read-only file at `path`, which no wait changes, and (M6.1189) for a folder
        // that may not be written to, where there is no file at `path`.
        Some(5) => match fs::metadata(path) {
            Ok(data) => !data.is_dir() && !data.permissions().readonly(),
            Err(error) => error.kind() != io::ErrorKind::NotFound,
        },
        _ => false,
    }
}

#[cfg(not(windows))]
fn held_for_now(_error: &io::Error, _path: &Path) -> bool {
    false
}

/// Whether the `error` of renaming the folder `from` to `to` is what Windows answers while a file in it is open (M6.1189):
/// access denied (5), with nothing at `to`.
#[cfg(windows)]
fn folder_held(error: &io::Error, from: &Path, to: &Path) -> bool {
    error.raw_os_error() == Some(5)
        && from.is_dir()
        && fs::symlink_metadata(to).is_err_and(|error| error.kind() == io::ErrorKind::NotFound)
}

#[cfg(not(windows))]
fn folder_held(_error: &io::Error, _from: &Path, _to: &Path) -> bool {
    false
}

/// The error for a rename refused until the last try: "used by another process" (32) when another program still
/// holds one of the two files, else the last answer.
#[cfg(windows)]
fn still_held(error: io::Error, part: &Path, path: &Path) -> io::Error {
    if in_use(path) || in_use(part) {
        io::Error::from_raw_os_error(32)
    } else {
        error
    }
}

#[cfg(not(windows))]
fn still_held(error: io::Error, _part: &Path, _path: &Path) -> io::Error {
    error
}

/// Whether another program has `path` open without letting it be deleted (renamed over): opening it to delete it,
/// sharing everything, is then refused as a sharing violation.
#[cfg(windows)]
fn in_use(path: &Path) -> bool {
    use std::os::windows::fs::OpenOptionsExt as _;
    // DELETE access (winnt.h), and FILE_SHARE_READ | FILE_SHARE_WRITE | FILE_SHARE_DELETE.
    const DELETE: u32 = 0x0001_0000;
    const SHARE_ALL: u32 = 0x7;
    fs::OpenOptions::new()
        .access_mode(DELETE)
        .share_mode(SHARE_ALL)
        .open(path)
        .err()
        .and_then(|error| error.raw_os_error())
        == Some(32)
}

#[cfg(test)]
mod tests {
    use super::*;
    use disccraft_test_support::TempDir;
    #[cfg(windows)]
    use disccraft_test_support::{
        LONGEST_WAIT,
        held::{Held, hold, share},
    };
    use std::error::Error;

    /// A part and the file it is to replace, in `dir`.
    fn files(
        dir: &Path,
        old: bool,
    ) -> Result<(std::path::PathBuf, std::path::PathBuf), Box<dyn Error>> {
        let (part, path) = (dir.join("made.wav.part"), dir.join("made.wav"));
        fs::write(&part, b"new")?;
        if old {
            fs::write(&path, b"old")?;
        }
        Ok((part, path))
    }

    /// M6.1188: a part's name says which process writes it, and is not used twice.
    #[test]
    fn a_part_is_its_writers_own() {
        let process = format!("{}-", std::process::id());
        let (one, two) = (part_tag(), part_tag());
        assert!(
            one.starts_with(&process) && two.starts_with(&process),
            "{one} {two}"
        );
        assert_ne!(one, two);
        let part = part_of(Path::new("cache").join("made.wav").as_path());
        let name = part
            .file_name()
            .and_then(|name| name.to_str())
            .unwrap_or_default();
        assert!(name.starts_with(&format!("made.wav.{process}")), "{name}");
        assert!(
            name.ends_with(".part") && part.parent() == Some(Path::new("cache")),
            "{name}"
        );
    }

    #[test]
    fn a_finished_file_replaces_the_one_there() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("finish-replaces")?;
        let (part, path) = files(&dir, true)?;
        finish_file(&part, &path)?;
        assert_eq!(fs::read(&path)?, b"new");
        assert!(!part.exists());
        // And one put where none was.
        let (part, path) = files(&dir, false)?;
        fs::remove_file(&path)?;
        finish_file(&part, &path)?;
        assert_eq!(fs::read(&path)?, b"new");
        Ok(())
    }

    #[test]
    fn a_cached_file_made_meanwhile_is_kept() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("finish-keeps")?;
        let (part, path) = files(&dir, true)?;
        finish_cached(&part, &path)?;
        assert_eq!(fs::read(&path)?, b"old");
        assert!(!part.exists());
        Ok(())
    }

    /// A rename that fails for good (here its folder is missing) is not tried again, and a cache's part is removed.
    #[test]
    fn a_lasting_failure_is_not_waited_out() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("finish-lasting")?;
        let (part, _) = files(&dir, false)?;
        let path = dir.join("missing").join("made.wav");
        let mut waits = 0;
        let pauses = pauses();
        let result = finished(&part, &path, Keep::Neither, &mut |_| waits += 1, &pauses);
        assert!(result.is_err());
        assert_eq!(waits, 0);
        assert!(part.exists());
        assert!(finish_cached(&part, &path).is_err());
        assert!(!part.exists());
        Ok(())
    }

    /// A wait that lets `held` go at its first pause (the other program is done with the file after a moment), then
    /// pauses, counting the pauses in `waits`. M6.1369: the file was held for 300 ms, which on a busy machine had passed
    /// before the plain change was tried, or had not ended before the tries did.
    #[cfg(windows)]
    fn letting_go<'a>(
        held: &'a mut Option<Held>,
        waits: &'a mut usize,
    ) -> impl FnMut(Duration) + 'a {
        move |pause| {
            *waits += 1;
            if let Some(held) = held.take() {
                held.release();
            }
            std::thread::sleep(pause);
        }
    }

    /// A file being replaced that another program reads for a moment (as a virus scanner opens a new file, sharing
    /// reading and writing, not deleting): Windows refuses the rename (access denied, the error a build ended with), and
    /// it is tried again until the file is let go.
    #[cfg(windows)]
    #[test]
    fn a_file_held_for_a_moment_is_replaced_when_let_go() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("finish-held-moment")?;
        let (part, path) = files(&dir, true)?;
        let mut held = Some(hold(&path, share::READ_WRITE, LONGEST_WAIT)?);
        assert_eq!(
            fs::rename(&part, &path)
                .err()
                .and_then(|error| error.raw_os_error()),
            Some(5)
        );
        let mut waits = 0;
        finished(
            &part,
            &path,
            Keep::Neither,
            &mut letting_go(&mut held, &mut waits),
            &pauses(),
        )?;
        assert!(waits >= 1);
        assert_eq!(fs::read(&path)?, b"new");
        assert!(!part.exists());
        Ok(())
    }

    /// So is a part held for a moment (a sharing violation).
    #[cfg(windows)]
    #[test]
    fn a_part_held_for_a_moment_is_put_in_place_when_let_go() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("finish-part-held")?;
        let (part, path) = files(&dir, false)?;
        let mut held = Some(hold(&part, share::READ_WRITE, LONGEST_WAIT)?);
        assert_eq!(
            fs::rename(&part, &path)
                .err()
                .and_then(|error| error.raw_os_error()),
            Some(32)
        );
        let mut waits = 0;
        finished(
            &part,
            &path,
            Keep::There,
            &mut letting_go(&mut held, &mut waits),
            &pauses(),
        )?;
        assert!(waits >= 1);
        assert_eq!(fs::read(&path)?, b"new");
        Ok(())
    }

    /// A file held for longer than the tries take: the error says that another program uses it (32, the build's
    /// failure says to close it), not that DiscCraft may not write there (5); the old file is whole.
    #[cfg(windows)]
    #[test]
    fn a_file_held_for_long_is_reported_in_use() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("finish-held-long")?;
        let (part, path) = files(&dir, true)?;
        let held = hold(&path, share::READ_WRITE, LONGEST_WAIT)?;
        let mut waits = 0;
        let pauses = pauses();
        let result = finished(&part, &path, Keep::Neither, &mut |_| waits += 1, &pauses);
        held.release();
        assert_eq!(
            result.err().and_then(|error| error.raw_os_error()),
            Some(32)
        );
        assert_eq!(waits, PAUSES_MS.len());
        assert_eq!(fs::read(&path)?, b"old");
        assert!(part.exists());
        Ok(())
    }

    /// Two jobs of a build made the same cut of sound at once, and the second's rename found the first's file read
    /// by somebody: the first's is kept, at once.
    #[cfg(windows)]
    #[test]
    fn a_cached_file_made_meanwhile_and_held_is_kept_at_once() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("finish-cached-held")?;
        let (part, path) = files(&dir, true)?;
        let held = hold(&path, share::READ_WRITE, LONGEST_WAIT)?;
        let mut waits = 0;
        let pauses = pauses();
        let result = finished(&part, &path, Keep::There, &mut |_| waits += 1, &pauses);
        held.release();
        result?;
        assert_eq!(waits, 0);
        assert_eq!(fs::read(&path)?, b"old");
        assert!(!part.exists());
        Ok(())
    }

    /// M6.1189: a file of the last build that another program reads for a moment is removed, and one it reads sharing
    /// reading only is written, once it lets go. Plain, both are refused as used by another process (32).
    #[cfg(windows)]
    #[test]
    fn a_file_held_for_a_moment_is_removed_or_written_when_let_go() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("retried-held")?;
        let path = dir.join("VTS_01_1.VOB");
        let refused = |result: io::Result<()>| result.err().and_then(|error| error.raw_os_error());
        fs::write(&path, b"old")?;
        let mut held = Some(hold(&path, share::READ_WRITE, LONGEST_WAIT)?);
        assert_eq!(refused(fs::remove_file(&path)), Some(32));
        let mut waits = 0;
        retried_with(
            &path,
            &mut || fs::remove_file(&path),
            &mut letting_go(&mut held, &mut waits),
            &pauses(),
        )?;
        assert!(waits >= 1);
        assert!(!path.exists());
        fs::write(&path, b"old")?;
        let mut held = Some(hold(&path, share::READ, LONGEST_WAIT)?);
        assert_eq!(refused(fs::write(&path, b"new")), Some(32));
        let mut waits = 0;
        retried_with(
            &path,
            &mut || fs::write(&path, b"new"),
            &mut letting_go(&mut held, &mut waits),
            &pauses(),
        )?;
        assert!(waits >= 1);
        assert_eq!(fs::read(&path)?, b"new");
        Ok(())
    }

    /// M6.1189: a folder with a file in it that another program reads for a moment (however it shares it) is renamed,
    /// and removed with all that is in it, once it lets go. Plain, the rename is refused as access denied (5), the
    /// removal as used by another process (32).
    #[cfg(windows)]
    #[test]
    fn a_folder_with_a_file_held_for_a_moment_is_renamed_and_removed() -> Result<(), Box<dyn Error>>
    {
        const SHARE_ALL: u32 = 0x7;
        let dir = TempDir::new("folder-held")?;
        let (from, to) = (dir.join("old.cache"), dir.join("new.cache"));
        let refused = |result: io::Result<()>| result.err().and_then(|error| error.raw_os_error());
        fs::create_dir_all(from.join("inside"))?;
        fs::write(from.join("inside").join("made.m2v"), b"made")?;
        let inside = from.join("inside").join("made.m2v");
        let mut held = Some(hold(&inside, SHARE_ALL, LONGEST_WAIT)?);
        assert_eq!(refused(fs::rename(&from, &to)), Some(5));
        let mut waits = 0;
        finished(
            &from,
            &to,
            Keep::Neither,
            &mut letting_go(&mut held, &mut waits),
            &pauses(),
        )?;
        assert!(waits >= 1);
        assert_eq!(fs::read(to.join("inside").join("made.m2v"))?, b"made");
        assert!(!from.exists());
        let inside = to.join("inside").join("made.m2v");
        let mut held = Some(hold(&inside, share::READ_WRITE, LONGEST_WAIT)?);
        assert_eq!(refused(fs::remove_dir_all(&to)), Some(32));
        let mut waits = 0;
        retried_with(
            &to,
            &mut || fs::remove_dir_all(&to),
            &mut letting_go(&mut held, &mut waits),
            &pauses(),
        )?;
        assert!(waits >= 1);
        assert!(!to.exists());
        Ok(())
    }

    /// M6.1189: what no wait changes is not waited for: a folder renamed over another that has files, access denied
    /// where there is no file (a folder that may not be written to).
    #[test]
    fn what_no_wait_changes_is_not_waited_for() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("retried-lasting")?;
        let (from, to) = (dir.join("from"), dir.join("to"));
        fs::create_dir_all(from.join("inside"))?;
        fs::create_dir_all(to.join("inside"))?;
        let mut waits = 0;
        let pauses = pauses();
        assert!(finished(&from, &to, Keep::Neither, &mut |_| waits += 1, &pauses).is_err());
        let missing = dir.join("missing");
        let mut refused = || Err::<(), _>(io::Error::from_raw_os_error(5));
        let result = retried_with(&missing, &mut refused, &mut |_| waits += 1, &pauses);
        assert_eq!(result.err().and_then(|error| error.raw_os_error()), Some(5));
        assert_eq!(waits, 0);
        assert!(from.is_dir() && to.join("inside").is_dir());
        Ok(())
    }

    /// A read-only file or a folder at the name is not waited for: no wait lets it be replaced.
    #[cfg(windows)]
    #[test]
    fn a_read_only_file_or_a_folder_is_not_waited_for() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("finish-read-only")?;
        let (part, path) = files(&dir, true)?;
        let mut permissions = fs::metadata(&path)?.permissions();
        permissions.set_readonly(true);
        fs::set_permissions(&path, permissions.clone())?;
        let mut waits = 0;
        let pauses = pauses();
        let result = finished(&part, &path, Keep::Neither, &mut |_| waits += 1, &pauses);
        #[expect(
            clippy::permissions_set_readonly_false,
            reason = "a test file DiscCraft made"
        )]
        permissions.set_readonly(false);
        fs::set_permissions(&path, permissions)?;
        assert_eq!(result.err().and_then(|error| error.raw_os_error()), Some(5));
        let folder = dir.join("folder");
        fs::create_dir(&folder)?;
        let result = finished(&part, &folder, Keep::Neither, &mut |_| waits += 1, &pauses);
        assert!(result.is_err());
        assert_eq!(waits, 0);
        Ok(())
    }
}
