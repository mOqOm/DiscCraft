//! A small model of what a project's links, end actions, overrides and playlists mean to a viewer, and projects put
//! together at random: what a disc's navigation is compared with (the DVD's here, the Blu-ray's in `disccraft-bd`).

use disccraft_project::{
    DiscKind, Link, MenuId, PlaybackOrder, PlaylistItem, Project, Tick, TimelineId,
};
use std::path::Path;

/// Where a viewer is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum At {
    Menu(MenuId, u8),
    Title(PlaylistItem, u16),
    Stopped,
}

/// What ends: the place a link is followed from.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum From {
    Menu,
    Title,
}

/// A viewer of `project`, following its links as the Properties panel names them.
#[derive(Debug, Clone)]
pub struct Viewer<'a> {
    project: &'a Project,
    pub at: At,
    last_menu: Option<MenuId>,
    /// M6.1670: the button the last menu on screen had when it was left (the player's SPRM8), which a DVD's last menu
    /// comes back with, as Encore CS6's (docs/encore-behavior.md 9.154).
    last_button: Option<u8>,
    /// The playlist that plays, and its item.
    queue: Option<(u64, usize)>,
    /// What replaces the end action of what plays now.
    instead: Option<Link>,
    /// What the Menu or Title key left: the title, its playlist and what replaces its end action (M6.1668: on a DVD
    /// also a title whose end led to a menu, [`Viewer::called_from`]; M6.1680: on a Blu-ray a timeline or a slideshow
    /// whose end action called the menu, [`Viewer::called_by_its_end`]).
    left: Option<(At, Option<(u64, usize)>, Option<Link>)>,
    /// Another title has played since: a Blu-ray player still has the one that was left to go back to, a DVD player does
    /// not, so what Resume does now is the player's.
    pub overtaken: bool,
    /// Links followed since the last key.
    pub steps: u32,
    /// M6.1615: the disc's override while the menu the first play shows is on screen for the first time, and ends: it
    /// goes there in place of its end action, as on Encore's DVD (docs/encore-behavior.md 9.143).
    first_showing: Option<Link>,
}

/// The override, when it applies: the link plays a title.
fn instead(link: &Link, other: Option<&Link>) -> Option<Link> {
    let plays = matches!(
        link,
        Link::Timeline { .. }
            | Link::Slideshow { .. }
            | Link::Playlist { .. }
            | Link::ChapterPlaylist { .. }
    );
    other
        .filter(|other| plays && **other != Link::NotSet)
        .cloned()
}

impl<'a> Viewer<'a> {
    pub fn start(project: &'a Project) -> Self {
        let mut viewer = Self {
            project,
            at: At::Stopped,
            last_menu: None,
            last_button: None,
            queue: None,
            instead: instead(
                &project.settings.first_play,
                project.settings.first_play_override.as_ref(),
            ),
            left: None,
            overtaken: false,
            steps: 0,
            first_showing: None,
        };
        match &project.settings.first_play {
            // Nothing is set, or there is nothing to go back to yet: the first menu, else the first title.
            Link::NotSet | Link::LastMenu | Link::Resume => {
                if let Some(id) = project.menus.keys().next() {
                    viewer.show(*id, None);
                } else if let Some(id) = project.timelines.keys().next() {
                    viewer.play(PlaylistItem::Timeline(*id), 1);
                }
            }
            link => viewer.follow(&link.clone(), From::Title),
        }
        if let (At::Menu(id, _), Some(first)) = (viewer.at, project.first_play_menu_that_ends())
            && id == first
        {
            viewer.first_showing = project.first_play_override_in_use().cloned();
        }
        viewer
    }

    /// The menu on screen is left: its button is kept (SPRM8).
    fn leave_menu(&mut self) {
        if let At::Menu(_, button) = self.at {
            self.last_button = Some(button);
        }
    }

