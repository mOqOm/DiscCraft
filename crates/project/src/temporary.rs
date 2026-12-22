//! Where DiscCraft keeps the files it needs for a while (M6.1068), and whether a folder or file there is this user's
//! own (M6.1222: DiscCraft clears away only what is in folders of its user's, and never through a link).

use std::fs::{File, Metadata, OpenOptions};
use std::path::{Path, PathBuf};

/// The temporary folder DiscCraft uses. On Windows the system's (each user has one of their own). On Linux and macOS a
/// folder of this user's that nobody else can change: the system's ([`lasting`] on Linux) when it is that, else
/// `disccraft-<user number>` in it, closed to the others. Every user of the computer has the same system folder there,
/// and DiscCraft's folders in it have fixed names, so the second user could write nothing into the first one's.
///
/// M6.1222: when somebody else has that name already (or it is a link), `disccraft/temporary` in the user's cache
/// folder ([`cache_home`]); never the folder every user shares, where another user could read and change the files,
/// or leave folders of his for DiscCraft to clear away. With none of these, [`NOWHERE`]: writing there fails.
#[must_use]
pub fn temporary_folder() -> PathBuf {
    #[cfg(unix)]
    {
        #[cfg(target_os = "linux")]
        let system = lasting(std::env::var_os("TMPDIR"));
        #[cfg(not(target_os = "linux"))]
        let system = Some(std::env::temp_dir());
        let cache = cache_home(std::env::var_os("XDG_CACHE_HOME"), std::env::var_os("HOME"));
        chosen(system.as_deref(), cache.as_deref())
    }
    #[cfg(not(unix))]
    {
        std::env::temp_dir()
    }
}

/// The folder Linux has for temporary files that may be large and outlive a restart: `TMPDIR`'s (`named`) when it is
/// set, else `/var/tmp`. Many systems keep `/tmp` in memory (`file-hierarchy(7)`): the sound of a long SoundCraft session
/// took as much of the memory as the file is large, and a render of hours was gone with the next start.
#[cfg(target_os = "linux")]
fn lasting(named: Option<std::ffi::OsString>) -> Option<PathBuf> {
    let named = named.map(PathBuf::from).filter(|folder| folder.is_dir());
    named.or_else(|| Some(PathBuf::from("/var/tmp")).filter(|folder| folder.is_dir()))
}

/// What [`temporary_folder`] gives when this user has no folder of its own for the files: a path in a device, where no
/// folder can be made, so that writing there fails with an error instead of going where others can change it.
#[cfg(unix)]
const NOWHERE: &str = "/dev/null/disccraft";

/// The folder of [`temporary_folder`] for the system's temporary folder `system` and the user's cache folder `cache`.
#[cfg(unix)]
fn chosen(system: Option<&Path>, cache: Option<&Path>) -> PathBuf {
    system
        .and_then(own_folder)
        .or_else(|| cache.and_then(cache_folder))
        .unwrap_or_else(|| PathBuf::from(NOWHERE))
}

/// `shared` itself when it is this user's and closed to the others, else `disccraft-<user number>` in it, made when it
/// is not there. `None` when that cannot be made, is somebody else's, is a link, or others may write in it.
#[cfg(unix)]
fn own_folder(shared: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::DirBuilderExt as _;
    // (The folder the system or the user names may be reached through a link of theirs.)
    let found = std::fs::metadata(shared).ok()?;
    if found.is_dir() && own(&found) && closed(&found) {
        return Some(shared.to_path_buf());
    }
    let own = shared.join(format!("disccraft-{}", user()));
    // One that is there already is as good, when it is this user's and closed: the check follows no link.
    let _ = std::fs::DirBuilder::new().mode(0o700).create(&own);
    is_private_folder(&own).then_some(own)
}

/// `disccraft/temporary` in the user's cache folder `cache`, made closed to the others when it is not there; `None` when
/// it cannot be made, or is not [`is_private_folder`].
#[cfg(unix)]
fn cache_folder(cache: &Path) -> Option<PathBuf> {
    use std::os::unix::fs::DirBuilderExt as _;
    let own = cache.join("disccraft").join("temporary");
    let _ = std::fs::DirBuilder::new()
        .recursive(true)
        .mode(0o700)
        .create(&own);
    is_private_folder(&own).then_some(own)
}

