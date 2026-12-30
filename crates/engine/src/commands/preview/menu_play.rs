//! M6.1538: how the menu on screen plays in a preview of the project: how long one play of it is and where it starts, as
//! the disc has it. What comes at a play's end is the navigation's (the key `finish`): the next play, or where the menu's
//! end action leads.

use super::{Key, Location, MenuStart, Preview, Registers};
use disccraft_project::{Link, Menu, Project};
use serde_json::{Value, json};

/// The menu on screen.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(super) struct MenuPlay {
    /// Goes up with every play, for the preview's window to tell a new one from the one that goes on.
    number: u64,
    /// The menu's PGCN (0: none is on screen).
    pgcn: u16,
    /// Where in the menu the play starts and ends, seconds; without an end the menu stays.
    from: f64,
    seconds: Option<f64>,
}

impl MenuPlay {
    pub(super) fn state(self) -> Value {
        if self.pgcn == 0 {
            return Value::Null;
        }
        json!({ "play": self.number, "from": self.from, "seconds": self.seconds })
    }
}

/// The menu at `pgcn` of the disc of `project`.
fn menu_at(project: &Project, pgcn: u16) -> Option<&Menu> {
    let index = usize::from(pgcn).checked_sub(1)?;
    project.menus.values().nth(index)
}

/// The key that moves the highlight or presses a button.
pub(super) fn button_key(key: &str) -> Option<Key> {
    Some(match key {
        "up" => Key::Up,
        "down" => Key::Down,
        "left" => Key::Left,
        "right" => Key::Right,
        "enter" => Key::Enter,
        _ => return None,
    })
}

impl Preview {
    /// The preview of the project was opened: its menus' plays are told.
    pub(super) fn follow_menus(&mut self) {
        self.menu_play = Some(MenuPlay::default());
        self.menu_began(None, Some(MenuStart::Entered));
    }

    /// The VM has gone to `location`, with `registers`, after `key` (`None`: by itself); `start`: how its menu began.
    pub(super) fn gone(
        &mut self,
        (location, mut registers): (Location, Registers),
        start: Option<MenuStart>,
        key: Option<&str>,
    ) {
        if self.bluray {
            self.keep_the_blu_rays_resume((location, &mut registers), start, key);
        }
        let before = (self.location, self.registers);
        (self.location, self.registers) = (location, registers);
        let pressed = key.and_then(button_key);
        self.menu_began(pressed.map(|key| (before, key)), start);
    }

    /// M6.1659: what a Resume button goes back to on a Blu-ray, where it differs from a DVD (the VM's), as VLC plays the
    /// disc: the Title key pressed in a menu keeps that menu and its button in place of the title; a title that ends keeps
    /// what was there, and one that a link starts from its beginning (a jump to the title) forgets it. (A link to a later
    /// chapter does not: it plays from an object of its own.) M6.1680: but a timeline or a slideshow whose end, or a
    /// chapter's, calls the menu it goes to plays again from its start, as on the DVD ([`Self::called_by_its_end`]).
    fn keep_the_blu_rays_resume(
        &self,
        (location, registers): (Location, &mut Registers),
        start: Option<MenuStart>,
        key: Option<&str>,
    ) {
        let before = self.location;
        let in_title = |location| match location {
            Location::Title { title, .. } => Some(title),
            _ => None,
        };
        match before {
            Location::Menu { pgcn, button }
                if key == Some("title") && (start.is_some() || location != before) =>
            {
                registers.resume = None;
                registers.resume_menu = Some((pgcn, button));
            }
            Location::Title { .. } if key == Some("title") => registers.resume_menu = None,
            // (M6.1668: also where the DVD's VM goes back to the title after its end action called a menu.)
            Location::Title { title, chapter } if key != Some("menu") => {
                if self.called_by_its_end((title, chapter), location, registers) {
                    // The call takes the place of what the Title key left, as on the disc.
                    registers.resume_menu = None;
                } else {
                    registers.resume = self.registers.resume;
                }
            }
            _ => {}
        }
        if let Location::Title { title, chapter: 1 } = location
            && (key == Some("finish") || in_title(before) != Some(title))
        {
            registers.resume = None;
            registers.resume_menu = None;
        }
    }

