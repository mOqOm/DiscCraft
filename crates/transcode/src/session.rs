//! Craft documents as media: a SoundCraft session (`.scraft`) is mixed down once to a WAV, an EffectCraft project
//! (`.ecproj`) rendered once to a movie, each by its own app's engine (through `disccraft-sound` and
//! `disccraft-motion`), and that file is what gets opened. So a session or a project works wherever an audio or a
//! video file does (length, pictures, waveform, playback, the build).
//!
//! The results are kept in a folder of the system's temporary folder. A document gets a new one when its file
//! changes (place, size, time), and for a session also when the audio files beside it do; the older ones of the
//! same document are removed then, and so is whatever has not been touched for a month. M6.1678: and at a start
//! ([`tidy_documents`]), and a part file that was left a day ago (a render that ended with its program).

use std::borrow::Cow;
use std::hash::{Hash, Hasher};
use std::path::Path;
use std::time::{Duration, SystemTime};

use crate::{TranscodeError, io_error};

/// The folder (in the system's temporary folder) that keeps the mixdowns and renders.
const CACHE_FOLDER: &str = "disccraft-sessions";
/// A kept file nobody has made or used for this long is removed.
const KEEP: Duration = Duration::from_secs(30 * 24 * 60 * 60);
/// M6.1678: a part file not written for this long is one a render left that ended with its program (one that goes on
/// writes it all along): it went after [`KEEP`], a month, as large as the mixdown or the render.
const PART_KEEP: Duration = Duration::from_secs(24 * 60 * 60);
/// The most files looked at beside a session (its audio files) when telling whether it changed.
const MAX_SIBLINGS: usize = 4096;
/// The folder SoundCraft keeps a session's audio files in, beside the session.
const AUDIO_FOLDER: &str = "Audio Files";

/// The composition to render of each EffectCraft project that has one chosen (by the project's full path).
static CHOSEN: std::sync::Mutex<Vec<(std::path::PathBuf, String)>> =
    std::sync::Mutex::new(Vec::new());

/// Says which composition each EffectCraft project is rendered as (the ones not named render the composition
/// their project has active). The list replaces the one before: the engine passes its project's choices.
pub fn set_compositions(chosen: Vec<(std::path::PathBuf, String)>) {
    let chosen = chosen
        .into_iter()
        .map(|(path, name)| (std::path::absolute(&path).unwrap_or(path), name))
        .collect();
    *CHOSEN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner) = chosen;
}

/// The composition chosen for the project at `absolute`.
fn chosen_composition(absolute: &Path) -> Option<String> {
    CHOSEN
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .iter()
        .find(|(path, _)| path == absolute)
        .map(|(_, name)| name.clone())
}

/// Takes a media path apart: the file on disk, and the composition when the path names one under an EffectCraft
/// project file (`<project>.ecproj/<composition>.ecproj`, as `disccraft_project::Asset::media_path` writes it for
/// an asset shown as a chosen composition). Any other path is the file itself.
#[must_use]
pub fn document_of(path: &Path) -> (Cow<'_, Path>, Option<String>) {
    let named = || {
        let parent = path.parent()?;
        if !disccraft_motion::is_project(path) || !disccraft_motion::is_project(parent) {
            return None;
        }
        // A real file of that name (a project kept in a folder called `x.ecproj`) is itself.
        if path.is_file() || !parent.is_file() {
            return None;
        }
        let stem = path.file_stem()?.to_str()?;
        let name = stem
            .replace("%2F", "/")
            .replace("%5C", "\\")
            .replace("%25", "%");
        Some((parent.to_path_buf(), name))
    };
    match named() {
        Some((file, name)) => (Cow::Owned(file), Some(name)),
        None => (Cow::Borrowed(path), None),
    }
}

/// The metadata of the file a media path stands for (see [`document_of`]).
///
/// # Errors
///
/// As [`std::fs::metadata`].
pub fn document_metadata(path: &Path) -> std::io::Result<std::fs::Metadata> {
    std::fs::metadata(document_of(path).0)
}

/// Whether `path` names a Craft document (a SoundCraft session or an EffectCraft project, or a composition of
/// one), which is made into media on demand.
pub(crate) fn is_document(path: &Path) -> bool {
    Craft::of(&document_of(path).0).is_some() || Craft::of(path).is_some()
}

