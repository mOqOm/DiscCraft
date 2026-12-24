//! M6.1310: the disc's Main Timeline (Encore's disc sheet, below the Title button; docs/encore-behavior.md 9.77).
//!
//! Encore sets it to the first timeline when that is made, takes a timeline or a whole chapter playlist (its field
//! names no chapter and no entry, and cannot be cleared), and when what it names is removed, takes the title the first
//! play plays. On a DVD the main timeline's title is title 1 and the other titles follow in their order; a chapter
//! playlist there, and the main timeline on a Blu-ray, change no title's number.

use crate::ids::TimelineId;
use crate::io::ProjectError;
use crate::link::Link;
use crate::model::Project;

/// `link` as a main timeline names it: a timeline from its start or a whole chapter playlist (Encore's field drops the
/// chapter and the entry picked in its ▶); `None` for any other link.
#[must_use]
pub(crate) fn as_main(link: &Link) -> Option<Link> {
    match link {
        Link::Timeline { id, .. } => Some(Link::Timeline {
            id: *id,
            chapter: 0,
        }),
        Link::ChapterPlaylist { id, .. } => Some(Link::chapter_playlist(*id)),
        _ => None,
    }
}

impl Project {
    /// The disc's main timeline as its sheet shows it: the one set ([`crate::DiscSettings::main_timeline`]) while it
    /// is in the project, else the first timeline; [`Link::NotSet`] without a timeline.
    #[must_use]
    pub fn main_title(&self) -> Link {
        let set = &self.settings.main_timeline;
        let there = match set {
            Link::Timeline { id, .. } => self.timelines.contains_key(id),
            Link::ChapterPlaylist { id, .. } => self.chapter_playlists.contains_key(id),
            _ => false,
        };
        if there && let Some(main) = as_main(set) {
            return main;
        }
        self.timelines
            .keys()
            .next()
            .map_or(Link::NotSet, |id| Link::Timeline {
                id: *id,
                chapter: 0,
            })
    }

    /// The timelines in the order a DVD numbers their titles: the main timeline first when it is one, then the others
    /// in their order (Encore's; a chapter playlist as the main timeline changes nothing).
    #[must_use]
    pub fn dvd_timeline_order(&self) -> Vec<TimelineId> {
        let main = match self.main_title() {
            Link::Timeline { id, .. } => Some(id),
            _ => None,
        };
        main.into_iter()
            .chain(
                self.timelines
                    .keys()
                    .copied()
                    .filter(|id| Some(*id) != main),
            )
            .collect()
    }

    /// Makes `link` the disc's main timeline: a timeline (from its start, whatever chapter is named) or a whole
    /// chapter playlist (whatever entry is named), which must be in the project. The first timeline is kept as
    /// [`Link::NotSet`], which stands for it.
    ///
    /// # Errors
    ///
    /// When `link` is not a timeline or a chapter playlist, or is not in the project.
    pub fn set_main_timeline(&mut self, link: &Link) -> Result<(), ProjectError> {
        let main = as_main(link).ok_or_else(|| {
            ProjectError::Invalid(
                "the main timeline is a timeline or a chapter playlist".to_string(),
            )
        })?;
        let there = match &main {
            Link::Timeline { id, .. } => self.timelines.contains_key(id),
            Link::ChapterPlaylist { id, .. } => self.chapter_playlists.contains_key(id),
            _ => false,
        };
        if !there {
            return Err(ProjectError::Invalid(
                "the main timeline is not in the project".to_string(),
            ));
        }
        let first = self.timelines.keys().next().map(|id| Link::Timeline {
            id: *id,
            chapter: 0,
        });
        self.settings.main_timeline = if first.as_ref() == Some(&main) {
            Link::NotSet
        } else {
            main
        };
        Ok(())
    }

    /// After `removed` (what [`Project::main_title`] named) left the project: as Encore, the main timeline becomes the
    /// title the first play plays (a timeline or a chapter playlist), else the first timeline.
    pub(crate) fn main_title_removed(&mut self) {
        self.settings.main_timeline = Link::NotSet;
        if let Some(main) = as_main(&self.settings.first_play.clone()) {
            let _ = self.set_main_timeline(&main);
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{Link, Project, TimelineId};
    use std::error::Error;

    fn project() -> Result<(Project, Vec<TimelineId>, u64), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("main-title")?;
        let clip = dir.join("clip.m2v");
        std::fs::write(&clip, b"not read")?;
        let mut project = Project::default();
        let video = project.add_asset(&clip)?;
        let mut timelines = Vec::new();
        for name in ["a", "b", "c"] {
            timelines.push(project.add_timeline(video, Some(name.to_string()))?);
        }
        let list = project.add_chapter_playlist(timelines[0], Some("a list".to_string()))?;
        Ok((project, timelines, list))
    }

    /// M6.1310: as Encore's, the main timeline is the first timeline until one is set, takes a timeline or a chapter
    /// playlist without its chapter or entry, and a DVD numbers the main timeline's title 1.
    #[test]
    fn the_main_timeline_is_the_first_until_one_is_set() -> Result<(), Box<dyn Error>> {
        let (mut project, timelines, list) = project()?;
        let [a, b, c] = [timelines[0], timelines[1], timelines[2]];
        assert_eq!(project.main_title(), Link::Timeline { id: a, chapter: 0 });
        assert_eq!(project.dvd_timeline_order(), vec![a, b, c]);
        project.set_main_timeline(&Link::Timeline { id: b, chapter: 3 })?;
        assert_eq!(
            project.settings.main_timeline,
            Link::Timeline { id: b, chapter: 0 }
        );
        assert_eq!(project.dvd_timeline_order(), vec![b, a, c]);
        // A chapter playlist (from an entry too) is kept whole and numbers nothing again.
        project.set_main_timeline(&Link::ChapterPlaylist {
            id: list,
            entry: Some(1),
        })?;
        assert_eq!(project.main_title(), Link::chapter_playlist(list));
        assert_eq!(project.dvd_timeline_order(), vec![a, b, c]);
        // The first timeline is kept unsaved.
        project.set_main_timeline(&Link::Timeline { id: a, chapter: 0 })?;
        assert_eq!(project.settings.main_timeline, Link::NotSet);
        for refused in [
            Link::NotSet,
            Link::Stop,
            Link::LastMenu,
            Link::Slideshow { id: 9 },
        ] {
            assert!(project.set_main_timeline(&refused).is_err(), "{refused:?}");
        }
        assert!(
            project
                .set_main_timeline(&Link::Timeline {
                    id: TimelineId(999),
                    chapter: 0
                })
                .is_err()
        );
        Ok(())
    }

    /// M6.1310: removing the main timeline makes the first play's title the main timeline, as Encore's.
    #[test]
    fn a_removed_main_timeline_becomes_the_first_plays_title() -> Result<(), Box<dyn Error>> {
        let (mut project, timelines, list) = project()?;
        let [a, b, c] = [timelines[0], timelines[1], timelines[2]];
        project.settings.first_play = Link::ChapterPlaylist {
            id: list,
            entry: Some(1),
        };
        project.set_main_timeline(&Link::Timeline { id: c, chapter: 0 })?;
        project.remove_timeline(c)?;
        assert_eq!(project.main_title(), Link::chapter_playlist(list));
        // Its chapter playlist goes with a timeline: with the first play gone too, the first timeline.
        project.remove_timeline(a)?;
        assert_eq!(project.settings.first_play, Link::NotSet);
        assert_eq!(project.main_title(), Link::Timeline { id: b, chapter: 0 });
        assert_eq!(project.settings.main_timeline, Link::NotSet);
        Ok(())
    }
}