    fn show(&mut self, id: MenuId, button: Option<u32>) {
        self.leave_menu();
        let menu = &self.project.menus[&id];
        let last = u32::try_from(menu.buttons.len()).unwrap().saturating_sub(1);
        let button = button
            .filter(|button| *button <= last)
            .unwrap_or(menu.default_button.min(last));
        self.at = At::Menu(id, u8::try_from(button + 1).unwrap());
        self.last_menu = Some(id);
        self.queue = None;
        self.instead = None;
        self.first_showing = None;
    }

    fn play(&mut self, item: PlaylistItem, chapter: u16) {
        self.leave_menu();
        self.at = At::Title(item, chapter);
        self.overtaken |= self.left.take().is_some();
    }

    /// Plays a playlist's item: its title, from the chapter or the entry it names as a link to it plays from there
    /// (M6.1274).
    fn play_item(&mut self, item: PlaylistItem) {
        self.follow_title(&item.link());
    }

    /// Plays the title `link` names, from its chapter or entry (a list played at random starts as it does).
    fn follow_title(&mut self, link: &Link) {
        match link {
            Link::Timeline { id, chapter } => self.play(
                PlaylistItem::Timeline(*id),
                u16::try_from(chapter + 1).unwrap(),
            ),
            Link::Slideshow { id } => self.play(PlaylistItem::Slideshow(*id), 1),
            // M6.1266: from the entry the link names (a list played at random starts as it does).
            Link::ChapterPlaylist { id, entry } => {
                let sequential =
                    self.project.chapter_playlists[id].order == PlaybackOrder::Sequential;
                let chapter = entry
                    .filter(|_| sequential)
                    .map_or(1, |entry| u16::try_from(entry + 1).unwrap());
                self.play(PlaylistItem::ChapterPlaylist(*id), chapter);
            }
            other => panic!("{other:?} plays no title"),
        }
    }

    fn blu_ray(&self) -> bool {
        self.project.settings.kind == DiscKind::BluRay
    }

    fn follow(&mut self, link: &Link, from: From) {
        self.steps += 1;
        if self.steps > 100 {
            return;
        }
        match link {
            Link::Stop => self.at = At::Stopped,
            // A button that leads nowhere leaves its menu on screen.
            Link::NotSet if from == From::Menu => {}
            Link::NotSet => self.at = At::Stopped,
            Link::LastMenu => {
                let first = self.project.menus.keys().next();
                let menu = self.last_menu.or(first.copied()).unwrap();
                // M6.1670: a DVD's with the button it had (a Blu-ray's with its default, as Encore's).
                self.leave_menu();
                let kept = self
                    .last_button
                    .filter(|button| *button != 0 && !self.blu_ray());
                self.show(menu, kept.map(|button| u32::from(button) - 1));
            }
            Link::Resume => match (from, self.left.take()) {
                (From::Menu, Some((at, queue, instead))) => {
                    self.leave_menu();
                    (self.at, self.queue, self.instead) = (at, queue, instead);
                }
                // Nothing was left: the menu stays.
                (From::Menu, None) => {}
                (From::Title, _) => self.at = At::Stopped,
            },
            Link::Menu { id, button } => self.show(*id, *button),
            Link::Timeline { .. } | Link::Slideshow { .. } | Link::ChapterPlaylist { .. } => {
                self.follow_title(link);
            }
            Link::Playlist { id } => match self.project.playlists[id].items.first() {
                Some(first) => {
                    self.queue = Some((*id, 0));
                    self.play_item(*first);
                }
                None => self.playlist_ends(*id),
            },
        }
    }

    fn playlist_ends(&mut self, id: u64) {
        self.queue = None;
        let end = self.project.playlists[&id].end_action.clone();
        let link = self.instead.take().unwrap_or(end);
        self.follow(&link, From::Title);
    }

