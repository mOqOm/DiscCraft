//! M6.1301: where a DVD's menus go when they are not all of one aspect ratio.
//!
//! A domain has one video attribute, so the VMGM's menus are all of one aspect ratio. Encore puts each aspect
//! ratio's menus into a title set's menus (VTSM) of their own, and goes there from the VMGM through PGCs that jump
//! (docs/encore-behavior.md 9.62). DiscCraft keeps the menus of the first menu's aspect ratio in the VMGM, as on a disc
//! whose menus are all of one, and puts the others into the menus of one title set:
//!
//! - Each of them keeps its VMGM PGC number, as a PGC without cells (a "door") that asks for it in GPRM11 and jumps to
//!   the title set's root menu (`JumpSS VTSM`). So whatever leads to it (the first play, a title's end, the MENU and
//!   TITLE keys, the last menu, hidden PGCs) does as before.
//! - The title set's root menu (its VTSM PGC 1) links to the menu GPRM11 asks for, and otherwise does what the remote's
//!   MENU key does during the set's title (its menu remote), or goes back to it (RSM). The menu clears GPRM11.
//! - A command of the menus that the title set's menus cannot run goes through the VMGM: a link to a VMGM PGC
//!   (`LinkPGCN`) jumps there (`JumpSS VMGM`), and a title (`JumpTT`, the VMGM's and the first play's alone) is played
//!   by a hidden VMGM PGC. A link to one of the set's own menus links to it there.

use std::collections::BTreeMap;

use disccraft_project::{MenuId, Project};

use crate::cmd::{self, Cmd};
use crate::compile::{
    CompiledNav, HiddenKind, HiddenPgc, MAX_PGC_COMMANDS, MAX_VTGM_PGCN, MenuNav, NavError,
};

/// GPRM11: the menu (its VTSM PGCN) a door asks the title set's root menu for; 0 when none.
const GPRM_DOOR: u8 = 11;

/// The root menu's type (a title set's root menu, the remote's MENU key during its titles).
const ROOT_MENU: u8 = 3;

/// Where the menus of the other aspect ratio than the first menu's go: the menus, and the title set and the menu
/// remote of its titles.
#[derive(Clone, Copy, Debug)]
pub struct AsideMenus<'a> {
    /// The menus, in `MenuId` order.
    pub menus: &'a [MenuId],
    /// The title set (VTSN) whose menus they are.
    pub vts: u8,
    /// What the remote's MENU key runs during the set's titles ([`crate::TitleNav::menu_remote`]); empty when it
    /// goes nowhere.
    pub remote: &'a [Cmd],
}

/// One of the VMGM's menu PGCs (the first PGCs, one per menu in `MenuId` order).
#[derive(Clone, Debug, PartialEq)]
pub enum VmgmMenu {
    /// The menu, with its cells in `VIDEO_TS.VOB`.
    Own(MenuNav),
    /// A PGC without cells that goes to the menu in the title set's menus.
    Door {
        /// The menu.
        menu: MenuId,
        /// Its VMGM PGCN.
        pgcn: u16,
        /// GPRM11, then `JumpSS VTSM` to the title set's root menu.
        pre: Vec<Cmd>,
        /// Whether it is the title menu (the remote's TITLE key).
        title_menu: bool,
    },
}

/// The menus of a title set's menus (VTSM).
#[derive(Clone, Debug, PartialEq)]
pub struct TitleSetMenus {
    /// The title set (VTSN).
    pub vts: u8,
    /// The pre commands of its root menu's entry PGC (VTSM PGCN 1).
    pub root: Vec<Cmd>,
    /// The menus, in `MenuId` order, as VTSM PGCN 2 on ([`MenuNav::pgcn`] is the VTSM's).
    pub menus: Vec<MenuNav>,
}

/// A DVD's menus where they go on the disc.
#[derive(Clone, Debug, PartialEq)]
pub struct DiscMenus {
    /// The VMGM's menu PGCs, one per menu in `MenuId` order.
    pub vmgm: Vec<VmgmMenu>,
    /// The hidden VMGM PGCs after them: the compiled ones, then those the title set's menus play titles through.
    pub hidden: Vec<HiddenPgc>,
    /// The menus in a title set's menus; `None` when every menu is in the VMGM.
    pub title_set: Option<TitleSetMenus>,
}

impl DiscMenus {
    /// Every menu in the VMGM, as the compiled navigation has them.
    #[must_use]
    pub fn in_the_vmgm(nav: &CompiledNav) -> Self {
        Self {
            vmgm: nav.menus.iter().cloned().map(VmgmMenu::Own).collect(),
            hidden: nav.hidden.clone(),
            title_set: None,
        }
    }

    /// Where `menu` is: `None` for the VMGM, else the title set and its VTSM PGCN there.
    #[must_use]
    pub fn place_of(&self, menu: MenuId) -> Option<(u8, u16)> {
        let set = self.title_set.as_ref()?;
        set.menus
            .iter()
            .find(|found| found.menu == menu)
            .map(|found| (set.vts, found.pgcn))
    }
}

