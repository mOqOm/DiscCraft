//! The project's one Menu Default colour set (M6.1275, docs/encore-behavior.md 9.56 and 9.58): in Encore the menus
//! whose Color Set is Menu Default share one set of the project, and changing it for one of them changes it for all.
//! Every DiscCraft menu on it keeps a copy in its `color_set` (a set of a menu's own is marked
//! [`Menu::own_color_set`]), so that the screen, the preview and the builds read the menu's `color_set` as before, and a
//! project whose coloured menus are all on Menu Default is a file 0.1.0-alpha.29 reads as it was.

use crate::{ColorSet, Menu, MenuColorSetKind, MenuId, Project};

/// Whether `menu` is on Menu Default.
fn on_menu_default(menu: &Menu) -> bool {
    menu.color_set_kind() == MenuColorSetKind::MenuDefault
}

impl Project {
    /// After an edit (`before` is the project as it was): the Menu Default the edit set
    /// ([`Project::menu_default_color_set`]), else the colours it gave a menu that was and is on Menu Default (one
    /// colour of the set, or the whole set), become every such menu's. Colours an edit gave an automatic menu without
    /// choosing the kind (one colour at a time, a Blu-ray disc's menu taken in) are the menu's own, unless they are the
    /// Menu Default's. Run after every command.
    pub fn follow_menu_default(&mut self, before: &Project) {
        let shared = self.menu_default_color_set;
        for menu in self.menus.values_mut() {
            if menu.color_set.is_none() {
                menu.own_color_set = false;
            } else if !menu.own_color_set
                && menu.color_set != shared
                && before
                    .menus
                    .get(&menu.id)
                    .is_some_and(|old| old.color_set.is_none())
            {
                menu.own_color_set = true;
            }
        }
        let mut shared = self.menu_default_color_set;
        if shared == before.menu_default_color_set {
            let given = self.menus.values().find_map(|menu| {
                let old = before.menus.get(&menu.id)?;
                (on_menu_default(menu) && on_menu_default(old) && menu.color_set != old.color_set)
                    .then_some(menu.color_set)
                    .flatten()
            });
            if given.is_some() {
                shared = given;
            }
        }
        self.give_menu_default(shared);
    }

    /// Reads the Menu Default of a project file, and returns how many menus it took off it. In a file from before
    /// M6.1275 each menu on Menu Default had a set of its own. When those differ, the set most of them have (a menu
    /// with pages counted once; of sets as common, the first menu's) becomes the project's, and a menu with other
    /// colours keeps them as its own set (Custom), so that no menu looks otherwise. The file's Menu Default (which it
    /// has only when no menu is on it) stays. Run on every project read.
    pub fn share_menu_default(&mut self) -> usize {
        let mut counts: Vec<(ColorSet, usize)> = Vec::new();
        for menu in self.menus.values() {
            if !on_menu_default(menu) || self.is_menu_page(menu.id) {
                continue;
            }
            let Some(set) = menu.color_set else {
                continue;
            };
            match counts.iter_mut().find(|(known, _)| *known == set) {
                Some((_, count)) => *count = count.saturating_add(1),
                None => counts.push((set, 1)),
            }
        }
        let common = counts
            .iter()
            .fold(None::<&(ColorSet, usize)>, |best, entry| match best {
                Some(best) if best.1 >= entry.1 => Some(best),
                _ => Some(entry),
            })
            .map(|(set, _)| *set);
        let mut moved = 0;
        for menu in self.menus.values_mut() {
            if menu.color_set.is_none() {
                menu.own_color_set = false;
            } else if on_menu_default(menu) && common.is_some() && menu.color_set != common {
                menu.own_color_set = true;
                moved += 1;
            }
        }
        self.give_menu_default(common.or(self.menu_default_color_set));
        moved
    }

    /// Makes `shared` (else the colours of the first menu on it) the project's Menu Default and gives it to every menu
    /// on it.
    fn give_menu_default(&mut self, shared: Option<ColorSet>) {
        let shared = shared.or_else(|| {
            self.menus
                .values()
                .find(|menu| on_menu_default(menu))
                .and_then(|menu| menu.color_set)
        });
        self.menu_default_color_set = shared;
        let Some(set) = shared else {
            return;
        };
        for menu in self.menus.values_mut() {
            if on_menu_default(menu) {
                menu.color_set = Some(set);
            }
        }
    }

