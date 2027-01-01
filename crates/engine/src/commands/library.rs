//! Library commands: DiscCraft's built-in menu, button and background presets.

use crate::params::{opt_str, req_str, req_u64};
use crate::{CommandResult, CommandSpec, Session};
use disccraft_project::{
    ButtonSpec, ChapterIndexLabels, LIBRARY, LibraryKind, MenuId, MenuSpec, TimelineId,
};
use serde_json::Value;

use super::{always_enabled, object};

/// Library command specifications.
pub(crate) const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "library.list",
        label: "Library Items",
        menu: &["Library"],
        shortcut: None,
        params: "{}",
        enabled: always_enabled,
        run: run_list,
        journal: false,
    },
    CommandSpec {
        id: "library.newMenu",
        label: "New Menu from Library",
        menu: &["Library"],
        shortcut: None,
        params: r#"{"preset"?: string, "spec"?: MenuSpec, "name"?: string, "base"?: string, "labels"?: [string], "popup"?: bool}"#,
        enabled: always_enabled,
        run: run_new_menu,
        journal: true,
    },
    CommandSpec {
        id: "library.place",
        label: "Place Library Button",
        menu: &["Library"],
        shortcut: None,
        params: r#"{"menu": id, "preset"?: string, "button"?: ButtonSpec, "label"?: string, "x"?: n, "y"?: n (the button's centre, frame pixels: where it was dropped; left out: down then across from the title-safe corner, clear of the buttons)}"#,
        enabled: always_enabled,
        run: run_place,
        journal: true,
    },
    CommandSpec {
        id: "library.chapterIndex",
        label: "Create Chapter Index",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"timeline": id, "name": string, "perPage"?: count, "labels"?: [string], "previous"?: string, "next"?: string}"#,
        enabled: always_enabled,
        run: run_chapter_index,
        journal: true,
    },
    CommandSpec {
        id: "library.setBackground",
        label: "Set Library Background",
        menu: &["Library"],
        shortcut: None,
        params: r#"{"menu": id, "preset": string}"#,
        enabled: always_enabled,
        run: run_set_background,
        journal: true,
    },
];

fn hex(color: [u8; 3]) -> String {
    let [r, g, b] = color;
    format!("#{r:02X}{g:02X}{b:02X}")
}

fn kind_name(kind: LibraryKind) -> &'static str {
    match kind {
        LibraryKind::Menu => "menu",
        LibraryKind::Button => "button",
        LibraryKind::Background => "background",
    }
}

fn run_list(_session: &mut Session, _params: &Value) -> CommandResult {
    let items = LIBRARY
        .iter()
        .map(|item| {
            let buttons = item
                .buttons
                .iter()
                .map(|button| {
                    object(&[
                        ("label", Value::from(button.label)),
                        ("x", Value::from(button.x)),
                        ("y", Value::from(button.y)),
                        ("w", Value::from(button.w)),
                        ("h", Value::from(button.h)),
                    ])
                })
                .collect();
            object(&[
                ("id", Value::from(item.id)),
                ("name", Value::from(item.name)),
                ("kind", Value::from(kind_name(item.kind))),
                ("background", Value::from(hex(item.background))),
                ("text", Value::from(hex(item.text))),
                ("highlight", Value::from(hex(item.highlight))),
                ("buttons", Value::Array(buttons)),
            ])
        })
        .collect();
    Ok(object(&[("items", Value::Array(items))]))
}

/// An optional array of strings (`"labels"`); missing or null is empty.
fn string_array(params: &Value, name: &str) -> Result<Vec<String>, String> {
    let error = || format!("parameter \"{name}\" must be an array of strings");
    match params.get(name) {
        None | Some(Value::Null) => Ok(Vec::new()),
        Some(Value::Array(values)) => values
            .iter()
            .map(|value| value.as_str().map(str::to_owned).ok_or_else(error))
            .collect(),
        Some(_) => Err(error()),
    }
}

