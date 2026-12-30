//! Menu validation.

use crate::check::{Problem, Severity};
use crate::ids::{MenuId, TimelineId};
use crate::link::Link;
use crate::menu::{
    LETTERBOX_MOST_BUTTONS, MAX_BUTTONS, MAX_MENU_SECONDS, MAX_MOVING_MENU_SECONDS,
    MOST_MENU_BUTTONS, Menu, MenuBackground, Rect, frame_size,
};
use crate::model::{AssetKind, Project};

/// Validates menus and buttons.
pub(crate) fn check_menus(project: &Project, problems: &mut Vec<Problem>) {
    for menu in project.menus.values() {
        check_menu(project, menu, problems);
    }
    // An SD Blu-ray's menus share one video format, so they all come out at the first menu's aspect ratio. M6.1301: a
    // DVD puts the menus of the other aspect ratio into a title set's menus, as Encore; an HD Blu-ray's frame is 16:9,
    // and each menu keeps its shape in it.
    let wide = project.menus_wide();
    if project.settings.kind == crate::model::DiscKind::BluRay
        && !crate::hd_frame::hd_frame(&project.settings)
        && project.menus.values().any(|menu| menu.widescreen != wide)
    {
        problems.push(warning(
            "menuAspectMix",
            format!(
                "menus mix 4:3 and 16:9; the disc shows every menu as {}",
                if wide { "16:9" } else { "4:3" }
            ),
        ));
    }
    check_letterbox_buttons(project, problems);
    check_unused_popups(project, problems);
}

/// M6.579: a Blu-ray pop-up menu opens only over the timelines that choose it as their Pop-up Menu (Encore's timeline
/// "Set Pop-up Menu") and the slideshows whose Remote Menu it is; one that no title chooses never shows on the disc,
/// whatever its background timeline. M6.1533: nor does one without buttons (`Project::pops_up`), which a title does
/// choose: it is told so (the warning said that no timeline opened it).
fn check_unused_popups(project: &Project, problems: &mut Vec<Problem>) {
    if project.settings.kind != crate::model::DiscKind::BluRay {
        return;
    }
    for menu in project.menus.values() {
        if !menu.popup || menu.page_of.is_some() {
            continue;
        }
        let opens = |popup: Option<crate::ids::MenuId>| {
            popup.is_some_and(|popup| project.menu_root(popup) == menu.id)
        };
        let chosen = project
            .timelines
            .values()
            .any(|timeline| opens(project.timeline_popup_chosen(timeline)))
            || project
                .slideshows
                .values()
                .any(|slideshow| match slideshow.menu_remote {
                    crate::Link::Menu { id, .. } => opens(Some(id)),
                    _ => false,
                });
        if !chosen {
            problems.push(warning(
                "popupUnused",
                format!(
                    "menu {} is set as a Blu-ray pop-up menu, but no timeline opens it: choose it as a timeline's Pop-up Menu",
                    menu.id.0
                ),
            ));
        } else if !project.menu_has_buttons(menu.id) {
            problems.push(warning(
                "popupWithoutButtons",
                format!(
                    "menu {} is a timeline's Pop-up Menu, but has no buttons: no pop-up menu shows on the disc",
                    menu.id.0
                ),
            ));
        }
    }
}

/// A 16:9 DVD menu has its highlights for a 4:3 television's letterboxed picture in a second button group, of 18
/// buttons at most (Encore turns the buttons past 18 into objects: 「メニューにボタンが 18 個以上あります。いくつかの
/// ボタンはオブジェクトに変換されます。」). DiscCraft keeps them all in one group and warns: there the highlights
/// are not on the letterboxed buttons.
fn check_letterbox_buttons(project: &Project, problems: &mut Vec<Problem>) {
    if project.settings.kind != crate::model::DiscKind::Dvd {
        return;
    }
    for menu in project.menus.values() {
        if project.menu_wide_on_disc(menu) && menu.buttons.len() > LETTERBOX_MOST_BUTTONS {
            problems.push(warning(
                "wideMenuButtons",
                format!(
                    "menu {} has more than {LETTERBOX_MOST_BUTTONS} buttons at 16:9; a 4:3 television shows its                      highlights off the letterboxed buttons",
                    menu.id.0
                ),
            ));
        }
    }
}

fn check_menu(project: &Project, menu: &Menu, problems: &mut Vec<Problem>) {
    check_background(project, menu, problems);
    check_graphics(project, menu, problems);
    check_button_count(project, menu, problems);
    check_button_rects(project, menu, problems);
    check_default_button(menu, problems);
    check_buttons(project, menu, problems);
    check_duration(menu, problems);
    check_audio(project, menu, problems);
    check_resume(project, menu, problems);
}

/// M6.529: a menu's Resume (a button's, or its end action) goes back to a title only when the menu is shown from
/// one. On a DVD that is a title's Menu button (its menu remote: this menu, or the last menu, as a slideshow's), the
/// Title button, or (M6.1668) the end of a title or of a chapter of it ([`title_end_links`]); on a Blu-ray, a pop-up
/// over the title, the menu the Top Menu key opens (the Title button's, the first menu when it names nothing, none
/// when it plays a title or stops), or (M6.1680) the end of a timeline, of a chapter of it or of a slideshow that calls
/// the menu ([`bd_title_end_links`]). Shown any other way, Resume does nothing there.
fn check_resume(project: &Project, menu: &Menu, problems: &mut Vec<Problem>) {
    let resumes = menu.end_action == Link::Resume
        || menu
            .buttons
            .iter()
            .any(|button| button.link == Link::Resume);
    if !resumes {
        return;
    }
    let root = project.menu_root(menu.id);
    let shows_this =
        |link: &Link| matches!(link, Link::Menu { id, .. } if project.menu_root(*id) == root);
    let reached = if project.settings.kind == crate::model::DiscKind::BluRay {
        let title_button = &project.settings.title_remote;
        // M6.1265: a Title button that plays a title or stops shows no menu.
        let top_menu = match title_button {
            Link::Menu { .. } => shows_this(title_button),
            Link::NotSet | Link::LastMenu | Link::Resume => project
                .menus
                .keys()
                .next()
                .is_some_and(|first| project.menu_root(*first) == root),
            _ => false,
        };
        // M6.1680: a timeline's or a slideshow's end calls the menu it goes to (Resume plays it again from its start).
        let called = bd_title_end_links(project).any(|link| {
            (shows_this(link) || *link == Link::LastMenu) && project.bd_end_calls_menu(link)
        });
        menu.popup || top_menu || called
    } else {
        let timelines = project.timelines.values().map(|found| &found.menu_remote);
        let slideshows = project.slideshows.values().map(|found| &found.menu_remote);
        shows_this(&project.settings.title_remote)
            || timelines
                .chain(slideshows)
                .chain(title_end_links(project))
                .any(|remote| shows_this(remote) || *remote == Link::LastMenu)
    };
    if !reached {
        problems.push(warning(
            "resumeUnreachable",
            format!(
                "menu {} has Resume, but no title's Menu button or the Title button shows it: Resume does nothing there",
                menu.id.0
            ),
        ));
    }
}

