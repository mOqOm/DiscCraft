//! The names Encore gives the items it makes and copies (M6.1444, measured in Encore CS6: encore-behavior.md 9.113).
//!
//! A new item takes its kind's name (an empty timeline "Untitled Timeline", a timeline of a file the asset's name, a
//! slideshow "Untitled Slideshow", a chapter playlist "<timeline> Chapter Playlist", a playlist "Untitled Playlist",
//! a folder "Untitled Folder", a menu its own), and when an item already has that name, the name with the lowest
//! number after it that no item has: "Untitled Timeline 2", then "Untitled Timeline 3"; the number of an item taken
//! away (or undone) is given again, and the plain name first. A copy (Edit ▸ Duplicate) is "<name> copy", numbered
//! the same way ("Main copy 2"; a copy of "Main copy" is "Main copy copy"). Names are compared as they are written
//! ("untitled timeline 4" leaves "Untitled Timeline 4" free).
//!
//! Which names count: timelines, slideshows and chapter playlists count each other's; playlists, menus and folders
//! count only their own kind's, a folder only the folders in the same folder. A name typed for an item, or given to it
//! afterwards, is kept as it is, even when another item has it.
//!
//! A menu (M6.1450) is named here among the menus the project has; the engine's session names one made by a command
//! among the names it gave new menus since the project was opened instead (`Session::new_menu_name`): Encore gives a
//! menu the name of the copy of the library's PSD it makes for it, and the copy of one deleted or undone stays the
//! project's until it is opened again.

use std::collections::HashSet;

use crate::model::Project;

/// `base` when no name in `taken` is it, else `base` with the lowest number from 2 after it that no name in `taken`
/// is. (The engine numbers a new menu with it among the names its session gave, M6.1450.)
#[must_use]
pub fn free_name<'a>(base: &str, taken: impl IntoIterator<Item = &'a str>) -> String {
    let taken: HashSet<&str> = taken.into_iter().collect();
    if !taken.contains(base) {
        return base.to_owned();
    }
    // Of the `taken.len()` numbers from 2 on, and one more, at least one is free.
    let last = taken.len().saturating_add(2);
    (2..=last)
        .map(|number| format!("{base} {number}"))
        .find(|candidate| !taken.contains(candidate.as_str()))
        .unwrap_or_else(|| format!("{base} {last}"))
}

impl Project {
    /// The names timelines, slideshows and chapter playlists count for each other's names.
    fn timeline_like_names(&self) -> impl Iterator<Item = &str> {
        let timelines = self.timelines.values().map(|found| found.name.as_str());
        let slideshows = self.slideshows.values().map(|found| found.name.as_str());
        let lists = self
            .chapter_playlists
            .values()
            .map(|found| found.name.as_str());
        timelines.chain(slideshows).chain(lists)
    }

    /// The name a new timeline, slideshow or chapter playlist called `base` gets: `base`, or `base 2`, … when a
    /// timeline, a slideshow or a chapter playlist has it.
    #[must_use]
    pub fn timeline_name(&self, base: &str) -> String {
        free_name(base, self.timeline_like_names())
    }

    /// The name a new playlist gets (what Encore's New Playlist Name dialog shows first): "Untitled Playlist", or
    /// "Untitled Playlist 2", … when a playlist has it.
    #[must_use]
    pub fn untitled_playlist(&self) -> String {
        let taken = self.playlists.values().map(|found| found.name.as_str());
        free_name(self.words.untitled_playlist(), taken)
    }

    /// The name a new folder in `parent` (`None`: the top level) gets (what Encore's New Folder Name dialog shows
    /// first): "Untitled Folder", or "Untitled Folder 2", … when a folder there has it.
    #[must_use]
    pub fn untitled_folder(&self, parent: Option<u64>) -> String {
        let taken = self
            .folders
            .values()
            .filter(|found| found.parent == parent)
            .map(|found| found.name.as_str());
        free_name(self.words.untitled_folder(), taken)
    }

    /// The name a new menu called `base` gets: `base`, or `base 2`, … when a menu has it.
    #[must_use]
    pub fn menu_name(&self, base: &str) -> String {
        free_name(base, self.menus.values().map(|found| found.name.as_str()))
    }

