use crate::params::{opt_u64, req_link, req_u64, with_streams};
use crate::{CommandResult, CommandSpec, Session};
use disccraft_project::{FLOWCHART_LIMIT, FlowPoint, Link, LinkStreams};
use serde_json::Value;

use super::{always_enabled, empty_object};

pub(crate) const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "nav.setFirstPlay",
        label: "Set First Play",
        menu: &["Navigation"],
        shortcut: None,
        params: r#"{"target": Link}"#,
        enabled: always_enabled,
        run: run_set_first_play,
        journal: true,
    },
    CommandSpec {
        id: "nav.setFirstPlayOverride",
        label: "Set Disc Override",
        menu: &["Disc"],
        shortcut: None,
        params: r#"{"target": Link | null, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}"#,
        enabled: always_enabled,
        run: run_set_first_play_override,
        journal: true,
    },
    CommandSpec {
        id: "nav.setTitleRemote",
        label: "Set Title Button",
        menu: &["Navigation"],
        shortcut: None,
        params: r#"{"target": Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}"#,
        enabled: always_enabled,
        run: run_set_title_remote,
        journal: true,
    },
    CommandSpec {
        id: "nav.setMainTimeline",
        label: "Set Main Timeline",
        menu: &["Disc"],
        shortcut: None,
        params: r#"{"target": a timeline or a chapter playlist Link (its chapter or entry is dropped)}"#,
        enabled: always_enabled,
        run: run_set_main_timeline,
        journal: true,
    },
    CommandSpec {
        id: "flowchart.moveNode",
        label: "Move Flowchart Node",
        menu: &["Flowchart"],
        shortcut: None,
        params: r#"{"node": item id | 0 (the disc), "x": 0..100000, "y": 0..100000}"#,
        enabled: always_enabled,
        run: run_move_node,
        journal: true,
    },
    CommandSpec {
        id: "flowchart.link",
        label: "Set Link",
        menu: &["Flowchart"],
        shortcut: None,
        params: r#"{"command": a link command's id, "params": its params, "node": the item it links to}"#,
        enabled: always_enabled,
        run: run_link_node,
        journal: true,
    },
    CommandSpec {
        id: "flowchart.arrange",
        label: "Auto Layout",
        menu: &["Flowchart"],
        shortcut: None,
        params: r#"{"node"?: item id | 0 (the disc); without it, every node}"#,
        enabled: always_enabled,
        run: run_arrange,
        journal: true,
    },
];

/// Put a flowchart node where it was dragged (its top-left, in points from the flowchart's top-left).
fn run_move_node(session: &mut Session, params: &Value) -> CommandResult {
    let node = req_u64(params, "node")?;
    if !session.project.flowchart_node_exists(node) {
        return Err(format!("no flowchart node {node}"));
    }
    let coordinate = |name: &str| -> Result<i32, String> {
        params
            .get(name)
            .and_then(Value::as_i64)
            .and_then(|value| i32::try_from(value).ok())
            .filter(|value| (0..=FLOWCHART_LIMIT).contains(value))
            .ok_or_else(|| {
                format!("parameter \"{name}\" must be an integer from 0 to {FLOWCHART_LIMIT}")
            })
    };
    let point = FlowPoint {
        x: coordinate("x")?,
        y: coordinate("y")?,
    };
    // 消えた項目の位置は残しておく意味がないので、ついでに落とす。
    let project = &mut session.project;
    let stale: Vec<u64> = project
        .flowchart
        .keys()
        .copied()
        .filter(|id| !project.flowchart_node_exists(*id))
        .collect();
    for id in stale {
        project.flowchart.remove(&id);
    }
    project.flowchart.insert(node, point);
    Ok(empty_object())
}

