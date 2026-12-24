//! M6.1270: the Properties panel's sheet for several rows of one kind chosen together in the Project panel (Encore CS6's
//! combined sheet, docs/encore-behavior.md §9.54).
//!
//! The sheet is the kind's own sheet, drawn for the row clicked last (the primary). A field whose items differ reads
//! `<< n Values >>` (a name, a link field; a description and a drop-down are empty, a check box shows its mixed mark, a
//! read-only row reads `--`), and an asset's location `<< n Assets >>`. An edit made in it goes to every chosen item:
//! while the sheet is drawn (and while a link dialog or a pick whip it opened is applied) [`DiscCraftApp::run_command_for`]
//! runs each command that sets something of the primary again for each of the others, in the same window pass, so
//! Edit ▸ Undo takes them back in one step, as Encore's.

use crate::app::{DiscCraftApp, Selection};
use crate::flowchart::{NodeId, Port};
use crate::i18n::tlf;

use disccraft_project::{Link, MenuId, Project, TimelineId};
use serde_json::Value;

/// What a read-only row reads when the chosen items differ in it (Encore's combined sheet).
pub(crate) const DIFFERS: &str = "--";

/// M6.1276: the [`Combined::kind`] of slides chosen together in the slideshow viewer, the key that names a slide of the
/// show in the commands (`slideshow.setSlide…`); an item is the slide's index.
pub(crate) const SLIDE: &str = "slide";

/// Several rows of one kind chosen together, whose sheet is shown.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Combined {
    /// The kind's key in the commands' parameters (`asset`, `timeline`, `menu`, `slideshow`, `playlist`,
    /// `chapterPlaylist`), which is also `project.rename`'s and `project.setDescription`'s `kind`; M6.1276: or
    /// [`SLIDE`], slides of one show chosen together.
    pub(crate) kind: &'static str,
    /// The item the sheet is drawn for.
    pub(crate) primary: u64,
    /// Other ids that name the primary in a command (the page of a menu that is open, when the sheet is its first
    /// page's).
    pub(crate) aliases: Vec<u64>,
    /// The other chosen items.
    pub(crate) others: Vec<u64>,
}

impl Combined {
    /// How many items are chosen.
    pub(crate) fn count(&self) -> usize {
        self.others.len().saturating_add(1)
    }

    /// The primary and then the others.
    pub(crate) fn ids(&self) -> Vec<u64> {
        std::iter::once(self.primary)
            .chain(self.others.iter().copied())
            .collect()
    }

    /// Encore's text for a field whose chosen items differ.
    pub(crate) fn values_text(&self) -> String {
        tlf!("<< {n} Values >>", n = self.count())
    }

    /// Encore's text for the location of several assets.
    pub(crate) fn assets_text(&self) -> String {
        tlf!("<< {n} Assets >>", n = self.count())
    }

    /// The item `id` of the kind, as the Project panel names it.
    pub(crate) fn selection(&self, id: u64) -> Selection {
        selection_of(self.kind, id)
    }

    /// Whether `id` names the primary in a command.
    fn names_primary(&self, id: Option<u64>) -> bool {
        id.is_some_and(|id| id == self.primary || self.aliases.contains(&id))
    }

    /// The commands that make `command` (with `params`) for every other item: `params` with the other item in the
    /// primary's place, when the command sets something of the primary ([`spreads`]); none else.
    pub(crate) fn spread(&self, command: &str, params: &Value) -> Vec<Value> {
        // A link to a box placed from the flowchart's tray is set through `flowchart.link`, which carries the command.
        if command == "flowchart.link" {
            let (Some(inner), Some(inner_params)) = (
                params.get("command").and_then(Value::as_str),
                params.get("params"),
            ) else {
                return Vec::new();
            };
            return self
                .spread(inner, inner_params)
                .into_iter()
                .map(|copy| {
                    let mut outer = params.clone();
                    if let Some(map) = outer.as_object_mut() {
                        let _ = map.insert("params".to_owned(), copy);
                    }
                    outer
                })
                .collect();
        }
        if !spreads(command) {
            return Vec::new();
        }
        let Some(map) = params.as_object() else {
            return Vec::new();
        };
        let by_key = self.names_primary(map.get(self.kind).and_then(Value::as_u64));
        let by_kind = map.get("kind").and_then(Value::as_str) == Some(self.kind)
            && self.names_primary(map.get("id").and_then(Value::as_u64));
        if !by_key && !by_kind {
            return Vec::new();
        }
        self.others
            .iter()
            .map(|other| {
                let mut copy = map.clone();
                let key = if by_key { self.kind } else { "id" };
                let _ = copy.insert(key.to_owned(), Value::from(*other));
                Value::Object(copy)
            })
            .collect()
    }
}