    /// The name of a copy of a timeline, slideshow or chapter playlist named `name`.
    pub(crate) fn timeline_copy_name(&self, name: &str) -> String {
        self.timeline_name(&self.words.copy_of(name))
    }

    /// The name of a copy of the playlist named `name`.
    pub(crate) fn playlist_copy_name(&self, name: &str) -> String {
        let taken = self.playlists.values().map(|found| found.name.as_str());
        free_name(&self.words.copy_of(name), taken)
    }

    /// The name of a copy of the menu named `name`.
    pub(crate) fn menu_copy_name(&self, name: &str) -> String {
        self.menu_name(&self.words.copy_of(name))
    }
}

#[cfg(test)]
mod tests {
    use super::free_name;
    use crate::{Project, Words};
    use std::error::Error;
    use std::path::Path;

    #[test]
    fn a_taken_name_takes_the_lowest_free_number() {
        assert_eq!(free_name("A", []), "A");
        assert_eq!(free_name("A", ["A"]), "A 2");
        assert_eq!(free_name("A", ["A", "A 2", "A 4"]), "A 3");
        assert_eq!(free_name("A", ["A 2"]), "A");
        assert_eq!(free_name("A", ["a", "A"]), "A 2");
        assert_eq!(free_name("A", ["A", "a 2"]), "A 2");
        assert_eq!(free_name("", [""]), " 2");
    }

    /// Encore CS6 (encore-behavior.md 9.113): new empty timelines, a timeline taken away and one renamed in small
    /// letters, timelines of a file, slideshows and chapter playlists that count each other's names, and a playlist
    /// and a menu that do not.
    #[test]
    fn new_timelines_slideshows_and_chapter_playlists_count_each_others_names()
    -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let name = |project: &Project, id: crate::TimelineId| {
            project
                .timeline(id)
                .map(|found| found.name.clone())
                .unwrap_or_default()
        };
        let first = project.add_empty_timeline(None)?;
        let second = project.add_empty_timeline(None)?;
        let third = project.add_empty_timeline(None)?;
        assert_eq!(
            [&first, &second, &third].map(|id| name(&project, *id)),
            [
                "Untitled Timeline",
                "Untitled Timeline 2",
                "Untitled Timeline 3"
            ]
        );
        project.remove_timeline(second)?;
        let again = project.add_empty_timeline(None)?;
        assert_eq!(name(&project, again), "Untitled Timeline 2");
        project.remove_timeline(first)?;
        let plain = project.add_empty_timeline(None)?;
        assert_eq!(name(&project, plain), "Untitled Timeline");

        let video = project.add_asset(Path::new("amoved.m2t"))?;
        let of_file = project.add_timeline(video, None)?;
        let lower = project.add_timeline(video, None)?;
        assert_eq!(name(&project, of_file), "amoved");
        assert_eq!(name(&project, lower), "amoved 2");
        if let Some(found) = project.timeline_mut(lower) {
            found.name = "untitled timeline 4".to_owned();
        }
        let fourth = project.add_empty_timeline(None)?;
        assert_eq!(name(&project, fourth), "Untitled Timeline 4");

        // A slideshow named as the next timeline would be, and a timeline named as the next slideshow would be.
        let show = project.add_slideshow(None)?;
        assert_eq!(
            project.slideshow(show).map(|found| found.name.as_str()),
            Some("Untitled Slideshow")
        );
        if let Some(found) = project.slideshows.get_mut(&show) {
            found.name = "Untitled Timeline 5".to_owned();
        }
        let sixth = project.add_empty_timeline(None)?;
        assert_eq!(name(&project, sixth), "Untitled Timeline 6");
        if let Some(found) = project.timeline_mut(sixth) {
            found.name = "Untitled Slideshow".to_owned();
        }
        let next_show = project.add_slideshow(None)?;
        assert_eq!(
            project
                .slideshow(next_show)
                .map(|found| found.name.as_str()),
            Some("Untitled Slideshow 2")
        );