    /// Puts the menu `menu` (and its pages) on the project's Menu Default, which `set` becomes when given (every menu on
    /// it changes). Without `set` and without a Menu Default yet, the menu's colours start it. `false`: no such menu.
    pub fn use_menu_default(&mut self, menu: MenuId, set: Option<ColorSet>) -> bool {
        let Some(found) = self.menu(menu) else {
            return false;
        };
        let shared = set
            .or(self.menu_default_color_set)
            .unwrap_or_else(|| found.color_set_or_default());
        for page in self.menu_pages(menu) {
            if let Some(page) = self.menu_mut(page) {
                page.own_color_set = false;
                page.color_set_name = None;
                page.color_set = Some(shared);
            }
        }
        self.give_menu_default(Some(shared));
        true
    }

    /// Whether a project file carries [`Project::menu_default_color_set`]: only when no menu is on it, since the menus
    /// on it have it otherwise (so that such a project still opens in alpha.29).
    pub(crate) fn writes_menu_default(&self) -> bool {
        self.menu_default_color_set.is_some() && !self.menus.values().any(on_menu_default)
    }
}

#[cfg(test)]
mod tests {
    use crate::{ColorSet, HighlightGroup, MenuColorSetKind, MenuId, NormalColor, Project};
    use std::error::Error;

    /// A colour set of one colour for every group.
    fn one_color(color: [u8; 3]) -> ColorSet {
        ColorSet {
            groups: [HighlightGroup::new(color, color); 3],
            normal: NormalColor::default(),
            normal_more: None,
        }
    }

    fn kinds(project: &Project, menus: &[MenuId]) -> Vec<MenuColorSetKind> {
        menus
            .iter()
            .filter_map(|id| Some(project.menu(*id)?.color_set_kind()))
            .collect()
    }

