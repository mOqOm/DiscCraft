//! The navigation model of the disc a project builds, without building it (Encore's Project Preview): the same
//! first play, menu and hidden PGC commands, button routes and titles the DVD build writes, made from the compiled
//! navigation and the menus' button routes. No video is transcoded or muxed, so the preview opens at once; the
//! model equals the one [`disccraft_vm::load_video_ts`] reads back from the built `VIDEO_TS` (checked in the
//! tests; only the plays of a moving menu that is short are counted otherwise there), so the preview behaves as the disc
//! will.
//!
//! A Blu-ray project previews through the same model: its menus, buttons, links, end actions and titles behave
//! the same on both discs (the Blu-ray build writes them as HDMV movie objects and interactive graphics instead of
//! DVD program chains). What only a Blu-ray does, a pop-up menu over the playing title, the preview adds on top.

use disccraft_project::{DiscKind, Project, ProjectError};
use disccraft_vm::{
    ButtonModel, DiscModel, MenuPgcModel, ParentalModel, TitleModel, TitleSetModel,
};

use disccraft_nav::{DiscMenus, HiddenKind, VmgmMenu, compile};

use crate::{DvdError, LeftOff, StopItem, slideshow_ids};

/// `project` as the Project Preview plays it, and what a build leaves off the disc ([`crate::left_off`]): its menus and its
/// titles have the numbers they have on the disc, where nothing of that is, and a button's transition is a hidden title.
/// The item `from` the preview is to start at is in it even when it is left off the disc (M6.1168).
///
/// # Errors
///
/// When the project has no room for the transitions.
pub fn preview_project(
    project: &Project,
    from: Option<StopItem>,
) -> Result<(Project, Vec<LeftOff>), ProjectError> {
    let left = crate::left_off(project);
    let asked = |item: StopItem| match (item, from) {
        // (A menu is there with its pages.)
        (StopItem::Menu(menu), Some(StopItem::Menu(from))) => {
            project.menu_root(menu) == project.menu_root(from)
        }
        (item, from) => from == Some(item),
    };
    let gone: Vec<&LeftOff> = left.iter().filter(|left| !asked(left.item)).collect();
    let rest = (!gone.is_empty()).then(|| crate::without(project, gone));
    let disc = rest
        .as_ref()
        .unwrap_or(project)
        // (M6.1656: a slideshow of sound alone plays all its sound files, as the build's title does.)
        .with_faults_as_built_sounded(&|asset| crate::sound_file_frames(project, asset))
        // M6.1746: a Blu-ray's links to a list with nothing in it go where its disc goes.
        .without_empty_lists()
        .with_transitions_expanded()?;
    Ok((disc, left))
}

/// The disc model of `project` as the DVD build would write it.
///
/// # Errors
///
/// The errors of a build before any media is read: an asset that is not in the project, a disc without a title or with
/// more than it can hold, navigation that does not compile. A Blu-ray project gives the model of the same disc as a DVD.
pub fn preview_model(project: &Project) -> Result<DiscModel, DvdError> {
    model(project, false)
}

/// M6.1301: the disc model of `project` as the DVD build writes it, which [`disccraft_vm::load_video_ts`] reads back:
/// the menus of the other aspect ratio than the first menu's in a title set's menus, which [`preview_model`] has in
/// the VMGM (the preview plays the same, menus named by their VMGM PGCs). Their VMGM PGCs go there, and every title
/// set has its root menu in its menus (the loader takes them all when one set has menus of its own).
///
/// # Errors
///
/// As [`preview_model`].
pub fn disc_model(project: &Project) -> Result<DiscModel, DvdError> {
    model(project, true)
}

