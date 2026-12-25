//! M6.1499: the files a build reads after it took away the disc it made in the folder before (`VIDEO_TS`, `BDMV`), looked at
//! once more just before it does: one that is not there any more, or that cannot be read, or that is read at places found in
//! it before and is no longer as long as it was, stops the build there, and the disc made before stays. (A DVD's build read
//! the timelines' files again after `VIDEO_TS` was cleaned, so a file moved while it converted lost that disc.) A file whose
//! time alone changed (copied again, a network drive's rounding) goes on: what reads it then reads it as it is. And what a
//! build that ended with an error says of a file that went or changed while it ran ([`Watched`]).

use crate::DvdError;
use disccraft_project::{AssetId, GraphicKind, MenuBackground, Project, Timeline};
use std::path::{Path, PathBuf};

/// What a build says of a file it reads that was moved, renamed or deleted while it ran.
pub const GONE: &str = "moved, renamed or deleted while the build was running";
/// What a build says of a file it reads that changed while it ran.
pub const CHANGED: &str = "changed while the build was running";

/// The length and the time of a file, as a build found it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FileStamp {
    len: u64,
    modified: Option<std::time::SystemTime>,
}

impl FileStamp {
    /// The file at `path`'s; `None` when it is not a file (not there, a folder).
    #[must_use]
    pub fn of(path: &Path) -> Option<Self> {
        let metadata = std::fs::metadata(path)
            .ok()
            .filter(std::fs::Metadata::is_file)?;
        Some(Self {
            len: metadata.len(),
            modified: metadata.modified().ok(),
        })
    }
}

/// How a file is not as a build found it.
#[derive(Debug)]
enum Unlike {
    Gone,
    Unreadable(std::io::Error),
    Length { was: u64, now: u64 },
}

impl Unlike {
    /// How the file at `path` is not as it was when its length was `len` (`None`: any length will do), as it opens to be
    /// read (M6.1189: again while another program reads it for a moment).
    fn of(path: &Path, len: Option<u64>) -> Option<Self> {
        let opened = disccraft_project::retried(path, || std::fs::File::open(path));
        let now = match opened.and_then(|file| file.metadata()) {
            Ok(metadata) => metadata.len(),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Some(Self::Gone),
            Err(error) => return Some(Self::Unreadable(error)),
        };
        len.filter(|was| *was != now)
            .map(|was| Self::Length { was, now })
    }

    /// What the build says of it.
    fn words(&self) -> String {
        match self {
            Self::Gone => format!("{GONE}: put it back and build again"),
            Self::Unreadable(error) => format!("{error}: build again once DiscCraft can read it"),
            Self::Length { was, now } => format!(
                "{CHANGED} (it was {was} bytes, now {now}): build again once it is as it should be"
            ),
        }
    }
}

/// A file read again, with how it was and how it is read.
#[derive(Debug)]
struct Again {
    path: PathBuf,
    /// Its length when it was read, where it is read at places found in it then; `None`: it is read whole again.
    len: Option<u64>,
}

/// The files a build reads after it took away the disc made before ([`ReadAgain::still_there`]).
#[derive(Debug, Default)]
pub struct ReadAgain {
    files: Vec<Again>,
    /// The files the project's timelines play, as they were when the build began.
    started: Vec<(PathBuf, FileStamp)>,
}

impl ReadAgain {
    /// The files of the menus of `project` (and with `subtitles` of its timelines' subtitles that are read from their
    /// files), which are read again whole, that are files now; and how the files its timelines play are now.
    #[must_use]
    pub fn of(project: &Project, subtitles: bool) -> Self {
        let mut ids = menu_assets(project);
        if subtitles {
            let tracks = project
                .timelines
                .values()
                .flat_map(|timeline| &timeline.subtitles);
            let read = tracks.filter(|track| {
                project
                    .assets
                    .get(&track.asset)
                    .is_some_and(|asset| asset.cues.is_none())
            });
            ids.extend(read.map(|track| track.asset));
        }
        let files = files_of(project, ids)
            .into_iter()
            .filter(|path| FileStamp::of(path).is_some())
            .map(|path| Again { path, len: None })
            .collect();
        let played = project.timelines.values().flat_map(played_by);
        let started = files_of(project, played)
            .into_iter()
            .filter_map(|path| Some((FileStamp::of(&path)?, path)))
            .map(|(stamp, path)| (path, stamp))
            .collect();
        Self { files, started }
    }

