use crate::params::{opt_bool, opt_str, opt_u64, req_str, req_u64};
use crate::{CommandResult, CommandSpec, Session};
use disccraft_project::{AssetId, MenuId, Severity, TimelineId};
use serde_json::Value;

use super::{always_enabled, empty_object, object};

pub(crate) const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "project.remove",
        label: "Delete Item",
        menu: &["Project"],
        shortcut: None,
        params: r#"{"kind": "asset"|"timeline"|"menu"|"slideshow"|"playlist"|"chapterPlaylist", "id": id}"#,
        enabled: always_enabled,
        run: run_remove,
        journal: true,
    },
    CommandSpec {
        id: "project.duplicate",
        label: "Duplicate Item",
        menu: &["Project"],
        shortcut: None,
        params: r#"{"kind": "timeline"|"menu"|"slideshow"|"playlist"|"chapterPlaylist", "id": id} → {"kind", "id"} (the copy)"#,
        enabled: always_enabled,
        run: run_duplicate,
        journal: true,
    },
    CommandSpec {
        id: "project.rename",
        label: "Rename",
        menu: &["Project"],
        shortcut: None,
        params: r#"{"kind": "asset"|"timeline"|"menu"|"slideshow"|"playlist"|"chapterPlaylist", "id": id, "name": string}"#,
        enabled: always_enabled,
        run: run_rename,
        journal: true,
    },
    CommandSpec {
        id: "project.setDescription",
        label: "Set Description",
        menu: &["Project"],
        shortcut: None,
        params: r#"{"kind": "asset"|"timeline"|"menu"|"slideshow"|"chapterPlaylist", "id": id, "description": string}"#,
        enabled: always_enabled,
        run: run_set_description,
        journal: true,
    },
    CommandSpec {
        id: "project.createFolder",
        label: "Create Folder",
        menu: &["Project"],
        shortcut: None,
        params: r#"{"name"?: string, "parent"?: folder id}"#,
        enabled: always_enabled,
        run: run_create_folder,
        journal: true,
    },
    CommandSpec {
        id: "project.renameFolder",
        label: "Rename Folder",
        menu: &["Project"],
        shortcut: None,
        params: r#"{"folder": id, "name": string}"#,
        enabled: always_enabled,
        run: run_rename_folder,
        journal: true,
    },
    CommandSpec {
        id: "project.removeFolder",
        label: "Delete Folder",
        menu: &["Project"],
        shortcut: None,
        params: r#"{"folder": id, "withContents"?: bool (true: what is in it goes too, as in Encore; false, the default: it moves up)}"#,
        enabled: always_enabled,
        run: run_remove_folder,
        journal: true,
    },
    CommandSpec {
        id: "project.moveToFolder",
        label: "Move to Folder",
        menu: &["Project"],
        shortcut: None,
        params: r#"{"id": item or folder id, "folder": folder id | null}"#,
        enabled: always_enabled,
        run: run_move_to_folder,
        journal: true,
    },
    CommandSpec {
        id: "project.check",
        label: "Check Project",
        menu: &["Project"],
        shortcut: None,
        params: "{}",
        enabled: always_enabled,
        run: run_check,
        journal: false,
    },
    CommandSpec {
        id: "project.inspect",
        label: "Inspect Project",
        menu: &["Project"],
        shortcut: None,
        params: "{}",
        enabled: always_enabled,
        run: run_inspect,
        journal: false,
    },
    CommandSpec {
        id: "disc.usage",
        label: "Estimate Disc Usage",
        menu: &["Disc"],
        shortcut: None,
        params: "{}",
        enabled: always_enabled,
        run: run_usage,
        journal: false,
    },
    CommandSpec {
        id: "disc.forgetFit",
        label: "Use the Usual Bit Rate",
        menu: &["Disc"],
        shortcut: None,
        params: r#"{} → {"forgot": bool (false: the rates of the project as it is were not lowered)} (M6.1616: takes back the lower rates that a build again to fit, build.start's "fit", gave the project as it is, disc.usage's fittedBytes: the next estimate and build work out the usual rates, and the video is converted at them again)"#,
        enabled: always_enabled,
        run: run_forget_fit,
        journal: false,
    },
];