    /// M6.1310: the end action of a chapter of `item` from `chapter` on, the first there is (Encore's chapter End
    /// Action), with its override: a timeline's own; a chapter playlist plays its entries without them. M6.1648: a
    /// project playlist's item ends there as an item (the playlist goes on, [`Viewer::item_ends`]) without it, as
    /// Encore's DVD and Blu-ray (docs/encore-behavior.md 9.149).
    fn chapter_end(&self, item: PlaylistItem, chapter: u16) -> Option<(Link, Option<Link>)> {
        let PlaylistItem::Timeline(id) = item else {
            return None;
        };
        if self.queue.is_some() {
            return None;
        }
        self.project.timelines[&id]
            .chapters
            .iter()
            .skip(usize::from(chapter).saturating_sub(1))
            .find(|found| found.end_action != Link::NotSet)
            .map(|found| (found.end_action.clone(), found.override_link.clone()))
    }

    /// M6.1310: a chapter's end action leaves the title: the playlist and what replaced the title's end action go, and
    /// the chapter's override counts. On a Blu-ray what replaces the title's end action goes there first, as Encore's
    /// does (a DVD's cell command does not look).
    fn leave_by(&mut self, (link, other): (&Link, Option<&Link>), item: PlaylistItem) {
        self.overtaken |= self.left.take().is_some();
        self.queue = None;
        if self.blu_ray()
            && let Some(instead) = self.instead.take()
        {
            self.follow(&instead, From::Title);
            return;
        }
        let pending = self.instead.take();
        self.instead = instead(link, other);
        self.follow(link, From::Title);
        self.called_from(item, pending);
        self.called_by_its_end(item, link);
    }

    /// M6.1668: a DVD's title calls the menu its end leads to with CallSS, resume cell 1 (as Encore CS6's,
    /// docs/encore-behavior.md 9.153): Resume there plays the title again from its start, with the override that was
    /// `pending` (a chapter's end action leaves it, a title's end has used it). (A Blu-ray's player keeps what was
    /// there.)
    fn called_from(&mut self, item: PlaylistItem, pending: Option<Link>) {
        if !self.blu_ray() && matches!(self.at, At::Menu(..)) {
            (self.left, self.overtaken) = (Some((At::Title(item, 1), None, pending)), false);
        }
    }

    /// M6.1680: a Blu-ray's timeline or slideshow calls the menu its own end action, or a chapter's, leads to when that
    /// menu never ends by itself ([`Project::bd_end_calls_menu`]): Resume there plays the title again from its start, as
    /// on a DVD (the user's choice of 2026-12-30). Not what replaces its end action (an override goes there by a jump),
    /// nor a project playlist's item, nor a chapter playlist.
    fn called_by_its_end(&mut self, item: PlaylistItem, link: &Link) {
        if self.blu_ray()
            && matches!(item, PlaylistItem::Timeline(_) | PlaylistItem::Slideshow(_))
            && matches!(self.at, At::Menu(..))
            && self.project.bd_end_calls_menu(link)
        {
            (self.left, self.overtaken) = (Some((At::Title(item, 1), None, None)), false);
        }
    }

    /// M6.1310: the chapter playing has played to its end: its end action, else the next chapter (after the last, the
    /// title's end). M6.1648: in a project playlist, a chapter with an end action ends the item.
    pub fn chapter_ends(&mut self) {
        let At::Title(item, chapter) = self.at else {
            return;
        };
        let own = match item {
            PlaylistItem::Timeline(id) => self.project.timelines[&id]
                .chapters
                .get(usize::from(chapter).saturating_sub(1))
                .filter(|found| found.end_action != Link::NotSet)
                .map(|found| (found.end_action.clone(), found.override_link.clone())),
            _ => None,
        };
        if let Some((link, other)) = own {
            if self.item_ends() {
                self.called_from(item, None);
                return;
            }
            self.leave_by((&link, other.as_ref()), item);
            return;
        }
        let chapters = match item {
            PlaylistItem::Timeline(id) => self.project.timelines[&id].chapters.len(),
            _ => 0,
        };
        if usize::from(chapter) >= chapters {
            self.title_ends();
        } else {
            self.at = At::Title(item, chapter + 1);
        }
    }

