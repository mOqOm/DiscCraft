//! What a disc's viewer can get to: the items its first play, its Title button and the links from there lead to.

use crate::ids::{MenuId, TimelineId};
use crate::link::Link;
use crate::menu::{Menu, MenuLoops};
use crate::model::Project;
use std::collections::BTreeSet;

/// The items that can be reached ([`Project::reached`], [`Project::reached_at_most`]).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Reached {
    /// Timelines.
    pub timelines: BTreeSet<TimelineId>,
    /// Menus (and the pages of menus).
    pub menus: BTreeSet<MenuId>,
    /// Playlists, chapter playlists and slideshows (ids).
    pub lists: BTreeSet<u64>,
}

impl Project {
    /// The items that the first play and the Title button lead to, by the links that are set.
    #[must_use]
    pub fn reached(&self) -> Reached {
        Walk::over(self, false)
    }

    /// The items anything on the disc may lead to (M6.1143): those of [`Self::reached`], and also those a player gets to
    /// without a link of the project's. The first menu is the Title button's when that is set to none, and the one Last
    /// Menu goes to on a disc that starts with a title, before any menu was shown; the pages of a menu belong together;
    /// a chapter playlist plays its timeline. What is not among them, nothing leads to.
    #[must_use]
    pub fn reached_at_most(&self) -> Reached {
        Walk::over(self, true)
    }

    /// The disc's override (Encore's Override of First Play), when it applies: it is set, and the first play plays a
    /// title, or (M6.1615) shows a menu that ends ([`Self::first_play_menu_that_ends`]). It replaces the end action of
    /// what the first play leads to: the title's, or the menu's when the first play shows it (docs/encore-behavior.md
    /// 9.143).
    #[must_use]
    pub fn first_play_override_in_use(&self) -> Option<&Link> {
        let target = self
            .settings
            .first_play_override
            .as_ref()
            .filter(|target| !target.is_not_set())?;
        (self.settings.first_play.plays_title() || self.first_play_menu_that_ends().is_some())
            .then_some(target)
    }

    /// M6.1615: the menu the first play shows, when it ends (its end action plays a title and it is not held: a still
    /// menu with a duration, or a motion menu that does not loop forever, [`crate::Menu::hold_seconds`]), as Encore lets
    /// the disc's override be set for it (docs/encore-behavior.md 9.116).
    #[must_use]
    pub fn first_play_menu_that_ends(&self) -> Option<MenuId> {
        let Link::Menu { id, .. } = self.settings.first_play else {
            return None;
        };
        let menu = self.menus.get(&id)?;
        (menu.end_action.plays_title() && menu.hold_seconds().is_some()).then_some(id)
    }

    /// M6.1680: whether a Blu-ray's timeline or slideshow whose end (its end action, or a chapter's) goes to `link` calls
    /// that menu (Branch_CallObject, then a jump to the title's own start), so that the menu's Resume plays the title
    /// again from its start, as a DVD's does (M6.1668) and Encore CS6's project preview (the user's choice of
    /// 2026-12-30): a link to a menu whose movie object never ends by itself ([`Self::bd_menu_ends`]), or to the last
    /// menu when none of the menus does (it goes to whichever was shown last). Otherwise the title jumps to the menu, as
    /// before, and Resume there does nothing.
    #[must_use]
    pub fn bd_end_calls_menu(&self, link: &Link) -> bool {
        match link {
            Link::Menu { id, .. } => self.menus.contains_key(id) && !self.bd_menu_ends(*id),
            Link::LastMenu => {
                !self.menus.is_empty() && self.menus.keys().all(|id| !self.bd_menu_ends(*id))
            }
            _ => false,
        }
    }

