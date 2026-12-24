//! The whole colour set of a menu at once (Encore's Menu ▸ Edit Menu Color Set… dialog).

use crate::params::req_u64;
use crate::{CommandResult, CommandSpec, Session};
use disccraft_project::{ColorSet, MenuId};
use serde_json::Value;

use super::{always_enabled, empty_object};

pub(crate) const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "menucolorset.save",
        label: "New Menu Color Set",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"name": string, "colorSet": a colour set (as menu.replaceColorSet takes; 3 groups, a set from before, keep the third with it)}"#,
        enabled: always_enabled,
        run: run_save,
        journal: true,
    },
    CommandSpec {
        id: "menucolorset.delete",
        label: "Delete Menu Color Set",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"name": string}"#,
        enabled: always_enabled,
        run: run_delete,
        journal: true,
    },
    CommandSpec {
        id: "menucolorset.export",
        label: "Export Menu Color Set",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"path": string, "colorSet": a colour set, "name"?: string (the set's name in an Encore file)} (an Encore colour set file, .cs; DiscCraft's own when the path ends in .dcmenucolors)"#,
        enabled: always_enabled,
        run: run_export,
        journal: false,
    },
    CommandSpec {
        id: "menucolorset.read",
        label: "Read Menu Color Set",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"path": string} (an Encore colour set file, .cs, or DiscCraft's own, .dcmenucolors) -> {"colorSet": a colour set, "name": the file's name without its extension}"#,
        enabled: always_enabled,
        run: run_read,
        journal: false,
    },
    CommandSpec {
        id: "menu.replaceColorSet",
        label: "Replace Menu Color Set",
        menu: &["Menu"],
        shortcut: None,
        params: r##"{"menu": id, "colorSet": {"groups": [{"selected": [r, g, b], "activated": [r, g, b], "selectedOpacity"?: 0..100, "activatedOpacity"?: 0..100, "sameActivated"?: bool, "more"?: [{"selected": [r, g, b], "selectedOpacity"?: 0..100, "activated": [r, g, b], "activatedOpacity"?: 0..100} x 2]} x 2 (Encore's; the menu keeps its third, or x 3 to change it on a menu that has a button in group 3, made before)], "normal"?: {"color": [r, g, b], "opacity": 0..100}, "normalMore"?: [{"color": [r, g, b], "opacity": 0..100} x 2]} | null (automatic), "menuDefault"?: bool (on the project's Menu Default, which "colorSet" becomes for every menu on it; without "colorSet" the menu takes it), "colorSetName"?: string (on that named set of the project, shared the same way; not with "menuDefault")}"##,
        enabled: always_enabled,
        run: run_replace_color_set,
        journal: true,
    },
];

/// What a menu colour set file says it is.
const MENU_COLOR_SET_FORMAT: &str = "disccraft-menu-color-set";
/// The largest menu colour set file read.
const MAX_FILE_BYTES: u64 = 64 * 1024;

/// A `"colorSet"` parameter: a valid colour set.
fn color_set_param(params: &Value) -> Result<ColorSet, String> {
    let value = params
        .get("colorSet")
        .ok_or_else(|| "parameter \"colorSet\" is required".to_string())?;
    let set: ColorSet = serde_json::from_value(value.clone())
        .map_err(|error| format!("\"colorSet\" is not a colour set: {error}"))?;
    if !set.is_valid() {
        return Err("every opacity must be 0 to 100".to_string());
    }
    Ok(set)
}

/// Encore's New in the Menu Color Set dialog: keeps the set under a name in the project (M6.1377: one of that name is
/// replaced, and every menu on it changes).
fn run_save(session: &mut Session, params: &Value) -> CommandResult {
    let name = crate::params::req_str(params, "name")?;
    let set = color_set_param(params)?;
    session
        .project
        .save_menu_color_set(&name, set)
        .map_err(|error| error.to_string())?;
    Ok(empty_object())
}