    pub fn title_ends(&mut self) {
        let At::Title(item, chapter) = self.at else {
            return;
        };
        // M6.1310: the chapters' end actions first, each as its chapter ends.
        if let Some((link, other)) = self.chapter_end(item, chapter) {
            self.leave_by((&link, other.as_ref()), item);
            return;
        }
        if self.item_ends() {
            self.called_from(item, None);
            return;
        }
        self.overtaken |= self.left.take().is_some();
        let (end, other) = match item {
            PlaylistItem::Timeline(id) => {
                let timeline = &self.project.timelines[&id];
                (&timeline.end_action, timeline.override_link.as_ref())
            }
            PlaylistItem::Slideshow(id) => {
                let show = &self.project.slideshows[&id];
                (&show.end_action, show.override_link.as_ref())
            }
            PlaylistItem::ChapterPlaylist(id) => {
                let list = &self.project.chapter_playlists[&id];
                (&list.end_action, list.override_link.as_ref())
            }
            // (What plays is a whole title, from a chapter.)
            PlaylistItem::TimelineChapter { .. } | PlaylistItem::ChapterPlaylistEntry { .. } => {
                panic!("{item:?} is not a title")
            }
        };
        match self.instead.take() {
            Some(link) => self.follow(&link, From::Title),
            None => {
                self.instead = instead(end, other);
                self.follow(&end.clone(), From::Title);
                self.called_by_its_end(item, end);
            }
        }
        self.called_from(item, None);
    }

    /// A project playlist's item has ended: its next item, else the playlist's end. False outside a playlist.
    fn item_ends(&mut self) -> bool {
        let Some((id, index)) = self.queue else {
            return false;
        };
        self.overtaken |= self.left.take().is_some();
        match self.project.playlists[&id].items.get(index + 1) {
            Some(next) => {
                self.queue = Some((id, index + 1));
                self.play_item(*next);
            }
            None => self.playlist_ends(id),
        }
        true
    }

    pub fn enter(&mut self) {
        let At::Menu(id, button) = self.at else {
            return;
        };
        let pressed = &self.project.menus[&id].buttons[usize::from(button) - 1];
        self.instead = instead(&pressed.link, pressed.override_link.as_ref());
        self.follow(&pressed.link.clone(), From::Menu);
    }

    pub fn menu_times_out(&mut self) {
        let At::Menu(id, _) = self.at else {
            return;
        };
        if let Some(link) = self.first_showing.take() {
            self.instead = None;
            self.follow(&link, From::Title);
            return;
        }
        let menu = &self.project.menus[&id];
        if menu.end_action == Link::Resume && self.left.is_none() && self.blu_ray() {
            // Nothing to go back to: the menu comes up again.
            self.show(id, None);
        } else if menu.end_action != Link::NotSet {
            self.instead = instead(&menu.end_action, menu.override_link.as_ref());
            self.follow(&menu.end_action.clone(), From::Menu);
        }
    }

    /// The remote's Menu key while a title plays.
    pub fn menu_key(&mut self) {
        let At::Title(item, _) = self.at else {
            return;
        };
        let remote = match item {
            PlaylistItem::Timeline(id) => &self.project.timelines[&id].menu_remote,
            PlaylistItem::ChapterPlaylist(id) => {
                let master = self.project.chapter_playlists[&id].timeline;
                &self.project.timelines[&master].menu_remote
            }
            PlaylistItem::Slideshow(id) => &self.project.slideshows[&id].menu_remote,
            PlaylistItem::TimelineChapter { .. } | PlaylistItem::ChapterPlaylistEntry { .. } => {
                panic!("{item:?} is not a title")
            }
        };
        let nothing = match remote {
            Link::NotSet | Link::Resume => true,
            Link::LastMenu => self.project.menus.is_empty(),
            _ => false,
        };
        if nothing {
            return;
        }
        let left = (self.at, self.queue.take(), self.instead.take());
        self.follow(&remote.clone(), From::Title);
        if matches!(self.at, At::Menu(..)) {
            (self.left, self.overtaken) = (Some(left), false);
        }
    }

