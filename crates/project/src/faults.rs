//! M6.1375: what a disc has where Project Check has something against the project that a disc can be made with. A link
//! that leads to nothing, as its timeline, chapter, menu or list is not in the project (a button brought from another
//! project, an entry taken out of its chapter playlist), goes where Encore CS6's goes after Ignore and Continue; a
//! slideshow without a slide, and a DVD's chapter playlist without an entry, are titles of a moment of black
//! (docs/encore-behavior.md 9.55 and 9.98). M6.1656: a slideshow without a slide that has sound is a title of its sound
//! over black, as long as it (docs/encore-behavior.md 9.151). The Project Preview plays the same.

use crate::ids::{AssetId, MenuId, TimelineId};
use crate::link::{Link, LinkStreams};
use crate::lists::PlaylistItem;
use crate::model::{AudioClip, AudioTrack, DiscKind, Project, Timeline};
use crate::user_ops::UserOp;
use std::borrow::Cow;
use std::collections::BTreeSet;

/// Where a link is: what a disc does there when it leads to nothing.
#[derive(Clone, Copy)]
enum Place {
    /// The disc's First Play.
    FirstPlay,
    /// The Override of the disc's First Play.
    FirstOverride,
    /// The disc's Title Button, or its main timeline.
    TitleButton,
    /// A button of this menu.
    Button(MenuId),
    /// The Override of a button of this menu.
    ButtonOverride(MenuId),
    /// The end action of a menu, of a title, of one of its chapters or of a playlist.
    End,
    /// The Override of any of those.
    EndOverride,
    /// The menu a title's Menu Remote or a Blu-ray's pop-up is.
    Remote,
    /// What plays in place of a title that is not for this viewer.
    Parental,
}

/// What a title of a moment of black has of the slideshow or the chapter playlist it is in place of.
struct Black {
    id: u64,
    name: String,
    description: String,
    end: (Link, LinkStreams),
    end_override: (Option<Link>, LinkStreams),
    remote: (Link, LinkStreams),
    prohibited_ops: Vec<UserOp>,
    parental_level: Option<u8>,
    /// M6.1656: the sound files of a slideshow without a slide, which play one after another over its black.
    sounds: Vec<AssetId>,
}

