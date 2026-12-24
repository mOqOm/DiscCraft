//! Removing whole objects (timelines, menus, slideshows, playlists, chapter playlists, assets) from a project.
//!
//! Removing an object also clears every link that points at it (first play, the Title button, button links,
//! end actions, menu remotes and overrides) back to [`Link::NotSet`] (the main timeline takes the first play's title,
//! M6.1310), and drops a removed timeline from the
//! playlists that play it (its chapter playlists go with it). An asset can only be removed while nothing uses it.

use crate::ids::{AssetId, MenuId, TimelineId};
use crate::io::ProjectError;
use crate::link::Link;
use crate::lists::PlaylistItem;
use crate::menu::MenuBackground;
use crate::model::Project;

/// What a link points at, for clearing links to a removed object.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Target {
    Timeline(TimelineId),
    Menu(MenuId),
    Slideshow(u64),
    Playlist(u64),
    ChapterPlaylist(u64),
}

impl Target {
    /// Whether `link` points at this object.
    fn matches(self, link: &Link) -> bool {
        match (self, link) {
            (Target::Timeline(target), Link::Timeline { id, .. }) => *id == target,
            (Target::Menu(target), Link::Menu { id, .. }) => *id == target,
            (Target::Slideshow(target), Link::Slideshow { id }) => *id == target,
            (Target::Playlist(target), Link::Playlist { id }) => *id == target,
            (Target::ChapterPlaylist(target), Link::ChapterPlaylist { id, .. }) => *id == target,
            _ => false,
        }
    }
}

impl Project {
    /// Drops where the removed item `id` was: its folder of the Project panel and its place in the Flowchart.
    fn drop_places(&mut self, id: u64) {
        let _ = self.placements.remove(&id);
        let _ = self.flowchart.remove(&id);
    }

    /// Remove a timeline, drop it from playlists, remove its chapter playlists and clear links to it.
    pub fn remove_timeline(&mut self, id: TimelineId) -> Result<(), ProjectError> {
        let was_main = self.main_title() == Link::Timeline { id, chapter: 0 };
        if self.timelines.remove(&id).is_none() {
            return Err(ProjectError::Invalid(format!(
                "timeline {id} does not exist"
            )));
        }
        for playlist in self.playlists.values_mut() {
            // (With the items that play it from a chapter: M6.1274.)
            playlist.retain_items(|item| item.timeline() != Some(id));
        }
        for chapter_playlist in self.chapter_playlists_of(id) {
            let _ = self.remove_chapter_playlist(chapter_playlist);
        }
        self.clear_links(Target::Timeline(id));
        if was_main {
            self.main_title_removed();
        }
        self.drop_places(id.0);
        // The manual layer break goes with its timeline: it is chosen automatically again (M6.864).
        if self
            .settings
            .layer_break
            .is_some_and(|point| point.timeline == id)
        {
            self.settings.layer_break = None;
        }
        // A pop-up menu shown over this timeline in the editor loses its background.
        for menu in self.menus.values_mut() {
            if menu
                .popup_background
                .is_some_and(|background| background.timeline == id)
            {
                menu.popup_background = None;
            }
        }
        Ok(())
    }

    /// Remove a chapter playlist and clear links to it.
    pub fn remove_chapter_playlist(&mut self, id: u64) -> Result<(), ProjectError> {
        let was_main = self.main_title() == Link::chapter_playlist(id);
        if self.chapter_playlists.remove(&id).is_none() {
            return Err(ProjectError::Invalid(format!(
                "chapter playlist {id} does not exist"
            )));
        }
        for playlist in self.playlists.values_mut() {
            // (With the items that play it from an entry: M6.1274.)
            playlist.retain_items(|item| item.chapter_playlist() != Some(id));
        }
        self.clear_links(Target::ChapterPlaylist(id));
        if was_main {
            self.main_title_removed();
        }
        self.drop_places(id);
        Ok(())
    }

