//! M6.1143: an item that nothing on the disc leads to and that would stop the build is left off the disc: the rest can be
//! built all the same. One that builds is on the disc, as it always was.

use super::{StopItem, build_stops};
use disccraft_project::{AssetId, DiscKind, Link, Project, ProjectError, Severity};
use std::cell::RefCell;
use std::collections::BTreeSet;

/// An item a build leaves off the disc.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftOff {
    /// A timeline, a slideshow or a menu.
    pub item: StopItem,
    /// Its name.
    pub name: String,
}

impl LeftOff {
    /// What it is and its name, as the command line says it: `menu "Extras"`.
    #[must_use]
    pub fn named(&self) -> String {
        let kind = match self.item {
            StopItem::Timeline(_) => "timeline",
            StopItem::Slideshow(_) => "slideshow",
            StopItem::Menu(_) => "menu",
            StopItem::Disc | StopItem::Asset(_) => "item",
        };
        format!("{kind} \"{}\"", self.name)
    }
}

/// The timelines, slideshows and menus of `project` that nothing leads to ([`Project::reached_at_most`]) and that would stop
/// its build, each at a fault of its own. None when the disc would have nothing to play without them: the build says what
/// is wrong with them then. (A file that is gone stops nothing where its transcode was located.)
#[must_use]
pub fn left_off(project: &Project) -> Vec<LeftOff> {
    match project.with_located_transcodes() {
        Ok(located) => of_located(&located),
        Err(_) => Vec::new(),
    }
}

thread_local! {
    /// M6.1431: what [`of_located`] found last on this thread: in which look ([`disccraft_transcode::OneLook::current`]), of
    /// which project.
    static FOUND: RefCell<Option<(u64, Project, Vec<LeftOff>)>> = const { RefCell::new(None) };
}