/// A link made on the flowchart to an item that was put there from the tray: the link command (`command` with
/// `params`), and the item takes its place in the tree beside the link, as Encore lines up the node of the newest
/// link, instead of staying where it was put. One step to undo.
fn run_link_node(session: &mut Session, params: &Value) -> CommandResult {
    let id = params
        .get("command")
        .and_then(Value::as_str)
        .ok_or("parameter \"command\" must be a command id")?;
    let node = req_u64(params, "node")?;
    let spec = super::find_command(id)
        .filter(|spec| spec.journal && !spec.id.starts_with("flowchart."))
        .ok_or_else(|| format!("{id} is not a link command"))?;
    (spec.enabled)(session).map_err(|reason| format!("{id}: {reason}"))?;
    let empty = Value::Object(serde_json::Map::new());
    let result = (spec.run)(session, params.get("params").unwrap_or(&empty))?;
    let _ = session.project.flowchart.remove(&node);
    Ok(result)
}

/// Encore's 自動レイアウト: forget where a node was moved (`node`), or every moved node (すべて自動レイアウト), so
/// the flowchart lays it out automatically again.
fn run_arrange(session: &mut Session, params: &Value) -> CommandResult {
    let flowchart = &mut session.project.flowchart;
    match opt_u64(params, "node")? {
        Some(node) => {
            if flowchart.remove(&node).is_none() {
                return Err(format!(
                    "flowchart node {node} is already laid out automatically"
                ));
            }
        }
        None if flowchart.is_empty() => {
            return Err("the flowchart is already laid out automatically".to_string());
        }
        None => flowchart.clear(),
    }
    Ok(empty_object())
}

fn run_set_first_play(session: &mut Session, params: &Value) -> CommandResult {
    let target = req_link(params, "target")?;
    session.project.settings.first_play = target;
    Ok(empty_object())
}

/// The disc's override: where to go after the title the first play plays. `null` or no target clears it.
fn run_set_first_play_override(session: &mut Session, params: &Value) -> CommandResult {
    let target = match params.get("target") {
        None | Some(Value::Null) => None,
        Some(_) => Some(req_link(params, "target")?).filter(|link| !matches!(link, Link::NotSet)),
    };
    if let Some(link) = &target
        && !session.project.link_resolves(link)
    {
        return Err("the override target does not exist".to_string());
    }
    let settings = &mut session.project.settings;
    // M6.1262: its audio and subtitle, when they are given; an override that is removed takes them with it.
    settings.first_play_override_streams = match target {
        Some(_) => with_streams(settings.first_play_override_streams, params)?,
        None => LinkStreams::default(),
    };
    settings.first_play_override = target;
    Ok(empty_object())
}

/// M6.1310: the disc's main timeline (Encore's Main Timeline): a timeline or a whole chapter playlist; a DVD numbers a
/// timeline's title 1 ([`disccraft_project::Project::set_main_timeline`]). Like Encore's, it cannot be cleared.
fn run_set_main_timeline(session: &mut Session, params: &Value) -> CommandResult {
    let target = req_link(params, "target")?;
    session
        .project
        .set_main_timeline(&target)
        .map_err(|error| error.to_string())?;
    Ok(empty_object())
}

/// The disc's Title button and, when they are given, the audio and subtitle it selects before it goes there (Encore's
/// Specify Link, M6.1262); a Title button that is cleared or set to Stop takes them with it, as in Encore. It goes
/// where Encore's can (M6.1265): a menu, a timeline from its start, a slideshow, a playlist, a whole chapter playlist or
/// Stop; not a later chapter, an entry of a chapter playlist (M6.1266), the last menu nor Resume.
fn run_set_title_remote(session: &mut Session, params: &Value) -> CommandResult {
    let target = req_link(params, "target")?;
    match target {
        Link::LastMenu | Link::Resume => {
            return Err("the Title button cannot go to the last menu or resume".to_string());
        }
        Link::Timeline { .. } if !target.suits_title_button() => {
            return Err(
                "the Title button goes to a timeline from its start, not to a later chapter"
                    .to_string(),
            );
        }
        Link::ChapterPlaylist { .. } if !target.suits_title_button() => {
            return Err(
                "the Title button goes to a whole chapter playlist, not to one of its entries"
                    .to_string(),
            );
        }
        _ => {}
    }
    let settings = &mut session.project.settings;
    settings.title_remote_streams = match target {
        Link::NotSet | Link::Stop => LinkStreams::default(),
        _ => with_streams(settings.title_remote_streams, params)?,
    };
    settings.title_remote = target;
    Ok(empty_object())
}

