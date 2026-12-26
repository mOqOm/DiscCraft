//! Encore's menu pages (メニュー ▸ 新規ページを追加): a menu can have later pages, each an empty menu of its own
//! with the first page's look and settings. A page is a menu of the project (the build makes one menu PGC per
//! page, and links reach a page like any menu); [`crate::Menu::page_of`] ties it to its first page, which is the
//! one the project lists show.

use std::collections::BTreeMap;

use crate::ids::MenuId;
use crate::io::ProjectError;
use crate::menu::Menu;
use crate::model::{DiscKind, Project};

/// The most pages a menu's composition has on a Blu-ray: an IG has up to 255 pages, page 0 turns to the others, and each
/// page names a palette of its own (ids up to 254, M10.28). Encore's 9-page menu has 9 palettes (GitHub issue #13).
pub const MAX_COMPOSED_PAGES: usize = 254;
/// The most buttons a page of a composition has (its button's index + 1 is kept in a byte).
pub const MAX_COMPOSED_BUTTONS: usize = crate::menu::MOST_MENU_BUTTONS;

impl Project {
    /// The first page of `menu`: itself, unless it is a later page.
    pub fn menu_root(&self, menu: MenuId) -> MenuId {
        self.menu(menu)
            .and_then(|found| found.page_of)
            .filter(|root| self.menus.contains_key(root))
            .unwrap_or(menu)
    }

    /// Whether `menu` is a later page of another menu (the lists show only first pages).
    pub fn is_menu_page(&self, menu: MenuId) -> bool {
        self.menu_root(menu) != menu
    }

    /// The pop-up menu the remote's Pop-up Menu key opens over `timeline` on a Blu-ray disc (M6.579): its "Set
    /// Pop-up Menu", else (as before) its remote menu when that is a pop-up menu. Only a menu set as a Blu-ray pop-up
    /// menu that has buttons pops up.
    pub fn timeline_popup(&self, timeline: &crate::Timeline) -> Option<MenuId> {
        self.timeline_popup_chosen(timeline)
            .and_then(|id| self.pops_up(id))
    }

    /// M6.1533: the menu `timeline` chooses to pop up ([`Self::timeline_popup`]), whether it pops up or not (a menu
    /// that is not set as a pop-up menu, or has no buttons).
    pub(crate) fn timeline_popup_chosen(&self, timeline: &crate::Timeline) -> Option<MenuId> {
        // Its own names the pop-up by any page (the first page is meant); the remote menu names the page it shows.
        match (&timeline.popup_menu, &timeline.menu_remote) {
            (crate::Link::Menu { id, .. }, _) => Some(self.menu_root(*id)),
            (crate::Link::NotSet, crate::Link::Menu { id, .. }) => Some(*id),
            _ => None,
        }
    }

    /// M6.1533: whether `menu` (any of its pages) has a button: a pop-up menu without one does not pop up.
    pub(crate) fn menu_has_buttons(&self, menu: MenuId) -> bool {
        self.menu_pages(menu).iter().any(|page| {
            self.menu(*page)
                .is_some_and(|menu| !menu.buttons.is_empty())
        })
    }

    /// The pop-up menu the remote's Pop-up Menu key opens over `slideshow` on a Blu-ray disc: its remote menu, when
    /// that is a menu set as a Blu-ray pop-up menu that has buttons, as a timeline's without a pop-up menu of its own.
    pub fn slideshow_popup(&self, slideshow: &crate::Slideshow) -> Option<MenuId> {
        match slideshow.menu_remote {
            crate::Link::Menu { id, .. } => self.pops_up(id),
            _ => None,
        }
    }