    /// M6.1275: Menu Default is one set of the project. A menu put on it takes the project's; one put on it with
    /// colours changes it for every menu on it; colours an edit gives one menu on it go to all of them; a menu of its
    /// own or automatic stays as it is.
    #[test]
    fn menus_on_menu_default_share_one_set() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let [a, b, own, automatic] = [
            project.add_menu(None)?,
            project.add_menu(None)?,
            project.add_menu(None)?,
            project.add_menu(None)?,
        ];
        let page = project.add_menu_page(b)?;
        let (red, green, blue) = (
            one_color([255, 0, 0]),
            one_color([0, 255, 0]),
            one_color([0, 0, 255]),
        );
        // The first menu on it starts the Menu Default with its colours (the automatic ones here).
        let shown = project.menu(a).ok_or("a")?.color_set_or_default();
        assert!(project.use_menu_default(a, None));
        assert_eq!(project.menu_default_color_set, Some(shown));
        assert!(!project.writes_menu_default(), "the menu on it has it");
        // Colours given to an automatic menu without the kind are its own.
        let before = project.clone();
        project.menu_mut(own).ok_or("own")?.color_set = Some(blue);
        project.follow_menu_default(&before);
        // The next takes the project's, its pages with it.
        assert!(project.use_menu_default(b, Some(red)));
        let menus = [a, b, page, own, automatic];
        assert_eq!(
            kinds(&project, &menus),
            [
                MenuColorSetKind::MenuDefault,
                MenuColorSetKind::MenuDefault,
                MenuColorSetKind::MenuDefault,
                MenuColorSetKind::Custom,
                MenuColorSetKind::Automatic
            ]
        );
        for id in [a, b, page] {
            assert_eq!(project.menu(id).ok_or("menu")?.color_set, Some(red));
        }
        // An edit of one menu's colours (one group, as menu.setColorSet does) is every menu's on it.
        let before = project.clone();
        let menu = project.menu_mut(page).ok_or("page")?;
        let mut set = menu.color_set_or_default();
        set.groups[1] = HighlightGroup::new([0, 255, 0], [0, 255, 0]);
        menu.color_set = Some(set);
        project.follow_menu_default(&before);
        assert_eq!(project.menu_default_color_set, Some(set));
        for id in [a, b, page] {
            assert_eq!(project.menu(id).ok_or("menu")?.color_set, Some(set));
        }
        // The project's set changed directly goes to all; the own and the automatic menu stay.
        let before = project.clone();
        project.menu_default_color_set = Some(green);
        project.follow_menu_default(&before);
        for id in [a, b, page] {
            assert_eq!(project.menu(id).ok_or("menu")?.color_set, Some(green));
        }
        assert_eq!(project.menu(own).ok_or("own")?.color_set, Some(blue));
        assert_eq!(project.menu(automatic).ok_or("automatic")?.color_set, None);
        // The Menu Default stays when no menu uses it any more, and a file carries it then.
        let before = project.clone();
        for id in [a, b, page] {
            project.menu_mut(id).ok_or("menu")?.color_set = None;
        }
        project.follow_menu_default(&before);
        assert_eq!(project.menu_default_color_set, Some(green));
        assert!(project.writes_menu_default());
        // Colours given to an automatic menu that are the Menu Default's put it on it.
        let before = project.clone();
        project.menu_mut(a).ok_or("a")?.color_set = Some(green);
        project.follow_menu_default(&before);
        assert_eq!(kinds(&project, &[a]), [MenuColorSetKind::MenuDefault]);
        Ok(())
    }

    /// M6.1275: a project from before, whose menus each kept their own Menu Default: the set most menus have (a menu
    /// with pages counted once) becomes the project's and those menus use it; the others keep their colours as their
    /// own; automatic menus stay automatic. Colours all alike all stay on it; none, and the project has no Menu
    /// Default unless the file keeps one.
    #[test]
    fn a_file_from_before_shares_the_set_most_menus_have() -> Result<(), Box<dyn Error>> {
        let (red, blue) = (one_color([255, 0, 0]), one_color([0, 0, 255]));
        let mut project = Project::default();
        let paged = project.add_menu(None)?;
        let page = project.add_menu_page(paged)?;
        let [first, second, third, automatic] = [
            project.add_menu(None)?,
            project.add_menu(None)?,
            project.add_menu(None)?,
            project.add_menu(None)?,
        ];
        for (id, set) in [
            (paged, red),
            (page, red),
            (first, blue),
            (second, red),
            (third, blue),
        ] {
            project.menu_mut(id).ok_or("menu")?.color_set = Some(set);
        }
        let mut read = project.clone();
        // Blue twice, red twice (the paged menu once): the first menu's of those as common, red.
        assert_eq!(read.share_menu_default(), 2);
        assert_eq!(read.menu_default_color_set, Some(red));
        assert_eq!(
            kinds(&read, &[paged, page, first, second, third, automatic]),
            [
                MenuColorSetKind::MenuDefault,
                MenuColorSetKind::MenuDefault,
                MenuColorSetKind::Custom,
                MenuColorSetKind::MenuDefault,
                MenuColorSetKind::Custom,
                MenuColorSetKind::Automatic,
            ]
        );
        for id in [paged, page, first, second, third, automatic] {
            assert_eq!(
                read.menu(id).ok_or("menu")?.color_set,
                project.menu(id).ok_or("menu")?.color_set,
                "no menu looks otherwise"
            );
        }
        // Read again: already shared.
        let again = read.clone();
        assert_eq!(read.share_menu_default(), 0);
        assert_eq!(read, again);

        // All alike: all stay on it, the set theirs.
        let mut alike = project.clone();
        for id in [first, third] {
            alike.menu_mut(id).ok_or("menu")?.color_set = Some(red);
        }
        assert_eq!(alike.share_menu_default(), 0);
        assert_eq!(alike.menu_default_color_set, Some(red));
        assert_eq!(
            kinds(&alike, &[paged, page, first, second, third, automatic])
                .iter()
                .filter(|kind| **kind == MenuColorSetKind::MenuDefault)
                .count(),
            5
        );
        // All automatic: no Menu Default, unless the file keeps one no menu uses.
        let mut plain = Project::default();
        let _ = plain.add_menu(None)?;
        assert_eq!(plain.share_menu_default(), 0);
        assert_eq!(plain.menu_default_color_set, None);
        plain.menu_default_color_set = Some(blue);
        assert_eq!(plain.share_menu_default(), 0);
        assert_eq!(plain.menu_default_color_set, Some(blue));
        Ok(())
    }
}