    /// M6.1680: whether the movie object of `menu` on a Blu-ray can end by itself, with nothing more to play: its time is
    /// up (a still menu with a duration, or a motion menu that does not loop forever: as the build has it, [`bd_timed`])
    /// and its end action, or that of a menu it goes on to, plays nothing there (Stop, or what is not in the project). A
    /// menu that is not in the project ends at once. (libbluray, in VLC 3.0.24, goes round without playing anything as
    /// such an object ends, with a title called from or not; another player may go back to that title.)
    #[must_use]
    pub fn bd_menu_ends(&self, menu: MenuId) -> bool {
        let mut seen = BTreeSet::new();
        let mut at = menu;
        loop {
            let Some(found) = self.menus.get(&at) else {
                return true;
            };
            // Shown until a button is pressed, or round and round from menu to menu.
            if !bd_timed(found) || !seen.insert(at) {
                return false;
            }
            match &found.end_action {
                Link::Menu { id, .. } => at = *id,
                Link::NotSet | Link::Stop => return true,
                // The last menu is this one (its object names itself as it starts); Resume comes up again without a
                // title to go back to.
                Link::LastMenu | Link::Resume => return false,
                Link::Timeline { id, .. } => return !self.timelines.contains_key(id),
                Link::Slideshow { id } => return !self.slideshows.contains_key(id),
                Link::Playlist { id } => return !self.playlists.contains_key(id),
                Link::ChapterPlaylist { id, .. } => {
                    return self
                        .chapter_playlists
                        .get(id)
                        .is_none_or(|list| list.chapters.is_empty());
                }
            }
        }
    }
}

/// M6.1680: whether `menu` moves on by itself on a Blu-ray (its movie object runs its end action): a still menu shown
/// for a time ([`Menu::hold_seconds`]), or a motion menu with an end action that does not loop forever, as the
/// Blu-ray build decides it.
fn bd_timed(menu: &Menu) -> bool {
    if menu.end_action == Link::NotSet {
        return false;
    }
    if menu.is_motion() {
        menu.effective_plays() != MenuLoops::Forever
    } else {
        menu.hold_seconds().is_some()
    }
}

/// Follows the links of a project.
struct Walk {
    found: Reached,
    pending: Vec<Link>,
    /// Also what is reached without a link ([`Project::reached_at_most`]).
    at_most: bool,
    /// A title can play before any menu was shown: the disc does not start with a menu.
    title_first: bool,
}

impl Walk {
    fn over(project: &Project, at_most: bool) -> Reached {
        let first = effective_first_play(project, at_most);
        let mut walk = Self {
            found: Reached::default(),
            pending: Vec::new(),
            at_most,
            title_first: !matches!(first, Link::Menu { .. }),
        };
        let settings = &project.settings;
        walk.visit(project, &first);
        // M6.1615: beside a first play that plays a title, or shows a menu that ends.
        if let Some(target) = project.first_play_override_in_use() {
            walk.push(project, target);
        }
        walk.visit(project, &settings.title_remote);
        // The Title button that names nothing shows the first menu (M6.1265: not one that plays a title or stops).
        if at_most
            && matches!(
                settings.title_remote,
                Link::NotSet | Link::LastMenu | Link::Resume
            )
        {
            walk.push_first_menu(project);
        }
        while let Some(link) = walk.pending.pop() {
            walk.visit(project, &link);
        }
        walk.found
    }

