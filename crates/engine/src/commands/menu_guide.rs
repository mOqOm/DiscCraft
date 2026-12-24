//! Guides on menus (Encore's menu viewer guides): add, move, remove and clear. Guides only help placing buttons
//! in the viewer; nothing of them reaches the disc.

use crate::params::{req_str, req_u64, req_usize};
use crate::{CommandResult, CommandSpec, Session};
use disccraft_project::{Guide, GuideOrientation, MAX_GUIDE_PLACE, MAX_MENU_GUIDES, MenuId};
use serde_json::Value;

use super::{always_enabled, empty_object, object};

pub(crate) const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "menu.addGuide",
        label: "Add Guide",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"menu": id, "orientation": "horizontal" | "vertical", "position": n}"#,
        enabled: always_enabled,
        run: run_add_guide,
        journal: true,
    },
    CommandSpec {
        id: "menu.moveGuide",
        label: "Move Guide",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"menu": id, "index": n, "position": n}"#,
        enabled: always_enabled,
        run: run_move_guide,
        journal: true,
    },
    CommandSpec {
        id: "menu.removeGuide",
        label: "Delete Guide",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"menu": id, "index": n}"#,
        enabled: always_enabled,
        run: run_remove_guide,
        journal: true,
    },
    CommandSpec {
        id: "menu.clearGuides",
        label: "Clear Guides",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"menu": id}"#,
        enabled: always_enabled,
        run: run_clear_guides,
        journal: true,
    },
];

/// Parses `"horizontal"` / `"vertical"`.
fn parse_orientation(text: &str) -> Result<GuideOrientation, String> {
    match text {
        "horizontal" => Ok(GuideOrientation::Horizontal),
        "vertical" => Ok(GuideOrientation::Vertical),
        _ => Err("parameter \"orientation\" must be \"horizontal\" or \"vertical\"".to_string()),
    }
}

/// A guide's place, `position`: frame pixels from the picture's top or left edge, negative above or left of it, past
/// the frame below or right of it, within [`MAX_GUIDE_PLACE`] either way. M6.1469 (docs/encore-behavior.md 9.117): as
/// in Encore, a guide dropped on the viewer's ground stays there, and New Guide takes a position past the picture.
fn req_place(params: &Value) -> Result<i32, String> {
    params
        .get("position")
        .and_then(Value::as_i64)
        .and_then(|place| i32::try_from(place).ok())
        .filter(|place| place.unsigned_abs() <= MAX_GUIDE_PLACE.unsigned_abs())
        .ok_or_else(|| {
            format!(
                "parameter \"position\" must be a whole number from -{MAX_GUIDE_PLACE} to {MAX_GUIDE_PLACE}"
            )
        })
}

fn run_add_guide(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let orientation = parse_orientation(&req_str(params, "orientation")?)?;
    let place = req_place(params)?;
    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    if menu.guides.len() >= MAX_MENU_GUIDES {
        return Err(format!("a menu holds at most {MAX_MENU_GUIDES} guides"));
    }
    menu.guides.push(Guide::at(orientation, place));
    let index = u64::try_from(menu.guides.len().saturating_sub(1))
        .map_err(|_| "guide index is too large".to_string())?;
    Ok(object(&[("index", Value::from(index))]))
}

fn run_move_guide(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let index = req_usize(params, "index")?;
    let place = req_place(params)?;
    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    let Some(guide) = menu.guides.get_mut(index) else {
        return Err(format!("guide {index} does not exist"));
    };
    *guide = Guide::at(guide.orientation, place);
    Ok(empty_object())
}

fn run_remove_guide(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let index = req_usize(params, "index")?;
    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    if index >= menu.guides.len() {
        return Err(format!("guide {index} does not exist"));
    }
    let _ = menu.guides.remove(index);
    Ok(empty_object())
}

fn run_clear_guides(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    menu.guides.clear();
    Ok(empty_object())
}

#[cfg(test)]
mod tests {
    use crate::Session;
    use disccraft_project::{GuideOrientation, MenuId};
    use serde_json::json;
    use std::error::Error;

    fn session_with_menu() -> Result<(Session, u64), Box<dyn Error>> {
        let mut session = Session::new();
        let created = session.execute("menu.create", &json!({"name": "Main"}))?;
        let menu = created
            .get("menu")
            .and_then(serde_json::Value::as_u64)
            .ok_or("no menu id")?;
        // A new menu starts with Encore's safe-area guides; these tests start from none.
        session.execute("menu.clearGuides", &json!({"menu": menu}))?;
        Ok((session, menu))
    }