#[cfg(test)]
thread_local! {
    /// How many times this thread has found what is left off a project ([`found_left_off`]).
    static FINDS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    /// How many items this thread has removed from a project ([`remove`]).
    static REMOVALS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// [`left_off`] of a project whose transcoded files are in their assets' place. M6.1431: found once while a
/// [`disccraft_transcode::OneLook`] is held and the project stays as it is: the window's estimate and its check (which it
/// makes together) each found it, 10 to 30 seconds for a project of 1,000 timelines that nothing leads to.
fn of_located(project: &Project) -> Vec<LeftOff> {
    let look = disccraft_transcode::OneLook::current();
    let kept = FOUND.with_borrow(|found| {
        let (of, kept, left) = found.as_ref()?;
        (look == Some(*of) && kept == project).then(|| left.clone())
    });
    if let Some(left) = kept {
        return left;
    }
    let left = found_left_off(project);
    if let Some(look) = look {
        FOUND.set(Some((look, project.clone(), left.clone())));
    }
    left
}

/// [`of_located`], found.
fn found_left_off(project: &Project) -> Vec<LeftOff> {
    #[cfg(test)]
    FINDS.set(FINDS.get().saturating_add(1));
    let alone = unreached(project);
    if alone.is_empty() {
        return Vec::new();
    }
    let all = faults(project);
    if all.is_empty() {
        return Vec::new();
    }
    let reached = without(project, alone.iter().flatten());
    let known = faults(&reached);
    if all.is_subset(&known) {
        return Vec::new();
    }
    // Each beside the reached ones only: two that are wrong in the same way are both found.
    let stops = each_beside(project, &alone, &|items, beside| {
        let own = faults(beside).into_iter();
        own.filter(|fault| !known.contains(fault))
            .any(|fault| match fault.item {
                // Too many titles and the like are not one item's fault.
                StopItem::Disc => false,
                StopItem::Asset(_) => true,
                about => items.iter().any(|item| item.item == about),
            })
    });
    let found: Vec<LeftOff> = alone
        .iter()
        .zip(stops)
        .filter(|(_, stops)| *stops)
        .flat_map(|(items, _)| items.iter().cloned())
        .collect();
    let rest = without(project, &found);
    if rest.timelines.is_empty() && rest.slideshows.is_empty() {
        return Vec::new();
    }
    found
}

/// What `visit` makes of each of `alone` in turn and `project` without all the others ([`without`] them), in their
/// order. M6.1431: made by halves (each half without the other one, then each of its halves so), not each from the whole
/// project: a project of 1,000 timelines that nothing leads to removed 999 of them for each, seconds in all. Not when which
/// timeline becomes the main one ([`Project::main_title`]) as they go would depend on the order they go in
/// ([`in_any_order`]). M6.1441: shared out among a few threads ([`threads_for`]), each a run of them, which look at the
/// files as this one does (its [`disccraft_transcode::OneLook`] carried): after the files of 1,000 timelines were read,
/// most of the window's check (4 seconds) was this, on one thread.
fn each_beside<T: Send>(
    project: &Project,
    alone: &[Vec<LeftOff>],
    visit: &(impl Fn(&[LeftOff], &Project) -> T + Sync),
) -> Vec<T> {
    each_beside_on(project, alone, threads_for(alone.len()), visit)
}

/// [`each_beside`] on `threads` threads (this one among them).
fn each_beside_on<T: Send>(
    project: &Project,
    alone: &[Vec<LeftOff>],
    threads: usize,
    visit: &(impl Fn(&[LeftOff], &Project) -> T + Sync),
) -> Vec<T> {
    let menus = alone.iter().filter(|items| items.iter().any(is_menu));
    let halves = Halves {
        whole: project,
        alone,
        menus: menus.count(),
        in_any_order: in_any_order(project, alone),
    };
    let runs = runs(alone.len(), threads);
    let Some((&(from, to), others)) = runs.split_first() else {
        return Vec::new();
    };
    if others.is_empty() {
        return halves.run(from, to, visit);
    }
    let look = disccraft_transcode::OneLook::carried();
    let mut made = Vec::with_capacity(alone.len());
    let mut panicked = None;
    std::thread::scope(|scope| {
        let (halves, look) = (&halves, &look);
        let started: Vec<_> = others
            .iter()
            .map(|&(from, to)| {
                let thread = std::thread::Builder::new().name("left-off".to_owned());
                let started = thread.spawn_scoped(scope, move || {
                    let _look = look.as_ref().map(disccraft_transcode::CarriedLook::hold);
                    halves.run(from, to, visit)
                });
                (from, to, started)
            })
            .collect();
        made.extend(halves.run(from, to, visit));
        for (from, to, started) in started {
            match started.map(std::thread::ScopedJoinHandle::join) {
                Ok(Ok(run)) => made.extend(run),
                // (As on this thread: the check stops unexpectedly.)
                Ok(Err(payload)) => {
                    let _ = panicked.get_or_insert(payload);
                }
                // A thread that could not be started: its run here.
                Err(_) => made.extend(halves.run(from, to, visit)),
            }
        }
    });
    if let Some(payload) = panicked {
        std::panic::resume_unwind(payload);
    }
    made
}

/// M6.1441: the most threads [`each_beside`] takes, this one among them: those of a busy computer are its other programs'
/// and the window's too.
const MOST_THREADS: usize = 4;

/// M6.1441: the fewest items each of [`each_beside`]'s threads takes (fewer are not worth a thread).
const LEAST_A_THREAD: usize = 16;

/// How many threads find what is left off of `count` items nothing leads to: a quarter of the processor's, at most
/// [`MOST_THREADS`], none for fewer than [`LEAST_A_THREAD`] each; and this one only, when it does not wait for what is
/// read on threads of their own (the window's pass, `disccraft_transcode::NoWait`, `disccraft_photo::NoWait`): the others
/// would.
fn threads_for(count: usize) -> usize {
    if !disccraft_transcode::waits_for_answers() || !disccraft_photo::waits() {
        return 1;
    }
    let most = (disccraft_transcode::threads() / 4).clamp(1, MOST_THREADS);
    most.min(count / LEAST_A_THREAD).max(1)
}

/// `count` items in `threads` runs as even as can be, in order: from where, up to where.
fn runs(count: usize, threads: usize) -> Vec<(usize, usize)> {
    let threads = threads.clamp(1, count.max(1));
    (0..threads)
        .map(|run| (count * run / threads, count * (run + 1) / threads))
        .filter(|(from, to)| from < to)
        .collect()
}

/// What [`each_beside`] makes the projects of by halves.
struct Halves<'a> {
    /// The project as it is.
    whole: &'a Project,
    /// What nothing leads to: each a timeline, a slideshow, or a menu with its pages.
    alone: &'a [Vec<LeftOff>],
    /// How many of them are menus.
    menus: usize,
    /// Whether the project without some of them is the same whatever the order they go in ([`in_any_order`]).
    in_any_order: bool,
}

