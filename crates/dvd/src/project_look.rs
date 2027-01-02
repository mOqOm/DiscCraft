//! M6.1243: what is found out about the files of a project, found out once while the project is looked at as a whole.
//!
//! Whether a file goes on the disc as it is depends on every clip that plays it (its trims, the shapes of their titles),
//! and the check, the estimate and the build asked it again for each clip: every question went through all the clips of
//! the project, 27 times a clip. A hand-written timeline of 3,000 clips took 14 seconds to check. While a
//! [`ProjectLook`] is held its project is borrowed, so it neither changes nor moves, and each answer is found once.

use std::any::Any;
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::marker::PhantomData;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};

use disccraft_project::{AssetId, AssetKind, ClipTrim, Project, TimelineId};

/// M6.1539: the most videos of a project looked at as a whole ([`ProjectLook`]) while the program runs: how many files what
/// is remembered of each video file has room for ([`video_files`]).
static VIDEO_FILES: AtomicUsize = AtomicUsize::new(0);

/// M6.1539: [`VIDEO_FILES`]. It stays as large while the program runs: a smaller project looked at between (a part of it
/// that is checked) would have what is known of the large one's files forgotten.
pub(crate) fn video_files() -> usize {
    VIDEO_FILES.load(Ordering::Acquire)
}

/// M6.1557: the most video clips of the timelines of a project looked at as a whole ([`ProjectLook`]) while the program
/// runs: how many clips what is found of each clip has room for ([`video_clips`]).
static VIDEO_CLIPS: AtomicUsize = AtomicUsize::new(0);

/// M6.1557: [`VIDEO_CLIPS`], which stays as large while the program runs ([`video_files`]).
pub(crate) fn video_clips() -> usize {
    VIDEO_CLIPS.load(Ordering::Acquire)
}

/// The answers found of the files of one project.
struct Looked {
    /// Where the project is.
    at: usize,
    /// For each question, the answer for each file.
    answers: HashMap<&'static str, HashMap<PathBuf, Box<dyn Any>>>,
    /// Which clips play each file, once asked.
    plays: Option<Rc<Plays>>,
    /// Which assets are behind the first clip of a title, by that clip's, once asked.
    behind: Option<Rc<HashMap<AssetId, Vec<AssetId>>>>,
}

/// Which clips of a project play each file, and which of its assets are each file: found in one walk through them, where
/// each question about a file went through all of them (a timeline of a different file in each of its clips).
pub(crate) struct Plays {
    /// For each file, in the order of the timelines: the trim of each clip of it, and `None` for each parental alternative
    /// that is it, each with its timeline.
    files: HashMap<PathBuf, Vec<(TimelineId, Option<ClipTrim>)>>,
    /// The assets of each file.
    assets: HashMap<PathBuf, Vec<AssetId>>,
}

impl Plays {
    fn of(project: &Project) -> Self {
        walked();
        let mut assets: HashMap<PathBuf, Vec<AssetId>> = HashMap::new();
        for asset in project.assets.values() {
            assets
                .entry(asset.media_file().into_owned())
                .or_default()
                .push(asset.id);
        }
        let mut files: HashMap<PathBuf, Vec<(TimelineId, Option<ClipTrim>)>> = HashMap::new();
        let path_of = |asset: &AssetId| Some(project.assets.get(asset)?.media_file().into_owned());
        for timeline in project.timelines.values() {
            for (clip, video) in timeline.videos().iter().enumerate() {
                if let Some(path) = path_of(video) {
                    let trim = timeline.video_trim(clip);
                    files
                        .entry(path)
                        .or_default()
                        .push((timeline.id, Some(trim)));
                }
            }
            for chapter in &timeline.parental_chapters {
                if let Some(path) = path_of(&chapter.alternative) {
                    files.entry(path).or_default().push((timeline.id, None));
                }
            }
        }
        Self { files, assets }
    }

    /// The parts of the video at `path` that the titles play: how each clip of it is trimmed, and all of it for each
    /// parental alternative that is it.
    pub(crate) fn parts(&self, path: &Path) -> Vec<ClipTrim> {
        let plays = self.files.get(path).into_iter().flatten();
        plays.map(|(_, trim)| trim.unwrap_or_default()).collect()
    }

    /// Whether a clip of the timeline `timeline` is the video at `path`.
    pub(crate) fn in_timeline(&self, path: &Path, timeline: TimelineId) -> bool {
        let mut plays = self.files.get(path).into_iter().flatten();
        plays.any(|(id, trim)| *id == timeline && trim.is_some())
    }

    /// M6.1722: the timelines one of whose clips is the video at `path`, each once, in their order.
    pub(crate) fn clip_timelines(&self, path: &Path) -> Vec<TimelineId> {
        let mut timelines: Vec<TimelineId> = Vec::new();
        for (id, trim) in self.files.get(path).into_iter().flatten() {
            if trim.is_some() && timelines.last() != Some(id) {
                timelines.push(*id);
            }
        }
        timelines
    }