/// M6.1616: the usual rates again for the project as it is, after a build again to fit lowered them.
fn run_forget_fit(session: &mut Session, _params: &Value) -> CommandResult {
    let forgot = disccraft_dvd::forget_fit(&session.project);
    Ok(serde_json::json!({ "forgot": forgot }))
}

/// Remove a whole object. Links that pointed at it become "not set"; an asset in use is not removed.
fn run_remove(session: &mut Session, params: &Value) -> CommandResult {
    let kind = opt_str(params, "kind")?.unwrap_or_default();
    let id = req_u64(params, "id")?;
    let project = &mut session.project;

    let result = match kind.as_str() {
        "asset" => project.remove_asset(AssetId(id)),
        "timeline" => project.remove_timeline(TimelineId(id)),
        "menu" => project.remove_menu(MenuId(id)),
        "slideshow" => project.remove_slideshow(id),
        "playlist" => project.remove_playlist(id),
        "chapterPlaylist" => project.remove_chapter_playlist(id),
        // M6.1531: as Rename says it (it named nothing where "kind" was left out).
        _ => {
            return Err(
                "parameter \"kind\" must be \"asset\", \"timeline\", \"menu\", \"slideshow\", \"playlist\" or \"chapterPlaylist\""
                    .to_string(),
            );
        }
    };
    result.map_err(|error| error.to_string())?;

    Ok(empty_object())
}

/// Copies a menu (with its pages), a timeline, a slideshow, a playlist or a chapter playlist (Encore: Copy and
/// Paste in the Project panel): the copy has a name of its own and sits in the same folder.
fn run_duplicate(session: &mut Session, params: &Value) -> CommandResult {
    use disccraft_project::Duplicate;
    let kind = req_str(params, "kind")?;
    let id = req_u64(params, "id")?;
    let original = match kind.as_str() {
        "timeline" => Duplicate::Timeline(TimelineId(id)),
        "menu" => Duplicate::Menu(MenuId(id)),
        "slideshow" => Duplicate::Slideshow(id),
        "playlist" => Duplicate::Playlist(id),
        "chapterPlaylist" => Duplicate::ChapterPlaylist(id),
        other => return Err(format!("parameter \"kind\" cannot be duplicated: {other}")),
    };
    let copy = session
        .project
        .duplicate(original)
        .map_err(|error| error.to_string())?;
    Ok(object(&[
        ("kind", Value::String(kind)),
        ("id", Value::from(copy.id())),
    ]))
}

fn run_rename(session: &mut Session, params: &Value) -> CommandResult {
    let kind = opt_str(params, "kind")?.unwrap_or_default();
    let id = req_u64(params, "id")?;
    let name = opt_str(params, "name")?.unwrap_or_default();
    let name = name.trim();

    if name.is_empty() {
        return Err("parameter \"name\" must not be empty".to_string());
    }

    match kind.as_str() {
        "asset" => match session.project.assets.get_mut(&AssetId(id)) {
            Some(asset) => asset.name = name.to_string(),
            None => return Err(format!("asset {id} does not exist")),
        },
        "timeline" => match session.project.timeline_mut(TimelineId(id)) {
            Some(timeline) => timeline.name = name.to_string(),
            None => return Err(format!("timeline {id} does not exist")),
        },
        "menu" => match session.project.menu_mut(MenuId(id)) {
            Some(menu) => menu.name = name.to_string(),
            None => return Err(format!("menu {id} does not exist")),
        },
        "slideshow" => match session.project.slideshow_mut(id) {
            Some(slideshow) => slideshow.name = name.to_string(),
            None => return Err(format!("slideshow {id} does not exist")),
        },
        "playlist" => match session.project.playlist_mut(id) {
            Some(playlist) => playlist.name = name.to_string(),
            None => return Err(format!("playlist {id} does not exist")),
        },
        "chapterPlaylist" => match session.project.chapter_playlist_mut(id) {
            Some(playlist) => playlist.name = name.to_string(),
            None => return Err(format!("chapter playlist {id} does not exist")),
        },
        _ => {
            return Err(
                "parameter \"kind\" must be \"asset\", \"timeline\", \"menu\", \"slideshow\", \"playlist\" or \"chapterPlaylist\""
                    .to_string(),
            );
        }
    }

    Ok(empty_object())
}