impl Project {
    /// This project as a disc of its kind has it where Project Check tells of a fault the disc can have: each link that
    /// leads to nothing goes where the disc goes in its place, playlists play what is there, a chapter playlist without
    /// its timeline is gone, as is an entry of a chapter that is not there (M6.1392), and a slideshow without a slide
    /// (on a DVD, a chapter playlist without an entry) is a timeline with nothing on it, which the disc has as a moment
    /// of black. The project itself when it has no such fault. M6.1656: a slideshow without a slide that has sound is a
    /// timeline of its first sound file alone ([`Project::with_faults_as_built_sounded`] puts its others after it).
    #[must_use]
    pub fn with_faults_as_built(&self) -> Cow<'_, Project> {
        self.with_faults_as_built_sounded(&|_| None)
    }

    /// M6.1656: [`Project::with_faults_as_built`], where a slideshow without a slide that has sound is a timeline of
    /// its sound files one after another on one audio track, as Encore CS6's DVD plays it over black for as long as
    /// they last (docs/encore-behavior.md 9.151; it was a moment of black without the sound). Each file after the first
    /// starts where the one before ends, `frames_of` it (in frames of the disc's standard; `None` when its length is
    /// not known, which leaves out the files after it).
    #[must_use]
    pub fn with_faults_as_built_sounded(
        &self,
        frames_of: &dyn Fn(AssetId) -> Option<u32>,
    ) -> Cow<'_, Project> {
        let missing = |item: &PlaylistItem| item.missing_in(self).is_some();
        let lists = self.playlists.values().flat_map(|list| &list.items);
        let whole = self
            .links()
            .into_iter()
            .all(|link| self.leads_somewhere(link))
            && !lists.into_iter().any(missing)
            && self.chapter_playlists_without_timeline().is_empty()
            && self.lists_with_lost_entries().is_empty()
            && self.empty_slideshows().next().is_none()
            && self.empty_chapter_playlists().next().is_none();
        if whole {
            return Cow::Borrowed(self);
        }
        let mut disc = self.clone();
        for list in self.chapter_playlists_without_timeline() {
            let _ = disc.chapter_playlists.remove(&list);
        }
        disc.drop_lost_entries();
        let first = self.dvd_timeline_order().first().copied();
        disc.empty_titles_are_black(frames_of);
        // (A DVD's title 1 stays the one it was.)
        if let Some(id) = first {
            disc.settings.main_timeline = Link::Timeline { id, chapter: 0 };
        }
        let there = disc.clone();
        for list in disc.playlists.values_mut() {
            list.remap_items(|item| there.item_there(item));
        }
        disc.visit_links_at(|place, link| {
            if !there.leads_somewhere(link) {
                *link = there.in_place_of(place, link);
            }
        });
        Cow::Owned(disc)
    }

    /// M6.1746: this project as its Blu-ray plays it where a link leads to a playlist without an item or a chapter playlist
    /// without an entry, which make no title of the disc: the link does there what one that leads to nothing does, and a
    /// playlist plays its other items. A DVD's as it is: it has a black title or an empty playlist there.
    #[must_use]
    pub fn without_empty_lists(&self) -> Cow<'_, Project> {
        let empty: BTreeSet<u64> = (self.chapter_playlists.iter())
            .filter(|(_, list)| list.chapters.is_empty())
            .map(|(id, _)| *id)
            .collect();
        let itemless: BTreeSet<u64> = (self.playlists.iter())
            .filter(|(_, list)| list.items.is_empty())
            .map(|(id, _)| *id)
            .collect();
        if self.settings.kind == DiscKind::Dvd || (empty.is_empty() && itemless.is_empty()) {
            return Cow::Borrowed(self);
        }
        let mut disc = self.clone();
        disc.chapter_playlists.retain(|id, _| !empty.contains(id));
        disc.playlists.retain(|id, _| !itemless.contains(id));
        let there = disc.clone();
        for list in disc.playlists.values_mut() {
            list.remap_items(|item| there.item_there(item));
        }
        disc.visit_links_at(|place, link| {
            if !there.leads_somewhere(link) {
                *link = there.in_place_of(place, link);
            }
        });
        Cow::Owned(disc)
    }

    /// The chapter playlists whose timeline is not in the project.
    fn chapter_playlists_without_timeline(&self) -> Vec<u64> {
        let lists = self.chapter_playlists.iter();
        lists
            .filter(|(_, list)| !self.timelines.contains_key(&list.timeline))
            .map(|(id, _)| *id)
            .collect()
    }

    /// M6.1392: the chapter playlists with entries of chapters that their timeline does not have, each with the entries (by
    /// their numbers from 0) that it has.
    fn lists_with_lost_entries(&self) -> Vec<(u64, Vec<usize>)> {
        let lists = self.chapter_playlists.iter().filter_map(|(id, list)| {
            let there = self.timelines.get(&list.timeline)?.chapters.len();
            let entries = list.chapters.iter().enumerate();
            let kept: Vec<usize> = entries
                .filter(|(_, chapter)| usize::try_from(**chapter).is_ok_and(|at| at < there))
                .map(|(entry, _)| entry)
                .collect();
            (kept.len() < list.chapters.len()).then_some((*id, kept))
        });
        lists.collect()
    }

    /// Takes the entries of chapters that are not there out of the chapter playlists, as deleting such a chapter does in
    /// the editor (and in Encore CS6: docs/encore-behavior.md 9.104): what leads to a later entry follows it, and what led to
    /// one of them is not set.
    fn drop_lost_entries(&mut self) {
        for (id, kept) in self.lists_with_lost_entries() {
            let Some(list) = self.chapter_playlists.get_mut(&id) else {
                continue;
            };
            let all = std::mem::take(&mut list.chapters);
            list.chapters = kept
                .iter()
                .filter_map(|entry| all.get(*entry).copied())
                .collect();
            self.remap_entry_links(id, &|old| {
                if old < all.len() {
                    kept.iter().position(|entry| *entry == old)
                } else {
                    Some(old)
                }
            });
        }
    }

    /// The slideshows without a slide.
    fn empty_slideshows(&self) -> impl Iterator<Item = u64> + '_ {
        let shows = self.slideshows.iter();
        shows
            .filter(|(_, show)| show.slides.is_empty())
            .map(|(id, _)| *id)
    }

    /// A DVD's chapter playlists without an entry. (On a Blu-ray a link to one goes nowhere.)
    fn empty_chapter_playlists(&self) -> impl Iterator<Item = u64> + '_ {
        let dvd = self.settings.kind == DiscKind::Dvd;
        let lists = self.chapter_playlists.iter();
        lists
            .filter(move |(_, list)| dvd && list.chapters.is_empty())
            .map(|(id, _)| *id)
    }

    /// Puts a timeline with nothing on it, with the same number, name, end action and the rest, in the place of each
    /// title that has nothing to play (M6.1656: but a slideshow's sound, its files placed `frames_of` apart).
    fn empty_titles_are_black(&mut self, frames_of: &dyn Fn(AssetId) -> Option<u32>) {
        let mut black = Vec::new();
        for id in self.empty_slideshows().collect::<Vec<_>>() {
            if let Some(show) = self.slideshows.remove(&id) {
                let sounds = show.audio_list();
                black.push(Black {
                    id,
                    name: show.name,
                    description: show.description,
                    end: (show.end_action, show.end_action_streams),
                    end_override: (show.override_link, show.override_streams),
                    remote: (show.menu_remote, show.menu_remote_streams),
                    prohibited_ops: show.prohibited_ops,
                    parental_level: show.parental_level,
                    sounds,
                });
            }
        }
        for id in self.empty_chapter_playlists().collect::<Vec<_>>() {
            if let Some(list) = self.chapter_playlists.remove(&id) {
                // (The Menu Remote of a chapter playlist is its timeline's.)
                let of = self.timelines.get(&list.timeline);
                let remote = of.map(|of| (of.menu_remote.clone(), of.menu_remote_streams));
                black.push(Black {
                    id,
                    name: list.name,
                    description: list.description,
                    end: (list.end_action, list.end_action_streams),
                    end_override: (list.override_link, list.override_streams),
                    remote: remote.unwrap_or_default(),
                    prohibited_ops: list.prohibited_ops,
                    parental_level: list.parental_level,
                    sounds: Vec::new(),
                });
            }
        }
        // (A number is one item's in a project; in a file with a number twice, the timeline that has it stays.)
        let free = |title: &Black| !self.timelines.contains_key(&TimelineId(title.id));
        let black: Vec<Black> = black.into_iter().filter(free).collect();
        let numbers: BTreeSet<u64> = black.iter().map(|title| title.id).collect();
        for title in black {
            self.timelines
                .insert(TimelineId(title.id), title.timeline(frames_of));
        }
        let named = |id: u64| Link::Timeline {
            id: TimelineId(id),
            chapter: 0,
        };
        self.visit_links(|link| match link {
            Link::Slideshow { id } | Link::ChapterPlaylist { id, .. } if numbers.contains(id) => {
                *link = named(*id);
            }
            _ => {}
        });
        for list in self.playlists.values_mut() {
            list.remap_items(|item| match item {
                PlaylistItem::Slideshow(id)
                | PlaylistItem::ChapterPlaylist(id)
                | PlaylistItem::ChapterPlaylistEntry { id, .. }
                    if numbers.contains(&id) =>
                {
                    Some(PlaylistItem::Timeline(TimelineId(id)))
                }
                item => Some(item),
            });
        }
    }

    /// Whether `link` leads to something of the project, a menu's button too.
    fn leads_somewhere(&self, link: &Link) -> bool {
        let button_there = match link {
            Link::Menu {
                id,
                button: Some(button),
            } => self.menus.get(id).is_some_and(|menu| {
                usize::try_from(*button).is_ok_and(|button| button < menu.buttons.len())
            }),
            _ => true,
        };
        button_there && self.link_resolves(link)
    }

    /// `item` of a playlist as the disc plays it: the whole title for a chapter or an entry it does not have, and nothing
    /// (`None`) for a title that is not there.
    fn item_there(&self, item: PlaylistItem) -> Option<PlaylistItem> {
        let there = |item: &PlaylistItem| item.missing_in(self).is_none();
        Some(item)
            .filter(there)
            .or_else(|| Some(item.title()).filter(there))
    }

    /// What the disc does at `place` in place of `link`, which leads to nothing. A DVD does what Encore CS6's does; a
    /// Blu-ray, whose links Encore writes as nothing at all, what DiscCraft's always did.
    fn in_place_of(&self, place: Place, link: &Link) -> Link {
        let dvd = self.settings.kind == DiscKind::Dvd;
        match link {
            // A menu that is there opens on its own button.
            Link::Menu { id, .. } if self.menus.contains_key(id) => {
                return Link::Menu {
                    id: *id,
                    button: None,
                };
            }
            // The whole of a chapter playlist without that entry.
            Link::ChapterPlaylist { id, .. }
                if self.chapter_playlists.contains_key(id)
                    && !(dvd && matches!(place, Place::Button(_) | Place::ButtonOverride(_))) =>
            {
                return Link::chapter_playlist(*id);
            }
            _ => {}
        }
        match place {
            // The menu comes up again, on its own button.
            Place::Button(menu) | Place::ButtonOverride(menu) if dvd => Link::Menu {
                id: menu,
                button: None,
            },
            // Nothing happens.
            Place::Button(_) | Place::TitleButton | Place::Remote | Place::Parental => Link::NotSet,
            Place::FirstPlay if !dvd && matches!(link, Link::Menu { .. }) => Link::NotSet,
            // Encore leaves these as not set when what they led to is deleted: a title stops, a menu stays.
            Place::End | Place::EndOverride if dvd => Link::NotSet,
            // The disc stops.
            Place::FirstPlay
            | Place::FirstOverride
            | Place::ButtonOverride(_)
            | Place::End
            | Place::EndOverride => Link::Stop,
        }
    }

    /// Calls `visit` with every link of the project ([`Project::visit_links`]'s) and where it is.
    fn visit_links_at(&mut self, mut visit: impl FnMut(Place, &mut Link)) {
        let settings = &mut self.settings;
        visit(Place::FirstPlay, &mut settings.first_play);
        visit(Place::TitleButton, &mut settings.title_remote);
        visit(Place::TitleButton, &mut settings.main_timeline);
        if let Some(link) = settings.first_play_override.as_mut() {
            visit(Place::FirstOverride, link);
        }
        for (id, menu) in &mut self.menus {
            visit(Place::End, &mut menu.end_action);
            if let Some(link) = menu.override_link.as_mut() {
                visit(Place::EndOverride, link);
            }
            for button in &mut menu.buttons {
                visit(Place::Button(*id), &mut button.link);
                if let Some(link) = button.override_link.as_mut() {
                    visit(Place::ButtonOverride(*id), link);
                }
            }
        }
        for timeline in self.timelines.values_mut() {
            visit(Place::End, &mut timeline.end_action);
            visit(Place::Remote, &mut timeline.menu_remote);
            visit(Place::Remote, &mut timeline.popup_menu);
            visit(Place::Parental, &mut timeline.parental_alternative);
            if let Some(link) = timeline.override_link.as_mut() {
                visit(Place::EndOverride, link);
            }
            for chapter in &mut timeline.chapters {
                visit(Place::End, &mut chapter.end_action);
                if let Some(link) = chapter.override_link.as_mut() {
                    visit(Place::EndOverride, link);
                }
            }
        }
        for show in self.slideshows.values_mut() {
            visit(Place::End, &mut show.end_action);
            visit(Place::Remote, &mut show.menu_remote);
            if let Some(link) = show.override_link.as_mut() {
                visit(Place::EndOverride, link);
            }
        }
        for list in self.playlists.values_mut() {
            visit(Place::End, &mut list.end_action);
        }
        for list in self.chapter_playlists.values_mut() {
            visit(Place::End, &mut list.end_action);
            if let Some(link) = list.override_link.as_mut() {
                visit(Place::EndOverride, link);
            }
        }
    }
}