    /// Remove a menu and clear links to it.
    pub fn remove_menu(&mut self, id: MenuId) -> Result<(), ProjectError> {
        if !self.menus.contains_key(&id) {
            return Err(ProjectError::Invalid(format!("menu {id} does not exist")));
        }
        // A first page goes with its later pages (Encore's menu pages).
        let pages: Vec<MenuId> = if self.is_menu_page(id) {
            vec![id]
        } else {
            self.menu_pages(id)
        };
        for page in pages {
            let _ = self.menus.remove(&page);
            self.clear_links(Target::Menu(page));
            self.drop_places(page.0);
        }
        self.drop_unused_menu_files();
        Ok(())
    }

    /// Remove the files menus were made from or edited in ([`crate::Asset::menu_file`]) that nothing uses any more:
    /// they go with their menu, as in Encore (M6.399).
    pub fn drop_unused_menu_files(&mut self) {
        let unused: Vec<AssetId> = self
            .assets
            .values()
            .filter(|asset| asset.menu_file)
            .map(|asset| asset.id)
            .filter(|id| self.asset_user(*id).is_none())
            .collect();
        for id in unused {
            let _ = self.assets.remove(&id);
            self.drop_places(id.0);
        }
    }

    /// Remove a slideshow and clear links to it.
    pub fn remove_slideshow(&mut self, id: u64) -> Result<(), ProjectError> {
        if self.slideshows.remove(&id).is_none() {
            return Err(ProjectError::Invalid(format!(
                "slideshow {id} does not exist"
            )));
        }
        for playlist in self.playlists.values_mut() {
            playlist.retain_items(|item| item != PlaylistItem::Slideshow(id));
        }
        self.clear_links(Target::Slideshow(id));
        self.drop_places(id);
        Ok(())
    }

    /// Remove a playlist and clear links to it.
    pub fn remove_playlist(&mut self, id: u64) -> Result<(), ProjectError> {
        if self.playlists.remove(&id).is_none() {
            return Err(ProjectError::Invalid(format!(
                "playlist {id} does not exist"
            )));
        }
        self.clear_links(Target::Playlist(id));
        self.drop_places(id);
        Ok(())
    }

    /// Remove an asset that nothing uses. Fails, naming the first user, while a timeline, menu or slideshow
    /// still refers to it.
    pub fn remove_asset(&mut self, id: AssetId) -> Result<(), ProjectError> {
        if !self.assets.contains_key(&id) {
            return Err(ProjectError::Invalid(format!("asset {id} does not exist")));
        }
        if let Some(user) = self.asset_user(id) {
            return Err(ProjectError::Invalid(format!(
                "asset {id} is used by {user}"
            )));
        }
        let _ = self.assets.remove(&id);
        self.drop_places(id.0);
        Ok(())
    }

    /// The name of the first object that uses asset `id`, if any.
    pub fn asset_user(&self, id: AssetId) -> Option<String> {
        self.asset_use(id, true)
    }

    /// Mark as a menu's own file ([`crate::Asset::menu_file`], M6.399) every layered document (PSD, PSB, PhotoCraft)
    /// that menus use as their background and nothing else uses: a menu imported from a PSD or edited in an image
    /// editor before M6.399 had it listed among the assets (M6.400). A project opened from its file gets this.
    pub fn mark_menu_files(&mut self) {
        let documents: Vec<AssetId> = self
            .assets
            .values()
            .filter(|asset| !asset.menu_file && is_layered_document(&asset.path))
            .map(|asset| asset.id)
            .filter(|id| {
                self.menus
                    .values()
                    .any(|menu| menu.background.document() == Some(*id))
                    && self.asset_use(*id, false).is_none()
            })
            .collect();
        for id in documents {
            if let Some(asset) = self.assets.get_mut(&id) {
                asset.menu_file = true;
            }
        }
    }

