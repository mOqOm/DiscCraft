//! M6.886: the files DiscCraft makes for a project (the subtitles and sound taken out of videos and discs, the menu
//! files and pictures for the other apps). They are kept beside the project file; before the project has one, in the
//! computer's temporary folder, which the system empties as it likes. When the project is saved, they come along.
//!
//! M6.968: in the temporary folder each session has a folder of its own, `DiscCraft/unsaved-…`, which goes when the
//! project is closed or DiscCraft quits: what is beside the project by then, and what a project let go unsaved no
//! longer needs. What another app saved there and the project does not have stays (M6.1015: the subtitles and sound
//! too). The folder's list is locked while its DiscCraft runs, so no other one takes it for a left-over; one left
//! behind by a crash goes at a later start ([`clean_up`]), unless an autosaved copy still names it. M6.1685: a start of a
//! run with the same settings (whose copies it looks at), and of one with the user's usual settings for a folder of the
//! versions before, whose list names none.
//!
//! M6.1222: what is cleared away is taken only from folders of this user's, and no link is followed: not to a folder of
//! the temporary folder, nor to its list, nor to its `subtitles` and `menus`. (Before, on Linux, the temporary folder
//! could be one that all users share.)

use disccraft_project::Project;
use std::collections::{BTreeMap, BTreeSet};
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// The folders of such files beside a project file end in these, and are named so in the temporary folder.
const SUBTITLES: &str = "subtitles";
const MENUS: &str = "menus";

/// What the name of a session's folder starts with.
const RUN: &str = "unsaved-";
/// The list in it: what DiscCraft made there (`made`, with the file's time and size then), what it is still taking out
/// of a disc (`making`), and what a saved project still uses there (`kept`).
const LIST: &str = "files.txt";
const MADE: &str = "made";
const MAKING: &str = "making";
const KEPT: &str = "kept";
/// M6.1685: and, first, whose settings the session's are: `profile` and the whole path of their config folder
/// ([`own_profile`]), or `profile` alone when that cannot be written so. A start clears away only the folders of its own
/// settings: its autosaved copies are the ones it looks at, and those of a run with settings of their own (the manual's
/// captures, the GUI checks) are elsewhere.
const PROFILE: &str = "profile";
/// What the name of a file that is being written ends in.
const PART: &str = ".part";
/// The most of a list that is read.
const MOST_LIST: u64 = 4 << 20;
/// How long a left-over folder is left alone (another app may still have a file of it open).
const LEFT_ALONE: Duration = Duration::from_secs(24 * 60 * 60);
/// The largest EffectCraft project whose paths are changed.
const MOST_COMPOSITION: u64 = 256 << 20;

/// The most files of one name a folder is searched for a free name.
const MOST_SAME_NAMES: u32 = 10_000;

/// Where the files of projects that were not saved yet are, under the system's temporary folder.
fn temporary_root() -> PathBuf {
    disccraft_project::temporary_folder().join("DiscCraft")
}

/// [`temporary_root`] when it is a folder of this user's that nobody else can change, not a link (M6.1222).
fn private_root() -> Option<PathBuf> {
    let root = temporary_root();
    disccraft_project::is_private_folder(&root).then_some(root)
}

fn folder_of(project: &Path, kind: &str) -> PathBuf {
    let stem = project
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("project");
    project
        .parent()
        .unwrap_or(Path::new("."))
        .join(format!("{stem}.{kind}"))
}

/// Where the subtitles and the sound taken out of video files and discs are kept (M6.422) for the project file
/// `project`: `<project>.subtitles` beside it. (`disccraft-cli mcp` checks it against its write roots before a
/// command that may write there, M9.79.)
pub fn subtitle_folder_of(project: &Path) -> PathBuf {
    folder_of(project, SUBTITLES)
}

/// Where the files made for the other apps are kept (a menu's PSD, an EffectCraft project, a picture of the Library):
/// `<project>.menus` beside the project file.
pub(crate) fn menu_folder_of(project: &Path) -> PathBuf {
    folder_of(project, MENUS)
}

/// The same path, however it is written (Windows' short names).
fn real(path: &Path) -> Option<PathBuf> {
    std::fs::canonicalize(path).ok()
}

/// The kind of the temporary folder `file` is in, and the session's folder that one is in (`None`: the folder all
/// sessions shared before M6.968); `None` when it is in none.
fn temporary(file: &Path) -> Option<(&'static str, Option<PathBuf>)> {
    let folder = file.parent()?;
    let kind = [SUBTITLES, MENUS]
        .into_iter()
        .find(|kind| folder.file_name().is_some_and(|name| name == *kind))?;
    let parent = folder.parent()?;
    let (found, root) = (real(parent)?, real(&private_root()?)?);
    if found == root {
        return Some((kind, None));
    }
    let name = parent.file_name()?.to_str()?;
    (found.parent()? == root && name.starts_with(RUN)).then(|| (kind, Some(parent.to_path_buf())))
}

/// A file's time and size: another one when it was written again.
type Stamp = (u128, u64);

fn stamp(path: &Path) -> Option<Stamp> {
    let metadata = std::fs::metadata(path).ok()?;
    let time = metadata.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
    Some((time.as_nanos(), metadata.len()))
}

/// Whether two files hold the same.
fn same_contents(one: &Path, other: &Path) -> bool {
    let compare = || -> std::io::Result<bool> {
        let (mut one, mut other) = (File::open(one)?, File::open(other)?);
        if one.metadata()?.len() != other.metadata()?.len() {
            return Ok(false);
        }
        let (mut a, mut b) = (vec![0_u8; 1 << 20], vec![0_u8; 1 << 20]);
        loop {
            let read = one.read(&mut a)?;
            let (Some(a), Some(b)) = (a.get(..read), b.get_mut(..read)) else {
                return Ok(false);
            };
            if read == 0 {
                return Ok(true);
            }
            other.read_exact(b)?;
            if a != b {
                return Ok(false);
            }
        }
    };
    compare().unwrap_or(false)
}

/// The folder a session keeps the files of its project in until that has a file.
#[derive(Debug)]
struct RunFolder {
    folder: PathBuf,
    /// Its list, locked as long as the session has the folder; `None` when it could not be made (the folder is then
    /// left as it is).
    list: Option<File>,
}