/// A new menu from a built-in preset ("preset") or from a spec ("spec": a user's library item), named "name", or
/// else "base" (the item's name as the window shows it; the preset's, or "Menu") numbered as Encore numbers a new menu
/// (M6.1450: [`Session::new_menu_name`]).
fn run_new_menu(session: &mut Session, params: &Value) -> CommandResult {
    let popup = super::menu::opt_popup(params)?;
    let given = opt_str(params, "name")?.filter(|name| !name.trim().is_empty());
    let base = opt_str(params, "base")?.filter(|base| !base.trim().is_empty());
    let labels = string_array(params, "labels")?;
    let preset = opt_str(params, "preset")?;
    let base = base.unwrap_or_else(|| {
        let item = preset.as_deref().and_then(disccraft_project::library_item);
        item.map_or_else(
            || session.project.words.menu_name().to_owned(),
            |item| item.name.to_owned(),
        )
    });
    let numbered = given.is_none();
    let name = given.unwrap_or_else(|| session.new_menu_name(&base));
    let menu = match (preset, params.get("spec")) {
        (Some(preset), None) => session
            .project
            .add_menu_from_preset(&preset, Some(name.clone()), &labels)
            .map_err(|error| error.to_string())?,
        (None, Some(spec)) => {
            let spec: MenuSpec = serde_json::from_value(spec.clone())
                .map_err(|error| format!("parameter \"spec\" is not a menu spec: {error}"))?;
            super::menu::check_spec_buttons(&spec)?;
            session
                .project
                .add_menu_from_spec(name.clone(), &spec, &labels)
                .map_err(|error| error.to_string())?
        }
        _ => return Err("give exactly one of \"preset\" or \"spec\"".to_string()),
    };
    if numbered {
        session.note_menu_name(&name);
    }
    // M6.1452: an empty menu has guides on the safe areas' lines, as `menu.create`'s (Encore's Blank Menu has).
    let frame = disccraft_project::frame_size(&session.project.settings);
    if let Some(menu) = session.project.menu_mut(menu)
        && menu.buttons.is_empty()
    {
        menu.guides = disccraft_project::safe_area_guides(frame);
    }
    if popup && let Some(menu) = session.project.menu_mut(menu) {
        menu.popup = true;
    }
    // M6.1543: as `menu.create`'s, the first menu (not a pop-up menu) becomes the disc's Title Button, as in Encore. The
    // window's New Menu set it after this command; the command line, MCP and the control channel left it unset.
    session.project.adopt_title_remote(menu);
    Ok(object(&[("menu", Value::from(menu.0))]))
}

/// A button from a built-in preset ("preset") or a spec ("button": a user's library item).
fn run_place(session: &mut Session, params: &Value) -> CommandResult {
    let menu = MenuId(req_u64(params, "menu")?);
    let label = opt_str(params, "label")?;
    let index = match (opt_str(params, "preset")?, params.get("button")) {
        (Some(preset), None) => session
            .project
            .place_preset_button(menu, &preset, label)
            .map_err(|error| error.to_string())?,
        (None, Some(spec)) => {
            let spec: ButtonSpec = serde_json::from_value(spec.clone())
                .map_err(|error| format!("parameter \"button\" is not a button spec: {error}"))?;
            session
                .project
                .place_button_spec(menu, &spec, label)
                .map_err(|error| error.to_string())?
        }
        _ => return Err("give exactly one of \"preset\" or \"button\"".to_string()),
    };
    // Dropped on the menu viewer (Encore: dragging a Library item into a menu): centred where it was dropped,
    // kept inside the frame.
    let at = |name: &str| params.get(name).and_then(Value::as_u64);
    if let (Some(x), Some(y)) = (at("x"), at("y")) {
        let (width, height) = disccraft_project::frame_size(&session.project.settings);
        if let Some(button) = session
            .project
            .menu_mut(menu)
            .and_then(|found| found.buttons.get_mut(index))
        {
            let centre = |at: u64, size: u16, frame: u16| {
                let at = i64::try_from(at).unwrap_or(i64::MAX);
                let start = at.saturating_sub(i64::from(size) / 2);
                let limit = i64::from(frame.saturating_sub(size));
                u16::try_from(start.clamp(0, limit.max(0))).unwrap_or(0)
            };
            button.rect.x = centre(x, button.rect.w, width);
            button.rect.y = centre(y, button.rect.h, height);
        }
    }
    let index = u64::try_from(index).map_err(|_| "button index is too large".to_string())?;
    Ok(object(&[("button", Value::from(index))]))
}

