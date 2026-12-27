//! The "Specify Link" dialog (Encore's リンクの指定…, Ctrl+L): the project's targets as a grouped list, the chosen
//! link, OK / Cancel. It sets the selected buttons' links, or the selected object's end action. As in Encore, a
//! button's, an end action's, an override's and the first play's link also choose the audio and subtitle tracks to
//! switch to (M6.1256 for the end actions and overrides), and so do the Title button's, a Menu Remote's and a new item
//! of a playlist (M6.1262: a playlist's ▶ ▸ Specify Link… adds one).

use crate::app::{DiscCraftApp, Selection};
use crate::flowchart::{NodeId, Port, command_for_port, port_streams};
use crate::i18n::{tl, tlf};
use crate::menu_editor::{link_label, link_targets};
use crate::widgets::CraftTips as _;
use crate::widgets::CraftWidgets as _;
use craft_ui::sections::DialogRole;
use disccraft_project::{Link, MenuId};
use egui::Ui;
use serde_json::json;

/// What the dialog sets.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LinkTarget {
    /// The links of these buttons of a menu.
    Buttons(MenuId, Vec<usize>),
    /// The end action of a node (timeline, slideshow, playlist, chapter playlist or menu).
    EndAction(NodeId),
    /// Any one link field (its ▶ ▸ Specify Link…).
    Port(Port),
}

/// The open dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct LinkDialog {
    pub(crate) target: LinkTarget,
    /// The link chosen so far.
    pub(crate) chosen: Link,
    /// The audio track the link selects (for the fields that select one: [`port_streams`]).
    pub(crate) audio: Option<u8>,
    /// The subtitle the link selects (as `audio`).
    pub(crate) subtitle: disccraft_project::SubtitleDefault,
    /// What the filter box above the list keeps (M6.525; the link fields' lists have one too).
    pub(crate) filter: String,
    /// M6.1270: the rows of the combined sheet the dialog was opened from, which all take its link.
    pub(crate) combined: Option<crate::combined::Combined>,
}

impl DiscCraftApp {
    /// What Ctrl+L would set for the current selection, the link it starts from, and the audio and subtitle it
    /// selects.
    pub(crate) fn link_dialog_target(
        &self,
    ) -> Option<(
        LinkTarget,
        Link,
        Option<u8>,
        disccraft_project::SubtitleDefault,
    )> {
        let project = &self.session.project;
        if let Some(menu) = self.edit_menu_target()
            && !self.selected_buttons.is_empty()
        {
            let mut buttons = self.selected_buttons.clone();
            buttons.sort_unstable();
            buttons.dedup();
            let primary = self
                .primary_button()
                .and_then(|index| project.menu(menu)?.buttons.get(index));
            let current = primary
                .map(|button| button.link.clone())
                .unwrap_or(Link::NotSet);
            let audio = primary.and_then(|button| button.audio);
            let subtitle = primary.map(|button| button.subtitle).unwrap_or_default();
            return Some((LinkTarget::Buttons(menu, buttons), current, audio, subtitle));
        }
        let (node, current) = match self.selection {
            Selection::Timeline(id) => (
                NodeId::Timeline(id),
                project.timeline(id)?.end_action.clone(),
            ),
            Selection::Slideshow(id) => (
                NodeId::Slideshow(id),
                project.slideshow(id)?.end_action.clone(),
            ),
            Selection::Playlist(id) => (
                NodeId::Playlist(id),
                project.playlist(id)?.end_action.clone(),
            ),
            Selection::ChapterPlaylist(id) => (
                NodeId::ChapterPlaylist(id),
                project.chapter_playlist(id)?.end_action.clone(),
            ),
            Selection::Menu(id) => (NodeId::Menu(id), project.menu(id)?.end_action.clone()),
            Selection::Asset(_) | Selection::Folder(_) | Selection::None => return None,
        };
        let streams = port_streams(project, &Port::EndAction(node)).unwrap_or_default();
        Some((
            LinkTarget::EndAction(node),
            current,
            streams.audio,
            streams.subtitle,
        ))
    }