impl RunFolder {
    /// A new one, closed to the others. Where none can be made, writing the first file into it says why.
    fn make() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let root = temporary_root();
        // M6.1222: closed to the others too (one an older DiscCraft left open is closed now). In one that is not this
        // user's own, the folder gets no list: nothing in it is ever cleared away.
        let private = disccraft_project::private_folder(&root);
        let time = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs();
        loop {
            let number = NEXT.fetch_add(1, Ordering::Relaxed);
            let folder = root.join(format!("{RUN}{:x}-{time:x}-{number}", std::process::id()));
            match disccraft_project::create_private_dir(&folder) {
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
                Err(_) => return Self { folder, list: None },
                Ok(()) if !private => return Self { folder, list: None },
                Ok(()) => {}
            }
            let list = File::options()
                .read(true)
                .append(true)
                .create_new(true)
                .open(folder.join(LIST))
                .ok()
                .filter(|list| list.try_lock().is_ok());
            let made = Self { folder, list };
            made.write(&profile_line(own_profile().as_deref()));
            return made;
        }
    }

    /// A left-over one; `None` when it has no list (it is kept for a project) or its DiscCraft still runs. M6.1222: and
    /// when the folder or its list is not this user's, or is a link.
    fn take(folder: &Path) -> Option<Self> {
        if !disccraft_project::is_own_folder(folder) {
            return None;
        }
        let list = disccraft_project::open_own_file(
            &folder.join(LIST),
            File::options().read(true).append(true),
        )?;
        list.try_lock().ok()?;
        Some(Self {
            folder: folder.to_path_buf(),
            list: Some(list),
        })
    }

    /// `kind/name` of a file of this folder.
    fn name_of(&self, file: &Path) -> Option<String> {
        let mut parts = file.strip_prefix(&self.folder).ok()?.components();
        let (kind, name) = (parts.next()?, parts.next()?);
        let name = format!(
            "{}/{}",
            kind.as_os_str().to_string_lossy(),
            name.as_os_str().to_string_lossy()
        );
        (parts.next().is_none() && !name.contains(['\n', '\r'])).then_some(name)
    }

    fn write(&self, line: &str) {
        if let Some(mut list) = self.list.as_ref() {
            // A line that cannot be written leaves a file behind, no more.
            let _ = list.write_all(format!("{line}\n").as_bytes());
        }
    }

    /// DiscCraft made `file` as it is now, and what goes with it.
    fn made(&self, file: &Path) {
        for file in together(file) {
            if let (Some(name), Some((time, size))) = (self.name_of(&file), stamp(&file)) {
                self.write(&format!("{MADE}\t{time}\t{size}\t{name}"));
            }
        }
    }

    /// DiscCraft will make `file`.
    fn making(&self, file: &Path) {
        if let Some(name) = self.name_of(file) {
            self.write(&format!("{MAKING}\t{name}"));
        }
    }

    /// A saved project uses `file` where it is.
    fn kept(&self, file: &Path) {
        if let Some(name) = self.name_of(file) {
            self.write(&format!("{KEPT}\t{name}"));
        }
    }

    fn read_list(&self) -> Option<String> {
        read_text(self.list.as_ref()?)
    }

    /// Removes what is in the folder, and the folder when nothing stays: the files that are as DiscCraft made them, and
    /// those it did not finish. A file in `brought` goes when it is still as it was then, or the project's own holds
    /// the same. What a project uses and what another app saved stay.
    fn clear(mut self, brought: &[Brought]) {
        let Some(text) = self.read_list() else {
            return;
        };
        let Listed {
            made, making, kept, ..
        } = listed(&text);
        let mut in_use = false;
        for kind in [SUBTITLES, MENUS] {
            let folder = self.folder.join(kind);
            // M6.1222: one that is a link (to another folder, with files of the names the list gives) is left as it
            // is, and so is the session's folder then.
            if !disccraft_project::is_own_folder(&folder) {
                continue;
            }
            let Ok(entries) = std::fs::read_dir(&folder) else {
                continue;
            };
            for entry in entries.flatten() {
                let file = entry.path();
                let Some(name) = self.name_of(&file) else {
                    continue;
                };
                // (Not a link to a file elsewhere: the type of the entry itself.)
                let is_file = entry.file_type().is_ok_and(|kind| kind.is_file());
                if kept.contains(name.as_str()) || !is_file {
                    continue;
                }
                let now = stamp(&file);
                let goes = match brought.iter().find(|one| one.has(&file)) {
                    Some(one) => one.unchanged(&file, now),
                    None => match made.get(name.as_str()) {
                        Some(made) => now == Some(*made),
                        // Never finished, or never used.
                        None => {
                            making.contains(name.as_str())
                                || name
                                    .strip_suffix(PART)
                                    .is_some_and(|name| making.contains(name))
                        }
                    },
                };
                if goes {
                    in_use |= std::fs::remove_file(&file).is_err();
                }
            }
            // Only an empty folder goes.
            let _ = std::fs::remove_dir(&folder);
        }
        // What another program has open goes at a later start.
        if !in_use {
            self.list = None;
            let _ = std::fs::remove_file(self.folder.join(LIST));
            let _ = std::fs::remove_dir(&self.folder);
        }
    }
}

/// The text of the list `list`; `None` when it cannot be read (on Windows, while another DiscCraft has it locked).
fn read_text(mut list: &File) -> Option<String> {
    let _ = list.seek(SeekFrom::Start(0)).ok()?;
    let mut bytes = Vec::new();
    let _ = list.take(MOST_LIST).read_to_end(&mut bytes).ok()?;
    Some(String::from_utf8_lossy(&bytes).into_owned())
}

/// What a list ([`LIST`]) says.
#[derive(Default)]
struct Listed<'a> {
    /// The files DiscCraft made, with their stamps then.
    made: BTreeMap<&'a str, Stamp>,
    /// Those it began to make.
    making: BTreeSet<&'a str>,
    /// Those a project uses.
    kept: BTreeSet<&'a str>,
    /// M6.1685: the settings it names ([`PROFILE`]): their config folder, `None` for one that cannot be told.
    profiles: Vec<Option<&'a str>>,
}

fn listed(text: &str) -> Listed<'_> {
    let mut found = Listed::default();
    for line in text.lines() {
        let mut fields = line.splitn(4, '\t');
        match (fields.next(), fields.next(), fields.next(), fields.next()) {
            (Some(MADE), Some(time), Some(size), Some(name)) => {
                if let (Ok(time), Ok(size)) = (time.parse(), size.parse()) {
                    let _ = found.made.insert(name, (time, size));
                }
            }
            (Some(MAKING), Some(name), ..) => {
                let _ = found.making.insert(name);
            }
            (Some(KEPT), Some(name), ..) => {
                let _ = found.kept.insert(name);
            }
            (Some(PROFILE), profile, None, None) => {
                found
                    .profiles
                    .push(profile.filter(|profile| !profile.is_empty()));
            }
            (Some(PROFILE), ..) => found.profiles.push(None),
            _ => {}
        }
    }
    found
}