    /// Visits a link and queues newly reachable edges.
    fn visit(&mut self, project: &Project, link: &Link) {
        match link {
            Link::Timeline { id, .. } => {
                if self.found.timelines.insert(*id) {
                    self.push_timeline_edges(project, *id);
                }
            }
            Link::Menu { id, .. } if self.found.menus.insert(*id) => {
                self.push_menu_edges(project, *id);
            }
            // M6.557: a playlist plays its items (a timeline in it is reached), then its end action; a chapter
            // playlist and a slideshow lead on by their end actions (and a chapter playlist's override).
            Link::Playlist { id } if self.found.lists.insert(*id) => {
                let Some(playlist) = project.playlists.get(id) else {
                    return;
                };
                // (M6.1274: an item that plays from a chapter or an entry as a link to it.)
                self.pending
                    .extend(playlist.items.iter().map(|item| item.link()));
                self.push(project, &playlist.end_action);
            }
            Link::ChapterPlaylist { id, .. } if self.found.lists.insert(*id) => {
                if let Some(list) = project.chapter_playlists.get(id) {
                    if self.at_most {
                        self.push(
                            project,
                            &Link::Timeline {
                                id: list.timeline,
                                chapter: 0,
                            },
                        );
                    }
                    self.push(project, &list.end_action);
                    self.push_override(project, &list.end_action, list.override_link.as_ref());
                }
            }
            Link::Slideshow { id } if self.found.lists.insert(*id) => {
                if let Some(show) = project.slideshows.get(id) {
                    self.push(project, &show.end_action);
                    self.push(project, &show.menu_remote);
                    self.push_override(project, &show.end_action, show.override_link.as_ref());
                }
            }
            _ => {}
        }
    }

    /// Queues a link if it can lead to a reachable object.
    fn push(&mut self, project: &Project, link: &Link) {
        match link {
            // Where no menu was shown yet, the first one.
            Link::LastMenu if self.at_most && self.title_first => self.push_first_menu(project),
            Link::Timeline { .. }
            | Link::Menu { .. }
            | Link::Playlist { .. }
            | Link::ChapterPlaylist { .. }
            | Link::Slideshow { .. } => self.pending.push(link.clone()),
            _ => {}
        }
    }

    /// Queues the override beside `link` (where the title it plays goes on instead of by its own end action): it counts
    /// only beside a link that plays a title.
    fn push_override(&mut self, project: &Project, link: &Link, override_link: Option<&Link>) {
        if let Some(target) = override_link.filter(|_| link.plays_title()) {
            self.push(project, target);
        }
    }

    /// Queues the project's first menu.
    fn push_first_menu(&mut self, project: &Project) {
        let first = project.menus.keys().next();
        self.pending.extend(first.map(|id| Link::Menu {
            id: *id,
            button: None,
        }));
    }

    /// Queues edges from a timeline.
    fn push_timeline_edges(&mut self, project: &Project, id: TimelineId) {
        let Some(timeline) = project.timelines.get(&id) else {
            return;
        };

        self.push(project, &timeline.end_action);
        self.push_override(
            project,
            &timeline.end_action,
            timeline.override_link.as_ref(),
        );
        self.push(project, &timeline.menu_remote);
        // What a player below the title's parental level plays in its place.
        self.push(project, &timeline.parental_alternative);
        // M6.579: the pop-up menu the title opens is reached from it.
        self.push(project, &timeline.popup_menu);
        // M6.1310: and where its chapters' end actions and overrides go.
        for chapter in &timeline.chapters {
            self.push(project, &chapter.end_action);
            self.push_override(project, &chapter.end_action, chapter.override_link.as_ref());
        }
    }

    /// Queues edges from a menu.
    fn push_menu_edges(&mut self, project: &Project, id: MenuId) {
        let Some(menu) = project.menus.get(&id) else {
            return;
        };

        self.push(project, &menu.end_action);
        self.push_override(project, &menu.end_action, menu.override_link.as_ref());
        if self.at_most {
            let pages = project.menu_pages(id).into_iter();
            self.pending
                .extend(pages.map(|id| Link::Menu { id, button: None }));
        }
        for button in &menu.buttons {
            self.push(project, &button.link);
            self.push_override(project, &button.link, button.override_link.as_ref());
        }
    }
}