/// M6.1680: where a Blu-ray's timelines and slideshows go as they or a chapter of them end (their end actions; not
/// their overrides, nor the ends of playlists and chapter playlists): a menu there that never ends by itself is called
/// from the title ([`Project::bd_end_calls_menu`]).
fn bd_title_end_links(project: &Project) -> impl Iterator<Item = &Link> {
    let timelines = project.timelines.values().flat_map(|timeline| {
        std::iter::once(&timeline.end_action)
            .chain(timeline.chapters.iter().map(|chapter| &chapter.end_action))
    });
    timelines.chain(project.slideshows.values().map(|show| &show.end_action))
}

/// M6.1668: where a DVD goes as a title or a chapter of it ends (end actions, and overrides, which replace a title's
/// end action): a menu there is called from the title (resume cell 1, as Encore CS6's), and Resume plays the title
/// again from its start. M6.1685: an override only where the disc has it ([`applied`]): one of a link that plays no
/// title, the first play's when it plays none and shows no menu that ends, and a button's past those a DVD's menu page
/// holds go nowhere, and Resume of a menu only they show does nothing (it was not said).
fn title_end_links(project: &Project) -> Vec<&Link> {
    let mut links = vec![];
    links.extend(project.first_play_override_in_use());
    for timeline in project.timelines.values() {
        links.push(&timeline.end_action);
        links.extend(applied(
            &timeline.end_action,
            timeline.override_link.as_ref(),
        ));
        for chapter in &timeline.chapters {
            links.push(&chapter.end_action);
            links.extend(applied(&chapter.end_action, chapter.override_link.as_ref()));
        }
    }
    for show in project.slideshows.values() {
        links.push(&show.end_action);
        links.extend(applied(&show.end_action, show.override_link.as_ref()));
    }
    for list in project.chapter_playlists.values() {
        links.push(&list.end_action);
        links.extend(applied(&list.end_action, list.override_link.as_ref()));
    }
    links.extend(project.playlists.values().map(|list| &list.end_action));
    for menu in project.menus.values() {
        links.extend(applied(&menu.end_action, menu.override_link.as_ref()));
        links.extend(
            project
                .buttons_on_disc(menu)
                .iter()
                .filter_map(|button| applied(&button.link, button.override_link.as_ref())),
        );
    }
    links
}

/// M6.1685: the override `override_link` of `link` (an end action or a button's link) as the disc has it: where the title
/// `link` plays goes as it ends, when it plays one and the override is set (as the DVD's navigation takes it).
fn applied<'a>(link: &Link, override_link: Option<&'a Link>) -> Option<&'a Link> {
    override_link.filter(|target| link.plays_title() && !target.is_not_set())
}

/// Menu audio must be an audio asset, or (M6.430) the video of the menu's motion background, whose sound it is (a
/// Blu-ray menu's video carries its music).
fn check_audio(project: &Project, menu: &Menu, problems: &mut Vec<Problem>) {
    if let Some(asset) = menu.audio {
        let background_video =
            matches!(menu.background, MenuBackground::Video { asset: video, .. } if video == asset);
        let valid = background_video
            || project
                .assets
                .get(&asset)
                .is_some_and(|asset| asset.kind == AssetKind::Audio);
        if !valid {
            problems.push(error(
                "missingAsset",
                format!("menu {} audio needs an audio asset", menu.id.0),
            ));
        }
    }
}

/// A still menu's duration must be one a disc can have. (What a disc has no room for of a moving menu's is told where the
/// lengths of its video and its sound are known: M6.1401, `disccraft_dvd::menus_cut`.)
fn check_duration(menu: &Menu, problems: &mut Vec<Problem>) {
    let Some(seconds) = menu.duration_seconds else {
        return;
    };
    if !(1..=MAX_MENU_SECONDS).contains(&seconds) {
        problems.push(error(
            "menuDuration",
            format!(
                "menu {} must stay between 1 and {MAX_MENU_SECONDS} seconds",
                menu.id.0
            ),
        ));
    }
}

/// Graphic layers: an image must be an image asset of the project; every rectangle must lie in the frame.
fn check_graphics(project: &Project, menu: &Menu, problems: &mut Vec<Problem>) {
    let frame = crate::menu::frame_size(&project.settings);
    for (index, graphic) in menu.graphics.iter().enumerate() {
        if let crate::graphic::GraphicKind::Image { asset } = graphic.kind {
            let valid = project
                .assets
                .get(&asset)
                .is_some_and(|asset| asset.kind == AssetKind::Image);
            if !valid {
                problems.push(error(
                    "missingAsset",
                    format!(
                        "menu {} graphic {index} asset {} is missing or not an image",
                        menu.id.0, asset.0
                    ),
                ));
            }
        }
        if crate::graphic::checked_graphic_rect(graphic.rect, frame).is_err() {
            problems.push(error(
                "graphicOutOfFrame",
                format!("menu {} graphic {index} lies outside the frame", menu.id.0),
            ));
        }
    }
}