    /// [`Project::asset_user`]; `backgrounds`: also as a menu's still background.
    fn asset_use(&self, id: AssetId, backgrounds: bool) -> Option<String> {
        for timeline in self.timelines.values() {
            let uses = timeline.videos().contains(&id)
                || timeline
                    .audio
                    .iter()
                    .any(|track| track.assets().any(|asset| asset == id))
                || timeline.subtitles.iter().any(|track| track.asset == id)
                || timeline
                    .parental_chapters
                    .iter()
                    .any(|chapter| chapter.alternative == id);
            if uses {
                return Some(timeline.name.clone());
            }
        }
        for menu in self.menus.values() {
            let uses = menu.audio == Some(id)
                || match &menu.background {
                    // M6.1293: and the picture in the place of its bottom layer.
                    MenuBackground::Image { asset, bottom, .. } => {
                        backgrounds && (*asset == id || *bottom == Some(id))
                    }
                    // The layers over the video count as the background (M6.402).
                    MenuBackground::Video { asset, layers, .. } => {
                        *asset == id || (backgrounds && *layers == Some(id))
                    }
                    MenuBackground::Color { .. } => false,
                }
                || menu.graphics.iter().any(|graphic| {
                    matches!(graphic.kind, crate::graphic::GraphicKind::Image { asset } if asset == id)
                })
                || menu
                    .buttons
                    .iter()
                    .any(|button| button.transition == Some(id));
            if uses {
                return Some(menu.name.clone());
            }
        }
        for slideshow in self.slideshows.values() {
            if slideshow.audio_list().contains(&id)
                || slideshow.slides.iter().any(|slide| slide.asset == id)
            {
                return Some(slideshow.name.clone());
            }
        }
        None
    }

    /// Set every link that points at `target` back to [`Link::NotSet`].
    fn clear_links(&mut self, target: Target) {
        self.visit_links(|link| {
            if target.matches(link) {
                *link = Link::NotSet;
            }
        });
    }

    /// Every link in the project, as [`Project::visit_links`] visits them (M6.1266: to read them without changing).
    pub(crate) fn links(&self) -> Vec<&Link> {
        let settings = &self.settings;
        let mut links = vec![
            &settings.first_play,
            &settings.title_remote,
            &settings.main_timeline,
        ];
        links.extend(settings.first_play_override.as_ref());
        for menu in self.menus.values() {
            links.push(&menu.end_action);
            links.extend(menu.override_link.as_ref());
            for button in &menu.buttons {
                links.push(&button.link);
                links.extend(button.override_link.as_ref());
            }
        }
        for timeline in self.timelines.values() {
            links.extend([
                &timeline.end_action,
                &timeline.menu_remote,
                &timeline.popup_menu,
                &timeline.parental_alternative,
            ]);
            links.extend(timeline.override_link.as_ref());
            // M6.1310: its chapters' end actions and overrides.
            for chapter in &timeline.chapters {
                links.push(&chapter.end_action);
                links.extend(chapter.override_link.as_ref());
            }
        }
        for slideshow in self.slideshows.values() {
            links.extend([&slideshow.end_action, &slideshow.menu_remote]);
            links.extend(slideshow.override_link.as_ref());
        }
        links.extend(self.playlists.values().map(|playlist| &playlist.end_action));
        for playlist in self.chapter_playlists.values() {
            links.push(&playlist.end_action);
            links.extend(playlist.override_link.as_ref());
        }
        links
    }