/// Whether `command` sets something of the item its parameters name, so that the combined sheet makes it for every
/// chosen item: a `set…` or `replace…` command, a rename, a colour set applied, a playlist's title added, moved or taken
/// out (the list is shown only when the playlists' lists are the same). Not one that makes, saves or deletes something
/// of the project's own (a colour set saved under a name).
pub(crate) fn spreads(command: &str) -> bool {
    let Some((_, verb)) = command.split_once('.') else {
        return false;
    };
    verb.starts_with("set")
        || verb.starts_with("replace")
        || matches!(
            command,
            "project.rename"
                | "colorset.apply"
                | "playlist.addItem"
                | "playlist.removeItem"
                | "playlist.moveItem"
        )
}

/// The Project panel's item `id` of `kind` (a [`Combined::kind`]).
fn selection_of(kind: &str, id: u64) -> Selection {
    match kind {
        "asset" => Selection::Asset(disccraft_project::AssetId(id)),
        "timeline" => Selection::Timeline(TimelineId(id)),
        "menu" => Selection::Menu(MenuId(id)),
        "slideshow" => Selection::Slideshow(id),
        "playlist" => Selection::Playlist(id),
        "chapterPlaylist" => Selection::ChapterPlaylist(id),
        _ => Selection::None,
    }
}

/// The kind key and id of a row the combined sheet takes (not a folder).
fn kind_of(selection: Selection) -> Option<(&'static str, u64)> {
    match selection {
        Selection::Asset(id) => Some(("asset", id.0)),
        Selection::Timeline(id) => Some(("timeline", id.0)),
        Selection::Menu(id) => Some(("menu", id.0)),
        Selection::Slideshow(id) => Some(("slideshow", id)),
        Selection::Playlist(id) => Some(("playlist", id)),
        Selection::ChapterPlaylist(id) => Some(("chapterPlaylist", id)),
        Selection::Folder(_) | Selection::None => None,
    }
}

/// The link of an item's link field `port` (an end action, an override, a remote menu, what plays in a title's place);
/// `None` for another port or an item that is not there.
pub(crate) fn port_link(project: &Project, port: &Port) -> Option<Link> {
    let or_not_set = |link: &Option<Link>| link.clone().unwrap_or(Link::NotSet);
    match *port {
        Port::EndAction(NodeId::Timeline(id)) => Some(project.timeline(id)?.end_action.clone()),
        Port::EndAction(NodeId::Menu(id)) => Some(project.menu(id)?.end_action.clone()),
        Port::EndAction(NodeId::Slideshow(id)) => Some(project.slideshow(id)?.end_action.clone()),
        Port::EndAction(NodeId::Playlist(id)) => Some(project.playlist(id)?.end_action.clone()),
        Port::EndAction(NodeId::ChapterPlaylist(id)) => {
            Some(project.chapter_playlist(id)?.end_action.clone())
        }
        Port::MenuRemote(id) => Some(project.timeline(id)?.menu_remote.clone()),
        Port::Override(id) => Some(or_not_set(&project.timeline(id)?.override_link)),
        Port::ParentalAlternative(id) => Some(project.timeline(id)?.parental_alternative.clone()),
        Port::MenuOverride(id) => Some(or_not_set(&project.menu(id)?.override_link)),
        Port::ChapterPlaylistOverride(id) => {
            Some(or_not_set(&project.chapter_playlist(id)?.override_link))
        }
        Port::SlideshowOverride(id) => Some(or_not_set(&project.slideshow(id)?.override_link)),
        Port::SlideshowMenuRemote(id) => Some(project.slideshow(id)?.menu_remote.clone()),
        // M6.1310: a chapter's end action and override.
        Port::ChapterEndAction { timeline, chapter } => Some(
            project
                .timeline(timeline)?
                .chapters
                .get(chapter)?
                .end_action
                .clone(),
        ),
        Port::ChapterOverride { timeline, chapter } => Some(or_not_set(
            &project
                .timeline(timeline)?
                .chapters
                .get(chapter)?
                .override_link,
        )),
        _ => None,
    }
}