/// The longest description of a timeline or menu, in characters.
const MAX_DESCRIPTION_CHARS: usize = 4096;

fn run_set_description(session: &mut Session, params: &Value) -> CommandResult {
    let kind = opt_str(params, "kind")?.unwrap_or_default();
    let id = req_u64(params, "id")?;
    let description = opt_str(params, "description")?
        .ok_or_else(|| "parameter \"description\" must be a string".to_string())?;
    if description.chars().count() > MAX_DESCRIPTION_CHARS {
        return Err(format!(
            "the description is longer than {MAX_DESCRIPTION_CHARS} characters"
        ));
    }
    let slot = match kind.as_str() {
        "asset" => session
            .project
            .assets
            .get_mut(&AssetId(id))
            .map(|asset| &mut asset.description),
        "timeline" => session
            .project
            .timeline_mut(TimelineId(id))
            .map(|timeline| &mut timeline.description),
        "menu" => session
            .project
            .menu_mut(MenuId(id))
            .map(|menu| &mut menu.description),
        "slideshow" => session
            .project
            .slideshow_mut(id)
            .map(|slideshow| &mut slideshow.description),
        "chapterPlaylist" => session
            .project
            .chapter_playlist_mut(id)
            .map(|playlist| &mut playlist.description),
        _ => {
            return Err(
                "parameter \"kind\" must be \"asset\", \"timeline\", \"menu\", \"slideshow\" or \"chapterPlaylist\""
                    .to_string(),
            );
        }
    };
    let Some(slot) = slot else {
        return Err(format!("{kind} {id} does not exist"));
    };
    *slot = description;
    Ok(empty_object())
}

fn run_usage(session: &mut Session, _params: &Value) -> CommandResult {
    // M6.1431: its questions are all of the files as they are now (as the check's): each file is looked at once. The
    // estimate asked the system for the size and time of each of 1,000 files a thousand times.
    let _look = disccraft_transcode::OneLook::new();
    // M6.1370: one look at the project for the estimate and each clip's share, which ask the same of its files.
    let _same = disccraft_dvd::ProjectLook::new(&session.project);
    // M6.1658: a slideshow rendered into the project's cache as large as its pictures came out.
    let _shows = super::build::shows_in(session);
    let e = disccraft_check::usage(&session.project)?;
    // M6.1357: about what each clip takes (the Encoded of a clip's sheet in Properties, as Encore's).
    let clips: Vec<Value> = session
        .project
        .timelines
        .values()
        .map(|timeline| {
            // (M6.1712: an SD Blu-ray's title of another format at the rate it is encoded at.)
            let project = &session.project;
            let rate = if e.hd_on_sd_bitrate > 0 && disccraft_dvd::hd_on_sd(project, timeline) {
                disccraft_dvd::hd_on_sd_title_bitrate(project, timeline, e.hd_on_sd_bitrate)
            } else {
                e.video_bitrate
            };
            let sizes = disccraft_dvd::clip_sizes(&session.project, timeline, rate);
            serde_json::json!({
                "timeline": timeline.id.0,
                "videos": sizes.videos,
                "audio": sizes.sounds,
            })
        })
        .collect();
    Ok(serde_json::json!({
        "capacityBytes": e.capacity_bytes,
        "estimatedBytes": e.estimated_bytes,
        "passthroughBytes": e.passthrough_bytes,
        "romBytes": e.rom_bytes,
        // M6.930: the menus and the subtitles (in estimatedBytes).
        "menuBytes": e.menu_bytes,
        "subtitleBytes": e.subtitle_bytes,
        "transcodeSeconds": e.transcode_seconds,
        "videoBitrate": e.video_bitrate,
        "fits": e.estimated_bytes <= e.capacity_bytes,
        // M6.1616: what the rates are lowered to take off the disc after a build that came out too large (0: the usual
        // rates; disc.forgetFit takes them back).
        "fittedBytes": e.fitted_bytes,
        // M6.498: what multiplexing adds (in estimatedBytes), and a DVD9's layers at a manual layer break.
        "muxBytes": e.mux_bytes,
        // M6.1694: what the file system and the navigation files take (in estimatedBytes).
        "fileSystemBytes": e.file_system_bytes,
        "layers": e.layers.map(|layers| serde_json::json!({
            "layer0Bytes": layers.layer0_bytes,
            "layer0MaxBytes": layers.layer0_max,
            "layer1Bytes": layers.layer1_bytes,
        })),
        "timelines": e
            .timelines
            .iter()
            .map(|(id, bytes)| serde_json::json!({ "timeline": id.0, "bytes": bytes }))
            .collect::<Vec<_>>(),
        "clips": clips,
    }))
}