    /// Calls `visit` with every link in the project (first play, title button, buttons, end actions, remotes).
    pub(crate) fn visit_links(&mut self, mut visit: impl FnMut(&mut Link)) {
        visit(&mut self.settings.first_play);
        visit(&mut self.settings.title_remote);
        // M6.1310: the main timeline (a timeline from its start or a whole chapter playlist).
        visit(&mut self.settings.main_timeline);
        if let Some(link) = self.settings.first_play_override.as_mut() {
            visit(link);
        }
        for menu in self.menus.values_mut() {
            visit(&mut menu.end_action);
            if let Some(link) = menu.override_link.as_mut() {
                visit(link);
            }
            for button in &mut menu.buttons {
                visit(&mut button.link);
                if let Some(link) = button.override_link.as_mut() {
                    visit(link);
                }
            }
        }
        for timeline in self.timelines.values_mut() {
            visit(&mut timeline.end_action);
            visit(&mut timeline.menu_remote);
            visit(&mut timeline.popup_menu);
            visit(&mut timeline.parental_alternative);
            if let Some(link) = timeline.override_link.as_mut() {
                visit(link);
            }
            for chapter in &mut timeline.chapters {
                visit(&mut chapter.end_action);
                if let Some(link) = chapter.override_link.as_mut() {
                    visit(link);
                }
            }
        }
        for slideshow in self.slideshows.values_mut() {
            visit(&mut slideshow.end_action);
            visit(&mut slideshow.menu_remote);
            if let Some(link) = slideshow.override_link.as_mut() {
                visit(link);
            }
        }
        for playlist in self.playlists.values_mut() {
            visit(&mut playlist.end_action);
        }
        for playlist in self.chapter_playlists.values_mut() {
            visit(&mut playlist.end_action);
            if let Some(link) = playlist.override_link.as_mut() {
                visit(link);
            }
        }
    }
}

/// Whether `path` names a layered document a menu can be made from (a PSD, PSB or PhotoCraft file).
fn is_layered_document(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| {
            ["psd", "psb", "pcraft"]
                .iter()
                .any(|known| ext.eq_ignore_ascii_case(known))
        })
}

#[cfg(test)]
mod tests {
    use crate::ids::TimelineId;
    use crate::link::Link;
    use crate::model::Project;
    use std::error::Error;
    use std::path::Path;

    fn project_with_timeline() -> Result<(Project, TimelineId, crate::ids::MenuId), Box<dyn Error>>
    {
        let mut project = Project::default();
        let asset = project.add_asset(Path::new("a.m2v"))?;
        let timeline = project.add_timeline(asset, None)?;
        let menu = project.add_menu(Some("top".to_owned()))?;
        Ok((project, timeline, menu))
    }

    #[test]
    fn removing_a_timeline_clears_links_and_playlist_items() -> Result<(), Box<dyn Error>> {
        let (mut project, timeline, menu) = project_with_timeline()?;
        project.settings.first_play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        let playlist = project.add_playlist(None)?;
        let _ = project.add_playlist_item(playlist, timeline)?;
        let _ = project.add_button(
            menu,
            "play".to_owned(),
            None,
            Link::Timeline {
                id: timeline,
                chapter: 0,
            },
        )?;

        let chapter_playlist = project.add_chapter_playlist(timeline, None)?;
        project.settings.title_remote = Link::chapter_playlist(chapter_playlist);

        project.remove_timeline(timeline)?;

        assert!(!project.timelines.contains_key(&timeline));
        assert_eq!(project.settings.first_play, Link::NotSet);
        assert!(project.playlists.values().all(|list| list.items.is_empty()));
        assert!(project.chapter_playlists.is_empty());
        assert_eq!(project.settings.title_remote, Link::NotSet);
        let link = project
            .menus
            .get(&menu)
            .and_then(|menu| menu.buttons.first())
            .map(|button| button.link.clone());
        assert_eq!(link, Some(Link::NotSet));
        Ok(())
    }