    /// M6.1717: the timelines that play the video at `path`, in a clip or a parental alternative of theirs, each once.
    pub(crate) fn timelines(&self, path: &Path) -> std::collections::BTreeSet<TimelineId> {
        let plays = self.files.get(path).into_iter().flatten();
        plays.map(|(id, _)| *id).collect()
    }

    /// The assets that are the file at `path`.
    pub(crate) fn assets(&self, path: &Path) -> &[AssetId] {
        self.assets.get(path).map_or(&[], Vec::as_slice)
    }
}

thread_local! {
    /// The projects this thread is looking at, the last one last.
    static LOOKED: RefCell<Vec<Looked>> = const { RefCell::new(Vec::new()) };
    /// How many times this thread has gone through the clips of a project for those that play a file.
    static WALKS: Cell<u64> = const { Cell::new(0) };
}

/// While one is held, this thread answers once what [`remembered`] answers about the files of its project. Held by the
/// questions about a whole project (its check, its estimate, its build stops, its clips' lengths) and by its build, which
/// no file the titles play changes in the middle of. (Unlike a [`disccraft_transcode::OneLook`], which a build does not
/// hold: the files it makes are looked at again.)
#[derive(Debug)]
pub struct ProjectLook<'a> {
    /// Where the project is, when this look began remembering for it (one inside another of the same project does not).
    began: Option<usize>,
    /// (The project stays borrowed.)
    _project: PhantomData<&'a Project>,
}

impl<'a> ProjectLook<'a> {
    /// Starts the look at `project`; it ends when this is dropped.
    #[must_use]
    pub fn new(project: &'a Project) -> Self {
        let videos = project.assets.values();
        let videos = videos
            .filter(|asset| asset.kind == AssetKind::Video)
            .count();
        let _ = VIDEO_FILES.fetch_max(videos, Ordering::AcqRel);
        let clips = project.timelines.values().map(|timeline| {
            let first = usize::from(timeline.video != disccraft_project::NO_VIDEO);
            first.saturating_add(timeline.more_video.len())
        });
        let clips = clips.fold(0, usize::saturating_add);
        let _ = VIDEO_CLIPS.fetch_max(clips, Ordering::AcqRel);
        let at = where_it_is(project);
        let began = LOOKED.with_borrow_mut(|looked| {
            let held = looked.iter().any(|looked| looked.at == at);
            if !held {
                looked.push(Looked {
                    at,
                    answers: HashMap::new(),
                    plays: None,
                    behind: None,
                });
            }
            (!held).then_some(at)
        });
        Self {
            began,
            _project: PhantomData,
        }
    }
}

impl Drop for ProjectLook<'_> {
    fn drop(&mut self) {
        if let Some(at) = self.began {
            LOOKED.with_borrow_mut(|looked| looked.retain(|looked| looked.at != at));
        }
    }
}

fn where_it_is(project: &Project) -> usize {
    std::ptr::from_ref(project).addr()
}

/// The answer to `question` about the file `path` of `project`, found by `find`: once while a [`ProjectLook`] of
/// `project` is held, every time otherwise.
pub(crate) fn remembered<T: Clone + 'static>(
    project: &Project,
    question: &'static str,
    path: &Path,
    find: impl FnOnce() -> T,
) -> T {
    let at = where_it_is(project);
    let known = LOOKED.with_borrow(|looked| {
        let held = looked.iter().find(|looked| looked.at == at)?;
        let answer = held
            .answers
            .get(question)
            .and_then(|answers| answers.get(path));
        Some(answer.and_then(|answer| answer.downcast_ref::<T>().cloned()))
    });
    match known {
        Some(Some(answer)) => answer,
        // (Not looked at: asked as it is.)
        None => find(),
        Some(None) => {
            // (Found without holding the list: the answer may ask others.)
            let answer = find();
            LOOKED.with_borrow_mut(|looked| {
                if let Some(held) = looked.iter_mut().find(|looked| looked.at == at) {
                    let answers = held.answers.entry(question).or_default();
                    let _ = answers.insert(path.to_path_buf(), Box::new(answer.clone()));
                }
            });
            answer
        }
    }
}

/// [`Plays`] of `project`, while it is looked at.
pub(crate) fn plays_of(project: &Project) -> Option<Rc<Plays>> {
    let at = where_it_is(project);
    LOOKED.with_borrow_mut(|looked| {
        let held = looked.iter_mut().find(|looked| looked.at == at)?;
        let plays = held
            .plays
            .get_or_insert_with(|| Rc::new(Plays::of(project)));
        Some(Rc::clone(plays))
    })
}