/// Held while a document is being mixed down or rendered.
static MAKING: std::sync::Mutex<()> = std::sync::Mutex::new(());
/// Numbers the part files of this process.
static PART_NUMBER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The name a result is written under until it is finished: no two writers share one.
fn part_name(prefix: &str, process: u32, number: u64, extension: &str) -> String {
    format!("{prefix}part-{process}-{number}.{extension}")
}

/// The kind of Craft document a path names.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Craft {
    /// A SoundCraft session: mixed down to a WAV.
    Session,
    /// An EffectCraft project: rendered to an MP4.
    Composition,
}

impl Craft {
    fn of(path: &Path) -> Option<Self> {
        if disccraft_sound::is_session(path) {
            Some(Self::Session)
        } else if disccraft_motion::is_project(path) {
            Some(Self::Composition)
        } else {
            None
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Self::Session => "wav",
            Self::Composition => "mp4",
        }
    }
}

/// The file to open for `path`: the path itself, or for a SoundCraft session its mixdown and for an EffectCraft
/// project its render (made now if the cache has none for this version of the document).
pub(crate) fn resolved(media: &Path) -> Result<Cow<'_, Path>, TranscodeError> {
    let Some(craft) = Craft::of(media) else {
        return Ok(Cow::Borrowed(media));
    };
    // The composition the path itself names, before the one chosen for the whole file.
    let (document, named) = document_of(media);
    let path: &Path = &document;
    let metadata = std::fs::metadata(path).map_err(|error| io_error(path, error))?;
    let absolute = std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf());
    let mut version = std::collections::hash_map::DefaultHasher::new();
    metadata.len().hash(&mut version);
    nanos(metadata.modified().ok()).hash(&mut version);
    if craft == Craft::Session {
        siblings(&absolute).hash(&mut version);
    }
    // A composition named by the path keeps results of its own: two assets of one project file showing different
    // compositions must not clear each other's render away (each would then be made again at every use).
    let place = if named.is_some() {
        std::path::absolute(media).unwrap_or_else(|_| media.to_path_buf())
    } else {
        absolute.clone()
    };
    let composition = (craft == Craft::Composition)
        .then(|| named.or_else(|| chosen_composition(&absolute)))
        .flatten();
    composition.hash(&mut version);
    let folder = disccraft_project::temporary_folder().join(CACHE_FOLDER);
    let prefix = name_prefix(&place);
    let kept = folder.join(format!(
        "{prefix}{:016x}.{}",
        version.finish(),
        craft.extension()
    ));
    if kept.is_file() {
        crate::temp_cache::used(&kept);
        return Ok(Cow::Owned(kept));
    }
    // One at a time in this process: the length, the waveform and the playback of a document all ask for it at
    // once, and the second one finds what the first one made.
    let _making = MAKING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if kept.is_file() {
        crate::temp_cache::used(&kept);
        return Ok(Cow::Owned(kept));
    }
    std::fs::create_dir_all(&folder).map_err(|error| io_error(&folder, error))?;
    // Written under a name of its own and renamed when finished, so a half-written file is never opened and
    // two renders of the same document (in two processes) do not write into each other.
    let part = folder.join(part_name(
        &prefix,
        std::process::id(),
        PART_NUMBER.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
        craft.extension(),
    ));
    let made = match craft {
        Craft::Session => disccraft_sound::mixdown(path, &part)
            .map(|_| ())
            .map_err(|error| refused(path, &error)),
        Craft::Composition => {
            disccraft_motion::render(path, &part, composition.as_deref(), &mut |_| {})
                .map(|_| ())
                .map_err(|error| refused(path, &error))
        }
    };
    if let Err(error) = made {
        let _ = std::fs::remove_file(&part);
        return Err(error);
    }
    // Another one finished first: its file is as good (M6.1183: kept, also while somebody reads it).
    if disccraft_project::finish_cached(&part, &kept).is_err() {
        return Err(TranscodeError::Decode(format!(
            "{}: the result could not be kept",
            path.display()
        )));
    }
    prune(&folder, Some(&prefix), &kept_name(&kept), SystemTime::now());
    Ok(Cow::Owned(kept))
}

/// Why the document `path` gave nothing, with its name (M6.999: what its engine says about it has none).
fn refused(path: &Path, error: &dyn std::fmt::Display) -> TranscodeError {
    crate::source::with_the_name(path, TranscodeError::Decode(error.to_string()))
}