impl Black {
    /// The timeline with nothing on it but its sounds: each file starts where the one before ends (`frames_of` it), and
    /// none goes after one whose length is not known.
    fn timeline(self, frames_of: &dyn Fn(AssetId) -> Option<u32>) -> Timeline {
        let audio = self.sounds.split_first().map(|(first, later)| {
            let mut track = AudioTrack::of(*first);
            let mut end = frames_of(*first);
            for asset in later {
                let Some(start) = end else {
                    break;
                };
                track.more.push(AudioClip {
                    asset: *asset,
                    start,
                    trim_start: 0,
                    trim_end: None,
                    end_gap: 0,
                });
                end = frames_of(*asset).and_then(|frames| start.checked_add(frames));
            }
            track
        });
        Timeline {
            audio: audio.into_iter().collect(),
            description: self.description,
            end_action: self.end.0,
            end_action_streams: self.end.1,
            override_link: self.end_override.0,
            override_streams: self.end_override.1,
            menu_remote: self.remote.0,
            menu_remote_streams: self.remote.1,
            prohibited_ops: self.prohibited_ops,
            parental_level: self.parental_level,
            ..Timeline::empty(TimelineId(self.id), self.name)
        }
    }
}

#[cfg(test)]
mod tests {
    use crate::{DiscKind, Link, MenuId, PlaybackOrder, PlaylistItem, Project, Tick, TimelineId};
    use std::borrow::Cow;
    use std::error::Error;
    use std::path::Path;