fn run_chapter_index(session: &mut Session, params: &Value) -> CommandResult {
    let timeline = TimelineId(req_u64(params, "timeline")?);
    let name = req_str(params, "name")?;
    let per_page = match params.get("perPage") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let count = value
                .as_u64()
                .ok_or_else(|| "parameter \"perPage\" must be a positive integer".to_string())?;
            Some(
                usize::try_from(count)
                    .map_err(|_| "parameter \"perPage\" is too large".to_string())?,
            )
        }
    };
    let labels = ChapterIndexLabels {
        chapters: string_array(params, "labels")?,
        previous: opt_str(params, "previous")?.unwrap_or_default(),
        next: opt_str(params, "next")?.unwrap_or_default(),
    };
    let menus = session
        .project
        .create_chapter_index(timeline, &name, per_page, &labels)
        .map_err(|error| error.to_string())?;
    let menus = menus.into_iter().map(|menu| Value::from(menu.0)).collect();
    Ok(object(&[("menus", Value::Array(menus))]))
}

fn run_set_background(session: &mut Session, params: &Value) -> CommandResult {
    let menu = MenuId(req_u64(params, "menu")?);
    let preset = req_str(params, "preset")?;
    session
        .project
        .apply_background_preset(menu, &preset)
        .map_err(|error| error.to_string())?;
    Ok(object(&[]))
}

#[cfg(test)]
mod tests {
    use crate::Session;
    use serde_json::{Value, json};
    use std::error::Error;

    #[test]
    fn new_menu_place_and_background_are_one_undo_step_each() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let listed = session.execute("library.list", &json!({}))?;
        let count = listed
            .get("items")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        assert!(count > 0);

        let created = session.execute(
            "library.newMenu",
            &json!({ "preset": "menu.plain-dark", "labels": ["Start"] }),
        )?;
        let menu = created
            .get("menu")
            .and_then(Value::as_u64)
            .ok_or("missing menu")?;
        let placed = session.execute(
            "library.place",
            &json!({ "menu": menu, "preset": "button.small" }),
        )?;
        assert_eq!(placed.get("button").and_then(Value::as_u64), Some(4));
        let _ = session.execute(
            "library.setBackground",
            &json!({ "menu": menu, "preset": "background.navy" }),
        )?;

        let first = session
            .project
            .menus
            .values()
            .next()
            .and_then(|menu| menu.buttons.first())
            .map(|button| button.label.clone());
        assert_eq!(first.as_deref(), Some("Start"));