/// The user's cache folder of the XDG Base Directory Specification: `$XDG_CACHE_HOME`, and `.cache` in the home folder
/// when that is not set or not a whole path (as DiscCraft finds its settings folder, M6.971).
#[cfg(unix)]
fn cache_home(
    cache_home: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
) -> Option<PathBuf> {
    let whole = |path: Option<std::ffi::OsString>| {
        path.map(PathBuf::from).filter(|path| path.is_absolute())
    };
    whole(cache_home).or_else(|| whole(home).map(|home| home.join(".cache")))
}

/// Whether `folder` is a folder of this user's that nobody else can change, not a link to one (M6.1222): on Linux and
/// macOS the user DiscCraft runs as owns it, and neither its group nor the others may write in it; on Windows (whose
/// temporary folder is the user's own) it is no link, junction or other reparse point.
#[must_use]
pub fn is_private_folder(folder: &Path) -> bool {
    std::fs::symlink_metadata(folder)
        .is_ok_and(|found| found.is_dir() && own(&found) && closed(&found))
}

/// Whether `folder` is a folder of this user's, not a link to one, as [`is_private_folder`] but others may be allowed
/// to write in it.
#[must_use]
pub fn is_own_folder(folder: &Path) -> bool {
    std::fs::symlink_metadata(folder).is_ok_and(|found| found.is_dir() && own(&found))
}

/// Makes `folder` (and the folders it is in) when it is not there, closed to the others, and closes it when it is this
/// user's but open to the others (as an older DiscCraft could leave it); whether it is [`is_private_folder`] then.
pub fn private_folder(folder: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt as _, PermissionsExt as _};
        let _ = std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(folder);
        if is_own_folder(folder) && !is_private_folder(folder) {
            let _ = std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700));
        }
    }
    #[cfg(not(unix))]
    {
        let _ = std::fs::create_dir_all(folder);
    }
    is_private_folder(folder)
}

/// Makes the folder `folder`, closed to the others (on Linux and macOS only its owner may go into it); an error when
/// it is there already, as [`std::fs::create_dir`].
///
/// # Errors
///
/// When the folder cannot be made, or is there already.
pub fn create_private_dir(folder: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt as _;
        std::fs::DirBuilder::new().mode(0o700).create(folder)
    }
    #[cfg(not(unix))]
    {
        std::fs::create_dir(folder)
    }
}

/// Opens the file `path` with `options` when it is a file of this user's, not a link to another one (M6.1222); `None`
/// when it is not, or cannot be opened. On Linux and macOS the file opened must be the one looked at, so that a link
/// put in its place in between is not followed.
#[must_use]
pub fn open_own_file(path: &Path, options: &OpenOptions) -> Option<File> {
    let before = std::fs::symlink_metadata(path).ok()?;
    if !before.is_file() || !own(&before) {
        return None;
    }
    let file = options.open(path).ok()?;
    let after = file.metadata().ok()?;
    same_file(&before, &after).then_some(file)
}

/// The user DiscCraft runs as.
#[cfg(unix)]
fn user() -> u32 {
    rustix::process::geteuid().as_raw()
}

/// Whether what `found` (not followed if it is a link) describes is this user's: its owner on Linux and macOS. On
/// Windows, whose folders of a user's temporary folder are closed to the others, it must not be a link, junction or
/// other reparse point.
#[cfg(unix)]
fn own(found: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    !found.file_type().is_symlink() && found.uid() == user()
}

#[cfg(windows)]
fn own(found: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt as _;
    /// `FILE_ATTRIBUTE_REPARSE_POINT`: a link, a junction or another reparse point.
    const REPARSE_POINT: u32 = 0x400;
    !found.file_type().is_symlink() && found.file_attributes() & REPARSE_POINT == 0
}

#[cfg(not(any(unix, windows)))]
fn own(found: &Metadata) -> bool {
    !found.file_type().is_symlink()
}

/// Whether neither the group nor the others may write in what `found` describes (on Linux and macOS).
#[cfg(unix)]
fn closed(found: &Metadata) -> bool {
    use std::os::unix::fs::PermissionsExt as _;
    found.permissions().mode() & 0o022 == 0
}

#[cfg(not(unix))]
fn closed(_found: &Metadata) -> bool {
    true
}

/// Whether the file opened (`after`) is the one looked at before (`before`).
#[cfg(unix)]
fn same_file(before: &Metadata, after: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt as _;
    after.is_file() && before.dev() == after.dev() && before.ino() == after.ino()
}

#[cfg(not(unix))]
fn same_file(_before: &Metadata, after: &Metadata) -> bool {
    after.is_file()
}

#[cfg(test)]
mod tests {
    use super::{create_private_dir, is_own_folder, is_private_folder, open_own_file};
    use std::fs::OpenOptions;