    type Tested = Result<(), Box<dyn Error>>;

    /// A film with a chapter playlist, a slideshow, a playlist of both titles and two menus of a button, each of whose
    /// links leads somewhere.
    fn whole(kind: DiscKind) -> Result<Project, Box<dyn Error>> {
        let mut project = Project::default();
        project.settings.kind = kind;
        let video = project.add_asset(Path::new("a.m2v"))?;
        let picture = project.add_asset(Path::new("a.png"))?;
        let film = project.add_timeline(video, Some("Film".to_owned()))?;
        let entries = project.add_chapter_playlist(film, Some("Best".to_owned()))?;
        let found = project.chapter_playlists.get_mut(&entries).ok_or("list")?;
        found.chapters = vec![0];
        let show = project.add_slideshow(Some("Show".to_owned()))?;
        project.add_slide(show, picture, Tick(254_016_000_000))?;
        let list = project.add_playlist(None)?;
        project.add_playlist_entry(list, PlaylistItem::Timeline(film), None)?;
        project.add_playlist_entry(list, PlaylistItem::Slideshow(show), None)?;
        for _ in 0..2 {
            let menu = project.add_menu(None)?;
            let _ = project.add_button(menu, "Play".to_owned(), None, Link::Stop)?;
        }
        Ok(project)
    }