impl Halves<'_> {
    /// What `visit` makes of each of `alone` from `from` up to `to`, beside the project without all the others.
    fn run<T>(&self, from: usize, to: usize, visit: &impl Fn(&[LeftOff], &Project) -> T) -> Vec<T> {
        let mut made = Vec::with_capacity(to.saturating_sub(from));
        if !self.in_any_order {
            for (index, items) in self.alone.iter().enumerate().take(to).skip(from) {
                let others = self.alone.iter().enumerate();
                let others = others.filter(|(other, _)| *other != index);
                let beside = without(self.whole, others.flat_map(|(_, items)| items));
                made.push(visit(items, &beside));
            }
            return made;
        }
        let mut kept = self.whole.clone();
        let outside = self.items(0, from).chain(self.items(to, self.alone.len()));
        remove(&mut kept, outside);
        self.visit(kept, from, to, &mut |items, beside| {
            made.push(visit(items, beside))
        });
        made
    }

    /// Calls `visit` with each of `alone` from `from` up to `to`, `kept` being the project without the others.
    fn visit(
        &self,
        mut kept: Project,
        from: usize,
        to: usize,
        visit: &mut impl FnMut(&[LeftOff], &Project),
    ) {
        let count = to.saturating_sub(from);
        if count > 1 {
            let middle = from.saturating_add(count / 2);
            let mut low = kept.clone();
            remove(&mut low, self.items(middle, to));
            self.visit(low, from, middle, visit);
            remove(&mut kept, self.items(from, middle));
            self.visit(kept, middle, to, visit);
            return;
        }
        let Some(items) = self.alone.get(from).filter(|_| count == 1) else {
            return;
        };
        // (As [`without`] makes it: a menu that goes takes the files only menus used, once the others have gone too; and
        // the playlists that have nothing left to play go.)
        if self.menus > usize::from(items.iter().any(is_menu)) {
            kept.drop_unused_menu_files();
        }
        drop_silent_playlists(self.whole, &mut kept);
        visit(items, &kept);
    }

    /// The items of `alone` from `from` up to `to`.
    fn items(&self, from: usize, to: usize) -> impl Iterator<Item = &LeftOff> {
        self.alone.get(from..to).into_iter().flatten().flatten()
    }
}

/// Whether the project that `project` is without any of `alone` is the same whatever the order they go in: unless what
/// goes is the main timeline ([`Project::main_title`]) and the first play plays a title, which may then be the first
/// timeline (and so be kept as none) or not.
fn in_any_order(project: &Project, alone: &[Vec<LeftOff>]) -> bool {
    let plays_a_title = matches!(
        project.settings.first_play,
        Link::Timeline { .. } | Link::ChapterPlaylist { .. }
    );
    let main = match project.main_title() {
        Link::Timeline { id, .. } => Some(id),
        Link::ChapterPlaylist { id, .. } => project.chapter_playlist(id).map(|list| list.timeline),
        _ => None,
    };
    let goes = |id| {
        let mut items = alone.iter().flatten();
        items.any(|item| item.item == StopItem::Timeline(id))
    };
    !plays_a_title || main.is_none_or(|main| !goes(main))
}

fn is_menu(item: &LeftOff) -> bool {
    matches!(item.item, StopItem::Menu(_))
}

/// `project` as it is put on a disc: without what is left off it ([`left_off`], which is given too), with its button
/// transitions as hidden titles (Encore's button Transition) and the transcoded files located for the disc's kind in
/// their assets' place (Encore's Locate Transcoded File). M6.1375: its links that lead to nothing are what the disc has
/// there ([`Project::with_faults_as_built`]; M6.1656: a slideshow of sound alone is a timeline of all its sound files,
/// [`Project::with_faults_as_built_sounded`]).
///
/// # Errors
///
/// When the project has no room for the transitions.
pub fn of_the_disc(project: &Project) -> Result<(Project, Vec<LeftOff>), ProjectError> {
    let left = left_off(project);
    let rest = (!left.is_empty()).then(|| without(project, &left));
    let disc = rest
        .as_ref()
        .unwrap_or(project)
        .with_faults_as_built_sounded(&|asset| crate::sound_file_frames(project, asset))
        .with_transitions_expanded()?
        .with_located_transcodes()?;
    Ok((disc, left))
}

/// M6.1633: [`of_the_disc`] as the size and the rates of the disc are counted: with the hidden title a Blu-ray's build
/// adds for each video that plays in place of a parental chapter too ([`with_parental_titles`]). The estimate, the
/// project's check and Transcode Now counted none of them, though the build shares the disc's room with them: of a
/// 10-second title with a 6-second video in place of a chapter, the estimate said 33 MB of a disc that came out at 54
/// MB, and a disc whose build stopped at once as too long for it was let go.
///
/// # Errors
///
/// As [`of_the_disc`], and when the project has no room for the hidden titles.
pub fn counted_on_the_disc(project: &Project) -> Result<(Project, Vec<LeftOff>), ProjectError> {
    let (disc, left) = of_the_disc(project)?;
    Ok((with_parental_titles(disc)?, left))
}

