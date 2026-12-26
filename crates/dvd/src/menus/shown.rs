//! M6.1538: how long a menu is on the screen as its disc plays it, for the preview, whose navigation counts the plays of a
//! moving menu one by one (`crate::preview_model`; a short loop is on the disc several times in a row, [`super::run`]).

use disccraft_project::{DiscKind, Link, Menu, MenuId, MenuLoops, Project};
use disccraft_vm::Registers;

use super::{menu_play_seconds, run_on_disc, still_cells};

/// The times of a menu ([`menu_times`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuTimes {
    /// How long one play is, seconds: then the menu's commands say what comes. `None`: the menu stays until a button is
    /// pressed (a still menu without a duration or an end action, a moving one that is played once and has none).
    pub seconds: Option<f64>,
    /// Where the plays after the first start (its loop point), seconds.
    pub loop_from: f64,
}

/// The times of `menu` on `project`'s disc.
#[must_use]
pub fn menu_times(project: &Project, menu: MenuId) -> MenuTimes {
    let stays = MenuTimes {
        seconds: None,
        loop_from: 0.0,
    };
    let Some(found) = project.menu(menu) else {
        return stays;
    };
    let ends = found.end_action != Link::NotSet;
    if found.is_motion() {
        if !ends && found.effective_loops() == MenuLoops::Once {
            return stays;
        }
        return MenuTimes {
            // In whole pictures, as it is.
            seconds: menu_play_seconds(project, menu).map(|seconds| {
                let (run, rate) = run_on_disc(project, found, seconds);
                // `as` is exact: a play is minutes at most.
                run.one_play() as f64 * f64::from(rate.1) / f64::from(rate.0.max(1))
            }),
            loop_from: found
                .effective_loop_point()
                .map_or(0.0, |point| point.seconds()),
        };
    }
    let seconds = found.duration_seconds.filter(|_| ends).map(|seconds| {
        match project.settings.kind {
            // The cells, each with the tenths of its picture.
            DiscKind::Dvd => {
                let tenths: u32 = still_cells(seconds)
                    .iter()
                    .map(|still| 10 * u32::from(*still) + 4)
                    .sum();
                f64::from(tenths) / 10.0
            }
            // The still time of the playlist, after its one picture.
            DiscKind::BluRay => f64::from(seconds.max(1)),
        }
    });
    MenuTimes { seconds, ..stays }
}

/// What a DVD's counter of a menu's plays (kept in `registers`) is to be when its first program plays again without the
/// menu's pre commands, as a button that leads nowhere makes it: the disc counts the rows of plays, and starts the row over.
pub fn menu_plays_again(project: &Project, menu: &Menu, registers: &mut Registers) {
    let Some(count) = registers
        .gprm
        .get_mut(usize::from(disccraft_nav::MENU_LOOPS_GPRM))
    else {
        return;
    };
    let Some(seconds) = menu_play_seconds(project, menu.id).filter(|_| *count > 0) else {
        return;
    };
    let (run, _) = run_on_disc(project, menu, seconds);
    *count = u16::try_from(run.plays_before(u64::from(*count))).unwrap_or(u16::MAX);
}

#[cfg(test)]
mod tests {
    use super::menu_times;
    use disccraft_project::{DiscKind, Link, Project};

    /// A still menu is shown for its duration when it has an end action: a DVD's cells of up to 254 seconds, each with 0.4 of its
    /// picture, or a Blu-ray's still time.
    #[test]
    fn a_still_menus_time() -> Result<(), Box<dyn std::error::Error>> {
        for (kind, duration, end, seconds) in [
            (DiscKind::Dvd, Some(5), Link::Stop, Some(5.4)),
            (DiscKind::Dvd, Some(600), Link::Stop, Some(600.2)),
            (DiscKind::BluRay, Some(5), Link::Stop, Some(5.0)),
            (DiscKind::Dvd, Some(5), Link::NotSet, None),
            (DiscKind::BluRay, None, Link::Stop, None),
        ] {
            let mut project = Project::default();
            project.settings.kind = kind;
            let menu = project.add_menu(None)?;
            let found = project.menu_mut(menu).ok_or("menu")?;
            found.duration_seconds = duration;
            found.end_action = end;
            assert_eq!(menu_times(&project, menu).seconds, seconds, "{kind:?}");
        }
        Ok(())
    }
}