    /// M6.1304: the menus that are set as a Blu-ray pop-up menu (their first pages), which a DVD has no such thing for:
    /// its build makes them ordinary menus, and no title opens one over itself. Encore warns of them, among the
    /// features a DVD does not support, when a DVD build starts (docs/encore-behavior.md 9.10).
    pub fn popups_a_dvd_lacks(&self) -> Vec<MenuId> {
        if self.settings.kind != DiscKind::Dvd {
            return Vec::new();
        }
        self.menus
            .values()
            .filter(|menu| menu.popup && menu.page_of.is_none())
            .map(|menu| menu.id)
            .collect()
    }

    /// The menu `id`, when it is set as a Blu-ray pop-up menu and has buttons.
    fn pops_up(&self, id: MenuId) -> Option<MenuId> {
        let has_buttons = self.menu_has_buttons(id);
        self.menus
            .get(&id)
            .filter(|menu| menu.popup && has_buttons)
            .map(|_| id)
    }

    /// M6.1298: whether a button on the menu `menu` belongs to (any of its pages: one colour set for them all, M6.1267)
    /// is in the third highlight group, which DiscCraft had before as Encore has two ([`crate::HIGHLIGHT_GROUPS`]):
    /// such a menu keeps it, to pick and to colour; any other offers groups 1 and 2.
    pub fn uses_third_highlight_group(&self, menu: MenuId) -> bool {
        self.menu_pages(menu).iter().any(|page| {
            self.menu(*page).is_some_and(|found| {
                found
                    .buttons
                    .iter()
                    .any(|button| button.highlight_group > crate::HIGHLIGHT_GROUPS)
            })
        })
    }

    /// The highlight groups a button of the menu `menu` picks from: Encore's 2, or 3 on a menu that has a button in the
    /// third ([`Project::uses_third_highlight_group`]).
    pub fn highlight_groups(&self, menu: MenuId) -> u8 {
        if self.uses_third_highlight_group(menu) {
            3
        } else {
            crate::HIGHLIGHT_GROUPS
        }
    }

    /// The pages of the menu `menu` belongs to, the first page first.
    pub fn menu_pages(&self, menu: MenuId) -> Vec<MenuId> {
        let root = self.menu_root(menu);
        std::iter::once(root)
            .chain(
                self.menus
                    .iter()
                    .filter(|(id, found)| **id != root && found.page_of == Some(root))
                    .map(|(id, _)| *id),
            )
            .collect()
    }

    /// Which of the project's menus (by their index in the project's order) a Blu-ray holds as the pages of one menu, with
    /// one clip that they all play over (M10.26): each group's menus, its first page first. Empty for a DVD.
    #[must_use]
    pub fn composed_pages(&self) -> Vec<Vec<usize>> {
        if self.settings.kind != DiscKind::BluRay {
            return Vec::new();
        }
        let ids: Vec<MenuId> = self.menus.keys().copied().collect();
        let index_of = |id: MenuId| ids.iter().position(|known| *known == id);
        let mut groups = Vec::new();
        for (index, menu) in self.menus.values().enumerate() {
            if self.is_menu_page(menu.id) {
                continue;
            }
            let pages = self.menu_pages(menu.id);
            if pages.len() < 2 {
                continue;
            }
            let menus: Vec<&Menu> = pages.iter().filter_map(|id| self.menu(*id)).collect();
            let indices: Vec<usize> = pages.iter().filter_map(|id| index_of(*id)).collect();
            if menus.len() != pages.len()
                || indices.len() != pages.len()
                || indices.first() != Some(&index)
                || !shares_background(&menus)
            {
                continue;
            }
            groups.push(indices);
        }
        groups
    }

    /// Sets a setting of the menu `menu` (`of` is where it is) to `value`, and that of its other pages that had the
    /// same: Encore's pages are one menu with one set of properties (docs/encore-behavior.md 9.34), and pages that
    /// differ in their sound or their play are no longer one menu on a Blu-ray disc (M6.898). `false`: no such menu.
    pub fn set_on_pages<T: Clone + PartialEq>(
        &mut self,
        menu: MenuId,
        value: &T,
        of: impl Fn(&mut Menu) -> &mut T,
    ) -> bool {
        let Some(before) = self.menu_mut(menu).map(|found| of(found).clone()) else {
            return false;
        };
        for page in self.menu_pages(menu) {
            let setting = self.menu_mut(page).map(&of);
            if let Some(setting) = setting.filter(|setting| **setting == before) {
                setting.clone_from(value);
            }
        }
        true
    }