/// The file itself, and the one that goes with it (the pictures of a VobSub's `.idx` are in the `.sub`).
fn together(file: &Path) -> Vec<PathBuf> {
    let mut files = vec![file.to_path_buf()];
    if file
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("idx"))
    {
        files.push(file.with_extension("sub"));
    }
    files
}

/// Puts `file` (and what goes with it) into `folder` too, under its own name or, when that is taken, one with a
/// number: the same file under another name where the file system can (no copy of hours of sound), else a copy.
/// Nothing is left behind when one of them cannot be put there.
fn put(file: &Path, folder: &Path) -> Option<PathBuf> {
    let files = together(file);
    let stem = file.file_stem()?.to_string_lossy().into_owned();
    std::fs::create_dir_all(folder).ok()?;
    for number in 1..MOST_SAME_NAMES {
        let name = if number == 1 {
            stem.clone()
        } else {
            format!("{stem}-{number}")
        };
        let target = |file: &Path| {
            let extension = file.extension().unwrap_or_default().to_string_lossy();
            folder.join(format!("{name}.{extension}"))
        };
        let targets: Vec<PathBuf> = files.iter().map(|file| target(file)).collect();
        if targets.iter().any(|target| target.exists()) {
            continue;
        }
        let all = files.iter().zip(&targets).all(|(file, target)| {
            std::fs::hard_link(file, target).is_ok()
                || (std::fs::copy(file, target).is_ok() && same_contents(file, target))
        });
        if all {
            return targets.into_iter().next();
        }
        for target in targets {
            let _ = std::fs::remove_file(target);
        }
        return None;
    }
    None
}

/// A file that came beside the project file when that was saved.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Brought {
    /// Where it was (another app may still have it open there), and where the project's own is.
    old: PathBuf,
    new: PathBuf,
    /// The old one's stamp when it was last carried over.
    stamp: Option<Stamp>,
    /// An EffectCraft project: the new one's stamp as it was written, with the paths of where its files are now.
    composition: Option<Stamp>,
}

impl Brought {
    fn new(old: &Path, new: PathBuf) -> Self {
        Self {
            old: old.to_path_buf(),
            new,
            stamp: stamp(old),
            composition: None,
        }
    }

    /// Whether `file` is the one that was brought, or went with it.
    fn has(&self, file: &Path) -> bool {
        together(&self.old).iter().any(|one| one == file)
    }

    /// Whether the project has what is in `file` ([`Self::has`]), whose stamp is `now`.
    fn unchanged(&self, file: &Path, now: Option<Stamp>) -> bool {
        if self.old == file {
            return self.stamp == now || same_contents(file, &self.new);
        }
        let extension = file.extension().unwrap_or_default();
        same_contents(file, &self.new.with_extension(extension))
    }
}

/// The files DiscCraft made for a session's project before that had a file.
#[derive(Debug, Default)]
pub(crate) struct OwnFiles {
    /// The session's folder, made when it is first needed.
    run: OnceLock<RunFolder>,
    /// The folders of the DiscCraft that crashed whose autosaved project this one is.
    adopted: Vec<RunFolder>,
    /// What came beside the project file.
    brought: Vec<Brought>,
    /// What the project saved last uses in the temporary folder, as it could not be put beside it.
    left_behind: Vec<PathBuf>,
    /// The files that are taken out of discs one after another (M6.1018): their names are given, whether they are there
    /// yet or not.
    making: BTreeSet<PathBuf>,
}

impl OwnFiles {
    /// Where the subtitles and sound taken out of videos and discs go.
    pub(crate) fn subtitle_folder(&self, project: Option<&Path>) -> PathBuf {
        match project {
            Some(project) => subtitle_folder_of(project),
            None => self.run.get_or_init(RunFolder::make).folder.join(SUBTITLES),
        }
    }

    /// Where the files made for the other apps go.
    pub(crate) fn menu_folder(&self, project: Option<&Path>) -> PathBuf {
        match project {
            Some(project) => menu_folder_of(project),
            None => self.run.get_or_init(RunFolder::make).folder.join(MENUS),
        }
    }

    fn folders(&self) -> impl Iterator<Item = &RunFolder> {
        self.run.get().into_iter().chain(&self.adopted)
    }

    /// DiscCraft made `file` (as it is now), so it may take it away again; nothing for a file beside the project.
    pub(crate) fn made(&self, file: &Path) {
        for folder in self.folders() {
            folder.made(file);
        }
    }

    /// DiscCraft will make `file`, which it may take away as long as it is not [`Self::made`].
    pub(crate) fn making(&mut self, file: &Path) {
        for folder in self.folders() {
            folder.making(file);
        }
        let _ = self.making.insert(file.to_path_buf());
    }

    /// Whether `file` is there or will be ([`Self::making`]).
    pub(crate) fn has(&self, file: &Path) -> bool {
        self.making.contains(file) || file.exists()
    }

    /// Takes over the folders of the files `project` uses: it is the autosaved copy of a DiscCraft that crashed.
    pub(crate) fn adopt(&mut self, project: &Project) {
        for file in files_of(project) {
            let Some((_, Some(folder))) = temporary(Path::new(file)) else {
                continue;
            };
            if !self.folders().any(|one| one.folder == folder)
                && let Some(taken) = RunFolder::take(&folder)
            {
                self.adopted.push(taken);
            }
        }
    }

    /// Puts the files of `project` that are in the temporary folder beside the project file `target`, and the
    /// EffectCraft projects made for its menus. Where each of the project's was and where it is now; one that cannot
    /// be put there stays where it is ([`Self::left_behind`]).
    pub(crate) fn bring(&mut self, project: &Project, target: &Path) -> Vec<(PathBuf, PathBuf)> {
        let mut brought: Vec<(PathBuf, PathBuf)> = Vec::new();
        self.left_behind.clear();
        for file in files_of(project).map(Path::new) {
            if brought.iter().any(|(old, _)| old == file) {
                continue;
            }
            let Some((kind, _)) = temporary(file).filter(|_| file.is_file()) else {
                continue;
            };
            match put(file, &folder_of(target, kind)) {
                Some(new) => {
                    disccraft_transcode::taken_out_too(file, &new);
                    self.brought.retain(|one| one.old != file);
                    self.brought.push(Brought::new(file, new.clone()));
                    brought.push((file.to_path_buf(), new));
                }
                None => {
                    self.left_behind.push(file.to_path_buf());
                    for folder in self.folders() {
                        folder.kept(file);
                    }
                }
            }
        }
        self.bring_compositions(target);
        brought
    }