    /// `path` is read at places found in it: as long as it was when the build began (when it played on a timeline), or as
    /// it is now.
    pub fn by_places(&mut self, path: &Path) {
        let started = self
            .started
            .iter()
            .find(|(file, _)| file == path)
            .map(|(_, stamp)| *stamp);
        self.add(path, started.or_else(|| FileStamp::of(path)));
    }

    /// `path` is read at places found in it now: as long as it is now.
    pub fn by_places_now(&mut self, path: &Path) {
        self.add(path, FileStamp::of(path));
    }

    fn add(&mut self, path: &Path, stamp: Option<FileStamp>) {
        // (One that is not a file now is not read either: what reads it says so.)
        let Some(stamp) = stamp else {
            return;
        };
        self.files.retain(|again| again.path != path);
        self.files.push(Again {
            path: path.to_path_buf(),
            len: Some(stamp.len),
        });
    }

    /// M6.1514: before `timeline` of `project` is converted again (its video and sound were more than a DVD plays in
    /// time, M6.1036), after the disc made before in `video_ts` was taken away: the first of the files it plays that were
    /// there when the build began and are not there any more or cannot be read, said as the build's error (it is read
    /// whole again). The conversion said only that it found no file.
    ///
    /// # Errors
    ///
    /// [`DvdError::Io`] of that file.
    pub(crate) fn there_to_convert_again(
        &self,
        project: &Project,
        timeline: &Timeline,
        video_ts: &Path,
    ) -> Result<(), DvdError> {
        for path in files_of(project, played_by(timeline)) {
            if !self.started.iter().any(|(file, _)| *file == path) {
                continue;
            }
            if let Some(unlike) = Unlike::of(&path, None) {
                return Err(DvdError::Io {
                    message: format!(
                        "{} (its title \"{}\" is converted again for a DVD to play it in time, after {} was emptied \
                         for this disc)",
                        unlike.words(),
                        timeline.name,
                        video_ts.display()
                    ),
                    path,
                });
            }
        }
        Ok(())
    }

    /// The first of the files that is not there any more or cannot be read, or that is read at places found in it and is
    /// not as long as it was, said as the build's error.
    ///
    /// # Errors
    ///
    /// [`DvdError::Io`] of that file.
    pub fn still_there(&self) -> Result<(), DvdError> {
        for again in &self.files {
            if let Some(unlike) = Unlike::of(&again.path, again.len) {
                return Err(DvdError::Io {
                    path: again.path.clone(),
                    message: unlike.words(),
                });
            }
        }
        Ok(())
    }
}

/// The assets `timeline` plays: its videos, its sound and its parental chapters' videos.
fn played_by(timeline: &Timeline) -> Vec<AssetId> {
    let audio = timeline
        .audio
        .iter()
        .flat_map(disccraft_project::AudioTrack::assets);
    let alternatives = timeline
        .parental_chapters
        .iter()
        .map(|chapter| chapter.alternative);
    timeline
        .videos()
        .into_iter()
        .chain(audio)
        .chain(alternatives)
        .collect()
}

/// The files of the assets `ids` of `project` (each once).
fn files_of(project: &Project, ids: impl IntoIterator<Item = AssetId>) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = Vec::new();
    for id in ids {
        let Some(asset) = project.assets.get(&id) else {
            continue;
        };
        let path = PathBuf::from(&asset.path);
        if !files.contains(&path) {
            files.push(path);
        }
    }
    files
}