    /// The remote's Title key.
    pub fn title_key(&mut self) {
        let blu_ray = self.blu_ray();
        let remote = self.project.settings.title_remote.clone();
        let menu = match &remote {
            Link::Menu { id, button } => Some((*id, *button)),
            _ => self.project.menus.keys().next().map(|id| (*id, None)),
        };
        if self.at == At::Stopped {
            return;
        }
        // M6.1265: a Title button that plays a title or stops goes there, as a menu's button would: what played is
        // left behind as for a menu.
        if remote.plays_title() || remote == Link::Stop {
            if matches!(self.at, At::Title(..)) {
                self.left = Some((self.at, self.queue.take(), self.instead.take()));
                self.overtaken = false;
            }
            (self.queue, self.instead) = (None, None);
            self.follow(&remote, From::Menu);
            return;
        }
        let Some((menu, button)) = menu else {
            // A Blu-ray without menus starts again.
            if let Some(id) = self.project.timelines.keys().next().filter(|_| blu_ray) {
                (self.queue, self.instead) = (None, None);
                self.play(PlaylistItem::Timeline(*id), 1);
            }
            return;
        };
        if matches!(self.at, At::Title(..)) {
            self.left = Some((self.at, self.queue.take(), self.instead.take()));
            self.overtaken = false;
        }
        self.show(menu, button);
    }
}

/// Numbers that look random and are the same in every run.
pub struct Dice(pub u64);

impl Dice {
    pub fn below(&mut self, count: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        usize::try_from((self.0 >> 11) % u64::try_from(count.max(1)).unwrap()).unwrap()
    }

    pub fn one_in(&mut self, count: usize) -> bool {
        self.below(count) == 0
    }
}

/// The places links can lead to.
#[derive(Default)]
struct Places {
    /// With their numbers of buttons.
    menus: Vec<(MenuId, usize)>,
    timelines: Vec<(TimelineId, u32)>,
    slideshows: Vec<u64>,
    /// With their numbers of entries.
    chapter_playlists: Vec<(u64, usize)>,
    playlists: Vec<u64>,
}

impl Places {
    /// An item of a playlist: a slideshow, a chapter playlist whole or from one of its entries, or a timeline from one
    /// of its chapters (M6.1274).
    fn random_item(&self, dice: &mut Dice) -> PlaylistItem {
        match dice.below(6) {
            0 if !self.slideshows.is_empty() => {
                PlaylistItem::Slideshow(self.slideshows[dice.below(self.slideshows.len())])
            }
            1 | 2 if !self.chapter_playlists.is_empty() => {
                let (list, entries) =
                    self.chapter_playlists[dice.below(self.chapter_playlists.len())];
                let entry = dice.below(2 * entries);
                if entry < entries {
                    let entry = u32::try_from(entry).unwrap();
                    PlaylistItem::ChapterPlaylistEntry { id: list, entry }
                } else {
                    PlaylistItem::ChapterPlaylist(list)
                }
            }
            _ => {
                let (timeline, chapters) = self.timelines[dice.below(self.timelines.len())];
                let chapter = dice.below(usize::try_from(chapters).unwrap());
                PlaylistItem::timeline_chapter(timeline, u32::try_from(chapter).unwrap())
            }
        }
    }