/// Returns the link used as the reachability root. With `at_most`, a first play that goes nowhere at the disc's start
/// (Last Menu, Resume) is the disc's first menu, as one that is not set.
fn effective_first_play(project: &Project, at_most: bool) -> Link {
    let first = &project.settings.first_play;
    let nowhere = at_most && matches!(first, Link::LastMenu | Link::Resume);
    if *first != Link::NotSet && !nowhere {
        return project.settings.first_play.clone();
    }

    if let Some(id) = project.menus.keys().next().copied() {
        return Link::Menu { id, button: None };
    }

    if let Some(id) = project.timelines.keys().next().copied() {
        return Link::Timeline { id, chapter: 0 };
    }

    // The disc's first title then.
    match project.slideshows.keys().next() {
        Some(id) if at_most => Link::Slideshow { id: *id },
        _ => Link::NotSet,
    }
}

#[cfg(test)]
mod tests {
    use crate::{Link, MenuId, PlaylistItem, Project, TimelineId};
    use std::error::Error;
    use std::path::Path;

    fn show(id: MenuId) -> Link {
        Link::Menu { id, button: None }
    }

    /// M6.1143: what nothing leads to is sure: the first menu is the Title button's when that is set to none, and Last
    /// Menu's when no menu was shown; a page comes with its menu, a timeline with the chapter playlist of it.
    #[test]
    fn what_may_be_reached_without_a_link_is_reached_at_most() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let asset = project.add_asset(Path::new("movie.mp4"))?;
        let first_menu = project.add_menu(Some("First".to_owned()))?;
        let main = project.add_menu(Some("Main".to_owned()))?;
        let lone = project.add_menu(Some("Lone".to_owned()))?;
        let page = project.add_menu_page(main)?;
        let mut timeline = || project.add_timeline(asset, None);
        let (film, cut, stray) = (timeline()?, timeline()?, timeline()?);
        let chapters = project.add_chapter_playlist(cut, None)?;
        let unseen_chapters = project.add_chapter_playlist(stray, None)?;
        project.settings.first_play = Link::Timeline {
            id: film,
            chapter: 0,
        };
        project.settings.title_remote = Link::NotSet;
        project.timeline_mut(film).ok_or("no film")?.end_action = show(main);
        let play = project.settings.first_play.clone();
        let _ = project.add_button(main, "Film".to_owned(), None, play.clone())?;
        let _ = project.add_button(
            main,
            "Chapters".to_owned(),
            None,
            Link::chapter_playlist(chapters),
        )?;
        let menus = |project: &Project| -> Vec<MenuId> {
            project.reached_at_most().menus.into_iter().collect()
        };
        let timelines = |project: &Project| -> Vec<TimelineId> {
            project.reached_at_most().timelines.into_iter().collect()
        };
        assert_eq!(menus(&project), [first_menu, main, page]);
        assert_eq!(timelines(&project), [film, cut]);
        // By the links alone: the two that the film and its menu lead to.
        let linked = project.reached();
        assert_eq!(linked.menus.into_iter().collect::<Vec<_>>(), [main]);
        assert_eq!(linked.timelines.into_iter().collect::<Vec<_>>(), [film]);

        // The Title button shows another menu, and the disc starts with it: nothing leads to the first one any more. (The
        // film's Menu button goes to the last menu shown: the first one when the disc starts with the film.)
        project.settings.title_remote = show(main);
        assert_eq!(menus(&project), [first_menu, main, page]);
        project.settings.first_play = show(main);
        assert_eq!(menus(&project), [main, page]);
        assert_eq!(timelines(&project), [film, cut]);
        project.settings.first_play = play;
        assert!(!project.reached_at_most().menus.contains(&lone));

        // A playlist nothing plays leads nowhere; once played, to its timelines.
        let list = project.add_playlist(None)?;
        project.add_playlist_entry(list, PlaylistItem::ChapterPlaylist(unseen_chapters), None)?;
        assert_eq!(timelines(&project), [film, cut]);
        project.settings.first_play_override = Some(Link::Playlist { id: list });
        assert_eq!(timelines(&project), [film, cut, stray]);