fn check_background(project: &Project, menu: &Menu, problems: &mut Vec<Problem>) {
    if let MenuBackground::Video { asset, seconds, .. } = &menu.background {
        let valid = project
            .assets
            .get(asset)
            .is_some_and(|a| a.kind == AssetKind::Video);
        if !valid || !(1..=MAX_MOVING_MENU_SECONDS).contains(seconds) {
            problems.push(error(
                "missingAsset",
                format!(
                    "menu {} motion background needs a video asset and 1–{MAX_MOVING_MENU_SECONDS} seconds",
                    menu.id.0
                ),
            ));
        }
    }
    // A still background, or the PSD over a motion video (M6.402), and the picture in the place of the PSD's bottom
    // layer (M6.1293).
    let pictures = [menu.background.document(), menu.background.bottom_picture()];
    for asset in pictures.iter().flatten() {
        let valid = project
            .assets
            .get(asset)
            .is_some_and(|asset| asset.kind == AssetKind::Image);

        if !valid {
            problems.push(error(
                "missingAsset",
                format!(
                    "menu {} background asset {} is missing or not an image",
                    menu.id.0, asset.0
                ),
            ));
        }
    }
}

/// M6.1391: a DVD has the first [`MAX_BUTTONS`] of a menu's buttons, a Blu-ray all that a menu of DiscCraft takes.
fn check_button_count(project: &Project, menu: &Menu, problems: &mut Vec<Problem>) {
    let most = match project.settings.kind {
        crate::model::DiscKind::Dvd => MAX_BUTTONS,
        crate::model::DiscKind::BluRay => MOST_MENU_BUTTONS,
    };
    if menu.buttons.len() > most {
        problems.push(error(
            "tooManyButtons",
            format!("menu {} has more than {most} buttons", menu.id.0),
        ));
    }
}

fn check_button_rects(project: &Project, menu: &Menu, problems: &mut Vec<Problem>) {
    let (frame_w, frame_h) = frame_size(&project.settings);

    for (index, button) in menu.buttons.iter().enumerate() {
        if !rect_in_frame(&button.rect, frame_w, frame_h) {
            problems.push(error(
                "buttonOutOfFrame",
                format!("menu {} button {} is out of frame", menu.id.0, index),
            ));
        }
    }

    check_overlaps(project, menu, problems);
}

fn rect_in_frame(rect: &Rect, frame_w: u16, frame_h: u16) -> bool {
    if rect.w < 8 || rect.h < 8 {
        return false;
    }

    let right = u32::from(rect.x).checked_add(u32::from(rect.w));
    let bottom = u32::from(rect.y).checked_add(u32::from(rect.h));

    right.is_some_and(|right| right <= u32::from(frame_w))
        && bottom.is_some_and(|bottom| bottom <= u32::from(frame_h))
}

/// Overlapping buttons: editing may make them (as in Encore), the check reports them. A DVD's button areas should
/// not overlap, but it is built with them, as Encore builds it (M6.1375: the build refused them). A Blu-ray's menus may
/// have them (M6.1146).
fn check_overlaps(project: &Project, menu: &Menu, problems: &mut Vec<Problem>) {
    if has_overlapping_buttons(menu) {
        let told = match project.settings.kind {
            crate::model::DiscKind::Dvd => error,
            crate::model::DiscKind::BluRay => warning,
        };
        problems.push(told(
            "buttonsOverlap",
            format!("menu {} has overlapping buttons", menu.id.0),
        ));
    }
}

/// Whether two of `menu`'s buttons share any area.
pub fn has_overlapping_buttons(menu: &Menu) -> bool {
    menu.buttons.iter().enumerate().any(|(index, first)| {
        menu.buttons
            .iter()
            .skip(index.saturating_add(1))
            .any(|second| rects_overlap(&first.rect, &second.rect))
    })
}

/// For each button of `menu`, whether it overlaps another one (Encore outlines those in red in the Menu Viewer).
pub fn overlapping_buttons(menu: &Menu) -> Vec<bool> {
    menu.buttons
        .iter()
        .enumerate()
        .map(|(index, button)| {
            menu.buttons
                .iter()
                .enumerate()
                .any(|(other, second)| other != index && rects_overlap(&button.rect, &second.rect))
        })
        .collect()
}

/// Whether two rectangles share any area (touching edges is fine).
pub(crate) fn rects_overlap(a: &Rect, b: &Rect) -> bool {
    let a_right = u32::from(a.x).saturating_add(u32::from(a.w));
    let b_right = u32::from(b.x).saturating_add(u32::from(b.w));
    let a_bottom = u32::from(a.y).saturating_add(u32::from(a.h));
    let b_bottom = u32::from(b.y).saturating_add(u32::from(b.h));

    u32::from(a.x) < b_right
        && u32::from(b.x) < a_right
        && u32::from(a.y) < b_bottom
        && u32::from(b.y) < a_bottom
}

fn check_default_button(menu: &Menu, problems: &mut Vec<Problem>) {
    if menu.buttons.is_empty() {
        return;
    }

    let len = u32::try_from(menu.buttons.len()).unwrap_or(u32::MAX);
    if menu.default_button >= len {
        problems.push(error(
            "badDefaultButton",
            format!(
                "menu {} default button {} is out of range",
                menu.id.0, menu.default_button
            ),
        ));
    }
}

fn check_buttons(project: &Project, menu: &Menu, problems: &mut Vec<Problem>) {
    if menu.buttons.is_empty() {
        problems.push(warning(
            "menuWithoutButtons",
            format!("menu {} has no buttons", menu.id.0),
        ));
    }

    for (index, button) in menu.buttons.iter().enumerate() {
        if button.link == Link::NotSet {
            problems.push(warning(
                "buttonLinkNotSet",
                format!("menu {} button {} has no link", menu.id.0, index),
            ));
        }

        check_button_link(project, menu, index, &button.link, problems);
    }
}