        session.undo()?;
        session.undo()?;
        session.undo()?;
        assert!(session.project.menus.is_empty());
        Ok(())
    }

    /// M6.1543: the first menu made from the Library becomes the disc's Title Button, as `menu.create`'s does (it was left
    /// unset on the command line and through MCP); a pop-up menu does not, nor does a menu made after another, and one
    /// Undo takes it back with the menu.
    #[test]
    fn the_first_library_menu_is_the_title_button() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{Link, MenuId};
        let mut session = Session::new();
        let made = |session: &mut Session, params: Value| -> Result<u64, Box<dyn Error>> {
            let made = session.execute("library.newMenu", &params)?;
            Ok(made
                .get("menu")
                .and_then(Value::as_u64)
                .ok_or("missing menu")?)
        };
        let _popup = made(
            &mut session,
            json!({ "preset": "menu.plain-dark", "popup": true }),
        )?;
        assert_eq!(session.project.settings.title_remote, Link::NotSet);
        let first = made(&mut session, json!({ "preset": "menu.plain-dark" }))?;
        let title = Link::Menu {
            id: MenuId(first),
            button: None,
        };
        assert_eq!(session.project.settings.title_remote, title);
        let _second = made(&mut session, json!({ "preset": "menu.plain-light" }))?;
        assert_eq!(session.project.settings.title_remote, title);
        session.undo()?;
        session.undo()?;
        assert_eq!(session.project.settings.title_remote, Link::NotSet);
        assert_eq!(session.project.menus.len(), 1);
        Ok(())
    }

    /// M6.292: a Library button dropped on the menu viewer is centred where it was dropped, and kept inside the
    /// frame near an edge.
    #[test]
    fn a_dropped_library_button_is_centred_where_it_fell() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let created =
            session.execute("library.newMenu", &json!({ "preset": "menu.plain-dark" }))?;
        let menu = created.get("menu").and_then(Value::as_u64).ok_or("menu")?;
        let rect = |session: &Session, index: u64| {
            session
                .project
                .menus
                .values()
                .next()
                .and_then(|menu| menu.buttons.get(usize::try_from(index).ok()?))
                .map(|button| button.rect)
        };
        let placed = session.execute(
            "library.place",
            &json!({ "menu": menu, "preset": "button.small", "x": 300, "y": 200 }),
        )?;
        let index = placed
            .get("button")
            .and_then(Value::as_u64)
            .ok_or("button")?;
        let at = rect(&session, index).ok_or("rect")?;
        assert_eq!(
            (
                u32::from(at.x) + u32::from(at.w) / 2,
                u32::from(at.y) + u32::from(at.h) / 2
            ),
            (300, 200)
        );
        // At the corner of the frame it stays inside.
        let placed = session.execute(
            "library.place",
            &json!({ "menu": menu, "preset": "button.small", "x": 719, "y": 0 }),
        )?;
        let index = placed
            .get("button")
            .and_then(Value::as_u64)
            .ok_or("button")?;
        let at = rect(&session, index).ok_or("rect")?;
        assert_eq!((u32::from(at.x) + u32::from(at.w), at.y), (720, 0));
        Ok(())
    }

    #[test]
    fn chapter_index_pages_are_one_undo_step() -> Result<(), Box<dyn Error>> {
        let dir = std::env::temp_dir().join(format!(
            "disccraft-engine-{}-chapter-index",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir)?;
        let video = dir.join("movie.mp4");
        std::fs::write(&video, b"fake")?;

        let mut session = Session::new();
        let import = session.execute(
            "asset.import",
            &json!({ "path": video.to_string_lossy().to_string() }),
        )?;
        let asset = import.get("asset").and_then(Value::as_u64).ok_or("asset")?;
        let created = session.execute("timeline.create", &json!({ "asset": asset }))?;
        let timeline = created
            .get("timeline")
            .and_then(Value::as_u64)
            .ok_or("timeline")?;
        for seconds in 1..=4 {
            session.execute(
                "timeline.addChapter",
                &json!({ "timeline": timeline, "timecode": format!("00:00:{seconds:02};00") }),
            )?;
        }

        let index = session.execute(
            "library.chapterIndex",
            &json!({
                "timeline": timeline,
                "name": "Scenes",
                "perPage": 2,
                "labels": ["Opening"],
                "previous": "Back",
                "next": "More",
            }),
        )?;
        let pages = index
            .get("menus")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
        assert_eq!(pages, 3);
        assert_eq!(session.project.menus.len(), 3);

        session.undo()?;
        assert!(session.project.menus.is_empty());

        assert!(
            session
                .execute(
                    "library.chapterIndex",
                    &json!({ "timeline": timeline, "name": "x", "perPage": 0 })
                )
                .is_err()
        );
        std::fs::remove_dir_all(dir)?;
        Ok(())
    }

    #[test]
    fn a_menu_preset_cannot_be_placed_as_a_button() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let created = session.execute("library.newMenu", &json!({ "preset": "menu.left-list" }))?;
        let menu = created
            .get("menu")
            .and_then(Value::as_u64)
            .ok_or("missing menu")?;
        assert!(
            session
                .execute(
                    "library.place",
                    &json!({ "menu": menu, "preset": "menu.plain-dark" })
                )
                .is_err()
        );
        assert!(
            session
                .execute("library.newMenu", &json!({ "preset": "no-such-preset" }))
                .is_err()
        );
        Ok(())
    }
}