    /// Where the file made at `path` (absolute) is for the project now: beside it, when a save brought it there.
    pub(crate) fn place_of<'a>(&'a self, path: &'a Path) -> &'a Path {
        let brought = self.brought.iter().find(|one| one.old == path);
        brought.map_or(path, |one| &one.new)
    }

    /// What the project uses in the temporary folder though it is saved.
    pub(crate) fn left_behind(&self) -> &[PathBuf] {
        &self.left_behind
    }

    /// Puts the EffectCraft projects made for the menus of a project without a file beside the project file `target`
    /// too, with the files they use and with their paths changed to where those are now; one saved in EffectCraft
    /// since is carried over again.
    fn bring_compositions(&mut self, target: &Path) {
        self.carry_compositions();
        let into = menu_folder_of(target);
        let menus: Vec<PathBuf> = self
            .folders()
            .map(|folder| folder.folder.join(MENUS))
            .collect();
        for folder in menus {
            // M6.1222: never through a link.
            if !disccraft_project::is_own_folder(&folder) {
                continue;
            }
            let Ok(entries) = std::fs::read_dir(&folder) else {
                continue;
            };
            let mut files: Vec<PathBuf> = entries.flatten().map(|entry| entry.path()).collect();
            files.sort();
            for file in &files {
                let composition = file
                    .extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("ecproj"));
                if !composition || self.brought.iter().any(|one| one.old == *file) {
                    continue;
                }
                let Some(text) = read_composition(file) else {
                    continue;
                };
                for used in &files {
                    if used != file
                        && text.contains(&in_json(used))
                        && !self.brought.iter().any(|one| one.old == *used)
                        && let Some(new) = put(used, &into)
                    {
                        self.brought.push(Brought::new(used, new));
                    }
                }
                // Put there for its name; then a file of its own, with other paths.
                let Some(new) = put(file, &into) else {
                    continue;
                };
                let mut one = Brought::new(file, new);
                if std::fs::remove_file(&one.new).is_ok() && self.write_composition(&one, &text) {
                    one.composition = stamp(&one.new);
                    self.brought.push(one);
                }
            }
        }
    }

    /// Writes the EffectCraft project `one` beside the project: `text` with the paths of where its files are now.
    fn write_composition(&self, one: &Brought, text: &str) -> bool {
        let (Some(from), Some(to)) = (one.old.parent(), one.new.parent()) else {
            return false;
        };
        let mut text = text.to_owned();
        for file in &self.brought {
            text = text.replace(
                &format!("\"{}\"", in_json(&file.old)),
                &format!("\"{}\"", in_json(&file.new)),
            );
        }
        // What is not there yet: the movie it will render.
        let inside = |folder: &Path| {
            let path = in_json(&folder.join("x"));
            path.strip_suffix('x').map(str::to_owned).unwrap_or(path)
        };
        let text = text.replace(&inside(from), &inside(to));
        std::fs::write(&one.new, text).is_ok()
    }

    /// Carries over the EffectCraft projects that were saved where EffectCraft has them open since they were brought,
    /// unless the project's own was changed too.
    fn carry_compositions(&mut self) {
        for index in 0..self.brought.len() {
            let Some(one) = self.brought.get(index) else {
                continue;
            };
            let now = stamp(&one.old);
            if one.composition.is_none()
                || now.is_none()
                || now == one.stamp
                || stamp(&one.new) != one.composition
            {
                continue;
            }
            let carried =
                read_composition(&one.old).is_some_and(|text| self.write_composition(one, &text));
            let written = stamp(&one.new);
            if carried && let Some(one) = self.brought.get_mut(index) {
                one.stamp = now;
                one.composition = written;
            }
        }
    }

    /// The project's own file for the one an app has open at `path`, the app's changes copied into it
    /// ([`Self::bring`] made the two one file where it could: an app that saves by putting a new file in its place
    /// parts them). `path` itself when it was not brought.
    pub(crate) fn edited_outside(&self, path: &Path) -> PathBuf {
        let Some(one) = self.brought.iter().find(|one| one.old == path) else {
            return path.to_path_buf();
        };
        // Still one file, or the same: nothing to copy (and copying a file onto itself would empty it).
        if same_contents(path, &one.new) || std::fs::copy(path, &one.new).is_ok() {
            return one.new.clone();
        }
        path.to_path_buf()
    }
}

/// The session's folders go with the project: when it is closed or replaced, and when DiscCraft quits.
impl Drop for OwnFiles {
    fn drop(&mut self) {
        // A crash: the autosaved copy of the project still needs the files.
        if std::thread::panicking() {
            return;
        }
        self.carry_compositions();
        for folder in self.run.take().into_iter().chain(self.adopted.drain(..)) {
            folder.clear(&self.brought);
        }
    }
}

/// An EffectCraft project's text (JSON).
fn read_composition(file: &Path) -> Option<String> {
    let size = std::fs::metadata(file).ok()?.len();
    (size <= MOST_COMPOSITION)
        .then(|| std::fs::read_to_string(file).ok())
        .flatten()
}

/// A path as it stands between the quotes of a JSON string.
fn in_json(path: &Path) -> String {
    let quoted = serde_json::Value::from(path.to_string_lossy().into_owned()).to_string();
    let inner = quoted
        .strip_prefix('"')
        .and_then(|rest| rest.strip_suffix('"'));
    inner.map(str::to_owned).unwrap_or_default()
}

/// The paths of the files a project uses that may be DiscCraft's own.
fn files_of(project: &Project) -> impl Iterator<Item = &str> {
    project
        .assets
        .values()
        .map(|asset| asset.path.as_str())
        .chain(project.settings.disc_label.as_deref())
}

