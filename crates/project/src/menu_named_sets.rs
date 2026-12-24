//! The project's named menu colour sets, shared (M6.1377, docs/encore-behavior.md 9.58): in Encore a set made with New
//! in the Menu Color Set dialog is the project's, and every menu whose Color Set is that set shows it. Changing it for
//! one menu changes it for all of them, and deleting it puts them on Menu Default. Every DiscCraft menu on one keeps a
//! copy in its `color_set` ([`Menu::own_color_set`], with the set's name in [`Menu::color_set_name`]), so that the
//! screen, the preview and the builds read the menu's `color_set` as before.

use crate::{ColorSet, Menu, MenuId, Project, ProjectError};

/// Whether `menu` is on the named set `name`.
fn on_set(menu: &Menu, name: &str) -> bool {
    menu.named_color_set() == Some(name)
}

impl Project {
    /// After an edit (`before` is the project as it was): a menu named for a set the project does not have keeps its
    /// colours as its own (Custom: a menu pasted or taken from a template of another project); then each named set in
    /// use becomes the set the edit gave it ([`Project::menu_color_sets`]), else the colours the edit gave a menu that
    /// was and is on it (one colour of the set, or the whole set), and every menu on it takes it. Run after every
    /// command.
    pub fn follow_named_color_sets(&mut self, before: &Project) {
        let _ = self.drop_unknown_set_names();
        let mut names: Vec<String> = self
            .menus
            .values()
            .filter_map(|menu| menu.named_color_set().map(str::to_owned))
            .collect();
        names.sort();
        names.dedup();
        for name in names {
            let mut shared = self.menu_color_sets.get(&name).copied();
            if shared == before.menu_color_sets.get(&name).copied() {
                let given = self.menus.values().find_map(|menu| {
                    let old = before.menus.get(&menu.id)?;
                    (on_set(menu, &name) && on_set(old, &name) && menu.color_set != old.color_set)
                        .then_some(menu.color_set)
                        .flatten()
                });
                if given.is_some() {
                    shared = given;
                }
            }
            if let Some(set) = shared {
                self.give_named_color_set(&name, set);
            }
        }
    }

    /// Reads the named sets of a project file's menus: a menu whose set is not in the file, or whose colours are not
    /// the set's, keeps them as its own (Custom), so that no menu looks otherwise. Returns how many menus it took off
    /// a set. Run on every project read.
    pub fn share_named_color_sets(&mut self) -> usize {
        let mut moved = self.drop_unknown_set_names();
        for menu in self.menus.values_mut() {
            let Some(name) = menu.named_color_set() else {
                continue;
            };
            if self.menu_color_sets.get(name).copied() != menu.color_set {
                menu.color_set_name = None;
                moved += 1;
            }
        }
        moved
    }

    /// Takes the set name off each menu that is not on a set of the project's by it (automatic, on Menu Default, or
    /// named for a set the project does not have), and returns how many of those were on a set by their colours.
    fn drop_unknown_set_names(&mut self) -> usize {
        let mut dropped = 0;
        for menu in self.menus.values_mut() {
            let Some(name) = &menu.color_set_name else {
                continue;
            };
            let known = self.menu_color_sets.contains_key(name);
            if !(known && menu.own_color_set && menu.color_set.is_some()) {
                if menu.own_color_set && menu.color_set.is_some() {
                    dropped += 1;
                }
                menu.color_set_name = None;
            }
        }
        dropped
    }

    /// Makes `set` the named set `name` and gives it to every menu on it.
    pub(crate) fn give_named_color_set(&mut self, name: &str, set: ColorSet) {
        if let Some(kept) = self.menu_color_sets.get_mut(name) {
            *kept = set;
        }
        for menu in self.menus.values_mut() {
            if on_set(menu, name) {
                menu.color_set = Some(set);
            }
        }
    }