/// Encore's Delete in the Menu Color Set dialog (M6.1377: the menus on the set go to Menu Default, as in Encore).
fn run_delete(session: &mut Session, params: &Value) -> CommandResult {
    let name = crate::params::req_str(params, "name")?;
    session
        .project
        .remove_menu_color_set(&name)
        .map_err(|error| error.to_string())?;
    Ok(empty_object())
}

/// Whether `path` names DiscCraft's own colour set file (`.dcmenucolors`, M6.289) rather than Encore's.
fn is_own_file(path: &str) -> bool {
    std::path::Path::new(path)
        .extension()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|extension| extension.eq_ignore_ascii_case("dcmenucolors"))
}

/// Encore's Export in the Menu Color Set dialog: the set as a file another menu or project reads. M6.1318: Encore's
/// colour set file (`.cs`, with `"name"` as the name in it: Encore writes the name of the set chosen, empty for
/// Automatic); DiscCraft's own JSON file (M6.289) when the path ends in `.dcmenucolors`.
fn run_export(_session: &mut Session, params: &Value) -> CommandResult {
    let path = crate::params::req_str(params, "path")?;
    let set = color_set_param(params)?;
    let text = if is_own_file(&path) {
        let file = serde_json::json!({
            "format": MENU_COLOR_SET_FORMAT,
            "version": 1,
            "colorSet": set,
        });
        serde_json::to_string_pretty(&file).map_err(|error| error.to_string())?
    } else {
        let name = crate::params::opt_str(params, "name")?.unwrap_or_default();
        disccraft_project::encore_color_set_file(&set, &name)
    };
    std::fs::write(&path, text).map_err(|error| format!("{path}: {error}"))?;
    Ok(serde_json::json!({ "path": path }))
}

/// Encore's Import in the Menu Color Set dialog: the set a file holds, and the file's name without its extension
/// (M6.1318: Encore names the imported set after the file, not the name in it). Encore's colour set file (`.cs`) or
/// DiscCraft's own (M6.289), told apart by what the file holds.
fn run_read(_session: &mut Session, params: &Value) -> CommandResult {
    let path = crate::params::req_str(params, "path")?;
    let size = std::fs::metadata(&path)
        .map_err(|error| format!("{path}: {error}"))?
        .len();
    if size > MAX_FILE_BYTES {
        return Err(format!("{path}: not a menu colour set file (too large)"));
    }
    let text = std::fs::read_to_string(&path).map_err(|error| format!("{path}: {error}"))?;
    let set = if disccraft_project::is_xml_color_set(&text) {
        let set = disccraft_project::read_encore_color_set(&text)
            .map_err(|error| format!("{path}: {error}"))?;
        if !set.is_valid() {
            return Err(format!("{path}: every opacity must be 0 to 100"));
        }
        set
    } else {
        let file: Value = serde_json::from_str(&text)
            .map_err(|_| format!("{path}: not a menu colour set file"))?;
        if file.get("format").and_then(Value::as_str) != Some(MENU_COLOR_SET_FORMAT) {
            return Err(format!("{path}: not a menu colour set file"));
        }
        color_set_param(&file).map_err(|error| format!("{path}: {error}"))?
    };
    let name = std::path::Path::new(&path)
        .file_stem()
        .map(|stem| stem.to_string_lossy().into_owned())
        .unwrap_or_default();
    Ok(serde_json::json!({ "colorSet": set, "name": name }))
}

/// M6.1298: how many highlight groups a colour set given as JSON has (2, Encore's, or 3, a set from before).
fn groups_given(value: &Value) -> usize {
    value
        .get("groups")
        .and_then(Value::as_array)
        .map_or(0, Vec::len)
}

