//! The project's named subtitle colour sets, shared (M6.1382, docs/encore-behavior.md 9.80, 9.102): in Encore a set
//! made with New in the Timeline Color Set dialog is the project's, and every timeline and slideshow whose Color Set is
//! that set shows it. Changing it for one changes it for all of them, and deleting it puts them on the Timeline Default.
//! Every DiscCraft timeline and slideshow on one keeps a copy in its `subtitle_colors` (with the set's name in
//! `subtitle_color_set_name`), so that the screen, the preview and the builds read their colours as before. As the
//! menus' named sets (M6.1377, `menu_named_sets.rs`).

use std::collections::BTreeMap;

use crate::lists::Slideshow;
use crate::{Project, ProjectError, SubtitleColorSet, Timeline, TimelineId};

/// What has a subtitle colour set: a timeline or a slideshow.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum SubtitleSetHolder {
    /// A timeline.
    Timeline(TimelineId),
    /// A slideshow, by its id.
    Slideshow(u64),
}

/// The named set and the colours of a timeline or a slideshow.
type Held<'a> = (Option<&'a str>, Option<SubtitleColorSet>);

/// The named set and the colours of every timeline and slideshow, to be changed.
fn holders_mut<'a>(
    timelines: &'a mut BTreeMap<TimelineId, Timeline>,
    slideshows: &'a mut BTreeMap<u64, Slideshow>,
) -> impl Iterator<Item = (&'a mut Option<String>, &'a mut Option<SubtitleColorSet>)> {
    let timelines = timelines.values_mut().map(|timeline| {
        (
            &mut timeline.subtitle_color_set_name,
            &mut timeline.subtitle_colors,
        )
    });
    let shows = slideshows
        .values_mut()
        .map(|show| (&mut show.subtitle_color_set_name, &mut show.subtitle_colors));
    timelines.chain(shows)
}

impl Timeline {
    /// The project's named subtitle colour set the timeline is on (M6.1382), if any.
    #[must_use]
    pub fn named_subtitle_set(&self) -> Option<&str> {
        self.subtitle_colors
            .and(self.subtitle_color_set_name.as_deref())
    }
}

impl Slideshow {
    /// The project's named subtitle colour set the show is on (M6.1382), if any.
    #[must_use]
    pub fn named_subtitle_set(&self) -> Option<&str> {
        self.subtitle_colors
            .and(self.subtitle_color_set_name.as_deref())
    }
}