/// The menus of `nav` (compiled from `project`) where they go on a DVD: those of `aside` in the menus of its title
/// set, the others in the VMGM.
///
/// # Errors
///
/// When the VMGM has no room for the PGCs the title set's menus play titles through, the root menu more commands than
/// a PGC has, or a menu a command the title set's menus cannot run.
pub fn place_menus(
    project: &Project,
    nav: &CompiledNav,
    aside: AsideMenus<'_>,
) -> Result<DiscMenus, NavError> {
    if aside.menus.is_empty() {
        return Ok(DiscMenus::in_the_vmgm(nav));
    }
    // The VTSM PGCN of each of the menus, by its VMGM PGCN.
    let mut there = BTreeMap::new();
    for menu in &nav.menus {
        if aside.menus.contains(&menu.menu) {
            let pgcn = u16::try_from(there.len().saturating_add(2))
                .map_err(|_| NavError::Invalid("too many menus".to_string()))?;
            there.insert(menu.pgcn, pgcn);
        }
    }
    if there.len() != aside.menus.len()
        || !aside.menus.iter().all(|id| project.menus.contains_key(id))
    {
        return Err(NavError::Invalid(
            "a menu of the other aspect ratio does not exist".to_string(),
        ));
    }
    let mut placing = Placing {
        there: &there,
        hidden: nav.hidden.clone(),
        titles: BTreeMap::new(),
        next: nav
            .hidden
            .iter()
            .map(|hidden| hidden.pgcn)
            .chain(nav.menus.iter().map(|menu| menu.pgcn))
            .max()
            .unwrap_or(0),
    };

    let mut vmgm = Vec::with_capacity(nav.menus.len());
    let mut menus = Vec::with_capacity(there.len());
    for menu in &nav.menus {
        let Some(&pgcn) = there.get(&menu.pgcn) else {
            vmgm.push(VmgmMenu::Own(menu.clone()));
            continue;
        };
        vmgm.push(VmgmMenu::Door {
            menu: menu.menu,
            pgcn: menu.pgcn,
            pre: vec![
                cmd::set_gprm(GPRM_DOOR, pgcn),
                cmd::jump_ss_vtsm(aside.vts, 1, ROOT_MENU),
            ],
            title_menu: menu.title_menu,
        });
        let mut pre = placing.commands(&menu.pre)?;
        // The hop is over.
        pre.push(cmd::set_gprm(GPRM_DOOR, 0));
        menus.push(MenuNav {
            menu: menu.menu,
            pgcn,
            pre,
            buttons: placing.commands(&menu.buttons)?,
            post: placing.commands(&menu.post)?,
            title_menu: false,
            prohibited_ops: menu.prohibited_ops,
        });
    }

    let mut root: Vec<Cmd> = there
        .values()
        .map(|&pgcn| cmd::if_eq_link_pgcn(GPRM_DOOR, pgcn, pgcn))
        .collect();
    if aside.remote.is_empty() {
        // The MENU key during the set's titles, which have no menu remote: back to the title.
        root.push(cmd::rsm());
    } else {
        root.extend(placing.commands(aside.remote)?);
    }
    if root.len() > MAX_PGC_COMMANDS {
        return Err(NavError::Unsupported(format!(
            "{} menus of the other aspect ratio than the first menu's are more than a DVD's title set menus go to",
            there.len()
        )));
    }

    Ok(DiscMenus {
        vmgm,
        hidden: placing.hidden,
        title_set: Some(TitleSetMenus {
            vts: aside.vts,
            root,
            menus,
        }),
    })
}

/// The commands of menus that go into a title set's menus, made into ones they can run there.
struct Placing<'a> {
    /// The VTSM PGCN of each of the set's menus, by its VMGM PGCN.
    there: &'a BTreeMap<u16, u16>,
    /// The hidden VMGM PGCs.
    hidden: Vec<HiddenPgc>,
    /// The hidden VMGM PGC that plays each title.
    titles: BTreeMap<u8, u16>,
    /// The last VMGM PGCN.
    next: u16,
}

impl Placing<'_> {
    /// `commands` as the title set's menus run them.
    fn commands(&mut self, commands: &[Cmd]) -> Result<Vec<Cmd>, NavError> {
        commands
            .iter()
            .map(|command| self.command(command))
            .collect()
    }

    /// `command` as the title set's menus run it.
    fn command(&mut self, command: &Cmd) -> Result<Cmd, NavError> {
        if let Some(pgcn) = cmd::link_pgcn_target(command) {
            return Ok(match self.there.get(&pgcn) {
                Some(&own) => cmd::link_pgcn(own),
                None => cmd::jump_ss_vmgm_pgcn(pgcn),
            });
        }
        if let Some(title) = cmd::jump_tt_target(command) {
            let pgcn = self.title(title)?;
            return Ok(cmd::jump_ss_vmgm_pgcn(pgcn));
        }
        if cmd::is_vmgm_only(command) {
            return Err(NavError::Unsupported(format!(
                "a menu of the other aspect ratio has a command its title set's menus cannot run ({command:02x?})"
            )));
        }
        Ok(*command)
    }

    /// The hidden VMGM PGC that plays `title` from its start.
    fn title(&mut self, title: u8) -> Result<u16, NavError> {
        if let Some(&pgcn) = self.titles.get(&title) {
            return Ok(pgcn);
        }
        let pgcn = self
            .next
            .checked_add(1)
            .filter(|pgcn| usize::from(*pgcn) <= MAX_VTGM_PGCN)
            .ok_or_else(|| NavError::Unsupported("too many VMGM PGCs".to_string()))?;
        self.next = pgcn;
        self.hidden.push(HiddenPgc {
            kind: HiddenKind::TitleFromTitleSetMenu { title },
            pgcn,
            pre: vec![cmd::jump_tt(title)],
        });
        self.titles.insert(title, pgcn);
        Ok(pgcn)
    }
}

