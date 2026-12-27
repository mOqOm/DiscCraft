//! M6.1499: one build at a time writes a disc to a place. Two builds of the same disc folder or image at the same time (the
//! window and `disccraft-cli`, or two of either) took the files away from under each other: the second image build stopped
//! with "the path is not found" of a file of the work folder the first had taken away, and the folder that was written last
//! was the one that stayed. The second now stops at once and says that another build writes there.
//!
//! A build holds a lock on a file of its own for the place in `disccraft-writing` in DiscCraft's temporary folder
//! ([`disccraft_project::temporary_folder`]), named by the place; the system lets go of it when the build's program ends,
//! however it ends, so a build that ended with its program leaves nothing that stops the next one, and the next build
//! takes away the file it left. The window and `disccraft-cli` of a user find the same folder. (Not the system's
//! temporary folder, which on Linux every user shares: another user could make the folder or the files of the locks
//! there first, links among them, and stop the builds or let two of them write at once. The locks are only in a folder
//! of this user's that nobody else can change, not a link, as M6.1222's, and a lock's file is no link either.)
//!
//! M6.1565: a build holds the folder's [`GUARD`] while it takes its lock (and looks for the locks' files left), and while
//! it lets go of its lock; never while it writes, so a build of a place that another build writes to now is still told
//! at once. Before, the look for the files left took each one's lock for a moment, and a build that had just opened the
//! file of its place and took its lock in that moment was told that another build wrote there (the second build of the
//! same place in a test, on a busy PC); and the folder went with the last build that ended, so a build that had made it
//! just then, or opened a file that was being taken away, went on without a lock. The folder stays, with the guard.

use crate::BuildOptions;
use std::fs::{File, TryLockError};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

/// What a build says when another build writes the same disc now.
pub const WRITES_THERE: &str = "another build writes the disc there now";

/// The folder of the locks.
const FOLDER: &str = "disccraft-writing";

/// The file in the locks' folder whose lock a build holds while it takes its own lock, looks for the locks' files left
/// ([`remove_left`]) and lets go of its lock (M6.1565). It stays: one taken away while another build waits for it would
/// let that build and the next hold a guard each.
const GUARD: &str = "guard";

/// How long a build waits for the [`GUARD`] another build holds, at most (it holds it for a moment); then it goes on
/// without it, as before M6.1565.
const GUARD_WAIT: Duration = Duration::from_secs(5);

/// A build's hold on the [`GUARD`] of a locks' folder, until it is dropped.
#[derive(Debug)]
struct Guard(File);