    fn link(&self, dice: &mut Dice) -> Link {
        loop {
            let found = match dice.below(12) {
                0 => Some(Link::NotSet),
                1 => Some(Link::Stop),
                2 => (!self.menus.is_empty()).then_some(Link::LastMenu),
                3 => Some(Link::Resume),
                4 | 5 => {
                    let which = dice.below(self.menus.len());
                    self.menus.get(which).map(|(id, buttons)| {
                        let button = dice.below(2 * buttons);
                        Link::Menu {
                            id: *id,
                            button: (button < *buttons).then(|| u32::try_from(button).unwrap()),
                        }
                    })
                }
                6 => {
                    let which = dice.below(self.slideshows.len());
                    let id = self.slideshows.get(which);
                    id.map(|id| Link::Slideshow { id: *id })
                }
                7 => {
                    let which = dice.below(self.chapter_playlists.len());
                    self.chapter_playlists.get(which).map(|(id, entries)| {
                        // M6.1266: the whole list or one of its entries.
                        let entry = dice.below(2 * entries);
                        Link::ChapterPlaylist {
                            id: *id,
                            entry: (entry < *entries).then(|| u32::try_from(entry).unwrap()),
                        }
                    })
                }
                8 | 9 => {
                    let which = dice.below(self.playlists.len());
                    let id = self.playlists.get(which);
                    id.map(|id| Link::Playlist { id: *id })
                }
                _ => {
                    let which = dice.below(self.timelines.len());
                    self.timelines.get(which).map(|(id, chapters)| {
                        let chapter = dice.below(usize::try_from(*chapters).unwrap());
                        Link::Timeline {
                            id: *id,
                            chapter: u32::try_from(chapter).unwrap(),
                        }
                    })
                }
            };
            if let Some(link) = found {
                return link;
            }
        }
    }

    fn other(&self, dice: &mut Dice) -> Option<Link> {
        dice.one_in(3).then(|| self.link(dice))
    }

    /// Where the disc's Title button can go (M6.1265, M6.1266): a menu or one of its buttons, a timeline from its
    /// start, a slideshow, a playlist, a whole chapter playlist, Stop, or nothing.
    fn title_button(&self, dice: &mut Dice) -> Link {
        loop {
            let link = self.link(dice);
            if link.suits_title_button() {
                return link;
            }
        }
    }
}

/// A project of a few titles, slideshows, playlists and menus of the video `clip` (with a chapter every `step`) and the
/// picture `slide`, linked at random.
pub fn random_project(
    kind: DiscKind,
    (clip, slide): (&Path, &Path),
    step: Tick,
    dice: &mut Dice,
) -> Project {
    let mut project = Project::default();
    project.settings.kind = kind;
    let video = project.add_asset(clip).unwrap();
    let image = project.add_asset(slide).unwrap();
    let mut places = Places::default();
    for _ in 0..1 + dice.below(3) {
        let id = project.add_timeline(video, None).unwrap();
        let chapters = 1 + dice.below(4);
        for chapter in 1..chapters {
            let at = Tick(step.0 * i64::try_from(chapter).unwrap());
            let _ = project.add_chapter(id, at, None).unwrap();
        }
        places
            .timelines
            .push((id, u32::try_from(chapters).unwrap()));
    }
    for _ in 0..dice.below(3) {
        let id = project.add_slideshow(None).unwrap();
        for _ in 0..1 + dice.below(3) {
            let _ = project.add_slide(id, image, step).unwrap();
        }
        places.slideshows.push(id);
    }
    for _ in 0..dice.below(3) {
        let (master, chapters) = places.timelines[dice.below(places.timelines.len())];
        let id = project.add_chapter_playlist(master, None).unwrap();
        let entries = 1 + dice.below(4);
        for _ in 0..entries {
            let chapter = dice.below(usize::try_from(chapters).unwrap());
            let chapter = u32::try_from(chapter).unwrap();
            let _ = project
                .add_chapter_playlist_entry(id, chapter, None)
                .unwrap();
        }
        places.chapter_playlists.push((id, entries));
    }
    for _ in 0..dice.below(3) {
        let id = project.add_playlist(None).unwrap();
        for _ in 0..1 + dice.below(4) {
            let item = places.random_item(dice);
            let _ = project.add_playlist_entry(id, item, None).unwrap();
        }
        places.playlists.push(id);
    }
    for _ in 0..dice.below(4) {
        let id = project.add_menu(None).unwrap();
        places.menus.push((id, 1 + dice.below(4)));
    }
    for (menu, buttons) in &places.menus {
        project.menu_mut(*menu).unwrap().buttons.clear();
        for index in 0..*buttons {
            let link = places.link(dice);
            let rect = disccraft_project::Rect {
                x: 100,
                y: u32::try_from(60 + index * 90).unwrap().try_into().unwrap(),
                w: 200,
                h: 60,
            };
            let _ = project
                .add_button(*menu, format!("{index}"), Some(rect), link)
                .unwrap();
        }
        let end = if dice.one_in(2) {
            places.link(dice)
        } else {
            Link::NotSet
        };
        let (other, default) = (places.other(dice), dice.below(4));
        let found = project.menu_mut(*menu).unwrap();
        found.override_link = other;
        if end != Link::NotSet {
            found.duration_seconds = Some(10);
        }
        found.end_action = end;
        let last = found.buttons.len() - 1;
        found.default_button = u32::try_from(default.min(last)).unwrap();
        for button in &mut found.buttons {
            button.override_link = places.other(dice);
        }
    }
    for (id, _) in &places.timelines {
        let (end, other, remote) = (places.link(dice), places.other(dice), places.link(dice));
        let found = project.timeline_mut(*id).unwrap();
        found.end_action = end;
        found.override_link = other;
        found.menu_remote = remote;
        // M6.1310: now and then a chapter's own end action and override.
        let chapters = found.chapters.len();
        for index in 0..chapters {
            if !dice.one_in(4) {
                continue;
            }
            let (end, other) = (places.link(dice), places.other(dice));
            let chapter = &mut project.timeline_mut(*id).unwrap().chapters[index];
            chapter.end_action = end;
            chapter.override_link = other;
        }
    }
    for id in &places.slideshows {
        let (end, other) = (places.link(dice), places.other(dice));
        let remote = if dice.one_in(2) {
            Link::LastMenu
        } else {
            places.link(dice)
        };
        let found = project.slideshows.get_mut(id).unwrap();
        (found.end_action, found.override_link, found.menu_remote) = (end, other, remote);
    }
    for (id, _) in &places.chapter_playlists {
        let (end, other) = (places.link(dice), places.other(dice));
        let found = project.chapter_playlists.get_mut(id).unwrap();
        found.end_action = end;
        found.override_link = other;
    }
    for id in &places.playlists {
        project.playlists.get_mut(id).unwrap().end_action = places.link(dice);
    }
    project.settings.first_play = places.link(dice);
    project.settings.first_play_override = places.other(dice);
    if dice.one_in(2) {
        project.settings.title_remote = places.title_button(dice);
    }
    project
}

