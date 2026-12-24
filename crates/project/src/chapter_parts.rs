//! M6.1310: a Blu-ray's chapter end actions (Encore's chapter End Action, docs/encore-behavior.md 9.77). A player runs
//! a movie object's commands only when its playlist ends, so a timeline whose chapters have end actions plays in parts,
//! each to the end of a chapter with one, as Encore's Blu-ray splits it; the Blu-ray build writes them and the preview
//! of a built disc counts them the same way.

use crate::ids::TimelineId;
use crate::model::{Project, Timeline};

impl Timeline {
    /// The first chapter (from 0) of each part a Blu-ray plays the timeline in: 0, then the chapter after each chapter
    /// with an end action but the last. Just `[0]` when it plays whole (a chapter's end action on its last chapter alone
    /// is its title's end).
    #[must_use]
    pub fn chapter_end_parts(&self) -> Vec<usize> {
        let count = self.chapters.len();
        std::iter::once(0)
            .chain(
                self.chapters
                    .iter()
                    .enumerate()
                    .filter(|(_, chapter)| !chapter.end_action.is_not_set())
                    .map(|(index, _)| index.saturating_add(1))
                    .filter(|first| *first < count),
            )
            .collect()
    }
}

impl Project {
    /// The playlists a Blu-ray build writes for the parts of its timelines (after the parental versions, before the
    /// menus), in their order: each one's timeline, parental version and first chapter (from 0). A timeline that plays
    /// whole has none. M6.1378: one with parental versions ([`Self::bd_parental_versions`]) has the parts of each of
    /// them, the top one (`Some(0)`, its own playlist's) first, then the others in the order of
    /// [`Timeline::parental_variants`]; one without has `None`.
    #[must_use]
    pub fn bd_chapter_parts(&self) -> Vec<(TimelineId, Option<usize>, usize)> {
        let versions = self.bd_parental_versions();
        self.timelines
            .values()
            .flat_map(|timeline| {
                let parts = timeline.chapter_end_parts();
                let below = versions.iter().filter(|(id, _)| *id == timeline.id).count();
                let kinds: Vec<Option<usize>> = if below == 0 {
                    vec![None]
                } else {
                    (0..=below).map(Some).collect()
                };
                let split = parts.len() > 1;
                kinds.into_iter().flat_map(move |version| {
                    parts
                        .clone()
                        .into_iter()
                        .filter(move |_| split)
                        .map(move |first| (timeline.id, version, first))
                })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use crate::link::Link;
    use crate::model::{Chapter, DiscKind, Project};
    use crate::{Tick, TimelineId};
    use std::error::Error;
    use std::path::Path;

    /// A timeline is split after each chapter with an end action but the last; one whose last chapter alone has one
    /// plays whole, as one without any does.
    #[test]
    fn a_timeline_is_split_after_its_chapters_end_actions() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        project.settings.kind = DiscKind::BluRay;
        let asset = project.add_asset(Path::new("movie.mp4"))?;
        let first = project.add_timeline(asset, None)?;
        let second = project.add_timeline(asset, None)?;
        for id in [first, second] {
            let found = project.timeline_mut(id).ok_or("timeline")?;
            for time in [30, 60, 90] {
                found.chapters.push(Chapter {
                    time: Tick(time),
                    ..Default::default()
                });
            }
        }
        let menu = Link::Timeline {
            id: TimelineId(first.0),
            chapter: 0,
        };
        let set = |project: &mut Project, id, chapter: usize| -> Result<(), Box<dyn Error>> {
            let found = project.timeline_mut(id).ok_or("timeline")?;
            found.chapters.get_mut(chapter).ok_or("chapter")?.end_action = menu.clone();
            Ok(())
        };
        assert!(project.bd_chapter_parts().is_empty());
        set(&mut project, second, 3)?;
        assert_eq!(
            project
                .timelines
                .get(&second)
                .map(|found| found.chapter_end_parts()),
            Some(vec![0])
        );
        assert!(project.bd_chapter_parts().is_empty());
        set(&mut project, first, 1)?;
        set(&mut project, second, 0)?;
        assert_eq!(
            project.bd_chapter_parts(),
            [
                (first, None, 0),
                (first, None, 2),
                (second, None, 0),
                (second, None, 1)
            ]
        );
        // M6.1378: with parental versions, the parts of each, the top one's first.
        let alternative = project.add_asset(Path::new("other.mp4"))?;
        let found = project.timeline_mut(first).ok_or("timeline")?;
        found.parental_chapters = vec![crate::ParentalChapter {
            chapter: 1,
            level: 6,
            alternative,
        }];
        let video = |project: &mut Project, id| -> Result<(), Box<dyn Error>> {
            project.assets.get_mut(&id).ok_or("asset")?.kind = crate::AssetKind::Video;
            Ok(())
        };
        video(&mut project, asset)?;
        video(&mut project, alternative)?;
        assert_eq!(
            project.bd_chapter_parts(),
            [
                (first, Some(0), 0),
                (first, Some(0), 2),
                (first, Some(1), 0),
                (first, Some(1), 2),
                (second, None, 0),
                (second, None, 1)
            ]
        );
        Ok(())
    }
}