    /// M6.1680: whether title `title`, left at chapter `chapter` for the menu at `location` with `registers` (the DVD's VM
    /// called it: Resume goes to the title's start), called the menu on a Blu-ray too: a timeline or a slideshow whose own
    /// end, or a chapter's, goes to a menu that never ends by itself ([`Project::bd_end_calls_menu`]); not an item of a
    /// project playlist, nor a title an override waits for (the playlist and the override go on, by a jump).
    fn called_by_its_end(
        &self,
        (title, chapter): (u8, u16),
        location: Location,
        registers: &Registers,
    ) -> bool {
        let (Location::Menu { .. }, Some(project)) = (location, self.project.as_deref()) else {
            return false;
        };
        let waiting = disccraft_dvd::PLAYLIST_AND_OVERRIDE_GPRMS
            .iter()
            .any(|gprm| self.registers.gprm.get(usize::from(*gprm)) != Some(&0));
        if waiting || registers.resume != Some((title, 1)) {
            return false;
        }
        // The titles as the DVD numbers them: the timelines (the main one first), the slideshows.
        let index = usize::from(title).saturating_sub(1);
        let order = project.dvd_timeline_order();
        let end = match order.get(index) {
            Some(id) => project.timeline(*id).map(|timeline| {
                let from = usize::from(chapter).saturating_sub(1);
                timeline
                    .chapters
                    .iter()
                    .skip(from)
                    .map(|found| &found.end_action)
                    .find(|end| !end.is_not_set())
                    .unwrap_or(&timeline.end_action)
            }),
            None => index
                .checked_sub(order.len())
                .and_then(|show| project.slideshows.values().nth(show))
                .map(|show| &show.end_action),
        };
        end.is_some_and(|link| project.bd_end_calls_menu(link))
    }

    /// The menu now on screen: a new play of it, unless what `pressed` a button (from where, and the key) did leaves the
    /// menu playing on.
    fn menu_began(
        &mut self,
        pressed: Option<((Location, Registers), Key)>,
        start: Option<MenuStart>,
    ) {
        let (Some(mut play), Some(project)) = (self.menu_play, self.project.as_deref()) else {
            return;
        };
        let Location::Menu { pgcn, button } = self.location else {
            play.pgcn = 0;
            self.menu_play = Some(play);
            return;
        };
        if start.is_none() && play.pgcn == pgcn {
            return;
        }
        let Some(menu) = menu_at(project, pgcn) else {
            return;
        };
        let pressed = pressed.and_then(|((location, registers), key)| match location {
            Location::Menu { pgcn, button } => Some((pgcn, button, registers, key)),
            _ => None,
        });
        if let Some((was, from, registers, key)) = pressed {
            let same = was == pgcn;
            if self.bluray {
                // (A button that an arrow runs is the one now highlighted.)
                let number = if key == Key::Enter { from } else { button };
                let leads_nowhere = usize::from(number)
                    .checked_sub(1)
                    .and_then(|index| menu.buttons.get(index))
                    .is_some_and(|button| button.link == Link::NotSet);
                let index = |pgcn: u16| usize::from(pgcn).saturating_sub(1);
                let one_playlist = disccraft_build::menu_page_groups(project)
                    .iter()
                    .any(|group| group.contains(&index(was)) && group.contains(&index(pgcn)));
                // A Blu-ray plays the menu's playlist on: the button's commands do not play one, or turn the page of the
                // menu over it.
                if (same && leads_nowhere) || one_playlist {
                    let loops = usize::from(disccraft_dvd::MENU_LOOPS_GPRM);
                    if let (Some(now), Some(before)) = (
                        self.registers.gprm.get_mut(loops),
                        registers.gprm.get(loops),
                    ) {
                        *now = *before;
                    }
                    play.pgcn = pgcn;
                    self.menu_play = Some(play);
                    return;
                }
            } else if same && matches!(start, Some(MenuStart::Program(_))) {
                disccraft_dvd::menu_plays_again(project, menu, &mut self.registers);
            }
        }
        let times = disccraft_dvd::menu_times(project, menu.id);
        self.menu_play = Some(MenuPlay {
            number: play.number.saturating_add(1),
            pgcn,
            from: match start {
                Some(MenuStart::Program(program)) if program > 1 => times.loop_from,
                _ => 0.0,
            },
            seconds: times.seconds,
        });
    }
}