    /// Puts the menu `menu` (and its pages) on the project's named set `name` (Encore's Color Set list), which `set`
    /// becomes when given: every menu on it changes. An error when there is no such menu or set, or `set` is not one.
    pub fn use_named_color_set(
        &mut self,
        menu: MenuId,
        name: &str,
        set: Option<ColorSet>,
    ) -> Result<(), ProjectError> {
        let name = name.trim();
        if self.menu(menu).is_none() {
            return Err(ProjectError::Invalid(format!(
                "menu {} does not exist",
                menu.0
            )));
        }
        if set.is_some_and(|set| !set.is_valid()) {
            return Err(ProjectError::Invalid(
                "every opacity must be 0 to 100".to_string(),
            ));
        }
        let Some(shared) = set.or_else(|| self.menu_color_sets.get(name).copied()) else {
            return Err(ProjectError::Invalid(format!(
                "there is no colour set \"{name}\""
            )));
        };
        if !self.menu_color_sets.contains_key(name) {
            return Err(ProjectError::Invalid(format!(
                "there is no colour set \"{name}\""
            )));
        }
        for page in self.menu_pages(menu) {
            if let Some(page) = self.menu_mut(page) {
                page.own_color_set = true;
                page.color_set_name = Some(name.to_owned());
                page.color_set = Some(shared);
            }
        }
        self.give_named_color_set(name, shared);
        Ok(())
    }

    /// Takes the named menu colour set out of the project (Encore's Delete in the Menu Color Set dialog). The menus on
    /// it go to the project's Menu Default, as in Encore (M6.1377; when the project has none yet, the colours of the
    /// first of them start it, [`Project::use_menu_default`]).
    pub fn remove_menu_color_set(&mut self, name: &str) -> Result<(), ProjectError> {
        let name = name.trim();
        if self.menu_color_sets.remove(name).is_none() {
            return Err(ProjectError::Invalid(format!(
                "there is no colour set \"{name}\""
            )));
        }
        let on_it: Vec<MenuId> = self
            .menus
            .values()
            .filter(|menu| on_set(menu, name))
            .map(|menu| menu.id)
            .collect();
        for menu in on_it {
            if let Some(found) = self.menu_mut(menu) {
                found.color_set_name = None;
            }
            let _ = self.use_menu_default(menu, None);
        }
        Ok(())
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

    fn colors(project: &Project, menus: &[MenuId]) -> Vec<Option<ColorSet>> {
        menus
            .iter()
            .map(|id| project.menu(*id).and_then(|menu| menu.color_set))
            .collect()
    }

    fn kinds(project: &Project, menus: &[MenuId]) -> Vec<MenuColorSetKind> {
        menus
            .iter()
            .filter_map(|id| Some(project.menu(*id)?.color_set_kind()))
            .collect()
    }

    /// M6.1377: a named set is shared, as in Encore. A menu put on it (its pages with it) takes it; one put on it with
    /// colours, the set saved again, or colours an edit gives one menu on it change it for every menu on it; a menu
    /// of its own or on another set stays; deleting it puts its menus on Menu Default; a menu named for a set the
    /// project does not have keeps its colours as its own.
    #[test]
    fn menus_on_a_named_set_share_it() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let [a, b, own, other] = [
            project.add_menu(None)?,
            project.add_menu(None)?,
            project.add_menu(None)?,
            project.add_menu(None)?,
        ];
        let page = project.add_menu_page(b)?;
        let (red, green, blue, grey) = (
            one_color([255, 0, 0]),
            one_color([0, 255, 0]),
            one_color([0, 0, 255]),
            one_color([90, 90, 90]),
        );
        project.save_menu_color_set("Warm", red)?;
        project.save_menu_color_set("Cool", blue)?;
        project.use_named_color_set(a, "Warm", None)?;
        project.use_named_color_set(b, " Warm ", None)?;
        project.use_named_color_set(other, "Cool", None)?;
        let before = project.clone();
        project.menu_mut(own).ok_or("own")?.color_set = Some(grey);
        project.menu_mut(own).ok_or("own")?.own_color_set = true;
        project.follow_named_color_sets(&before);
        let menus = [a, b, page, own, other];
        assert_eq!(
            kinds(&project, &menus),
            [
                MenuColorSetKind::Named,
                MenuColorSetKind::Named,
                MenuColorSetKind::Named,
                MenuColorSetKind::Custom,
                MenuColorSetKind::Named
            ]
        );
        assert_eq!(
            colors(&project, &menus),
            [Some(red), Some(red), Some(red), Some(grey), Some(blue)]
        );
        // Put on it with colours: the set changes for every menu on it.
        project.use_named_color_set(b, "Warm", Some(green))?;
        assert_eq!(project.menu_color_sets.get("Warm"), Some(&green));
        assert_eq!(
            colors(&project, &menus),
            [
                Some(green),
                Some(green),
                Some(green),
                Some(grey),
                Some(blue)
            ]
        );
        // An edit of one menu's colours (one group, as menu.setColorSet does) is every menu's on it.
        let before = project.clone();
        let mut changed = green;
        changed.groups[1].selected = [1, 2, 3];
        project.menu_mut(page).ok_or("page")?.color_set = Some(changed);
        project.follow_named_color_sets(&before);
        assert_eq!(project.menu_color_sets.get("Warm"), Some(&changed));
        assert_eq!(
            colors(&project, &menus),
            [
                Some(changed),
                Some(changed),
                Some(changed),
                Some(grey),
                Some(blue)
            ]
        );
        // The set saved again under its name.
        let before = project.clone();
        project.save_menu_color_set("Warm", red)?;
        project.follow_named_color_sets(&before);
        assert_eq!(colors(&project, &[a, b, page]), [Some(red); 3]);
        // A set that is not one, or none of that name, changes nothing.
        let mut bad = red;
        bad.normal.opacity = 101;
        assert!(project.use_named_color_set(own, "Warm", Some(bad)).is_err());
        assert!(project.use_named_color_set(own, "Nothing", None).is_err());
        assert!(
            project
                .use_named_color_set(MenuId(999), "Warm", None)
                .is_err()
        );
        assert_eq!(colors(&project, &[own]), [Some(grey)]);
        // Deleted: its menus go to Menu Default, which the first of them starts (the project has none yet).
        project.remove_menu_color_set("Warm")?;
        assert_eq!(project.menu_default_color_set, Some(red));
        assert_eq!(
            kinds(&project, &menus),
            [
                MenuColorSetKind::MenuDefault,
                MenuColorSetKind::MenuDefault,
                MenuColorSetKind::MenuDefault,
                MenuColorSetKind::Custom,
                MenuColorSetKind::Named
            ]
        );
        assert!(project.remove_menu_color_set("Warm").is_err());
        // A menu named for a set the project does not have (pasted from another project) keeps its colours.
        let before = project.clone();
        let menu = project.menu_mut(own).ok_or("own")?;
        menu.color_set_name = Some("Elsewhere".to_owned());
        project.follow_named_color_sets(&before);
        let menu = project.menu(own).ok_or("own")?;
        assert_eq!(
            (menu.color_set_kind(), menu.color_set, &menu.color_set_name),
            (MenuColorSetKind::Custom, Some(grey), &None)
        );
        Ok(())
    }