fn run_check(session: &mut Session, _params: &Value) -> CommandResult {
    // Whole-project checks: model invariants, reachability, navigation and disc capacity (M6.1658: a slideshow rendered
    // into the project's cache as large as its pictures came out).
    let _shows = super::build::shows_in(session);
    let problems = disccraft_check::check_project(&session.project);

    let errors = u64::try_from(
        problems
            .iter()
            .filter(|problem| problem.severity == Severity::Error)
            .count(),
    )
    .map_err(|_| "too many problems".to_string())?;

    let warnings = u64::try_from(
        problems
            .iter()
            .filter(|problem| problem.severity == Severity::Warning)
            .count(),
    )
    .map_err(|_| "too many problems".to_string())?;

    let problems_value = serde_json::to_value(&problems).map_err(|error| error.to_string())?;

    Ok(object(&[
        ("errors", Value::from(errors)),
        ("warnings", Value::from(warnings)),
        ("problems", problems_value),
    ]))
}

fn run_inspect(session: &mut Session, _params: &Value) -> CommandResult {
    serde_json::to_value(&session.project).map_err(|error| error.to_string())
}

/// Encore's folders of the Project panel.
fn run_create_folder(session: &mut Session, params: &Value) -> CommandResult {
    let name = opt_str(params, "name")?;
    let parent = opt_u64(params, "parent")?;
    let id = session
        .project
        .add_folder(name, parent)
        .map_err(|error| error.to_string())?;
    Ok(object(&[("folder", Value::from(id))]))
}

fn run_rename_folder(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "folder")?;
    let name = req_str(params, "name")?;
    session
        .project
        .rename_folder(id, &name)
        .map_err(|error| error.to_string())?;
    Ok(empty_object())
}

fn run_remove_folder(session: &mut Session, params: &Value) -> CommandResult {
    let id = req_u64(params, "folder")?;
    // M6.1269: Encore's Clear of a folder takes what is in it too (refused while something outside uses an asset in
    // it).
    let removed = if opt_bool(params, "withContents")?.unwrap_or(false) {
        session.project.remove_folder_with_contents(id)
    } else {
        session.project.remove_folder(id)
    };
    removed.map_err(|error| error.to_string())?;
    Ok(empty_object())
}

/// Moves an item or a folder into a folder (`"folder": null` moves it to the root).
fn run_move_to_folder(session: &mut Session, params: &Value) -> CommandResult {
    let item = req_u64(params, "id")?;
    let folder = match params.get("folder") {
        None | Some(Value::Null) => None,
        Some(_) => Some(req_u64(params, "folder")?),
    };
    session
        .project
        .move_to_folder(item, folder)
        .map_err(|error| error.to_string())?;
    Ok(empty_object())
}

#[cfg(test)]
mod tests {
    use crate::Session;
    use disccraft_project::{AssetId, MenuId, TimelineId};
    use serde_json::{Map, Value, json};
    use std::error::Error;
    use std::fs;