#[cfg(test)]
mod tests {
    use crate::Session;
    use disccraft_project::{FLOWCHART_DISC, FlowPoint};
    use serde_json::json;
    use std::error::Error;

    /// As in Encore, the first timeline made becomes the disc's first play and the first menu its title button;
    /// later ones, and links already set, change nothing.
    #[test]
    fn the_first_timeline_and_menu_become_the_discs_links() -> Result<(), Box<dyn Error>> {
        use disccraft_project::Link;
        let mut session = Session::new();
        let asset = session
            .project
            .add_asset(std::path::Path::new("movie.mp4"))?
            .0;
        assert_eq!(session.project.settings.first_play, Link::NotSet);
        let first = session.execute("timeline.create", &json!({ "asset": asset }))?;
        let first = first
            .get("timeline")
            .and_then(|v| v.as_u64())
            .ok_or("timeline")?;
        let _ = session.execute("timeline.create", &json!({ "asset": asset }))?;
        assert!(matches!(
            session.project.settings.first_play,
            Link::Timeline { id, chapter: 0 } if id.0 == first
        ));
        assert_eq!(session.project.settings.title_remote, Link::NotSet);
        let menu = session.execute("menu.create", &json!({}))?;
        let menu = menu.get("menu").and_then(|v| v.as_u64()).ok_or("menu")?;
        let _ = session.execute("menu.create", &json!({}))?;
        assert!(matches!(
            session.project.settings.title_remote,
            Link::Menu { id, button: None } if id.0 == menu
        ));
        // Undoing the creation undoes the link with it.
        for _ in 0..4 {
            session.execute("edit.undo", &json!({}))?;
        }
        assert_eq!(session.project.settings.first_play, Link::NotSet);
        assert_eq!(session.project.settings.title_remote, Link::NotSet);
        Ok(())
    }

    /// A link made on the flowchart to an item put there from the tray: the item goes into the tree (its place is
    /// forgotten), as Encore lines up the node of the newest link; one undo takes back both. Only link commands.
    #[test]
    fn a_link_to_a_placed_item_lines_it_up_in_one_step() -> Result<(), Box<dyn Error>> {
        use disccraft_project::Link;
        let mut session = Session::new();
        let menu = session.project.add_menu(None)?;
        let other = session.project.add_menu(None)?;
        let _ = session
            .project
            .add_button(menu, "Go".to_owned(), None, Link::Stop)?;
        session.execute(
            "flowchart.moveNode",
            &json!({"node": other.0, "x": 300, "y": 40}),
        )?;
        let link = json!({
            "command": "button.setLink",
            "params": {"menu": menu.0, "button": 0, "target": {"menu": other.0}},
            "node": other.0,
        });
        session.execute("flowchart.link", &link)?;
        let button = |session: &Session| {
            session
                .project
                .menu(menu)
                .and_then(|menu| menu.buttons.first())
                .map(|button| button.link.clone())
        };
        assert!(matches!(button(&session), Some(Link::Menu { id, .. }) if id == other));
        assert!(session.project.flowchart.is_empty());
        session.execute("edit.undo", &json!({}))?;
        assert_eq!(button(&session), Some(Link::Stop));
        assert_eq!(session.project.flowchart.len(), 1);
        for bad in ["flowchart.arrange", "edit.undo", "no.such"] {
            let wrapped = json!({"command": bad, "params": {}, "node": other.0});
            assert!(
                session.execute("flowchart.link", &wrapped).is_err(),
                "{bad}"
            );
        }
        assert_eq!(session.project.flowchart.len(), 1);
        Ok(())
    }