        // Chapter playlists: of the same timeline, and one named as the next timeline would be.
        let list = project.add_chapter_playlist(of_file, None)?;
        let list_two = project.add_chapter_playlist(of_file, None)?;
        let list_name = |project: &Project, id: u64| {
            project
                .chapter_playlists
                .get(&id)
                .map(|found| found.name.clone())
                .unwrap_or_default()
        };
        assert_eq!(list_name(&project, list), "amoved Chapter Playlist");
        assert_eq!(list_name(&project, list_two), "amoved Chapter Playlist 2");
        if let Some(found) = project.chapter_playlists.get_mut(&list_two) {
            found.name = "Untitled Timeline 6".to_owned();
        }
        let seventh = project.add_empty_timeline(None)?;
        assert_eq!(name(&project, seventh), "Untitled Timeline 7");

        // A playlist's or a menu's name leaves a timeline's free.
        let playlist = project.add_playlist(Some("Untitled Timeline 8".to_owned()))?;
        let menu = project.add_menu(Some("Untitled Timeline 8".to_owned()))?;
        let eighth = project.add_empty_timeline(None)?;
        assert_eq!(name(&project, eighth), "Untitled Timeline 8");
        assert!(project.playlists.contains_key(&playlist) && project.menu(menu).is_some());
        Ok(())
    }

    /// Encore CS6 (encore-behavior.md 9.113): playlists, menus and folders count only their own kind's names (a folder
    /// those of the folders beside it), and a name given is kept even when another item has it.
    #[test]
    fn playlists_menus_and_folders_count_their_own_kinds_names() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let _ = project.add_slideshow(Some("Untitled Playlist".to_owned()))?;
        assert_eq!(project.untitled_playlist(), "Untitled Playlist");
        let first = project.add_playlist(None)?;
        let typed = project.add_playlist(Some("Untitled Playlist".to_owned()))?;
        let second = project.add_playlist(None)?;
        let playlist_name = |id: u64| {
            project
                .playlist(id)
                .map(|found| found.name.clone())
                .unwrap_or_default()
        };
        assert_eq!(
            [first, typed, second].map(playlist_name),
            [
                "Untitled Playlist",
                "Untitled Playlist",
                "Untitled Playlist 2"
            ]
        );
        let video = project.add_asset(Path::new("movie.mpg"))?;
        let timeline = project.add_timeline(video, None)?;
        let list =
            project.add_chapter_playlist(timeline, Some("Untitled Playlist 3".to_owned()))?;
        assert_eq!(project.untitled_playlist(), "Untitled Playlist 3");
        assert!(project.chapter_playlists.contains_key(&list));

        let menu = project.add_menu(None)?;
        let _ = project.add_timeline(video, Some("Menu 2".to_owned()))?;
        let menu_two = project.add_menu(None)?;
        let menu_name = |project: &Project, id: crate::MenuId| {
            project
                .menu(id)
                .map(|found| found.name.clone())
                .unwrap_or_default()
        };
        assert_eq!(menu_name(&project, menu), "Menu");
        assert_eq!(menu_name(&project, menu_two), "Menu 2");
        assert_eq!(
            project.menu_name("PAL_Blue Sky Menu WIDE"),
            "PAL_Blue Sky Menu WIDE"
        );

        let _ = project.add_playlist(Some("Untitled Folder 2".to_owned()))?;
        let folder = project.add_folder(None, None)?;
        let folder_two = project.add_folder(None, None)?;
        let inside = project.add_folder(None, Some(folder))?;
        let folder_name = |id: u64| {
            project
                .folders
                .get(&id)
                .map(|found| found.name.clone())
                .unwrap_or_default()
        };
        assert_eq!(
            [folder, folder_two, inside].map(folder_name),
            ["Untitled Folder", "Untitled Folder 2", "Untitled Folder"]
        );
        assert_eq!(project.untitled_folder(Some(folder)), "Untitled Folder 2");
        assert_eq!(project.untitled_folder(None), "Untitled Folder 3");
        Ok(())
    }

    /// Encore CS6 (encore-behavior.md 9.113): Edit ▸ Duplicate names the copy "<name> copy", numbered in the names its
    /// kind counts.
    #[test]
    fn a_copy_is_named_name_copy() -> Result<(), Box<dyn Error>> {
        use crate::Duplicate;
        let mut project = Project::default();
        let video = project.add_asset(Path::new("amoved.m2t"))?;
        let timeline = project.add_timeline(video, None)?;
        let copy = |project: &mut Project, of: Duplicate| -> Result<String, Box<dyn Error>> {
            let made = project.duplicate(of)?;
            let name = match made {
                Duplicate::Timeline(id) => project.timeline(id).map(|found| found.name.clone()),
                Duplicate::Menu(id) => project.menu(id).map(|found| found.name.clone()),
                Duplicate::Slideshow(id) => project.slideshow(id).map(|found| found.name.clone()),
                Duplicate::Playlist(id) => project.playlist(id).map(|found| found.name.clone()),
                Duplicate::ChapterPlaylist(id) => project
                    .chapter_playlists
                    .get(&id)
                    .map(|found| found.name.clone()),
            };
            Ok(name.unwrap_or_default())
        };
        assert_eq!(
            copy(&mut project, Duplicate::Timeline(timeline))?,
            "amoved copy"
        );
        assert_eq!(
            copy(&mut project, Duplicate::Timeline(timeline))?,
            "amoved copy 2"
        );
        let first_copy = project
            .timelines
            .values()
            .find(|found| found.name == "amoved copy")
            .map(|found| found.id)
            .ok_or("no copy")?;
        assert_eq!(
            copy(&mut project, Duplicate::Timeline(first_copy))?,
            "amoved copy copy"
        );
        let numbered = project.add_empty_timeline(Some("Untitled Timeline 2".to_owned()))?;
        assert_eq!(
            copy(&mut project, Duplicate::Timeline(numbered))?,
            "Untitled Timeline 2 copy"
        );
        // A slideshow with the name the copy would take.
        let show = project.add_slideshow(Some("Untitled Timeline 2 copy 2".to_owned()))?;
        assert_eq!(
            copy(&mut project, Duplicate::Timeline(numbered))?,
            "Untitled Timeline 2 copy 3"
        );
        assert_eq!(
            copy(&mut project, Duplicate::Slideshow(show))?,
            "Untitled Timeline 2 copy 2 copy"
        );
        let menu = project.add_menu(Some("PAL_Blue Sky Menu WIDE".to_owned()))?;
        assert_eq!(
            copy(&mut project, Duplicate::Menu(menu))?,
            "PAL_Blue Sky Menu WIDE copy"
        );
        let playlist = project.add_playlist(None)?;
        assert_eq!(
            copy(&mut project, Duplicate::Playlist(playlist))?,
            "Untitled Playlist copy"
        );
        let list = project.add_chapter_playlist(timeline, None)?;
        assert_eq!(
            copy(&mut project, Duplicate::ChapterPlaylist(list))?,
            "amoved Chapter Playlist copy"
        );
        Ok(())
    }

    /// In Japanese: DiscCraft's own words ("名称未設定の…", "… のコピー"), numbered as in English.
    #[test]
    fn the_names_follow_the_words() -> Result<(), Box<dyn Error>> {
        let mut project = Project {
            words: Words::Japanese,
            ..Project::default()
        };
        let first = project.add_empty_timeline(None)?;
        let second = project.add_empty_timeline(None)?;
        let copy = project.duplicate(crate::Duplicate::Timeline(first))?;
        let names: Vec<String> = [first, second, crate::TimelineId(copy.id())]
            .iter()
            .filter_map(|id| project.timeline(*id).map(|found| found.name.clone()))
            .collect();
        assert_eq!(
            names,
            [
                "名称未設定のタイムライン",
                "名称未設定のタイムライン 2",
                "名称未設定のタイムライン のコピー"
            ]
        );
        assert_eq!(project.untitled_playlist(), "名称未設定のプレイリスト");
        assert_eq!(project.untitled_folder(None), "名称未設定のフォルダー");
        Ok(())
    }
}