/// Removes what a DiscCraft that did not end as it should left in the temporary folder a day ago or earlier, except
/// the folders whose name is `needed` (an autosaved copy of a project uses them). M6.1685: only those of a run with the
/// settings of this one ([`PROFILE`]), whose copies `needed` looks at; and those of the versions before, whose lists name
/// no settings, only when this run's are the user's usual ones ([`crate::own_folders::config_dir_is_usual`]).
pub fn clean_up(needed: &dyn Fn(&str) -> bool) {
    let settings = Settings {
        profile: own_profile(),
        before_too: crate::own_folders::config_dir_is_usual(),
    };
    clean_up_before(SystemTime::now().checked_sub(LEFT_ALONE), &settings, needed);
}

/// M6.1685: the settings of the run that clears left-over folders away ([`clean_up`]).
struct Settings {
    /// Their config folder, as a list names it ([`own_profile`]).
    profile: Option<String>,
    /// Whether they are the user's usual ones: the folders of the versions before M6.1685 are cleared away too.
    before_too: bool,
}

impl Settings {
    /// Whether the left-over folder whose list names `profiles` is one of a run with these settings. When the list names
    /// none, it was made by a version before M6.1685, and is taken for one when these are the user's usual settings. One
    /// that names other settings, its settings twice, or settings that cannot be told is left as it is.
    fn own(&self, profiles: &[Option<&str>]) -> bool {
        match profiles {
            [] => self.before_too,
            [Some(profile)] => self.profile.as_deref() == Some(*profile),
            _ => false,
        }
    }
}

/// M6.1685: the config folder of this run's settings, as a list names it ([`PROFILE`]): the whole path, `None` when there
/// is none, or it cannot be written in a line of the list.
fn own_profile() -> Option<String> {
    let dir = crate::own_folders::config_dir()?;
    let dir = std::path::absolute(&dir).ok()?;
    dir.to_str()
        .filter(|dir| !dir.is_empty() && !dir.contains(['\n', '\r', '\t']))
        .map(str::to_owned)
}

/// M6.1685: the line of a list that names the settings `profile` ([`PROFILE`]).
fn profile_line(profile: Option<&str>) -> String {
    profile.map_or_else(
        || PROFILE.to_owned(),
        |profile| format!("{PROFILE}\t{profile}"),
    )
}

fn clean_up_before(time: Option<SystemTime>, settings: &Settings, needed: &dyn Fn(&str) -> bool) {
    // M6.1222: only in a folder of this user's that nobody else can change. One an older DiscCraft left open to the
    // others is closed first; none is made.
    let root = temporary_root();
    let private =
        std::fs::symlink_metadata(&root).is_ok() && disccraft_project::private_folder(&root);
    let (Some(time), true, Ok(entries)) = (time, private, std::fs::read_dir(&root)) else {
        return;
    };
    for entry in entries.flatten() {
        let (folder, name) = (entry.path(), entry.file_name());
        let Some(name) = name.to_str().filter(|name| name.starts_with(RUN)) else {
            continue;
        };
        // Not a link, and this user's ([`RunFolder::take`] makes sure of it again).
        if !disccraft_project::is_own_folder(&folder) {
            continue;
        }
        let old = std::fs::symlink_metadata(folder.join(LIST))
            .and_then(|list| list.modified())
            .is_ok_and(|modified| modified < time);
        if !old {
            continue;
        }
        // M6.1685: a list that cannot be read is left as it is.
        let own =
            |text: Option<String>| text.is_some_and(|text| settings.own(&listed(&text).profiles));
        // M6.1750: looked at without its lock, which is taken only of a folder that goes. It was held while the copies
        // were read for whether one needs the folder: a project recovered in that moment (in this DiscCraft's window, or
        // another's) could not take its folder over ([`OwnFiles::adopt`]), and a later start cleared away the files that
        // it went on to use there. (A project takes its folder over before its copy goes, so of one that no copy needs
        // now, the lock says whether a project has it.)
        let list = disccraft_project::open_own_file(&folder.join(LIST), File::options().read(true));
        if !own(list.as_ref().and_then(read_text)) || needed(name) {
            continue;
        }
        drop(list);
        let Some(left) = RunFolder::take(&folder) else {
            continue;
        };
        if own(left.read_list()) {
            left.clear(&[]);
        }
    }
}

