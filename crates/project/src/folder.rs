//! Folders of the Project panel (Encore's folders): any item can sit in a folder and folders nest. Folders
//! only organise the panel; nothing of them reaches the disc.

use crate::io::ProjectError;
use crate::model::Project;
use serde::{Deserialize, Serialize};

/// The most folders in a project.
pub const MAX_FOLDERS: usize = 999;

/// A folder of the Project panel.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Folder {
    /// Shared object id.
    pub id: u64,
    /// Display name.
    pub name: String,
    /// The folder this one sits in; `None` at the root.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub parent: Option<u64>,
}

impl Project {
    /// Adds a folder (at the root, or inside `parent`).
    pub fn add_folder(
        &mut self,
        name: Option<String>,
        parent: Option<u64>,
    ) -> Result<u64, ProjectError> {
        if self.folders.len() >= MAX_FOLDERS {
            return Err(ProjectError::Invalid("too many folders".to_string()));
        }
        if let Some(parent) = parent
            && !self.folders.contains_key(&parent)
        {
            return Err(ProjectError::Invalid(
                "parent folder does not exist".to_string(),
            ));
        }
        let id = self.alloc_id()?;
        let name = name
            .map(|name| name.trim().to_string())
            .filter(|name| !name.is_empty())
            .unwrap_or_else(|| self.untitled_folder(parent));
        let _ = self.folders.insert(id, Folder { id, name, parent });
        Ok(id)
    }

    /// Renames a folder.
    pub fn rename_folder(&mut self, id: u64, name: &str) -> Result<(), ProjectError> {
        let name = name.trim();
        if name.is_empty() {
            return Err(ProjectError::Invalid(
                "folder name must not be empty".to_string(),
            ));
        }
        let folder = self
            .folders
            .get_mut(&id)
            .ok_or_else(|| ProjectError::Invalid("folder does not exist".to_string()))?;
        folder.name = name.to_string();
        Ok(())
    }

    /// Removes a folder; what was inside moves to the folder's parent.
    pub fn remove_folder(&mut self, id: u64) -> Result<(), ProjectError> {
        let parent = self
            .folders
            .remove(&id)
            .ok_or_else(|| ProjectError::Invalid("folder does not exist".to_string()))?
            .parent;
        for folder in self.folders.values_mut() {
            if folder.parent == Some(id) {
                folder.parent = parent;
            }
        }
        let inside: Vec<u64> = self
            .placements
            .iter()
            .filter(|(_, folder)| **folder == id)
            .map(|(item, _)| *item)
            .collect();
        for item in inside {
            match parent {
                Some(parent) => {
                    let _ = self.placements.insert(item, parent);
                }
                None => {
                    let _ = self.placements.remove(&item);
                }
            }
        }
        Ok(())
    }

    /// Removes a folder with everything in it, at any depth, as Encore clears a folder (M6.1269): the folders in it,
    /// the timelines, menus, slideshows, playlists and chapter playlists, as [`Project::remove_timeline`] and the others remove them,
    /// then the assets. Nothing changes while something outside the folder uses an asset in it
    /// ([`Project::folder_user`]).
    pub fn remove_folder_with_contents(&mut self, id: u64) -> Result<(), ProjectError> {
        let mut trial = self.clone();
        if let Some((asset, user)) = trial.clear_folder(id)? {
            return Err(ProjectError::Invalid(format!(
                "asset {asset} in the folder is used by {user}"
            )));
        }
        *self = trial;
        Ok(())
    }

    /// What keeps folder `id` from [`Project::remove_folder_with_contents`]: an asset in it that something outside
    /// the folder uses, and the name of that user (`None` when nothing does, or when there is no such folder).
    pub fn folder_user(&self, id: u64) -> Option<(crate::ids::AssetId, String)> {
        let mut trial = self.clone();
        trial.clear_folder(id).ok().flatten()
    }