/// [`preview_model`], or (`on_disc`) [`disc_model`].
fn model(project: &Project, on_disc: bool) -> Result<DiscModel, DvdError> {
    // (M6.1375: what the project's check has against it does not stop the preview, nor do links that lead to nothing.)
    let project = &*project.with_faults_as_built();
    let (title_count, _) = crate::validate_contents(project)?;
    let nav = compile(project)?;
    let invalid = |message: &str| DvdError::Invalid(message.to_string());
    if project.menus.len() != nav.menus.len() {
        return Err(invalid("menu count mismatch"));
    }
    let placed = if on_disc {
        crate::aside_menus::disc_menus(project, &nav)?
    } else {
        DiscMenus::in_the_vmgm(&nav)
    };

    // VMGM: the menus in `MenuId` order (M6.1301: or the PGCs that go to them in a title set's menus), then the hidden
    // PGCs (the order `build_menus` writes them in).
    let mut vmgm = Vec::with_capacity(placed.vmgm.len().saturating_add(placed.hidden.len()));
    let mut title_menu = None;
    for (menu, placed_menu) in project.menus.values().zip(&placed.vmgm) {
        match placed_menu {
            VmgmMenu::Own(nav_menu) => {
                vmgm.push(menu_model(project, menu, nav_menu)?);
                if nav_menu.title_menu {
                    title_menu = title_menu.or(Some(nav_menu.pgcn));
                }
            }
            VmgmMenu::Door {
                pgcn,
                pre,
                title_menu: door_is_title,
                ..
            } => {
                vmgm.push(command_model(pre));
                if *door_is_title {
                    title_menu = title_menu.or(Some(*pgcn));
                }
            }
        }
    }
    for hidden in &placed.hidden {
        vmgm.push(command_model(&hidden.pre));
    }
    let title_menu = title_menu.or_else(|| {
        placed
            .hidden
            .iter()
            .find(|hidden| hidden.kind == HiddenKind::TitleButton)
            .map(|hidden| hidden.pgcn)
    });
    // M6.1301: the title set's root menu and its menus.
    let set_menus = match &placed.title_set {
        Some(set) => {
            let mut menus = vec![command_model(&set.root)];
            for nav_menu in &set.menus {
                let menu = project
                    .menus
                    .get(&nav_menu.menu)
                    .ok_or_else(|| invalid("menu does not exist"))?;
                menus.push(menu_model(project, menu, nav_menu)?);
            }
            Some((set.vts, set.root.clone(), menus))
        }
        None => None,
    };

    // Titles by number: each timeline, its chapter playlists (in its title set, sharing its root menu) and each
    // slideshow.
    // Timelines, slideshows and chapter playlists.
    let mut titles: Vec<Option<TitleModel>> = vec![None; title_count];
    // M13.19: each title with parental chapters (a DVD's) and the parental IDs of its versions, as the build writes
    // its parental block (M13.17).
    let mut parental_titles: Vec<(u8, Vec<u16>)> = Vec::new();
    // The title sets, in the order the build writes them.
    let mut title_sets = Vec::new();
    let mut put = |title: u8, model: TitleModel| -> Result<(), DvdError> {
        let slot = usize::from(title)
            .checked_sub(1)
            .and_then(|index| titles.get_mut(index))
            .ok_or_else(|| invalid("title number out of range"))?;
        *slot = Some(model);
        Ok(())
    };
    for timeline in project.timelines.values() {
        let title_nav = nav
            .titles
            .iter()
            .find(|title| title.timeline == timeline.id)
            .ok_or_else(|| invalid("missing compiled title"))?;
        let chapters = u16::try_from(timeline.chapters.len())
            .map_err(|_| DvdError::Unsupported("too many chapters".to_string()))?;
        let variants = timeline.parental_variants();
        if project.settings.kind == DiscKind::Dvd && !variants.is_empty() {
            parental_titles.push((
                title_nav.title,
                variants
                    .iter()
                    .map(disccraft_project::ParentalVariant::parental_id)
                    .collect(),
            ));
        }
        put(
            title_nav.title,
            TitleModel {
                chapter_cells: Vec::new(),
                pre: title_nav.pre.clone(),
                post: title_nav.post.clone(),
                chapters,
                menu_remote: title_nav.menu_remote.clone(),
                prohibited_ops: title_nav.prohibited_ops,
                // M6.1310: the chapters' end actions, as the title's PGC has them.
                cell_commands: title_nav
                    .chapter_ends
                    .iter()
                    .map(|end| disccraft_vm::CellCommand {
                        chapter: end.chapter,
                        command: end.command,
                    })
                    .collect(),
            },
        )?;
        let mut set = vec![title_nav.title];
        for extra in nav
            .chapter_playlists
            .iter()
            .filter(|extra| extra.timeline == timeline.id)
        {
            set.push(extra.title);
            put(
                extra.title,
                TitleModel {
                    chapter_cells: Vec::new(),
                    pre: extra.pre.clone(),
                    post: extra.post.clone(),
                    chapters: u16::try_from(extra.programs.len())
                        .map_err(|_| DvdError::Unsupported("too many programs".to_string()))?,
                    menu_remote: title_nav.menu_remote.clone(),
                    prohibited_ops: extra.prohibited_ops,
                    cell_commands: Vec::new(),
                },
            )?;
        }
        title_sets.push(title_set(set));
    }
    for id in slideshow_ids(project) {
        let slideshow = project
            .slideshows
            .get(&id)
            .ok_or_else(|| invalid("slideshow does not exist"))?;
        let entry = nav
            .slideshows
            .iter()
            .find(|entry| entry.slideshow == id)
            .ok_or_else(|| invalid("missing compiled slideshow"))?;
        if slideshow.slides.is_empty() {
            return Err(invalid("slideshow has no slides"));
        }
        title_sets.push(title_set(vec![entry.title]));
        put(
            entry.title,
            TitleModel {
                chapter_cells: Vec::new(),
                pre: entry.pre.clone(),
                post: entry.post.clone(),
                // M6.1048: the slides that are more are in the last chapter.
                chapters: u16::try_from(slideshow.slides.len().min(project.most_chapters()))
                    .map_err(|_| DvdError::Unsupported("too many slides".to_string()))?,
                menu_remote: entry.menu_remote.clone(),
                prohibited_ops: entry.prohibited_ops,
                cell_commands: Vec::new(),
            },
        )?;
    }
    let mut titles = titles
        .into_iter()
        .collect::<Option<Vec<_>>>()
        .ok_or_else(|| invalid("title numbers are not contiguous"))?;
    if let Some((host, root, menus)) = set_menus {
        with_title_set_menus(&mut titles, &mut title_sets, (host, &root, menus));
    }

    let parental = (!parental_titles.is_empty()).then(|| {
        // Every title in title set 1 here: the build gives every set the same masks (`parental_table`).
        let table = crate::parental::parental_table(1);
        let mut by_title = vec![(1u8, Vec::new()); titles.len()];
        for (title, ids) in parental_titles {
            if let Some(slot) = usize::from(title)
                .checked_sub(1)
                .and_then(|index| by_title.get_mut(index))
            {
                slot.1 = ids;
            }
        }
        ParentalModel {
            countries: table.countries,
            levels: table.levels,
            titles: by_title,
        }
    });
    Ok(DiscModel {
        parental,
        title_menu,
        first_play: nav.first_play.clone(),
        vmgm,
        titles,
        title_sets,
    })
}

