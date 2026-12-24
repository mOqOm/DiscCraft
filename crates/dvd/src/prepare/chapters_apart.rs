//! M6.1368: two chapters in one frame of the disc (chapters a frame of NTSC apart on a disc made PAL since, or a project
//! written by hand: a command puts none there). The build refused them ("chapter times must be strictly increasing", "chapter
//! playlist entry is empty") with nothing said by Project Check; it starts the later one a frame after the other now.

use disccraft_project::{Project, Tick, Timeline};
use std::borrow::Cow;

/// `project` with each chapter that starts in the frame of the one before it a frame after that; the project itself when it
/// has none. (Chapters at one time, or out of order, stay as they are: Project Check refuses them.)
pub(super) fn with_chapters_apart(project: &Project) -> Cow<'_, Project> {
    let mut made: Option<Project> = None;
    for timeline in project.timelines.values() {
        let Some(times) = apart(project, timeline) else {
            continue;
        };
        let out = made.get_or_insert_with(|| project.clone());
        if let Some(found) = out.timeline_mut(timeline.id) {
            for (chapter, time) in found.chapters.iter_mut().zip(times) {
                chapter.time = time;
            }
        }
    }
    made.map_or(Cow::Borrowed(project), Cow::Owned)
}

/// The times of the chapters of `timeline`, no two in one frame; `None` when they are so already.
fn apart(project: &Project, timeline: &Timeline) -> Option<Vec<Tick>> {
    let rate = project.settings.frame_rate();
    let frame = |time: Tick| rate.frame_at(rate.snap_nearest(time));
    let times: Vec<Tick> = timeline
        .chapters
        .iter()
        .map(|chapter| chapter.time)
        .collect();
    if !times.is_sorted_by(|one, next| one < next) {
        return None;
    }
    let mut last = i64::MIN;
    let mut changed = false;
    let apart = times
        .iter()
        .map(|time| {
            let own = frame(*time);
            if own > last {
                last = own;
                return *time;
            }
            changed = true;
            last = last.saturating_add(1);
            rate.tick_of(last)
        })
        .collect();
    changed.then_some(apart)
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::with_chapters_apart;
    use disccraft_project::{Chapter, Project, Tick, VideoStandard};
    use std::borrow::Cow;

    /// Chapters in one frame go a frame apart, each after the one before; others stay where they are, to the tick; those out
    /// of order are left for the check.
    #[test]
    fn chapters_in_one_frame_go_a_frame_apart() {
        let mut project = Project::default();
        project.settings.standard = VideoStandard::Pal;
        let rate = project.settings.frame_rate();
        let id = project.add_empty_timeline(None).unwrap();
        let set = |times: &[i64]| {
            let mut project = project.clone();
            project.timeline_mut(id).unwrap().chapters = times
                .iter()
                .map(|time| Chapter {
                    time: Tick(*time),
                    ..Chapter::default()
                })
                .collect();
            let made = with_chapters_apart(&project);
            let same = matches!(made, Cow::Borrowed(_));
            let chapters = &made.timeline(id).unwrap().chapters;
            let times: Vec<i64> = chapters.iter().map(|chapter| chapter.time.0).collect();
            (times, same)
        };
        let frame = |number: i64| rate.tick_of(number).0;
        // A frame of NTSC apart, and a tick; the one after them is in the way too.
        let ntsc = 8_475_667_200;
        let (times, same) = set(&[0, 1, 3 * ntsc, 4 * ntsc, 5 * ntsc, 100 * ntsc]);
        assert_eq!(
            times,
            [0, frame(1), 3 * ntsc, frame(4), frame(5), 100 * ntsc]
        );
        assert!(!same);
        for kept in [
            vec![0, frame(1), frame(2)],
            vec![0, frame(5), frame(5)],
            vec![0, frame(9), frame(5)],
        ] {
            assert_eq!(set(&kept), (kept, true));
        }
    }
}