/// The menu's colour set: automatic (`null`), its own, the project's Menu Default (`"menuDefault": true`, M6.1275:
/// one set for the project, as Encore's; a set given with it changes it for every menu on it), or one of the project's
/// named sets (`"colorSetName"`, M6.1377: shared the same way, as Encore's). The menu's pages follow
/// ([`disccraft_project::Project::follow_menu_settings`]). M6.1298: a set of two highlight groups (Encore's) keeps the
/// third group the menu (or the Menu Default) has; a third given that differs from it is taken only where a menu that
/// takes the set has a button in group 3 (made before), the others offer two groups.
fn run_replace_color_set(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let menu_default = crate::params::opt_bool(params, "menuDefault")?.unwrap_or(false);
    let named = crate::params::opt_str(params, "colorSetName")?.map(|name| name.trim().to_owned());
    if let Some(name) = &named {
        if menu_default {
            return Err("give \"menuDefault\" or \"colorSetName\", not both".to_string());
        }
        if !session.project.menu_color_sets.contains_key(name) {
            return Err(format!("there is no colour set \"{name}\""));
        }
    }
    let shared = menu_default || named.is_some();
    let mut set = match params.get("colorSet") {
        None | Some(Value::Null) if shared => None,
        None => {
            return Err(
                "parameter \"colorSet\" is required (a colour set, or null for automatic)"
                    .to_string(),
            );
        }
        Some(Value::Null) => None,
        Some(value) => {
            let set: ColorSet = serde_json::from_value(value.clone())
                .map_err(|error| format!("\"colorSet\" is not a colour set: {error}"))?;
            if !set.is_valid() {
                return Err("every opacity must be 0 to 100".to_string());
            }
            Some(set)
        }
    };
    let Some(menu) = session.project.menu(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    if let Some(set) = set.as_mut() {
        let project = &session.project;
        // The third group the menus that take the set have now.
        let named_set = named
            .as_ref()
            .and_then(|name| project.menu_color_sets.get(name).copied());
        let kept = match (project.menu_default_color_set, named_set) {
            (_, Some(named)) => named,
            (Some(shared), _) if menu_default => shared,
            _ => menu.color_set_or_default(),
        }
        .groups[2];
        let given = params.get("colorSet").map_or(0, groups_given);
        if given < 3 {
            set.groups[2] = kept;
        } else if set.groups[2] != kept {
            let mut takers = std::iter::once(menu_id).chain(
                project
                    .menus
                    .values()
                    .filter(|other| {
                        (menu_default
                            && other.color_set_kind()
                                == disccraft_project::MenuColorSetKind::MenuDefault)
                            || (named.is_some() && other.named_color_set() == named.as_deref())
                    })
                    .map(|other| other.id),
            );
            if !takers.any(|id| project.uses_third_highlight_group(id)) {
                return Err(
                    "a colour set has two highlight groups, as Encore's: give \"groups\" two (a third only on a \
                     menu that has a button in group 3, made before)"
                        .to_string(),
                );
            }
        }
    }
    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    // Group 1's selected colour is also the menu's highlight colour (the automatic set is made of it).
    if let Some(first) = set.as_ref().and_then(|set| set.groups.first()) {
        menu.highlight_color = first.selected;
    }
    if let Some(name) = named {
        session
            .project
            .use_named_color_set(menu_id, &name, set)
            .map_err(|error| error.to_string())?;
    } else if menu_default {
        let _ = session.project.use_menu_default(menu_id, set);
    } else {
        // A set given without Menu Default or a name is the menu's own (Custom); none, automatic.
        menu.own_color_set = set.is_some();
        menu.color_set_name = None;
        menu.color_set = set;
    }
    Ok(empty_object())
}

#[cfg(test)]
mod tests {
    use crate::Session;
    use disccraft_project::{ColorSet, HighlightGroup, MenuId, NormalColor};
    use serde_json::json;
    use std::error::Error;

    /// M6.289: a menu colour set is kept in the project under a name and deleted; written to a file and read
    /// back the same (M6.1318: Encore's file too); a file of another kind and a bad set are refused.
    #[test]
    fn named_sets_and_files() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let mut group = HighlightGroup::new([200, 10, 10], [10, 200, 10]);
        group.selected_opacity = 60;
        let set = ColorSet {
            groups: [group; 3],
            normal: NormalColor {
                color: [9, 9, 9],
                opacity: 0,
            },
            normal_more: None,
        };
        session.execute(
            "menucolorset.save",
            &json!({ "name": " Warm ", "colorSet": set }),
        )?;
        assert_eq!(session.project.menu_color_sets.get("Warm"), Some(&set));
        let dir =
            std::env::temp_dir().join(format!("disccraft-menu-colors-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let file = dir.join("warm.dcmenucolors");
        session.execute(
            "menucolorset.export",
            &json!({ "path": file, "colorSet": set }),
        )?;
        let read = session.execute("menucolorset.read", &json!({ "path": file }))?;
        let back: ColorSet =
            serde_json::from_value(read.get("colorSet").cloned().ok_or("no set")?)?;
        assert_eq!(back, set);
        assert_eq!(read.get("name"), Some(&json!("warm")));
        // M6.1318: Encore's colour set file (.cs) with the set's name in it, read back as the same set (60 % is
        // contrast 9, read as 60 %) under the file's name; what the file holds decides how it is read.
        let encore = dir.join("Studio Warm.cs");
        session.execute(
            "menucolorset.export",
            &json!({ "path": encore, "colorSet": set, "name": "Warm & dark" }),
        )?;
        let text = std::fs::read_to_string(&encore)?;
        assert!(text.starts_with("<?xml version='1.0'?>\n<prop.map version='4'>\n"));
        assert!(text.contains("<string>Warm &amp; dark</string>"));
        assert!(text.contains("<ustring>adobe_dvd_color_set</ustring>"));
        let read = session.execute("menucolorset.read", &json!({ "path": encore }))?;
        assert_eq!(read.get("name"), Some(&json!("Studio Warm")));
        let back: ColorSet =
            serde_json::from_value(read.get("colorSet").cloned().ok_or("no set")?)?;
        assert_eq!(back, set);
        let renamed = dir.join("swapped.dcmenucolors");
        std::fs::copy(&encore, &renamed)?;
        let read = session.execute("menucolorset.read", &json!({ "path": renamed }))?;
        assert_eq!(read.get("colorSet"), Some(&serde_json::to_value(set)?));
        std::fs::write(&encore, text.replace("adobe_dvd_color_set", "other_set"))?;
        assert!(
            session
                .execute("menucolorset.read", &json!({ "path": encore }))
                .is_err()
        );
        let other = dir.join("other.json");
        std::fs::write(&other, r#"{"format": "something-else", "colorSet": {}}"#)?;
        assert!(
            session
                .execute("menucolorset.read", &json!({ "path": other }))
                .is_err()
        );
        let mut bad = set;
        bad.normal.opacity = 101;
        assert!(
            session
                .execute(
                    "menucolorset.save",
                    &json!({ "name": "Bad", "colorSet": bad })
                )
                .is_err()
        );
        assert!(
            session
                .execute(
                    "menucolorset.save",
                    &json!({ "name": " ", "colorSet": set })
                )
                .is_err()
        );
        session.execute("menucolorset.delete", &json!({ "name": "Warm" }))?;
        assert!(session.project.menu_color_sets.is_empty());
        assert!(
            session
                .execute("menucolorset.delete", &json!({ "name": "Warm" }))
                .is_err()
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn the_whole_set_is_replaced_in_one_step() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let created = session.execute("menu.create", &json!({"name": "Main"}))?;
        let menu = created
            .get("menu")
            .and_then(serde_json::Value::as_u64)
            .ok_or("no menu id")?;
        let mut group = HighlightGroup::new([10, 20, 30], [40, 50, 60]);
        group.selected_opacity = 47;
        group.same_activated = true;
        // M6.1298: the third group as the menu has it (no button of the menu is in it, so it is not changed here).
        let third = session
            .project
            .menu(MenuId(menu))
            .ok_or("menu")?
            .color_set_or_default()
            .groups[2];
        let set = ColorSet {
            groups: [group, group, third],
            normal: NormalColor {
                color: [1, 2, 3],
                opacity: 20,
            },
            normal_more: Some(
                [NormalColor {
                    color: [4, 5, 6],
                    opacity: 30,
                }; 2],
            ),
        };
        session.execute(
            "menu.replaceColorSet",
            &json!({"menu": menu, "colorSet": serde_json::to_value(set)?}),
        )?;
        let stored = session.project.menu(MenuId(menu)).ok_or("menu")?;
        assert_eq!(stored.color_set, Some(set));
        assert_eq!(stored.highlight_color, [10, 20, 30]);
        // Back to automatic.
        session.execute(
            "menu.replaceColorSet",
            &json!({"menu": menu, "colorSet": null}),
        )?;
        assert_eq!(
            session.project.menu(MenuId(menu)).ok_or("menu")?.color_set,
            None
        );
        session.execute("edit.undo", &json!({}))?;
        assert_eq!(
            session.project.menu(MenuId(menu)).ok_or("menu")?.color_set,
            Some(set)
        );
        // Bad sets change nothing.
        let mut bad = serde_json::to_value(set)?;
        bad["normal"]["opacity"] = json!(101);
        let mut bad_more = serde_json::to_value(set)?;
        bad_more["normalMore"][1]["opacity"] = json!(101);
        for params in [
            json!({"menu": menu}),
            json!({"menu": menu, "colorSet": {"groups": []}}),
            json!({"menu": menu, "colorSet": bad}),
            json!({"menu": menu, "colorSet": bad_more}),
            json!({"menu": 999, "colorSet": null}),
        ] {
            assert!(
                session.execute("menu.replaceColorSet", &params).is_err(),
                "{params}"
            );
        }
        Ok(())
    }

    /// M6.1275: Menu Default is one set of the project (Encore's). A menu put on it takes the project's; a set given
    /// with it, or a colour a command changes in one menu on it, changes every menu on it in one step to undo; a menu
    /// of its own and an automatic one keep theirs; Automatic or a set of its own takes a menu off it.
    #[test]
    fn menu_default_is_one_set_of_the_project() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let mut menus = Vec::new();
        for name in ["One", "Two", "Own", "Plain"] {
            let created = session.execute("menu.create", &json!({ "name": name }))?;
            menus.push(
                created
                    .get("menu")
                    .and_then(serde_json::Value::as_u64)
                    .ok_or("id")?,
            );
        }
        let [one, two, own, plain] = <[u64; 4]>::try_from(menus).map_err(|_| "four menus")?;
        let color = |session: &Session, id: u64| {
            session
                .project
                .menu(MenuId(id))
                .and_then(|menu| menu.color_set)
        };
        // M6.1298: the third group as the menus have it (none of their buttons is in it, so it is not changed here).
        let third = session
            .project
            .menu(MenuId(one))
            .ok_or("menu")?
            .color_set_or_default()
            .groups[2];
        let red_group = HighlightGroup::new([255, 0, 0], [255, 0, 0]);
        let red = ColorSet {
            groups: [red_group, red_group, third],
            normal: NormalColor::default(),
            normal_more: None,
        };
        let blue_group = HighlightGroup::new([0, 0, 255], [0, 0, 255]);
        let blue = ColorSet {
            groups: [blue_group, blue_group, third],
            ..red
        };
        session.execute(
            "menu.replaceColorSet",
            &json!({ "menu": own, "colorSet": blue }),
        )?;
        session.execute(
            "menu.replaceColorSet",
            &json!({ "menu": one, "colorSet": red, "menuDefault": true }),
        )?;
        session.execute(
            "menu.replaceColorSet",
            &json!({ "menu": two, "menuDefault": true }),
        )?;
        assert_eq!(session.project.menu_default_color_set, Some(red));
        assert_eq!(color(&session, two), Some(red), "takes the project's");
        // One group's colour changed in one menu on it (menu.setColorSet): every menu's on it, in one step.
        let steps = session.undo_depth();
        session.execute(
            "menu.setColorSet",
            &json!({ "menu": two, "group": 2, "selected": "#00ff00" }),
        )?;
        assert_eq!(session.undo_depth(), steps + 1);
        let changed = color(&session, one).ok_or("set")?;
        assert_eq!(changed.groups[1].selected, [0, 255, 0]);
        assert_eq!(color(&session, two), Some(changed));
        assert_eq!(session.project.menu_default_color_set, Some(changed));
        assert_eq!(color(&session, own), Some(blue));
        assert_eq!(color(&session, plain), None);
        session.execute("edit.undo", &json!({}))?;
        assert_eq!(color(&session, one), Some(red));
        assert_eq!(color(&session, two), Some(red));
        // A set given with Menu Default is every menu's on it.
        session.execute(
            "menu.replaceColorSet",
            &json!({ "menu": two, "colorSet": blue, "menuDefault": true }),
        )?;
        assert_eq!(color(&session, one), Some(blue));
        // Off it: automatic, or a set of its own; the others stay on it.
        session.execute(
            "menu.replaceColorSet",
            &json!({ "menu": one, "colorSet": null }),
        )?;
        session.execute(
            "menu.replaceColorSet",
            &json!({ "menu": two, "colorSet": red }),
        )?;
        // One colour given to an automatic menu makes a set of its own, not the Menu Default's.
        session.execute(
            "menu.setColorSet",
            &json!({ "menu": plain, "group": 1, "selected": "#123456" }),
        )?;
        let menu = |id: u64| session.project.menu(MenuId(id)).ok_or("menu");
        assert_eq!(
            [menu(one)?, menu(two)?, menu(own)?, menu(plain)?].map(|menu| menu.color_set_kind()),
            [
                disccraft_project::MenuColorSetKind::Automatic,
                disccraft_project::MenuColorSetKind::Custom,
                disccraft_project::MenuColorSetKind::Custom,
                disccraft_project::MenuColorSetKind::Custom,
            ]
        );
        assert_eq!(session.project.menu_default_color_set, Some(blue), "kept");
        Ok(())
    }

    /// M6.1377: a named set is one set of the project that its menus share, as in Encore (docs/encore-behavior.md
    /// 9.58). A menu put on it takes it; a set given with it, a colour a command changes in one menu on it, or the
    /// set saved again changes every menu on it in one step to undo; a menu of its own and an automatic one keep
    /// theirs; deleting it puts its menus on Menu Default; a name the project does not have is refused.
    #[test]
    fn named_sets_are_shared_by_the_menus_on_them() -> Result<(), Box<dyn Error>> {
        use disccraft_project::MenuColorSetKind;
        let mut session = Session::new();
        let mut menus = Vec::new();
        for name in ["One", "Two", "Own", "Plain"] {
            let created = session.execute("menu.create", &json!({ "name": name }))?;
            menus.push(
                created
                    .get("menu")
                    .and_then(serde_json::Value::as_u64)
                    .ok_or("id")?,
            );
        }
        let [one, two, own, plain] = <[u64; 4]>::try_from(menus).map_err(|_| "four menus")?;
        let color = |session: &Session, id: u64| {
            session
                .project
                .menu(MenuId(id))
                .and_then(|menu| menu.color_set)
        };
        let kind = |session: &Session, id: u64| {
            session
                .project
                .menu(MenuId(id))
                .map(disccraft_project::Menu::color_set_kind)
        };
        let third = session
            .project
            .menu(MenuId(one))
            .ok_or("menu")?
            .color_set_or_default()
            .groups[2];
        let one_color = |color: [u8; 3]| ColorSet {
            groups: [
                HighlightGroup::new(color, color),
                HighlightGroup::new(color, color),
                third,
            ],
            normal: NormalColor::default(),
            normal_more: None,
        };
        let (red, green, blue) = (
            one_color([255, 0, 0]),
            one_color([0, 255, 0]),
            one_color([0, 0, 255]),
        );
        session.execute(
            "menucolorset.save",
            &json!({ "name": "Warm", "colorSet": red }),
        )?;
        session.execute(
            "menu.replaceColorSet",
            &json!({ "menu": own, "colorSet": blue }),
        )?;
        session.execute(
            "menu.replaceColorSet",
            &json!({ "menu": one, "colorSetName": "Warm" }),
        )?;
        assert_eq!(kind(&session, one), Some(MenuColorSetKind::Named));
        assert_eq!(color(&session, one), Some(red), "takes the set");
        // Put on it with a set (Encore's dialog with the set chosen, then OK): every menu's on it, in one step.
        let steps = session.undo_depth();
        session.execute(
            "menu.replaceColorSet",
            &json!({ "menu": two, "colorSet": green, "colorSetName": "Warm" }),
        )?;
        assert_eq!(session.undo_depth(), steps + 1);
        assert_eq!(session.project.menu_color_sets.get("Warm"), Some(&green));
        assert_eq!(color(&session, one), Some(green));
        assert_eq!(color(&session, two), Some(green));
        // One group's colour changed in one menu on it.
        session.execute(
            "menu.setColorSet",
            &json!({ "menu": one, "group": 2, "selected": "#123456" }),
        )?;
        let changed = color(&session, two).ok_or("set")?;
        assert_eq!(changed.groups[1].selected, [0x12, 0x34, 0x56]);
        assert_eq!(color(&session, one), Some(changed));
        assert_eq!(session.project.menu_color_sets.get("Warm"), Some(&changed));
        session.execute("edit.undo", &json!({}))?;
        assert_eq!(color(&session, one), Some(green));
        assert_eq!(color(&session, two), Some(green));
        // The set saved again under its name.
        session.execute(
            "menucolorset.save",
            &json!({ "name": "Warm", "colorSet": red }),
        )?;
        assert_eq!(color(&session, one), Some(red));
        assert_eq!(color(&session, two), Some(red));
        assert_eq!(color(&session, own), Some(blue));
        assert_eq!(color(&session, plain), None);
        // A name the project does not have, or with Menu Default, is refused.
        for params in [
            json!({ "menu": plain, "colorSetName": "Nothing" }),
            json!({ "menu": plain, "colorSetName": "Warm", "menuDefault": true }),
        ] {
            assert!(
                session.execute("menu.replaceColorSet", &params).is_err(),
                "{params}"
            );
        }
        // Deleted: its menus go to Menu Default, in one step to undo.
        let steps = session.undo_depth();
        session.execute("menucolorset.delete", &json!({ "name": "Warm" }))?;
        assert_eq!(session.undo_depth(), steps + 1);
        assert_eq!(
            [one, two, own, plain].map(|id| kind(&session, id)),
            [
                Some(MenuColorSetKind::MenuDefault),
                Some(MenuColorSetKind::MenuDefault),
                Some(MenuColorSetKind::Custom),
                Some(MenuColorSetKind::Automatic)
            ]
        );
        session.execute("edit.undo", &json!({}))?;
        assert_eq!(kind(&session, two), Some(MenuColorSetKind::Named));
        // A set of its own takes a menu off it.
        session.execute(
            "menu.replaceColorSet",
            &json!({ "menu": two, "colorSet": blue }),
        )?;
        assert_eq!(kind(&session, two), Some(MenuColorSetKind::Custom));
        assert_eq!(color(&session, one), Some(red));
        Ok(())
    }
}