        // M6.1265: a Title button that plays a timeline leads to it, and no more to the first menu.
        project.settings.first_play = show(main);
        project.settings.first_play_override = None;
        project.settings.title_remote = Link::Timeline {
            id: stray,
            chapter: 0,
        };
        assert_eq!(menus(&project), [main, page]);
        assert_eq!(timelines(&project), [film, cut, stray]);
        assert!(project.reached().timelines.contains(&stray));
        Ok(())
    }

    /// A first play that is not set, or goes nowhere when the disc starts, is the first menu, or the first title.
    #[test]
    fn a_disc_starts_somewhere() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let show = project.add_slideshow(None)?;
        assert!(project.reached_at_most().lists.contains(&show));
        assert!(project.reached().lists.is_empty());
        let menu = project.add_menu(None)?;
        for first in [Link::NotSet, Link::LastMenu, Link::Resume] {
            project.settings.first_play = first;
            assert!(project.reached_at_most().menus.contains(&menu));
        }
        Ok(())
    }

    /// M6.1680: a Blu-ray's title calls the menu its end goes to only when the menu's movie object never ends by itself:
    /// a menu that is not timed, or whose end leads on to something on the disc (a title, Resume, the last menu, a menu
    /// that does not end); the last menu only when no menu ends.
    #[test]
    fn a_title_calls_only_a_menu_that_never_ends_by_itself() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let asset = project.add_asset(Path::new("movie.mp4"))?;
        let film = project.add_timeline(asset, None)?;
        let (one, two) = (project.add_menu(None)?, project.add_menu(None)?);
        let set = |project: &mut Project, menu: MenuId, seconds: Option<u32>, end: Link| {
            let found = project.menu_mut(menu).ok_or("menu")?;
            (found.duration_seconds, found.end_action) = (seconds, end);
            Ok::<_, &str>(())
        };
        let play = Link::Timeline {
            id: film,
            chapter: 0,
        };
        let gone = Link::Timeline {
            id: TimelineId(999),
            chapter: 0,
        };
        let mut found = Vec::new();
        for (seconds, end, then) in [
            // Not timed: shown until a button is pressed (an end action without a duration too).
            (None, Link::NotSet, Link::NotSet),
            (None, Link::Stop, Link::NotSet),
            // Timed: on to a title, Resume, the last menu (itself), Stop, what is not there.
            (Some(5), play.clone(), Link::NotSet),
            (Some(5), Link::Resume, Link::NotSet),
            (Some(5), Link::LastMenu, Link::NotSet),
            (Some(5), Link::Stop, Link::NotSet),
            (Some(5), gone.clone(), Link::NotSet),
            (Some(5), show(MenuId(999)), Link::NotSet),
            // On to the other menu: as that one does (timed to Stop, held, back to this one).
            (Some(5), show(two), Link::Stop),
            (Some(5), show(two), Link::NotSet),
            (Some(5), show(two), show(one)),
        ] {
            set(&mut project, one, seconds, end)?;
            let held = if then == Link::NotSet { None } else { Some(5) };
            set(&mut project, two, held, then)?;
            found.push((
                project.bd_menu_ends(one),
                project.bd_end_calls_menu(&show(one)),
                project.bd_end_calls_menu(&Link::LastMenu),
            ));
        }
        let (ends, held) = ((true, false, false), (false, true, true));
        assert_eq!(
            found,
            [
                held, held, held, held, held, ends, ends, ends, ends, held, held,
            ]
        );
        // The last menu, when the other menu ends by itself; what is no menu.
        set(&mut project, one, None, Link::NotSet)?;
        set(&mut project, two, Some(5), Link::Stop)?;
        assert!(project.bd_end_calls_menu(&show(one)));
        assert!(!project.bd_end_calls_menu(&Link::LastMenu));
        assert!(!project.bd_end_calls_menu(&show(MenuId(999))));
        assert!(!project.bd_end_calls_menu(&play));
        assert!(!project.bd_end_calls_menu(&Link::Resume));
        Ok(())
    }
}