    /// [`Project::remove_folder_with_contents`] on this project, whatever it leaves when an asset of the folder is
    /// in use (that asset and its user).
    fn clear_folder(
        &mut self,
        id: u64,
    ) -> Result<Option<(crate::ids::AssetId, String)>, ProjectError> {
        use crate::ids::{AssetId, MenuId, TimelineId};
        if !self.folders.contains_key(&id) {
            return Err(ProjectError::Invalid("folder does not exist".to_string()));
        }
        let folders: Vec<u64> = self
            .folders
            .keys()
            .copied()
            .filter(|folder| self.folder_is_inside(*folder, id))
            .collect();
        let items: Vec<u64> = self
            .placements
            .iter()
            .filter(|(_, folder)| folders.contains(folder))
            .map(|(item, _)| *item)
            .collect();
        // What uses assets first: a timeline in the folder frees the assets it plays.
        for item in &items {
            let item = *item;
            let _ = if self.timelines.contains_key(&TimelineId(item)) {
                self.remove_timeline(TimelineId(item))
            } else if self.menus.contains_key(&MenuId(item)) {
                self.remove_menu(MenuId(item))
            } else if self.slideshows.contains_key(&item) {
                self.remove_slideshow(item)
            } else if self.playlists.contains_key(&item) {
                self.remove_playlist(item)
            } else if self.chapter_playlists.contains_key(&item) {
                self.remove_chapter_playlist(item)
            } else {
                Ok(())
            };
        }
        for item in &items {
            let asset = AssetId(*item);
            if !self.assets.contains_key(&asset) {
                continue;
            }
            if let Some(user) = self.asset_user(asset) {
                return Ok(Some((asset, user)));
            }
            self.remove_asset(asset)?;
        }
        for folder in folders {
            let _ = self.folders.remove(&folder);
        }
        Ok(None)
    }

    /// Moves an item (an asset, timeline, menu, slideshow, playlist, chapter playlist or folder) into `folder`, or to the
    /// root with `None`. A folder cannot move into itself or one of its own folders.
    pub fn move_to_folder(&mut self, item: u64, folder: Option<u64>) -> Result<(), ProjectError> {
        if let Some(folder) = folder
            && !self.folders.contains_key(&folder)
        {
            return Err(ProjectError::Invalid("folder does not exist".to_string()));
        }
        if self.folders.contains_key(&item) {
            if let Some(target) = folder
                && (target == item || self.folder_is_inside(target, item))
            {
                return Err(ProjectError::Invalid(
                    "a folder cannot move into itself".to_string(),
                ));
            }
            if let Some(moving) = self.folders.get_mut(&item) {
                moving.parent = folder;
            }
            return Ok(());
        }
        if !self.item_exists(item) {
            return Err(ProjectError::Invalid(format!("item {item} does not exist")));
        }
        match folder {
            Some(folder) => {
                let _ = self.placements.insert(item, folder);
            }
            None => {
                let _ = self.placements.remove(&item);
            }
        }
        Ok(())
    }

    /// The folder an item sits in (`None` at the root, or when the folder is gone).
    pub fn folder_of(&self, item: u64) -> Option<u64> {
        self.placements
            .get(&item)
            .copied()
            .filter(|folder| self.folders.contains_key(folder))
    }

    /// Whether an id names an asset, timeline, menu, slideshow, playlist or chapter playlist (M6.1518: a folder holds
    /// one too, as Encore's: docs/encore-behavior.md 9.132; it was refused, “item … does not exist”).
    pub fn item_exists(&self, id: u64) -> bool {
        self.assets.contains_key(&crate::ids::AssetId(id))
            || self.timelines.contains_key(&crate::ids::TimelineId(id))
            || self.menus.contains_key(&crate::ids::MenuId(id))
            || self.slideshows.contains_key(&id)
            || self.playlists.contains_key(&id)
            || self.chapter_playlists.contains_key(&id)
    }

