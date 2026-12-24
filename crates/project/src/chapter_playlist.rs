//! Chapter playlists (Encore's チャプター再生リスト): the chapters of one timeline, played in any order, as a title
//! of their own with an end action.
//!
//! On a DVD a chapter playlist is another PGC in the master timeline's title set that lists the same cells in the
//! chosen order (so it costs no disc space); on a Blu-ray it is another PlayList whose PlayItems are the chapter
//! spans of the master clip.

use crate::ids::TimelineId;
use crate::io::ProjectError;
use crate::link::{Link, LinkStreams};
use crate::lists::PlaylistItem;
use crate::model::Project;
use crate::user_ops::UserOp;
use serde::{Deserialize, Serialize};

/// The most entries in one chapter playlist (a DVD title has at most 99 programs).
pub const MAX_CHAPTER_PLAYLIST_ENTRIES: usize = 99;

/// How the entries play (Encore's 再生の種類).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum PlaybackOrder {
    /// In the listed order.
    #[default]
    Sequential,
    /// A random entry each time, repeating until stopped (the DVD "random" PG playback mode).
    Random,
    /// Every entry once in a random order (the DVD "shuffle" PG playback mode).
    Shuffle,
}

impl PlaybackOrder {
    /// Every order, in the order of Encore's list.
    pub const ALL: [PlaybackOrder; 3] = [
        PlaybackOrder::Sequential,
        PlaybackOrder::Random,
        PlaybackOrder::Shuffle,
    ];

    /// The name in command parameters.
    pub fn as_str(self) -> &'static str {
        match self {
            PlaybackOrder::Sequential => "sequential",
            PlaybackOrder::Random => "random",
            PlaybackOrder::Shuffle => "shuffle",
        }
    }

    /// Parses a command parameter.
    pub fn parse(text: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|order| order.as_str() == text)
    }
}

fn is_sequential(order: &PlaybackOrder) -> bool {
    *order == PlaybackOrder::Sequential
}

/// One chapter playlist.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ChapterPlaylist {
    /// Shared object id.
    pub id: u64,
    /// Display name.
    pub name: String,
    /// The master timeline whose chapters play.
    pub timeline: TimelineId,
    /// Entries: zero-based chapter indexes of the master timeline, in play order. A chapter may appear more than
    /// once.
    #[serde(default)]
    pub chapters: Vec<u32>,
    /// Action at the end.
    #[serde(default)]
    pub end_action: Link,
    /// The audio and subtitle the end action selects before it jumps (Encore's Specify Link, M6.1256).
    #[serde(default, skip_serializing_if = "LinkStreams::is_no_change")]
    pub end_action_streams: LinkStreams,
    /// The title's own parental level (M6.363): `None` the disc's, `Some(0)` none, `Some(1..=8)` that level.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parental_level: Option<u8>,
    /// Optional override link (Encore's 上書き).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub override_link: Option<Link>,
    /// The audio and subtitle the override selects before it jumps (M6.1256).
    #[serde(default, skip_serializing_if = "LinkStreams::is_no_change")]
    pub override_streams: LinkStreams,
    /// Free description (kept in the project only).
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub description: String,
    /// Remote operations prohibited while it plays (DVD).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub prohibited_ops: Vec<UserOp>,
    /// How the entries play.
    #[serde(default, skip_serializing_if = "is_sequential")]
    pub order: PlaybackOrder,
}

impl ChapterPlaylist {
    /// The entries as one-based program numbers of the master timeline, when every entry exists in `timeline`.
    pub fn program_numbers(&self, chapter_count: usize) -> Option<Vec<u16>> {
        self.chapters
            .iter()
            .map(|chapter| {
                let index = usize::try_from(*chapter).ok()?;
                (index < chapter_count).then(|| u16::try_from(index.checked_add(1)?).ok())?
            })
            .collect()
    }