/// M6.1633: `project` with a hidden title for each video that plays in place of a parental chapter of a Blu-ray's
/// timeline, as its build makes them (`Project::with_parental_clips`); `project` as it is without one (a DVD's are in their
/// titles, M6.868).
///
/// # Errors
///
/// When the project has no room for the hidden titles.
pub fn with_parental_titles(project: Project) -> Result<Project, ProjectError> {
    let parental =
        (project.timelines.values()).any(|timeline| !timeline.parental_chapters.is_empty());
    if project.settings.kind != DiscKind::BluRay || !parental {
        return Ok(project);
    }
    Ok(project.with_parental_clips()?.0)
}

/// `project` without the items of `left`, and without the playlists that have nothing left to play.
#[must_use]
pub fn without<'a>(project: &Project, left: impl IntoIterator<Item = &'a LeftOff>) -> Project {
    let mut rest = project.clone();
    remove(&mut rest, left);
    drop_silent_playlists(project, &mut rest);
    rest
}

/// Removes the items of `left` from `rest`.
fn remove<'a>(rest: &mut Project, left: impl IntoIterator<Item = &'a LeftOff>) {
    for left in left {
        #[cfg(test)]
        REMOVALS.set(REMOVALS.get().saturating_add(1));
        // (A later page of a menu goes with the first one.)
        let _ = match left.item {
            StopItem::Timeline(id) => rest.remove_timeline(id),
            StopItem::Slideshow(id) => rest.remove_slideshow(id),
            StopItem::Menu(id) => rest.remove_menu(id),
            StopItem::Disc | StopItem::Asset(_) => Ok(()),
        };
    }
}

/// Removes from `rest` (`whole` without some of its items) the playlists that `whole` plays something in and `rest` does
/// not.
fn drop_silent_playlists(whole: &Project, rest: &mut Project) {
    let playing = |project: &Project| -> BTreeSet<u64> {
        let lists = project.playlists.iter();
        lists
            .filter(|(_, list)| !list.items.is_empty())
            .map(|(id, _)| *id)
            .collect()
    };
    let still = playing(rest);
    for id in playing(whole).difference(&still) {
        let _ = rest.remove_playlist(*id);
    }
}

/// The items nothing leads to: each timeline, each slideshow, and each menu with its pages.
fn unreached(project: &Project) -> Vec<Vec<LeftOff>> {
    let reached = project.reached_at_most();
    let mut alone = Vec::new();
    for timeline in project.timelines.values() {
        if !reached.timelines.contains(&timeline.id) {
            alone.push(vec![LeftOff {
                item: StopItem::Timeline(timeline.id),
                name: timeline.name.clone(),
            }]);
        }
    }
    for show in project.slideshows.values() {
        if !reached.lists.contains(&show.id) {
            alone.push(vec![LeftOff {
                item: StopItem::Slideshow(show.id),
                name: show.name.clone(),
            }]);
        }
    }
    for menu in project.menus.values() {
        if project.is_menu_page(menu.id) {
            continue;
        }
        let pages = project.menu_pages(menu.id);
        if pages.iter().any(|page| reached.menus.contains(page)) {
            continue;
        }
        let pages = pages.iter().filter_map(|page| project.menu(*page));
        alone.push(
            pages
                .map(|page| LeftOff {
                    item: StopItem::Menu(page.id),
                    name: page.name.clone(),
                })
                .collect(),
        );
    }
    alone
}

/// A fault that stops a build for certain.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Fault {
    /// Its code in Project Check.
    pub code: String,
    /// The item it is about.
    pub item: StopItem,
    /// What Project Check says of it: "asset 5 is offline".
    pub message: String,
}

/// What stops a build of `project` for certain, as it is known before the conversions (M6.1143): what is left off the disc
/// stops nothing.
#[must_use]
pub fn certain_stops(project: &Project) -> Vec<Fault> {
    let Ok(located) = project.with_located_transcodes() else {
        return Vec::new();
    };
    let disc = without(&located, &of_located(&located));
    faults(&disc).into_iter().collect()
}