impl Project {
    /// The named set and the colours of every timeline and slideshow.
    fn subtitle_set_holders(&self) -> BTreeMap<SubtitleSetHolder, Held<'_>> {
        let timelines = self.timelines.values().map(|timeline| {
            (
                SubtitleSetHolder::Timeline(timeline.id),
                (timeline.named_subtitle_set(), timeline.subtitle_colors),
            )
        });
        let shows = self.slideshows.values().map(|show| {
            (
                SubtitleSetHolder::Slideshow(show.id),
                (show.named_subtitle_set(), show.subtitle_colors),
            )
        });
        timelines.chain(shows).collect()
    }

    /// The project's named subtitle colour set `holder` is on (M6.1382), if any.
    #[must_use]
    pub fn named_subtitle_set_of(&self, holder: SubtitleSetHolder) -> Option<&str> {
        match holder {
            SubtitleSetHolder::Timeline(id) => self.timeline(id)?.named_subtitle_set(),
            SubtitleSetHolder::Slideshow(id) => self.slideshow(id)?.named_subtitle_set(),
        }
    }

    /// After an edit (`before` is the project as it was): a timeline or slideshow named for a set the project does not
    /// have keeps its colours as its own (Custom: one pasted from another project); then each named set in use becomes
    /// the set the edit gave it ([`Project::subtitle_color_sets`]), else the colours the edit gave a timeline or
    /// slideshow that was and is on it, and every one on it takes it. Run after every command.
    pub fn follow_named_subtitle_sets(&mut self, before: &Project) {
        let _ = self.drop_unknown_subtitle_set_names();
        let old = before.subtitle_set_holders();
        let now = self.subtitle_set_holders();
        let mut names: Vec<&str> = now.values().filter_map(|(name, _)| *name).collect();
        names.sort_unstable();
        names.dedup();
        let mut shared_sets = Vec::with_capacity(names.len());
        for name in names {
            let mut shared = self.subtitle_color_sets.get(name).copied();
            if shared == before.subtitle_color_sets.get(name).copied() {
                let given = now.iter().find_map(|(holder, (on, colors))| {
                    let (was_on, old_colors) = old.get(holder)?;
                    (*on == Some(name) && *was_on == Some(name) && colors != old_colors)
                        .then_some(*colors)
                        .flatten()
                });
                if given.is_some() {
                    shared = given;
                }
            }
            if let Some(set) = shared {
                shared_sets.push((name.to_owned(), set));
            }
        }
        for (name, set) in shared_sets {
            self.give_subtitle_set(&name, set);
        }
    }

    /// Reads the named sets of a project file's timelines and slideshows: one whose set is not in the file, or whose
    /// colours are not the set's, keeps them as its own (Custom), so that none looks otherwise. Returns how many it
    /// took off a set. Run on every project read.
    pub fn share_named_subtitle_sets(&mut self) -> usize {
        let mut moved = self.drop_unknown_subtitle_set_names();
        for (name, colors) in holders_mut(&mut self.timelines, &mut self.slideshows) {
            let Some(found) = name.as_deref() else {
                continue;
            };
            if self.subtitle_color_sets.get(found).copied() != *colors {
                *name = None;
                moved += 1;
            }
        }
        moved
    }

    /// Takes the set name off each timeline and slideshow that is not on a set of the project's by it (on the Timeline
    /// Default, or named for a set the project does not have), and returns how many of those had colours of their own.
    fn drop_unknown_subtitle_set_names(&mut self) -> usize {
        let mut dropped = 0;
        for (name, colors) in holders_mut(&mut self.timelines, &mut self.slideshows) {
            let Some(found) = name.as_deref() else {
                continue;
            };
            if !(colors.is_some() && self.subtitle_color_sets.contains_key(found)) {
                if colors.is_some() {
                    dropped += 1;
                }
                *name = None;
            }
        }
        dropped
    }

    /// Makes `set` the named subtitle colour set `name` and gives it to every timeline and slideshow on it.
    pub(crate) fn give_subtitle_set(&mut self, name: &str, set: SubtitleColorSet) {
        if let Some(kept) = self.subtitle_color_sets.get_mut(name) {
            *kept = set;
        }
        for (on, colors) in holders_mut(&mut self.timelines, &mut self.slideshows) {
            if on.as_deref() == Some(name) && colors.is_some() {
                *colors = Some(set);
            }
        }
    }

    /// Puts `holder` on the project's named subtitle colour set `name` (Encore's Color Set list), which `set` becomes
    /// when given: every timeline and slideshow on it changes. An error when there is no such timeline, slideshow or
    /// set, or `set` is not one.
    pub fn use_named_subtitle_set(
        &mut self,
        holder: SubtitleSetHolder,
        name: &str,
        set: Option<SubtitleColorSet>,
    ) -> Result<(), ProjectError> {
        let name = name.trim();
        crate::model::check_subtitle_opacity(set.as_ref())?;
        let Some(shared) = self
            .subtitle_color_sets
            .get(name)
            .copied()
            .map(|kept| set.unwrap_or(kept))
        else {
            return Err(ProjectError::Invalid(format!(
                "there is no colour set \"{name}\""
            )));
        };
        let (on, colors) = match holder {
            SubtitleSetHolder::Timeline(id) => self
                .timelines
                .get_mut(&id)
                .map(|timeline| {
                    (
                        &mut timeline.subtitle_color_set_name,
                        &mut timeline.subtitle_colors,
                    )
                })
                .ok_or_else(|| ProjectError::Invalid("timeline does not exist".to_string()))?,
            SubtitleSetHolder::Slideshow(id) => self
                .slideshows
                .get_mut(&id)
                .map(|show| (&mut show.subtitle_color_set_name, &mut show.subtitle_colors))
                .ok_or_else(|| ProjectError::Invalid("slideshow does not exist".to_string()))?,
        };
        *on = Some(name.to_owned());
        *colors = Some(shared);
        self.give_subtitle_set(name, shared);
        Ok(())
    }

    /// Takes `holder` off the named set it is on, keeping its colours as its own (Custom), so that colours given next
    /// are its own and not the set's.
    pub fn leave_named_subtitle_set(&mut self, holder: SubtitleSetHolder) {
        let on = match holder {
            SubtitleSetHolder::Timeline(id) => self
                .timelines
                .get_mut(&id)
                .map(|timeline| &mut timeline.subtitle_color_set_name),
            SubtitleSetHolder::Slideshow(id) => self
                .slideshows
                .get_mut(&id)
                .map(|show| &mut show.subtitle_color_set_name),
        };
        if let Some(on) = on {
            *on = None;
        }
    }

    /// Takes the named subtitle colour set out of the project (Encore's Delete in the Timeline Color Set dialog). The
    /// timelines and slideshows on it go to the Timeline Default, as in Encore (M6.1382; they kept a copy before).
    pub fn remove_subtitle_color_set(&mut self, name: &str) -> Result<(), ProjectError> {
        let name = name.trim();
        if self.subtitle_color_sets.remove(name).is_none() {
            return Err(ProjectError::Invalid(format!(
                "there is no colour set \"{name}\""
            )));
        }
        for (on, colors) in holders_mut(&mut self.timelines, &mut self.slideshows) {
            if on.as_deref() == Some(name) {
                *on = None;
                *colors = None;
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::SubtitleSetHolder;
    use crate::{Project, SubtitleColorSet, TimelineId};
    use std::error::Error;
    use std::path::Path;

    /// A colour set whose first group's fill is `rgb`.
    fn fill(rgb: [u8; 3]) -> SubtitleColorSet {
        let mut set = SubtitleColorSet::default();
        if let Some(group) = set.groups.first_mut() {
            group.fill.rgb = rgb;
        }
        set
    }

    fn colors(project: &Project, holders: &[SubtitleSetHolder]) -> Vec<SubtitleColorSet> {
        holders
            .iter()
            .map(|holder| match holder {
                SubtitleSetHolder::Timeline(id) => project.timeline_subtitle_colors(*id),
                SubtitleSetHolder::Slideshow(id) => project.subtitle_colors_or_default(
                    project.slideshow(*id).and_then(|show| show.subtitle_colors),
                ),
            })
            .collect()
    }

    fn names<'a>(project: &'a Project, holders: &[SubtitleSetHolder]) -> Vec<Option<&'a str>> {
        holders
            .iter()
            .map(|holder| project.named_subtitle_set_of(*holder))
            .collect()
    }

    /// M6.1382: a named subtitle set is shared by the timelines and slideshows on it, as in Encore. One put on it takes
    /// it; one put on it with colours, the set saved again, colours given to one on it or an edit's colours change it
    /// for every one on it; one of its own, on the Timeline Default or on another set stays; deleting it puts its
    /// timelines and slideshows on the Timeline Default; one named for a set the project does not have keeps its
    /// colours as its own.
    #[test]
    fn timelines_and_slideshows_on_a_named_set_share_it() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let video = project.add_asset(Path::new("clip.m2v"))?;
        let [a, b, own, plain] = [
            project.add_timeline(video, None)?,
            project.add_timeline(video, None)?,
            project.add_timeline(video, None)?,
            project.add_timeline(video, None)?,
        ];
        let show = project.add_slideshow(None)?;
        let other = project.add_slideshow(None)?;
        let (red, green, blue, grey) = (
            fill([255, 0, 0]),
            fill([0, 255, 0]),
            fill([0, 0, 255]),
            fill([90, 90, 90]),
        );
        let holders = [
            SubtitleSetHolder::Timeline(a),
            SubtitleSetHolder::Timeline(b),
            SubtitleSetHolder::Slideshow(show),
            SubtitleSetHolder::Timeline(own),
            SubtitleSetHolder::Timeline(plain),
            SubtitleSetHolder::Slideshow(other),
        ];
        let default = project.timeline_default_colors();
        project.save_subtitle_color_set("TS1", red)?;
        project.save_subtitle_color_set("TS2", blue)?;
        project.use_named_subtitle_set(holders[0], "TS1", None)?;
        project.use_named_subtitle_set(holders[1], " TS1 ", None)?;
        project.use_named_subtitle_set(holders[2], "TS1", None)?;
        project.use_named_subtitle_set(holders[5], "TS2", None)?;
        project.set_timeline_subtitle_colors(own, Some(grey))?;
        assert_eq!(
            names(&project, &holders),
            [
                Some("TS1"),
                Some("TS1"),
                Some("TS1"),
                None,
                None,
                Some("TS2")
            ]
        );
        assert_eq!(
            colors(&project, &holders),
            [red, red, red, grey, default, blue]
        );
        // Put on it with colours: the set changes for every one on it.
        project.use_named_subtitle_set(holders[1], "TS1", Some(green))?;
        assert_eq!(project.subtitle_color_sets.get("TS1"), Some(&green));
        assert_eq!(
            colors(&project, &holders),
            [green, green, green, grey, default, blue]
        );
        // Colours given to one on it (the Properties' rows, the dialog) are the set's, even the Timeline Default's.
        project.set_slideshow_subtitle_colors(show, Some(default))?;
        assert_eq!(
            colors(&project, &holders),
            [default, default, default, grey, default, blue]
        );
        assert_eq!(names(&project, &holders)[..3], [Some("TS1"); 3]);
        // An edit of one's colours is every one's on it.
        let before = project.clone();
        let changed = fill([1, 2, 3]);
        project.timelines.get_mut(&b).ok_or("b")?.subtitle_colors = Some(changed);
        project.follow_named_subtitle_sets(&before);
        assert_eq!(project.subtitle_color_sets.get("TS1"), Some(&changed));
        assert_eq!(colors(&project, &holders[..3]), [changed; 3]);
        // The set saved again under its name.
        project.save_subtitle_color_set("TS1", red)?;
        assert_eq!(colors(&project, &holders[..3]), [red; 3]);
        // Back on the Timeline Default: it leaves the set, which stays.
        project.set_timeline_subtitle_colors(a, None)?;
        assert_eq!(
            names(&project, &holders)[..3],
            [None, Some("TS1"), Some("TS1")]
        );
        project.use_named_subtitle_set(holders[0], "TS1", None)?;
        // A set that is not one, none of that name, or nothing to put on it changes nothing.
        let mut bad = red;
        if let Some(group) = bad.groups.first_mut() {
            group.fill.opacity = 101;
        }
        assert!(
            project
                .use_named_subtitle_set(holders[3], "TS1", Some(bad))
                .is_err()
        );
        assert!(
            project
                .use_named_subtitle_set(holders[3], "Nothing", None)
                .is_err()
        );
        assert!(
            project
                .use_named_subtitle_set(SubtitleSetHolder::Timeline(TimelineId(999)), "TS1", None)
                .is_err()
        );
        assert!(
            project
                .use_named_subtitle_set(SubtitleSetHolder::Slideshow(999), "TS1", None)
                .is_err()
        );
        assert_eq!(colors(&project, &holders[3..4]), [grey]);
        // Left: its colours stay, its own.
        project.leave_named_subtitle_set(holders[1]);
        project.set_timeline_subtitle_colors(b, Some(blue))?;
        assert_eq!(project.subtitle_color_sets.get("TS1"), Some(&red));
        assert_eq!(colors(&project, &holders[..3]), [red, blue, red]);
        project.use_named_subtitle_set(holders[1], "TS1", None)?;
        // Deleted: those on it go to the Timeline Default.
        project.remove_subtitle_color_set("TS1")?;
        assert_eq!(
            names(&project, &holders),
            [None, None, None, None, None, Some("TS2")]
        );
        assert_eq!(
            colors(&project, &holders),
            [default, default, default, grey, default, blue]
        );
        assert!(project.remove_subtitle_color_set("TS1").is_err());
        // One named for a set the project does not have (pasted from another project) keeps its colours.
        let before = project.clone();
        project
            .timelines
            .get_mut(&own)
            .ok_or("own")?
            .subtitle_color_set_name = Some("Elsewhere".to_owned());
        project.follow_named_subtitle_sets(&before);
        let timeline = project.timeline(own).ok_or("own")?;
        assert_eq!(
            (timeline.subtitle_colors, &timeline.subtitle_color_set_name),
            (Some(grey), &None)
        );
        Ok(())
    }

    /// M6.1382: a project file whose timeline or slideshow names a set it does not have, or one of other colours than
    /// its own, is read with those colours its own, so that none looks otherwise; one on its set stays on it.
    #[test]
    fn a_file_s_named_subtitle_sets_are_read_without_changing_a_timeline()
    -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let video = project.add_asset(Path::new("clip.m2v"))?;
        let [on, missing] = [
            project.add_timeline(video, None)?,
            project.add_timeline(video, None)?,
        ];
        let show = project.add_slideshow(None)?;
        let (red, blue) = (fill([255, 0, 0]), fill([0, 0, 255]));
        project.save_subtitle_color_set("TS1", red)?;
        for (id, name) in [(on, "TS1"), (missing, "Gone")] {
            let timeline = project.timelines.get_mut(&id).ok_or("timeline")?;
            timeline.subtitle_colors = Some(red);
            timeline.subtitle_color_set_name = Some(name.to_owned());
        }
        let slideshow = project.slideshows.get_mut(&show).ok_or("show")?;
        slideshow.subtitle_colors = Some(blue);
        slideshow.subtitle_color_set_name = Some("TS1".to_owned());
        assert_eq!(project.share_named_subtitle_sets(), 2);
        let holders = [
            SubtitleSetHolder::Timeline(on),
            SubtitleSetHolder::Timeline(missing),
            SubtitleSetHolder::Slideshow(show),
        ];
        assert_eq!(names(&project, &holders), [Some("TS1"), None, None]);
        assert_eq!(colors(&project, &holders), [red, red, blue]);
        Ok(())
    }
}