    /// Whether a link can start it at `entry` (M6.1266): the whole list (`None`) or an entry it has.
    #[must_use]
    pub fn has_entry(&self, entry: Option<u32>) -> bool {
        entry.is_none_or(|entry| {
            usize::try_from(entry).is_ok_and(|entry| entry < self.chapters.len())
        })
    }
}

impl Project {
    /// Adds a chapter playlist of `timeline`. Without a name it is called after the timeline, like Encore's
    /// "<timeline> Chapter Playlist".
    pub fn add_chapter_playlist(
        &mut self,
        timeline: TimelineId,
        name: Option<String>,
    ) -> Result<u64, ProjectError> {
        let master = self
            .timelines
            .get(&timeline)
            .ok_or_else(|| ProjectError::Invalid("timeline does not exist".to_string()))?;
        // M6.1444: numbered as Encore numbers it ("Main Chapter Playlist 2").
        let base = self.words.chapter_playlist(&master.name);
        let name = name.unwrap_or_else(|| self.timeline_name(&base));
        let id = self.alloc_id()?;
        self.chapter_playlists.insert(
            id,
            ChapterPlaylist {
                parental_level: None,
                id,
                name,
                timeline,
                chapters: Vec::new(),
                end_action: Link::NotSet,
                end_action_streams: Default::default(),
                override_link: None,
                override_streams: Default::default(),
                description: String::new(),
                prohibited_ops: Vec::new(),
                order: PlaybackOrder::Sequential,
            },
        );
        Ok(id)
    }

    /// Borrows a chapter playlist.
    pub fn chapter_playlist(&self, id: u64) -> Option<&ChapterPlaylist> {
        self.chapter_playlists.get(&id)
    }

    /// Mutably borrows a chapter playlist.
    pub fn chapter_playlist_mut(&mut self, id: u64) -> Option<&mut ChapterPlaylist> {
        self.chapter_playlists.get_mut(&id)
    }

    /// Appends (or inserts at `at`) an entry for chapter `chapter` of the master timeline; returns its index. A link to
    /// a later entry follows it (M6.1266).
    pub fn add_chapter_playlist_entry(
        &mut self,
        id: u64,
        chapter: u32,
        at: Option<usize>,
    ) -> Result<usize, ProjectError> {
        let chapter_count = self.chapter_playlist_master_chapters(id)?;
        let index = usize::try_from(chapter)
            .map_err(|_| ProjectError::Invalid("chapter index out of range".to_string()))?;
        if index >= chapter_count {
            return Err(ProjectError::Invalid(
                "chapter index out of range".to_string(),
            ));
        }
        let playlist = self.chapter_playlist_mut_or_err(id)?;
        if playlist.chapters.len() >= MAX_CHAPTER_PLAYLIST_ENTRIES {
            return Err(ProjectError::Invalid(
                "chapter playlist has too many entries".to_string(),
            ));
        }
        let at = at.unwrap_or(playlist.chapters.len());
        if at > playlist.chapters.len() {
            return Err(ProjectError::Invalid(
                "entry index out of range".to_string(),
            ));
        }
        playlist.chapters.insert(at, chapter);
        self.remap_entry_links(id, &|old| Some(if old >= at { old + 1 } else { old }));
        Ok(at)
    }

    /// Removes entry `entry`. A link to it is no longer set (M6.1266: as a link to a removed chapter, M6.428), and a
    /// link to a later entry follows it.
    pub fn remove_chapter_playlist_entry(
        &mut self,
        id: u64,
        entry: usize,
    ) -> Result<(), ProjectError> {
        let playlist = self.chapter_playlist_mut_or_err(id)?;
        if entry >= playlist.chapters.len() {
            return Err(ProjectError::Invalid(
                "entry index out of range".to_string(),
            ));
        }
        let _ = playlist.chapters.remove(entry);
        self.remap_entry_links(id, &|old| match old.cmp(&entry) {
            std::cmp::Ordering::Less => Some(old),
            std::cmp::Ordering::Equal => None,
            std::cmp::Ordering::Greater => Some(old - 1),
        });
        Ok(())
    }