/// A title set of `titles`: DiscCraft's have only a command-only root menu (each title's menu remote).
fn title_set(titles: Vec<u8>) -> TitleSetModel {
    TitleSetModel {
        titles,
        ..TitleSetModel::default()
    }
}

/// M6.1301: the title sets of a disc whose set `host` has menus of its own: there the root menu (`root`, which the
/// MENU key runs during its titles) and `menus`, in every other set the root menu its titles' menu remote is, as the
/// loader reads them.
fn with_title_set_menus(
    titles: &mut [TitleModel],
    sets: &mut [TitleSetModel],
    (host, root, menus): (u8, &[disccraft_vm::Cmd], Vec<MenuPgcModel>),
) {
    let mut menus = Some(menus);
    for (index, set) in sets.iter_mut().enumerate() {
        let title = |number: &u8| {
            usize::from(*number)
                .checked_sub(1)
                .and_then(|index| titles.get(index))
        };
        let own = if usize::from(host) == index.saturating_add(1) {
            menus.take()
        } else {
            set.titles
                .first()
                .and_then(title)
                .filter(|first| !first.menu_remote.is_empty())
                .map(|first| vec![command_model(&first.menu_remote)])
        };
        if let Some(own) = own {
            set.menus = own;
            set.entries = vec![(disccraft_ifo::ROOT_MENU, 1)];
        }
        if usize::from(host) == index.saturating_add(1) {
            for number in &set.titles {
                if let Some(title) = usize::from(*number)
                    .checked_sub(1)
                    .and_then(|index| titles.get_mut(index))
                {
                    title.menu_remote = root.to_vec();
                }
            }
        }
    }
}