#[cfg(test)]
mod tests {
    use crate::Session;
    use disccraft_project::{DiscKind, Link, MenuId, MenuLoops, Project, Tick};
    use disccraft_test_support::TempDir;
    use serde_json::{Value, json};
    use std::error::Error;

    /// A second (`seconds` of them) of 16-bit stereo silence at 48 kHz.
    fn silence(seconds: u32) -> Vec<u8> {
        let size = seconds * 192_000;
        let mut wav = b"RIFF".to_vec();
        wav.extend((36 + size).to_le_bytes());
        wav.extend(b"WAVEfmt ");
        for value in [16_u32, 0x0002_0001, 48_000, 192_000, 0x0010_0004] {
            wav.extend(value.to_le_bytes());
        }
        wav.extend(b"data");
        wav.extend(size.to_le_bytes());
        wav.resize(44 + size as usize, 0);
        wav
    }

    /// Menus Still (2 seconds, then Counted), Counted (its sound of 1 second 3 times, then the title, its override Loops),
    /// Loops (12 times 1 second, from its loop point, then Held) and Held (played once, no end action), each with a button to
    /// the title and one that leads nowhere. The title, black, goes back to the last menu.
    fn project(dir: &TempDir, kind: DiscKind) -> Result<(Project, [MenuId; 4]), Box<dyn Error>> {
        let mut project = Project::default();
        project.settings.kind = kind;
        let title = project.add_empty_timeline(Some("Black".to_owned()))?;
        project.timeline_mut(title).ok_or("title")?.end_action = Link::LastMenu;
        let sound = dir.join("sound.wav");
        std::fs::write(&sound, silence(1))?;
        let sound = project.add_asset(&sound)?;
        let mut menus = Vec::new();
        for name in ["Still", "Counted", "Loops", "Held"] {
            menus.push(project.add_menu(Some(name.to_owned()))?);
        }
        let menus: [MenuId; 4] = menus.try_into().map_err(|_| "four menus")?;
        let [still, counted, loops, held] = menus;
        let to_title = Link::Timeline {
            id: title,
            chapter: 0,
        };
        let to_menu = |id| Link::Menu { id, button: None };
        for id in menus {
            let _ = project.add_button(id, "Play".to_owned(), None, to_title.clone())?;
            let _ = project.add_button(id, "Nowhere".to_owned(), None, Link::NotSet)?;
            let menu = project.menu_mut(id).ok_or("menu")?;
            (menu.duration_seconds, menu.end_action) = if id == still {
                (Some(2), to_menu(counted))
            } else if id == counted {
                menu.override_link = Some(to_menu(loops));
                (None, to_title.clone())
            } else if id == loops {
                (Some(1), to_menu(held))
            } else {
                (None, Link::NotSet)
            };
            menu.audio = (id != still).then_some(sound);
            menu.loops = match id {
                // M6.1668: the count is the plays after the first (Encore's).
                id if id == counted => Some(MenuLoops::Times(2)),
                id if id == loops => Some(MenuLoops::Times(11)),
                id if id == held => Some(MenuLoops::Once),
                _ => None,
            };
            menu.loop_point = (id == loops).then_some(Tick(254_016_000_000 / 2));
        }
        project.settings.first_play = to_menu(still);
        Ok((project, menus))
    }

    fn number(state: &Value) -> Option<u64> {
        state.pointer("/menuPlay/play")?.as_u64()
    }