    /// Gives every page of each menu the same menu-wide settings ([`MenuWide`]), and returns how many pages changed. A
    /// project from before M6.1267 kept them on each page, and its pages may differ (Encore has one of each for a
    /// menu, docs/encore-behavior.md 9.51): the colour set is the first page's; Automatically Route Buttons stays on only
    /// when every page had it on, and when it goes off, the buttons of the pages that had it on lose the routes they
    /// kept from before (unused while it was on), so that they still follow the layout and every page's arrows go
    /// where they went. Run on every project read.
    pub fn share_menu_settings(&mut self) -> usize {
        let mut changed = 0;
        for (root, pages) in self.page_groups() {
            let all: Vec<MenuId> = std::iter::once(root).chain(pages).collect();
            let Some(first) = self.menu(root).map(MenuWide::of) else {
                continue;
            };
            let auto_route = all
                .iter()
                .filter_map(|page| self.menu(*page))
                .all(|menu| menu.auto_route);
            let wide = MenuWide {
                auto_route,
                ..first
            };
            for page in &all {
                let Some(menu) = self.menu_mut(*page) else {
                    continue;
                };
                if MenuWide::of(menu) == wide {
                    continue;
                }
                if menu.auto_route && !wide.auto_route {
                    for button in &mut menu.buttons {
                        button.routes = None;
                    }
                }
                wide.give(menu);
                changed += 1;
            }
        }
        changed
    }

    /// After an edit (`before` is the project as it was): the pages of a menu that no longer agree on a menu-wide
    /// setting ([`MenuWide`]) all take those of the page that was changed or added (a PSD taken in as a page, whose
    /// colours join the menu's), the first such page when several were, else those of the first page (M6.1267:
    /// Encore's Color Set and Automatically Route Buttons are the menu's, whichever page shows).
    pub fn follow_menu_settings(&mut self, before: &Project) {
        for (root, pages) in self.page_groups() {
            let all: Vec<MenuId> = std::iter::once(root).chain(pages).collect();
            let wides: Vec<Option<MenuWide>> = all
                .iter()
                .map(|page| self.menu(*page).map(MenuWide::of))
                .collect();
            if wides.windows(2).all(|pair| pair[0] == pair[1]) {
                continue;
            }
            let changed = all.iter().zip(&wides).find_map(|(page, wide)| {
                let wide = wide.as_ref()?;
                let old = before.menu(*page).map(MenuWide::of);
                (old.as_ref() != Some(wide)).then(|| wide.clone())
            });
            let Some(source) = changed.or_else(|| wides.first().cloned().flatten()) else {
                continue;
            };
            for page in &all {
                if let Some(menu) = self.menu_mut(*page) {
                    source.give(menu);
                }
            }
        }
    }

    /// Each menu that has later pages, with those pages (in the project's order).
    fn page_groups(&self) -> Vec<(MenuId, Vec<MenuId>)> {
        let mut groups: BTreeMap<MenuId, Vec<MenuId>> = BTreeMap::new();
        for menu in self.menus.values() {
            if let Some(root) = menu.page_of.filter(|root| self.menus.contains_key(root))
                && root != menu.id
            {
                groups.entry(root).or_default().push(menu.id);
            }
        }
        groups.into_iter().collect()
    }

    /// The page number of `menu`, counted from 0 as Encore does (0 for the first page).
    pub fn menu_page_number(&self, menu: MenuId) -> usize {
        self.menu_pages(menu)
            .iter()
            .position(|page| *page == menu)
            .unwrap_or(0)
    }