/// M6.1722: the first asset of `project` that is the file at `path` (in the order of the assets): while it is looked at,
/// from the assets of each file found once ([`Plays::assets`], as M6.1539's Blu-ray format of a file), else by going
/// through them. The settings of a file's transcode (its rate, its rate mode, its quality, film, its rendering, its GOP,
/// its field order) were each looked for so through all the assets, for each video: of 1,000 videos, some ten times a
/// million paths compared for the keys of their transcodes.
pub(crate) fn first_asset_of<'p>(
    project: &'p Project,
    path: &Path,
) -> Option<&'p disccraft_project::Asset> {
    match plays_of(project) {
        Some(plays) => (plays.assets(path).first()).and_then(|asset| project.assets.get(asset)),
        None => {
            ASSET_WALKS.set(ASSET_WALKS.get().saturating_add(1));
            (project.assets.values()).find(|asset| asset.media_file().as_ref() == path)
        }
    }
}

/// M6.1722: the assets of `project` that are the file at `path`, in their order ([`first_asset_of`]).
pub(crate) fn assets_of(project: &Project, path: &Path) -> Vec<AssetId> {
    match plays_of(project) {
        Some(plays) => plays.assets(path).to_vec(),
        None => {
            ASSET_WALKS.set(ASSET_WALKS.get().saturating_add(1));
            (project.assets.values())
                .filter(|asset| asset.media_file().as_ref() == path)
                .map(|asset| asset.id)
                .collect()
        }
    }
}

thread_local! {
    /// M6.1722: how many times this thread went through the assets of a project for those of a file ([`first_asset_of`]).
    static ASSET_WALKS: Cell<u64> = const { Cell::new(0) };
}

/// M6.1722: how many times this thread has gone through all the assets of a project for those of one file (for tests, as
/// [`clip_walks`]: a question about a project of many files finds the assets of each file once, not once for each file).
#[must_use]
pub fn asset_walks() -> u64 {
    ASSET_WALKS.get()
}

/// M6.1414: the assets of the clips behind the first one of the titles each asset of `project` starts
/// ([`crate::title_format::titles_clips_behind`]), while it is looked at.
pub(crate) fn behind_of(project: &Project) -> Option<Rc<HashMap<AssetId, Vec<AssetId>>>> {
    let at = where_it_is(project);
    LOOKED.with_borrow_mut(|looked| {
        let held = looked.iter_mut().find(|looked| looked.at == at)?;
        let behind = held
            .behind
            .get_or_insert_with(|| Rc::new(crate::title_format::titles_clips_behind(project)));
        Some(Rc::clone(behind))
    })
}

/// Counts one walk through the clips of a project ([`clip_walks`]).
pub(crate) fn walked() {
    WALKS.set(WALKS.get().saturating_add(1));
}

/// How many times this thread has gone through all the clips of a project for those that play one file (for tests: a
/// question about a project of many clips makes a few walks of each file, not a few of each clip).
#[must_use]
pub fn clip_walks() -> u64 {
    WALKS.get()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// How many times `find` runs for each of `questions` about `project`.
    fn asked(project: &Project, questions: &[(&'static str, &str)]) -> usize {
        let mut found = 0;
        for (question, file) in questions {
            let _ = remembered(project, question, Path::new(file), || {
                found += 1;
                found
            });
        }
        found
    }

    #[test]
    fn an_answer_is_found_once_while_the_project_is_looked_at() {
        let project = Project::default();
        let questions = [
            ("a", "x.m2v"),
            ("a", "x.m2v"),
            ("b", "x.m2v"),
            ("a", "y.m2v"),
            ("a", "y.m2v"),
        ];
        // Not looked at: every time.
        assert_eq!(asked(&project, &questions), 5);
        let look = ProjectLook::new(&project);
        assert_eq!(asked(&project, &questions), 3);
        assert_eq!(asked(&project, &questions), 0);
        // One inside it keeps what it found.
        drop(ProjectLook::new(&project));
        assert_eq!(asked(&project, &questions), 0);
        // Another project is not this one.
        let other = Project::default();
        assert_eq!(asked(&other, &questions), 5);
        drop(look);
        assert_eq!(asked(&project, &questions), 5);
    }

    #[test]
    fn a_project_where_another_was_is_asked_anew() {
        for round in 0..3 {
            let mut project = Project::default();
            project.settings.widescreen = round % 2 == 1;
            let _look = ProjectLook::new(&project);
            let wide = remembered(&project, "wide", Path::new("x.m2v"), || {
                project.settings.widescreen
            });
            assert_eq!(wide, round % 2 == 1);
        }
    }

    #[test]
    fn an_answer_of_another_kind_is_found_again() {
        let project = Project::default();
        let _look = ProjectLook::new(&project);
        let path = Path::new("x.m2v");
        assert_eq!(remembered(&project, "a", path, || 1_u8), 1);
        assert_eq!(remembered(&project, "a", path, || 2_u8), 1);
        assert!(remembered(&project, "a", path, || true));
    }
}