    /// M6.1538: the preview of the project goes where the built disc does when nothing is pressed: from a still menu when its time
    /// is up, a moving one after its plays, over its override, up to the one that stays; and it tells how long each is shown.
    #[test]
    fn a_menus_end_goes_where_the_discs_does() -> Result<(), Box<dyn Error>> {
        for kind in [DiscKind::Dvd, DiscKind::BluRay] {
            let dir = TempDir::new("preview-menu-ends")?;
            let (project, _) = project(&dir, kind)?;
            let mut session = Session::new();
            session.project = project;
            let out = dir.join("out");
            let _ = disccraft_build::build(
                &session.project,
                &disccraft_build::BuildOptions {
                    output: disccraft_build::OutputKind::Folder,
                    path: out.clone(),
                    cache: None,
                    audio_language: None,
                    project_cache: None,
                },
            )?;
            let mut walks = Vec::new();
            for from in [json!({}), json!({ "path": out.to_string_lossy() })] {
                let built = from.get("path").is_some();
                let mut state = session.execute("preview.open", &from)?;
                let (mut places, mut seconds) = (Vec::new(), Vec::new());
                let mut after_next = None;
                for _ in 0..40 {
                    let place = state
                        .pointer("/location/menu/pgcn")
                        .map(|pgcn| format!("menu {pgcn}"))
                        .or_else(|| {
                            Some(format!("title {}", state.pointer("/location/title/title")?))
                        })
                        .ok_or("stopped")?;
                    let play = state.get("menuPlay").ok_or("menuPlay")?;
                    assert_eq!(
                        play.is_null(),
                        built || place.starts_with("title"),
                        "{state}"
                    );
                    if places.last() != Some(&place) {
                        places.push(place);
                        seconds.push(0.0);
                    }
                    let end = play.get("seconds").and_then(Value::as_f64);
                    if let (Some(end), Some(all)) = (end, seconds.last_mut()) {
                        *all += end - play.get("from").and_then(Value::as_f64).ok_or("from")?;
                    }
                    if places.last().is_some_and(|place| place == "menu 4") {
                        assert!(end.is_none(), "it stays");
                        break;
                    }
                    // What comes is told without going there (M6.1684: and what comes after that).
                    let next = session.execute("preview.state", &json!({ "next": "end" }))?;
                    assert_eq!(session.execute("preview.state", &json!({}))?, state);
                    let two =
                        session.execute("preview.state", &json!({ "next": ["end", "end"] }))?;
                    assert_eq!(session.execute("preview.state", &json!({}))?, state);
                    state = session.execute("preview.key", &json!({ "key": "finish" }))?;
                    assert_eq!(next.get("menuPlay"), state.get("menuPlay"));
                    assert_eq!(next.get("location"), state.get("location"));
                    if let Some(told) = after_next.replace(two) {
                        assert_eq!(told.get("menuPlay"), state.get("menuPlay"), "{places:?}");
                        assert_eq!(told.get("location"), state.get("location"), "{places:?}");
                    }
                }
                if !built {
                    let still = if kind == DiscKind::Dvd { 2.4 } else { 2.0 };
                    for (found, wanted) in seconds.iter().zip([still, 3.0, 0.0, 6.5, 0.0]) {
                        assert!((found - wanted).abs() < 0.1, "{seconds:?}");
                    }
                }
                walks.push(places);
            }
            assert_eq!(
                walks[0],
                ["menu 1", "menu 2", "title 1", "menu 3", "menu 4"]
            );
            assert_eq!(walks[0], walks[1], "{kind:?}");
        }
        Ok(())
    }