/// What stops a build of `project`, all of it being on the disc.
fn faults(project: &Project) -> BTreeSet<Fault> {
    // M6.1431: what its build stops find out of its files is not found out again for the videos that do not decode.
    let _same = crate::ProjectLook::new(project);
    let stops = build_stops(project).into_iter().map(|stop| Fault {
        code: stop.code.to_owned(),
        item: stop.item,
        message: stop.message(),
    });
    let mut found: BTreeSet<Fault> = stops.collect();
    // (Of a file that is gone, that says it all.)
    let known: BTreeSet<StopItem> = found.iter().map(|fault| fault.item).collect();
    let undecodable = crate::undecodable_videos(project).into_iter();
    let undecodable = undecodable.filter(|(asset, _)| !known.contains(&StopItem::Asset(*asset)));
    found.extend(undecodable.map(|(asset, name)| Fault {
        code: "undecodableVideo".to_owned(),
        item: StopItem::Asset(asset),
        message: undecodable_message(asset, &name),
    }));
    // (Of the check's other errors, those a disc cannot be made with are among the stops: `refused`.)
    let errors = project
        .check()
        .into_iter()
        .filter(|problem| problem.severity == Severity::Error && problem.code == "missingAsset");
    found.extend(errors.map(|problem| Fault {
        item: subject(project, &problem.message).0,
        code: problem.code,
        message: problem.message,
    }));
    found
}

/// What Project Check says of the video `asset` named `name` whose picture does not decode.
#[must_use]
pub fn undecodable_message(asset: AssetId, name: &str) -> String {
    format!(
        "asset {} \"{name}\": the picture cannot be decoded, so the video cannot be converted for this disc",
        asset.0
    )
}

/// The item a message of the project's check is about, and what it says of it: "menu 5 has overlapping buttons". The disc
/// and the whole message when it starts with no item of the project.
pub(super) fn subject<'a>(project: &Project, message: &'a str) -> (StopItem, &'a str) {
    let found = || {
        let (kind, rest) = message.split_once(' ')?;
        let (id, rest) = rest.split_once(' ')?;
        let id: u64 = id.parse().ok()?;
        let item = match kind {
            "timeline" => StopItem::Timeline(*project.timelines.keys().find(|of| of.0 == id)?),
            "menu" => StopItem::Menu(*project.menus.keys().find(|of| of.0 == id)?),
            "slideshow" => StopItem::Slideshow(project.slideshow(id)?.id),
            _ => return None,
        };
        Some((item, rest))
    };
    found().unwrap_or((StopItem::Disc, message))
}

#[cfg(test)]
mod tests {
    use super::{
        FINDS, REMOVALS, certain_stops, each_beside_on, in_any_order, left_off, runs, unreached,
        without,
    };
    use disccraft_project::{
        DiscKind, LayerBreakPoint, Link, MenuBackground, MenuId, PlaylistItem, PopupBackground,
        Project, Rect, Tick, TimelineId,
    };
    use std::error::Error;
    use std::path::Path;

    /// One second.
    const SECOND: i64 = 254_016_000_000;

    /// A disc of a film (a slideshow, so that nothing is looked for in files) and a menu that plays it.
    fn disc(kind: DiscKind, picture: &Path) -> Result<(Project, MenuId), Box<dyn Error>> {
        let mut project = Project::default();
        project.settings.kind = kind;
        let slide = project.add_asset(picture)?;
        let show = project.add_slideshow(Some("Film".to_owned()))?;
        project.add_slide(show, slide, Tick(SECOND))?;
        let main = project.add_menu(Some("Main".to_owned()))?;
        let _ = project.add_button(main, "Play".to_owned(), None, Link::Slideshow { id: show })?;
        project.settings.first_play = Link::Menu {
            id: main,
            button: None,
        };
        project.settings.title_remote = project.settings.first_play.clone();
        Ok((project, main))
    }

    fn names(project: &Project) -> Vec<String> {
        left_off(project)
            .iter()
            .map(super::LeftOff::named)
            .collect()
    }