    /// Moves entry `from` so that it sits at `to` (Encore's 再生の順番 arrows and drag). Links to entries follow them
    /// (M6.1266, as Encore's).
    pub fn move_chapter_playlist_entry(
        &mut self,
        id: u64,
        from: usize,
        to: usize,
    ) -> Result<(), ProjectError> {
        let playlist = self.chapter_playlist_mut_or_err(id)?;
        if from >= playlist.chapters.len() || to >= playlist.chapters.len() {
            return Err(ProjectError::Invalid(
                "entry index out of range".to_string(),
            ));
        }
        let chapter = playlist.chapters.remove(from);
        playlist.chapters.insert(to, chapter);
        self.remap_entry_links(id, &|old| {
            Some(if old == from {
                to
            } else if from < old && old <= to {
                old - 1
            } else if to <= old && old < from {
                old + 1
            } else {
                old
            })
        });
        Ok(())
    }

    /// Renumbers the links to entries of chapter playlist `id` (M6.1266) and the playlists' items that play it from an
    /// entry (M6.1274): `map` gives each old entry its new index, `None` for an entry that went, whose links are no
    /// longer set and whose items go (as an item of a removed title goes).
    pub(crate) fn remap_entry_links(&mut self, id: u64, map: &dyn Fn(usize) -> Option<usize>) {
        let index = |entry: u32| -> Option<u32> {
            usize::try_from(entry)
                .ok()
                .and_then(map)
                .and_then(|new| u32::try_from(new).ok())
        };
        for playlist in self.playlists.values_mut() {
            playlist.remap_items(|item| match item {
                PlaylistItem::ChapterPlaylistEntry { id: list, entry } if list == id => {
                    index(entry).map(|entry| PlaylistItem::ChapterPlaylistEntry { id, entry })
                }
                other => Some(other),
            });
        }
        self.visit_links(|link| {
            if let Link::ChapterPlaylist {
                id: target,
                entry: Some(entry),
            } = link
                && *target == id
            {
                let new = usize::try_from(*entry)
                    .ok()
                    .and_then(map)
                    .and_then(|new| u32::try_from(new).ok());
                match new {
                    Some(new) => *entry = new,
                    None => *link = Link::NotSet,
                }
            }
        });
    }

    /// Sets how the entries play.
    pub fn set_chapter_playlist_order(
        &mut self,
        id: u64,
        order: PlaybackOrder,
    ) -> Result<(), ProjectError> {
        self.chapter_playlist_mut_or_err(id)?.order = order;
        Ok(())
    }

    /// The chapter playlists of `timeline`, in id order.
    pub fn chapter_playlists_of(&self, timeline: TimelineId) -> Vec<u64> {
        self.chapter_playlists
            .values()
            .filter(|playlist| playlist.timeline == timeline)
            .map(|playlist| playlist.id)
            .collect()
    }

    fn chapter_playlist_master_chapters(&self, id: u64) -> Result<usize, ProjectError> {
        let playlist = self
            .chapter_playlists
            .get(&id)
            .ok_or_else(|| ProjectError::Invalid("chapter playlist does not exist".to_string()))?;
        self.timelines
            .get(&playlist.timeline)
            .map(|timeline| timeline.chapters.len())
            .ok_or_else(|| ProjectError::Invalid("master timeline does not exist".to_string()))
    }

    fn chapter_playlist_mut_or_err(
        &mut self,
        id: u64,
    ) -> Result<&mut ChapterPlaylist, ProjectError> {
        self.chapter_playlists
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("chapter playlist does not exist".to_string()))
    }
}

#[cfg(test)]
mod tests {
    use super::{MAX_CHAPTER_PLAYLIST_ENTRIES, PlaybackOrder};
    use crate::link::Link;
    use crate::model::Project;
    use filmcraft_time::Tick;
    use std::error::Error;
    use std::path::Path;