/// The assets the menus of `project` show and play (as [`Project::asset_user`] counts them).
fn menu_assets(project: &Project) -> Vec<AssetId> {
    let mut ids = Vec::new();
    for menu in project.menus.values() {
        ids.extend(menu.audio);
        match &menu.background {
            MenuBackground::Image { asset, bottom, .. } => {
                ids.extend(std::iter::once(*asset).chain(*bottom))
            }
            MenuBackground::Video { asset, layers, .. } => {
                ids.extend(std::iter::once(*asset).chain(*layers))
            }
            MenuBackground::Color { .. } => {}
        }
        ids.extend(
            menu.graphics
                .iter()
                .filter_map(|graphic| match graphic.kind {
                    GraphicKind::Image { asset } => Some(asset),
                    _ => None,
                }),
        );
        ids.extend(menu.buttons.iter().filter_map(|button| button.transition));
    }
    ids
}

/// The files a build of a project reads, as they were when it began: to say of an error it ended with that a file went or
/// changed while it ran ([`Watched::told`]).
#[derive(Debug, Default)]
pub struct Watched(Vec<(PathBuf, FileStamp)>);

impl Watched {
    /// The files of what `project` uses (as [`Project::asset_user`] counts it) that are files now.
    #[must_use]
    pub fn of(project: &Project) -> Self {
        let used = project
            .assets
            .keys()
            .copied()
            .filter(|id| project.asset_user(*id).is_some());
        let files = files_of(project, used.collect::<Vec<_>>());
        Self(
            files
                .into_iter()
                .filter_map(|path| Some((path.clone(), FileStamp::of(&path)?)))
                .collect(),
        )
    }

    /// `error`, the one a build ended with, with the first of the files that is not there any more or not as long as it
    /// was, and what to do (unless it says so already). (One whose time alone changed is not named: that does not stop a
    /// build.)
    #[must_use]
    pub fn told(&self, error: String) -> String {
        if error.contains(GONE) || error.contains(CHANGED) {
            return error;
        }
        let changed =
            self.0
                .iter()
                .find_map(|(path, stamp)| match Unlike::of(path, Some(stamp.len))? {
                    Unlike::Unreadable(_) => None,
                    unlike => Some((path, unlike)),
                });
        match changed {
            Some((path, unlike)) => format!("{}: {} ({error})", path.display(), unlike.words()),
            None => error,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{CHANGED, FileStamp, GONE, ReadAgain, Watched};
    use crate::DvdError;
    use disccraft_project::{Link, Project};
    use disccraft_test_support::TempDir;
    use std::error::Error;
    use std::path::Path;

    /// A project of one timeline that plays `video`, and of a menu over the picture `background`.
    fn project(video: &Path, background: &Path) -> Result<Project, Box<dyn Error>> {
        let mut project = Project::default();
        let asset = project.add_asset(video)?;
        let timeline = project.add_timeline(asset, Some("Main".to_owned()))?;
        project.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        let picture = project.add_asset(background)?;
        let menu = project.add_menu(Some("Menu".to_owned()))?;
        if let Some(menu) = project.menus.get_mut(&menu) {
            menu.background = disccraft_project::MenuBackground::Image {
                asset: picture,
                without_bottom_layer: false,
                bottom: None,
            };
        }
        Ok(project)
    }

    fn said(result: Result<(), DvdError>) -> String {
        result
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default()
    }

    /// M6.1499: what the build reads again after it took away the disc made before is looked at just before it does: a
    /// menu's picture that is gone stops it, one whose time alone changed does not, nor one that is longer (it is read
    /// whole again); a file read at places found in it stops it when it is not as long as it was (and goes on when only its
    /// time changed). A file the timelines play is as long as it was when the build began.
    #[test]
    fn a_file_read_again_that_went_or_changed_stops_the_build() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("read-again")?;
        let video = dir.join("clip.mpg");
        let background = dir.join("menu.png");
        std::fs::write(&video, vec![0_u8; 4096])?;
        std::fs::write(&background, vec![1_u8; 100])?;
        let project = project(&video, &background)?;
        let mut again = ReadAgain::of(&project, true);
        again.by_places(&video);
        assert!(again.still_there().is_ok());
        // Written again as it was (a new time), and longer: both are read again as they are.
        std::fs::write(&background, vec![1_u8; 200])?;
        let file = std::fs::File::options().write(true).open(&video)?;
        file.set_modified(
            std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000),
        )?;
        drop(file);
        assert!(again.still_there().is_ok());
        std::fs::rename(&background, dir.join("moved.png"))?;
        let error = said(again.still_there());
        assert!(
            error.contains(GONE) && error.contains("menu.png"),
            "{error}"
        );
        std::fs::rename(dir.join("moved.png"), &background)?;
        std::fs::write(&video, vec![0_u8; 1000])?;
        let error = said(again.still_there());
        assert!(
            error.contains(CHANGED) && error.contains("4096") && error.contains("clip.mpg"),
            "{error}"
        );
        // A file found read at places now: as long as it is now.
        again.by_places_now(&video);
        assert!(again.still_there().is_ok());
        Ok(())
    }