    /// M6.1143: what nothing leads to and would stop the build is left off; what builds stays, and what something leads to
    /// stops the build as before.
    #[test]
    fn only_what_nothing_leads_to_and_would_stop_the_build_is_left_off()
    -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("left-off")?;
        let picture = dir.join("slide.png");
        {
            let mut encoder = png::Encoder::new(std::fs::File::create(&picture)?, 16, 16);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            encoder
                .write_header()?
                .write_image_data(&[90; 16 * 16 * 3])?;
        }
        for kind in [DiscKind::Dvd, DiscKind::BluRay] {
            let (mut project, main) = disc(kind, &picture)?;
            assert_eq!(names(&project), Vec::<String>::new());

            // An orphan that builds: a menu whose button goes to the main menu.
            let fine = project.add_menu(Some("Old".to_owned()))?;
            let back = Link::Menu {
                id: main,
                button: None,
            };
            let _ = project.add_button(fine, "Back".to_owned(), None, back.clone())?;
            assert_eq!(names(&project), Vec::<String>::new());

            // Those that stop it: a menu (with its page), a timeline and a slideshow whose files are gone. A playlist of one
            // of them has nothing left. (M6.1358: a timeline with nothing on it builds, and M6.1375 a menu without buttons.)
            let mut lost_picture = |name: &str| project.add_asset(&dir.join(name));
            let (grey, white) = (lost_picture("grey.png")?, lost_picture("white.png")?);
            let bare = project.add_menu(Some("Bare".to_owned()))?;
            let _ = project.add_menu(Some("Blank".to_owned()))?;
            project.menu_mut(bare).ok_or("no menu")?.background = MenuBackground::image(grey);
            let page = project.add_menu_page(bare)?;
            project.menu_mut(page).ok_or("no page")?.name = "Bare 2".to_owned();
            let _ = project.add_empty_timeline(Some("Empty".to_owned()))?;
            let gone = project.add_asset(&dir.join("gone.m2v"))?;
            let lost = project.add_timeline(gone, Some("Lost".to_owned()))?;
            let blank = project.add_slideshow(Some("Blank".to_owned()))?;
            project.add_slide(blank, white, Tick(SECOND))?;
            let list = project.add_playlist(None)?;
            project.add_playlist_entry(list, PlaylistItem::Timeline(lost), None)?;
            // One wrong in the same way as another.
            let twice = project.add_timeline(gone, Some("Lost too".to_owned()))?;
            let expected = [
                "timeline \"Lost\"",
                "timeline \"Lost too\"",
                "slideshow \"Blank\"",
                "menu \"Bare\"",
                "menu \"Bare 2\"",
            ];
            assert_eq!(names(&project), expected, "{kind:?}");
            let rest = without(&project, &left_off(&project));
            assert_eq!(
                rest.menus.len(),
                3,
                "the first two and the one without buttons"
            );
            assert_eq!(rest.timelines.len(), 1, "the empty one");
            assert!(rest.playlists.is_empty());
            assert_eq!(rest.slideshows.len(), 1);
            assert_eq!(super::super::refusal(&rest), None);

            // (M6.1375: buttons over each other stop neither.)
            let over = project.add_menu(Some("Over".to_owned()))?;
            let rect = Rect {
                x: 100,
                y: 100,
                w: 200,
                h: 80,
            };
            for label in ["One", "Two"] {
                let _ = project.add_button(over, label.to_owned(), Some(rect), back.clone())?;
            }
            assert_eq!(names(&project), expected);

            // Something leads to it: the first menu's button, and an override.
            for link in [
                Link::Menu {
                    id: bare,
                    button: None,
                },
                Link::Timeline {
                    id: lost,
                    chapter: 0,
                },
            ] {
                let mut project = project.clone();
                let _ = project.add_button(main, "More".to_owned(), None, link)?;
                let left = names(&project);
                let menu = left.iter().any(|name| name.starts_with("menu \"Bare"));
                let timeline = left.contains(&"timeline \"Lost\"".to_owned());
                assert!(menu != timeline, "{left:?}");
                assert!(super::super::refusal(&without(&project, &left_off(&project))).is_some());
            }
            let ids: Vec<TimelineId> = project.timelines.keys().copied().collect();
            assert_eq!(ids[1..], [lost, twice]);
            assert!(
                project.slideshow(blank).is_some(),
                "the project itself is as it was"
            );
        }
        Ok(())
    }

    /// M6.1431: what each item nothing leads to is checked in (the project without all the others) is what [`without`]
    /// makes of them, also when it is made by halves: of timelines, slideshows and menus with pages, the playlists and
    /// chapter playlists that play them, links from one to another, files only menus use (one of them a slideshow's too),
    /// a pop-up menu's background, the layer break, and a main timeline that goes or stays, with or without a first play
    /// that plays a title.
    #[test]
    fn each_is_checked_without_the_others() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("left-off-beside")?;
        let mut project = Project::default();
        let still = project.add_asset(&dir.join("still.png"))?;
        let video = project.add_asset(&dir.join("clip.m2v"))?;
        let mut menu_file = |name: &str| -> Result<_, Box<dyn Error>> {
            let asset = project.add_asset(&dir.join(name))?;
            project.assets.get_mut(&asset).ok_or("no asset")?.menu_file = true;
            Ok(asset)
        };
        let (document, shared) = (menu_file("extras.psd")?, menu_file("shared.psd")?);
        let played = project.add_timeline(video, Some("Played".to_owned()))?;
        let main = project.add_menu(Some("Main".to_owned()))?;
        let play = Link::Timeline {
            id: played,
            chapter: 0,
        };
        let _ = project.add_button(main, "Play".to_owned(), None, play.clone())?;
        project.settings.first_play = Link::Menu {
            id: main,
            button: None,
        };
        let mut alone = Vec::new();
        for n in 0..5 {
            alone.push(project.add_timeline(video, Some(format!("Alone {n}")))?);
        }
        let _ = project.add_chapter_playlist(alone[1], None)?;
        let list = project.add_playlist(None)?;
        for timeline in [alone[2], alone[3]] {
            project.add_playlist_entry(list, PlaylistItem::Timeline(timeline), None)?;
        }
        let both = project.add_playlist(None)?;
        for timeline in [played, alone[4]] {
            project.add_playlist_entry(both, PlaylistItem::Timeline(timeline), None)?;
        }
        project
            .timeline_mut(alone[0])
            .ok_or("no timeline")?
            .end_action = Link::Timeline {
            id: alone[1],
            chapter: 0,
        };
        let show = project.add_slideshow(Some("Show".to_owned()))?;
        project.add_slide(show, still, Tick(SECOND))?;
        let uses = project.add_slideshow(Some("Uses".to_owned()))?;
        project.add_slide(uses, shared, Tick(SECOND))?;
        let extras = project.add_menu(Some("Extras".to_owned()))?;
        project.menu_mut(extras).ok_or("no menu")?.background = MenuBackground::image(document);
        let _ = project.add_menu_page(extras)?;
        let lost = Link::Timeline {
            id: alone[0],
            chapter: 0,
        };
        let _ = project.add_button(extras, "Lost".to_owned(), None, lost)?;
        let other = project.add_menu(Some("Other".to_owned()))?;
        let menu = project.menu_mut(other).ok_or("no menu")?;
        menu.background = MenuBackground::image(shared);
        menu.popup_background = Some(PopupBackground {
            timeline: alone[2],
            time: Tick(0),
        });
        let _ = project.add_button(other, "Show".to_owned(), None, Link::Slideshow { id: show })?;
        project.settings.layer_break = Some(LayerBreakPoint {
            timeline: alone[3],
            time: Tick(0),
        });

        // The first timeline is the main one; one nothing leads to is; and (by halves no more) with a first play that
        // plays a title; and the first play's title is the first timeline.
        let mut going = project.clone();
        going.set_main_timeline(&Link::Timeline {
            id: alone[2],
            chapter: 0,
        })?;
        let mut titled = going.clone();
        titled.settings.first_play = play.clone();
        let mut first = project.clone();
        first.settings.first_play = play;
        for (project, halves) in [
            (&project, true),
            (&going, true),
            (&titled, false),
            (&first, true),
        ] {
            let alone = unreached(project);
            assert_eq!(alone.len(), 9, "{alone:?}");
            assert_eq!(in_any_order(project, &alone), halves);
            // (M6.1441: on one thread and shared out among a few.)
            for threads in 1..=4 {
                let each = each_beside_on(project, &alone, threads, &|items, beside| {
                    (items.to_vec(), beside.clone())
                });
                assert_eq!(each.len(), alone.len());
                for (index, (items, beside)) in each.iter().enumerate() {
                    assert_eq!(items, &alone[index]);
                    let others = alone
                        .iter()
                        .enumerate()
                        .filter(|(other, _)| *other != index);
                    let expected = without(project, others.flat_map(|(_, items)| items));
                    assert!(*beside == expected, "{items:?} on {threads}");
                }
            }
        }
        Ok(())
    }

    /// M6.1431: while a look at the files is held, what is left off a project is found once (the estimate and the check
    /// that the window makes together each found it: 10 to 30 seconds for 1,000 timelines nothing leads to), and again of
    /// another project, in another look, or without one.
    #[test]
    fn what_is_left_off_is_found_once_in_a_look() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("left-off-once")?;
        let mut project = Project::default();
        let _ = project.add_empty_timeline(Some("Played".to_owned()))?;
        let gone = project.add_asset(&dir.join("gone.m2v"))?;
        let _ = project.add_timeline(gone, Some("Lost".to_owned()))?;
        let _ = project.add_empty_timeline(Some("Empty".to_owned()))?;
        let finds = || FINDS.get();
        let found = finds();
        let left = {
            let _look = disccraft_transcode::OneLook::new();
            let left = left_off(&project);
            assert_eq!(left_off(&project), left);
            let _ = certain_stops(&project);
            assert_eq!(finds() - found, 1, "once in a look");
            let mut other = project.clone();
            other.settings.name = "Other".to_owned();
            assert_eq!(left_off(&other), left);
            assert_eq!(finds() - found, 2, "again of another project");
            left
        };
        assert_eq!(names(&project), ["timeline \"Lost\""]);
        assert_eq!(left_off(&project), left);
        assert_eq!(finds() - found, 4, "again without a look");
        let _look = disccraft_transcode::OneLook::new();
        let _ = left_off(&project);
        assert_eq!(finds() - found, 5, "again in another look");
        Ok(())
    }

    /// M6.1431: the projects each item nothing leads to is checked in (without all the others) are made by halves: 64
    /// timelines took 64 times 63 removals, 1,000 almost a million.
    #[test]
    fn each_is_checked_without_the_others_made_by_halves() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let played = project.add_empty_timeline(Some("Played".to_owned()))?;
        let main = project.add_menu(Some("Main".to_owned()))?;
        let play = Link::Timeline {
            id: played,
            chapter: 0,
        };
        let _ = project.add_button(main, "Play".to_owned(), None, play)?;
        project.settings.first_play = Link::Menu {
            id: main,
            button: None,
        };
        for n in 0..64 {
            let _ = project.add_empty_timeline(Some(format!("Alone {n}")))?;
        }
        let alone = unreached(&project);
        assert_eq!(alone.len(), 64);
        let removals = REMOVALS.get();
        let each = each_beside_on(&project, &alone, 1, &|_, beside| beside.timelines.len());
        assert_eq!(each, [2; 64]);
        assert_eq!(
            REMOVALS.get() - removals,
            64 * 6,
            "each half without the other"
        );
        Ok(())
    }

    /// M6.1441: what each item nothing leads to is checked in is the same, in the same order, shared out among threads,
    /// which look at the files as the thread that shares them out; a panic on one of them is that thread's, as when they
    /// were checked on it (the check stops unexpectedly).
    #[test]
    fn each_is_checked_on_a_few_threads() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let _ = project.add_empty_timeline(Some("Played".to_owned()))?;
        for n in 0..64 {
            let _ = project.add_empty_timeline(Some(format!("Alone {n}")))?;
        }
        let alone = unreached(&project);
        assert_eq!(alone.len(), 64);
        let _look = disccraft_transcode::OneLook::new();
        let here = std::thread::current().id();
        let each = each_beside_on(&project, &alone, 4, &|items, beside| {
            let names = beside
                .timelines
                .values()
                .map(|timeline| timeline.name.clone());
            let on = std::thread::current();
            let on = (on.id() == here, on.name().map(str::to_owned));
            (
                items.to_vec(),
                names.collect::<Vec<_>>(),
                disccraft_transcode::OneLook::current(),
                on,
            )
        });
        let alone_by_one = each_beside_on(&project, &alone, 1, &|items, beside| {
            let names = beside
                .timelines
                .values()
                .map(|timeline| timeline.name.clone());
            (items.to_vec(), names.collect::<Vec<_>>())
        });
        assert_eq!(each.len(), 64);
        for (index, (items, names, look, _)) in each.iter().enumerate() {
            assert_eq!(items, &alone[index]);
            assert_eq!(
                (items, names),
                (&alone_by_one[index].0, &alone_by_one[index].1)
            );
            assert_eq!(
                *look,
                disccraft_transcode::OneLook::current(),
                "the same look"
            );
        }
        let threads: Vec<_> = each.iter().map(|(.., on)| on.clone()).collect();
        assert!(
            threads[..16].iter().all(|(here, _)| *here),
            "the first run here"
        );
        let elsewhere = threads[16..].iter();
        assert!(
            elsewhere
                .clone()
                .all(|(here, name)| !here && name.as_deref() == Some("left-off"))
        );
        assert_eq!(runs(64, 4), [(0, 16), (16, 32), (32, 48), (48, 64)]);
        assert_eq!(runs(5, 4), [(0, 1), (1, 2), (2, 3), (3, 5)]);
        assert_eq!(runs(0, 4), []);

        let caught = std::panic::catch_unwind(|| {
            each_beside_on(&project, &alone, 4, &|items, _| {
                if items == alone[40].as_slice() {
                    std::panic::panic_any("the 41st does not check");
                }
            })
        });
        let payload = caught.err().ok_or("no panic")?;
        assert_eq!(
            payload.downcast_ref::<&str>(),
            Some(&"the 41st does not check")
        );
        Ok(())
    }

    /// With nothing else to play, nothing is left off: the build says what is wrong.
    #[test]
    fn the_only_title_is_not_left_off() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let menu = project.add_menu(None)?;
        let _ = project.add_button(menu, "Play".to_owned(), None, Link::NotSet)?;
        let _ = project.add_slideshow(None)?;
        assert_eq!(left_off(&project), []);
        Ok(())
    }
}