fn check_button_link(
    project: &Project,
    menu: &Menu,
    index: usize,
    link: &Link,
    problems: &mut Vec<Problem>,
) {
    match link {
        Link::Timeline { id, chapter } => {
            check_timeline_target(project, menu, index, *id, *chapter, problems);
        }
        Link::Menu { id, button } => {
            check_menu_target(project, menu, index, *id, *button, problems);
        }
        Link::Playlist { id } => {
            if !project.playlists.contains_key(id) {
                push_missing_target(
                    menu,
                    index,
                    format!("playlist {id} does not exist"),
                    problems,
                );
            }
        }
        Link::ChapterPlaylist { id, entry } => match project.chapter_playlists.get(id) {
            None => push_missing_target(
                menu,
                index,
                format!("chapter playlist {id} does not exist"),
                problems,
            ),
            // M6.1266: an entry it does not have.
            Some(list) if !list.has_entry(*entry) => push_missing_target(
                menu,
                index,
                format!(
                    "chapter playlist {id} has no entry {}",
                    entry.unwrap_or_default()
                ),
                problems,
            ),
            Some(_) => {}
        },
        Link::Slideshow { id } => {
            if !project.slideshows.contains_key(id) {
                push_missing_target(
                    menu,
                    index,
                    format!("slideshow {id} does not exist"),
                    problems,
                );
            }
        }
        Link::NotSet | Link::Stop | Link::LastMenu | Link::Resume => {}
    }
}

fn check_timeline_target(
    project: &Project,
    menu: &Menu,
    index: usize,
    id: TimelineId,
    chapter: u32,
    problems: &mut Vec<Problem>,
) {
    let Some(timeline) = project.timelines.get(&id) else {
        push_missing_target(
            menu,
            index,
            format!("timeline {} does not exist", id.0),
            problems,
        );
        return;
    };

    let chapter_index = usize::try_from(chapter).unwrap_or(usize::MAX);
    if chapter_index >= timeline.chapters.len() {
        push_missing_target(
            menu,
            index,
            format!("timeline {} has no chapter {}", id.0, chapter),
            problems,
        );
    }
}

fn check_menu_target(
    project: &Project,
    menu: &Menu,
    index: usize,
    id: MenuId,
    button: Option<u32>,
    problems: &mut Vec<Problem>,
) {
    let Some(target) = project.menus.get(&id) else {
        push_missing_target(
            menu,
            index,
            format!("menu {} does not exist", id.0),
            problems,
        );
        return;
    };

    let Some(button_index) = button else {
        return;
    };

    let len = u32::try_from(target.buttons.len()).unwrap_or(u32::MAX);
    if button_index >= len {
        push_missing_target(
            menu,
            index,
            format!("menu {} has no button {}", id.0, button_index),
            problems,
        );
    }
}

fn push_missing_target(menu: &Menu, index: usize, detail: String, problems: &mut Vec<Problem>) {
    problems.push(error(
        "missingTarget",
        format!("menu {} button {} targets {detail}", menu.id.0, index),
    ));
}

fn error(code: &str, message: String) -> Problem {
    Problem {
        severity: Severity::Error,
        code: code.to_string(),
        message,
    }
}

fn warning(code: &str, message: String) -> Problem {
    Problem {
        severity: Severity::Warning,
        code: code.to_string(),
        message,
    }
}

#[cfg(test)]
mod tests {
    use super::check_menus;
    use crate::check::{Problem, Severity};
    use crate::ids::{AssetId, TimelineId};
    use crate::link::Link;
    use crate::menu::{Button, MAX_BUTTONS, MenuBackground, Rect};
    use crate::model::Project;
    use std::error::Error;
    use std::path::Path;