    fn project() -> Result<(Project, crate::ids::TimelineId), Box<dyn Error>> {
        let mut project = Project::default();
        let asset = project.add_asset(Path::new("a.m2v"))?;
        let timeline = project.add_timeline(asset, Some("Feature".to_owned()))?;
        let _ = project.add_chapter(timeline, Tick(27_000_000 * 10 * 9408), None)?;
        let _ = project.add_chapter(timeline, Tick(27_000_000 * 20 * 9408), None)?;
        Ok((project, timeline))
    }

    #[test]
    fn entries_are_added_moved_and_removed() -> Result<(), Box<dyn Error>> {
        let (mut project, timeline) = project()?;
        let id = project.add_chapter_playlist(timeline, None)?;
        assert_eq!(
            project.chapter_playlist(id).map(|list| list.name.as_str()),
            Some("Feature Chapter Playlist")
        );

        assert_eq!(project.add_chapter_playlist_entry(id, 2, None)?, 0);
        assert_eq!(project.add_chapter_playlist_entry(id, 0, None)?, 1);
        assert_eq!(project.add_chapter_playlist_entry(id, 2, Some(0))?, 0);
        assert!(project.add_chapter_playlist_entry(id, 3, None).is_err());
        assert!(project.add_chapter_playlist_entry(id, 0, Some(9)).is_err());

        project.move_chapter_playlist_entry(id, 2, 0)?;
        let chapters = project
            .chapter_playlist(id)
            .map(|list| list.chapters.clone());
        assert_eq!(chapters, Some(vec![0, 2, 2]));
        assert_eq!(
            project
                .chapter_playlist(id)
                .and_then(|list| list.program_numbers(3)),
            Some(vec![1, 3, 3])
        );

        project.remove_chapter_playlist_entry(id, 1)?;
        assert!(project.remove_chapter_playlist_entry(id, 5).is_err());
        let chapters = project
            .chapter_playlist(id)
            .map(|list| list.chapters.clone());
        assert_eq!(chapters, Some(vec![0, 2]));

        project.set_chapter_playlist_order(id, PlaybackOrder::Shuffle)?;
        assert_eq!(
            project.chapter_playlist(id).map(|list| list.order),
            Some(PlaybackOrder::Shuffle)
        );
        Ok(())
    }

    #[test]
    fn the_entry_count_is_capped() -> Result<(), Box<dyn Error>> {
        let (mut project, timeline) = project()?;
        let id = project.add_chapter_playlist(timeline, None)?;
        for _ in 0..MAX_CHAPTER_PLAYLIST_ENTRIES {
            let _ = project.add_chapter_playlist_entry(id, 1, None)?;
        }
        assert!(project.add_chapter_playlist_entry(id, 1, None).is_err());
        Ok(())
    }

    #[test]
    fn removing_a_chapter_renumbers_entries() -> Result<(), Box<dyn Error>> {
        let (mut project, timeline) = project()?;
        let id = project.add_chapter_playlist(timeline, None)?;
        for chapter in [2, 1, 0, 2] {
            let _ = project.add_chapter_playlist_entry(id, chapter, None)?;
        }
        project.remove_chapter(timeline, 1)?;
        let chapters = project
            .chapter_playlist(id)
            .map(|list| list.chapters.clone());
        assert_eq!(chapters, Some(vec![1, 0, 1]));
        assert_eq!(
            project
                .chapter_playlist(id)
                .and_then(|list| list.program_numbers(2)),
            Some(vec![2, 1, 2])
        );
        Ok(())
    }

    /// The entries the links of `project`'s menu buttons go to, `None` for one no longer set.
    fn linked_entries(project: &Project) -> Vec<Option<u32>> {
        project
            .menus
            .values()
            .flat_map(|menu| &menu.buttons)
            .map(|button| match button.link {
                Link::ChapterPlaylist { entry, .. } => entry,
                _ => None,
            })
            .collect()
    }