fn nanos(time: Option<SystemTime>) -> u128 {
    time.and_then(|time| time.duration_since(SystemTime::UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_nanos())
}

/// The audio files beside a session (SoundCraft's "Audio Files" folder): their names, sizes and times, in name
/// order, so that replacing one of them makes a new mixdown although the session file itself did not change.
fn siblings(session: &Path) -> Vec<(String, u64, u128)> {
    let Some(folder) = session.parent().map(|parent| parent.join(AUDIO_FOLDER)) else {
        return Vec::new();
    };
    let Ok(entries) = std::fs::read_dir(folder) else {
        return Vec::new();
    };
    let mut files: Vec<(String, u64, u128)> = entries
        .filter_map(Result::ok)
        .take(MAX_SIBLINGS)
        .filter_map(|entry| {
            let metadata = entry.metadata().ok()?;
            metadata.is_file().then(|| {
                (
                    entry.file_name().to_string_lossy().into_owned(),
                    metadata.len(),
                    nanos(metadata.modified().ok()),
                )
            })
        })
        .collect();
    files.sort();
    files
}

/// The start of the cache names of one document: its name (for people) and a number of its place.
fn name_prefix(absolute: &Path) -> String {
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    absolute.hash(&mut hasher);
    let stem: String = absolute
        .file_stem()
        .and_then(|stem| stem.to_str())
        .unwrap_or("document")
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
        .take(40)
        .collect();
    format!("{stem}-{:016x}-", hasher.finish())
}

/// Whether a kept file goes when `kept` has just been made: an older result of the same document (its name starts
/// with `prefix`), or anything not touched for [`KEEP`]. M6.1678: a part file ([`is_part`]) once it has not been written
/// for [`PART_KEEP`]; without `prefix` (at a start), the old ones alone.
fn outdated(name: &str, age: Option<Duration>, prefix: Option<&str>, kept: &str) -> bool {
    if name == kept {
        return false;
    }
    // A part file may be another process's render in progress: only its age removes it.
    if is_part(name) {
        return age.is_some_and(|age| age > PART_KEEP);
    }
    prefix.is_some_and(|prefix| name.starts_with(prefix)) || age.is_some_and(|age| age > KEEP)
}

/// M6.1678: whether `name` is that of a part file ([`part_name`]: `…part-<process>-<number>.<extension>`). (It was any
/// name with `part-` in it: the results of a document named so were no older ones of it, and stayed for a month.)
fn is_part(name: &str) -> bool {
    let base = name.rsplit_once('.').map_or(name, |(base, _)| base);
    let mut back = base.rsplitn(3, '-');
    let digits = |text: &str| !text.is_empty() && text.bytes().all(|byte| byte.is_ascii_digit());
    match (back.next(), back.next(), back.next()) {
        (Some(number), Some(process), Some(rest)) => {
            digits(number) && digits(process) && rest.ends_with("part")
        }
        _ => false,
    }
}

/// The name of the file `kept`.
fn kept_name(kept: &Path) -> String {
    kept.file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// M6.1678: at a start, removes from the folder of the mixdowns and renders what has not been touched for a month and
/// the part files left a day ago ([`outdated`]). They went only when another document was made: one used once stayed,
/// as large as its mixdown or render, for as long as no other one was.
pub(crate) fn tidy_documents() {
    let folder = disccraft_project::temporary_folder().join(CACHE_FOLDER);
    prune(&folder, None, "", SystemTime::now());
}

/// Removes what [`outdated`] names. Failures are left alone (a file in use stays until the next time). M6.1222: only
/// files, and nothing when `folder` is not a folder of this user's, or is a link (to a folder whose files would go).
fn prune(folder: &Path, prefix: Option<&str>, kept_name: &str, now: SystemTime) {
    if !disccraft_project::is_own_folder(folder) {
        return;
    }
    let Ok(entries) = std::fs::read_dir(folder) else {
        return;
    };
    for entry in entries.filter_map(Result::ok).take(MAX_SIBLINGS) {
        let path = entry.path();
        // M6.1686: the file's own time, looked at just before it may go: on Windows the folder's entry keeps the time a
        // file had when it was opened for as long as a program writes it, and a render written for more than a day went
        // as a part file left a day ago.
        let Ok(metadata) = std::fs::symlink_metadata(&path) else {
            continue;
        };
        if !metadata.is_file() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        let age = (metadata.modified().ok()).and_then(|modified| now.duration_since(modified).ok());
        if outdated(&name, age, prefix, kept_name) {
            let _ = std::fs::remove_file(&path);
        }
    }
}

/// The cache file path of a document, for tests.
#[cfg(test)]
fn kept_path(folder: &Path, absolute: &Path, version: u64, craft: Craft) -> std::path::PathBuf {
    folder.join(format!(
        "{}{version:016x}.{}",
        name_prefix(absolute),
        craft.extension()
    ))
}

#[cfg(test)]
mod tests {
    use super::{
        Craft, KEEP, PART_KEEP, kept_name, kept_path, name_prefix, outdated, part_name, prune,
        resolved, siblings,
    };
    use std::path::Path;
    use std::time::{Duration, SystemTime};

    /// Files that are not Craft documents are opened as they are.
    #[test]
    fn other_files_are_opened_as_they_are() -> Result<(), Box<dyn std::error::Error>> {
        let path = Path::new("somewhere/sound.wav");
        assert_eq!(resolved(path)?.as_ref(), path);
        assert_eq!(Craft::of(Path::new("a.SCRAFT")), Some(Craft::Session));
        assert_eq!(Craft::of(Path::new("a.ecproj")), Some(Craft::Composition));
        assert_eq!(Craft::of(Path::new("a.mp4")), None);
        Ok(())
    }

    /// A document that is not there is an error, not a crash.
    #[test]
    fn a_missing_document_is_an_error() {
        assert!(resolved(Path::new("definitely-missing-session.scraft")).is_err());
        assert!(resolved(Path::new("definitely-missing-project.ecproj")).is_err());
    }

    /// The names tell documents apart and are safe file names.
    #[test]
    fn the_name_follows_the_document() {
        let session = Path::new("C:/music/My Song (final).scraft");
        let prefix = name_prefix(session);
        assert_eq!(prefix, name_prefix(session));
        assert_ne!(
            prefix,
            name_prefix(Path::new("C:/other/My Song (final).scraft"))
        );
        assert!(prefix.starts_with("MySongfinal-"), "{prefix}");
        let kept = kept_path(Path::new("cache"), session, 7, Craft::Session);
        assert!(kept.to_string_lossy().ends_with("-0000000000000007.wav"));
    }

    /// Two compositions of one project file have cache names of their own, so neither clears the other away.
    #[test]
    fn compositions_of_one_file_keep_their_own_results() {
        let project = Path::new("C:/work/demo.ecproj");
        let first = super::name_prefix(&project.join("Lower Third.ecproj"));
        let second = super::name_prefix(&project.join("3D Showcase.ecproj"));
        assert_ne!(first, second);
        let kept = format!("{first}0000000000000001.mp4");
        // The other composition's file is not an older result of this one.
        assert!(!super::outdated(
            &format!("{second}0000000000000002.mp4"),
            Some(std::time::Duration::from_secs(60)),
            Some(&first),
            &kept
        ));
        assert!(super::outdated(
            &format!("{first}0000000000000000.mp4"),
            Some(std::time::Duration::from_secs(60)),
            Some(&first),
            &kept
        ));
    }

    /// A name under a project file is that file and the composition; anything else is itself.
    #[test]
    fn a_composition_under_a_project_file_is_taken_apart() -> Result<(), Box<dyn std::error::Error>>
    {
        let folder = std::env::temp_dir().join(format!("dc_document_of_{}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let project = folder.join("demo.ecproj");
        std::fs::write(&project, b"{}")?;
        let media = project.join("Lower %2F Third 100%25.ecproj");
        let (file, name) = super::document_of(&media);
        assert_eq!(file.as_ref(), project.as_path());
        assert_eq!(name.as_deref(), Some("Lower / Third 100%"));
        assert_eq!(super::document_metadata(&media)?.len(), 2);
        // The project file, another file, and a name under something that is not a project file.
        assert_eq!(
            super::document_of(&project),
            (std::borrow::Cow::Borrowed(project.as_path()), None)
        );
        let other = folder.join("missing.ecproj").join("a.ecproj");
        assert_eq!(super::document_of(&other).1, None);
        let wav = folder.join("a.wav");
        assert_eq!(super::document_of(&wav).1, None);
        std::fs::remove_dir_all(&folder)?;
        Ok(())
    }

    /// A chosen composition is found by the project's full path, and the list is replaced as a whole.
    #[test]
    fn the_chosen_composition_is_found_by_path() {
        let project = std::path::absolute("some-folder/intro.ecproj").unwrap_or_default();
        super::set_compositions(vec![(
            std::path::PathBuf::from("some-folder/intro.ecproj"),
            "Lower Third".to_owned(),
        )]);
        assert_eq!(
            super::chosen_composition(&project).as_deref(),
            Some("Lower Third")
        );
        assert_eq!(super::chosen_composition(Path::new("other.ecproj")), None);
        super::set_compositions(Vec::new());
        assert_eq!(super::chosen_composition(&project), None);
    }

    /// Two writers never share a part file (the length and the waveform of a session used to collide in one
    /// process and both mixdowns failed).
    #[test]
    fn part_files_are_not_shared() {
        let first = super::part_name("Song-00aa-", 10, 0, "wav");
        assert_ne!(first, super::part_name("Song-00aa-", 10, 1, "wav"));
        assert_ne!(first, super::part_name("Song-00aa-", 11, 0, "wav"));
        assert!(first.contains("part-"), "{first}");
    }

    /// What goes when a new result is kept: the document's older results and month-old files; not the new
    /// result, other documents' fresh results, or a fresh part file.
    #[test]
    fn older_results_and_stale_files_go() {
        let day = Duration::from_secs(24 * 60 * 60);
        let (prefix, kept) = (Some("Song-00aa-"), "Song-00aa-0002.wav");
        let part = part_name("Song-00aa-", 123, 0, "wav");
        assert!(!outdated(kept, Some(day), prefix, kept));
        assert!(outdated("Song-00aa-0001.wav", Some(day), prefix, kept));
        assert!(!outdated("Other-00bb-0001.wav", Some(day), prefix, kept));
        assert!(outdated(
            "Other-00bb-0001.wav",
            Some(KEEP + day),
            prefix,
            kept
        ));
        assert!(!outdated(&part, Some(PART_KEEP / 2), prefix, kept));
        assert!(outdated(&part, Some(KEEP + day), prefix, kept));
        assert!(!outdated("Other-00bb-0001.wav", None, prefix, kept));
    }

    /// M6.1678: a part file a day old is one a render left that ended with its program: it goes, at a start too
    /// (without a document just made), where it stayed for a month, as large as the result. The results of a document
    /// whose name has `part-` in it are results (an older one goes when a new one is made), and at a start only what has
    /// not been touched for a month goes.
    #[test]
    fn a_part_file_a_day_old_goes_and_a_documents_named_part_are_results() {
        let (minute, day) = (Duration::from_secs(60), Duration::from_secs(24 * 60 * 60));
        let part = part_name("Song-00aa-", 4321, 7, "wav");
        assert!(super::is_part(&part), "{part}");
        assert!(outdated(&part, Some(PART_KEEP + minute), None, ""));
        assert!(!outdated(&part, Some(PART_KEEP - minute), None, ""));
        let named = name_prefix(Path::new("C:/music/my-part-1.scraft"));
        let (older, new) = (
            format!("{named}0000000000000001.wav"),
            format!("{named}0000000000000002.wav"),
        );
        assert!(!super::is_part(&older), "{older}");
        assert!(outdated(&older, Some(minute), Some(&named), &new));
        assert!(!outdated(&older, Some(day), None, ""));
        assert!(outdated(&older, Some(KEEP + day), None, ""));
    }

    /// M6.1678: a start tidies the folder of the mixdowns and renders: a part file a day old goes (a render that ended with
    /// its program left it), a fresh one and a result stay. (M6.1686: in a folder of the test's own, as
    /// [`super::tidy_documents`] does the temporary folder's: it tidied the user's own when the tests ran in it.)
    #[test]
    fn a_start_tidies_the_part_files_a_render_left() -> Result<(), Box<dyn std::error::Error>> {
        let dir = disccraft_test_support::TempDir::new("session-start-tidy")?;
        let folder = dir.join(super::CACHE_FOLDER);
        std::fs::create_dir_all(&folder)?;
        let prefix = format!("m1678-{}-00aa-", std::process::id());
        let (left, going, result) = (
            folder.join(part_name(&prefix, 1, 0, "wav")),
            folder.join(part_name(&prefix, 2, 0, "wav")),
            folder.join(format!("{prefix}0000000000000001.wav")),
        );
        for file in [&left, &going, &result] {
            let made = std::fs::File::create(file)?;
            if file == &left {
                made.set_modified(SystemTime::now() - PART_KEEP - Duration::from_secs(60))?;
            }
        }
        prune(&folder, None, "", SystemTime::now());
        let found = (left.exists(), going.exists(), result.exists());
        assert_eq!(found, (false, true, true), "left, going on, a result");
        Ok(())
    }

    /// M6.1686: a part file another DiscCraft has written for more than a day, and a result a month old that it writes
    /// again, stay while it writes them: their age is the file's own (made now as it is written), not the one the
    /// folder's entry kept on Windows from when it was opened (two days, a month and a day), with which a start took them.
    #[test]
    fn what_is_written_now_stays_though_its_folder_says_it_is_old()
    -> Result<(), Box<dyn std::error::Error>> {
        let dir = disccraft_test_support::TempDir::new("session-written-now")?;
        let prefix = format!("m1686-{}-00bb-", std::process::id());
        let (part, result) = (
            dir.join(part_name(&prefix, 3, 0, "mp4")),
            dir.join(format!("{prefix}0000000000000002.mp4")),
        );
        let mut open = Vec::new();
        for (file, age) in [(&part, 2 * PART_KEEP), (&result, KEEP + PART_KEEP)] {
            std::fs::File::create(file)?.set_modified(SystemTime::now() - age)?;
            let mut writing = std::fs::OpenOptions::new().append(true).open(file)?;
            std::io::Write::write_all(&mut writing, b"written now")?;
            open.push(writing);
        }
        prune(&dir, None, "", SystemTime::now());
        assert_eq!(
            (part.exists(), result.exists()),
            (true, true),
            "the part, the result"
        );
        drop(open);
        Ok(())
    }

    /// On disk: pruning removes the document's older result and leaves the rest; the audio files beside a
    /// session are part of what tells its versions apart.
    #[test]
    fn pruning_and_siblings_on_disk() -> Result<(), Box<dyn std::error::Error>> {
        let dir =
            std::env::temp_dir().join(format!("disccraft-session-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("Audio Files"))?;
        let session = dir.join("song.scraft");
        assert!(siblings(&session).is_empty());
        std::fs::write(dir.join("Audio Files").join("b.wav"), [0_u8; 4])?;
        std::fs::write(dir.join("Audio Files").join("a.wav"), [0_u8; 9])?;
        let listed = siblings(&session);
        let names: Vec<(&str, u64)> = listed.iter().map(|(n, s, _)| (n.as_str(), *s)).collect();
        assert_eq!(names, [("a.wav", 9), ("b.wav", 4)]);

        let cache = dir.join("cache");
        std::fs::create_dir_all(&cache)?;
        let prefix = name_prefix(&session);
        let old = cache.join(format!("{prefix}0001.wav"));
        let new = cache.join(format!("{prefix}0002.wav"));
        let other = cache.join("Other-00bb-0001.wav");
        for file in [&old, &new, &other] {
            std::fs::write(file, [0_u8; 1])?;
        }
        prune(&cache, Some(&prefix), &kept_name(&new), SystemTime::now());
        assert!(!old.exists() && new.exists() && other.exists());
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M6.1222: a cache folder that is a link (another user could make one in a temporary folder all users share) is
    /// not pruned: the files of the folder it leads to stay.
    #[test]
    fn a_linked_cache_is_not_pruned() -> Result<(), Box<dyn std::error::Error>> {
        let dir = disccraft_test_support::TempDir::new("session-linked")?;
        let elsewhere = dir.join("elsewhere");
        std::fs::create_dir(&elsewhere)?;
        let prefix = name_prefix(&dir.join("song.scraft"));
        let file = elsewhere.join(format!("{prefix}0001.wav"));
        std::fs::write(&file, [0_u8; 1])?;
        let link = dir.join("cache");
        if disccraft_test_support::link_folder(&elsewhere, &link).is_err() {
            return Ok(());
        }
        let kept = link.join(format!("{prefix}0002.wav"));
        prune(&link, Some(&prefix), &kept_name(&kept), SystemTime::now());
        assert!(file.is_file());
        prune(
            &elsewhere,
            Some(&prefix),
            &kept_name(&kept),
            SystemTime::now(),
        );
        assert!(!file.exists(), "in the folder itself it goes");
        Ok(())
    }
}