    /// M6.1377: a project file whose menu names a set it does not have, or one of other colours than the menu's,
    /// is read with the menu's colours its own, so that no menu looks otherwise; one on its set stays on it.
    #[test]
    fn a_file_s_named_sets_are_read_without_changing_a_menu() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let [on, missing, otherwise] = [
            project.add_menu(None)?,
            project.add_menu(None)?,
            project.add_menu(None)?,
        ];
        let (red, blue) = (one_color([255, 0, 0]), one_color([0, 0, 255]));
        project.save_menu_color_set("Warm", red)?;
        for (id, name, set) in [
            (on, "Warm", red),
            (missing, "Gone", red),
            (otherwise, "Warm", blue),
        ] {
            let menu = project.menu_mut(id).ok_or("menu")?;
            menu.color_set = Some(set);
            menu.own_color_set = true;
            menu.color_set_name = Some(name.to_owned());
        }
        assert_eq!(project.share_named_color_sets(), 2);
        assert_eq!(
            kinds(&project, &[on, missing, otherwise]),
            [
                MenuColorSetKind::Named,
                MenuColorSetKind::Custom,
                MenuColorSetKind::Custom
            ]
        );
        assert_eq!(
            colors(&project, &[on, missing, otherwise]),
            [Some(red), Some(red), Some(blue)]
        );
        Ok(())
    }
}