#[cfg(test)]
mod tests {
    use super::{AsideMenus, DiscMenus, VmgmMenu, place_menus};
    use crate::cmd;
    use crate::compile::{HiddenKind, compile};
    use disccraft_project::{Link, Project};

    /// M6.1301: a 16:9 menu after a 4:3 one goes into title set 1's menus: its VMGM PGC asks for it in GPRM11 and jumps
    /// to the root menu, which links to it, or runs the menu remote; its commands link within the set's menus, jump to
    /// the VMGM's PGCs, and play titles through hidden VMGM PGCs.
    #[test]
    fn a_menu_of_the_other_aspect_ratio_goes_into_a_title_sets_menus()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::default();
        let asset = project.add_asset(std::path::Path::new("movie.mp4"))?;
        let timeline = project.add_timeline(asset, None)?;
        let four = project.add_menu(None)?;
        let wide = project.add_menu(None)?;
        let play = Link::Timeline {
            id: timeline,
            chapter: 0,
        };
        let to = |id| Link::Menu { id, button: None };
        project.add_button(four, "Wide".to_string(), None, to(wide))?;
        project.add_button(wide, "Play".to_string(), None, play)?;
        project.add_button(wide, "Four".to_string(), None, to(four))?;
        project.add_button(wide, "Self".to_string(), None, to(wide))?;
        project.menu_mut(wide).ok_or("menu")?.widescreen = true;
        project.settings.first_play = to(wide);
        let nav = compile(&project)?;
        let remote = [cmd::jump_ss_vmgm_pgcn(1)];
        let placed = place_menus(
            &project,
            &nav,
            AsideMenus {
                menus: &[wide],
                vts: 1,
                remote: &remote,
            },
        )?;

        // The VMGM: the 4:3 menu, the door, the hidden PGCs and the one that plays title 1.
        assert!(matches!(placed.vmgm.first(), Some(VmgmMenu::Own(menu)) if menu.menu == four));
        let Some(VmgmMenu::Door { pgcn, pre, .. }) = placed.vmgm.get(1) else {
            return Err("no door".into());
        };
        assert_eq!(*pgcn, 2);
        assert_eq!(
            *pre,
            [cmd::set_gprm(11, 2), cmd::jump_ss_vtsm(1, 1, 3)].to_vec()
        );
        let entry = placed.hidden.last().ok_or("no hidden PGC")?;
        assert_eq!(entry.kind, HiddenKind::TitleFromTitleSetMenu { title: 1 });
        assert_eq!(entry.pre, [cmd::jump_tt(1)]);
        assert_eq!(placed.hidden.len(), nav.hidden.len() + 1);

        let set = placed.title_set.as_ref().ok_or("no title set menus")?;
        assert_eq!(
            set.root,
            [cmd::if_eq_link_pgcn(11, 2, 2), cmd::jump_ss_vmgm_pgcn(1)]
        );
        let menu = set.menus.first().ok_or("no menu")?;
        assert_eq!(menu.pgcn, 2);
        assert_eq!(
            menu.buttons,
            [
                cmd::jump_ss_vmgm_pgcn(entry.pgcn),
                cmd::jump_ss_vmgm_pgcn(1),
                cmd::link_pgcn(2)
            ]
        );
        // The last menu is its VMGM PGC; GPRM11 is cleared.
        assert!(menu.pre.contains(&cmd::set_gprm(2, 2)));
        assert_eq!(menu.pre.last(), Some(&cmd::set_gprm(11, 0)));
        assert_eq!(placed.place_of(wide), Some((1, 2)));
        assert_eq!(placed.place_of(four), None);

        // Without a menu remote the root menu goes back to the title.
        let placed = place_menus(
            &project,
            &nav,
            AsideMenus {
                menus: &[wide],
                vts: 1,
                remote: &[],
            },
        )?;
        let set = placed.title_set.ok_or("no title set menus")?;
        assert_eq!(set.root, [cmd::if_eq_link_pgcn(11, 2, 2), cmd::rsm()]);
        // No menus aside: the compiled navigation as it is.
        let none = place_menus(
            &project,
            &nav,
            AsideMenus {
                menus: &[],
                vts: 1,
                remote: &remote,
            },
        )?;
        assert_eq!(none, DiscMenus::in_the_vmgm(&nav));
        Ok(())
    }
}