    /// As in Encore CS6, a new blank menu has the action-safe and title-safe guides (four each way).
    #[test]
    fn a_new_menu_has_the_safe_area_guides() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let created = session.execute("menu.create", &json!({"name": "Main"}))?;
        let id = created
            .get("menu")
            .and_then(serde_json::Value::as_u64)
            .ok_or("no menu id")?;
        let menu = session
            .project
            .menu(disccraft_project::MenuId(id))
            .ok_or("menu")?;
        let positions = |orientation| -> Vec<u16> {
            menu.guides
                .iter()
                .filter(|guide| guide.orientation == orientation)
                .map(|guide| guide.position)
                .collect()
        };
        // 720x480: 5% and 10% in from each edge.
        assert_eq!(
            positions(disccraft_project::GuideOrientation::Vertical),
            vec![36, 72, 648, 684]
        );
        assert_eq!(
            positions(disccraft_project::GuideOrientation::Horizontal),
            vec![24, 48, 432, 456]
        );
        Ok(())
    }

    #[test]
    fn guides_are_added_moved_removed_and_cleared() -> Result<(), Box<dyn Error>> {
        let (mut session, menu) = session_with_menu()?;
        let added = session.execute(
            "menu.addGuide",
            &json!({"menu": menu, "orientation": "horizontal", "position": 240}),
        )?;
        assert_eq!(
            added.get("index").and_then(serde_json::Value::as_u64),
            Some(0)
        );
        let _ = session.execute(
            "menu.addGuide",
            &json!({"menu": menu, "orientation": "vertical", "position": 360}),
        )?;
        let guides = session
            .project
            .menu(MenuId(menu))
            .map(|menu| menu.guides.clone())
            .ok_or("no menu")?;
        assert_eq!(guides.len(), 2);
        assert_eq!(guides[0].orientation, GuideOrientation::Horizontal);
        assert_eq!(guides[0].position, 240);
        assert_eq!(guides[1].orientation, GuideOrientation::Vertical);
        assert_eq!(guides[1].position, 360);

        let _ = session.execute(
            "menu.moveGuide",
            &json!({"menu": menu, "index": 0, "position": 100}),
        )?;
        assert_eq!(
            session
                .project
                .menu(MenuId(menu))
                .and_then(|menu| menu.guides.first())
                .map(|guide| guide.position),
            Some(100)
        );

        let _ = session.execute("menu.removeGuide", &json!({"menu": menu, "index": 0}))?;
        assert_eq!(
            session
                .project
                .menu(MenuId(menu))
                .map(|menu| menu.guides.len()),
            Some(1)
        );
        // Undo brings the removed guide back.
        let _ = session.execute("edit.undo", &json!({}))?;
        assert_eq!(
            session
                .project
                .menu(MenuId(menu))
                .map(|menu| menu.guides.len()),
            Some(2)
        );

        let _ = session.execute("menu.clearGuides", &json!({"menu": menu}))?;
        assert_eq!(
            session
                .project
                .menu(MenuId(menu))
                .map(|menu| menu.guides.is_empty()),
            Some(true)
        );
        Ok(())
    }

    /// M6.1469 (docs/encore-behavior.md 9.117): as in Encore, a guide lies past the picture (New Guide takes 600 and
    /// 5000 on a 480-line menu) and above or left of it (dropped on the viewer's ground there); undone, it is back.
    #[test]
    fn guides_lie_off_the_picture_too() -> Result<(), Box<dyn Error>> {
        let (mut session, menu) = session_with_menu()?;
        let places = |session: &Session| -> Vec<i32> {
            session
                .project
                .menu(MenuId(menu))
                .map(|menu| {
                    menu.guides
                        .iter()
                        .map(disccraft_project::Guide::place)
                        .collect()
                })
                .unwrap_or_default()
        };
        for (orientation, position) in
            [("horizontal", 600), ("horizontal", 5000), ("vertical", -37)]
        {
            let _ = session.execute(
                "menu.addGuide",
                &json!({"menu": menu, "orientation": orientation, "position": position}),
            )?;
        }
        assert_eq!(places(&session), [600, 5000, -37]);
        let _ = session.execute(
            "menu.moveGuide",
            &json!({"menu": menu, "index": 0, "position": -65_535}),
        )?;
        assert_eq!(places(&session), [-65_535, 5000, -37]);
        let _ = session.execute("edit.undo", &json!({}))?;
        assert_eq!(places(&session), [600, 5000, -37]);
        Ok(())
    }

    #[test]
    fn bad_guides_are_refused() -> Result<(), Box<dyn Error>> {
        let (mut session, menu) = session_with_menu()?;
        for params in [
            json!({"menu": menu, "orientation": "diagonal", "position": 10}),
            // Past the farthest a guide lies, either way (M6.1469: 481 and 721, past the 720x480 frame, are taken
            // now, as Encore takes them).
            json!({"menu": menu, "orientation": "horizontal", "position": 65_536}),
            json!({"menu": menu, "orientation": "vertical", "position": -65_536}),
            json!({"menu": menu, "orientation": "vertical", "position": 1.5}),
            json!({"menu": menu, "orientation": "vertical", "position": "10"}),
            json!({"menu": menu, "orientation": "vertical"}),
            json!({"menu": menu + 1, "orientation": "vertical", "position": 1}),
        ] {
            assert!(
                session.execute("menu.addGuide", &params).is_err(),
                "{params}"
            );
        }
        assert!(
            session
                .execute(
                    "menu.moveGuide",
                    &json!({"menu": menu, "index": 0, "position": 1})
                )
                .is_err()
        );
        assert!(
            session
                .execute("menu.removeGuide", &json!({"menu": menu, "index": 0}))
                .is_err()
        );
        for _ in 0..disccraft_project::MAX_MENU_GUIDES {
            let _ = session.execute(
                "menu.addGuide",
                &json!({"menu": menu, "orientation": "horizontal", "position": 0}),
            )?;
        }
        assert!(
            session
                .execute(
                    "menu.addGuide",
                    &json!({"menu": menu, "orientation": "horizontal", "position": 0}),
                )
                .is_err()
        );
        Ok(())
    }
}