    /// Whether `folder` is `ancestor` or sits (at any depth) inside it.
    pub fn folder_is_inside(&self, folder: u64, ancestor: u64) -> bool {
        let mut current = Some(folder);
        // Bounded by the folder count, so a damaged file cannot loop forever.
        for _ in 0..=self.folders.len() {
            match current {
                Some(id) if id == ancestor => return true,
                Some(id) => current = self.folders.get(&id).and_then(|folder| folder.parent),
                None => return false,
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use crate::Project;
    use std::error::Error;

    #[test]
    fn folders_nest_and_hold_items() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let menu = project.add_menu(Some("Main".to_string()))?;
        let root = project.add_folder(Some("Menus".to_string()), None)?;
        let inner = project.add_folder(None, Some(root))?;
        assert_eq!(
            project.folders.get(&inner).map(|f| f.name.as_str()),
            // M6.1444: Encore's name, which counts the folders beside it (it was "Folder <count + 1>").
            Some("Untitled Folder")
        );

        project.move_to_folder(menu.0, Some(inner))?;
        assert_eq!(project.folder_of(menu.0), Some(inner));
        // A folder cannot move into its own child.
        assert!(project.move_to_folder(root, Some(inner)).is_err());
        assert!(project.move_to_folder(999, Some(root)).is_err());

        // Removing the inner folder lifts the menu into the outer one; removing that one lifts it to the root.
        project.remove_folder(inner)?;
        assert_eq!(project.folder_of(menu.0), Some(root));
        project.remove_folder(root)?;
        assert_eq!(project.folder_of(menu.0), None);
        assert!(project.placements.is_empty());
        Ok(())
    }

    /// M6.1269: as Encore clears a folder, what is in it goes with it (the folders in it too), in one change; nothing
    /// goes while something outside it uses an asset in it.
    #[test]
    fn a_folder_goes_with_what_is_in_it() -> Result<(), Box<dyn Error>> {
        use crate::TimelineId;
        use std::path::Path;
        let mut project = Project::default();
        let video = project.add_asset(Path::new("a.m2v"))?;
        let other = project.add_asset(Path::new("b.m2v"))?;
        let timeline = project.add_timeline(video, Some("A".to_string()))?;
        let menu = project.add_menu(Some("Main".to_string()))?;
        let outer = project.add_folder(Some("Outer".to_string()), None)?;
        let inner = project.add_folder(Some("Inner".to_string()), Some(outer))?;
        project.move_to_folder(video.0, Some(outer))?;
        project.move_to_folder(timeline.0, Some(inner))?;
        project.move_to_folder(other.0, Some(inner))?;
        // The timeline outside: the video it plays keeps the folder.
        project.move_to_folder(timeline.0, None)?;
        let before = project.clone();
        assert_eq!(
            project.folder_user(outer).map(|(asset, _)| asset),
            Some(video)
        );
        assert!(project.remove_folder_with_contents(outer).is_err());
        assert_eq!(project, before);
        // In the folder too: it goes, with the video it plays and the folder inside.
        project.move_to_folder(timeline.0, Some(inner))?;
        assert_eq!(project.folder_user(outer), None);
        project.remove_folder_with_contents(outer)?;
        assert!(project.folders.is_empty());
        assert!(project.assets.is_empty());
        assert!(!project.timelines.contains_key(&TimelineId(timeline.0)));
        assert!(project.menus.contains_key(&menu));
        assert!(project.placements.is_empty());
        assert!(project.remove_folder_with_contents(outer).is_err());
        Ok(())
    }

    /// M6.1518 (docs/encore-behavior.md 9.132): a folder holds a chapter playlist, as Encore's does (a drag of its row
    /// onto a folder moves it there). It was refused: “item … does not exist”. A folder removed lifts it out, and a
    /// folder cleared takes it with it.
    #[test]
    fn a_folder_holds_a_chapter_playlist() -> Result<(), Box<dyn Error>> {
        use std::path::Path;
        let mut project = Project::default();
        let video = project.add_asset(Path::new("a.m2v"))?;
        let timeline = project.add_timeline(video, Some("A".to_string()))?;
        let list = project.add_chapter_playlist(timeline, None)?;
        assert!(project.item_exists(list));
        let folder = project.add_folder(Some("Bin".to_string()), None)?;
        project.move_to_folder(list, Some(folder))?;
        assert_eq!(project.folder_of(list), Some(folder));
        project.move_to_folder(list, None)?;
        assert_eq!(project.folder_of(list), None);
        project.move_to_folder(list, Some(folder))?;
        project.remove_folder(folder)?;
        assert_eq!(project.folder_of(list), None);
        assert!(project.chapter_playlists.contains_key(&list));
        let folder = project.add_folder(Some("Bin".to_string()), None)?;
        project.move_to_folder(list, Some(folder))?;
        project.remove_folder_with_contents(folder)?;
        assert!(!project.chapter_playlists.contains_key(&list));
        assert!(project.placements.is_empty());
        Ok(())
    }
}