/// Points `project` at the files where they are now.
pub(crate) fn point(project: &mut Project, brought: &[(PathBuf, PathBuf)]) {
    if brought.is_empty() {
        return;
    }
    let paths = project
        .assets
        .values_mut()
        .map(|asset| &mut asset.path)
        .chain(project.settings.disc_label.as_mut());
    for path in paths {
        if let Some((_, new)) = brought.iter().find(|(old, _)| old == Path::new(path)) {
            *path = new.to_string_lossy().into_owned();
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use super::{
        LIST, MAKING, PROFILE, RUN, RunFolder, SUBTITLES, Settings, clean_up_before, in_json,
        menu_folder_of, own_profile, subtitle_folder_of, temporary_root,
    };
    use crate::Session;
    use disccraft_test_support::TempDir;
    use serde_json::json;
    use std::path::{Path, PathBuf};
    use std::time::{Duration, SystemTime};

    /// A file of a session's temporary folder, made by DiscCraft.
    fn made(session: &Session, folder: PathBuf, name: &str, text: &str) -> PathBuf {
        std::fs::create_dir_all(&folder).unwrap();
        let file = folder.join(name);
        std::fs::write(&file, text).unwrap();
        session.made_file(&file);
        file
    }

    fn import(session: &mut Session, file: &Path) {
        session
            .execute("asset.import", &json!({ "path": file }))
            .unwrap();
    }

    fn paths(session: &Session) -> Vec<PathBuf> {
        let assets = session.project.assets.values();
        assets.map(|asset| PathBuf::from(&asset.path)).collect()
    }

    /// The settings of this run, which clear away the folders of the versions before too (M6.1685).
    fn this_run() -> Settings {
        Settings {
            profile: own_profile(),
            before_too: true,
        }
    }

    /// The session's temporary folder.
    fn run_of(session: &Session) -> PathBuf {
        session.menu_folder().parent().unwrap().to_path_buf()
    }

    /// M6.886: what was made for a project before it was saved is beside it once it is, in every state to undo to
    /// too, and the project opened again finds it. M6.968: the temporary folder is gone once the project is closed.
    #[test]
    fn files_made_before_the_first_save_come_along() {
        let dir = TempDir::new("own-files").unwrap();
        let mut session = Session::new();
        let (subtitles, menus) = (session.subtitle_folder(), session.menu_folder());
        let run = run_of(&session);
        let temporary = [
            made(
                &session,
                subtitles.clone(),
                "film.srt",
                "1\n00:00:01,000 --> 00:00:02,000\nText\n",
            ),
            made(
                &session,
                subtitles.clone(),
                "film.idx",
                "# VobSub index file, v7\n",
            ),
            made(&session, subtitles, "film.sub", "pictures"),
            made(&session, menus, "film.png", "\u{89}PNG\r\n"),
        ];
        let own = dir.join("own.png");
        std::fs::write(&own, "\u{89}PNG\r\n").unwrap();
        // A file of the first one's name is there already.
        let project = dir.join("disc.dcproj");
        let beside = subtitle_folder_of(&project);
        std::fs::create_dir_all(&beside).unwrap();
        std::fs::write(beside.join("film.srt"), "another").unwrap();

        for file in [&temporary[0], &temporary[1], &temporary[3], &own] {
            import(&mut session, file);
        }
        session.save(Some(&project)).unwrap();
        assert!(session.left_behind().is_empty());
        let expected = [
            beside.join("film-2.srt"),
            beside.join("film.idx"),
            menu_folder_of(&project).join("film.png"),
            own,
        ];
        assert_eq!(paths(&session), expected);
        assert!(expected.iter().all(|file| file.is_file()));
        // Another app may have one open: they stay while the project is.
        assert!(temporary.iter().all(|file| file.is_file()));
        session.undo().unwrap();
        assert_eq!(paths(&session), expected[..3]);
        session.redo().unwrap();
        assert_eq!(paths(&session), expected);
        // Saved again, nothing is made twice.
        session.save(None).unwrap();
        assert_eq!(std::fs::read_dir(&beside).unwrap().count(), 4);

        drop(session);
        assert!(!run.exists(), "what came along is not left behind");
        assert_eq!(std::fs::read(beside.join("film.sub")).unwrap(), b"pictures");
        let reopened = Session::open(&project).unwrap();
        assert_eq!(paths(&reopened), expected);
        assert!(reopened.project.assets.values().all(|asset| !asset.offline));
    }

    /// M6.968: the temporary files of a project that is let go unsaved go with it, also when another project takes its
    /// place. What another app saved there that the project does not have stays.
    #[test]
    fn the_files_of_a_project_that_is_let_go_do_not_pile_up() {
        let mut session = Session::new();
        let run = run_of(&session);
        let sound = made(&session, session.subtitle_folder(), "film.dts", "sound");
        let _ = made(&session, session.menu_folder(), "Main.psd", "menu");
        import(&mut session, &sound);
        session.execute("file.new", &json!({})).unwrap();
        assert!(!run.exists());

        let run = run_of(&session);
        let _ = made(&session, session.menu_folder(), "Main.psd", "menu");
        let edited = made(&session, session.menu_folder(), "Scenes.psd", "menu");
        let copy = session.menu_folder().join("Scenes, red.psd");
        std::fs::write(&edited, "menu, edited in PhotoCraft").unwrap();
        std::fs::write(&copy, "saved there under another name").unwrap();
        session.release_files();
        let mut left: Vec<PathBuf> = std::fs::read_dir(run.join("menus"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        left.sort();
        assert_eq!(left, [copy, edited]);
        assert!(!run.join(LIST).exists(), "and is never looked at again");
        std::fs::remove_dir_all(&run).unwrap();
    }

    /// M6.968: what an app saves after the project was saved goes into the project's own file, and then the temporary
    /// one may go; a change the project has not taken in stays.
    #[test]
    fn a_file_an_app_still_has_open_is_taken_into_the_projects_own() {
        let dir = TempDir::new("own-files-edited").unwrap();
        let mut session = Session::new();
        let run = run_of(&session);
        let first = made(&session, session.menu_folder(), "Main.png", "first");
        let second = made(&session, session.menu_folder(), "Scenes.png", "first");
        import(&mut session, &first);
        import(&mut session, &second);
        session.save(Some(&dir.join("disc.dcproj"))).unwrap();
        let own = paths(&session);
        // Still one file.
        assert_eq!(session.edited_outside(&first), own[0]);
        assert_eq!(std::fs::read(&own[0]).unwrap(), b"first");
        // The app puts a new file in its place.
        for file in [&first, &second] {
            std::fs::remove_file(file).unwrap();
            std::fs::write(file, "edited").unwrap();
        }
        assert_eq!(session.edited_outside(&first), own[0]);
        assert_eq!(std::fs::read(&own[0]).unwrap(), b"edited");
        let other = dir.join("x.png");
        assert_eq!(session.edited_outside(&other), other);
        drop(session);
        assert!(!first.exists());
        assert_eq!(std::fs::read(&second).unwrap(), b"edited");
        assert_eq!(std::fs::read(&own[1]).unwrap(), b"first");
        std::fs::remove_dir_all(&run).unwrap();
    }

    /// M6.968: an EffectCraft project made for a menu before the first save comes along with the files it uses, and its
    /// paths lead to those; saved again in EffectCraft, it is carried over again.
    #[test]
    fn an_effectcraft_project_comes_along_with_its_paths() {
        let dir = TempDir::new("own-files-ecproj").unwrap();
        let mut session = Session::new();
        let run = run_of(&session);
        let menus = session.menu_folder();
        let psd = made(&session, menus.clone(), "Main.psd", "menu");
        let text = |folder: &Path, name: &str, more: &str| {
            format!(
                "{{\"footage\": \"{}\", \"output\": \"{}\", \"more\": \"{more}\"}}",
                in_json(&folder.join(name)),
                in_json(&folder.join("Main motion.mp4")),
            )
        };
        let composition = made(
            &session,
            menus.clone(),
            "Main.ecproj",
            &text(&menus, "Main.psd", ""),
        );
        // A file of the PSD's name is beside the project already.
        let project = dir.join("disc.dcproj");
        let beside = menu_folder_of(&project);
        std::fs::create_dir_all(&beside).unwrap();
        std::fs::write(beside.join("Main.psd"), "another").unwrap();
        session.save(Some(&project)).unwrap();
        let read = |name: &str| std::fs::read_to_string(beside.join(name)).unwrap();
        assert_eq!(read("Main.ecproj"), text(&beside, "Main-2.psd", ""));
        assert_eq!(read("Main-2.psd"), "menu");
        assert_eq!(
            std::fs::read_to_string(&composition).unwrap(),
            text(&menus, "Main.psd", ""),
            "the one EffectCraft has open is as it was"
        );
        // Saved in EffectCraft, then DiscCraft quits.
        std::fs::write(&composition, text(&menus, "Main.psd", "keyframes")).unwrap();
        drop(session);
        assert_eq!(
            read("Main.ecproj"),
            text(&beside, "Main-2.psd", "keyframes")
        );
        assert!(!psd.exists() && !run.exists());
    }

    /// M6.968: what a DiscCraft that crashed left goes at a later start, but not while a DiscCraft uses it, an
    /// autosaved copy names it, or a saved project uses a file that could not be put beside it. The autosaved
    /// project takes it over.
    #[test]
    fn what_a_crash_left_goes_later() {
        let later = SystemTime::now().checked_add(Duration::from_secs(60));
        let crashed = |name: &str| {
            let session = Session::new();
            let file = made(&session, session.subtitle_folder(), name, "sound");
            let run = run_of(&session);
            // As a crash leaves it: nothing is cleared, and the lock is gone.
            std::mem::forget(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                move || {
                    let _session = session;
                    std::panic::resume_unwind(Box::new("crash"));
                },
            )));
            assert!(file.is_file());
            (file, run)
        };
        let ours = |run: &Path| {
            let name = run.file_name().unwrap().to_str().unwrap().to_owned();
            move |other: &str| other != name
        };
        // Not while its DiscCraft runs, nor today's.
        let running = Session::new();
        let run = run_of(&running);
        let file = made(&running, running.subtitle_folder(), "film.dts", "sound");
        clean_up_before(later, &this_run(), &ours(&run));
        assert!(file.is_file());
        drop(running);
        assert!(!run.exists());

        let (file, run) = crashed("film.dts");
        clean_up_before(
            SystemTime::now().checked_sub(Duration::from_secs(60)),
            &this_run(),
            &ours(&run),
        );
        assert!(file.is_file(), "another app may still have it open");
        clean_up_before(later, &this_run(), &|_| true);
        assert!(file.is_file(), "an autosaved copy needs it");

        // Recovered: it is this session's now, comes along at the save, and goes when DiscCraft quits.
        let dir = TempDir::new("own-files-recovered").unwrap();
        let mut project = disccraft_project::Project::default();
        let _ = project.add_asset(&file).unwrap();
        let mut recovered = Session::of(project, None);
        recovered.adopt_files();
        clean_up_before(later, &this_run(), &ours(&run));
        assert!(file.is_file());
        recovered.save(Some(&dir.join("disc.dcproj"))).unwrap();
        let own = paths(&recovered);
        assert!(own[0].starts_with(&dir) && own[0].is_file());
        drop(recovered);
        assert!(!run.exists());

        // One a saved project uses.
        let (file, run) = crashed("kept.dts");
        RunFolder::take(&run).unwrap().kept(&file);
        let (_, other) = crashed("left.dts");
        for run in [&run, &other] {
            clean_up_before(later, &this_run(), &ours(run));
        }
        assert!(file.is_file());
        assert!(!other.exists());
        std::fs::remove_dir_all(&run).unwrap();
    }

    /// M6.1750: a project recovered while a start looks at the copies for whether one needs its folder takes the folder
    /// over all the same, whatever the start finds: its files stay while it is open, and one that a save cannot put beside
    /// it stays for the saved project at a later start too. The start held the folder's lock as it looked, and the project
    /// did not have its folder then.
    #[test]
    fn a_project_recovered_while_a_start_looks_has_its_folder() {
        let later = SystemTime::now().checked_add(Duration::from_secs(60));
        let mut found = Vec::new();
        for needed_then in [true, false] {
            let session = Session::new();
            let file = made(&session, session.subtitle_folder(), "film.dts", "sound");
            let run = run_of(&session);
            // As a crash leaves it: nothing is cleared, and the lock is gone.
            std::mem::forget(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
                move || {
                    let _session = session;
                    std::panic::resume_unwind(Box::new("crash"));
                },
            )));
            let name = run.file_name().unwrap().to_str().unwrap().to_owned();
            let dir = TempDir::new("own-files-looked-at").unwrap();
            let project = dir.join("disc.dcproj");
            // (A file stands where the folder of its subtitles would go: the save cannot put it beside the project.)
            std::fs::write(subtitle_folder_of(&project), "in the way").unwrap();
            let recovered = std::cell::RefCell::new(None);
            clean_up_before(later, &this_run(), &|other| {
                if other != name {
                    return true;
                }
                let mut copy = disccraft_project::Project::default();
                let _ = copy.add_asset(&file).unwrap();
                let mut session = Session::of(copy, None);
                session.adopt_files();
                session.save(Some(&project)).unwrap();
                *recovered.borrow_mut() = Some(session);
                needed_then
            });
            let open = file.is_file();
            drop(recovered);
            // A later start: no copy names the folder now.
            clean_up_before(later, &this_run(), &|other| other != name);
            found.push((open, file.is_file()));
            let _ = std::fs::remove_dir_all(&run);
        }
        assert_eq!(found, [(true, true); 2], "while it is open, and later");
    }

    /// M6.1222: what clears a session's folder away follows no link. Its `subtitles` that leads to another folder
    /// leaves that folder's files as they are, though the list names them (as begun, and as made with their times and
    /// sizes).
    #[test]
    fn a_link_in_a_sessions_folder_is_not_followed() {
        let outside = TempDir::new("own-files-outside").unwrap();
        for name in ["film.srt", "film.idx"] {
            std::fs::write(outside.join(name), "the user's own").unwrap();
        }
        let run = RunFolder::make();
        let folder = run.folder.clone();
        let subtitles = folder.join(SUBTITLES);
        if disccraft_test_support::link_folder(&outside, &subtitles).is_err() {
            // (The system lets this test make no link.)
            drop(run);
            std::fs::remove_dir_all(&folder).unwrap();
            return;
        }
        run.making(&subtitles.join("film.srt"));
        run.made(&subtitles.join("film.idx"));
        run.clear(&[]);
        for name in ["film.srt", "film.idx"] {
            assert_eq!(
                std::fs::read(outside.join(name)).unwrap(),
                b"the user's own"
            );
        }
        // The link stays, and so does the folder (removing it leaves the other folder's files).
        std::fs::remove_dir_all(&folder).unwrap();
        assert!(outside.join("film.srt").is_file());
    }

    /// M6.1222: a left-over session's folder that is a link to another folder, with a list and `subtitles` there, is
    /// not cleared away at a later start: nothing in the folder it leads to goes.
    #[test]
    fn a_left_over_that_is_a_link_is_left_alone() {
        let outside = TempDir::new("own-files-elsewhere").unwrap();
        std::fs::create_dir(outside.join(SUBTITLES)).unwrap();
        let file = outside.join(SUBTITLES).join("film.srt");
        std::fs::write(&file, "the user's own").unwrap();
        let list = format!("{MAKING}\t{SUBTITLES}/film.srt\n");
        std::fs::write(outside.join(LIST), list).unwrap();
        let root = temporary_root();
        assert!(disccraft_project::private_folder(&root));
        let name = format!("{RUN}linked-{}", std::process::id());
        let link = root.join(&name);
        if disccraft_test_support::link_folder(&outside, &link).is_err() {
            return;
        }
        let later = SystemTime::now().checked_add(Duration::from_secs(60));
        clean_up_before(later, &this_run(), &|other| other != name);
        let left = (file.is_file(), outside.join(LIST).is_file());
        // (A link to a folder is removed as a file on Linux and macOS, as a folder on Windows.)
        let _ = std::fs::remove_file(&link).or_else(|_| std::fs::remove_dir(&link));
        assert_eq!(left, (true, true));
        assert!(!link.exists());
    }

    /// M6.1685: a session's folder names its settings first in its list, the whole path of their config folder (where
    /// their autosaved copies are).
    #[test]
    fn a_sessions_folder_names_its_settings() {
        let session = Session::new();
        let run = run_of(&session);
        // As a crash leaves it: the lock is gone, and the list can be read.
        std::mem::forget(std::panic::catch_unwind(std::panic::AssertUnwindSafe(
            move || {
                let _session = session;
                std::panic::resume_unwind(Box::new("crash"));
            },
        )));
        let list = std::fs::read_to_string(run.join(LIST)).unwrap();
        std::fs::remove_dir_all(&run).unwrap();
        let profile = own_profile();
        // (A whole path, so that a run started in another folder does not take it for its own.)
        assert!(
            profile
                .as_deref()
                .is_none_or(|profile| Path::new(profile).is_absolute())
        );
        assert_eq!(
            list.lines().next(),
            Some(super::profile_line(profile.as_deref()).as_str()),
            "{list}"
        );
    }

    /// M6.1685: a start clears away only the left-over folders of a run with its own settings: one of other settings (a
    /// run with a settings folder of its own, whose autosaved copies this one does not look at), one whose list names its
    /// settings twice, or in a way that cannot be told, or the same folder written otherwise (its case, a short name, a
    /// slash), stays; one of a version before M6.1685, whose list names no settings, goes only with the user's usual
    /// settings. Every start cleared away each left-over folder its own copies did not name.
    #[test]
    fn a_start_clears_away_only_the_folders_of_its_own_settings() {
        let root = temporary_root();
        assert!(disccraft_project::private_folder(&root));
        let mark = format!("{RUN}m1685-{}-", std::process::id());
        let own = r"C:\Users\a\AppData\Roaming";
        let lists = [
            ("own", format!("{PROFILE}\t{own}\n")),
            (
                "own-then-made",
                format!("{PROFILE}\t{own}\nmade\t1\t1\tsubtitles/x.srt\n"),
            ),
            ("other", format!("{PROFILE}\tC:\\work\\captures\\appdata\n")),
            (
                "cased",
                format!("{PROFILE}\tc:\\users\\a\\appdata\\roaming\n"),
            ),
            (
                "short",
                format!("{PROFILE}\tC:\\Users\\A~1\\AppData\\Roaming\n"),
            ),
            (
                "slashed",
                format!("{PROFILE}\tC:/Users/a/AppData/Roaming\n"),
            ),
            ("twice", format!("{PROFILE}\t{own}\n{PROFILE}\t{own}\n")),
            ("untold", format!("{PROFILE}\n")),
            ("broken", format!("{PROFILE}\t{own}\tmore\n")),
            ("empty", format!("{PROFILE}\t\n")),
            ("before", String::new()),
        ];
        let folders: Vec<(&str, PathBuf)> = lists
            .iter()
            .map(|(name, list)| {
                let folder = root.join(format!("{mark}{name}"));
                disccraft_project::create_private_dir(&folder).unwrap();
                std::fs::write(folder.join(LIST), list).unwrap();
                (*name, folder)
            })
            .collect();
        let later = SystemTime::now().checked_add(Duration::from_secs(60));
        // Only this test's own folders may go.
        let others = |name: &str| !name.starts_with(&mark);
        let left = || -> Vec<&str> {
            folders
                .iter()
                .filter(|(_, folder)| folder.exists())
                .map(|(name, _)| *name)
                .collect()
        };
        let settings = |before_too| Settings {
            profile: Some(own.to_owned()),
            before_too,
        };
        clean_up_before(later, &settings(false), &others);
        let with_others = left();
        clean_up_before(later, &settings(true), &others);
        let with_usual = left();
        for (_, folder) in &folders {
            let _ = std::fs::remove_dir_all(folder);
        }
        let kept = [
            "other", "cased", "short", "slashed", "twice", "untold", "broken", "empty",
        ];
        let mut before = kept.to_vec();
        before.push("before");
        assert_eq!(with_others, before, "settings of its own");
        assert_eq!(with_usual, kept, "the user's usual settings");
    }

    /// M6.968: a file that cannot be put beside the project is told, and stays where the project uses it.
    #[test]
    fn a_file_that_cannot_come_along_stays() {
        let dir = TempDir::new("own-files-behind").unwrap();
        let mut session = Session::new();
        let run = run_of(&session);
        let file = made(&session, session.subtitle_folder(), "film.srt", "text");
        import(&mut session, &file);
        // A file stands where the folder would go.
        let project = dir.join("disc.dcproj");
        std::fs::write(subtitle_folder_of(&project), "in the way").unwrap();
        session.save(Some(&project)).unwrap();
        assert_eq!(session.left_behind(), std::slice::from_ref(&file));
        // M6.1059: and so does the command tell whoever saves with it.
        let saved = session.execute("file.save", &serde_json::json!({}));
        let behind = serde_json::json!([file]);
        assert_eq!(saved.unwrap().get("leftBehind"), Some(&behind));
        drop(session);
        assert!(file.is_file());
        assert_eq!(paths(&Session::open(&project).unwrap()), [file]);
        std::fs::remove_dir_all(&run).unwrap();
    }
}