    /// Opens the dialog for one link field (the ▶ menu's Specify Link…), starting from its current link.
    pub(crate) fn open_link_dialog_for(&mut self, port: Port, current: &Link) {
        let streams = port_streams(&self.session.project, &port).unwrap_or_default();
        self.link_dialog = Some(LinkDialog {
            target: LinkTarget::Port(port),
            chosen: current.clone(),
            audio: streams.audio,
            subtitle: streams.subtitle,
            filter: String::new(),
            combined: self.combined.clone(),
        });
    }

    /// Opens the dialog for the current selection (nothing happens when there is nothing to link).
    pub(crate) fn open_link_dialog(&mut self) {
        if let Some((target, chosen, audio, subtitle)) = self.link_dialog_target() {
            self.link_dialog = Some(LinkDialog {
                target,
                chosen,
                audio,
                subtitle,
                filter: String::new(),
                combined: None,
            });
        } else {
            self.status = tl!("Select a button or an item with an end action first").to_string();
        }
    }

    /// Draws the dialog while it is open.
    pub(crate) fn link_window(&mut self, ui: &mut Ui) {
        let Some(mut state) = self.link_dialog.clone() else {
            return;
        };
        let is_button = matches!(
            state.target,
            LinkTarget::Buttons(..) | LinkTarget::Port(Port::Button { .. })
        );
        let targets = dialog_targets(&self.session.project, &state.target);
        // M6.1567: what the field does not take is listed grey, with why, and Enter in the filter passes it by.
        let port = dialog_port(&state.target);
        let refused = |link: &Link| {
            port.as_ref()
                .and_then(|port| crate::properties::link_not_for(port, link))
        };
        // Encore's dialog offers the tracks for a button, an end action, an override, the first play, the Title button,
        // a Menu Remote and a playlist's items (not for DiscCraft's own If Not Allowed).
        let selects_streams = is_button
            || dialog_port(&state.target)
                .is_some_and(|port| port_streams(&self.session.project, &port).is_some());
        let project = self.session.project.clone();
        let answer = crate::widgets::dialog("link_dialog", tl!("Specify Link"))
            .button(tl!("OK"), DialogRole::Accept)
            .button(tl!("Cancel"), DialogRole::Cancel)
            .show(ui, |ui| {
                ui.set_width(420.0);
                let what = match &state.target {
                    LinkTarget::Buttons(_, buttons) if buttons.len() > 1 => {
                        tlf!("Link of {n} buttons", n = buttons.len())
                    }
                    LinkTarget::Buttons(..) | LinkTarget::Port(Port::Button { .. }) => {
                        tl!("Link of the button").to_string()
                    }
                    LinkTarget::EndAction(_) | LinkTarget::Port(Port::EndAction(_)) => {
                        tl!("End action").to_string()
                    }
                    LinkTarget::Port(_) => tl!("This link").to_string(),
                };
                ui.label(what);
                // M6.525: a filter box, as in the link fields' lists: typing narrows the list, Enter takes the first
                // target left (once something is typed).
                let edit = crate::widgets::Text::singleline(&mut state.filter)
                    .label(tl!("Filter"))
                    .hint_text(tl!("Filter"))
                    .desired_width(f32::INFINITY)
                    .show(ui);
                if edit.submitted()
                    && let Some((_, link)) = first_kept(&targets, &state.filter, &refused)
                {
                    state.chosen = link.clone();
                }
                egui::ScrollArea::vertical()
                    .max_height(320.0)
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        link_list(ui, &targets, &state.filter, &mut state.chosen, &refused)
                    });
                ui.add_space(crate::theme::GAP);
                ui.horizontal(|ui| {
                    ui.label(tl!("Link:"));
                    ui.strong(link_label(&project, &state.chosen));
                });
                if selects_streams {
                    // Encore のダイアログの「オーディオ」「字幕」: 飛ぶときに選ぶトラック。
                    if let Some(audio) = crate::properties::audio_choice_row(
                        ui,
                        tl!("Audio:"),
                        "link_dialog_audio",
                        state.audio,
                    ) {
                        state.audio = audio;
                    }
                    if let Some(subtitle) = crate::properties::subtitle_choice_row(
                        ui,
                        tl!("Subtitle:"),
                        "link_dialog_subtitle",
                        state.subtitle,
                    ) {
                        state.subtitle = subtitle;
                    }
                }
            });
        match answer.accepted() {
            Some(true) => {
                self.link_dialog = None;
                self.apply_link_dialog(&state);
            }
            Some(false) => self.link_dialog = None,
            None => self.link_dialog = Some(state),
        }
    }

    fn apply_link_dialog(&mut self, state: &LinkDialog) {
        if self.combined.is_none() && state.combined.is_some() {
            self.with_combined(state.combined.clone(), |app| app.apply_link_dialog(state));
            return;
        }
        match &state.target {
            LinkTarget::Buttons(menu, buttons) => {
                for index in buttons {
                    let _ = self.run_link_command_pub(
                        "button.setLink",
                        json!({ "menu": menu.0, "button": index }),
                        &state.chosen,
                    );
                    let _ = self.run_command(
                        "button.setStreams",
                        json!({
                            "menu": menu.0,
                            "button": index,
                            "audio": state.audio,
                            "subtitle": crate::properties::subtitle_value(state.subtitle),
                        }),
                    );
                }
            }
            LinkTarget::EndAction(node) => self.apply_port_link(&Port::EndAction(*node), state),
            LinkTarget::Port(port) => self.apply_port_link(port, state),
        }
    }

    /// Sets one link field to the dialog's link and, where the field selects them, its audio and subtitle: a button's
    /// with `button.setStreams`, the first play's with the disc's Set Audio / Set Subtitle, the others' (an end action's,
    /// an override's, the Title button's, a Menu Remote's, a new playlist item's) in the same command as the link (one
    /// undo step).
    fn apply_port_link(&mut self, port: &Port, state: &LinkDialog) {
        let Some((command, mut base)) = command_for_port(port) else {
            return;
        };
        let audio = json!(state.audio);
        let subtitle = crate::properties::subtitle_value(state.subtitle);
        let current = port_streams(&self.session.project, port);
        match port {
            Port::Button { menu, index } => {
                self.apply_link(command, base, &state.chosen);
                let _ = self.run_command(
                    "button.setStreams",
                    json!({ "menu": menu.0, "button": index, "audio": audio, "subtitle": subtitle }),
                );
            }
            Port::FirstPlay => {
                self.apply_link(command, base, &state.chosen);
                let current = current.unwrap_or_default();
                if current.audio != state.audio {
                    let _ = self.run_command("disc.setAudio", json!({ "track": audio }));
                }
                if current.subtitle != state.subtitle {
                    let _ = self.run_command("disc.setSubtitle", json!({ "track": subtitle }));
                }
            }
            _ if current.is_some() => {
                let _ = base.insert("audio".to_owned(), audio);
                let _ = base.insert("subtitle".to_owned(), subtitle);
                self.apply_link(command, base, &state.chosen);
            }
            _ => self.apply_link(command, base, &state.chosen),
        }
    }
}