    /// M6.1222: a link to a folder of this user's (on Windows a junction), or to a file, is not taken for the folder or
    /// the file itself, so nothing is read or cleared away through it.
    #[test]
    fn a_link_is_not_an_own_folder() -> Result<(), Box<dyn std::error::Error>> {
        let dir = disccraft_test_support::TempDir::new("own-folder-link")?;
        let real = dir.join("real");
        create_private_dir(&real)?;
        assert!(create_private_dir(&real).is_err(), "there already");
        let file = real.join("files.txt");
        std::fs::write(&file, "making\tsubtitles/a.srt\n")?;
        assert!(is_own_folder(&real) && is_private_folder(&real));
        assert!(!is_own_folder(&file) && !is_own_folder(&dir.join("not there")));
        let opened = open_own_file(&file, OpenOptions::new().read(true).append(true));
        assert!(opened.is_some());
        assert!(open_own_file(&real, OpenOptions::new().read(true)).is_none());
        let link = dir.join("link");
        if disccraft_test_support::link_folder(&real, &link).is_err() {
            // (The system lets this test make no link.)
            return Ok(());
        }
        assert!(
            link.join("files.txt").is_file(),
            "the link leads to the folder"
        );
        assert!(!is_own_folder(&link) && !is_private_folder(&link));
        let linked = dir.join("linked.txt");
        // (Windows makes a link to a file only in its developer mode.)
        if disccraft_test_support::link_file(&file, &linked) {
            assert!(std::fs::read(&linked).is_ok_and(|text| text.starts_with(b"making")));
            assert!(open_own_file(&linked, OpenOptions::new().read(true)).is_none());
        }
        Ok(())
    }
}

#[cfg(all(test, unix))]
mod unix_tests {
    use super::{
        NOWHERE, cache_folder, cache_home, chosen, is_own_folder, is_private_folder, open_own_file,
        own_folder, private_folder, user,
    };
    use std::fs::{OpenOptions, Permissions};
    use std::os::unix::fs::{MetadataExt as _, PermissionsExt as _, symlink};
    use std::path::Path;

    fn mode(path: &Path) -> std::io::Result<u32> {
        Ok(std::fs::symlink_metadata(path)?.mode() & 0o7777)
    }

    /// A folder of the test's that every user may write in, as `/tmp` and `/var/tmp` are.
    fn shared(dir: &Path) -> std::io::Result<std::path::PathBuf> {
        let shared = dir.join("shared");
        std::fs::create_dir(&shared)?;
        std::fs::set_permissions(&shared, Permissions::from_mode(0o1777))?;
        Ok(shared)
    }

    /// M6.1068: in a folder of everybody's, DiscCraft's files go into one of this user's, closed to the others; a
    /// temporary folder that is the user's own and closed is used as it is. M6.1222: one of the user's that the group
    /// may write in is not.
    #[test]
    fn each_user_has_a_temporary_folder() -> Result<(), Box<dyn std::error::Error>> {
        let dir = disccraft_test_support::TempDir::new("own-temporary")?;
        std::fs::set_permissions(&dir, Permissions::from_mode(0o700))?;
        assert_eq!(own_folder(&dir).as_deref(), Some(&*dir));
        let shared = shared(&dir)?;
        let own = own_folder(&shared).ok_or("no folder")?;
        assert_eq!(own, shared.join(format!("disccraft-{}", user())));
        assert_eq!(mode(&own)?, 0o700);
        assert_eq!(std::fs::metadata(&own)?.uid(), user());
        assert_eq!(own_folder(&shared), Some(own.clone()), "there already");
        let group = dir.join("group");
        std::fs::create_dir(&group)?;
        std::fs::set_permissions(&group, Permissions::from_mode(0o775))?;
        assert_eq!(
            own_folder(&group),
            Some(group.join(format!("disccraft-{}", user())))
        );
        Ok(())
    }