/// The model of `menu` as `build_menus` writes it with `nav_menu`'s commands: its buttons, their routes and commands.
fn menu_model(
    project: &Project,
    menu: &disccraft_project::Menu,
    nav_menu: &disccraft_nav::MenuNav,
) -> Result<MenuPgcModel, DvdError> {
    let routes = disccraft_menu::button_routes(menu, &project.settings.routing);
    let count = nav_menu.buttons.len();
    if count != project.buttons_on_disc(menu).len() || routes.len() < count {
        return Err(DvdError::Invalid(
            "button command count mismatch".to_string(),
        ));
    }
    let buttons = nav_menu
        .buttons
        .iter()
        .zip(routes)
        .enumerate()
        .map(|(index, (command, (up, down, left, right)))| {
            // A route to nowhere stays on the button (as `hli_button` writes it).
            let own = u8::try_from(index.saturating_add(1)).unwrap_or(1);
            let stay = |target: u8| crate::menus::staying(target, own, count);
            ButtonModel {
                command: *command,
                up: stay(up),
                down: stay(down),
                left: stay(left),
                right: stay(right),
                auto_action: menu
                    .buttons
                    .get(index)
                    .is_some_and(|button| button.auto_activate),
            }
        })
        .collect();
    let (pre, post) = menu_commands(menu, nav_menu);
    Ok(MenuPgcModel {
        pre,
        post,
        has_cells: true,
        buttons,
        default_button: 0,
        prohibited_ops: nav_menu.prohibited_ops | crate::UOP_TIME_PLAY,
        cell_commands: Vec::new(),
    })
}

/// The model of a menu domain's PGC without cells that runs `pre` (a hidden PGC; M6.1301: a VMGM PGC that goes to a
/// title set's menus, a title set's root menu).
fn command_model(pre: &[disccraft_vm::Cmd]) -> MenuPgcModel {
    MenuPgcModel {
        pre: pre.to_vec(),
        post: Vec::new(),
        has_cells: false,
        buttons: Vec::new(),
        default_button: 0,
        prohibited_ops: crate::UOP_TIME_PLAY,
        cell_commands: Vec::new(),
    }
}

/// A menu PGC's pre and post commands, as `build_menus` writes them: a still menu's own; a moving menu (video
/// background, menu audio or motion buttons) also loops: back to itself (to program 2 from a loop point) forever,
/// once (then its end action, or holding the last picture), or so many times (a counter, then the end action).
///
/// M6.1179: the plays are counted one by one, as the preview shows them. A disc has those of a short loop several times in
/// a row, and counts the rows.
fn menu_commands(
    menu: &disccraft_project::Menu,
    nav_menu: &disccraft_nav::MenuNav,
) -> (Vec<disccraft_vm::Cmd>, Vec<disccraft_vm::Cmd>) {
    if !menu.is_motion() {
        return (nav_menu.pre.clone(), nav_menu.post.clone());
    }
    let loop_program = if menu.effective_loop_point().is_some() {
        2
    } else {
        1
    };
    let mut pre = nav_menu.pre.clone();
    let post = match (menu.effective_plays(), nav_menu.post.is_empty()) {
        (disccraft_project::MenuLoops::Once, true) => Vec::new(),
        (disccraft_project::MenuLoops::Once, false) => nav_menu.post.clone(),
        (disccraft_project::MenuLoops::Times(times), false) => {
            let (loop_pre, loop_post) =
                disccraft_nav::counted_loop_to_program(times, loop_program, &nav_menu.post);
            pre.extend(loop_pre);
            loop_post
        }
        _ => vec![disccraft_nav::link_pgn(loop_program, 0)],
    };
    (pre, post)
}

#[cfg(test)]
mod tests {
    use disccraft_project::{Link, Project, Rect};
    use std::error::Error;