    /// M6.1266: the links read without changing them are those visited to change them, in the same order.
    #[test]
    fn the_links_read_are_the_links_visited() -> Result<(), Box<dyn Error>> {
        let (mut project, timeline, menu) = project_with_timeline()?;
        let _ = project.add_slideshow(None)?;
        let _ = project.add_playlist(None)?;
        let _ = project.add_chapter_playlist(timeline, None)?;
        let _ = project.add_button(menu, "play".to_owned(), None, Link::Stop)?;
        let mut next = 0_u64;
        project.visit_links(|link| {
            next += 1;
            *link = Link::Playlist { id: next };
        });
        let mut overrides = 0_u64;
        let mut set_override = |link: &mut Option<Link>| {
            overrides += 1;
            *link = Some(Link::Slideshow { id: overrides });
        };
        set_override(&mut project.settings.first_play_override);
        for menu in project.menus.values_mut() {
            set_override(&mut menu.override_link);
            for button in &mut menu.buttons {
                set_override(&mut button.override_link);
            }
        }
        for timeline in project.timelines.values_mut() {
            set_override(&mut timeline.override_link);
            for chapter in &mut timeline.chapters {
                set_override(&mut chapter.override_link);
            }
        }
        for show in project.slideshows.values_mut() {
            set_override(&mut show.override_link);
        }
        for list in project.chapter_playlists.values_mut() {
            set_override(&mut list.override_link);
        }
        let read: Vec<Link> = project.links().into_iter().cloned().collect();
        let mut visited = Vec::new();
        project.visit_links(|link| visited.push(link.clone()));
        assert_eq!(read, visited);
        // Every place there is: the disc's four (M6.1310: its main timeline), the menu's two and its button's two, the
        // timeline's five and its chapter's two (M6.1310), the slideshow's three, the playlist's one and the chapter
        // playlist's two.
        assert_eq!(read.len(), 21, "{read:?}");
        Ok(())
    }

    #[test]
    fn removing_a_menu_clears_the_title_button() -> Result<(), Box<dyn Error>> {
        let (mut project, timeline, menu) = project_with_timeline()?;
        project.settings.title_remote = Link::Menu {
            id: menu,
            button: None,
        };
        if let Some(timeline) = project.timelines.get_mut(&timeline) {
            timeline.end_action = Link::Menu {
                id: menu,
                button: None,
            };
        }

        project.remove_menu(menu)?;

        assert_eq!(project.settings.title_remote, Link::NotSet);
        assert_eq!(
            project
                .timelines
                .get(&timeline)
                .map(|t| t.end_action.clone()),
            Some(Link::NotSet)
        );
        Ok(())
    }

    #[test]
    fn an_asset_in_use_cannot_be_removed() -> Result<(), Box<dyn Error>> {
        let (mut project, timeline, _) = project_with_timeline()?;
        let asset = project
            .timelines
            .get(&timeline)
            .map(|timeline| timeline.video)
            .ok_or("missing timeline")?;

        assert!(project.remove_asset(asset).is_err());
        project.remove_timeline(timeline)?;
        project.remove_asset(asset)?;
        assert!(project.assets.is_empty());
        Ok(())
    }

    /// M6.864: what nothing looked at: the alternatives of parental chapters and timelines, every sound of a slideshow,
    /// and the manual layer break.
    #[test]
    fn nothing_stays_that_points_at_what_is_gone() -> Result<(), Box<dyn Error>> {
        let (mut project, timeline, _) = project_with_timeline()?;
        let alternative = project.add_asset(Path::new("b.m2v"))?;
        let (first, second) = (
            project.add_asset(Path::new("1.wav"))?,
            project.add_asset(Path::new("2.wav"))?,
        );
        let found = project.timeline_mut(timeline).ok_or("no timeline")?;
        found.parental_chapters.push(crate::model::ParentalChapter {
            chapter: 0,
            level: 4,
            alternative,
        });
        let slideshow = project.add_slideshow(None)?;
        let slides = project.slideshow_mut(slideshow).ok_or("no slideshow")?;
        slides.audio_clips = vec![first, second];
        assert!(project.remove_asset(alternative).is_err());
        assert!(project.remove_asset(second).is_err());

        // A timeline as another's alternative, and its twin as its own.
        let other = project.add_timeline(alternative, None)?;
        let link = |id| Link::Timeline { id, chapter: 0 };
        let found = project.timeline_mut(timeline).ok_or("no timeline")?;
        found.parental_alternative = link(other);
        project.settings.layer_break = Some(crate::LayerBreakPoint {
            timeline: other,
            time: crate::Tick::ZERO,
        });
        project.remove_timeline(other)?;
        let left = project.timeline(timeline).ok_or("no timeline")?;
        assert_eq!(left.parental_alternative, Link::NotSet);
        assert_eq!(project.settings.layer_break, None);
        let broken = |project: &Project| {
            let problems = project.check();
            problems
                .iter()
                .filter(|p| p.code == "missingTarget")
                .count()
        };
        assert_eq!(broken(&project), 0);
        // A link to a timeline that is not there is a problem wherever it is.
        let found = project.timeline_mut(timeline).ok_or("no timeline")?;
        found.parental_alternative = link(other);
        assert_eq!(broken(&project), 1);
        Ok(())
    }