    /// M6.1538: another button highlighted does not start the menu's time again. One that leads nowhere does on a DVD (the menu
    /// starts over, and with it the plays of its row), and leaves a Blu-ray's menu playing on; a link to the menu itself starts it
    /// on both.
    #[test]
    fn keys_that_start_a_menu_again() -> Result<(), Box<dyn Error>> {
        for kind in [DiscKind::Dvd, DiscKind::BluRay] {
            let dir = TempDir::new("preview-menu-keys")?;
            let (mut project, [_, counted, ..]) = project(&dir, kind)?;
            let to_itself = Link::Menu {
                id: counted,
                button: None,
            };
            let _ = project.add_button(counted, "Itself".to_owned(), None, to_itself)?;
            let mut session = Session::new();
            session.project = project;
            // Pressed in its second play: how many plays come before it is left.
            for (key, starts, left) in [
                (None, false, 1),
                (Some("down"), false, 1),
                (
                    Some("2"),
                    kind == DiscKind::Dvd,
                    if kind == DiscKind::Dvd { 2 } else { 1 },
                ),
                (Some("3"), true, 2),
            ] {
                let _ = session.execute("preview.open", &json!({ "menu": 2 }))?;
                let mut state = session.execute("preview.key", &json!({ "key": "finish" }))?;
                let before = number(&state).ok_or("no play")?;
                if let Some(key) = key {
                    state = session.execute("preview.key", &json!({ "key": key }))?;
                }
                let now = number(&state).ok_or("no play")?;
                assert_eq!(now > before, starts, "{kind:?} {key:?}");
                let mut more = 0;
                loop {
                    state = session.execute("preview.key", &json!({ "key": "finish" }))?;
                    if number(&state).is_none() {
                        break;
                    }
                    more += 1;
                    assert!(more < 9, "{kind:?} {key:?}");
                }
                assert_eq!(more, left, "{kind:?} {key:?}");
            }
        }
        Ok(())
    }

    /// M6.1670: on a DVD, Return to Last Menu (the remote's Menu key over a title, and an end action) comes back to the
    /// menu with the button that was pressed in it, as Encore CS6's disc and preview do (docs/encore-behavior.md
    /// 9.154); the built disc too. A Blu-ray's comes back with the menu's own button, as Encore's disc did.
    #[test]
    fn the_last_menu_comes_back_with_its_button() -> Result<(), Box<dyn Error>> {
        for kind in [DiscKind::Dvd, DiscKind::BluRay] {
            let dir = TempDir::new("preview-last-menu-button")?;
            let mut project = Project::default();
            project.settings.kind = kind;
            let menu = project.add_menu(Some("Main".to_owned()))?;
            for name in ["A", "B", "C"] {
                let title = project.add_empty_timeline(Some(name.to_owned()))?;
                let timeline = project.timeline_mut(title).ok_or("title")?;
                (timeline.end_action, timeline.menu_remote) = (Link::LastMenu, Link::LastMenu);
                let play = Link::Timeline {
                    id: title,
                    chapter: 0,
                };
                let _ = project.add_button(menu, name.to_owned(), None, play)?;
            }
            project.settings.first_play = Link::Menu {
                id: menu,
                button: None,
            };
            let mut session = Session::new();
            session.project = project;
            let out = dir.join("out");
            let mut froms = vec![json!({})];
            if kind == DiscKind::Dvd {
                let _ = disccraft_build::build(
                    &session.project,
                    &disccraft_build::BuildOptions {
                        output: disccraft_build::OutputKind::Folder,
                        path: out.clone(),
                        cache: None,
                        audio_language: None,
                        project_cache: None,
                    },
                )?;
                froms.push(json!({ "path": out.to_string_lossy() }));
            }
            for from in froms {
                let mut shown = Vec::new();
                let state = session.execute("preview.open", &from)?;
                shown.push(state.pointer("/location/menu/button").cloned());
                for keys in [["2", "menu"], ["3", "finish"]] {
                    let mut state = Value::Null;
                    for key in keys {
                        state = session.execute("preview.key", &json!({ "key": key }))?;
                    }
                    shown.push(state.pointer("/location/menu/button").cloned());
                }
                let kept = kind == DiscKind::Dvd;
                let buttons = if kept { [1, 2, 3] } else { [1, 1, 1] };
                assert_eq!(
                    shown,
                    buttons.map(|button| Some(json!(button))),
                    "{kind:?} {from}"
                );
            }
        }
        Ok(())
    }
}