impl Guard {
    /// The hold on the guard of the locks' folder `folder`; `None` when its file cannot be had there (as a lock's,
    /// [`open_lock`]), or another build holds it longer than [`GUARD_WAIT`].
    fn of(folder: &Path) -> Option<Self> {
        let file = open_lock(&folder.join(GUARD))?;
        let since = Instant::now();
        loop {
            match file.try_lock() {
                Ok(()) => return Some(Self(file)),
                Err(TryLockError::WouldBlock) if since.elapsed() < GUARD_WAIT => {
                    std::thread::sleep(Duration::from_millis(1));
                }
                Err(_) => return None,
            }
        }
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// A build's hold on the place it writes its disc to, until it is dropped.
#[derive(Debug)]
pub(crate) struct Writing {
    /// (`None` once it is let go of.)
    file: Option<File>,
    path: PathBuf,
}

impl Writing {
    /// The hold of the build with `options` on where it writes, in the locks' folder of `temporary` ([`locks_folder`]; of
    /// DiscCraft's temporary folder when `None`); `None` when the lock cannot be had there (the build goes on without it).
    ///
    /// # Errors
    ///
    /// When another build holds it: [`WRITES_THERE`] and what to do.
    pub(crate) fn take(
        options: &BuildOptions,
        temporary: Option<&Path>,
    ) -> Result<Option<Self>, String> {
        let temporary =
            temporary.map_or_else(disccraft_project::temporary_folder, Path::to_path_buf);
        let Some(folder) = locks_folder(&temporary) else {
            return Ok(None);
        };
        let path = folder.join(format!("{:016x}.lock", place_key(&options.path)));
        let _guard = Guard::of(&folder);
        let Some(file) = open_lock(&path) else {
            return Ok(None);
        };
        match file.try_lock() {
            Ok(()) => {
                remove_left(&folder, &path);
                Ok(Some(Self {
                    file: Some(file),
                    path,
                }))
            }
            Err(TryLockError::WouldBlock) => Err(format!(
                "{}: {WRITES_THERE}: wait until it ends, or choose another place",
                options.path.display()
            )),
            Err(TryLockError::Error(_)) => Ok(None),
        }
    }
}

impl Drop for Writing {
    fn drop(&mut self) {
        let _guard = self.path.parent().and_then(Guard::of);
        if let Some(file) = self.file.take() {
            // (Taken away while it is held: a build without the guard that opens it now is told, and does not hold a
            // file that is gone. Closed with the guard held, so no other build finds it being taken away.)
            let _ = std::fs::remove_file(&self.path);
            let _ = file.unlock();
            drop(file);
        }
    }
}

/// The folder of the locks in the temporary folder `temporary`, made when it is not there; `None` when it is not a folder
/// of this user's that nobody else can change, or is a link ([`disccraft_project::private_folder`], M6.1222).
fn locks_folder(temporary: &Path) -> Option<PathBuf> {
    let folder = temporary.join(FOLDER);
    disccraft_project::private_folder(&folder).then_some(folder)
}

/// The lock's file `path`, made, or the one there when it is a file of this user's, not a link (M6.1222); `None` when it
/// is neither, or cannot be opened.
fn open_lock(path: &Path) -> Option<File> {
    // (One made anew is never reached through a link: a link there is there already.)
    match File::options().write(true).create_new(true).open(path) {
        Ok(file) => Some(file),
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            disccraft_project::open_own_file(path, File::options().write(true))
        }
        Err(_) => None,
    }
}

/// Takes away the locks' files in `folder` but `own` that no build holds: builds that ended with their program left them.
/// (Only files of this user's, not links.) It holds each one's lock for a moment: with the [`GUARD`] held (M6.1565).
fn remove_left(folder: &Path, own: &Path) {
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.filter_map(Result::ok).take(1_000) {
        let path = entry.path();
        if path == own || path.extension().is_none_or(|extension| extension != "lock") {
            continue;
        }
        let Some(file) = disccraft_project::open_own_file(&path, File::options().write(true))
        else {
            continue;
        };
        if file.try_lock().is_ok() {
            #[cfg(test)]
            ON_LEFT.with(|hook| {
                if let Some(hook) = &*hook.borrow() {
                    hook(&path);
                }
            });
            let _ = std::fs::remove_file(&path);
            let _ = file.unlock();
        }
    }
}

#[cfg(test)]
thread_local! {
    /// What a test does on the thread of a build when it holds the lock of a lock's file left, before it takes it away.
    static ON_LEFT: std::cell::RefCell<Option<Box<dyn Fn(&Path)>>> = const { std::cell::RefCell::new(None) };
}

/// A number of the place `path`, the same however it is named (from the root; on Windows, whatever the case of its letters).
fn place_key(path: &Path) -> u64 {
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut text = absolute
        .to_string_lossy()
        .trim_end_matches(['/', '\\'])
        .to_owned();
    if cfg!(windows) {
        text = text.replace('/', "\\").to_lowercase();
    }
    // FNV-1a.
    text.bytes().fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
        (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
    })
}