    #[test]
    fn removing_a_missing_object_is_an_error() {
        let mut project = Project::default();
        assert!(project.remove_timeline(TimelineId(9)).is_err());
        assert!(project.remove_slideshow(9).is_err());
        assert!(project.remove_playlist(9).is_err());
    }

    /// M6.400: a project from before M6.399 listed a menu's PSD among its assets; opened from its file, the PSDs
    /// that only menus' backgrounds use are marked as the menus' own files (not listed), and a PSD something else
    /// uses, a picture that is no layered document and an unused PSD stay as they were.
    #[test]
    fn opening_an_old_project_marks_its_menus_psds() -> Result<(), Box<dyn Error>> {
        use crate::graphic::{GraphicKind, MenuGraphic};
        use crate::menu::{MenuBackground, Rect};
        let dir = std::env::temp_dir().join(format!("disccraft-menu-files-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let mut project = Project::default();
        let menu_psd = project.add_asset(&dir.join("Main.psd"))?;
        let shared_psd = project.add_asset(&dir.join("Shared.PSD"))?;
        let png = project.add_asset(&dir.join("Back.png"))?;
        let unused = project.add_asset(&dir.join("Unused.psd"))?;
        for (asset, graphic) in [
            (menu_psd, None),
            (shared_psd, Some(shared_psd)),
            (png, None),
        ] {
            let id = project.add_menu(None)?;
            let menu = project.menu_mut(id).ok_or("menu")?;
            menu.background = MenuBackground::image(asset);
            if let Some(asset) = graphic {
                menu.graphics.push(MenuGraphic {
                    rect: Rect {
                        x: 0,
                        y: 0,
                        w: 10,
                        h: 10,
                    },
                    kind: GraphicKind::Image { asset },
                    opacity: 100,
                    shadow: None,
                    orientation: Default::default(),
                    hidden: false,
                    locked: false,
                    replacement: false,
                    effects: Default::default(),
                });
            }
        }
        let path = dir.join("old.dcproj");
        crate::io::save(&project, &path)?;
        // M6.865: saved now, it says itself which are the menus': a PSD imported as an asset and given to a menu stays
        // one (it left the Project panel when the project was opened, and the project with the menu's next background).
        assert_eq!(crate::io::load(&path)?, project);
        let saved = std::fs::read_to_string(&path)?;
        let old = saved.replace("  \"menuFilesKnown\": true,\n", "");
        assert_ne!(old, saved);
        std::fs::write(&path, old)?;
        let opened = crate::io::load(&path)?;
        let _ = std::fs::remove_dir_all(&dir);
        let marked = |id| opened.assets.get(&id).map(|asset| asset.menu_file);
        assert_eq!(marked(menu_psd), Some(true));
        assert_eq!(marked(shared_psd), Some(false));
        assert_eq!(marked(png), Some(false));
        assert_eq!(marked(unused), Some(false));
        Ok(())
    }
}