/// The same link field `port` of the item `id` (of the port's kind).
pub(crate) fn port_of(port: &Port, id: u64) -> Option<Port> {
    Some(match *port {
        Port::EndAction(NodeId::Timeline(_)) => Port::EndAction(NodeId::Timeline(TimelineId(id))),
        Port::EndAction(NodeId::Menu(_)) => Port::EndAction(NodeId::Menu(MenuId(id))),
        Port::EndAction(NodeId::Slideshow(_)) => Port::EndAction(NodeId::Slideshow(id)),
        Port::EndAction(NodeId::Playlist(_)) => Port::EndAction(NodeId::Playlist(id)),
        Port::EndAction(NodeId::ChapterPlaylist(_)) => Port::EndAction(NodeId::ChapterPlaylist(id)),
        Port::MenuRemote(_) => Port::MenuRemote(TimelineId(id)),
        Port::Override(_) => Port::Override(TimelineId(id)),
        Port::ParentalAlternative(_) => Port::ParentalAlternative(TimelineId(id)),
        Port::MenuOverride(_) => Port::MenuOverride(MenuId(id)),
        Port::ChapterPlaylistOverride(_) => Port::ChapterPlaylistOverride(id),
        Port::SlideshowOverride(_) => Port::SlideshowOverride(id),
        Port::SlideshowMenuRemote(_) => Port::SlideshowMenuRemote(id),
        _ => return None,
    })
}

impl DiscCraftApp {
    /// The rows chosen together in the Project panel when there are two or more of one kind the combined sheet takes
    /// (not folders); the sheet is the shown item's.
    pub(crate) fn combined_rows(&self) -> Option<Combined> {
        let chosen = self.project_chosen();
        if chosen.len() < 2 {
            return None;
        }
        let keys: Vec<(&'static str, u64)> =
            chosen.iter().filter_map(|row| kind_of(*row)).collect();
        let (kind, _) = *keys.first()?;
        if keys.len() != chosen.len() || keys.iter().any(|(other, _)| *other != kind) {
            return None;
        }
        let (shown_kind, shown) = kind_of(self.selection)?;
        if shown_kind != kind {
            return None;
        }
        // A menu's row is its first page's; the page that is open names it too.
        let primary = match self.selection {
            Selection::Menu(menu) => self.session.project.menu_root(menu).0,
            _ => shown,
        };
        let aliases = if primary == shown {
            Vec::new()
        } else {
            vec![shown]
        };
        let others: Vec<u64> = keys
            .iter()
            .map(|(_, id)| *id)
            .filter(|id| *id != primary)
            .collect();
        (others.len().saturating_add(1) == keys.len()).then_some(Combined {
            kind,
            primary,
            aliases,
            others,
        })
    }

    /// M6.1276: the slides of show `id` chosen together in the slideshow viewer with the slide at `index`, whose sheet
    /// is shown for all of them (Encore's, docs/encore-behavior.md 9.7): their commands name a slide by `"slide"`. None
    /// for one slide.
    pub(crate) fn combined_slides(&self, id: u64, index: usize) -> Option<Combined> {
        let chosen = self.chosen_slides(id);
        if chosen.len() < 2 || !chosen.contains(&index) {
            return None;
        }
        Some(Combined {
            kind: SLIDE,
            primary: index as u64,
            aliases: Vec::new(),
            others: chosen
                .iter()
                .filter(|other| **other != index)
                .map(|other| *other as u64)
                .collect(),
        })
    }

    /// Runs `body` with `combined` as the sheet's chosen items (none: only the item it names), then puts back what
    /// was there.
    pub(crate) fn with_combined<R>(
        &mut self,
        combined: Option<Combined>,
        body: impl FnOnce(&mut Self) -> R,
    ) -> R {
        let before = std::mem::replace(&mut self.combined, combined);
        let result = body(self);
        self.combined = before;
        result
    }

    /// Whether the chosen items of the combined sheet differ in what `value` gives (never outside it).
    pub(crate) fn differs<T: PartialEq>(&self, value: impl Fn(&Self, u64) -> T) -> bool {
        self.combined.as_ref().is_some_and(|combined| {
            let first = value(self, combined.primary);
            combined
                .others
                .iter()
                .any(|other| value(self, *other) != first)
        })
    }

    /// Whether `test` holds for any of the chosen items (the primary alone outside the combined sheet).
    pub(crate) fn any_chosen(&self, primary: u64, test: impl Fn(&Self, u64) -> bool) -> bool {
        match &self.combined {
            Some(combined) => combined.ids().into_iter().any(|id| test(self, id)),
            None => test(self, primary),
        }
    }

    /// What a read-only row reads: `mine` (the primary's text) outside the combined sheet and when every chosen item
    /// reads the same, else `--`. `each` gives another item's text (`None`: it has no such row).
    pub(crate) fn told(
        &mut self,
        mine: String,
        mut each: impl FnMut(&mut Self, u64) -> Option<String>,
    ) -> String {
        let Some(others) = self
            .combined
            .as_ref()
            .map(|combined| combined.others.clone())
        else {
            return mine;
        };
        for other in others {
            if each(self, other).as_ref() != Some(&mine) {
                return DIFFERS.to_owned();
            }
        }
        mine
    }

    /// The link field `port`'s text in the combined sheet when its items link to different places (Encore's
    /// `<< n Values >>`); `None` when they link to the same place or outside the sheet.
    pub(crate) fn differing_link(&self, port: &Port) -> Option<String> {
        let combined = self.combined.as_ref()?;
        let project = &self.session.project;
        let mine = port_link(project, port)?;
        combined
            .others
            .iter()
            .any(|other| {
                port_of(port, *other).and_then(|theirs| port_link(project, &theirs))
                    != Some(mine.clone())
            })
            .then(|| combined.values_text())
    }
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]