/// The targets the dialog lists for `target`: a chapter of a timeline only for a button, a Menu Remote and a playlist's
/// item, Resume only for a menu's buttons and end action (M6.528), only titles for a playlist's item (M6.1262; M6.1274:
/// from a timeline's chapter or a chapter playlist's entry too, as Encore's), and for the Title button only where
/// Encore's can go (M6.1265: not the last menu; M6.1266: nor an entry).
fn dialog_targets(
    project: &disccraft_project::Project,
    target: &LinkTarget,
) -> Vec<(String, Link)> {
    let is_button = matches!(
        target,
        LinkTarget::Buttons(..) | LinkTarget::Port(Port::Button { .. })
    );
    let chapters = is_button
        || matches!(
            target,
            LinkTarget::Port(
                Port::MenuRemote(_) | Port::SlideshowMenuRemote(_) | Port::PlaylistItems(_)
            )
        );
    let targets = link_targets(project, chapters);
    let menu_link = is_button
        || matches!(
            target,
            LinkTarget::EndAction(NodeId::Menu(_))
                | LinkTarget::Port(Port::EndAction(NodeId::Menu(_)))
        );
    let targets = if menu_link {
        crate::properties::with_resume(&targets)
    } else {
        targets
    };
    match target {
        LinkTarget::Port(Port::PlaylistItems(_)) => targets
            .into_iter()
            .filter(|(_, link)| {
                disccraft_project::PlaylistItem::from_link(link)
                    .is_some_and(|item| item.link() == *link)
            })
            .collect(),
        LinkTarget::Port(Port::TitleButton) => targets
            .into_iter()
            .filter(|(_, link)| link.suits_title_button())
            .collect(),
        // M6.1310: a timeline or a whole chapter playlist.
        LinkTarget::Port(Port::MainTimeline) => targets
            .into_iter()
            .filter(|(_, link)| link.suits_main_timeline())
            .collect(),
        _ => targets,
    }
}