    /// M6.1266: a link to an entry follows it when entries are added before it, moved, or removed before it, and is
    /// no longer set when its entry goes (with its chapter too); a link to the whole list stays.
    #[test]
    fn links_to_entries_follow_them() -> Result<(), Box<dyn Error>> {
        let (mut project, timeline) = project()?;
        let id = project.add_chapter_playlist(timeline, None)?;
        let other = project.add_chapter_playlist(timeline, None)?;
        for chapter in [2, 1, 0, 1] {
            let _ = project.add_chapter_playlist_entry(id, chapter, None)?;
            let _ = project.add_chapter_playlist_entry(other, chapter, None)?;
        }
        let menu = project.add_menu(None)?;
        for entry in 0..4 {
            let link = Link::ChapterPlaylist {
                id,
                entry: Some(entry),
            };
            let _ = project.add_button(menu, format!("{entry}"), None, link)?;
        }
        let _ = project.add_button(menu, "all".to_owned(), None, Link::chapter_playlist(id))?;
        let elsewhere = Link::ChapterPlaylist {
            id: other,
            entry: Some(3),
        };
        let _ = project.add_button(menu, "other".to_owned(), None, elsewhere.clone())?;
        assert_eq!(
            linked_entries(&project),
            [Some(0), Some(1), Some(2), Some(3), None, Some(3)]
        );

        // Chapters [0, 2, 1, 0, 1]: each link one on.
        let _ = project.add_chapter_playlist_entry(id, 0, Some(0))?;
        assert_eq!(
            linked_entries(&project),
            [Some(1), Some(2), Some(3), Some(4), None, Some(3)]
        );
        // The second entry (chapter 2) moved to the fourth place.
        project.move_chapter_playlist_entry(id, 1, 3)?;
        assert_eq!(
            project
                .chapter_playlist(id)
                .map(|list| list.chapters.clone()),
            Some(vec![0, 1, 0, 2, 1])
        );
        assert_eq!(
            linked_entries(&project),
            [Some(3), Some(1), Some(2), Some(4), None, Some(3)]
        );
        project.move_chapter_playlist_entry(id, 4, 0)?;
        assert_eq!(
            linked_entries(&project),
            [Some(4), Some(2), Some(3), Some(0), None, Some(3)]
        );
        // The first entry goes: the link to it is no longer set, the others follow.
        project.remove_chapter_playlist_entry(id, 0)?;
        assert_eq!(
            project
                .chapter_playlist(id)
                .map(|list| list.chapters.clone()),
            Some(vec![0, 1, 0, 2])
        );
        assert_eq!(
            linked_entries(&project),
            [Some(3), Some(1), Some(2), None, None, Some(3)]
        );
        let links: Vec<Link> = project
            .menus
            .values()
            .flat_map(|menu| &menu.buttons)
            .map(|button| button.link.clone())
            .collect();
        assert_eq!(links.get(3), Some(&Link::NotSet));
        assert_eq!(links.get(4), Some(&Link::chapter_playlist(id)));
        assert_eq!(links.get(5), Some(&elsewhere));

        // Removing the second chapter drops its entries ([0, 1, 0, 2] becomes [0, 0, 1], the other list's
        // [2, 1, 0, 1] becomes [1, 0]): the links to them go, the others follow.
        project.remove_chapter(timeline, 1)?;
        assert_eq!(
            project
                .chapter_playlist(id)
                .map(|list| list.chapters.clone()),
            Some(vec![0, 0, 1])
        );
        assert_eq!(
            project
                .chapter_playlist(other)
                .map(|list| list.chapters.clone()),
            Some(vec![1, 0])
        );
        assert_eq!(
            linked_entries(&project),
            [Some(2), None, Some(1), None, None, None]
        );
        Ok(())
    }

    #[test]
    fn playback_order_round_trips_its_names() {
        for order in PlaybackOrder::ALL {
            assert_eq!(PlaybackOrder::parse(order.as_str()), Some(order));
        }
        assert_eq!(PlaybackOrder::parse("loop"), None);
    }
}