    /// Encore's Copy and Paste of a project item: the copy has a name of its own, and one undo takes it away.
    #[test]
    fn an_item_is_duplicated_and_undone() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let menu = session
            .execute("menu.create", &json!({"name": "Top"}))?
            .get("menu")
            .and_then(Value::as_u64)
            .ok_or("no menu")?;
        let made = session.execute("project.duplicate", &json!({"kind": "menu", "id": menu}))?;
        let copy = made.get("id").and_then(Value::as_u64).ok_or("no id")?;
        assert_ne!(copy, menu);
        assert_eq!(made.get("kind"), Some(&json!("menu")));
        assert_eq!(
            session
                .project
                .menu(MenuId(copy))
                .map(|menu| menu.name.clone()),
            // M6.1444: as Encore names a copy (it was "Top 2").
            Some("Top copy".to_owned())
        );
        assert_eq!(session.project.menus.len(), 2);
        // Assets are not copied, nor what is not there.
        assert!(
            session
                .execute("project.duplicate", &json!({"kind": "asset", "id": 1}))
                .is_err()
        );
        assert!(
            session
                .execute("project.duplicate", &json!({"kind": "timeline", "id": 999}))
                .is_err()
        );
        session.execute("edit.undo", &Value::Null)?;
        assert_eq!(session.project.menus.len(), 1);
        assert!(session.project.menu(MenuId(copy)).is_none());
        Ok(())
    }

    /// M6.1531: a Delete of a kind there is not (or of none) names the kinds, as Rename does; it said "is not
    /// removable: " and nothing after it where "kind" was left out.
    #[test]
    fn a_delete_of_no_kind_names_the_kinds() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let menu = session
            .execute("menu.create", &json!({"name": "Top"}))?
            .get("menu")
            .and_then(Value::as_u64)
            .ok_or("no menu")?;
        let kinds = "parameter \"kind\" must be \"asset\", \"timeline\", \"menu\", \"slideshow\", \"playlist\" or \
                     \"chapterPlaylist\"";
        for params in [json!({"id": menu}), json!({"kind": "button", "id": menu})] {
            let error = session
                .execute("project.remove", &params)
                .err()
                .ok_or("removed")?;
            assert_eq!(error, kinds, "{params}");
        }
        assert_eq!(session.project.menus.len(), 1);
        Ok(())
    }

    #[test]
    fn folders_are_created_filled_and_undone() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let menu = session
            .execute("menu.create", &json!({"name": "Main"}))?
            .get("menu")
            .and_then(Value::as_u64)
            .ok_or("no menu id")?;
        let folder = session
            .execute("project.createFolder", &json!({"name": "Menus"}))?
            .get("folder")
            .and_then(Value::as_u64)
            .ok_or("no folder id")?;
        session.execute(
            "project.moveToFolder",
            &json!({"id": menu, "folder": folder}),
        )?;
        assert_eq!(session.project.folder_of(menu), Some(folder));
        session.execute(
            "project.renameFolder",
            &json!({"folder": folder, "name": "All menus"}),
        )?;
        assert_eq!(
            session
                .project
                .folders
                .get(&folder)
                .map(|f| f.name.as_str()),
            Some("All menus")
        );
        assert!(
            session
                .execute("project.moveToFolder", &json!({"id": menu, "folder": 999}))
                .is_err()
        );
        session.execute("project.moveToFolder", &json!({"id": menu, "folder": null}))?;
        assert_eq!(session.project.folder_of(menu), None);
        session.undo()?;
        assert_eq!(session.project.folder_of(menu), Some(folder));
        session.execute("project.removeFolder", &json!({"folder": folder}))?;
        assert!(session.project.folders.is_empty());
        assert_eq!(session.project.folder_of(menu), None);
        assert!(session.project.menus.contains_key(&MenuId(menu)));
        // M6.1269: with what is in it, as Encore clears a folder; one undo puts both back.
        let folder = session
            .execute("project.createFolder", &json!({"name": "Menus"}))?
            .get("folder")
            .and_then(Value::as_u64)
            .ok_or("folder id")?;
        session.execute(
            "project.moveToFolder",
            &json!({"id": menu, "folder": folder}),
        )?;
        session.execute(
            "project.removeFolder",
            &json!({"folder": folder, "withContents": true}),
        )?;
        assert!(session.project.folders.is_empty());
        assert!(!session.project.menus.contains_key(&MenuId(menu)));
        session.undo()?;
        assert_eq!(session.project.folder_of(menu), Some(folder));
        Ok(())
    }

    #[test]
    fn descriptions_are_set_and_undone() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let menu = session
            .execute("menu.create", &json!({"name": "Main"}))?
            .get("menu")
            .and_then(Value::as_u64)
            .ok_or("menu id")?;
        session.execute(
            "project.setDescription",
            &json!({"kind": "menu", "id": menu, "description": "Top menu
with four buttons"}),
        )?;
        let description = |session: &Session| {
            session
                .project
                .menu(MenuId(menu))
                .map(|menu| menu.description.clone())
        };
        assert_eq!(
            description(&session).as_deref(),
            Some(
                "Top menu
with four buttons"
            )
        );
        for params in [
            json!({"kind": "asset", "id": menu, "description": "x"}),
            json!({"kind": "menu", "id": 999, "description": "x"}),
            json!({"kind": "menu", "id": menu}),
            json!({"kind": "menu", "id": menu, "description": "x".repeat(4097)}),
        ] {
            assert!(session.execute("project.setDescription", &params).is_err());
        }
        session.undo()?;
        assert_eq!(description(&session).as_deref(), Some(""));
        Ok(())
    }

    fn obj(entries: &[(&str, Value)]) -> Value {
        let mut map = Map::new();
        for (key, value) in entries {
            map.insert((*key).to_string(), (*value).clone());
        }
        Value::Object(map)
    }

    /// A folder of the test's own, removed with the value (M6.629).
    fn temp_dir(name: &str) -> Result<disccraft_test_support::TempDir, Box<dyn Error>> {
        Ok(disccraft_test_support::TempDir::new(&format!(
            "engine-{name}"
        ))?)
    }

    #[test]
    fn rename_every_object_kind() -> Result<(), Box<dyn Error>> {
        let dir = temp_dir("rename")?;
        let video = dir.join("movie.mp4");
        fs::write(&video, b"fake")?;

        let mut session = Session::new();
        session.execute("asset.import", &obj(&[("path", json!(video))]))?;
        session.execute("timeline.create", &obj(&[("asset", Value::from(1))]))?;
        session.execute("menu.create", &obj(&[]))?;
        session.execute("slideshow.create", &obj(&[]))?;
        session.execute("playlist.create", &obj(&[]))?;

        let cases = [
            ("asset", 1),
            ("timeline", 2),
            ("menu", 3),
            ("slideshow", 4),
            ("playlist", 5),
        ];

        for (kind, id) in cases {
            session.execute(
                "project.rename",
                &obj(&[
                    ("kind", json!(kind)),
                    ("id", Value::from(id)),
                    ("name", json!(" renamed ")),
                ]),
            )?;
        }

        assert_eq!(
            session
                .project
                .assets
                .get(&AssetId(1))
                .ok_or("missing asset")?
                .name,
            "renamed"
        );
        assert_eq!(
            session
                .project
                .timeline(TimelineId(2))
                .ok_or("missing timeline")?
                .name,
            "renamed"
        );
        assert_eq!(
            session.project.menu(MenuId(3)).ok_or("missing menu")?.name,
            "renamed"
        );
        assert_eq!(
            session
                .project
                .slideshow(4)
                .ok_or("missing slideshow")?
                .name,
            "renamed"
        );
        assert_eq!(
            session.project.playlist(5).ok_or("missing playlist")?.name,
            "renamed"
        );

        fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn rename_rejects_empty_name_and_unknown_kind() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        session.execute("menu.create", &obj(&[]))?;

        assert!(
            session
                .execute(
                    "project.rename",
                    &obj(&[
                        ("kind", json!("menu")),
                        ("id", Value::from(1)),
                        ("name", json!("  "))
                    ])
                )
                .is_err()
        );
        assert!(
            session
                .execute(
                    "project.rename",
                    &obj(&[
                        ("kind", json!("bin")),
                        ("id", Value::from(1)),
                        ("name", json!("x"))
                    ])
                )
                .is_err()
        );
        assert!(
            session
                .execute(
                    "project.rename",
                    &obj(&[
                        ("kind", json!("menu")),
                        ("id", Value::from(99)),
                        ("name", json!("x"))
                    ])
                )
                .is_err()
        );

        Ok(())
    }
}