/// The link field the dialog sets, when it sets one field (not a selection of buttons).
fn dialog_port(target: &LinkTarget) -> Option<Port> {
    match target {
        LinkTarget::Buttons(..) => None,
        LinkTarget::EndAction(node) => Some(Port::EndAction(*node)),
        LinkTarget::Port(port) => Some(*port),
    }
}

/// The first target the filter `filter` keeps, once something is typed in it, that the field takes (`refused` says why
/// not, M6.1567).
fn first_kept<'a>(
    targets: &'a [(String, Link)],
    filter: &str,
    refused: &dyn Fn(&Link) -> Option<&'static str>,
) -> Option<&'a (String, Link)> {
    if filter.trim().is_empty() {
        return None;
    }
    targets
        .iter()
        .find(|(name, link)| crate::properties::link_kept(name, filter) && refused(link).is_none())
}

/// The targets as one list, grouped under headings by kind, with the chosen one highlighted; only those the filter
/// `filter` keeps, every heading open while something is typed (M6.525).
fn link_list(
    ui: &mut Ui,
    targets: &[(String, Link)],
    filter: &str,
    chosen: &mut Link,
    refused: &dyn Fn(&Link) -> Option<&'static str>,
) {
    let groups: [(&str, fn(&Link) -> bool); 6] = [
        (tl!("Timelines"), |link| {
            matches!(link, Link::Timeline { .. })
        }),
        (tl!("Slideshows"), |link| {
            matches!(link, Link::Slideshow { .. })
        }),
        (tl!("Playlists"), |link| {
            matches!(link, Link::Playlist { .. })
        }),
        (tl!("Chapter Playlists"), |link| {
            matches!(link, Link::ChapterPlaylist { .. })
        }),
        (tl!("Menus"), |link| matches!(link, Link::Menu { .. })),
        (tl!("Other"), |link| {
            matches!(
                link,
                Link::NotSet | Link::Stop | Link::LastMenu | Link::Resume
            )
        }),
    ];
    for (heading, belongs) in groups {
        let rows: Vec<&(String, Link)> = targets
            .iter()
            .filter(|(name, link)| belongs(link) && crate::properties::link_kept(name, filter))
            .collect();
        if rows.is_empty() {
            continue;
        }
        let open = rows.iter().any(|(_, link)| link == chosen);
        let filtering = !filter.trim().is_empty();
        let _ = crate::widgets::fold(
            ui,
            ("link_heading", heading),
            heading,
            (open || rows.len() <= 8, filtering.then_some(true)),
            |ui| {
                for (name, link) in rows {
                    // M6.1567: one the field does not take is grey, with why.
                    let why = refused(link);
                    let row = ui
                        .add_enabled_ui(why.is_none(), |ui| {
                            ui.list_row(link == chosen, name.clone())
                        })
                        .inner;
                    let row = match why {
                        Some(why) => row.disabled_tip(why),
                        None => row,
                    };
                    if row.clicked() {
                        *chosen = link.clone();
                    }
                }
            },
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{LinkTarget, first_kept};
    use disccraft_project::{Link, MenuId, TimelineId};

    /// M6.1265: the Title button's dialog lists where Encore's can go: Stop, the menus, a timeline from its start and
    /// the other titles; not the last menu, Resume nor a later chapter, which a button's dialog lists.
    #[test]
    fn the_title_buttons_dialog_lists_where_encores_can_go() {
        use super::dialog_targets;
        use crate::flowchart::Port;
        use disccraft_project::{Project, Tick};
        let mut project = Project::default();
        let asset = project.add_asset(std::path::Path::new("a.m2v")).unwrap();
        let timeline = project.add_timeline(asset, None).unwrap();
        project
            .add_chapter(timeline, Tick(254_016_000_000), None)
            .unwrap();
        let menu = project.add_menu(None).unwrap();
        let show = project.add_slideshow(None).unwrap();
        let list = project.add_playlist(None).unwrap();
        let links = |target: &LinkTarget| -> Vec<Link> {
            dialog_targets(&project, target)
                .into_iter()
                .map(|(_, link)| link)
                .collect()
        };
        let title = links(&LinkTarget::Port(Port::TitleButton));
        for taken in [
            Link::NotSet,
            Link::Stop,
            Link::Timeline {
                id: timeline,
                chapter: 0,
            },
            Link::Menu {
                id: menu,
                button: None,
            },
            Link::Slideshow { id: show },
            Link::Playlist { id: list },
        ] {
            assert!(title.contains(&taken), "{taken:?}");
        }
        let later = Link::Timeline {
            id: timeline,
            chapter: 1,
        };
        for refused in [Link::LastMenu, Link::Resume, later.clone()] {
            assert!(!title.contains(&refused), "{refused:?}");
        }
        let button = links(&LinkTarget::Port(Port::Button { menu, index: 0 }));
        assert!(button.contains(&later) && button.contains(&Link::Resume));
    }

    /// M6.1266: a chapter playlist's entries are listed, by number and chapter, for a button, an end action, an override
    /// and the first play, as in Encore; the Title button takes the whole list alone. M6.1274: a playlist's items take
    /// the entries too, as Encore's.
    #[test]
    fn a_chapter_playlists_entries_are_listed_where_encore_lists_them() {
        use super::dialog_targets;
        use crate::flowchart::{NodeId, Port};
        use crate::i18n::{tl, tlf};
        use disccraft_project::{Project, Tick};
        let mut project = Project::default();
        let asset = project.add_asset(std::path::Path::new("a.m2v")).unwrap();
        let timeline = project.add_timeline(asset, None).unwrap();
        project
            .add_chapter(timeline, Tick(254_016_000_000), None)
            .unwrap();
        let chapters = project.add_chapter_playlist(timeline, None).unwrap();
        for chapter in [1, 0, 1] {
            let _ = project
                .add_chapter_playlist_entry(chapters, chapter, None)
                .unwrap();
        }
        let menu = project.add_menu(None).unwrap();
        let playlist = project.add_playlist(None).unwrap();
        let whole = Link::chapter_playlist(chapters);
        let entry = |entry| Link::ChapterPlaylist {
            id: chapters,
            entry: Some(entry),
        };
        let listed = |target: LinkTarget| -> Vec<(String, Link)> {
            dialog_targets(&project, &target)
                .into_iter()
                .filter(|(_, link)| matches!(link, Link::ChapterPlaylist { .. }))
                .collect()
        };
        let name = &project.chapter_playlist(chapters).unwrap().name;
        let (one, two) = (tlf!("Chapter {n}", n = 1), tlf!("Chapter {n}", n = 2));
        let all = vec![
            (tlf!("Chapter Playlist: {name}", name = name), whole.clone()),
            (format!("{name}: 1. {two}"), entry(0)),
            (format!("{name}: 2. {one}"), entry(1)),
            (format!("{name}: 3. {two}"), entry(2)),
        ];
        for target in [
            LinkTarget::Port(Port::Button { menu, index: 0 }),
            LinkTarget::Port(Port::ButtonOverride { menu, index: 0 }),
            LinkTarget::Port(Port::EndAction(NodeId::Timeline(timeline))),
            LinkTarget::Port(Port::EndAction(NodeId::ChapterPlaylist(chapters))),
            LinkTarget::Port(Port::Override(timeline)),
            LinkTarget::Port(Port::FirstPlay),
            LinkTarget::Port(Port::PlaylistItems(playlist)),
        ] {
            assert_eq!(listed(target), all);
        }
        let only: Vec<Link> = listed(LinkTarget::Port(Port::TitleButton))
            .into_iter()
            .map(|(_, link)| link)
            .collect();
        assert_eq!(only, std::slice::from_ref(&whole));
        // The field shows an entry as Encore's does, "list:chapter"; the whole list by its name.
        assert_eq!(
            crate::menu_editor::link_label(&project, &entry(2)),
            format!("{name}:{two}")
        );
        assert_eq!(
            crate::menu_editor::link_label(&project, &whole),
            tlf!("Chapter Playlist: {name}", name = name)
        );
        assert_eq!(
            crate::menu_editor::link_label(&project, &entry(3)),
            format!("{name}:{}", tl!("Unknown"))
        );
    }

    /// M6.525: the dialog's filter takes the first target whose name has the typed text, nothing while it is empty.
    #[test]
    fn the_dialogs_filter_takes_the_first_match() {
        let targets = vec![
            ("Not set".to_owned(), Link::NotSet),
            (
                "Feature: chapter 1".to_owned(),
                Link::Timeline {
                    id: TimelineId(1),
                    chapter: 0,
                },
            ),
            (
                "Menu: Extras".to_owned(),
                Link::Menu {
                    id: MenuId(2),
                    button: None,
                },
            ),
        ];
        let any = |_: &Link| None;
        assert_eq!(first_kept(&targets, "", &any), None);
        assert_eq!(first_kept(&targets, "  ", &any), None);
        assert_eq!(
            first_kept(&targets, "extra", &any).map(|(_, link)| link.clone()),
            Some(Link::Menu {
                id: MenuId(2),
                button: None
            })
        );
        assert_eq!(first_kept(&targets, "nowhere", &any), None);
        // M6.1567: not one the field does not take.
        let no_extras = |link: &Link| matches!(link, Link::Menu { .. }).then_some("no");
        assert_eq!(first_kept(&targets, "extra", &no_extras), None);
    }

    /// M6.1256: as in Encore, the dialog chooses the audio and subtitle of an end action, an override and the first
    /// play too; an end action's and an override's are set with the link, in one undo step.
    #[test]
    fn end_actions_overrides_and_the_first_play_choose_their_tracks() {
        use crate::app::{DiscCraftApp, Selection};
        use crate::flowchart::Port;
        use disccraft_project::{LinkStreams, SubtitleDefault};
        use serde_json::json;

        let mut app = DiscCraftApp::new(&egui::Context::default());
        let mut new_menu = |name: &str| {
            let created = app
                .run_command("menu.create", json!({ "name": name }))
                .unwrap();
            MenuId(created.get("menu").and_then(|id| id.as_u64()).unwrap())
        };
        let (main, extras) = (new_menu("Main"), new_menu("Extras"));
        let to_extras = Link::Menu {
            id: extras,
            button: None,
        };

        // The end action (Ctrl+L on the selected menu).
        app.select(Selection::Menu(main));
        app.open_link_dialog();
        let mut state = app.link_dialog.clone().unwrap();
        assert_eq!(
            state.target,
            LinkTarget::EndAction(super::NodeId::Menu(main))
        );
        assert_eq!(
            (state.audio, state.subtitle),
            (None, SubtitleDefault::NoChange)
        );
        state.chosen = to_extras.clone();
        state.audio = Some(3);
        state.subtitle = SubtitleDefault::Stream(2);
        let steps = app.session.undo_depth();
        app.apply_link_dialog(&state);
        let menu = app.session.project.menu(main).unwrap();
        assert_eq!(menu.end_action, to_extras);
        assert_eq!(
            menu.end_action_streams,
            LinkStreams {
                audio: Some(3),
                subtitle: SubtitleDefault::Stream(2)
            }
        );
        assert_eq!(app.session.undo_depth(), steps + 1);
        // Opened again, it starts from them.
        app.open_link_dialog();
        let state = app.link_dialog.clone().unwrap();
        assert_eq!(
            (state.audio, state.subtitle),
            (Some(3), SubtitleDefault::Stream(2))
        );

        // The override (its field's Specify Link…).
        app.open_link_dialog_for(Port::MenuOverride(main), &Link::NotSet);
        let mut state = app.link_dialog.clone().unwrap();
        state.chosen = to_extras.clone();
        state.audio = Some(2);
        state.subtitle = SubtitleDefault::Off;
        app.apply_link_dialog(&state);
        let menu = app.session.project.menu(main).unwrap();
        assert_eq!(menu.override_link, Some(to_extras.clone()));
        assert_eq!(
            menu.override_streams,
            LinkStreams {
                audio: Some(2),
                subtitle: SubtitleDefault::Off
            }
        );

        // The first play's are the disc's Set Audio / Set Subtitle.
        app.open_link_dialog_for(Port::FirstPlay, &Link::NotSet);
        let mut state = app.link_dialog.clone().unwrap();
        state.chosen = to_extras.clone();
        state.audio = Some(4);
        app.apply_link_dialog(&state);
        let settings = &app.session.project.settings;
        assert_eq!(settings.first_play, to_extras);
        assert_eq!(settings.audio_default, Some(4));
        assert_eq!(settings.subtitle_default, SubtitleDefault::NoChange);

        // One undo each: the disc's audio, the first play, the override, then the end action and its tracks.
        for _ in 0..4 {
            app.session.undo().unwrap();
        }
        let menu = app.session.project.menu(main).unwrap();
        assert_eq!(menu.end_action, Link::NotSet);
        assert_eq!(menu.end_action_streams, LinkStreams::default());
        assert_eq!(menu.override_link, None);
        assert_eq!(app.session.project.settings.audio_default, None);
    }

    /// M6.1262: as in Encore, the dialogs of the Title button, the disc's override, a button's override and a Menu
    /// Remote choose the audio and subtitle too, set with the link in one undo step; a playlist's Specify Link… adds an
    /// item with its own.
    #[test]
    fn the_other_links_choose_their_tracks() {
        use crate::app::DiscCraftApp;
        use crate::flowchart::{Port, port_streams};
        use disccraft_project::{LinkStreams, PlaylistItem, SubtitleDefault};
        use serde_json::json;

        let mut app = DiscCraftApp::new(&egui::Context::default());
        let mut created = |command: &str, key: &str, params| {
            app.run_command(command, params)
                .and_then(|value| value.get(key).and_then(|id| id.as_u64()))
                .unwrap()
        };
        let main = MenuId(created("menu.create", "menu", json!({ "name": "Main" })));
        let show = created("slideshow.create", "slideshow", json!({}));
        let playlist = created("playlist.create", "playlist", json!({}));
        app.run_command(
            "menu.addButton",
            json!({ "menu": main.0, "label": "Play", "target": { "slideshow": show } }),
        )
        .unwrap();
        let to_main = Link::Menu {
            id: main,
            button: None,
        };
        let to_show = Link::Slideshow { id: show };
        let a3_s2 = LinkStreams {
            audio: Some(3),
            subtitle: SubtitleDefault::Stream(2),
        };
        for (port, chosen) in [
            (Port::TitleButton, &to_main),
            (Port::DiscOverride, &to_show),
            (
                Port::ButtonOverride {
                    menu: main,
                    index: 0,
                },
                &to_main,
            ),
            (Port::SlideshowMenuRemote(show), &to_main),
        ] {
            app.open_link_dialog_for(port, &Link::NotSet);
            let mut state = app.link_dialog.clone().unwrap();
            assert_eq!(
                (state.audio, state.subtitle),
                (None, SubtitleDefault::NoChange),
                "{port:?}"
            );
            state.chosen = chosen.clone();
            state.audio = Some(3);
            state.subtitle = SubtitleDefault::Stream(2);
            let steps = app.session.undo_depth();
            app.apply_link_dialog(&state);
            assert_eq!(app.session.undo_depth(), steps + 1, "{port:?}");
            assert_eq!(
                port_streams(&app.session.project, &port),
                Some(a3_s2),
                "{port:?}"
            );
            // Opened again, it starts from them.
            app.open_link_dialog_for(port, chosen);
            let state = app.link_dialog.take().unwrap();
            assert_eq!(
                (state.audio, state.subtitle),
                (Some(3), SubtitleDefault::Stream(2)),
                "{port:?}"
            );
        }
        let settings = &app.session.project.settings;
        assert_eq!(settings.title_remote, to_main);
        assert_eq!(settings.first_play_override, Some(to_show.clone()));

        // A playlist's Specify Link… adds an item with the tracks it selects.
        app.open_link_dialog_for(Port::PlaylistItems(playlist), &Link::NotSet);
        let mut state = app.link_dialog.clone().unwrap();
        assert_eq!(state.audio, None);
        state.chosen = to_show.clone();
        state.audio = Some(1);
        state.subtitle = SubtitleDefault::Off;
        app.apply_link_dialog(&state);
        let list = app.session.project.playlist(playlist).unwrap();
        assert_eq!(list.items, vec![PlaylistItem::Slideshow(show)]);
        assert_eq!(
            list.item_streams_of(0),
            LinkStreams {
                audio: Some(1),
                subtitle: SubtitleDefault::Off
            }
        );
    }
}