    /// M6.1358: a timeline with nothing on it is a title of the preview, as of the disc (Encore CS6 builds it, and so
    /// does DiscCraft). The preview of a DVD stopped at "has no video".
    #[test]
    fn an_empty_timeline_is_a_title() -> Result<(), Box<dyn Error>> {
        for kind in [
            disccraft_project::DiscKind::Dvd,
            disccraft_project::DiscKind::BluRay,
        ] {
            let mut project = Project::default();
            project.settings.kind = kind;
            let title = project.add_empty_timeline(Some("Nothing".to_owned()))?;
            project.settings.first_play = Link::Timeline {
                id: title,
                chapter: 0,
            };
            let model = super::preview_model(&project)?;
            assert_eq!(model.titles.len(), 1, "{kind:?}");
        }
        Ok(())
    }

    /// M6.513: a menu whose buttons overlap is previewed (as in Encore). M6.1375: and so is a button that leads to nothing,
    /// which shows its menu again, and nothing stops the build of either. A file that is not in the project does, and the
    /// refusal names the problem in words (not as a debug dump).
    #[test]
    fn what_the_check_finds_does_not_stop_the_preview() -> Result<(), Box<dyn Error>> {
        let dir =
            std::env::temp_dir().join(format!("disccraft-preview-overlap-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let clip = dir.join("clip.m2v");
        std::fs::write(&clip, b"not read by the check")?;
        let mut project = Project::default();
        let video = project.add_asset(&clip)?;
        let title = project.add_timeline(video, Some("Main".to_string()))?;
        let menu = project.add_menu(Some("Top".to_string()))?;
        let rect = Rect {
            x: 100,
            y: 100,
            w: 200,
            h: 60,
        };
        for label in ["Play", "Again"] {
            let _ = project.add_button(
                menu,
                label.to_string(),
                Some(rect),
                Link::Timeline {
                    id: title,
                    chapter: 0,
                },
            )?;
        }
        project.settings.first_play = Link::Menu {
            id: menu,
            button: None,
        };
        assert!(
            project
                .check()
                .iter()
                .any(|problem| problem.code == "buttonsOverlap"),
            "{:?}",
            project.check()
        );
        let button = project
            .menu_mut(menu)
            .and_then(|menu| menu.buttons.last_mut());
        button.ok_or("button")?.link = Link::Playlist { id: 99 };
        let model = super::preview_model(&project)?;
        let buttons = &model.vmgm.first().ok_or("menu")?.buttons;
        let commands: Vec<_> = buttons.iter().map(|button| button.command).collect();
        assert_eq!(
            commands,
            [disccraft_nav::jump_tt(1), disccraft_nav::link_pgcn(1)]
        );
        assert!(crate::validate_project(&project).is_ok());
        let lost = disccraft_project::AssetId(99);
        project.timeline_mut(title).ok_or("title")?.video = lost;
        let refused = crate::validate_project(&project)
            .err()
            .map(|error| error.to_string())
            .unwrap_or_default();
        assert!(
            refused.contains("the project check found errors: \"Main\" "),
            "{refused}"
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M6.1256: Encore's test of docs/encore-behavior.md 9.41, played on the disc's model: b ends at a's first chapter
    /// with A3 S2, and b's override goes there again with A2 S3 when a ends. The player has those tracks as a starts
    /// each time.
    #[test]
    fn end_actions_and_overrides_choose_the_tracks() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{LinkStreams, SubtitleDefault};
        use disccraft_vm::{Location, Vm};
        let dir = disccraft_test_support::TempDir::new("preview-end-streams")?;
        let clip = dir.join("clip.m2v");
        std::fs::write(&clip, b"not read by the check")?;
        let mut project = Project::default();
        let video = project.add_asset(&clip)?;
        let a = project.add_timeline(video, Some("a".to_string()))?;
        let b = project.add_timeline(video, Some("b".to_string()))?;
        let to_a = Link::Timeline { id: a, chapter: 0 };
        project.timeline_mut(a).ok_or("a")?.end_action = Link::Stop;
        {
            let found = project.timeline_mut(b).ok_or("b")?;
            found.end_action = to_a.clone();
            found.end_action_streams = LinkStreams {
                audio: Some(3),
                subtitle: SubtitleDefault::Stream(2),
            };
            found.override_link = Some(to_a);
            found.override_streams = LinkStreams {
                audio: Some(2),
                subtitle: SubtitleDefault::Stream(3),
            };
        }
        project.settings.first_play = Link::Timeline { id: b, chapter: 0 };
        let model = super::preview_model(&project)?;
        let mut vm = Vm::start(&model)?;
        let a_starts = Location::Title {
            title: 1,
            chapter: 1,
        };
        assert_eq!(
            *vm.location(),
            Location::Title {
                title: 2,
                chapter: 1
            }
        );
        assert_eq!(vm.audio_track(), None);
        assert_eq!(*vm.finish_title()?, a_starts);
        assert_eq!(vm.audio_track(), Some(3));
        assert_eq!(vm.subtitle_track(), (true, Some(2)));
        assert_eq!(*vm.finish_title()?, a_starts);
        assert_eq!(vm.audio_track(), Some(2));
        assert_eq!(vm.subtitle_track(), (true, Some(3)));
        assert_eq!(*vm.finish_title()?, Location::Stopped);
        Ok(())
    }

    /// M6.1262: the other links of docs/encore-behavior.md 9.46, played on the disc's model. The disc's override plays b
    /// after a with A2 S3; the Title button shows the menu with A3 and subtitles off; the Play button's override plays b
    /// after a with A3 S2; the List button's playlist plays a with A2 S3 and would play b with A1; and a's Menu Remote
    /// shows the menu with A4 S4.
    #[test]
    fn the_other_links_choose_the_tracks() -> Result<(), Box<dyn Error>> {
        use disccraft_vm::{Key, Location, Vm};
        let dir = disccraft_test_support::TempDir::new("preview-link-streams")?;
        let clip = dir.join("clip.m2v");
        std::fs::write(&clip, b"not read by the check")?;
        let project = other_links_project(&clip)?;
        let model = super::preview_model(&project)?;
        let mut vm = Vm::start(&model)?;
        let title = |title| Location::Title { title, chapter: 1 };
        assert_eq!(*vm.location(), title(1));
        assert_eq!(vm.audio_track(), None);
        // The disc's override.
        assert_eq!(*vm.finish_title()?, title(2));
        assert_eq!(vm.audio_track(), Some(2));
        assert_eq!(vm.subtitle_track(), (true, Some(3)));
        // The Title button.
        assert_eq!(*vm.title_key()?, Location::Menu { pgcn: 1, button: 1 });
        assert_eq!(vm.audio_track(), Some(3));
        assert!(!vm.subtitle_track().0);
        // The Play button's override.
        assert_eq!(*vm.press(Key::Enter)?, title(1));
        assert_eq!(*vm.finish_title()?, title(2));
        assert_eq!(vm.audio_track(), Some(3));
        assert_eq!(vm.subtitle_track(), (true, Some(2)));
        // The playlist's first item.
        let _ = vm.title_key()?;
        assert_eq!(*vm.press(Key::Down)?, Location::Menu { pgcn: 1, button: 2 });
        assert_eq!(*vm.press(Key::Enter)?, title(1));
        assert_eq!(vm.audio_track(), Some(2));
        assert_eq!(vm.subtitle_track(), (true, Some(3)));
        // a's Menu Remote.
        assert!(matches!(vm.menu_key()?, Location::Menu { pgcn: 1, .. }));
        assert_eq!(vm.audio_track(), Some(4));
        assert_eq!(vm.subtitle_track(), (true, Some(4)));
        // Back in a, which goes on with its playlist: b with A1 and subtitles off.
        assert_eq!(*vm.menu_key()?, title(1));
        assert_eq!(*vm.finish_title()?, title(2));
        assert_eq!(vm.audio_track(), Some(1));
        assert!(!vm.subtitle_track().0);
        Ok(())
    }

    /// M6.1265: the Title button goes where Encore's can, played on the disc's model: b from its start with A2 and
    /// subtitles off, the playlist (its first item's A2 S3), or nowhere (Stop).
    #[test]
    fn the_title_button_plays_a_title_or_stops() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{LinkStreams, SubtitleDefault};
        use disccraft_vm::{Location, Vm};
        let dir = disccraft_test_support::TempDir::new("preview-title-button")?;
        let clip = dir.join("clip.m2v");
        std::fs::write(&clip, b"not read by the check")?;
        let mut project = other_links_project(&clip)?;
        let b = project.timelines.keys().nth(1).copied().ok_or("b")?;
        let playlist = project.playlists.keys().next().copied().ok_or("playlist")?;
        project.settings.title_remote = Link::Timeline { id: b, chapter: 0 };
        project.settings.title_remote_streams = LinkStreams {
            audio: Some(2),
            subtitle: SubtitleDefault::Off,
        };
        let title = |title| Location::Title { title, chapter: 1 };
        let model = super::preview_model(&project)?;
        let mut vm = Vm::start(&model)?;
        assert_eq!(*vm.location(), title(1));
        assert_eq!(*vm.title_key()?, title(2));
        assert_eq!(vm.audio_track(), Some(2));
        assert!(!vm.subtitle_track().0);
        project.settings.title_remote = Link::Playlist { id: playlist };
        project.settings.title_remote_streams = LinkStreams::default();
        let model = super::preview_model(&project)?;
        let mut vm = Vm::start(&model)?;
        assert_eq!(*vm.title_key()?, title(1));
        assert_eq!(vm.audio_track(), Some(2));
        assert_eq!(vm.subtitle_track(), (true, Some(3)));
        project.settings.title_remote = Link::Stop;
        let model = super::preview_model(&project)?;
        let mut vm = Vm::start(&model)?;
        assert_eq!(*vm.title_key()?, Location::Stopped);
        Ok(())
    }

    /// M6.1615 (docs/encore-behavior.md 9.143): the disc's override beside a first play that shows a menu that ends,
    /// played on the disc's model as Encore's DVD plays it: shown by the first play, the menu goes to the override (b,
    /// with its audio track) in place of its end action; shown again from elsewhere (b's end, a's end after the Play
    /// button), it goes to its end action (a). The same with the menu in a title set's menus (a 16:9 menu after a 4:3
    /// one, M6.1301), and with a motion menu that plays twice. Before, the override was not built for a menu.
    #[test]
    fn the_disc_override_replaces_the_end_of_a_first_play_menu() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{LinkStreams, MenuBackground, MenuLoops, SubtitleDefault};
        use disccraft_vm::{Key, Location, Vm};
        let dir = disccraft_test_support::TempDir::new("preview-first-menu-override")?;
        let clip = dir.join("clip.m2v");
        std::fs::write(&clip, b"not read by the check")?;
        for (wide, twice) in [(false, false), (true, false), (false, true)] {
            let mut project = Project::default();
            let video = project.add_asset(&clip)?;
            let a = project.add_timeline(video, Some("a".to_string()))?;
            let b = project.add_timeline(video, Some("b".to_string()))?;
            let _first = project.add_menu(Some("Other".to_string()))?;
            let menu = project.add_menu(Some("Top".to_string()))?;
            let to_a = Link::Timeline { id: a, chapter: 0 };
            let to_menu = Link::Menu {
                id: menu,
                button: None,
            };
            let rect = Rect {
                x: 100,
                y: 100,
                w: 200,
                h: 60,
            };
            let _ = project.add_button(menu, "Play".to_string(), Some(rect), to_a.clone())?;
            {
                let found = project.menu_mut(menu).ok_or("menu")?;
                found.end_action = to_a;
                found.duration_seconds = Some(5);
                found.widescreen = wide;
                if twice {
                    found.background = MenuBackground::Video {
                        asset: video,
                        seconds: 5,
                        layers: None,
                    };
                    found.loops = Some(MenuLoops::Times(1));
                }
            }
            for id in [a, b] {
                project.timeline_mut(id).ok_or("timeline")?.end_action = to_menu.clone();
            }
            project.settings.first_play = to_menu.clone();
            project.settings.first_play_override = Some(Link::Timeline { id: b, chapter: 0 });
            project.settings.first_play_override_streams = LinkStreams {
                audio: Some(2),
                subtitle: SubtitleDefault::NoChange,
            };
            assert_eq!(project.first_play_menu_that_ends(), Some(menu));
            let model = if wide {
                super::disc_model(&project)?
            } else {
                super::preview_model(&project)?
            };
            let in_menu = |location: &Location| {
                matches!(location, Location::Menu { .. } | Location::VtsMenu { .. })
            };
            let title = |title| Location::Title { title, chapter: 1 };
            let case = format!("wide {wide}, twice {twice}");
            let mut vm = Vm::start(&model)?;
            assert!(in_menu(vm.location()), "{case}: {:?}", vm.location());
            if twice {
                // The first play, then the second: still the menu.
                assert!(in_menu(vm.time_out_menu()?), "{case}");
            }
            // Shown by the first play: the override, with its audio track.
            assert_eq!(*vm.time_out_menu()?, title(2), "{case}");
            assert_eq!(vm.audio_track(), Some(2), "{case}");
            // Shown again at b's end: its own end action.
            assert!(in_menu(vm.finish_title()?), "{case}");
            if twice {
                assert!(in_menu(vm.time_out_menu()?), "{case}");
            }
            assert_eq!(*vm.time_out_menu()?, title(1), "{case}");
            // The Play button from the first play's menu, then a's end: its end action too.
            let mut vm = Vm::start(&model)?;
            assert_eq!(*vm.press(Key::Enter)?, title(1), "{case}");
            assert!(in_menu(vm.finish_title()?), "{case}");
            if twice {
                assert!(in_menu(vm.time_out_menu()?), "{case}");
            }
            assert_eq!(*vm.time_out_menu()?, title(1), "{case}");
        }
        Ok(())
    }

    /// The project of [`the_other_links_choose_the_tracks`]: timelines a and b, a menu with a Play button (to a,
    /// overridden to b with A3 S2) and a List button (to a playlist of a with A2 S3 and b with A1, subtitles off),
    /// the disc's override (b with A2 S3), the Title button (the menu with A3, subtitles off) and a's Menu Remote
    /// (the menu with A4 S4).
    fn other_links_project(clip: &std::path::Path) -> Result<Project, Box<dyn Error>> {
        use disccraft_project::{LinkStreams, PlaylistItem, SubtitleDefault};
        let streams = |audio, subtitle| LinkStreams {
            audio: Some(audio),
            subtitle,
        };
        let mut project = Project::default();
        let video = project.add_asset(clip)?;
        let a = project.add_timeline(video, Some("a".to_string()))?;
        let b = project.add_timeline(video, Some("b".to_string()))?;
        let menu = project.add_menu(Some("Top".to_string()))?;
        let playlist = project.add_playlist(None)?;
        let to_a = Link::Timeline { id: a, chapter: 0 };
        let to_b = Link::Timeline { id: b, chapter: 0 };
        let to_menu = Link::Menu {
            id: menu,
            button: None,
        };
        let rect = |y| Rect {
            x: 100,
            y,
            w: 200,
            h: 60,
        };
        let _ = project.add_button(menu, "Play".to_string(), Some(rect(100)), to_a.clone())?;
        let _ = project.add_button(
            menu,
            "List".to_string(),
            Some(rect(200)),
            Link::Playlist { id: playlist },
        )?;
        let button = project
            .menu_mut(menu)
            .and_then(|found| found.buttons.first_mut())
            .ok_or("button")?;
        button.override_link = Some(to_b.clone());
        button.override_streams = streams(3, SubtitleDefault::Stream(2));
        let _ = project.add_playlist_entry_with(
            playlist,
            PlaylistItem::Timeline(a),
            None,
            streams(2, SubtitleDefault::Stream(3)),
        )?;
        let _ = project.add_playlist_entry_with(
            playlist,
            PlaylistItem::Timeline(b),
            None,
            streams(1, SubtitleDefault::Off),
        )?;
        for (id, remote) in [(a, to_menu.clone()), (b, Link::NotSet)] {
            let found = project.timeline_mut(id).ok_or("timeline")?;
            found.end_action = Link::Stop;
            found.menu_remote = remote;
        }
        project.timeline_mut(a).ok_or("a")?.menu_remote_streams =
            streams(4, SubtitleDefault::Stream(4));
        let settings = &mut project.settings;
        settings.first_play = to_a;
        settings.first_play_override = Some(to_b);
        settings.first_play_override_streams = streams(2, SubtitleDefault::Stream(3));
        settings.title_remote = to_menu;
        settings.title_remote_streams = streams(3, SubtitleDefault::Off);
        Ok(project)
    }
}