    fn menu(project: &Project) -> Result<MenuId, &'static str> {
        project.menus.keys().next().copied().ok_or("no menu")
    }

    /// The project with each of its links (an Override in each place for one) leading to `link`, as its disc has it.
    fn led_to(kind: DiscKind, link: &Link) -> Result<Project, Box<dyn Error>> {
        let mut project = whole(kind)?;
        let some = Some(Link::NotSet);
        project.settings.first_play_override.clone_from(&some);
        for menu in project.menus.values_mut() {
            menu.override_link.clone_from(&some);
            for button in &mut menu.buttons {
                button.override_link.clone_from(&some);
            }
        }
        for timeline in project.timelines.values_mut() {
            timeline.override_link.clone_from(&some);
        }
        for show in project.slideshows.values_mut() {
            show.override_link.clone_from(&some);
        }
        for list in project.chapter_playlists.values_mut() {
            list.override_link.clone_from(&some);
        }
        project.visit_links_at(|_, each| each.clone_from(link));
        assert!(project.links().into_iter().all(|each| each == link));
        let built = project.with_faults_as_built();
        assert!(matches!(built, Cow::Owned(_)), "{link:?}");
        let built = built.into_owned();
        for link in built.links() {
            assert!(built.leads_somewhere(link), "{link:?}");
        }
        assert!(matches!(built.with_faults_as_built(), Cow::Borrowed(_)));
        Ok(built)
    }

    /// What is in the places of `project`: first play and its override, the title button, a button and its override, the
    /// end action of a menu and of a title and the title's override, a menu remote.
    fn places(project: &Project) -> Option<[Link; 9]> {
        let settings = &project.settings;
        let menu = project.menus.values().next()?;
        let button = menu.buttons.first()?;
        let film = project.timelines.values().next()?;
        let chapter = film.chapters.first()?;
        assert_eq!(chapter.end_action, film.end_action);
        Some([
            settings.first_play.clone(),
            settings.first_play_override.clone()?,
            settings.title_remote.clone(),
            button.link.clone(),
            button.override_link.clone()?,
            menu.end_action.clone(),
            film.end_action.clone(),
            film.override_link.clone()?,
            film.menu_remote.clone(),
        ])
    }

    #[test]
    fn a_project_without_a_fault_is_left_alone() -> Tested {
        for kind in [DiscKind::Dvd, DiscKind::BluRay] {
            let project = whole(kind)?;
            assert!(matches!(project.with_faults_as_built(), Cow::Borrowed(_)));
        }
        Ok(())
    }

    /// M6.1375: a DVD's links to what is not in the project do what Encore CS6's do: a button (and its Override) shows its
    /// menu again, the first play stops, the rest is not set. A Blu-ray's do what they did.
    #[test]
    fn a_link_to_nothing_goes_where_the_disc_goes() -> Tested {
        let gone = [
            Link::Menu {
                id: MenuId(99),
                button: None,
            },
            Link::Timeline {
                id: TimelineId(99),
                chapter: 0,
            },
            Link::Timeline {
                id: TimelineId(3),
                chapter: 7,
            },
            Link::Slideshow { id: 99 },
            Link::Playlist { id: 99 },
            Link::chapter_playlist(99),
        ];
        let (none, stop) = (Link::NotSet, Link::Stop);
        for link in gone {
            let dvd = led_to(DiscKind::Dvd, &link)?;
            let again = Link::Menu {
                id: menu(&dvd)?,
                button: None,
            };
            let expected = [
                &stop, &stop, &none, &again, &again, &none, &none, &none, &none,
            ];
            assert_eq!(
                places(&dvd).ok_or("places")?,
                expected.map(Clone::clone),
                "{link:?}"
            );
            let disc = led_to(DiscKind::BluRay, &link)?;
            let first = if matches!(link, Link::Menu { .. }) {
                &none
            } else {
                &stop
            };
            let expected = [
                first, &stop, &none, &none, &stop, &stop, &stop, &stop, &none,
            ];
            assert_eq!(
                places(&disc).ok_or("places")?,
                expected.map(Clone::clone),
                "{link:?}"
            );
        }
        Ok(())
    }

    /// A menu without that button comes up on its own one, and a chapter playlist without that entry plays from its start,
    /// but for a DVD's button, whose menu comes up again.
    #[test]
    fn a_link_to_a_part_that_is_gone_goes_to_the_whole() -> Tested {
        for kind in [DiscKind::Dvd, DiscKind::BluRay] {
            let project = whole(kind)?;
            let other = *project.menus.keys().next_back().ok_or("no menu")?;
            let whole = Link::Menu {
                id: other,
                button: None,
            };
            let built = led_to(
                kind,
                &Link::Menu {
                    id: other,
                    button: Some(7),
                },
            )?;
            let all = places(&built).ok_or("places")?;
            assert!(all.iter().all(|link| *link == whole), "{all:?}");
            let list = *project.chapter_playlists.keys().next().ok_or("no list")?;
            let built = led_to(
                kind,
                &Link::ChapterPlaylist {
                    id: list,
                    entry: Some(7),
                },
            )?;
            let again = Link::Menu {
                id: menu(&built)?,
                button: None,
            };
            let whole = Link::chapter_playlist(list);
            let all = places(&built).ok_or("places")?;
            for (place, link) in all.iter().enumerate() {
                let button = kind == DiscKind::Dvd && (place == 3 || place == 4);
                assert_eq!(link, if button { &again } else { &whole }, "{place}");
            }
        }
        Ok(())
    }

    /// A playlist plays what is there (the whole title for a part that is gone), and a chapter playlist without its timeline
    /// is gone.
    #[test]
    fn lists_play_what_is_there() -> Tested {
        let mut project = whole(DiscKind::Dvd)?;
        let film = *project.timelines.keys().next().ok_or("no film")?;
        let entries = *project.chapter_playlists.keys().next().ok_or("no list")?;
        let mut lost = project
            .chapter_playlists
            .get(&entries)
            .ok_or("list")?
            .clone();
        lost.id = 90;
        lost.timeline = TimelineId(99);
        let _ = project.chapter_playlists.insert(90, lost);
        let list = project.playlists.values_mut().next().ok_or("no list")?;
        list.items = vec![
            PlaylistItem::Timeline(TimelineId(99)),
            PlaylistItem::TimelineChapter {
                id: film,
                chapter: 7,
            },
            PlaylistItem::ChapterPlaylist(90),
            PlaylistItem::ChapterPlaylistEntry {
                id: entries,
                entry: 7,
            },
        ];
        let built = project.with_faults_as_built();
        let list = built.playlists.values().next().ok_or("no list")?;
        let expected = [
            PlaylistItem::Timeline(film),
            PlaylistItem::ChapterPlaylist(entries),
        ];
        assert_eq!(list.items, expected);
        assert_eq!(built.chapter_playlists.len(), 1);
        Ok(())
    }

    /// M6.1392: an entry of a chapter that its timeline does not have is not on the disc: the entries after it go down, with
    /// what leads to them, and what led to it is not set. A list of nothing else is an empty one.
    #[test]
    fn an_entry_of_a_chapter_that_is_gone_is_left_out() -> Tested {
        for kind in [DiscKind::Dvd, DiscKind::BluRay] {
            let mut project = whole(kind)?;
            let film = *project.timelines.keys().next().ok_or("no film")?;
            project.add_chapter(film, Tick(254_016_000_000 * 5), None)?;
            let list = *project.chapter_playlists.keys().next().ok_or("no list")?;
            let found = project.chapter_playlists.get_mut(&list).ok_or("list")?;
            found.chapters = vec![7, 1, 9, 0];
            let to = |entry: u32| Link::ChapterPlaylist {
                id: list,
                entry: Some(entry),
            };
            project.settings.first_play = to(3);
            project.settings.title_remote = to(2);
            let item = |entry: u32| PlaylistItem::ChapterPlaylistEntry { id: list, entry };
            let plays = project.playlists.values_mut().next().ok_or("no list")?;
            plays.items = vec![item(0), item(1), item(3)];
            let built = project.with_faults_as_built();
            let found = built.chapter_playlists.get(&list).ok_or("list")?;
            assert_eq!(found.chapters, [1, 0]);
            assert_eq!(built.settings.first_play, to(1));
            assert_eq!(built.settings.title_remote, Link::NotSet);
            let plays = built.playlists.values().next().ok_or("no list")?;
            assert_eq!(plays.items, [item(0), item(1)]);
            assert!(matches!(built.with_faults_as_built(), Cow::Borrowed(_)));

            let found = project.chapter_playlists.get_mut(&list).ok_or("list")?;
            found.chapters = vec![7, 9];
            let built = project.with_faults_as_built();
            match kind {
                DiscKind::Dvd => assert!(built.timelines.contains_key(&TimelineId(list))),
                DiscKind::BluRay => {
                    let found = built.chapter_playlists.get(&list).ok_or("list")?;
                    assert!(found.chapters.is_empty());
                }
            }
        }
        Ok(())
    }

    /// A slideshow without a slide, and a DVD's chapter playlist without an entry, are timelines with nothing on them, with
    /// their names, end actions and all that leads to them.
    #[test]
    fn a_title_with_nothing_to_play_is_a_timeline_with_nothing_on_it() -> Tested {
        for kind in [DiscKind::Dvd, DiscKind::BluRay] {
            let mut project = whole(kind)?;
            let show = *project.slideshows.keys().next().ok_or("no show")?;
            let list = *project.chapter_playlists.keys().next().ok_or("no list")?;
            let found = project.slideshows.get_mut(&show).ok_or("show")?;
            found.slides.clear();
            found.end_action = Link::chapter_playlist(list);
            let found = project.chapter_playlists.get_mut(&list).ok_or("list")?;
            found.chapters.clear();
            found.order = PlaybackOrder::Random;
            found.end_action = Link::Slideshow { id: show };
            project.settings.first_play = Link::ChapterPlaylist {
                id: list,
                entry: Some(0),
            };
            let built = project.with_faults_as_built();
            let black = |id: u64| Link::Timeline {
                id: TimelineId(id),
                chapter: 0,
            };
            let dvd = kind == DiscKind::Dvd;
            assert!(built.slideshows.is_empty());
            assert_eq!(built.chapter_playlists.is_empty(), dvd);
            let in_place = built.timelines.get(&TimelineId(show)).ok_or("no title")?;
            assert!(in_place.plays_nothing() && in_place.name == "Show");
            // (One made before the film does not become the first title.)
            let mut early = Project::default();
            early.settings.kind = kind;
            let _ = early.add_slideshow(None)?;
            let video = early.add_asset(Path::new("a.m2v"))?;
            let film = early.add_timeline(video, None)?;
            let order = early.with_faults_as_built().dvd_timeline_order();
            assert_eq!((order.len(), order.first()), (2, Some(&film)));
            // (A Blu-ray's empty chapter playlist goes nowhere.)
            let to_list = Link::chapter_playlist(list);
            let expected = if dvd { black(list) } else { to_list };
            assert_eq!(in_place.end_action, expected);
            let items = &built.playlists.values().next().ok_or("no list")?.items;
            assert_eq!(
                items.last(),
                Some(&PlaylistItem::Timeline(TimelineId(show)))
            );
            if dvd {
                assert_eq!(built.settings.first_play, black(list));
                let in_place = built.timelines.get(&TimelineId(list)).ok_or("no title")?;
                assert!(in_place.plays_nothing() && in_place.name == "Best");
                assert_eq!(in_place.end_action, black(show));
            }
        }
        Ok(())
    }

    /// M6.1656: a slideshow without a slide that has sound is a timeline of its sound files, one after another on one
    /// audio track, as long as they last: Encore CS6's DVD plays its sound over black (docs/encore-behavior.md 9.151).
    /// It was a timeline with nothing on it, a moment of black without the sound. Without the files' lengths, the first
    /// one alone.
    #[test]
    fn a_slideshow_of_sound_alone_is_a_timeline_of_its_sound() -> Tested {
        use crate::{AssetId, AudioClip};
        for kind in [DiscKind::Dvd, DiscKind::BluRay] {
            let mut project = whole(kind)?;
            let show = *project.slideshows.keys().next().ok_or("no show")?;
            let a = project.add_asset(Path::new("a.wav"))?;
            let b = project.add_asset(Path::new("b.wav"))?;
            let c = project.add_asset(Path::new("c.wav"))?;
            let found = project.slideshows.get_mut(&show).ok_or("show")?;
            found.slides.clear();
            found.audio_clips = vec![a, b, c];
            let frames = |asset: AssetId| match asset {
                asset if asset == a => Some(90),
                asset if asset == b => Some(60),
                _ => None,
            };
            let built = project.with_faults_as_built_sounded(&frames);
            assert!(built.slideshows.is_empty(), "{kind:?}");
            let title = built.timelines.get(&TimelineId(show)).ok_or("no title")?;
            let [track] = &title.audio[..] else {
                return Err(format!("{kind:?}: {} audio tracks", title.audio.len()).into());
            };
            assert_eq!(
                (track.asset, track.start, track.language.as_str()),
                (a, 0, ""),
                "{kind:?}"
            );
            let clip = |asset, start| AudioClip {
                asset,
                start,
                trim_start: 0,
                trim_end: None,
                end_gap: 0,
            };
            assert_eq!(track.more, [clip(b, 90), clip(c, 150)], "{kind:?}");
            assert!(!title.plays_nothing() && title.name == "Show", "{kind:?}");
            // (A length not known leaves out the files after it.)
            let first = project.with_faults_as_built();
            let title = first.timelines.get(&TimelineId(show)).ok_or("no title")?;
            let [track] = &title.audio[..] else {
                return Err(format!("{kind:?}: {} audio tracks", title.audio.len()).into());
            };
            assert_eq!((track.asset, track.more.len()), (a, 0), "{kind:?}");
        }
        Ok(())
    }
}
