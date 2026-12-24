//! M6.1301: the menus of a DVD that go into a title set's menus (VTSM), and which title set's.
//!
//! A domain has one video attribute. The VMGM's is the first menu's aspect ratio, as on a disc whose menus are all of
//! one; the menus of the other go into the menus of one title set, each at its own aspect ratio, as Encore puts each
//! aspect ratio's menus into a title set's menus of their own: the 4:3 ones into title set 1's, the 16:9 ones into title
//! set 2's (docs/encore-behavior.md 9.62). How the disc gets there and back is the navigation's
//! ([`disccraft_nav::place_menus`]).

use disccraft_nav::{AsideMenus, Cmd, CompiledNav, DiscMenus, place_menus};
use disccraft_project::{DiscKind, MenuId, Project};

use crate::{DvdError, slideshow_ids};

/// The menus of `nav` (compiled from `project`) where the DVD build puts them.
///
/// # Errors
///
/// When the navigation of the menus in a title set's menus does not fit there ([`place_menus`]).
pub(crate) fn disc_menus(project: &Project, nav: &CompiledNav) -> Result<DiscMenus, DvdError> {
    let first = project.menus_wide();
    let aside: Vec<MenuId> = project
        .menus
        .iter()
        .filter(|(_, menu)| project.menu_wide_on_disc(menu) != first)
        .map(|(id, _)| *id)
        .collect();
    if aside.is_empty() || project.settings.kind != DiscKind::Dvd {
        return Ok(DiscMenus::in_the_vmgm(nav));
    }
    let (vts, remote) = host_title_set(project, nav, !first)?;
    Ok(place_menus(
        project,
        nav,
        AsideMenus {
            menus: &aside,
            vts,
            remote,
        },
    )?)
}

/// The title set whose menus the menus of the other aspect ratio go into (16:9 ones when `wide`), and what the remote's
/// MENU key runs during its titles. As Encore: 4:3 menus in title set 1's menus, 16:9 ones in title set 2's. Encore adds a
/// title set with an empty title for them when the disc has one; DiscCraft then puts them into title set 1's, on purpose
/// (an optimisation: no dummy title on the disc).
fn host_title_set<'a>(
    project: &Project,
    nav: &'a CompiledNav,
    wide: bool,
) -> Result<(u8, &'a [Cmd]), DvdError> {
    // The title sets: the timelines' in `TimelineId` order, then the slideshows' (as `build_titles` makes them).
    let slideshows = slideshow_ids(project);
    let sets = nav.titles.len().saturating_add(slideshows.len());
    let vts: u8 = if wide && sets >= 2 { 2 } else { 1 };
    let index = usize::from(vts).saturating_sub(1);
    let remote = match nav.titles.get(index) {
        Some(title) => &title.menu_remote,
        None => {
            let slideshow = index
                .checked_sub(nav.titles.len())
                .and_then(|at| slideshows.get(at))
                .copied()
                .ok_or_else(|| DvdError::Invalid("a DVD without a title".to_string()))?;
            &nav.slideshows
                .iter()
                .find(|entry| entry.slideshow == slideshow)
                .ok_or_else(|| DvdError::Invalid("missing compiled slideshow".to_string()))?
                .menu_remote
        }
    };
    Ok((vts, remote))
}

#[cfg(test)]
mod tests {
    use crate::h264_cut::TICKS_PER_SECOND;
    use disccraft_project::{DiscKind, Link, Project, Tick};
    use std::error::Error;

    /// The title set whose menus `project`'s menus of the other aspect ratio go into, if any.
    fn host(project: &Project) -> Result<Option<u8>, Box<dyn Error>> {
        let nav = disccraft_nav::compile(project)?;
        let placed = super::disc_menus(project, &nav)?;
        Ok(placed.title_set.map(|set| set.vts))
    }

    /// M6.1301: as Encore, 16:9 menus go into title set 2's menus and 4:3 ones into title set 1's (docs/encore-behavior.md
    /// 9.62); with one title set (Encore adds one with an empty title), into its menus. A slideshow's title set counts.
    /// Menus all of one aspect ratio, and a Blu-ray's, stay where they were.
    #[test]
    fn the_menus_of_the_other_aspect_ratio_go_where_encore_puts_them() -> Result<(), Box<dyn Error>>
    {
        let dir = disccraft_test_support::TempDir::new("aside-menus-host")?;
        let clip = dir.join("clip.m2v");
        let slide = dir.join("slide.png");
        std::fs::write(&clip, b"not read")?;
        std::fs::write(&slide, b"not read")?;
        let mut project = Project::default();
        let video = project.add_asset(&clip)?;
        let first = project.add_timeline(video, Some("First".to_string()))?;
        let four = project.add_menu(Some("Four".to_string()))?;
        let wide = project.add_menu(Some("Wide".to_string()))?;
        for menu in [four, wide] {
            let play = Link::Timeline {
                id: first,
                chapter: 0,
            };
            project.add_button(menu, "Play".to_string(), None, play)?;
        }
        assert_eq!(host(&project)?, None);
        project.menu_mut(wide).ok_or("menu")?.widescreen = true;
        // One title set.
        assert_eq!(host(&project)?, Some(1));
        // Two: the 16:9 menu into the second's menus, a 4:3 one (the first menu 16:9) into the first's.
        project.add_timeline(video, Some("Second".to_string()))?;
        assert_eq!(host(&project)?, Some(2));
        project.menu_mut(four).ok_or("menu")?.widescreen = true;
        project.menu_mut(wide).ok_or("menu")?.widescreen = false;
        assert_eq!(host(&project)?, Some(1));
        // A timeline and a slideshow.
        let mut shows = project.clone();
        shows.menu_mut(four).ok_or("menu")?.widescreen = false;
        shows.menu_mut(wide).ok_or("menu")?.widescreen = true;
        let second = shows.timelines.keys().copied().max().ok_or("timeline")?;
        shows.remove_timeline(second)?;
        let picture = shows.add_asset(&slide)?;
        let show = shows.add_slideshow(Some("Show".to_string()))?;
        shows.add_slide(show, picture, Tick(5 * TICKS_PER_SECOND))?;
        assert_eq!(host(&shows)?, Some(2));
        // A Blu-ray's menus stay where they were.
        project.settings.kind = DiscKind::BluRay;
        assert_eq!(host(&project)?, None);
        Ok(())
    }
}