    /// Adds a page to the menu `menu` belongs to (Encore's 新規ページを追加): an empty menu (no buttons, texts or
    /// pictures) with the first page's background and settings. Returns the new page.
    pub fn add_menu_page(&mut self, menu: MenuId) -> Result<MenuId, ProjectError> {
        let root = self.menu_root(menu);
        let first = self
            .menu(root)
            .cloned()
            .ok_or_else(|| ProjectError::Invalid("menu does not exist".to_string()))?;
        let id = self.add_menu(Some(first.name.clone()))?;
        let page = self
            .menu_mut(id)
            .ok_or_else(|| ProjectError::Invalid("menu does not exist".to_string()))?;
        *page = Menu {
            id,
            buttons: Vec::new(),
            texts: Vec::new(),
            graphics: Vec::new(),
            default_button: 0,
            page_of: Some(root),
            // A page of a PSD shown by page shows only the layers its pages share (M10.27).
            psd_page: first.psd_page.map(|_| crate::menu::NO_PSD_PAGE),
            ..first
        };
        Ok(id)
    }
}

/// The settings Encore has once for a menu, whichever of its pages shows (docs/encore-behavior.md 9.51), which every
/// page of a DiscCraft menu has alike (M6.1267, [`Project::follow_menu_settings`]): the colour set (its own, the
/// automatic one made of the highlight colour and the PSD's layer colours, [`Menu::color_set_or_default`], the
/// project's Menu Default, M6.1275, or one of its named sets, M6.1377) and Automatically Route Buttons. The end action
/// and the override stay each page's (a page that goes on by itself, M6.898).
#[derive(Clone, PartialEq)]
struct MenuWide {
    color_set: Option<crate::ColorSet>,
    own_color_set: bool,
    color_set_name: Option<String>,
    highlight_color: [u8; 3],
    subpicture_colors: [Option<[u8; 3]>; 3],
    second_subpicture_colors: [Option<[u8; 3]>; 3],
    subpicture_opacities: [Option<u8>; 3],
    second_subpicture_opacities: [Option<u8>; 3],
    auto_route: bool,
}

impl MenuWide {
    fn of(menu: &Menu) -> Self {
        Self {
            color_set: menu.color_set,
            own_color_set: menu.own_color_set,
            color_set_name: menu.color_set_name.clone(),
            highlight_color: menu.highlight_color,
            subpicture_colors: menu.subpicture_colors,
            second_subpicture_colors: menu.second_subpicture_colors,
            subpicture_opacities: menu.subpicture_opacities,
            second_subpicture_opacities: menu.second_subpicture_opacities,
            auto_route: menu.auto_route,
        }
    }

    fn give(&self, menu: &mut Menu) {
        menu.color_set = self.color_set;
        menu.own_color_set = self.own_color_set;
        menu.color_set_name.clone_from(&self.color_set_name);
        menu.highlight_color = self.highlight_color;
        menu.subpicture_colors = self.subpicture_colors;
        menu.second_subpicture_colors = self.second_subpicture_colors;
        menu.subpicture_opacities = self.subpicture_opacities;
        menu.second_subpicture_opacities = self.second_subpicture_opacities;
        menu.auto_route = self.auto_route;
    }
}

/// Whether `pages` (the first page first) can be one composition: always-on menus with buttons that share the
/// first page's background, sound and play, and few enough.
fn shares_background(pages: &[&Menu]) -> bool {
    let Some(first) = pages.first() else {
        return false;
    };
    if pages.len() > MAX_COMPOSED_PAGES {
        return false;
    }
    let same = |page: &&Menu| {
        !page.popup
            && !page.animate_buttons
            && !page.buttons.is_empty()
            && page.buttons.len() <= MAX_COMPOSED_BUTTONS
            && page.background == first.background
            && page.audio == first.audio
            && page.duration_seconds == first.duration_seconds
            && page.loops == first.loops
            && page.loop_point == first.loop_point
            && page.widescreen == first.widescreen
            && page.is_motion() == first.is_motion()
            // The composition ends as its first page: a page with an end action of its own is a menu of its own
            // (M6.898: that action was left out).
            && (page.end_action == crate::Link::NotSet
                || (&page.end_action, &page.override_link)
                    == (&first.end_action, &first.override_link))
    };
    pages.iter().all(same)
}