    /// M6.1668: on a DVD a title's end, or a chapter's, that shows the menu is a way to it from the title too: the
    /// title calls it, and Resume there plays the title again from its start. (It warned.) M6.1680: so on a Blu-ray
    /// ([`resume_after_an_end_action_goes_back_on_a_blu_ray_unless_the_menu_ends`]).
    #[test]
    fn resume_after_an_end_action_goes_back_on_a_dvd() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let asset = project.add_asset(Path::new("movie.mp4"))?;
        let timeline = project.add_timeline(asset, None)?;
        // (The first menu, that a Blu-ray's Top Menu key shows.)
        project.add_menu(Some("Main".to_string()))?;
        let menu = project.add_menu(Some("Pause".to_string()))?;
        project.add_button(menu, "Back".to_string(), None, Link::Resume)?;
        let to_menu = Link::Menu {
            id: menu,
            button: None,
        };
        let mut found = Vec::new();
        for (blu_ray, end, chapter_end) in [
            (false, Link::NotSet, Link::NotSet),
            (false, to_menu.clone(), Link::NotSet),
            (false, Link::NotSet, Link::LastMenu),
            (true, Link::NotSet, Link::NotSet),
        ] {
            project.settings.kind = if blu_ray {
                crate::model::DiscKind::BluRay
            } else {
                crate::model::DiscKind::Dvd
            };
            let timeline = project.timeline_mut(timeline).ok_or("timeline")?;
            timeline.menu_remote = Link::NotSet;
            timeline.end_action = end;
            timeline.chapters.first_mut().ok_or("chapter")?.end_action = chapter_end;
            found.push(has_warning_code(
                &problems_for(&project),
                "resumeUnreachable",
            ));
        }
        assert_eq!(found, [true, false, false, true]);
        Ok(())
    }

    /// M6.1685: on a DVD an override shows its menu as a title ends only where the disc has it: of an end action, or of
    /// a button, that plays a title, of the first play when it plays one, and of a button the menu page holds. One that
    /// goes nowhere (of an end action that shows a menu or is not set, of a first play that shows a menu which does not
    /// end, of a button past those a DVD's menu page holds) shows no menu: Resume of a menu only it would show does
    /// nothing, and that is told. (It was not.)
    #[test]
    fn an_override_that_goes_nowhere_is_no_way_to_resume() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let asset = project.add_asset(Path::new("movie.mp4"))?;
        let timeline = project.add_timeline(asset, None)?;
        let other = project.add_timeline(asset, None)?;
        let first = project.add_menu(Some("Main".to_string()))?;
        let menu = project.add_menu(Some("Pause".to_string()))?;
        project.add_button(menu, "Back".to_string(), None, Link::Resume)?;
        let to_menu = Link::Menu {
            id: menu,
            button: None,
        };
        let plays = Link::Timeline {
            id: other,
            chapter: 0,
        };
        let shows_first = Link::Menu {
            id: first,
            button: None,
        };
        for id in [timeline, other] {
            project.timeline_mut(id).ok_or("timeline")?.menu_remote = Link::NotSet;
        }
        // The first menu's buttons stop, but for one past those its page holds, which plays a title and has an override.
        for index in 0..MAX_BUTTONS {
            project.add_button(first, format!("{index}"), None, Link::Stop)?;
        }
        let past = project.add_button(first, "Past".to_string(), None, plays.clone())?;
        // (The timeline's end action and override, the first play and its override, the override of the button past the
        // page.)
        let cases = [
            (
                plays.clone(),
                Some(&to_menu),
                shows_first.clone(),
                None,
                None,
            ),
            (
                shows_first.clone(),
                Some(&to_menu),
                shows_first.clone(),
                None,
                None,
            ),
            (
                Link::NotSet,
                Some(&to_menu),
                shows_first.clone(),
                None,
                None,
            ),
            (Link::NotSet, None, plays.clone(), Some(&to_menu), None),
            (
                Link::NotSet,
                None,
                shows_first.clone(),
                Some(&to_menu),
                None,
            ),
            (
                Link::NotSet,
                None,
                shows_first.clone(),
                None,
                Some(&to_menu),
            ),
        ];
        let mut found = Vec::new();
        for (end, over, first_play, first_override, past_override) in cases {
            let found_timeline = project.timeline_mut(timeline).ok_or("timeline")?;
            found_timeline.end_action = end;
            found_timeline.override_link = over.cloned();
            project.settings.first_play = first_play;
            project.settings.first_play_override = first_override.cloned();
            let button = project
                .menu_mut(first)
                .and_then(|found| found.buttons.get_mut(past))
                .ok_or("button")?;
            button.override_link = past_override.cloned();
            found.push(has_warning_code(
                &problems_for(&project),
                "resumeUnreachable",
            ));
        }
        assert_eq!(found, [false, true, true, false, true, true]);
        Ok(())
    }

    /// M6.1680: on a Blu-ray the end of a timeline, of a chapter of it or of a slideshow that shows the menu calls it, and
    /// Resume there plays the title again from its start: no warning. A menu that can end by itself is not called, nor
    /// is the last menu when one can; the ends of a playlist and of a chapter playlist, and an override, call no menu.
    #[test]
    fn resume_after_an_end_action_goes_back_on_a_blu_ray_unless_the_menu_ends()
    -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        project.settings.kind = crate::model::DiscKind::BluRay;
        let asset = project.add_asset(Path::new("movie.mp4"))?;
        let timeline = project.add_timeline(asset, None)?;
        let show = project.add_slideshow(None)?;
        let list = project.add_playlist(None)?;
        let chapters = project.add_chapter_playlist(timeline, None)?;
        // (The first menu, that the Top Menu key shows.)
        let main = project.add_menu(Some("Main".to_string()))?;
        let menu = project.add_menu(Some("Pause".to_string()))?;
        project.add_button(menu, "Back".to_string(), None, Link::Resume)?;
        let to_menu = Link::Menu {
            id: menu,
            button: None,
        };
        let mut found = Vec::new();
        // Where the end goes from: 0 the timeline, 1 its chapter, 2 the slideshow, 3 the playlist, 4 the chapter playlist,
        // 5 the timeline's override (to a title, over its end action); and whether Pause, and Main, end by themselves.
        for (from, link, pause_ends, main_ends) in [
            (0, to_menu.clone(), false, false),
            (1, to_menu.clone(), false, false),
            (2, to_menu.clone(), false, false),
            (1, Link::LastMenu, false, false),
            (0, to_menu.clone(), true, false),
            (2, Link::LastMenu, false, true),
            (3, to_menu.clone(), false, false),
            (4, to_menu.clone(), false, false),
            (5, to_menu.clone(), false, false),
        ] {
            let timed = |ends: bool| {
                if ends {
                    (Some(5), Link::Stop)
                } else {
                    (None, Link::NotSet)
                }
            };
            for (id, ends) in [(menu, pause_ends), (main, main_ends)] {
                let found = project.menu_mut(id).ok_or("menu")?;
                (found.duration_seconds, found.end_action) = timed(ends);
            }
            let timeline = project.timeline_mut(timeline).ok_or("timeline")?;
            timeline.menu_remote = Link::NotSet;
            timeline.end_action = if from == 0 { link.clone() } else { Link::Stop };
            timeline.override_link = (from == 5).then(|| link.clone());
            timeline.chapters.first_mut().ok_or("chapter")?.end_action = if from == 1 {
                link.clone()
            } else {
                Link::NotSet
            };
            let slideshow = project.slideshows.get_mut(&show).ok_or("slideshow")?;
            slideshow.end_action = if from == 2 { link.clone() } else { Link::Stop };
            slideshow.menu_remote = Link::NotSet;
            project
                .playlists
                .get_mut(&list)
                .ok_or("playlist")?
                .end_action = if from == 3 { link.clone() } else { Link::Stop };
            project
                .chapter_playlists
                .get_mut(&chapters)
                .ok_or("chapter playlist")?
                .end_action = if from == 4 { link.clone() } else { Link::Stop };
            found.push(has_warning_code(
                &problems_for(&project),
                "resumeUnreachable",
            ));
        }
        assert_eq!(
            found,
            [false, false, false, false, true, true, true, true, true]
        );
        Ok(())
    }

    /// M6.529: Resume on a DVD menu that no title's Menu button nor the Title button shows does nothing: a warning,
    /// gone once a title's menu remote shows it. On a Blu-ray a pop-up resumes, and so does the menu the Top Menu
    /// key opens (with no Title button set, the first; none when it plays a title or stops, M6.1265).
    #[test]
    fn resume_needs_a_menu_shown_from_a_title() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let asset = project.add_asset(Path::new("movie.mp4"))?;
        let timeline = project.add_timeline(asset, None)?;
        let first = project.add_menu(Some("Main".to_string()))?;
        project.add_button(
            first,
            "Play".to_string(),
            None,
            Link::Timeline {
                id: timeline,
                chapter: 0,
            },
        )?;
        let menu = project.add_menu(Some("Pause".to_string()))?;
        project.add_button(menu, "Back".to_string(), None, Link::Resume)?;
        if let Some(found) = project.timeline_mut(timeline) {
            found.menu_remote = Link::NotSet;
        }
        assert!(has_warning_code(
            &problems_for(&project),
            "resumeUnreachable"
        ));
        if let Some(found) = project.timeline_mut(timeline) {
            found.menu_remote = Link::Menu {
                id: menu,
                button: None,
            };
        }
        assert!(!has_warning_code(
            &problems_for(&project),
            "resumeUnreachable"
        ));

        // A slideshow's Menu button shows the last menu, whichever it is.
        if let Some(found) = project.timeline_mut(timeline) {
            found.menu_remote = Link::NotSet;
        }
        let _ = project.add_slideshow(None)?;
        assert!(!has_warning_code(
            &problems_for(&project),
            "resumeUnreachable"
        ));

        project.settings.kind = crate::model::DiscKind::BluRay;
        assert!(has_warning_code(
            &problems_for(&project),
            "resumeUnreachable"
        ));
        if let Some(found) = project.menu_mut(menu) {
            found.popup = true;
        }
        assert!(!has_warning_code(
            &problems_for(&project),
            "resumeUnreachable"
        ));
        if let Some(found) = project.menu_mut(menu) {
            found.popup = false;
        }
        project.settings.title_remote = Link::Menu {
            id: menu,
            button: None,
        };
        assert!(!has_warning_code(
            &problems_for(&project),
            "resumeUnreachable"
        ));
        // M6.1265: with the first menu resuming, a Title button that names nothing opens it; one that plays a title
        // (or stops) opens no menu.
        if let Some(found) = project.menu_mut(first) {
            found.end_action = Link::Resume;
        }
        if let Some(found) = project.menu_mut(menu) {
            found.buttons.clear();
        }
        project.settings.title_remote = Link::NotSet;
        assert!(!has_warning_code(
            &problems_for(&project),
            "resumeUnreachable"
        ));
        for title_button in [
            Link::Timeline {
                id: timeline,
                chapter: 0,
            },
            Link::Stop,
        ] {
            project.settings.title_remote = title_button;
            assert!(has_warning_code(
                &problems_for(&project),
                "resumeUnreachable"
            ));
        }
        Ok(())
    }

    /// M6.579: a Blu-ray pop-up menu that no timeline opens is reported, on its first page only, until a timeline
    /// chooses it as its Pop-up Menu (or, as before, its remote menu); a DVD has no pop-ups to report.
    #[test]
    fn a_popup_no_timeline_opens_is_reported() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        project.settings.kind = crate::model::DiscKind::BluRay;
        let asset = project.add_asset(Path::new("movie.mp4"))?;
        let timeline = project.add_timeline(asset, None)?;
        let popup = project.add_menu(Some("Pop".to_string()))?;
        project.add_button(popup, "Back".to_string(), None, Link::Stop)?;
        let page = project.add_menu_page(popup)?;
        for id in [popup, page] {
            if let Some(found) = project.menu_mut(id) {
                found.popup = true;
            }
        }
        let unused = |project: &Project| {
            problems_for(project)
                .iter()
                .filter(|problem| problem.code == "popupUnused")
                .count()
        };
        assert_eq!(unused(&project), 1);
        if let Some(found) = project.timeline_mut(timeline) {
            found.popup_menu = Link::Menu {
                id: page,
                button: None,
            };
        }
        assert_eq!(unused(&project), 0);
        if let Some(found) = project.timeline_mut(timeline) {
            found.popup_menu = Link::NotSet;
            found.menu_remote = Link::Menu {
                id: popup,
                button: None,
            };
        }
        assert_eq!(unused(&project), 0);
        if let Some(found) = project.timeline_mut(timeline) {
            found.menu_remote = Link::LastMenu;
        }
        // M6.942: a slideshow brings up the pop-up that is its remote menu.
        assert_eq!(unused(&project), 1);
        let slideshow = project.add_slideshow(None)?;
        if let Some(found) = project.slideshow_mut(slideshow) {
            found.menu_remote = Link::Menu {
                id: popup,
                button: None,
            };
        }
        assert_eq!(unused(&project), 0);
        if let Some(found) = project.slideshow_mut(slideshow) {
            found.menu_remote = Link::LastMenu;
        }
        project.settings.kind = crate::model::DiscKind::Dvd;
        assert_eq!(unused(&project), 0);
        Ok(())
    }

    /// M6.1533: a Blu-ray pop-up menu without buttons that a timeline (or a slideshow) chooses is told so, and not as
    /// one that no timeline opens (it does not pop up: `Project::pops_up`); with a button on any of its pages, nothing
    /// is said.
    #[test]
    fn a_popup_without_buttons_is_told_so() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        project.settings.kind = crate::model::DiscKind::BluRay;
        let asset = project.add_asset(Path::new("movie.mp4"))?;
        let timeline = project.add_timeline(asset, None)?;
        let popup = project.add_menu(Some("Pop".to_string()))?;
        let page = project.add_menu_page(popup)?;
        for id in [popup, page] {
            if let Some(found) = project.menu_mut(id) {
                found.popup = true;
            }
        }
        let codes = |project: &Project| {
            problems_for(project)
                .into_iter()
                .map(|problem| problem.code)
                .filter(|code| code.starts_with("popup"))
                .collect::<Vec<_>>()
        };
        assert_eq!(codes(&project), ["popupUnused"]);
        if let Some(found) = project.timeline_mut(timeline) {
            found.popup_menu = Link::Menu {
                id: popup,
                button: None,
            };
        }
        assert_eq!(codes(&project), ["popupWithoutButtons"]);
        let message = problems_for(&project)
            .into_iter()
            .find(|problem| problem.code == "popupWithoutButtons")
            .map(|problem| (problem.severity, problem.message));
        assert_eq!(
            message,
            Some((
                Severity::Warning,
                format!(
                    "menu {} is a timeline's Pop-up Menu, but has no buttons: no pop-up menu shows on the disc",
                    popup.0
                )
            ))
        );
        if let Some(found) = project.timeline_mut(timeline) {
            found.popup_menu = Link::NotSet;
        }
        let slideshow = project.add_slideshow(None)?;
        if let Some(found) = project.slideshow_mut(slideshow) {
            found.menu_remote = Link::Menu {
                id: page,
                button: None,
            };
        }
        assert_eq!(codes(&project), ["popupWithoutButtons"]);
        project.add_button(page, "Back".to_string(), None, Link::Stop)?;
        assert!(codes(&project).is_empty());
        Ok(())
    }

    fn problems_for(project: &Project) -> Vec<Problem> {
        let mut problems = Vec::new();
        check_menus(project, &mut problems);
        problems
    }

    fn has_error_code(problems: &[Problem], code: &str) -> bool {
        problems
            .iter()
            .any(|problem| problem.code == code && problem.severity == Severity::Error)
    }

    fn has_warning_code(problems: &[Problem], code: &str) -> bool {
        problems
            .iter()
            .any(|problem| problem.code == code && problem.severity == Severity::Warning)
    }

    #[test]
    fn valid_menu_has_no_errors() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let menu = project.add_menu(None)?;
        project.add_button(menu, "Play".to_string(), None, Link::Stop)?;

        let problems = problems_for(&project);
        assert!(
            !problems
                .iter()
                .any(|problem| problem.severity == Severity::Error)
        );

        Ok(())
    }

    #[test]
    fn too_many_buttons() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let menu = project.add_menu(None)?;

        {
            let menu_obj = project.menu_mut(menu).ok_or("missing menu")?;
            for index in 0..=MAX_BUTTONS {
                menu_obj.buttons.push(Button {
                    label_frame_scale: None,
                    effects: Default::default(),
                    name: format!("Button {index}"),
                    label: format!("Button {index}"),
                    rect: Rect {
                        x: 0,
                        y: 0,
                        w: 100,
                        h: 20,
                    },
                    link: Link::Stop,
                    auto_activate: false,
                    override_link: None,
                    override_streams: Default::default(),
                    highlight_group: 1,
                    sync_name: true,
                    name_from_link: false,
                    routes: None,
                    audio: None,
                    subtitle: crate::model::SubtitleDefault::NoChange,
                    kind: Default::default(),
                    text_subpicture: false,
                    transition: None,
                    label_format: Default::default(),
                    label_font_style: None,
                    shadow: None,
                    orientation: Default::default(),
                    thumbnail: None,
                    subpicture: None,
                    label_offset: [0, 0],
                    thumbnail_offset: [0, 0],
                    body: None,
                    psd_layer: None,
                    hidden: false,
                    locked: false,
                });
            }
        }

        let problems = problems_for(&project);
        assert!(has_error_code(&problems, "tooManyButtons"));
        // M6.1391: a Blu-ray has them all.
        project.settings.kind = crate::DiscKind::BluRay;
        let problems = problems_for(&project);
        assert!(!has_error_code(&problems, "tooManyButtons"));

        Ok(())
    }

    /// M6.437: a 16:9 DVD menu of more than 18 buttons has no letterbox button group (Encore keeps 18); a 4:3 menu
    /// and a Blu-ray menu have none to have.
    #[test]
    fn a_wide_dvd_menu_of_more_than_18_buttons_warns() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let menu = project.add_menu(None)?;
        for index in 0..18u16 {
            let rect = Rect {
                x: 40 + (index % 2) * 320,
                y: 20 + (index / 2) * 40,
                w: 280,
                h: 30,
            };
            project.add_button(menu, format!("B{index}"), Some(rect), Link::Stop)?;
        }
        project.menu_mut(menu).ok_or("menu")?.widescreen = true;
        let warns = |project: &Project| has_warning_code(&problems_for(project), "wideMenuButtons");
        assert!(!warns(&project));
        let rect = Rect {
            x: 40,
            y: 400,
            w: 280,
            h: 30,
        };
        project.add_button(menu, "B18".to_owned(), Some(rect), Link::Stop)?;
        assert!(warns(&project));
        project.menu_mut(menu).ok_or("menu")?.widescreen = false;
        assert!(!warns(&project));
        project.menu_mut(menu).ok_or("menu")?.widescreen = true;
        // M6.1301: after a 4:3 menu (in a title set's menus) it is still 16:9.
        let mut later = Project::default();
        let _four = later.add_menu(None)?;
        let wide = later.add_menu(None)?;
        let buttons = project.menu(menu).ok_or("menu")?.buttons.clone();
        let wide = later.menu_mut(wide).ok_or("menu")?;
        wide.widescreen = true;
        wide.buttons = buttons;
        assert!(warns(&later));
        project.settings.kind = crate::model::DiscKind::BluRay;
        assert!(!warns(&project));
        Ok(())
    }

    /// M6.1301: a DVD puts the menus of the other aspect ratio than the first menu's into a title set's menus, and an
    /// HD Blu-ray each menu at its shape into its 16:9 frame; an SD Blu-ray's menus share one video format and come out
    /// at the first menu's aspect ratio.
    #[test]
    fn menus_of_both_aspect_ratios_warn_on_an_sd_bluray_alone() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let wide = project.add_menu(None)?;
        project.menu_mut(wide).ok_or("menu")?.widescreen = true;
        let _four = project.add_menu(None)?;
        let warns = |project: &Project| has_warning_code(&problems_for(project), "menuAspectMix");
        assert!(!warns(&project));
        project.settings.kind = crate::model::DiscKind::BluRay;
        assert!(warns(&project));
        project.settings.bd_video = crate::model::BdVideo::Hd1080p24;
        assert!(!warns(&project));
        Ok(())
    }

    #[test]
    fn button_out_of_frame() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let menu = project.add_menu(None)?;
        project.add_button(
            menu,
            "Small".to_string(),
            Some(Rect {
                x: 0,
                y: 0,
                w: 4,
                h: 20,
            }),
            Link::Stop,
        )?;

        let problems = problems_for(&project);
        assert!(has_error_code(&problems, "buttonOutOfFrame"));

        Ok(())
    }

    #[test]
    fn buttons_overlap() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let menu = project.add_menu(None)?;
        let rect = Rect {
            x: 10,
            y: 10,
            w: 100,
            h: 20,
        };

        project.add_button(menu, "A".to_string(), Some(rect), Link::Stop)?;
        project.add_button(menu, "B".to_string(), Some(rect), Link::Stop)?;

        let problems = problems_for(&project);
        assert!(has_error_code(&problems, "buttonsOverlap"));
        // M6.1146: a Blu-ray's menu may have them.
        project.settings.kind = crate::DiscKind::BluRay;
        let problems = problems_for(&project);
        assert!(!has_error_code(&problems, "buttonsOverlap"));
        assert!(
            problems
                .iter()
                .any(|problem| problem.code == "buttonsOverlap")
        );
        project.settings.kind = crate::DiscKind::Dvd;

        // Each overlapping button is told apart (the Menu Viewer outlines them in red); one clear of the others
        // is not.
        let apart = Rect {
            x: 300,
            y: 200,
            w: 100,
            h: 20,
        };
        project.add_button(menu, "C".to_string(), Some(apart), Link::Stop)?;
        let menu = project.menu(menu).ok_or("missing menu")?;
        assert_eq!(super::overlapping_buttons(menu), vec![true, true, false]);

        Ok(())
    }

    #[test]
    fn menu_audio_must_be_an_audio_asset() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let menu = project.add_menu(None)?;
        let image = project.add_asset(Path::new("bg.png"))?;
        project.menu_mut(menu).ok_or("missing menu")?.audio = Some(image);
        assert!(has_error_code(&problems_for(&project), "missingAsset"));
        let song = project.add_asset(Path::new("song.wav"))?;
        project.menu_mut(menu).ok_or("missing menu")?.audio = Some(song);
        assert!(!has_error_code(&problems_for(&project), "missingAsset"));
        // The asset in use cannot be removed.
        assert!(project.asset_user(song).is_some());
        Ok(())
    }

    #[test]
    fn menu_duration_must_be_one_a_disc_can_have() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let menu = project.add_menu(None)?;
        let song = project.add_asset(Path::new("song.wav"))?;
        // Seconds, with sound: whether it is refused.
        for (seconds, sound, refused) in [
            (0, false, true),
            (30, false, false),
            // M6.1390: was refused from 255 on.
            (255, false, false),
            (64_800, false, false),
            (64_801, false, true),
            (601, true, false),
            (64_801, true, true),
        ] {
            let found = project.menu_mut(menu).ok_or("missing menu")?;
            found.duration_seconds = Some(seconds);
            found.audio = sound.then_some(song);
            let problems = problems_for(&project);
            assert_eq!(
                has_error_code(&problems, "menuDuration"),
                refused,
                "{seconds}"
            );
        }
        Ok(())
    }

    #[test]
    fn bad_default_button() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let menu = project.add_menu(None)?;
        project.add_button(menu, "A".to_string(), None, Link::Stop)?;
        project.menu_mut(menu).ok_or("missing menu")?.default_button = 1;

        let problems = problems_for(&project);
        assert!(has_error_code(&problems, "badDefaultButton"));

        Ok(())
    }

    #[test]
    fn missing_timeline_target() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let menu = project.add_menu(None)?;
        project.add_button(
            menu,
            "T".to_string(),
            None,
            Link::Timeline {
                id: TimelineId(99),
                chapter: 0,
            },
        )?;

        let problems = problems_for(&project);
        assert!(has_error_code(&problems, "missingTarget"));

        Ok(())
    }

    #[test]
    fn missing_chapter_target() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let menu = project.add_menu(None)?;
        let asset = project.add_asset(Path::new("movie.mp4"))?;
        let timeline = project.add_timeline(asset, None)?;

        project.add_button(
            menu,
            "T".to_string(),
            None,
            Link::Timeline {
                id: timeline,
                chapter: 1,
            },
        )?;

        let problems = problems_for(&project);
        assert!(has_error_code(&problems, "missingTarget"));

        Ok(())
    }

    #[test]
    fn missing_menu_button_target() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let menu = project.add_menu(None)?;
        let target = project.add_menu(None)?;
        project.add_button(target, "Ok".to_string(), None, Link::Stop)?;

        project.add_button(
            menu,
            "Go".to_string(),
            None,
            Link::Menu {
                id: target,
                button: Some(1),
            },
        )?;

        let problems = problems_for(&project);
        assert!(has_error_code(&problems, "missingTarget"));

        Ok(())
    }

    #[test]
    fn background_missing_asset() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let menu = project.add_menu(None)?;
        project.menu_mut(menu).ok_or("missing menu")?.background =
            MenuBackground::image(AssetId(99));

        let problems = problems_for(&project);
        assert!(has_error_code(&problems, "missingAsset"));

        Ok(())
    }

    #[test]
    fn background_not_image() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let menu = project.add_menu(None)?;
        let asset = project.add_asset(Path::new("movie.mp4"))?;
        project.menu_mut(menu).ok_or("missing menu")?.background = MenuBackground::image(asset);

        let problems = problems_for(&project);
        assert!(has_error_code(&problems, "missingAsset"));

        Ok(())
    }

    #[test]
    fn background_valid_image() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let menu = project.add_menu(None)?;
        let asset = project.add_asset(Path::new("bg.png"))?;
        project.menu_mut(menu).ok_or("missing menu")?.background = MenuBackground::image(asset);
        project.add_button(menu, "Play".to_string(), None, Link::Stop)?;

        let problems = problems_for(&project);
        assert!(!has_error_code(&problems, "missingAsset"));

        Ok(())
    }

    #[test]
    fn menu_without_buttons_warning() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        project.add_menu(None)?;

        let problems = problems_for(&project);
        assert!(has_warning_code(&problems, "menuWithoutButtons"));

        Ok(())
    }

    #[test]
    fn button_link_not_set_warning() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let menu = project.add_menu(None)?;
        project.add_button(menu, "No link".to_string(), None, Link::NotSet)?;

        let problems = problems_for(&project);
        assert!(has_warning_code(&problems, "buttonLinkNotSet"));

        Ok(())
    }
}