    /// M6.1222: when another user has made `disccraft-<user number>` in the shared temporary folder (here a link to a
    /// folder of this user's, or a folder others may write in), DiscCraft takes a folder of the user's cache folder,
    /// and without one a path where nothing can be written: never the shared folder, nor the system's temporary one.
    #[test]
    fn a_folder_others_made_is_never_used() -> Result<(), Box<dyn std::error::Error>> {
        let dir = disccraft_test_support::TempDir::new("taken-temporary")?;
        let shared = shared(&dir)?;
        let own = shared.join(format!("disccraft-{}", user()));
        let elsewhere = dir.join("elsewhere");
        std::fs::create_dir(&elsewhere)?;
        std::fs::set_permissions(&elsewhere, Permissions::from_mode(0o700))?;
        symlink(&elsewhere, &own)?;
        assert_eq!(own_folder(&shared), None);
        let cache = dir.join("cache");
        let folder = chosen(Some(&shared), Some(&cache));
        assert_eq!(folder, cache.join("disccraft").join("temporary"));
        assert_eq!(mode(&folder)?, 0o700);
        assert_eq!(chosen(Some(&shared), None), Path::new(NOWHERE));
        assert!(std::fs::create_dir_all(Path::new(NOWHERE).join("DiscCraft")).is_err());
        assert_eq!(chosen(None, None), Path::new(NOWHERE));

        // A folder of this user's under that name, but open to the others.
        std::fs::remove_file(&own)?;
        std::fs::create_dir(&own)?;
        std::fs::set_permissions(&own, Permissions::from_mode(0o777))?;
        assert_eq!(own_folder(&shared), None);
        for folder in [
            chosen(Some(&shared), Some(&cache)),
            chosen(Some(&shared), None),
        ] {
            assert!(!folder.starts_with(&shared) && folder != std::env::temp_dir());
        }
        // A cache folder that is a link is not taken either.
        let linked = dir.join("linked cache");
        std::fs::create_dir_all(linked.join("disccraft"))?;
        symlink(&elsewhere, linked.join("disccraft").join("temporary"))?;
        assert_eq!(cache_folder(&linked), None);
        Ok(())
    }

    /// M6.1222: the cache folder is `$XDG_CACHE_HOME` as a whole path, else `.cache` in the home folder.
    #[test]
    fn the_cache_folder_is_the_users() {
        let home = Some("/home/someone".into());
        let cache = |named: Option<&str>| cache_home(named.map(Into::into), home.clone());
        assert_eq!(cache(Some("/c")).as_deref(), Some(Path::new("/c")));
        let dot = Path::new("/home/someone/.cache");
        for named in [None, Some(""), Some("relative")] {
            assert_eq!(cache(named).as_deref(), Some(dot));
        }
        assert_eq!(cache_home(None, Some("relative".into())), None);
        assert_eq!(cache_home(None, None), None);
    }

    /// M6.1222: what the clean-up takes from is checked for its owner, its mode and links: a folder others may write in
    /// is closed when it is this user's, and a link to a file of the user's is not opened.
    #[test]
    fn folders_and_lists_are_checked() -> Result<(), Box<dyn std::error::Error>> {
        let dir = disccraft_test_support::TempDir::new("private-folder")?;
        let open = dir.join("open");
        std::fs::create_dir(&open)?;
        std::fs::set_permissions(&open, Permissions::from_mode(0o777))?;
        assert!(is_own_folder(&open) && !is_private_folder(&open));
        assert!(private_folder(&open));
        assert_eq!(mode(&open)?, 0o700);
        let made = dir.join("made").join("DiscCraft");
        assert!(private_folder(&made));
        assert_eq!(mode(&made)?, 0o700);

        let list = open.join("files.txt");
        std::fs::write(&list, "making\tsubtitles/a\n")?;
        let link = open.join("linked.txt");
        symlink(&list, &link)?;
        let options = OpenOptions::new().read(true).append(true).clone();
        assert!(open_own_file(&list, &options).is_some());
        assert!(open_own_file(&link, &options).is_none());
        let folder_link = dir.join("folder link");
        symlink(&open, &folder_link)?;
        std::fs::set_permissions(&open, Permissions::from_mode(0o777))?;
        assert!(!is_own_folder(&folder_link) && !private_folder(&folder_link));
        assert_eq!(
            mode(&open)?,
            0o777,
            "the folder a link leads to is not changed"
        );
        Ok(())
    }
}

#[cfg(all(test, target_os = "linux"))]
mod linux_tests {
    use super::lasting;
    use std::path::Path;

    /// M6.1068: the folder that lasts is used, unless the user names one.
    #[test]
    fn temporary_files_outlive_a_restart() -> Result<(), Box<dyn std::error::Error>> {
        let dir = disccraft_test_support::TempDir::new("lasting")?;
        let named = |folder: &Path| lasting(Some(folder.as_os_str().to_owned()));
        assert_eq!(named(&dir).as_deref(), Some(&*dir));
        if Path::new("/var/tmp").is_dir() {
            assert_eq!(lasting(None).as_deref(), Some(Path::new("/var/tmp")));
            let gone = dir.join("not there");
            assert_eq!(named(&gone).as_deref(), Some(Path::new("/var/tmp")));
        }
        Ok(())
    }
}