#[cfg(test)]
mod tests {
    use crate::{Link, MenuBackground, MenuLoops, Project};

    /// M6.1304: a DVD project names its pop-up menus (by their first pages), which its DVD has none of; a Blu-ray's
    /// are none of a DVD's concern.
    #[test]
    fn a_dvd_names_the_popup_menus_it_lacks() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::default();
        project.settings.kind = crate::DiscKind::Dvd;
        let main = project.add_menu(None)?;
        let popup = project.add_menu(None)?;
        assert!(project.popups_a_dvd_lacks().is_empty());
        let page = project.add_menu_page(popup)?;
        for id in [popup, page] {
            project.menu_mut(id).ok_or("missing menu")?.popup = true;
        }
        assert_eq!(project.popups_a_dvd_lacks(), [popup]);
        assert!(!project.popups_a_dvd_lacks().contains(&main));
        project.settings.kind = crate::DiscKind::BluRay;
        assert!(project.popups_a_dvd_lacks().is_empty());
        Ok(())
    }

    /// M6.1298: a menu offers Encore's two highlight groups; one with a button in the third (made before), on any of
    /// its pages, keeps it for all its pages; another menu does not.
    #[test]
    fn only_a_menu_with_a_button_in_group_three_keeps_it() -> Result<(), Box<dyn std::error::Error>>
    {
        let mut project = Project::default();
        let main = project.add_menu(None)?;
        let page = project.add_menu_page(main)?;
        let other = project.add_menu(None)?;
        for menu in [main, page, other] {
            let _ = project.add_button(menu, "A".to_owned(), None, Link::Stop)?;
        }
        let groups =
            |project: &Project| [main, page, other].map(|menu| project.highlight_groups(menu));
        assert_eq!(groups(&project), [2, 2, 2]);
        project
            .menu_mut(page)
            .and_then(|menu| menu.buttons.first_mut())
            .ok_or("button")?
            .highlight_group = 3;
        assert_eq!(groups(&project), [3, 3, 2]);
        assert!(
            project.uses_third_highlight_group(main) && !project.uses_third_highlight_group(other)
        );
        Ok(())
    }

    /// M6.898: a setting goes to the pages that have it as the page it is set on, whichever page that is; a page that
    /// was given its own keeps it.
    #[test]
    fn a_setting_goes_to_the_pages_that_had_the_same() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::default();
        let main = project.add_menu(None)?;
        let second = project.add_menu_page(main)?;
        let third = project.add_menu_page(main)?;
        let other = project.add_menu(None)?;
        let loops = |project: &Project| -> Vec<Option<MenuLoops>> {
            [main, second, third, other]
                .iter()
                .filter_map(|id| Some(project.menu(*id)?.loops))
                .collect()
        };
        let (once, forever) = (Some(MenuLoops::Once), Some(MenuLoops::Forever));
        assert!(project.set_on_pages(second, &once, |menu| &mut menu.loops));
        assert_eq!(loops(&project), [once, once, once, None]);
        project.menu_mut(third).ok_or("page")?.loops = None;
        assert!(project.set_on_pages(main, &forever, |menu| &mut menu.loops));
        assert_eq!(loops(&project), [forever, forever, None, None]);
        assert!(!project.set_on_pages(crate::MenuId(99), &once, |menu| &mut menu.loops));
        Ok(())
    }

    #[test]
    fn a_page_is_an_empty_menu_with_the_first_pages_look() -> Result<(), Box<dyn std::error::Error>>
    {
        let mut project = Project::default();
        let main = project.add_menu(Some("Main".to_owned()))?;
        let _ = project.add_button(main, "Play".to_owned(), None, Link::Stop)?;
        if let Some(menu) = project.menu_mut(main) {
            menu.background = MenuBackground::Color { color: [0, 0, 80] };
            menu.end_action = Link::Stop;
        }
        let page = project.add_menu_page(main)?;
        let second = project.add_menu_page(page)?;

        let first = project.menu(page).ok_or("missing page")?;
        assert!(first.buttons.is_empty());
        assert_eq!(
            first.background,
            MenuBackground::Color { color: [0, 0, 80] }
        );
        assert_eq!(first.end_action, Link::Stop);
        assert_eq!(project.menu_pages(second), [main, page, second]);
        assert_eq!(project.menu_page_number(main), 0);
        assert_eq!(project.menu_page_number(second), 2);
        assert!(project.is_menu_page(page));
        assert!(!project.is_menu_page(main));

        // Removing the menu removes its pages.
        project.remove_menu(main)?;
        assert!(project.menus.is_empty());
        Ok(())
    }

    /// M6.898: pages are one composition when only the first has an end action, and menus of their own when a later one
    /// ends otherwise.
    #[test]
    fn a_page_that_ends_otherwise_is_a_menu_of_its_own() -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::default();
        project.settings.kind = crate::DiscKind::BluRay;
        let first = project.add_menu(None)?;
        let second = project.add_menu_page(first)?;
        for page in [first, second] {
            let _ = project.add_button(page, "Play".to_owned(), None, Link::Stop)?;
        }
        let mut groups_with = |first_end: Link, second_end: Link| -> Option<usize> {
            project.menu_mut(first)?.end_action = first_end;
            project.menu_mut(second)?.end_action = second_end;
            Some(project.composed_pages().len())
        };
        assert_eq!(groups_with(Link::NotSet, Link::NotSet), Some(1));
        assert_eq!(groups_with(Link::Stop, Link::NotSet), Some(1));
        assert_eq!(groups_with(Link::Stop, Link::Stop), Some(1));
        assert_eq!(groups_with(Link::NotSet, Link::Stop), Some(0));
        Ok(())
    }

    /// A colour set of one colour for every group.
    fn one_color_set(color: [u8; 3]) -> crate::ColorSet {
        crate::ColorSet {
            groups: [crate::HighlightGroup::new(color, [255, 255, 255]); 3],
            normal: crate::NormalColor::default(),
            normal_more: None,
        }
    }

    /// M6.1267: a project whose pages differ in their colour set or routing (saved before) opens with one for the menu,
    /// as Encore has: the first page's colour set; the routing by hand when a page had it, the pages that routed
    /// automatically keeping their automatic arrows. The other settings, the end action among them, stay each page's.
    #[test]
    fn a_project_read_gives_its_pages_one_colour_set_and_routing()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::default();
        let main = project.add_menu(Some("Main".to_owned()))?;
        let second = project.add_menu_page(main)?;
        let third = project.add_menu_page(main)?;
        let other = project.add_menu(Some("Other".to_owned()))?;
        for page in [main, second] {
            let _ = project.add_button(page, "Play".to_owned(), None, Link::Stop)?;
        }
        let red = one_color_set([255, 0, 0]);
        {
            let page = project.menu_mut(second).ok_or("page")?;
            page.color_set = Some(red);
            page.highlight_color = [255, 0, 0];
            page.auto_route = false;
            page.buttons[0].routes = Some([0, 1, 0, 1]);
            page.end_action = Link::Stop;
        }
        // Routes kept from before on a page that routes automatically: unused.
        project.menu_mut(main).ok_or("page")?.buttons[0].routes = Some([1, 1, 1, 1]);
        project.menu_mut(third).ok_or("page")?.highlight_color = [0, 0, 255];
        // A PSD's layer colours, found page by page before (the automatic colour set's groups).
        project.menu_mut(main).ok_or("page")?.subpicture_colors = [Some([200, 0, 0]), None, None];
        project.menu_mut(third).ok_or("page")?.subpicture_colors = [Some([0, 200, 0]), None, None];
        project.menu_mut(other).ok_or("menu")?.auto_route = false;
        let first = project.menu(main).ok_or("menu")?.clone();

        let read = crate::from_json(&crate::to_json(&project)?)?;
        for page in [main, second, third] {
            let menu = read.menu(page).ok_or("page")?;
            assert_eq!(menu.color_set, first.color_set);
            assert_eq!(menu.highlight_color, first.highlight_color);
            assert_eq!(menu.subpicture_colors, [Some([200, 0, 0]), None, None]);
            assert_eq!(menu.color_set_or_default(), first.color_set_or_default());
            assert!(!menu.auto_route);
        }
        // The first page's arrows still follow its layout; the second page's routes by hand stay.
        assert_eq!(read.menu(main).ok_or("page")?.buttons[0].routes, None);
        assert_eq!(
            read.menu(second).ok_or("page")?.buttons[0].routes,
            Some([0, 1, 0, 1])
        );
        // Each page's own end action, and a menu of its own, keep theirs.
        assert_eq!(read.menu(second).ok_or("page")?.end_action, Link::Stop);
        assert_eq!(read.menu(main).ok_or("page")?.end_action, Link::NotSet);
        assert!(!read.menu(other).ok_or("menu")?.auto_route);
        // Nothing is left to share.
        let mut again = read.clone();
        assert_eq!(again.share_menu_settings(), 0);
        assert_eq!(again, read);

        // Pages that all route automatically keep it, and their routes kept from before.
        project.menu_mut(second).ok_or("page")?.auto_route = true;
        let read = crate::from_json(&crate::to_json(&project)?)?;
        let menu = read.menu(main).ok_or("page")?;
        assert!(menu.auto_route);
        assert_eq!(menu.buttons[0].routes, Some([1, 1, 1, 1]));
        Ok(())
    }

    /// M6.1267: an edit of a page's colour set or routing is the whole menu's (the page that was changed wins, whichever
    /// it is); a page added takes the menu's.
    #[test]
    fn the_page_that_was_changed_gives_its_colours_and_routing_to_the_menu()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::default();
        let main = project.add_menu(None)?;
        let second = project.add_menu_page(main)?;
        let other = project.add_menu(None)?;
        let green = one_color_set([0, 255, 0]);

        let before = project.clone();
        {
            let page = project.menu_mut(second).ok_or("page")?;
            page.color_set = Some(green);
            page.auto_route = false;
        }
        project.follow_menu_settings(&before);
        for page in [main, second] {
            let menu = project.menu(page).ok_or("page")?;
            assert_eq!(menu.color_set, Some(green));
            assert!(!menu.auto_route);
        }
        let menu = project.menu(other).ok_or("menu")?;
        assert_eq!((menu.color_set, menu.auto_route), (None, true));

        // The first page changed: the same the other way.
        let before = project.clone();
        project.menu_mut(main).ok_or("page")?.highlight_color = [1, 2, 3];
        project.follow_menu_settings(&before);
        assert_eq!(
            project.menu(second).ok_or("page")?.highlight_color,
            [1, 2, 3]
        );

        // A page added with colours that join the menu's (a PSD taken in as a page) gives them to every page.
        let before = project.clone();
        let third = project.add_menu_page(main)?;
        project
            .menu_mut(third)
            .ok_or("page")?
            .second_subpicture_colors = [Some([0, 0, 200]), None, None];
        project.follow_menu_settings(&before);
        for page in [main, second, third] {
            let menu = project.menu(page).ok_or("page")?;
            assert_eq!(
                (menu.color_set, menu.highlight_color, menu.auto_route),
                (Some(green), [1, 2, 3], false)
            );
            assert_eq!(
                menu.second_subpicture_colors,
                [Some([0, 0, 200]), None, None]
            );
        }
        Ok(())
    }
}