    /// M6.1499: a file read again that another program holds so that nothing else may read it stops the build with the
    /// system's words for it (the window tells a file in use).
    #[cfg(windows)]
    #[test]
    fn a_file_read_again_that_is_held_stops_the_build() -> Result<(), Box<dyn Error>> {
        use disccraft_test_support::held::hold;
        let dir = TempDir::new("read-again-held")?;
        let video = dir.join("clip.mpg");
        let background = dir.join("menu.png");
        std::fs::write(&video, vec![0_u8; 4096])?;
        std::fs::write(&background, vec![1_u8; 100])?;
        let again = ReadAgain::of(&project(&video, &background)?, false);
        // (Shared with nobody.)
        let held = hold(&background, 0, std::time::Duration::from_secs(30))?;
        let error = said(again.still_there());
        held.release();
        assert!(error.contains("(os error 32)"), "{error}");
        assert!(again.still_there().is_ok());
        Ok(())
    }

    /// M6.1499: a build's error, with the file it read that went or changed while it ran (not one whose time alone changed,
    /// not twice).
    #[test]
    fn an_error_tells_the_file_that_went_or_changed() -> Result<(), Box<dyn Error>> {
        let dir = TempDir::new("read-again-told")?;
        let video = dir.join("clip.mpg");
        let background = dir.join("menu.png");
        std::fs::write(&video, vec![0_u8; 4096])?;
        std::fs::write(&background, vec![1_u8; 100])?;
        let project = project(&video, &background)?;
        let watched = Watched::of(&project);
        assert_eq!(watched.told("mux: truncated".to_owned()), "mux: truncated");
        let file = std::fs::File::options().write(true).open(&video)?;
        file.set_modified(
            std::time::SystemTime::UNIX_EPOCH + std::time::Duration::from_secs(1_000_000),
        )?;
        drop(file);
        assert_eq!(watched.told("mux: truncated".to_owned()), "mux: truncated");
        std::fs::write(&video, vec![0_u8; 10])?;
        let told = watched.told("mux: truncated".to_owned());
        assert!(
            told.contains("clip.mpg")
                && told.contains(CHANGED)
                && told.ends_with("(mux: truncated)"),
            "{told}"
        );
        assert_eq!(watched.told(told.clone()), told);
        std::fs::remove_file(&video)?;
        let told = watched.told("io error (os error 2)".to_owned());
        assert!(told.contains("clip.mpg") && told.contains(GONE), "{told}");
        assert!(FileStamp::of(&dir).is_none());
        Ok(())
    }
}