    #[test]
    fn flowchart_nodes_move_check_their_input_and_undo() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let menu = session.project.add_menu(None)?;
        session.execute(
            "flowchart.moveNode",
            &json!({"node": menu.0, "x": 300, "y": 40}),
        )?;
        session.execute(
            "flowchart.moveNode",
            &json!({"node": FLOWCHART_DISC, "x": 0, "y": 0}),
        )?;
        assert_eq!(
            session.project.flowchart.get(&menu.0),
            Some(&FlowPoint { x: 300, y: 40 })
        );
        for bad in [
            json!({"node": 999, "x": 1, "y": 1}),
            json!({"node": menu.0, "x": -1, "y": 1}),
            json!({"node": menu.0, "x": 1, "y": 100_001}),
            json!({"node": menu.0, "x": 1.5, "y": 1}),
            json!({"node": menu.0, "x": 1}),
            json!({"node": menu.0, "x": i64::MAX, "y": 1}),
        ] {
            assert!(
                session.execute("flowchart.moveNode", &bad).is_err(),
                "{bad}"
            );
        }
        session.execute("edit.undo", &json!({}))?;
        assert_eq!(session.project.flowchart.len(), 1);

        // One node back to the automatic layout, then all.
        session.execute(
            "flowchart.moveNode",
            &json!({"node": FLOWCHART_DISC, "x": 5, "y": 6}),
        )?;
        assert_eq!(session.project.flowchart.len(), 2);
        session.execute("flowchart.arrange", &json!({"node": FLOWCHART_DISC}))?;
        assert!(
            session
                .execute("flowchart.arrange", &json!({"node": FLOWCHART_DISC}))
                .is_err()
        );
        assert_eq!(session.project.flowchart.len(), 1);
        session.execute("flowchart.arrange", &json!({}))?;
        assert!(session.project.flowchart.is_empty());
        assert!(session.execute("flowchart.arrange", &json!({})).is_err());
        session.execute("edit.undo", &json!({}))?;
        assert_eq!(session.project.flowchart.len(), 1);
        Ok(())
    }

    /// M6.1265: the Title button goes where Encore's can: a menu, a timeline from its start, a slideshow, a playlist,
    /// a chapter playlist or Stop, with the audio and subtitle it selects; a later chapter, an entry of a chapter
    /// playlist (M6.1266), the last menu and Resume are refused and change nothing; Stop, like clearing it, drops the
    /// numbers.
    #[test]
    fn the_title_button_goes_where_encores_can() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{Link, LinkStreams, SubtitleDefault, TimelineId};
        let mut session = Session::new();
        let asset = session
            .project
            .add_asset(std::path::Path::new("movie.mp4"))?
            .0;
        let timeline = session.execute("timeline.create", &json!({ "asset": asset }))?;
        let timeline = timeline
            .get("timeline")
            .and_then(|v| v.as_u64())
            .ok_or("timeline")?;
        let show = session.project.add_slideshow(None)?;
        let list = session.project.add_playlist(None)?;
        let chapters = session
            .project
            .add_chapter_playlist(TimelineId(timeline), None)?;
        let _ = session
            .project
            .add_chapter_playlist_entry(chapters, 0, None)?;
        let two_off = LinkStreams {
            audio: Some(2),
            subtitle: SubtitleDefault::Off,
        };
        session.execute(
            "nav.setTitleRemote",
            &json!({"target": {"timeline": timeline}, "audio": 2, "subtitle": "off"}),
        )?;
        let settings = |session: &Session| {
            (
                session.project.settings.title_remote.clone(),
                session.project.settings.title_remote_streams,
            )
        };
        let start = Link::Timeline {
            id: TimelineId(timeline),
            chapter: 0,
        };
        assert_eq!(settings(&session), (start.clone(), two_off));
        for refused in [
            json!({"timeline": timeline, "chapter": 1}),
            json!({"chapterPlaylist": chapters, "entry": 0}),
            json!("lastMenu"),
            json!("resume"),
        ] {
            assert!(
                session
                    .execute("nav.setTitleRemote", &json!({ "target": refused }))
                    .is_err(),
                "{refused}"
            );
            assert_eq!(settings(&session), (start.clone(), two_off), "{refused}");
        }
        for (target, link) in [
            (json!({ "slideshow": show }), Link::Slideshow { id: show }),
            (json!({ "playlist": list }), Link::Playlist { id: list }),
            (
                json!({ "chapterPlaylist": chapters }),
                Link::chapter_playlist(chapters),
            ),
        ] {
            session.execute("nav.setTitleRemote", &json!({ "target": target }))?;
            assert_eq!(settings(&session), (link, two_off));
        }
        session.execute("nav.setTitleRemote", &json!({"target": "stop"}))?;
        assert_eq!(settings(&session), (Link::Stop, LinkStreams::default()));
        session.execute("edit.undo", &json!({}))?;
        assert_eq!(
            settings(&session),
            (Link::chapter_playlist(chapters), two_off)
        );
        Ok(())
    }

    /// M6.1310: the disc's main timeline takes a timeline or a whole chapter playlist (the chapter or entry named is
    /// dropped, as in Encore's field), keeps the first timeline unsaved, refuses anything else and is undone.
    #[test]
    fn the_main_timeline_takes_a_timeline_or_a_chapter_playlist() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{Link, TimelineId};
        let mut session = Session::new();
        let asset = session
            .project
            .add_asset(std::path::Path::new("movie.mp4"))?
            .0;
        let mut timelines = Vec::new();
        for _ in 0..2 {
            let made = session.execute("timeline.create", &json!({ "asset": asset }))?;
            timelines.push(
                made.get("timeline")
                    .and_then(|v| v.as_u64())
                    .ok_or("timeline")?,
            );
        }
        let [first, second] = [timelines[0], timelines[1]];
        let list = session
            .project
            .add_chapter_playlist(TimelineId(second), None)?;
        let main = |session: &Session| session.project.main_title();
        assert_eq!(
            main(&session),
            Link::Timeline {
                id: TimelineId(first),
                chapter: 0
            }
        );
        session.execute(
            "nav.setMainTimeline",
            &json!({"target": {"timeline": second, "chapter": 0}}),
        )?;
        assert_eq!(
            main(&session),
            Link::Timeline {
                id: TimelineId(second),
                chapter: 0
            }
        );
        session.execute(
            "nav.setMainTimeline",
            &json!({"target": {"chapterPlaylist": list, "entry": 0}}),
        )?;
        assert_eq!(main(&session), Link::chapter_playlist(list));
        for refused in [
            json!("notSet"),
            json!("stop"),
            json!("lastMenu"),
            json!({"timeline": 999}),
        ] {
            assert!(
                session
                    .execute("nav.setMainTimeline", &json!({ "target": refused }))
                    .is_err(),
                "{refused}"
            );
        }
        session.execute(
            "nav.setMainTimeline",
            &json!({"target": {"timeline": first}}),
        )?;
        assert_eq!(session.project.settings.main_timeline, Link::NotSet);
        session.execute("edit.undo", &json!({}))?;
        assert_eq!(main(&session), Link::chapter_playlist(list));
        Ok(())
    }

    /// M6.1271: as in Encore (docs/encore-behavior.md 9.50 and 9.55), every link field but the Title button takes an
    /// entry of a chapter playlist: a button's link and override, the first play and the disc's override, the Menu
    /// Remote of a timeline and of a slideshow, and each end action and override (a chapter playlist's own entry too).
    #[test]
    fn every_link_field_but_the_title_button_takes_an_entry() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{Link, TimelineId};
        let mut session = Session::new();
        let asset = session
            .project
            .add_asset(std::path::Path::new("movie.mp4"))?
            .0;
        let timeline = session.execute("timeline.create", &json!({ "asset": asset }))?;
        let timeline = timeline
            .get("timeline")
            .and_then(|v| v.as_u64())
            .ok_or("timeline")?;
        let chapters = session
            .project
            .add_chapter_playlist(TimelineId(timeline), None)?;
        // Encore takes the same chapter twice; the link names the second entry.
        for _ in 0..2 {
            let _ = session
                .project
                .add_chapter_playlist_entry(chapters, 0, None)?;
        }
        let menu = session.project.add_menu(None)?;
        let _ = session
            .project
            .add_button(menu, "Go".to_owned(), None, Link::Stop)?;
        let show = session.project.add_slideshow(None)?;
        let list = session.project.add_playlist(None)?;
        let entry = Link::ChapterPlaylist {
            id: chapters,
            entry: Some(1),
        };
        let fields = [
            ("nav.setFirstPlay", json!({})),
            ("nav.setFirstPlayOverride", json!({})),
            ("button.setLink", json!({"menu": menu.0, "button": 0})),
            ("button.setOverride", json!({"menu": menu.0, "button": 0})),
            ("timeline.setEndAction", json!({ "timeline": timeline })),
            ("timeline.setOverride", json!({ "timeline": timeline })),
            ("timeline.setMenuRemote", json!({ "timeline": timeline })),
            ("menu.setEndAction", json!({"menu": menu.0})),
            ("menu.setOverride", json!({"menu": menu.0})),
            ("slideshow.setEndAction", json!({ "slideshow": show })),
            ("slideshow.setOverride", json!({ "slideshow": show })),
            ("slideshow.setMenuRemote", json!({ "slideshow": show })),
            ("playlist.setEndAction", json!({ "playlist": list })),
            (
                "chapterplaylist.setEndAction",
                json!({ "chapterPlaylist": chapters }),
            ),
            (
                "chapterplaylist.setOverride",
                json!({ "chapterPlaylist": chapters }),
            ),
        ];
        for (command, mut params) in fields {
            if let Some(params) = params.as_object_mut() {
                params.insert(
                    "target".to_owned(),
                    json!({"chapterPlaylist": chapters, "entry": 1}),
                );
            }
            session
                .execute(command, &params)
                .map_err(|error| format!("{command}: {error}"))?;
        }
        let project = &session.project;
        let found_menu = project.menu(menu).ok_or("menu")?;
        let button = found_menu.buttons.first().ok_or("button")?;
        let found_timeline = project.timeline(TimelineId(timeline)).ok_or("timeline")?;
        let found_show = project.slideshow(show).ok_or("slideshow")?;
        let found_list = project.chapter_playlist(chapters).ok_or("list")?;
        let held = [
            Some(&project.settings.first_play),
            project.settings.first_play_override.as_ref(),
            Some(&button.link),
            button.override_link.as_ref(),
            Some(&found_timeline.end_action),
            found_timeline.override_link.as_ref(),
            Some(&found_timeline.menu_remote),
            Some(&found_menu.end_action),
            found_menu.override_link.as_ref(),
            Some(&found_show.end_action),
            found_show.override_link.as_ref(),
            Some(&found_show.menu_remote),
            Some(&project.playlist(list).ok_or("playlist")?.end_action),
            Some(&found_list.end_action),
            found_list.override_link.as_ref(),
        ];
        assert_eq!(held, [Some(&entry); 15]);
        // The Title button alone refuses it (see the test above).
        assert!(
            session
                .execute(
                    "nav.setTitleRemote",
                    &json!({"target": {"chapterPlaylist": chapters, "entry": 1}}),
                )
                .is_err()
        );
        Ok(())
    }
}