/// The links of `project`, for a failure's message.
pub fn described(project: &Project) -> String {
    let mut lines = vec![format!(
        "  first play {:?} over {:?}, title key {:?}",
        project.settings.first_play,
        project.settings.first_play_override,
        project.settings.title_remote
    )];
    for (id, found) in &project.timelines {
        lines.push(format!(
            "  timeline {id}: {} chapters, end {:?} over {:?}, menu key {:?}",
            found.chapters.len(),
            found.end_action,
            found.override_link,
            found.menu_remote
        ));
        for (index, chapter) in found.chapters.iter().enumerate() {
            if chapter.end_action != Link::NotSet {
                lines.push(format!(
                    "    chapter {}: end {:?} over {:?}",
                    index + 1,
                    chapter.end_action,
                    chapter.override_link
                ));
            }
        }
    }
    for (id, found) in &project.slideshows {
        lines.push(format!(
            "  slideshow {id}: end {:?} over {:?}, menu key {:?}",
            found.end_action, found.override_link, found.menu_remote
        ));
    }
    for (id, found) in &project.chapter_playlists {
        lines.push(format!(
            "  chapter playlist {id} of {}: {:?}, end {:?} over {:?}",
            found.timeline, found.chapters, found.end_action, found.override_link
        ));
    }
    for (id, found) in &project.playlists {
        lines.push(format!(
            "  playlist {id}: {:?}, end {:?}",
            found.items, found.end_action
        ));
    }
    for (id, found) in &project.menus {
        lines.push(format!(
            "  menu {id}: default {}, end {:?} over {:?}",
            found.default_button, found.end_action, found.override_link
        ));
        for button in &found.buttons {
            lines.push(format!(
                "    button {:?} over {:?}",
                button.link, button.override_link
            ));
        }
    }
    lines.join("\n")
}