    use super::{Combined, spreads};
    use serde_json::json;

    fn two_timelines() -> Combined {
        Combined {
            kind: "timeline",
            primary: 1,
            aliases: Vec::new(),
            others: vec![2, 3],
        }
    }

    /// A command that sets something of the primary is made for each other item, with it in the primary's place.
    #[test]
    fn a_setting_goes_to_every_chosen_item() {
        let combined = two_timelines();
        let copies = combined.spread(
            "timeline.setEndAction",
            &json!({ "timeline": 1, "target": "stop" }),
        );
        assert_eq!(
            copies,
            vec![
                json!({ "timeline": 2, "target": "stop" }),
                json!({ "timeline": 3, "target": "stop" }),
            ]
        );
        let renames = combined.spread(
            "project.rename",
            &json!({ "kind": "timeline", "id": 1, "name": "vv" }),
        );
        assert_eq!(renames.len(), 2);
        assert_eq!(renames[0]["id"], json!(2));
        assert_eq!(renames[1]["name"], json!("vv"));
    }

    /// One that names another item, or makes something of the project's own, is made once.
    #[test]
    fn other_commands_are_made_once() {
        let combined = two_timelines();
        assert!(
            combined
                .spread("timeline.setEndAction", &json!({ "timeline": 9 }))
                .is_empty()
        );
        assert!(
            combined
                .spread(
                    "project.rename",
                    &json!({ "kind": "menu", "id": 1, "name": "x" })
                )
                .is_empty()
        );
        assert!(
            combined
                .spread("colorset.save", &json!({ "timeline": 1, "name": "x" }))
                .is_empty()
        );
        assert!(spreads("colorset.apply") && spreads("menu.replaceColorSet"));
        assert!(!spreads("colorset.delete") && !spreads("timeline.create"));
    }

    /// A link set through the flowchart's `flowchart.link` carries the command it sets.
    #[test]
    fn a_link_through_the_flowchart_goes_to_every_item() {
        let combined = two_timelines();
        let copies = combined.spread(
            "flowchart.link",
            &json!({ "command": "timeline.setEndAction", "params": { "timeline": 1, "target": "stop" }, "node": "t5" }),
        );
        assert_eq!(copies.len(), 2);
        assert_eq!(copies[1]["params"]["timeline"], json!(3));
        assert_eq!(copies[1]["node"], json!("t5"));
    }

    /// A menu's sheet drawn for a later page names the menu by that page too.
    #[test]
    fn a_page_names_its_menu() {
        let combined = Combined {
            kind: "menu",
            primary: 4,
            aliases: vec![7],
            others: vec![5],
        };
        assert_eq!(
            combined.spread("menu.setAspect", &json!({ "menu": 7, "aspect": "16:9" })),
            vec![json!({ "menu": 5, "aspect": "16:9" })]
        );
        assert_eq!(combined.count(), 2);
    }
}