#[cfg(test)]
mod tests {
    use super::{
        FOLDER, GUARD, GUARD_WAIT, ON_LEFT, WRITES_THERE, Writing, locks_folder, place_key,
    };
    use crate::{BuildOptions, OutputKind};
    use disccraft_test_support::TempDir;
    use std::error::Error;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, Instant};

    fn options(path: &Path) -> BuildOptions {
        BuildOptions {
            output: OutputKind::Folder,
            path: path.to_path_buf(),
            cache: None,
            audio_language: None,
            project_cache: None,
        }
    }

    /// M6.1499: a second build of the same place stops while the first writes there (also named another way), one of
    /// another place does not, and the place is free again once the first ends; the locks' files go with their builds
    /// (M6.1565: the folder stays with its guard), and a lock's file that a build which ended with its program left
    /// goes with the next build.
    #[test]
    fn one_build_at_a_time_writes_to_a_place() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("writing")?;
        let temporary = dir.join("temporary");
        let locks = locks_folder(&temporary).ok_or("no locks' folder")?;
        let left = locks.join("0123456789abcdef.lock");
        std::fs::write(&left, b"")?;
        let out = dir.join("Disc");
        let first = Writing::take(&options(&out), Some(&temporary))?;
        assert!(!left.exists());
        assert!(first.is_some());
        let again = dir.join("disc").join(".").join("..").join("Disc");
        let second = Writing::take(
            &options(if cfg!(windows) { &again } else { &out }),
            Some(&temporary),
        );
        let error = second.err().unwrap_or_default();
        assert!(
            error.contains(WRITES_THERE) && error.contains("choose another place"),
            "{error}"
        );
        let other = Writing::take(&options(&dir.join("Other")), Some(&temporary))?;
        assert!(other.is_some());
        // (The first's lock is held: it stays.)
        assert!(Writing::take(&options(&out), Some(&temporary)).is_err());
        drop(first);
        assert!(Writing::take(&options(&out), Some(&temporary))?.is_some());
        drop(other);
        assert_eq!(names(&locks)?, [GUARD]);
        Ok(())
    }

    /// The names of what is in the folder `folder`, in order.
    fn names(folder: &Path) -> Result<Vec<String>, Box<dyn Error>> {
        let mut names = std::fs::read_dir(folder)?
            .map(|entry| Ok(entry?.file_name().to_string_lossy().into_owned()))
            .collect::<Result<Vec<_>, std::io::Error>>()?;
        names.sort();
        Ok(names)
    }

    /// M6.1565: a build of a place no other build writes to is not told that one does while another build looks for
    /// the locks' files left. The look holds each file's lock for a moment, and a build that opened the file of its
    /// place then (here one left, as a build that ended with its program leaves it) was told at once that another
    /// build wrote there (in a test that builds a place twice, 2026-12-26). Now the build waits until the look has
    /// ended and has the place; the file left is gone, and the build's own goes with it.
    #[test]
    fn another_builds_look_for_left_locks_does_not_stop_a_build() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("writing-look")?;
        let temporary = dir.join("temporary");
        let locks = locks_folder(&temporary).ok_or("no locks' folder")?;
        let out = dir.join("Disc");
        let left = locks.join(format!("{:016x}.lock", place_key(&out)));
        std::fs::write(&left, b"")?;
        let (looked, look) = std::sync::mpsc::channel::<PathBuf>();
        let (go_on, wait) = std::sync::mpsc::channel::<()>();
        let looking = {
            let (temporary, place) = (temporary.clone(), dir.join("Other"));
            std::thread::spawn(move || {
                ON_LEFT.with(|hook| {
                    *hook.borrow_mut() = Some(Box::new(move |path: &Path| {
                        let _ = looked.send(path.to_path_buf());
                        let _ = wait.recv_timeout(Duration::from_secs(60));
                    }));
                });
                Writing::take(&options(&place), Some(&temporary)).map(|held| held.is_some())
            })
        };
        // (The other build holds the lock of the file left of the place.)
        assert_eq!(look.recv_timeout(Duration::from_secs(60))?, left);
        let building = {
            let (temporary, out) = (temporary.clone(), out.clone());
            std::thread::spawn(move || {
                Writing::take(&options(&out), Some(&temporary)).map(|held| held.is_some())
            })
        };
        let since = Instant::now();
        while !building.is_finished() && since.elapsed() < Duration::from_secs(1) {
            std::thread::sleep(Duration::from_millis(10));
        }
        let early = building.is_finished();
        go_on.send(())?;
        let other = looking.join().map_err(|_| "the look panicked")?;
        let held = building.join().map_err(|_| "the build panicked")?;
        assert_eq!(other, Ok(true));
        assert_eq!(held, Ok(true), "done while the other looked: {early}");
        assert_eq!(names(&locks)?, [GUARD]);
        Ok(())
    }

    /// M6.1565: a guard no build can have does not stop the builds: one whose file is let go of without unlocking it (as by
    /// a program that ends while it holds it) is had again, one that is held on (a program that hangs) is waited for at most
    /// [`GUARD_WAIT`], and one whose file cannot be made or opened (here a folder in its place; also so in a temporary
    /// folder that cannot be written in) is not waited for. The build goes on as before the guard, with its lock; a build
    /// of the same place that writes there now is still told so.
    #[test]
    fn a_guard_that_cannot_be_had_does_not_stop_the_builds() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("writing-guard")?;
        let temporary = dir.join("temporary");
        let locks = locks_folder(&temporary).ok_or("no locks' folder")?;
        let out = dir.join("Disc");
        // (Let go of without unlocking.)
        let guard = std::fs::File::create(locks.join(GUARD))?;
        guard.try_lock()?;
        drop(guard);
        let since = Instant::now();
        assert!(Writing::take(&options(&out), Some(&temporary))?.is_some());
        assert!(since.elapsed() < GUARD_WAIT, "{:?}", since.elapsed());
        // (Held on.)
        let guard = std::fs::File::options()
            .write(true)
            .open(locks.join(GUARD))?;
        guard.try_lock()?;
        let since = Instant::now();
        let held = Writing::take(&options(&out), Some(&temporary))?;
        let waited = since.elapsed();
        assert!(held.is_some());
        assert!(
            waited >= GUARD_WAIT && waited < GUARD_WAIT * 3,
            "{waited:?}"
        );
        let error = Writing::take(&options(&out), Some(&temporary))
            .err()
            .unwrap_or_default();
        assert!(error.contains(WRITES_THERE), "{error}");
        drop(guard);
        drop(held);
        // (A folder in its place.)
        std::fs::remove_file(locks.join(GUARD))?;
        std::fs::create_dir(locks.join(GUARD))?;
        let since = Instant::now();
        let held = Writing::take(&options(&out), Some(&temporary))?;
        assert!(held.is_some());
        assert!(since.elapsed() < GUARD_WAIT, "{:?}", since.elapsed());
        assert!(Writing::take(&options(&out), Some(&temporary)).is_err());
        drop(held);
        assert_eq!(names(&locks)?, [GUARD]);
        Ok(())
    }

    /// M6.1499: the locks are in DiscCraft's temporary folder, in a folder of this user's that nobody else can change:
    /// never right in the system's temporary folder when every user shares it (on Linux `/tmp`), where another user could
    /// make the folder or the files first. A link in place of the folder, and a link or a folder in place of a lock's file,
    /// is not taken: the build goes on without the lock and writes nothing through it. Before, the locks were in the
    /// system's temporary folder, made with what was there, and a lock's file was opened through a link.
    #[test]
    fn the_locks_are_where_nobody_else_can_change_them() -> Result<(), Box<dyn Error>> {
        let temporary = disccraft_project::temporary_folder();
        let folder = locks_folder(&temporary).ok_or("no locks' folder")?;
        assert!(folder.starts_with(&temporary) && disccraft_project::is_private_folder(&folder));
        let system = std::env::temp_dir();
        assert!(
            disccraft_project::is_private_folder(&system) || folder.parent() != Some(&*system),
            "{}",
            folder.display()
        );
        // (Gone unless a build has been there: its guard stays, M6.1565.)
        let _ = std::fs::remove_dir(&folder);

        let dir = TempDir::new("writing-links")?;
        let out = dir.join("Disc");
        let key = format!("{:016x}.lock", place_key(&out));
        let elsewhere = dir.join("elsewhere");
        std::fs::create_dir(&elsewhere)?;
        let linked = dir.join("linked");
        std::fs::create_dir(&linked)?;
        if disccraft_test_support::link_folder(&elsewhere, &linked.join(FOLDER)).is_ok() {
            assert_eq!(locks_folder(&linked), None);
            assert!(Writing::take(&options(&out), Some(&linked))?.is_none());
            assert_eq!(std::fs::read_dir(&elsewhere)?.count(), 0);
        }

        let temporary = dir.join("temporary");
        let locks = locks_folder(&temporary).ok_or("no locks' folder")?;
        std::fs::create_dir(locks.join(&key))?;
        assert!(Writing::take(&options(&out), Some(&temporary))?.is_none());
        std::fs::remove_dir(locks.join(&key))?;
        let other = elsewhere.join("other file");
        std::fs::write(&other, b"not a lock")?;
        // (Windows makes a link to a file only in its developer mode.)
        if disccraft_test_support::link_file(&other, &locks.join(&key)) {
            assert!(Writing::take(&options(&out), Some(&temporary))?.is_none());
            std::fs::remove_file(locks.join(&key))?;
        }
        assert_eq!(std::fs::read(&other)?, b"not a lock");
        assert!(Writing::take(&options(&out), Some(&temporary))?.is_some());
        Ok(())
    }

    /// M6.1499: a locks' folder of this user's that the others may write in is closed before a lock is taken there.
    #[cfg(unix)]
    #[test]
    fn an_open_locks_folder_is_closed() -> Result<(), Box<dyn Error>> {
        use std::os::unix::fs::PermissionsExt as _;
        let dir = TempDir::new("writing-open")?;
        let folder = dir.join(FOLDER);
        std::fs::create_dir(&folder)?;
        std::fs::set_permissions(&folder, std::fs::Permissions::from_mode(0o777))?;
        let held = Writing::take(&options(&dir.join("Disc")), Some(&dir))?;
        assert!(held.is_some());
        let mode = std::fs::symlink_metadata(&folder)?.permissions().mode();
        assert_eq!(mode & 0o777, 0o700);
        Ok(())
    }
}
