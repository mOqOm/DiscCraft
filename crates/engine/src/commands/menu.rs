use crate::params::{
    opt_bool, opt_str, opt_u64, opt_value, req_link, req_str, req_u64, req_usize, req_value,
};
use crate::{CommandResult, CommandSpec, Session};
use disccraft_project::{
    AssetId, Link, MAX_MENU_SECONDS, Menu, MenuBackground, MenuId, PsdFit, Rect,
};
use serde::Serialize;
use serde_json::{Map, Value};

use super::{always_enabled, empty_object, object};

const COLOR_ERROR: &str = "color must be \"#RRGGBB\"";

/// Menu and button commands.
pub(crate) const COMMANDS: &[CommandSpec] = &[
    CommandSpec {
        id: "menu.setAspect",
        label: "Set Menu Aspect Ratio",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"menu": id, "aspect": "4:3" | "16:9"}"#,
        enabled: always_enabled,
        run: run_set_aspect,
        journal: true,
    },
    CommandSpec {
        id: "menu.setRichHighlights",
        label: "Change Rich Color Highlights",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"menu": id, "on": bool}"#,
        enabled: always_enabled,
        run: run_set_rich_highlights,
        journal: true,
    },
    CommandSpec {
        id: "menu.addPage",
        label: "Add New Page",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"menu": id, "spec"?: MenuSpec (its buttons go on the page)}"#,
        enabled: always_enabled,
        run: run_add_page,
        journal: true,
    },
    CommandSpec {
        id: "menu.replace",
        label: "Replace Menu",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"menu": id, "path"?: "menu.psd", "preset"?: string, "spec"?: MenuSpec}"#,
        enabled: always_enabled,
        run: run_replace,
        journal: true,
    },
    CommandSpec {
        id: "menu.import",
        label: "Import as Menu",
        menu: &["File", "Import"],
        shortcut: None,
        params: r#"{"path": "menu.psd", "popup"?: bool, "pageOf"?: id}"#,
        enabled: always_enabled,
        run: run_import,
        journal: true,
    },
    CommandSpec {
        id: "menu.fillChapterIndex",
        label: "Create Chapter Index",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"menu": id}"#,
        enabled: always_enabled,
        run: run_fill_chapter_index,
        journal: true,
    },
    CommandSpec {
        id: "menu.fillChapterIndexPages",
        label: "Create Multi-Page Chapter Index",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"menu": id}"#,
        enabled: always_enabled,
        run: run_fill_chapter_index_pages,
        journal: true,
    },
    CommandSpec {
        id: "menu.applyPsd",
        label: "Apply PSD to Menu",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"menu": id, "path": "menu.psd"}"#,
        enabled: always_enabled,
        run: run_apply_psd,
        journal: true,
    },
    CommandSpec {
        id: "menu.applyMotion",
        label: "Apply Motion to Menu",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"menu": id, "path": "menu.mp4"}"#,
        enabled: always_enabled,
        run: run_apply_motion,
        journal: true,
    },
    CommandSpec {
        id: "menu.setUserOps",
        label: "Set Menu User Operations",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"menu": id, "prohibited": ["buttonSelect", ...]}"#,
        enabled: always_enabled,
        run: run_set_user_ops,
        journal: true,
    },
    CommandSpec {
        id: "menu.create",
        label: "Create Menu",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"name"?: string, "popup"?: bool}"#,
        enabled: always_enabled,
        run: run_create,
        journal: true,
    },
    CommandSpec {
        id: "menu.setBackground",
        label: "Set Background",
        menu: &["Menu"],
        shortcut: None,
        params: r##"{"menu": id, "color"?: "#RRGGBB", "asset"?: id, "withoutBottomLayer"?: bool, "video"?: id, "seconds"?: 1..21600} (a menu made from a PSD keeps it over the video; "withoutBottomLayer": true with a PSD's "asset" draws it without its bottom layer, black in its place, as Encore leaves such a menu without its video)"##,
        enabled: always_enabled,
        run: run_set_background,
        journal: true,
    },
    CommandSpec {
        id: "menu.setColors",
        label: "Set Colors",
        menu: &["Menu"],
        shortcut: None,
        params: r##"{"menu": id, "text"?: "#RRGGBB", "highlight"?: "#RRGGBB"}"##,
        enabled: always_enabled,
        run: run_set_colors,
        journal: true,
    },
    CommandSpec {
        id: "menu.addButton",
        label: "Add Button",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"menu": id, "label": string, "target"?: Link, "rect"?: {"x": int, "y": int, "w": int, "h": int}}"#,
        enabled: always_enabled,
        run: run_add_button,
        journal: true,
    },
    CommandSpec {
        id: "menu.removeButton",
        label: "Delete Button",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"menu": id, "button": index}"#,
        enabled: always_enabled,
        run: run_remove_button,
        journal: true,
    },
    CommandSpec {
        id: "button.setLabelOffset",
        label: "Set Button Text Position",
        menu: &["Button"],
        shortcut: None,
        params: r#"{"menu": id, "button": index, "x": int, "y": int} (the offset from where it was; outside the button, the button grows)"#,
        enabled: always_enabled,
        run: run_set_label_offset,
        journal: true,
    },
    CommandSpec {
        id: "button.setThumbnailOffset",
        label: "Set Button Video Thumbnail Position",
        menu: &["Button"],
        shortcut: None,
        params: r#"{"menu": id, "button": index, "x": int, "y": int} (the offset from where it was; outside the button, the button grows)"#,
        enabled: always_enabled,
        run: run_set_thumbnail_offset,
        journal: true,
    },
    CommandSpec {
        id: "button.setThumbnailArea",
        label: "Set Button Video Thumbnail Area",
        menu: &["Button"],
        shortcut: None,
        params: r#"{"menu": id, "button": index, "area": {"x": int, "y": int, "w": int, "h": int}} (frame coordinates, inside the button)"#,
        enabled: always_enabled,
        run: run_set_thumbnail_area,
        journal: true,
    },
    CommandSpec {
        id: "button.setRect",
        label: "Set Button Position and Size",
        menu: &["Button"],
        shortcut: None,
        params: r#"{"menu": id, "button": index, "rect": {"x": int, "y": int, "w": int, "h": int}}"#,
        enabled: always_enabled,
        run: run_set_rect,
        journal: true,
    },
    CommandSpec {
        id: "menu.setDefaultButton",
        label: "Set Default Button",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"menu": id, "button": index}"#,
        enabled: always_enabled,
        run: run_set_default_button,
        journal: true,
    },
    CommandSpec {
        id: "button.setLink",
        label: "Set Link",
        menu: &["Button"],
        shortcut: None,
        params: r#"{"menu": id, "button": index, "target": Link}"#,
        enabled: always_enabled,
        run: run_set_link,
        journal: true,
    },
    CommandSpec {
        id: "menu.setOverride",
        label: "Set Menu Override",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"menu": id, "target": Link | null, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}"#,
        enabled: always_enabled,
        run: run_set_menu_override,
        journal: true,
    },
    CommandSpec {
        id: "button.setStreams",
        label: "Set Button Audio / Subtitle",
        menu: &["Button"],
        shortcut: None,
        params: r#"{"menu": id, "button": index, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}"#,
        enabled: always_enabled,
        run: run_set_streams,
        journal: true,
    },
    CommandSpec {
        id: "button.setKind",
        label: "Set Button Kind",
        menu: &["Button"],
        shortcut: None,
        params: r#"{"menu": id, "button": index, "kind": "normal" | "chapter" | "next" | "previous" | "main"}"#,
        enabled: always_enabled,
        run: run_set_kind,
        journal: true,
    },
    CommandSpec {
        id: "button.setTextSubpicture",
        label: "Set Create Text Subpicture",
        menu: &["Button"],
        shortcut: None,
        params: r#"{"menu": id, "button": index, "on": bool}"#,
        enabled: always_enabled,
        run: run_set_text_subpicture,
        journal: true,
    },
    CommandSpec {
        id: "button.createSubpicture",
        label: "Create Subpicture",
        menu: &["Button"],
        shortcut: None,
        params: r#"{"menu": id, "buttons": [index, ...]}"#,
        enabled: always_enabled,
        run: run_create_subpicture,
        journal: true,
    },
    CommandSpec {
        id: "button.pasteSubpicture",
        label: "Paste as Subpicture",
        menu: &["Edit"],
        shortcut: Some("Shift+Ctrl+V"),
        params: r#"{"menu": id, "button": index, "graphic"?: a menu graphic (as the project file holds it), "psdLayer"?: {"menu": id, "layer": PSD layer id} (one of the two: a layer of a menu's PSD, as the menu draws it)}"#,
        enabled: always_enabled,
        run: run_paste_subpicture,
        journal: true,
    },
    CommandSpec {
        id: "button.setSubpicture",
        label: "Set Button Subpicture",
        menu: &["Button"],
        shortcut: None,
        params: r#"{"menu": id, "button": index, "path": "highlight.png" | null}"#,
        enabled: always_enabled,
        run: run_set_subpicture,
        journal: true,
    },
    CommandSpec {
        id: "button.setTransition",
        label: "Set Button Transition",
        menu: &["Button"],
        shortcut: None,
        params: r#"{"menu": id, "button": index, "asset": video asset id | null}"#,
        enabled: always_enabled,
        run: run_set_transition,
        journal: true,
    },
    CommandSpec {
        id: "menu.setPopup",
        label: "Set as Blu-ray Pop-up Menu",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"menu": id, "on": bool}"#,
        enabled: always_enabled,
        run: run_set_popup,
        journal: true,
    },
    CommandSpec {
        id: "menu.setPopupBackground",
        label: "Set Pop-up Background",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"menu": id, "timeline": id | null, "timecode"?: "00;00;10;00"}"#,
        enabled: always_enabled,
        run: run_set_popup_background,
        journal: true,
    },
    CommandSpec {
        id: "menu.setLoops",
        label: "Set Loop Count",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"menu": id, "loops": "once" | "forever" | 2..9999 | null}"#,
        enabled: always_enabled,
        run: run_set_loops,
        journal: true,
    },
    CommandSpec {
        id: "menu.setAnimateButtons",
        label: "Change Motion Buttons",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"menu": id, "on": bool}"#,
        enabled: always_enabled,
        run: run_set_animate_buttons,
        journal: true,
    },
    CommandSpec {
        id: "menu.setLoopPoint",
        label: "Set Loop Point",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"menu": id, "timecode": "00;00;02;00" | null}"#,
        enabled: always_enabled,
        run: run_set_loop_point,
        journal: true,
    },
    CommandSpec {
        id: "button.setOverride",
        label: "Set Button Override",
        menu: &["Button"],
        shortcut: None,
        params: r#"{"menu": id, "button": index, "target": Link | null, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}"#,
        enabled: always_enabled,
        run: run_set_override,
        journal: true,
    },
    CommandSpec {
        id: "button.setLabel",
        label: "Set Label",
        menu: &["Button"],
        shortcut: None,
        params: r#"{"menu": id, "button": index, "label": string}"#,
        enabled: always_enabled,
        run: run_set_label,
        journal: true,
    },
    CommandSpec {
        id: "menu.setAudio",
        label: "Set Menu Audio",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"menu": id, "asset": id | null}"#,
        enabled: always_enabled,
        run: run_set_audio,
        journal: true,
    },
    CommandSpec {
        id: "menu.setEndAction",
        label: "Set Menu End Action",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"menu": id, "target": Link, "audio"?: 1..8 | null, "subtitle"?: 1..32 | "off" | null}"#,
        enabled: always_enabled,
        run: run_set_end_action,
        journal: true,
    },
    CommandSpec {
        id: "menu.setDuration",
        label: "Set Menu Duration",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"menu": id, "seconds": 1..64800 | null}"#,
        enabled: always_enabled,
        run: run_set_duration,
        journal: true,
    },
    CommandSpec {
        id: "menu.setColorSet",
        label: "Set Menu Color Set",
        menu: &["Menu"],
        shortcut: None,
        params: r##"{"menu": id, "group": 1..2 (3 only on a menu that has a button in group 3, made before), "selected"?: "#RRGGBB", "activated"?: "#RRGGBB"}"##,
        enabled: always_enabled,
        run: run_set_color_set,
        journal: true,
    },
    CommandSpec {
        id: "menu.setButtonOffset",
        label: "Set Button Number Offset",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"menu": id, "offset": 0..35}"#,
        enabled: always_enabled,
        run: run_set_button_offset,
        journal: true,
    },
    CommandSpec {
        id: "menu.setAutoRoute",
        label: "Route Buttons Automatically",
        menu: &["Menu"],
        shortcut: None,
        params: r#"{"menu": id, "on": bool}"#,
        enabled: always_enabled,
        run: run_set_auto_route,
        journal: true,
    },
    CommandSpec {
        id: "button.setRoutes",
        label: "Set Button Routes",
        menu: &["Button"],
        shortcut: None,
        params: r#"{"menu": id, "button": index, "up"?: n, "down"?: n, "left"?: n, "right"?: n}"#,
        enabled: always_enabled,
        run: run_set_routes,
        journal: true,
    },
    CommandSpec {
        id: "button.setName",
        label: "Set Button Name",
        menu: &["Button"],
        shortcut: None,
        params: r#"{"menu": id, "button": index, "name": string}"#,
        enabled: always_enabled,
        run: run_set_name,
        journal: true,
    },
    CommandSpec {
        id: "button.setNameOptions",
        label: "Set Button Name Sync",
        menu: &["Button"],
        shortcut: None,
        params: r#"{"menu": id, "button": index, "syncName"?: bool, "nameFromLink"?: bool}"#,
        enabled: always_enabled,
        run: run_set_name_options,
        journal: true,
    },
    CommandSpec {
        id: "button.setHighlightGroup",
        label: "Set Button Highlight Group",
        menu: &["Button"],
        shortcut: None,
        params: r#"{"menu": id, "button": index, "group": 1..2 (3 only on a menu that has a button in group 3, made before)}"#,
        enabled: always_enabled,
        run: run_set_highlight_group,
        journal: true,
    },
    CommandSpec {
        id: "button.setAutoActivate",
        label: "Set Auto Activate",
        menu: &["Button"],
        shortcut: None,
        params: r#"{"menu": id, "button": index, "on": bool}"#,
        enabled: always_enabled,
        run: run_set_auto_activate,
        journal: true,
    },
    CommandSpec {
        id: "menu.list",
        label: "List Menus",
        menu: &["Menu"],
        shortcut: None,
        params: "{}",
        enabled: always_enabled,
        run: run_list,
        journal: false,
    },
];

fn run_create(session: &mut Session, params: &Value) -> CommandResult {
    let popup = opt_popup(params)?;
    // M6.1450: a menu given no name is numbered among the names the session gave, as in Encore.
    let (name, numbered) = match opt_str(params, "name")? {
        Some(name) => (name, false),
        None => (
            session.new_menu_name(session.project.words.menu_name()),
            true,
        ),
    };
    let id = session
        .project
        .add_menu(Some(name.clone()))
        .map_err(|error| error.to_string())?;
    if numbered {
        session.note_menu_name(&name);
    }
    if popup && let Some(menu) = session.project.menu_mut(id) {
        menu.popup = true;
    }
    // As in Encore, the first menu becomes the disc's title button (no pop-up menu does).
    session.project.adopt_title_remote(id);
    // Encore's blank menu comes with guides on the action-safe (5%) and title-safe (10%) lines, hidden until
    // the guides are shown.
    let frame = disccraft_project::frame_size(&session.project.settings);
    if let Some(menu) = session.project.menu_mut(id) {
        menu.guides = disccraft_project::safe_area_guides(frame);
    }

    Ok(object(&[("menu", Value::from(id.0))]))
}

/// Whether "popup" asks for a Blu-ray pop-up menu.
pub(super) fn opt_popup(params: &Value) -> Result<bool, String> {
    match opt_value(params, "popup") {
        None => Ok(false),
        Some(Value::Bool(value)) => Ok(*value),
        Some(_) => Err("parameter \"popup\" must be true or false".to_string()),
    }
}

/// The loop of a background video whose length cannot be read.
const UNKNOWN_LOOP_SECONDS: u32 = 10;

fn run_set_background(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let color = opt_str(params, "color")?;
    let asset = opt_u64(params, "asset")?;
    // A video asset makes a motion menu: {"menu", "video": id, "seconds"?: 1..=21600}; without seconds, as long as the video
    // (M6.1145, as in Encore; 10 when its length cannot be read). A menu made from a
    // PSD keeps it over the video, which takes the place of its bottom layer (M6.402, as Encore does).
    let document = session
        .project
        .menu(menu_id)
        .and_then(|menu| menu.background.document())
        .filter(|asset| {
            session.project.assets.get(asset).is_some_and(|asset| {
                disccraft_photo::is_document(std::path::Path::new(&asset.path))
            })
        });
    // M6.1278: a PSD's layers but its bottom one over black, as Encore leaves a PSD menu whose video is taken away.
    let without_bottom_layer = opt_bool(params, "withoutBottomLayer")?.unwrap_or(false);
    if without_bottom_layer {
        let Some(asset) = asset else {
            return Err("\"withoutBottomLayer\" goes with a PSD's \"asset\" only".to_string());
        };
        if color.is_some() || opt_u64(params, "video")?.is_some() {
            return Err(
                "\"withoutBottomLayer\" cannot be combined with \"color\" or \"video\"".to_string(),
            );
        }
        let document = session
            .project
            .assets
            .get(&AssetId(asset))
            .is_some_and(|found| disccraft_photo::is_document(std::path::Path::new(&found.path)));
        if !document {
            return Err(format!(
                "asset {asset} is no layered document (PSD): it has no bottom layer to leave out"
            ));
        }
    }
    let background = match opt_u64(params, "video")? {
        Some(video) if color.is_none() && asset.is_none() => {
            let seconds = match opt_u64(params, "seconds")? {
                Some(seconds) => u32::try_from(seconds)
                    .map_err(|_| "parameter \"seconds\" is too large".to_string())?,
                None => disccraft_dvd::loop_seconds(&session.project, AssetId(video))
                    .unwrap_or(UNKNOWN_LOOP_SECONDS),
            };
            MenuBackground::Video {
                asset: AssetId(video),
                seconds,
                layers: document,
            }
        }
        Some(_) => {
            return Err("\"video\" cannot be combined with \"color\" or \"asset\"".to_string());
        }
        None => match select_background(color, asset)? {
            // M6.1293: a still picture given to a menu made from a PSD takes the place of the PSD's bottom layer, its
            // other layers over it, as Encore's Set Background puts it (docs/encore-behavior.md 9.62); the picture
            // replaced the whole PSD, stretched over the frame.
            MenuBackground::Image { asset, .. }
                if !without_bottom_layer && is_still_picture(session, asset) =>
            {
                match document {
                    // M6.1324: under a bottom layer that is no Background (one with a transparency channel), Encore adds
                    // the picture as a Background layer of its own, under all the layers (docs/encore-behavior.md 9.79).
                    Some(document) if !bottom_is_background(session, document) => {
                        MenuBackground::document_under_picture(document, asset)
                    }
                    Some(document) => MenuBackground::document_over_picture(document, asset),
                    None => MenuBackground::image(asset),
                }
            }
            MenuBackground::Image { asset, .. } => MenuBackground::Image {
                asset,
                without_bottom_layer,
                bottom: None,
            },
            background => background,
        },
    };

    // M6.1285: a layered document new to the menu fitted into the frame at its own shape, as Encore fits it; the one it
    // has stays where it is.
    let fit = document_fit(session, menu_id, &background);
    // M6.1514: the eyes set on the layers of the menu's PSD (M6.1261, and their locks, M6.1702), the places they were
    // moved to (M6.1331) and the layers deleted (M6.1505), made buttons (M6.1523) and replacement layers (M6.1524) are
    // its PSD's, by their layer
    // ids: with another PSD they went with it, as they go when the PSD is replaced (another PSD's layer of the same id
    // was left out, and its row in the Layers panel too). The PSD it has keeps them (a picture or a video under it).
    let another = session
        .project
        .menu(menu_id)
        .is_some_and(|menu| menu.background.document() != background.document());
    if another {
        set_on_pages(session, menu_id, &Vec::new(), |menu| {
            &mut menu.psd_layer_eyes
        })?;
        set_on_pages(session, menu_id, &Vec::new(), |menu| {
            &mut menu.psd_layer_locks
        })?;
        set_on_pages(session, menu_id, &Vec::new(), |menu| {
            &mut menu.psd_layer_places
        })?;
        set_on_pages(session, menu_id, &Vec::new(), |menu| {
            &mut menu.deleted_psd_layers
        })?;
        set_on_pages(session, menu_id, &Vec::new(), |menu| {
            &mut menu.psd_layer_sets
        })?;
        set_on_pages(session, menu_id, &Vec::new(), |menu| {
            &mut menu.psd_replacement_layers
        })?;
    }
    // Encore's pages are one menu with one background (M6.407: a motion video on a menu of PSD pages went under its
    // first page only).
    set_on_pages(session, menu_id, &fit, |menu| &mut menu.psd_fit)?;
    set_on_pages(session, menu_id, &background, |menu| &mut menu.background)
}

/// Whether `asset` is a still picture that is no layered document (a photo, a PNG, an SVG), or (M6.1324) a flat PSD, its
/// one layer its Background, as Encore's Library takes it: one that takes the place of a PSD menu's bottom layer
/// (M6.1293).
fn is_still_picture(session: &Session, asset: AssetId) -> bool {
    session.project.assets.get(&asset).is_some_and(|found| {
        found.kind == disccraft_project::AssetKind::Image
            && disccraft_photo::is_background_picture(std::path::Path::new(&found.path))
    })
}

/// M6.1324: whether the bottom layer of the layered document `asset` is its Background (a picture set there takes its
/// place; under one of another kind it goes under all the layers, as Encore adds it).
fn bottom_is_background(session: &Session, asset: AssetId) -> bool {
    session.project.assets.get(&asset).is_some_and(|found| {
        disccraft_photo::bottom_is_background(std::path::Path::new(&found.path))
    })
}

/// Where the layered document of `background` lies in the frame of menu `menu_id` (M6.1285): where the menu has it
/// when the menu has that document already, fitted at its own shape when it is new to the menu, `None` without one.
fn document_fit(session: &Session, menu_id: MenuId, background: &MenuBackground) -> Option<PsdFit> {
    let menu = session.project.menu(menu_id)?;
    let asset = background.document()?;
    let path = &session.project.assets.get(&asset)?.path;
    if !disccraft_photo::is_document(std::path::Path::new(path)) {
        return None;
    }
    if menu.background.document() == Some(asset) {
        return menu.psd_fit;
    }
    let canvas = disccraft_photo::picture_size(std::path::Path::new(path)).ok()?;
    let frame = disccraft_project::frame_size(&session.project.settings);
    Fitting::New {
        wide: menu.widescreen,
    }
    .fit(path, canvas, frame)
}

/// M6.1289: whether a new menu made from the PSD at `path` is 16:9, as Encore decides it for the PSD
/// ([`disccraft_project::document_menu_wide`]); the disc's aspect ratio for a PSD that cannot be read and on an HD frame
/// (M6.1296: one of the frame's size that does not state its pixels is of square pixels, so 4:3, as in Encore).
fn psd_menu_wide(session: &Session, path: &str) -> bool {
    let file = std::path::Path::new(path);
    let frame = disccraft_project::frame_size(&session.project.settings);
    disccraft_photo::picture_size(file)
        .ok()
        .and_then(|canvas| {
            disccraft_project::document_menu_wide(
                canvas,
                disccraft_photo::stated_pixel_aspect(file),
                frame,
            )
        })
        .unwrap_or(session.project.settings.widescreen)
}

/// Sets a menu's setting (`of` is where it is), and that of its pages that show the same: Encore's pages are one menu
/// with one set of properties (M6.898).
fn set_on_pages<T: Clone + PartialEq>(
    session: &mut Session,
    menu: MenuId,
    value: &T,
    of: impl Fn(&mut disccraft_project::Menu) -> &mut T,
) -> CommandResult {
    if session.project.set_on_pages(menu, value, of) {
        Ok(empty_object())
    } else {
        Err(format!("menu {} does not exist", menu.0))
    }
}

fn select_background(color: Option<String>, asset: Option<u64>) -> Result<MenuBackground, String> {
    match (color, asset) {
        (Some(color), None) => Ok(MenuBackground::Color {
            color: parse_color(&color)?,
        }),
        (None, Some(asset)) => Ok(MenuBackground::image(AssetId(asset))),
        (Some(_), Some(_)) => {
            Err("parameters \"color\" and \"asset\" are mutually exclusive".to_string())
        }
        (None, None) => Err("missing parameter \"color\" or \"asset\"".to_string()),
    }
}

fn run_set_colors(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let text = opt_str(params, "text")?
        .map(|value| parse_color(&value))
        .transpose()?;
    let highlight = opt_str(params, "highlight")?
        .map(|value| parse_color(&value))
        .transpose()?;

    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };

    if let Some(color) = text {
        menu.text_color = color;
    }
    if let Some(color) = highlight {
        menu.highlight_color = color;
        // The highlight colour is group 1's selected colour (the automatic set's too, instead of a PSD layer's).
        if let Some(set) = menu.color_set.as_mut() {
            set.groups[0].selected = color;
        }
        menu.subpicture_colors[0] = None;
        menu.subpicture_opacities[0] = None;
    }

    Ok(empty_object())
}

/// M6.1298: the highlight group `group` given for a button or the colour set of the menu `menu`: 1 or 2, as Encore's
/// colour sets have them; 3 only on a menu that already has a button in it (made before), which keeps it.
pub(crate) fn highlight_group_param(
    project: &disccraft_project::Project,
    menu: MenuId,
    group: u64,
) -> Result<u8, String> {
    let most = project.highlight_groups(menu);
    u8::try_from(group)
        .ok()
        .filter(|group| (1..=most).contains(group))
        .ok_or_else(|| {
            if most > disccraft_project::HIGHLIGHT_GROUPS {
                "parameter \"group\" must be 1, 2 or 3".to_string()
            } else {
                "parameter \"group\" must be 1 or 2 (a colour set has two highlight groups, as Encore's; 3 only on a \
                 menu that has a button in group 3, made before)"
                    .to_string()
            }
        })
}

/// One highlight group of the menu's colour set (Encore's Color Set): the selected and / or activated colour.
fn run_set_color_set(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let group = req_u64(params, "group")?;
    if session.project.menu(menu_id).is_none() {
        return Err(format!("menu {} does not exist", menu_id.0));
    }
    let group = u64::from(highlight_group_param(&session.project, menu_id, group)?);
    let selected = opt_str(params, "selected")?
        .map(|value| parse_color(&value))
        .transpose()?;
    let activated = opt_str(params, "activated")?
        .map(|value| parse_color(&value))
        .transpose()?;
    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    let mut set = menu.color_set_or_default();
    // `group` is 1..=3, so the index is in range.
    let index = usize::try_from(group.saturating_sub(1)).unwrap_or(0).min(2);
    if let Some(slot) = set.groups.get_mut(index) {
        if let Some(color) = selected {
            slot.selected = color;
        }
        if let Some(color) = activated {
            slot.activated = color;
        }
    }
    if index == 0
        && let Some(color) = selected
    {
        menu.highlight_color = color;
    }
    menu.color_set = Some(set);
    Ok(empty_object())
}

/// What a button is for (Encore's button 種類).
fn run_set_kind(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let button = req_usize(params, "button")?;
    let kind =
        disccraft_project::ButtonKind::parse(&req_str(params, "kind")?).ok_or_else(|| {
            "parameter \"kind\" must be \"normal\", \"chapter\", \"next\", \"previous\" or \"main\""
                .to_string()
        })?;
    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    let Some(target) = menu.buttons.get_mut(button) else {
        return Err(format!("button {button} does not exist"));
    };
    target.kind = kind;
    Ok(empty_object())
}

/// Encore's "Create Text Subpicture": whether the highlight is the button's text or a frame.
fn run_set_text_subpicture(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let button = req_usize(params, "button")?;
    let on = params
        .get("on")
        .and_then(Value::as_bool)
        .ok_or_else(|| "parameter \"on\" must be true or false".to_string())?;
    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    let Some(target) = menu.buttons.get_mut(button) else {
        return Err(format!("button {button} does not exist"));
    };
    target.text_subpicture = on;
    Ok(empty_object())
}

/// Encore's Create Subpicture (M6.256): each button gets a subpicture (a `(=1)` layer) drawn in colour 1 of the
/// colour set, in place of its text or frame highlight. A button of a menu made from a PSD takes the shape of its
/// artwork (what its `(+)` set shows), found by its place or, when it was moved or resized since (M6.330), by its
/// name, and stretched over it as it is now; any other button (made in DiscCraft, or a PSD button without artwork)
/// takes the shape of its own text and video thumbnail (M6.330: as Encore makes a `(=1)` of a text button).
/// `{"buttons": n}`: how many got one. Refused when none of them has anything to make one of.
fn run_create_subpicture(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let wanted: Vec<usize> = params
        .get("buttons")
        .and_then(Value::as_array)
        .map(|buttons| {
            buttons
                .iter()
                .filter_map(|index| index.as_u64().and_then(|index| usize::try_from(index).ok()))
                .collect()
        })
        .ok_or_else(|| "parameter \"buttons\" must be a list of button numbers".to_string())?;
    let menu = session
        .project
        .menu(menu_id)
        .ok_or_else(|| format!("menu {} does not exist", menu_id.0))?;
    // The menu's PSD artwork, when it is made from one (also under a motion video, M6.402).
    let art = match menu.background.document() {
        Some(asset) => session
            .project
            .assets
            .get(&asset)
            .map(|asset| asset.media_file().into_owned())
            .filter(|path| {
                path.extension()
                    .is_some_and(|extension| extension.eq_ignore_ascii_case("psd"))
            })
            .map(|path| {
                disccraft_photo::psd_button_artwork_with_sets(
                    &path,
                    (
                        &disccraft_menu::layer_eyes(menu),
                        &disccraft_menu::layer_places(menu),
                    ),
                    &disccraft_menu::layer_sets(menu),
                )
            })
            .transpose()
            .map_err(|error| error.to_string())?,
        None => None,
    };
    let frame = disccraft_project::frame_size(&session.project.settings);
    // A set's place on the frame, as the import puts its button (M6.1296: where the PSD lies in the frame; it was
    // stretched over the whole frame, and a button of a PSD fitted between black bars was found by its name only).
    let near = |a: u16, b: u16| a.abs_diff(b) <= 2;
    let mut made = Vec::new();
    for index in wanted {
        let Some(button) = menu.buttons.get(index) else {
            return Err(format!("button {index} does not exist"));
        };
        let rect = button.rect;
        let artwork = art.as_ref().and_then(|art| {
            let canvas = disccraft_project::CanvasPlace::of(menu, art.size, frame);
            let placed = art.buttons.iter().find(|found| {
                let place = canvas.button_rect(found.place);
                near(rect.x, place.x)
                    && near(rect.y, place.y)
                    && near(rect.w, place.w)
                    && near(rect.h, place.h)
            });
            // Moved or resized: its set by name, when only one has it.
            let named = || {
                let mut same = art
                    .buttons
                    .iter()
                    .filter(|found| !found.name.is_empty() && found.name == button.name);
                let first = same.next();
                first.filter(|_| same.next().is_none())
            };
            placed.or_else(named)?.artwork.as_ref()
        });
        let subpicture = match artwork {
            Some(artwork) => disccraft_project::Subpicture::from_values(
                u16::try_from(artwork.width).ok().unwrap_or(0),
                u16::try_from(artwork.height).ok().unwrap_or(0),
                &artwork.values,
            ),
            None => own_subpicture(menu, button),
        };
        if let Some(subpicture) = subpicture {
            made.push((index, subpicture));
        }
    }
    if made.is_empty() {
        return Err(
            "none of the buttons has anything to make a subpicture of (no artwork, text or video thumbnail)"
                .to_string(),
        );
    }
    let count = made.len();
    if let Some(menu) = session.project.menu_mut(menu_id) {
        for (index, subpicture) in made {
            replace_subpicture(menu, index, Some(subpicture), frame)?;
        }
    }
    Ok(object(&[("buttons", Value::from(count))]))
}

/// A button's own subpicture of its text and video thumbnail ([`disccraft_menu::own_subpicture`]), placed relative
/// to its content box.
fn own_subpicture(
    menu: &Menu,
    button: &disccraft_project::Button,
) -> Option<disccraft_project::Subpicture> {
    let (area, values) = disccraft_menu::own_subpicture(menu, button)?;
    let mut subpicture = disccraft_project::Subpicture::from_values(area.w, area.h, &values)?;
    let content = button.content_box();
    let relative =
        |start: u16, from: u16| i16::try_from(i32::from(start) - i32::from(from)).unwrap_or(0);
    subpicture.area = (area != content).then_some(disccraft_project::ContentBox {
        x: relative(area.x, content.x),
        y: relative(area.y, content.y),
        w: area.w,
        h: area.h,
    });
    Some(subpicture)
}

/// Gives button `index` `subpicture` in place of its own; when either reaches past the content box (a pasted layer,
/// M6.329), the button's rectangle is fitted to its content again.
fn replace_subpicture(
    menu: &mut Menu,
    index: usize,
    subpicture: Option<disccraft_project::Subpicture>,
    frame: (u16, u16),
) -> Result<(), String> {
    let Some(button) = menu.buttons.get_mut(index) else {
        return Err(format!("button {index} does not exist"));
    };
    let reaching =
        |sub: Option<&disccraft_project::Subpicture>| sub.is_some_and(|sub| sub.area.is_some());
    let refit = reaching(button.subpicture.as_ref()) || reaching(subpicture.as_ref());
    button.subpicture = subpicture;
    if refit {
        refit_button(menu, index, frame)?;
    }
    Ok(())
}

/// Encore's Edit ▸ Paste as Subpicture: the shape of a copied layer (an image or a shape) becomes colour 1 of the
/// button's own subpicture (a `(=1)` layer), over what the subpicture had; a button without one gets one, so it is
/// highlighted by that shape instead of its text or frame. M6.1318: as in Encore, the shape is centred on the button
/// (its rectangle, as the button set's layers outline it in Encore), wherever the layer lay; before, it stayed where
/// the layer was and a layer that missed the button was refused. Where the shape reaches past the button, the
/// subpicture reaches as far and the button widens to it (M6.329: Encore's button set takes the layer in), its text
/// and thumbnail staying where they are; a turned button widens in its own upright frame, turned with it (M6.360).
/// The subpicture ends at the frame's edges (Encore's set can reach past them); a shape centred past the left or top
/// edge is cut there as Encore cuts it, not moved in (M6.1339). The shape's pixels a quarter opaque or more (64 of
/// 255) are marked, as Encore marks them (M6.1339; before, half). M6.1386: a layer of a menu's PSD (chosen with the
/// Direct Selection tool) is pasted too, as that menu draws it, as Encore pastes one (docs/encore-behavior.md 9.79);
/// the button reaches as far as the layer's pixels that are not transparent, as Encore's (9.87; before, as far as the
/// graphic's box, a transparent border too).
fn run_paste_subpicture(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let index = req_usize(params, "button")?;
    let copied = copied_layer(params)?;
    let frame = disccraft_project::frame_size(&session.project.settings);
    let button = session
        .project
        .menu(menu_id)
        .ok_or_else(|| format!("menu {} does not exist", menu_id.0))?
        .buttons
        .get(index)
        .ok_or_else(|| format!("button {index} does not exist"))?
        .clone();
    let content = button.content_box();
    if content.w == 0 || content.h == 0 {
        return Err("the button has no size".to_string());
    }
    // Where the subpicture lies now (over the content box without one), and where the layer is.
    let current = button.subpicture_rect().unwrap_or(content);
    let turned = disccraft_project::normalized_angle(i32::from(button.orientation.angle)) != 0;
    let pivot = button.content_centre();
    let angle = button.orientation.angle;
    let pasted = match copied {
        Copied::Graphic(graphic) => {
            Pasted::of_graphic(&session.project, graphic, button.rect, frame)?
        }
        Copied::PsdLayer(source, layer) => {
            Pasted::of_psd_layer(&session.project, (source, layer), button.rect, frame)?
        }
    };
    let layer = pasted
        .inked(frame)
        .ok_or_else(|| "the layer draws nothing in the frame".to_string())?;
    let (area, covered) = if turned {
        turned_coverage(&pasted, layer, current, (pivot, angle))
    } else {
        let area = union(current, layer);
        (area, pasted.coverage(area))
    };
    let (width, height) = (usize::from(area.w), usize::from(area.h));
    // What the subpicture had, stretched over where it lay, now inside the wider area.
    let old = button.subpicture.as_ref().and_then(|old| {
        Some((
            old.values()?,
            usize::from(old.width),
            usize::from(old.height),
        ))
    });
    let mut values = vec![0_u8; width * height];
    if let Some((pixels, old_w, old_h)) = old {
        let (cw, ch) = (usize::from(current.w).max(1), usize::from(current.h).max(1));
        let (dx, dy) = (
            usize::from(current.x.saturating_sub(area.x)),
            usize::from(current.y.saturating_sub(area.y)),
        );
        for y in 0..ch {
            let source_row = y * old_h / ch;
            for x in 0..cw {
                let value = pixels
                    .get(source_row * old_w + x * old_w / cw)
                    .copied()
                    .unwrap_or(0);
                if let Some(slot) = values.get_mut((y + dy) * width + x + dx) {
                    *slot = value;
                }
            }
        }
    }
    for (value, covers) in values.iter_mut().zip(&covered) {
        if *covers {
            *value = 1;
        }
    }
    let mut subpicture = disccraft_project::Subpicture::from_values(area.w, area.h, &values)
        .ok_or_else(|| "the subpicture would be too large".to_string())?;
    let relative =
        |start: u16, from: u16| i16::try_from(i32::from(start) - i32::from(from)).unwrap_or(0);
    subpicture.area = (area != content).then_some(disccraft_project::ContentBox {
        x: relative(area.x, content.x),
        y: relative(area.y, content.y),
        w: area.w,
        h: area.h,
    });
    let menu = session
        .project
        .menu_mut(menu_id)
        .ok_or_else(|| format!("menu {} does not exist", menu_id.0))?;
    if let Some(button) = menu.buttons.get_mut(index) {
        button.subpicture = Some(subpicture);
    }
    // The button's rectangle takes the subpicture in (its content box stays).
    refit_button(menu, index, frame)?;
    Ok(empty_object())
}

/// [`run_paste_subpicture`] for a button turned by a free angle about `pivot` (M6.360): its subpicture lies in the
/// button's own, upright frame and is drawn turned. The layer (`layer`: where it lies on screen) is turned back into
/// that frame; the subpicture's area (`current`, upright) widens to hold it, and each of its pixels takes the
/// layer's coverage at the screen pixel it is drawn on. The area does not reach left of or above the frame's origin.
fn turned_coverage(
    pasted: &Pasted,
    layer: disccraft_project::Rect,
    current: disccraft_project::Rect,
    ((cx, cy), angle): ((f32, f32), i16),
) -> (disccraft_project::Rect, Vec<bool>) {
    let on_screen = pasted.coverage(layer);
    let (sin, cos) = (f32::from(angle) / 10.0).to_radians().sin_cos();
    // Upright → screen, and screen → upright (as the highlight draws a turned subpicture).
    let to_screen = |x: f32, y: f32| {
        let (px, py) = (x - cx, y - cy);
        (px * cos - py * sin + cx, px * sin + py * cos + cy)
    };
    let to_upright = |x: f32, y: f32| {
        let (px, py) = (x - cx, y - cy);
        (px * cos + py * sin + cx, -px * sin + py * cos + cy)
    };
    let (x0, y0) = (f32::from(layer.x), f32::from(layer.y));
    let (x1, y1) = (x0 + f32::from(layer.w), y0 + f32::from(layer.h));
    let corners = [
        to_upright(x0, y0),
        to_upright(x1, y0),
        to_upright(x0, y1),
        to_upright(x1, y1),
    ];
    let bound = |pick: fn(&(f32, f32)) -> f32, lowest: bool| {
        let values = corners.iter().map(pick);
        if lowest {
            values.fold(f32::INFINITY, f32::min).floor()
        } else {
            values.fold(f32::NEG_INFINITY, f32::max).ceil()
        }
    };
    let side = |value: f32| -> u16 {
        // Rounded and kept between 0 and the largest frame position; `as` saturates.
        value.clamp(0.0, f32::from(u16::MAX)) as u16
    };
    let left = side(bound(|c| c.0, true)).min(current.x);
    let top = side(bound(|c| c.1, true)).min(current.y);
    let right = side(bound(|c| c.0, false)).max(current.x.saturating_add(current.w));
    let bottom = side(bound(|c| c.1, false)).max(current.y.saturating_add(current.h));
    let area = disccraft_project::Rect {
        x: left,
        y: top,
        w: right.saturating_sub(left).max(1),
        h: bottom.saturating_sub(top).max(1),
    };
    let (width, height) = (usize::from(area.w), usize::from(area.h));
    let layer_w = usize::from(layer.w);
    let mut covered = vec![false; width * height];
    for row in 0..height {
        for col in 0..width {
            let (sx, sy) = to_screen(
                f32::from(area.x) + col as f32 + 0.5,
                f32::from(area.y) + row as f32 + 0.5,
            );
            let (dx, dy) = (sx.floor() - x0, sy.floor() - y0);
            if dx < 0.0 || dy < 0.0 || dx >= f32::from(layer.w) || dy >= f32::from(layer.h) {
                continue;
            }
            // Inside the layer's rectangle; `as` truncates the non-negative position.
            let at = (dy as usize) * layer_w + dx as usize;
            if on_screen.get(at).copied().unwrap_or(false)
                && let Some(slot) = covered.get_mut(row * width + col)
            {
                *slot = true;
            }
        }
    }
    (area, covered)
}

/// What `button.pasteSubpicture` pastes.
enum Copied {
    /// A menu graphic (an image or a shape).
    Graphic(disccraft_project::MenuGraphic),
    /// A layer of a menu's PSD (M6.1386): the menu and the layer's PSD layer id.
    PsdLayer(MenuId, u32),
}

/// `button.pasteSubpicture`'s `graphic` or `psdLayer` (one of the two).
fn copied_layer(params: &Value) -> Result<Copied, String> {
    let given = |name: &str| params.get(name).filter(|value| !value.is_null());
    match (given("graphic"), given("psdLayer")) {
        (Some(graphic), None) => serde_json::from_value(graphic.clone())
            .map(Copied::Graphic)
            .map_err(|error| format!("parameter \"graphic\" is not a menu graphic: {error}")),
        (None, Some(layer)) => {
            let menu = layer.get("menu").and_then(Value::as_u64).ok_or_else(|| {
                "parameter \"psdLayer\" needs \"menu\", the id of a menu".to_string()
            })?;
            let id = layer
                .get("layer")
                .and_then(Value::as_u64)
                .and_then(|id| u32::try_from(id).ok())
                .ok_or_else(|| {
                    "parameter \"psdLayer\" needs \"layer\", a PSD layer id".to_string()
                })?;
            Ok(Copied::PsdLayer(MenuId(menu), id))
        }
        _ => Err("give either \"graphic\" or \"psdLayer\"".to_string()),
    }
}

/// A copied layer placed for Paste as Subpicture: how opaque it draws each pixel of its box, the box centred on the
/// button, where that may put it past the frame's left or top edge. M6.1339: Encore cuts it there (a 300-wide layer
/// pasted on a button at x 10..110 marks x 0..209 of the frame); before, the box was moved right or down to the edge.
struct Pasted {
    /// Where its box's top left corner is in the frame (left of or above the origin too).
    at: (i32, i32),
    /// The box's width.
    width: usize,
    /// Each pixel's alpha (of 255) over the box, row by row.
    alpha: Vec<u8>,
}

impl Pasted {
    /// A menu graphic (turned by its free angle), its box centred on `button`. To be drawn whole, it is drawn `pad`
    /// pixels right of and below where it is centred, in a frame as much larger.
    fn of_graphic(
        project: &disccraft_project::Project,
        graphic: disccraft_project::MenuGraphic,
        button: disccraft_project::Rect,
        frame: (u16, u16),
    ) -> Result<Self, String> {
        let (x, y) = centred_on_button(graphic.rect, button);
        // Room for the box past the origin, and for its corners when it is turned by its free angle.
        let reach = i32::from(graphic.rect.w) + i32::from(graphic.rect.h);
        let place = |start: i32, side: u16| -> Option<(u16, u16, u16)> {
            let pad = u16::try_from(reach + start.min(0).saturating_neg()).ok()?;
            let at = u16::try_from(start + i32::from(pad)).ok()?;
            Some((at, pad, side.checked_add(pad)?))
        };
        let too_large = || "the layer is too large".to_string();
        let (at_x, pad_x, width) = place(x, frame.0).ok_or_else(too_large)?;
        let (at_y, pad_y, height) = place(y, frame.1).ok_or_else(too_large)?;
        let moved = disccraft_project::MenuGraphic {
            rect: disccraft_project::Rect {
                x: at_x,
                y: at_y,
                ..graphic.rect
            },
            ..graphic
        };
        let drawn = disccraft_project::rotated_bounds(moved.rect, moved.orientation.angle);
        let alpha = disccraft_menu::graphic_alpha(project, &moved, drawn, (width, height))
            .ok_or_else(|| "the layer has no size".to_string())?;
        Ok(Self {
            at: (
                i32::from(drawn.x) - i32::from(pad_x),
                i32::from(drawn.y) - i32::from(pad_y),
            ),
            width: usize::from(drawn.w),
            alpha,
        })
    }

    /// The layer `layer` of the PSD of menu `source` (M6.1386), as that menu draws it in its frame of `frame` pixels
    /// (where it put the layer, M6.1331; shown or not, at full opacity): the box of its pixels centred on `button`.
    fn of_psd_layer(
        project: &disccraft_project::Project,
        (source, layer): (MenuId, u32),
        button: disccraft_project::Rect,
        frame: (u16, u16),
    ) -> Result<Self, String> {
        let menu = project
            .menu(source)
            .ok_or_else(|| format!("menu {} does not exist", source.0))?;
        let path = menu
            .background
            .document()
            .and_then(|asset| project.assets.get(&asset))
            .map(|asset| std::path::PathBuf::from(&asset.path))
            .filter(|path| disccraft_photo::is_document(path))
            .ok_or_else(|| format!("menu {} is not made from a layered document", source.0))?;
        let found =
            disccraft_photo::psd_layer_alpha(&path, &disccraft_menu::layer_places(menu), layer)
                .map_err(|error| error.to_string())?
                .ok_or_else(|| format!("the menu's document has no layer {layer} that draws"))?;
        let canvas = disccraft_photo::picture_size(&path).map_err(|error| error.to_string())?;
        let place = disccraft_project::CanvasPlace::of(menu, canvas, frame);
        let (width, height, alpha) = on_frame_pixels(&found, &place)?;
        let (x, y) = centred_on_button(
            disccraft_project::Rect {
                x: 0,
                y: 0,
                w: width,
                h: height,
            },
            button,
        );
        Ok(Self {
            at: (x, y),
            width: usize::from(width),
            alpha,
        })
    }

    /// The alpha it draws the frame pixel (`x`, `y`) with (0 outside its box).
    fn alpha_at(&self, x: i32, y: i32) -> u8 {
        let (Ok(dx), Ok(dy)) = (
            usize::try_from(x.saturating_sub(self.at.0)),
            usize::try_from(y.saturating_sub(self.at.1)),
        ) else {
            return 0;
        };
        if dx >= self.width {
            return 0;
        }
        dy.checked_mul(self.width)
            .and_then(|row| self.alpha.get(row + dx))
            .copied()
            .unwrap_or(0)
    }

    /// The part of a frame of `frame` pixels it draws anything on (alpha above 0): how far the button reaches, as
    /// Encore's reaches as far as the layer's pixels that are not transparent (M6.1386, docs/encore-behavior.md 9.87;
    /// before, as far as the graphic's box). `None` when it draws nothing there.
    fn inked(&self, frame: (u16, u16)) -> Option<disccraft_project::Rect> {
        if self.width == 0 {
            return None;
        }
        let mut found: Option<(i32, i32, i32, i32)> = None;
        for (row, values) in self.alpha.chunks_exact(self.width).enumerate() {
            let y = self.at.1.saturating_add(i32::try_from(row).ok()?);
            if y < 0 || y >= i32::from(frame.1) {
                continue;
            }
            for (column, value) in values.iter().enumerate() {
                let x = self.at.0.saturating_add(i32::try_from(column).ok()?);
                if *value == 0 || x < 0 || x >= i32::from(frame.0) {
                    continue;
                }
                found = Some(found.map_or((x, y, x + 1, y + 1), |(x0, y0, x1, y1)| {
                    (x0.min(x), y0.min(y), x1.max(x + 1), y1.max(y + 1))
                }));
            }
        }
        let (x0, y0, x1, y1) = found?;
        let side = |value: i32| u16::try_from(value).ok();
        Some(disccraft_project::Rect {
            x: side(x0)?,
            y: side(y0)?,
            w: side(x1 - x0)?,
            h: side(y1 - y0)?,
        })
    }

    /// Which pixels of `area` (a rectangle of the frame, row by row) it marks: those it draws a quarter opaque or more
    /// ([`disccraft_menu::SUBPICTURE_ALPHA`]).
    fn coverage(&self, area: disccraft_project::Rect) -> Vec<bool> {
        let mut covered = Vec::with_capacity(usize::from(area.w) * usize::from(area.h));
        for y in 0..area.h {
            for x in 0..area.w {
                let alpha = self.alpha_at(
                    i32::from(area.x) + i32::from(x),
                    i32::from(area.y) + i32::from(y),
                );
                covered.push(alpha >= disccraft_menu::SUBPICTURE_ALPHA);
            }
        }
        covered
    }
}

/// The pixels of a layer of a PSD ([`disccraft_photo::LayerAlpha`], on its canvas) in the frame's pixels, where
/// `place` puts the canvas in the frame: each pixel of the frame takes the alpha of the canvas pixel at its centre.
/// The box's width and height, and the alpha over it row by row.
fn on_frame_pixels(
    found: &disccraft_photo::LayerAlpha,
    place: &disccraft_project::CanvasPlace,
) -> Result<(u16, u16, Vec<u8>), String> {
    let too_large = || "the layer is too large".to_string();
    let [kx, _, _, ky, ex, ey] = place.frame_to_canvas();
    if !(kx.is_finite() && ky.is_finite() && kx > 0.0 && ky > 0.0) {
        return Err(too_large());
    }
    let [left, top, width, height] = found.area;
    // The box's edges in the frame (canvas pixels well within f64's exact integers).
    let frame_at = |canvas: i64, scale: f64, offset: f64| (canvas as f64 - offset) / scale;
    let x0 = frame_at(left, kx, ex).floor();
    let y0 = frame_at(top, ky, ey).floor();
    let x1 = frame_at(left.saturating_add(width), kx, ex).ceil();
    let y1 = frame_at(top.saturating_add(height), ky, ey).ceil();
    // Whole and checked to fit; `as` saturates.
    let side = |value: f64| {
        (1.0..=f64::from(u16::MAX))
            .contains(&value)
            .then_some(value as u16)
    };
    let (w, h) = (
        side(x1 - x0).ok_or_else(too_large)?,
        side(y1 - y0).ok_or_else(too_large)?,
    );
    let most = disccraft_photo::MAX_PRESS_PIXELS;
    let pixels = usize::from(w)
        .checked_mul(usize::from(h))
        .filter(|pixels| u64::try_from(*pixels).is_ok_and(|pixels| pixels <= most))
        .ok_or_else(too_large)?;
    // The canvas pixel under a frame pixel's centre, from the box's corner; `as` saturates.
    let under = |frame: f64, scale: f64, offset: f64, from: i64| {
        ((scale * (frame + 0.5) + offset).floor() as i64).saturating_sub(from)
    };
    let mut alpha = Vec::with_capacity(pixels);
    for row in 0..h {
        let dy = under(y0 + f64::from(row), ky, ey, top);
        for column in 0..w {
            let dx = under(x0 + f64::from(column), kx, ex, left);
            let value = if (0..width).contains(&dx) && (0..height).contains(&dy) {
                usize::try_from(dy.saturating_mul(width).saturating_add(dx))
                    .ok()
                    .and_then(|at| found.alpha.get(at))
                    .copied()
                    .unwrap_or(0)
            } else {
                0
            };
            alpha.push(value);
        }
    }
    Ok((w, h, alpha))
}

/// Where a box of `rect`'s size starts when its centre is the centre of `button` (a button's rectangle, where it is
/// on screen, a turned button's too): where Encore's Paste as Subpicture puts the shape (M6.1318). It may be left
/// of or above the frame's origin (M6.1339).
fn centred_on_button(rect: disccraft_project::Rect, button: disccraft_project::Rect) -> (i32, i32) {
    // In half pixels: the button's centre less half the shape, rounded down to a whole pixel.
    let start = |at: u16, size: u16, shape: u16| {
        let twice = 2 * i32::from(at) + i32::from(size) - i32::from(shape);
        twice.div_euclid(2)
    };
    (
        start(button.x, button.w, rect.w),
        start(button.y, button.h, rect.h),
    )
}

/// The smallest rectangle holding both.
fn union(a: disccraft_project::Rect, b: disccraft_project::Rect) -> disccraft_project::Rect {
    let x0 = a.x.min(b.x);
    let y0 = a.y.min(b.y);
    let x1 = a.x.saturating_add(a.w).max(b.x.saturating_add(b.w));
    let y1 = a.y.saturating_add(a.h).max(b.y.saturating_add(b.h));
    disccraft_project::Rect {
        x: x0,
        y: y0,
        w: x1 - x0,
        h: y1 - y0,
    }
}

/// A button's own subpicture (its highlight, as a PSD's `(=1)`–`(=3)` layers give it) from a PNG stretched over the
/// button: transparent pixels none, the others colour 1 to 3 of the colour set by how light they are (null: none,
/// back to the text or frame highlight).
fn run_set_subpicture(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let button = req_usize(params, "button")?;
    let subpicture = match params.get("path") {
        None | Some(Value::Null) => None,
        Some(Value::String(path)) => {
            let (width, height, values) =
                disccraft_menu::subpicture_from_png(std::path::Path::new(path))
                    .map_err(|error| error.to_string())?;
            let size = |value: u32| u16::try_from(value).map_err(|_| format!("{path}: too large"));
            Some(
                disccraft_project::Subpicture::from_values(size(width)?, size(height)?, &values)
                    .ok_or_else(|| {
                        format!("{path}: no highlight in it (every pixel transparent)")
                    })?,
            )
        }
        Some(_) => return Err("parameter \"path\" must be a PNG path or null".to_string()),
    };
    let frame = disccraft_project::frame_size(&session.project.settings);
    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    replace_subpicture(menu, button, subpicture, frame)?;
    Ok(empty_object())
}

/// Encore's button Transition: a video played after the button is activated, before its link (null: none).
fn run_set_transition(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let button = req_usize(params, "button")?;
    let asset = match params.get("asset") {
        None | Some(Value::Null) => None,
        Some(value) => Some(disccraft_project::AssetId(value.as_u64().ok_or_else(
            || "parameter \"asset\" must be a video asset id or null".to_string(),
        )?)),
    };
    if let Some(asset) = asset {
        let kind = session.project.assets.get(&asset).map(|asset| asset.kind);
        if kind != Some(disccraft_project::AssetKind::Video) {
            return Err(format!("asset {} is not a video", asset.0));
        }
    }
    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    let Some(target) = menu.buttons.get_mut(button) else {
        return Err(format!("button {button} does not exist"));
    };
    target.transition = asset;
    Ok(empty_object())
}

/// Encore's "Set as Blu-ray Pop-up Menu".
/// Encore's "Set as Blu-ray Pop-up Menu" for the menu and all its pages (Encore's pages are one menu): a pop-up
/// menu's pages pop up together over the title (M10.29).
fn run_set_popup(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let on = params
        .get("on")
        .and_then(Value::as_bool)
        .ok_or_else(|| "parameter \"on\" must be true or false".to_string())?;
    if session.project.menu(menu_id).is_none() {
        return Err(format!("menu {} does not exist", menu_id.0));
    }
    let pages = session.project.menu_pages(menu_id);
    for page in &pages {
        if let Some(menu) = session.project.menu_mut(*page) {
            menu.popup = on;
        }
    }
    // M6.579: a menu that is no pop-up any more is no timeline's pop-up menu either (Encore lists only pop-ups there).
    if !on {
        for timeline in session.project.timelines.values_mut() {
            if let Link::Menu { id, .. } = timeline.popup_menu
                && pages.contains(&id)
            {
                timeline.popup_menu = Link::NotSet;
            }
        }
    }
    Ok(empty_object())
}

/// Encore's pop-up 背景タイムライン / 背景フレーム: the timeline and time the editor shows a pop-up menu over
/// (null: none). Leaving the timecode out keeps the time (or starts at 0).
fn run_set_popup_background(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let timeline = match params.get("timeline") {
        None | Some(Value::Null) => None,
        Some(value) => Some(disccraft_project::TimelineId(value.as_u64().ok_or_else(
            || "parameter \"timeline\" must be a timeline id or null".to_string(),
        )?)),
    };
    if let Some(timeline) = timeline
        && !session.project.timelines.contains_key(&timeline)
    {
        return Err(format!("timeline {} does not exist", timeline.0));
    }
    // M6.1403: a time of the timeline counts its own frames (an HD title's on a Blu-ray).
    let rate = timeline.map_or_else(
        || session.project.settings.frame_rate(),
        |timeline| super::timeline::timecode_rate(&session.project, timeline),
    );
    let time = opt_str(params, "timecode")?
        .map(|text| {
            disccraft_project::parse_time_at(&text, rate).map_err(|error| error.to_string())
        })
        .transpose()?;
    if time.is_some_and(|time| time.0 < 0) {
        return Err("\"timecode\" must not be negative".to_string());
    }
    let Some(menu) = session.project.menu(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    // M6.893: a frame of that timeline. (The frame kept from another timeline that is longer: from its start.)
    let kept = menu.popup_background.map(|background| background.time);
    let background = match timeline {
        None => None,
        Some(timeline) => Some(disccraft_project::PopupBackground {
            timeline,
            time: match time {
                Some(time) => super::timeline::time_on_timeline(session, timeline, time)?,
                None => kept
                    .and_then(|kept| {
                        super::timeline::time_on_timeline(session, timeline, kept).ok()
                    })
                    .unwrap_or_default(),
            },
        }),
    };
    // M6.579: Encore's pages are one menu with one Pop-up tab: every page shows over the same frame.
    for page in session.project.menu_pages(menu_id) {
        if let Some(menu) = session.project.menu_mut(page) {
            menu.popup_background = background;
        }
    }
    Ok(empty_object())
}

/// Encore's ループ回数 of a motion menu: once (なし), a number of plays after the first (2: three plays in all), forever
/// (無限), or null for the earlier rule (once with an end action, forever without).
fn run_set_loops(session: &mut Session, params: &Value) -> CommandResult {
    use disccraft_project::{MAX_MENU_LOOPS, MenuLoops};
    let menu_id = MenuId(req_u64(params, "menu")?);
    let loops = match params.get("loops") {
        None => return Err("parameter \"loops\" is required".to_string()),
        Some(Value::Null) => None,
        Some(Value::String(text)) if text == "once" => Some(MenuLoops::Once),
        Some(Value::String(text)) if text == "forever" => Some(MenuLoops::Forever),
        Some(value) => {
            let times = value
                .as_u64()
                .and_then(|n| u16::try_from(n).ok())
                .filter(|n| (1..=MAX_MENU_LOOPS).contains(n))
                .ok_or_else(|| {
                    format!(
                        "\"loops\" must be \"once\", \"forever\", 1 to {MAX_MENU_LOOPS} or null"
                    )
                })?;
            // M6.1668: the plays after the first (Encore's ループ回数): 1 plays twice.
            Some(MenuLoops::Times(times))
        }
    };
    set_on_pages(session, menu_id, &loops, |menu| &mut menu.loops)
}

/// Encore's ループポイント of a motion menu: where the later plays start (null: from the start).
fn run_set_loop_point(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let point = match params.get("timecode") {
        None => return Err("parameter \"timecode\" is required (a timecode, or null)".to_string()),
        Some(Value::Null) => None,
        Some(Value::String(text)) if text.trim().is_empty() => None,
        Some(Value::String(text)) => Some(
            disccraft_project::parse_time(text.trim(), &session.project.settings)
                .map_err(|error| error.to_string())?,
        ),
        Some(_) => return Err("\"timecode\" must be a timecode or null".to_string()),
    };
    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    if let Some(point) = point {
        let Some(seconds) = menu.motion_seconds() else {
            return Err(
                "only a motion menu (a video background, or motion buttons) has a loop point"
                    .to_string(),
            );
        };
        if point.0 <= 0 || point.seconds() >= f64::from(seconds) {
            return Err(format!(
                "the loop point must be inside the motion (0 to {seconds} s)"
            ));
        }
    }
    set_on_pages(session, menu_id, &point, |menu| &mut menu.loop_point)
}

/// Encore's モーションボタン: the menu's video thumbnails play (all of them), and the menu becomes a motion menu
/// (15 seconds over a still background unless it has a duration).
fn run_set_animate_buttons(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let on = match params.get("on") {
        Some(Value::Bool(on)) => *on,
        _ => return Err("parameter \"on\" must be true or false".to_string()),
    };
    set_on_pages(session, menu_id, &on, |menu| &mut menu.animate_buttons)
}

/// Which highlight group a button uses.
fn run_set_highlight_group(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let button = req_usize(params, "button")?;
    let group = req_u64(params, "group")?;
    if session.project.menu(menu_id).is_none() {
        return Err(format!("menu {} does not exist", menu_id.0));
    }
    let group = highlight_group_param(&session.project, menu_id, group)?;
    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    let Some(target) = menu.buttons.get_mut(button) else {
        return Err(format!("button index {button} is out of range"));
    };
    target.highlight_group = group;
    Ok(empty_object())
}

fn run_add_button(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let label = req_str(params, "label")?;
    let link = opt_link(params, "target")?;
    let rect = opt_rect(params, "rect")?;

    let index = session
        .project
        .add_button(menu_id, label, rect, link)
        .map_err(|error| error.to_string())?;

    let button = u64::try_from(index).map_err(|_| "button index is too large".to_string())?;
    Ok(object(&[("button", Value::from(button))]))
}

fn run_remove_button(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let button = req_usize(params, "button")?;

    // M6.1254: a PSD button's set goes with it, as Encore's Delete takes it.
    session
        .project
        .delete_buttons(menu_id, &[button])
        .map_err(|error| error.to_string())?;

    Ok(empty_object())
}

fn run_set_rect(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let button = req_usize(params, "button")?;
    let rect = req_rect(params, "rect")?;

    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };

    let Some(target) = menu.buttons.get_mut(button) else {
        return Err(format!("button index {button} is out of range"));
    };

    target.set_rect(rect);
    Ok(empty_object())
}

/// Fits button `index`'s rectangle to its content (Encore's bounds of a button set): when the content is moved out
/// of its box or turned, the rectangle becomes the area the content covers and the box is kept relative to it;
/// otherwise the button is its box again.
pub(crate) fn refit_button(menu: &mut Menu, index: usize, frame: (u16, u16)) -> Result<(), String> {
    let button = menu
        .buttons
        .get(index)
        .ok_or_else(|| format!("button index {index} is out of range"))?
        .clone();
    let content = button.content_box();
    let extent = disccraft_menu::button_extent(menu, &button, frame);
    let turned = disccraft_project::normalized_angle(i32::from(button.orientation.angle)) != 0;
    let target = menu
        .buttons
        .get_mut(index)
        .ok_or_else(|| format!("button index {index} is out of range"))?;
    if !turned && extent == content {
        target.rect = content;
        target.body = None;
    } else {
        let relative =
            |start: u16, from: u16| i16::try_from(i32::from(start) - i32::from(from)).unwrap_or(0);
        target.body = Some(disccraft_project::ContentBox {
            x: relative(content.x, extent.x),
            y: relative(content.y, extent.y),
            w: content.w,
            h: content.h,
        });
        target.rect = extent;
    }
    Ok(())
}

/// Whether `rect` lies inside a frame of `frame` size.
fn inside_frame(rect: Rect, frame: (u16, u16)) -> bool {
    u32::from(rect.x) + u32::from(rect.w) <= u32::from(frame.0)
        && u32::from(rect.y) + u32::from(rect.h) <= u32::from(frame.1)
}

/// An integer parameter as i16.
fn coordinate(params: &Value, name: &str) -> Result<i16, String> {
    params
        .get(name)
        .and_then(Value::as_i64)
        .and_then(|value| i16::try_from(value).ok())
        .ok_or_else(|| format!("parameter \"{name}\" must be an integer"))
}

/// Moves a button's text from its place (Encore's Direct Select tool on the text layer). The text may leave the
/// button, whose rectangle then grows to take it in (it must stay inside the frame and clear of the other buttons).
fn run_set_label_offset(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let button = req_usize(params, "button")?;
    let offset = [coordinate(params, "x")?, coordinate(params, "y")?];
    let frame = disccraft_project::frame_size(&session.project.settings);
    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    let Some(target) = menu.buttons.get_mut(button) else {
        return Err(format!("button index {button} is out of range"));
    };
    target.label_offset = offset;
    let moved = target.clone();
    if disccraft_menu::label_bounds(menu, &moved).is_some_and(|bounds| !inside_frame(bounds, frame))
    {
        return Err("the button's text would leave the frame".to_string());
    }
    refit_button(menu, button, frame)?;
    Ok(empty_object())
}

/// Moves a button's video thumbnail from its place (the Direct Select tool on Encore's `(%)` layer); the button's
/// rectangle grows to take it in.
fn run_set_thumbnail_offset(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let button = req_usize(params, "button")?;
    let offset = [coordinate(params, "x")?, coordinate(params, "y")?];
    let frame = disccraft_project::frame_size(&session.project.settings);
    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    let Some(target) = menu.buttons.get_mut(button) else {
        return Err(format!("button index {button} is out of range"));
    };
    if target.thumbnail.is_none() {
        return Err("the button has no video thumbnail".to_string());
    }
    target.thumbnail_offset = offset;
    let placed = target.thumbnail_placed().map(|area| {
        disccraft_project::rotated_bounds_about(
            area,
            target.content_centre(),
            target.orientation.angle,
        )
    });
    let left_or_top = |value: i16, start: u16| i32::from(start) + i32::from(value) < 0;
    let thumbnail = target.thumbnail_rect();
    if thumbnail
        .is_some_and(|area| left_or_top(offset[0], area.x) || left_or_top(offset[1], area.y))
        || placed.is_some_and(|area| !inside_frame(area, frame))
    {
        return Err("the video thumbnail would leave the frame".to_string());
    }
    refit_button(menu, button, frame)?;
    Ok(empty_object())
}

/// Places a button's video thumbnail (Encore's `(%)` layer): a rectangle of the frame inside the button's content
/// box, kept as a part of the box so it moves and scales with it.
fn run_set_thumbnail_area(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let button = req_usize(params, "button")?;
    let area = req_rect(params, "area")?;
    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    let Some(target) = menu.buttons.get_mut(button) else {
        return Err(format!("button index {button} is out of range"));
    };
    let rect = target.content_box();
    let inside = area.w >= 1
        && area.h >= 1
        && area.x >= rect.x
        && area.y >= rect.y
        && u32::from(area.x) + u32::from(area.w) <= u32::from(rect.x) + u32::from(rect.w)
        && u32::from(area.y) + u32::from(area.h) <= u32::from(rect.y) + u32::from(rect.h);
    if !inside {
        return Err("the video thumbnail must lie inside its button".to_string());
    }
    target.thumbnail = disccraft_project::ThumbnailArea::within(rect, area);
    Ok(empty_object())
}

fn run_set_default_button(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let button = req_u64(params, "button")?;
    let button = u32::try_from(button).map_err(|_| "button index is too large".to_string())?;

    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };

    let len = u32::try_from(menu.buttons.len()).unwrap_or(u32::MAX);
    if button >= len {
        return Err(format!("button index {button} is out of range"));
    }

    menu.default_button = button;
    Ok(empty_object())
}

fn run_set_link(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let button = req_usize(params, "button")?;
    let index = button;
    let target = req_link(params, "target")?;

    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };

    let Some(button) = menu.buttons.get_mut(button) else {
        return Err(format!("button index {button} is out of range"));
    };

    button.link = target;
    // Encore's "Set Name from Link".
    if button.name_from_link {
        let sync = button.sync_name;
        let link = button.link.clone();
        if let Some(name) = Menu::link_target_name(&session.project, &link)
            && let Some(button) = session
                .project
                .menu_mut(menu_id)
                .and_then(|menu| menu.buttons.get_mut(index))
        {
            button.name = name.clone();
            if sync {
                button.label = name;
            }
        }
    }
    Ok(empty_object())
}

/// A menu's override: where to go after the title its end action plays. `null` or no target clears it.
fn run_set_menu_override(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let target = match params.get("target") {
        None | Some(Value::Null) => None,
        Some(_) => Some(req_link(params, "target")?).filter(|link| !matches!(link, Link::NotSet)),
    };
    if let Some(link) = &target
        && !session.project.link_resolves(link)
    {
        return Err("the override target does not exist".to_string());
    }
    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    // M6.1256: its audio and subtitle, when they are given; an override that is removed takes them with it.
    menu.override_streams = match target {
        Some(_) => crate::params::with_streams(menu.override_streams, params)?,
        None => disccraft_project::LinkStreams::default(),
    };
    menu.override_link = target;
    Ok(empty_object())
}

fn run_set_override(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let button = req_usize(params, "button")?;
    let target = match params.get("target") {
        None | Some(Value::Null) => None,
        Some(_) => Some(req_link(params, "target")?).filter(|link| !matches!(link, Link::NotSet)),
    };
    if let Some(link) = &target
        && !session.project.link_resolves(link)
    {
        return Err("the override target does not exist".to_string());
    }
    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    let Some(button) = menu.buttons.get_mut(button) else {
        return Err(format!("button index {button} is out of range"));
    };
    // M6.1262: its audio and subtitle, when they are given; an override that is removed takes them with it.
    button.override_streams = match target {
        Some(_) => crate::params::with_streams(button.override_streams, params)?,
        None => disccraft_project::LinkStreams::default(),
    };
    button.override_link = target;
    Ok(empty_object())
}

/// The audio and subtitle a button selects before it jumps: each key that is present is set (`null` clears it).
fn run_set_streams(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let index = req_usize(params, "button")?;
    let (audio, subtitle) = crate::params::streams_params(params)?;
    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    let Some(button) = menu.buttons.get_mut(index) else {
        return Err(format!("button index {index} is out of range"));
    };
    if let Some(audio) = audio {
        button.audio = audio;
    }
    if let Some(subtitle) = subtitle {
        button.subtitle = subtitle;
    }
    Ok(empty_object())
}

fn run_set_label(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let button = req_usize(params, "button")?;
    let label = req_str(params, "label")?;

    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };

    let Some(button) = menu.buttons.get_mut(button) else {
        return Err(format!("button index {button} is out of range"));
    };

    // Encore's "Sync Button Text and Name".
    if button.sync_name && !label.trim().is_empty() {
        button.name = label.clone();
    }
    button.label = label;
    Ok(empty_object())
}

/// Encore's menu "Offset": the first button's number on the remote's number keys, minus one. On a DVD, the offset plus
/// the count of the buttons that it has (M6.1391: a menu can have more) must fit the 36 numbers of its menu page.
fn run_set_button_offset(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let offset = req_u64(params, "offset")?;
    let offset = u8::try_from(offset)
        .ok()
        .filter(|offset| *offset <= disccraft_project::MAX_BUTTON_OFFSET)
        .ok_or_else(|| {
            format!(
                "parameter \"offset\" must be between 0 and {}",
                disccraft_project::MAX_BUTTON_OFFSET
            )
        })?;
    let Some(menu) = session.project.menu(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    let pressed = session.project.buttons_on_disc(menu).len();
    let most = disccraft_project::MAX_BUTTONS;
    if session.project.settings.kind == disccraft_project::DiscKind::Dvd
        && usize::from(offset).saturating_add(pressed) > most
    {
        return Err(format!(
            "the offset plus the number of buttons must not exceed {most}"
        ));
    }
    if let Some(menu) = session.project.menu_mut(menu_id) {
        menu.button_offset = offset;
    }
    Ok(empty_object())
}

/// Encore's "Automatically Route Buttons".
fn run_set_auto_route(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let on = params
        .get("on")
        .and_then(Value::as_bool)
        .ok_or_else(|| "parameter \"on\" must be true or false".to_string())?;
    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    menu.auto_route = on;
    Ok(empty_object())
}

/// A button's own routing (one-based button numbers, 0 = nowhere). A direction left out keeps its value; the
/// starting point is the button's routes, or the automatic ones.
fn run_set_routes(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let index = req_usize(params, "button")?;
    let Some(menu) = session.project.menu(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    let count = menu.buttons.len();
    if index >= count {
        return Err(format!("button index {index} is out of range"));
    }
    let direction = |name: &str| -> Result<Option<u8>, String> {
        match params.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(value) => value
                .as_u64()
                .and_then(|n| u8::try_from(n).ok())
                .filter(|n| usize::from(*n) <= count)
                .map(Some)
                .ok_or_else(|| format!("parameter \"{name}\" must be 0 or a button number")),
        }
    };
    let (up, down, left, right) = (
        direction("up")?,
        direction("down")?,
        direction("left")?,
        direction("right")?,
    );
    let current = disccraft_menu::button_routes(menu, &session.project.settings.routing)
        .get(index)
        .copied()
        .unwrap_or((0, 0, 0, 0));
    let routes = [
        up.unwrap_or(current.0),
        down.unwrap_or(current.1),
        left.unwrap_or(current.2),
        right.unwrap_or(current.3),
    ];
    let Some(button) = session
        .project
        .menu_mut(menu_id)
        .and_then(|menu| menu.buttons.get_mut(index))
    else {
        return Err(format!("button index {index} is out of range"));
    };
    button.routes = Some(routes);
    Ok(empty_object())
}

/// A button's name (the layer set name in Encore). With "Sync Button Text and Name" on, the text follows.
fn run_set_name(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let button = req_usize(params, "button")?;
    let name = req_str(params, "name")?;
    if name.trim().is_empty() {
        return Err("parameter \"name\" must not be empty".to_string());
    }
    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    let Some(target) = menu.buttons.get_mut(button) else {
        return Err(format!("button index {button} is out of range"));
    };
    if target.sync_name {
        target.label = name.clone();
    }
    target.name = name;
    Ok(empty_object())
}

/// Encore's "Sync Button Text and Name" / "Set Name from Link" switches; turning one on applies it at once.
fn run_set_name_options(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let index = req_usize(params, "button")?;
    let flag = |name: &str| -> Result<Option<bool>, String> {
        match params.get(name) {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Bool(flag)) => Ok(Some(*flag)),
            Some(_) => Err(format!("parameter \"{name}\" must be a boolean")),
        }
    };
    let sync = flag("syncName")?;
    let from_link = flag("nameFromLink")?;
    let link_name = {
        let Some(button) = session
            .project
            .menu(menu_id)
            .and_then(|menu| menu.buttons.get(index))
        else {
            return Err(format!("button index {index} is out of range"));
        };
        Menu::link_target_name(&session.project, &button.link)
    };
    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    let Some(button) = menu.buttons.get_mut(index) else {
        return Err(format!("button index {index} is out of range"));
    };
    if let Some(sync) = sync {
        button.sync_name = sync;
        if sync && !button.label.trim().is_empty() {
            button.name = button.label.clone();
        }
    }
    if let Some(from_link) = from_link {
        button.name_from_link = from_link;
        if from_link && let Some(name) = link_name {
            button.name = name.clone();
            if button.sync_name {
                button.label = name;
            }
        }
    }
    Ok(empty_object())
}

/// Whether highlighting the button already activates it.
fn run_set_auto_activate(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let button = req_usize(params, "button")?;
    let on = params
        .get("on")
        .and_then(Value::as_bool)
        .ok_or_else(|| "parameter \"on\" must be true or false".to_string())?;
    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    let Some(target) = menu.buttons.get_mut(button) else {
        return Err(format!("button index {button} is out of range"));
    };
    target.auto_activate = on;
    Ok(empty_object())
}

/// The audio played (and looped) with a menu; `null` removes it.
fn run_set_audio(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let audio = opt_u64(params, "asset")?.map(AssetId);
    if let Some(asset) = audio {
        let is_audio = session
            .project
            .assets
            .get(&asset)
            .is_some_and(|asset| asset.kind == disccraft_project::AssetKind::Audio);
        if !is_audio {
            return Err(format!("asset {} is not an audio asset", asset.0));
        }
        crate::undecoded::refuse_undecoded(&session.project, asset, 0)?;
    }
    set_on_pages(session, menu_id, &audio, |menu| &mut menu.audio)
}

/// Where a menu goes when its duration is over (still) or it has played once (motion).
fn run_set_end_action(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let target = req_link(params, "target")?;
    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    // M6.1256: the audio and subtitle it selects, when they are given.
    menu.end_action_streams = crate::params::with_streams(menu.end_action_streams, params)?;
    menu.end_action = target;
    Ok(empty_object())
}

/// How long a still menu stays; `null` holds it until a button is pressed.
fn run_set_duration(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let seconds = match opt_u64(params, "seconds")? {
        None => None,
        Some(seconds) => {
            let seconds = u32::try_from(seconds)
                .ok()
                .filter(|seconds| (1..=MAX_MENU_SECONDS).contains(seconds))
                .ok_or_else(|| format!("\"seconds\" must be 1 to {MAX_MENU_SECONDS}"))?;
            Some(seconds)
        }
    };
    set_on_pages(session, menu_id, &seconds, |menu| {
        &mut menu.duration_seconds
    })
}

/// The menu's aspect ratio (a DVD shows every menu at the first menu's).
/// Encore's ハイライトをリッチカラーで書き出し (Blu-ray highlights as 256-colour images).
fn run_set_rich_highlights(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let on = match params.get("on") {
        Some(Value::Bool(on)) => *on,
        _ => return Err("parameter \"on\" must be true or false".to_string()),
    };
    set_on_pages(session, menu_id, &on, |menu| &mut menu.rich_highlights)
}

fn run_set_aspect(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let wide = match req_str(params, "aspect")?.as_str() {
        "4:3" => false,
        "16:9" => true,
        _ => return Err("parameter \"aspect\" must be \"4:3\" or \"16:9\"".to_string()),
    };
    // M6.1289: the PSD of a menu fitted at its own shape, fitted anew at the new aspect ratio as Encore fits it (or
    // kept where it lies, by its size), with everything on it.
    let frame = disccraft_project::frame_size(&session.project.settings);
    let pixel = session
        .project
        .menu(menu_id)
        .and_then(|menu| menu.background.document())
        .and_then(|asset| session.project.assets.get(&asset))
        .and_then(|asset| disccraft_photo::stated_pixel_aspect(std::path::Path::new(&asset.path)));
    for page in session.project.menu_pages(menu_id) {
        if let Some(menu) = session.project.menu_mut(page) {
            disccraft_project::refit_for_aspect(menu, pixel, frame, wide);
        }
    }
    set_on_pages(session, menu_id, &wide, |menu| &mut menu.widescreen)
}

/// Encore's チャプターインデックスを作成 on a template menu: its chapter buttons link to the chapters that follow the
/// first linked one.
fn run_fill_chapter_index(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let linked = session
        .project
        .fill_chapter_index(menu_id)
        .map_err(|error| match error {
            disccraft_project::FillChapterIndexError::NoMenu => {
                format!("menu {} does not exist", menu_id.0)
            }
            disccraft_project::FillChapterIndexError::NoChapterButtons => {
                "the menu has no chapter buttons".to_string()
            }
            disccraft_project::FillChapterIndexError::NoLinkedChapterButton => {
                "link at least one chapter button to a timeline first".to_string()
            }
        })?;
    Ok(object(&[("buttons", Value::from(linked))]))
}

/// Encore's 複数ページのチャプターインデックスを作成 on a template menu: the menu and copies of it, page after page,
/// until every chapter has a button. `{"menus": [id, ...]}`, the menu itself first.
fn run_fill_chapter_index_pages(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let pages = session
        .project
        .fill_chapter_index_pages(menu_id)
        .map_err(|error| match error {
            disccraft_project::FillChapterIndexError::NoMenu => {
                format!("menu {} does not exist", menu_id.0)
            }
            disccraft_project::FillChapterIndexError::NoChapterButtons => {
                "the menu has no chapter buttons".to_string()
            }
            disccraft_project::FillChapterIndexError::NoLinkedChapterButton => {
                "link at least one chapter button to a timeline first".to_string()
            }
        })?;
    let menus: Vec<Value> = pages.iter().map(|page| Value::from(page.0)).collect();
    Ok(object(&[("menus", Value::Array(menus))]))
}

/// Make a menu follow a PSD edited outside (Encore's "Edit Menu in Photoshop"): the PSD becomes the background, the
/// `(+)` groups become the buttons, and the button texts and the text objects are cleared, as they are in the
/// picture now. M10.46: the groups are matched to the menu's buttons (M10.49: by PSD layer id, then by name, then a
/// group renamed in place, [`match_psd_buttons`]): a matched button keeps its number (M6.1523: it took the PSD's order
/// before), link and settings, a new group adds a button after them, a button without a group is removed (the links
/// to the others and the default button follow them). A menu shown by page (the PSD's `(#)` groups) takes in every page of it, each from its own group.
fn run_apply_psd(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let path = req_str(params, "path")?;
    let Some((page, kept, wide)) = session
        .project
        .menu(menu_id)
        .map(|menu| (menu.psd_page, menu.psd_fit, menu.widescreen))
    else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    // M6.1285: where the menu has its PSD, while it is the same size.
    let (pages, asset, fit) = psd_buttons(session, &path, Fitting::Again { kept, wide })?;
    let menus = session.project.menu_pages(menu_id);
    for id in &menus {
        if let Some(menu) = session.project.menu_mut(*id) {
            menu.psd_fit = fit;
        }
    }
    // A menu of one page following a PSD of one page: from page 0, the PSD drawn whole.
    if menus.len() == 1 && pages.len() <= 1 && page.is_none() {
        let found: &[PsdMenuButton] = pages.first().map_or(&[], Vec::as_slice);
        apply_psd_page(session, menu_id, found, &psd_groups(found), asset, true)?;
        session.project.drop_unused_menu_files();
        return Ok(object(&[
            ("asset", Value::from(asset.0)),
            ("buttons", Value::from(found.len())),
        ]));
    }
    // Every page of the menu, each from its page of the PSD (M6.401: the pages made in DiscCraft too, which the menu's
    // PSD has as `(#)` groups since); a page the PSD has no page for takes only the new background, and a PSD page
    // no page takes (a group added in the editor) becomes a new page. The texts and graphics of a menu of pages are
    // not in its PSD and stay; those of one page were written into it and go.
    let (mut targets, left) = assign_psd_pages(session, &menus, pages.len());
    let root = menus.first().copied().unwrap_or(menu_id);
    let mut added = Vec::new();
    for index in left..pages.len() {
        let page = session
            .project
            .add_menu_page(root)
            .map_err(|error| error.to_string())?;
        added.push(Value::from(page.0));
        targets.push((page, Some(index)));
    }
    let single = menus.len() == 1;
    // M6.1267: one automatic colour set for the whole menu, as Encore makes it (docs/encore-behavior.md 9.51).
    let groups = psd_groups(pages.iter().flatten());
    let mut count = 0;
    for (id, index) in targets {
        match index {
            Some(index) => {
                let found: &[PsdMenuButton] = pages.get(index).map_or(&[], Vec::as_slice);
                if id == menu_id {
                    count = found.len();
                }
                let page_groups = groups.page(&pages, index);
                apply_psd_page(session, id, found, &page_groups, asset, single)?;
                if let Some(menu) = session.project.menu_mut(id) {
                    menu.psd_page = u16::try_from(index).ok();
                }
            }
            None => {
                if let Some(menu) = session.project.menu_mut(id) {
                    menu.background = menu.background.with_document(asset);
                    menu.psd_page = Some(disccraft_project::NO_PSD_PAGE);
                    menu.psd_layer_eyes.clear();
                    menu.psd_layer_locks.clear();
                    menu.psd_layer_places.clear();
                    menu.deleted_psd_layers.clear();
                    menu.psd_layer_sets.clear();
                    menu.psd_replacement_layers.clear();
                }
            }
        }
    }
    // The file the menu followed before, when it was one of its own, goes (M6.399).
    session.project.drop_unused_menu_files();
    Ok(object(&[
        ("asset", Value::from(asset.0)),
        ("buttons", Value::from(count)),
        ("pages", Value::from(added)),
    ]))
}

/// The page of a PSD of `count` pages each page of a menu (`menus`, the first first) follows (M6.401), and the first
/// PSD page left for no page: a page keeps the page it shows; the others (pages added in DiscCraft, which the PSD
/// has as groups after its own since, or a menu that showed the PSD whole) take the pages after the last one kept,
/// in order (from page 0 when no page is kept).
fn assign_psd_pages(
    session: &Session,
    menus: &[MenuId],
    count: usize,
) -> (Vec<(MenuId, Option<usize>)>, usize) {
    let own: Vec<Option<usize>> = menus
        .iter()
        .map(|id| {
            session
                .project
                .menu(*id)
                .and_then(|menu| menu.psd_page)
                .map(usize::from)
                .filter(|page| *page < count)
        })
        .collect();
    let mut next = own.iter().flatten().max().map_or(0, |last| last + 1);
    let targets = menus
        .iter()
        .zip(own)
        .map(|(id, own)| match own {
            Some(page) => (*id, Some(page)),
            None if next < count => {
                next += 1;
                (*id, Some(next - 1))
            }
            None => (*id, None),
        })
        .collect();
    (targets, next.max(1))
}

/// Make menu `id` follow its page of an edited PSD, `found` (bottom to top): the buttons matched to the groups
/// ([`match_psd_buttons`]), each keeping its number and a new one after them (M6.1523, [`run_apply_psd`]), with the menu's automatic colours and
/// those buttons' highlight groups, `groups`. `clear`: the menu's texts and graphics were written into the PSD, which
/// shows them now.
fn apply_psd_page(
    session: &mut Session,
    id: MenuId,
    found: &[PsdMenuButton],
    groups: &PsdGroups,
    asset: AssetId,
    clear: bool,
) -> Result<(), String> {
    let old: Vec<(String, Option<u32>, Rect)> = session
        .project
        .menu(id)
        .map(|menu| {
            menu.buttons
                .iter()
                .map(|button| (button.name.clone(), button.psd_layer, button.rect))
                .collect()
        })
        .ok_or_else(|| format!("menu {} does not exist", id.0))?;
    let names: Vec<&str> = old.iter().map(|(name, _, _)| name.as_str()).collect();
    let matched = match_psd_buttons(&old, found);
    let mut used = vec![false; names.len()];
    for index in matched.iter().flatten() {
        if let Some(slot) = used.get_mut(*index) {
            *slot = true;
        }
    }

    // M6.1345: the text of a button made now is drawn as Encore draws a text made on this menu.
    let label_frame_scale = session
        .project
        .menu(id)
        .map(|menu| disccraft_project::new_frame_scale(&session.project.settings, menu.widescreen));
    let Some(menu) = session.project.menu_mut(id) else {
        return Err(format!("menu {} does not exist", id.0));
    };
    // A motion menu keeps its video under the edited PSD (M6.402).
    menu.background = menu.background.with_document(asset);
    // The edited PSD was written without the sets of deleted buttons (M6.1254) and with those of buttons converted to
    // objects as plain groups (M6.1259); each of its sets is a button now.
    menu.deleted_psd_sets.clear();
    menu.converted_psd_sets.clear();
    // And with the eyes set on its layers (M6.1261) and their locks (M6.1702), its layers where they were moved
    // (M6.1331), without those deleted (M6.1505) and with the sets made of them (M6.1523): its own hold now.
    menu.psd_layer_eyes.clear();
    menu.psd_layer_locks.clear();
    menu.psd_layer_places.clear();
    menu.deleted_psd_layers.clear();
    menu.psd_layer_sets.clear();
    menu.psd_replacement_layers.clear();
    groups
        .first
        .give(&mut menu.subpicture_colors, &mut menu.subpicture_opacities);
    groups.second.give(
        &mut menu.second_subpicture_colors,
        &mut menu.second_subpicture_opacities,
    );
    // The texts and graphics were written into the PSD, which now shows them (M6.399: the graphics were drawn
    // twice).
    if clear {
        menu.texts.clear();
        menu.graphics.clear();
    }
    // Each group's button: the one matched, which keeps its number (M6.1523: as Encore's Edit Menu in Photoshop keeps a
    // button's number wherever its set went in the stack, docs/encore-behavior.md 9.133; before, the buttons took the
    // PSD's order, M10.46), or a new one after the others for a group without (the lowest first, as Encore numbers a
    // set added in Photoshop next).
    let mut owners = Vec::with_capacity(found.len());
    for (index, button) in found.iter().enumerate() {
        match matched.get(index).copied().flatten() {
            Some(existing) => owners.push(existing),
            None => {
                let group = groups.groups.get(index).copied().unwrap_or(1);
                menu.buttons
                    .push(psd_button(button, group, label_frame_scale));
                owners.push(menu.buttons.len().saturating_sub(1));
            }
        }
    }
    for (index, (owner, found)) in owners.iter().zip(found).enumerate() {
        let Some(button) = menu.buttons.get_mut(*owner) else {
            continue;
        };
        button.rect = found.rect;
        button.thumbnail = found.thumbnail;
        button.subpicture.clone_from(&found.subpicture);
        // The PSD's layers say where the set's text and video frame are now: what was moved of them in DiscCraft
        // before (the Direct Select tool, a content box of its own) is in the PSD already, or was undone there. Kept,
        // it moved them again from their new places (a video frame away from its picture).
        button.body = None;
        button.label_offset = [0, 0];
        button.thumbnail_offset = [0, 0];
        // M6.592: so is how it was mirrored and turned (the PSD written for PhotoCraft turns the set's layers):
        // kept, it was turned again.
        button.orientation = disccraft_project::Orientation::default();
        button.highlight_group = groups.groups.get(index).copied().unwrap_or(1);
        button.label.clear();
        button.psd_layer = found.layer_id;
        if !found.name.is_empty() {
            button.name.clone_from(&found.name);
        }
        // A chapter index button's prefix gives its kind; an ordinary `(+)` keeps the one set by hand.
        if found.kind != disccraft_project::ButtonKind::Normal {
            button.kind = found.kind;
        }
    }
    // The buttons without a group go.
    let extra: Vec<usize> = (0..names.len())
        .filter(|index| !used.get(*index).copied().unwrap_or(true))
        .collect();
    if !extra.is_empty() {
        session
            .project
            .remove_buttons(id, &extra)
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

/// The menu's button each group of an edited PSD (`found`, bottom to top) is, from the buttons `old` (name, PSD
/// layer id, place), each taken once (M10.49): the one of its name made from the same PSD layer, then the first of
/// its name (an editor that numbers the layers anew on saving still finds them), then the one made from the same
/// layer (a group renamed in Photoshop, which keeps the id); then, where the group or the button has no layer id (a
/// PSD written without them, a button from before M10.49), the first whose place overlaps the group's (a group
/// renamed where it was). Two layer ids that differ are two layers, so a group copied in Photoshop (a new id) never
/// takes the place of one deleted, as it did when the rest were paired in order. `None`: a new button.
fn match_psd_buttons(
    old: &[(String, Option<u32>, Rect)],
    found: &[PsdMenuButton],
) -> Vec<Option<usize>> {
    let mut used = vec![false; old.len()];
    let mut matched: Vec<Option<usize>> = vec![None; found.len()];
    let take =
        |matched: &mut Vec<Option<usize>>,
         used: &mut Vec<bool>,
         pick: &dyn Fn(&PsdMenuButton, &(String, Option<u32>, Rect)) -> bool| {
            for (slot, button) in matched.iter_mut().zip(found) {
                if slot.is_some() {
                    continue;
                }
                let hit = old.iter().enumerate().position(|(index, candidate)| {
                    !used.get(index).copied().unwrap_or(true) && pick(button, candidate)
                });
                if let Some(index) = hit {
                    if let Some(taken) = used.get_mut(index) {
                        *taken = true;
                    }
                    *slot = Some(index);
                }
            }
        };
    let same_layer = |button: &PsdMenuButton, layer: &Option<u32>| {
        button.layer_id.is_some() && button.layer_id == *layer
    };
    let same_name =
        |button: &PsdMenuButton, name: &str| !button.name.is_empty() && name == button.name;
    take(&mut matched, &mut used, &|button, (name, layer, _)| {
        same_name(button, name) && same_layer(button, layer)
    });
    take(&mut matched, &mut used, &|button, (name, _, _)| {
        same_name(button, name)
    });
    take(&mut matched, &mut used, &|button, (_, layer, _)| {
        same_layer(button, layer)
    });
    take(&mut matched, &mut used, &|button, (_, layer, rect)| {
        (button.layer_id.is_none() || layer.is_none()) && overlap(button.rect, *rect)
    });
    matched
}

/// Whether two rectangles share some area.
fn overlap(a: Rect, b: Rect) -> bool {
    let (a_right, a_bottom) = (
        u32::from(a.x) + u32::from(a.w),
        u32::from(a.y) + u32::from(a.h),
    );
    let (b_right, b_bottom) = (
        u32::from(b.x) + u32::from(b.w),
        u32::from(b.y) + u32::from(b.h),
    );
    u32::from(a.x) < b_right
        && u32::from(b.x) < a_right
        && u32::from(a.y) < b_bottom
        && u32::from(b.y) < a_bottom
}

/// A button made from a PSD's `(+)` group: its name, its place, video thumbnail and subpicture, its highlight group
/// in the automatic colour set, no text (the text is in the picture) and no link.
pub(super) fn psd_button(
    found: &PsdMenuButton,
    highlight_group: u8,
    label_frame_scale: Option<u16>,
) -> disccraft_project::Button {
    disccraft_project::Button {
        label_frame_scale,
        effects: Default::default(),
        name: found.name.clone(),
        label: String::new(),
        rect: found.rect,
        link: Link::NotSet,
        auto_activate: false,
        override_link: None,
        override_streams: Default::default(),
        highlight_group,
        sync_name: true,
        name_from_link: false,
        routes: None,
        audio: None,
        subtitle: disccraft_project::SubtitleDefault::NoChange,
        kind: found.kind,
        text_subpicture: false,
        transition: None,
        label_format: Default::default(),
        label_font_style: None,
        shadow: None,
        orientation: Default::default(),
        hidden: false,
        locked: false,
        thumbnail: found.thumbnail,
        subpicture: found.subpicture.clone(),
        label_offset: [0, 0],
        thumbnail_offset: [0, 0],
        body: None,
        psd_layer: found.layer_id,
    }
}

/// An error for a page of a PSD with more buttons than a menu takes. (M6.1391: a DVD's page has 36, and a PSD with more was
/// refused in every project; Encore CS6 takes it in and says so.)
fn few_enough(buttons: usize) -> Result<(), String> {
    let most = disccraft_project::MOST_MENU_BUTTONS;
    if buttons > most {
        return Err(format!(
            "a page of the PSD has {buttons} buttons; a menu holds at most {most}"
        ));
    }
    Ok(())
}

/// An error for a menu spec (a user's library item) with more buttons than a menu takes.
pub(super) fn check_spec_buttons(spec: &disccraft_project::MenuSpec) -> Result<(), String> {
    let most = disccraft_project::MOST_MENU_BUTTONS;
    if spec.buttons.len() > most {
        return Err(format!("a menu spec holds at most {most} buttons"));
    }
    Ok(())
}

/// M6.1391: the menus among `made` with more buttons than the disc's page can have, each with their number, for the
/// notice that Encore CS6 gives at a DVD's import: `[{"menu": id, "buttons": 40}]`, empty when there is none.
fn past_the_disc(project: &disccraft_project::Project, made: &[MenuId]) -> Value {
    let menus = made.iter().filter_map(|id| project.menu(*id));
    let over = menus.filter(|menu| project.has_buttons_past_the_disc(menu));
    over.map(|menu| {
        object(&[
            ("menu", Value::from(menu.id.0)),
            ("buttons", Value::from(menu.buttons.len())),
        ])
    })
    .collect()
}

/// Encore's ファイル ▸ 読み込み ▸ メニュー… / ポップアップメニュー… / メニューページ…: a layered PSD becomes a new menu
/// named after the file (its picture the background, its `(+)` groups the buttons, the lowest group first as
/// Encore numbers them), a Blu-ray
/// pop-up menu with "popup", or a new page of the menu "pageOf". A PSD with `(#)` groups at its top level
/// (Encore's menu pages, M10.27) becomes a menu of pages: the top level the first page, each group the next (the
/// lowest first), every page over the layers they share. A top level without buttons is no page (Encore keeps it
/// as an empty first page, which a disc cannot use): the lowest group is the first page.
fn run_import(session: &mut Session, params: &Value) -> CommandResult {
    let path = req_str(params, "path")?;
    let popup = opt_popup(params)?;
    let page_of = opt_u64(params, "pageOf")?.map(MenuId);
    if let Some(root) = page_of
        && session.project.menu(root).is_none()
    {
        return Err(format!("menu {} does not exist", root.0));
    }
    // M6.1285: fitted into the frame at its own shape, the menu's: a page its menu's, a new menu (M6.1289) the one
    // Encore gives the PSD.
    let wide = match page_of.and_then(|root| session.project.menu(root)) {
        Some(menu) => menu.widescreen,
        None => psd_menu_wide(session, &path),
    };
    let (pages, asset, fit) = psd_buttons(session, &path, Fitting::New { wide })?;
    let paged = pages.len() > 1;
    let start = usize::from(paged && pages.first().is_some_and(Vec::is_empty));
    let first_buttons = pages.get(start).map_or(0, Vec::len);
    // M6.1267: Encore's automatic colour set is the whole menu's: group 2 may be a later page's colours
    // (docs/encore-behavior.md 9.51). A PSD taken in as a page of a menu goes on from the menu's colours.
    let known: Vec<GroupColors> = page_of
        .and_then(|root| session.project.menu(root))
        .map(|menu| {
            [
                GroupColors::of_menu(menu.subpicture_colors, menu.subpicture_opacities),
                GroupColors::of_menu(
                    menu.second_subpicture_colors,
                    menu.second_subpicture_opacities,
                ),
            ]
            .into_iter()
            .take_while(|colors| !colors.is_empty())
            .collect()
        })
        .unwrap_or_default();
    let groups = psd_groups_after(known, pages.iter().flatten());
    let menu_id = match page_of {
        Some(root) => session
            .project
            .add_menu_page(root)
            .map_err(|error| error.to_string())?,
        None => {
            let name = std::path::Path::new(&path)
                .file_stem()
                .map(|stem| stem.to_string_lossy().into_owned());
            let id = session
                .project
                .add_menu(name)
                .map_err(|error| error.to_string())?;
            if let Some(menu) = session.project.menu_mut(id) {
                menu.widescreen = wide;
            }
            id
        }
    };
    let mut page_ids = Vec::new();
    let mut made = vec![menu_id];
    for (index, rects) in pages.iter().enumerate().skip(start) {
        let id = if index == start {
            menu_id
        } else {
            let page = session
                .project
                .add_menu_page(menu_id)
                .map_err(|error| error.to_string())?;
            page_ids.push(Value::from(page.0));
            made.push(page);
            page
        };
        let label_frame_scale = session.project.menu(id).map(|menu| {
            disccraft_project::new_frame_scale(&session.project.settings, menu.widescreen)
        });
        let Some(menu) = session.project.menu_mut(id) else {
            return Err(format!("menu {} does not exist", id.0));
        };
        menu.background = MenuBackground::image(asset);
        menu.psd_fit = fit;
        menu.psd_page = paged.then(|| u16::try_from(index).ok()).flatten();
        // (A page taken in for another menu: the eyes it took over were set on that menu's PSD, M6.1261, and so were
        // the locks, M6.1702, the places of its layers, M6.1331, and the layers it deleted, M6.1505, and made buttons,
        // M6.1523.)
        menu.psd_layer_eyes.clear();
        menu.psd_layer_locks.clear();
        menu.psd_layer_places.clear();
        menu.deleted_psd_layers.clear();
        menu.psd_layer_sets.clear();
        menu.psd_replacement_layers.clear();
        let page_groups = groups.page(&pages, index);
        page_groups
            .first
            .give(&mut menu.subpicture_colors, &mut menu.subpicture_opacities);
        page_groups.second.give(
            &mut menu.second_subpicture_colors,
            &mut menu.second_subpicture_opacities,
        );
        if popup {
            menu.popup = true;
        }
        menu.buttons = rects
            .iter()
            .zip(
                page_groups
                    .groups
                    .iter()
                    .copied()
                    .chain(std::iter::repeat(1)),
            )
            .map(|(found, group)| psd_button(found, group, label_frame_scale))
            .collect();
        menu.default_button = 0;
    }
    session.project.adopt_title_remote(menu_id);
    Ok(object(&[
        ("menu", Value::from(menu_id.0)),
        ("asset", Value::from(asset.0)),
        ("buttons", Value::from(first_buttons)),
        ("pages", Value::from(page_ids)),
        ("buttonsNotOnDisc", past_the_disc(&session.project, &made)),
    ]))
}

/// One button of a PSD menu, in the project's frame.
pub(super) struct PsdMenuButton {
    /// The name of its `(+)` group.
    name: String,
    /// Where it is.
    rect: Rect,
    /// Its `(%)` layer, as a part of the button.
    thumbnail: Option<disccraft_project::ThumbnailArea>,
    /// Its `(=1)` / `(=2)` / `(=3)` layers.
    subpicture: Option<disccraft_project::Subpicture>,
    /// The colours of those layers, and their opacities.
    subpicture_colors: GroupColors,
    /// Its kind by the group name's prefix (`(+#)` / `(+>)` / `(+<)`).
    kind: disccraft_project::ButtonKind,
    /// Its `(+)` group's PSD layer id (M10.49).
    layer_id: Option<u32>,
}

/// The colours of a PSD button's `(=1)` to `(=3)` layers, or of a highlight group of Encore's automatic colour set made
/// of them, with the opacity of each layer (0 to 255; M6.1464).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct GroupColors {
    colors: [Option<[u8; 3]>; 3],
    opacities: [u8; 3],
}

impl GroupColors {
    /// A button's: its subpicture's layers' colours and opacities.
    fn of_button(sub: Option<&disccraft_photo::PsdSubpicture>) -> Self {
        sub.map_or_else(Self::default, |sub| Self {
            colors: sub.colors,
            opacities: sub.opacities,
        })
    }

    /// A menu's group: its colours ([`disccraft_project::Menu::subpicture_colors`]) and their layers' opacities
    /// (`None` for 100 %).
    fn of_menu(colors: [Option<[u8; 3]>; 3], opacities: [Option<u8>; 3]) -> Self {
        Self {
            colors,
            opacities: opacities.map(|opacity| opacity.unwrap_or(u8::MAX)),
        }
    }

    /// Writes them as a menu keeps them (an opacity only for a colour of a layer below 100 %).
    fn give(&self, colors: &mut [Option<[u8; 3]>; 3], opacities: &mut [Option<u8>; 3]) {
        *colors = self.colors;
        for ((slot, opacity), color) in opacities.iter_mut().zip(self.opacities).zip(self.colors) {
            *slot = color
                .and(Some(opacity))
                .filter(|opacity| *opacity < u8::MAX);
        }
    }

    fn is_empty(&self) -> bool {
        self.colors.iter().all(Option::is_none)
    }

    /// Colour `index`'s place in the automatic colour set: its colour and the contrast its layer's opacity gives
    /// (M6.1464: Encore tells the colours of layers of 5 % and 10 % opacity, both drawn at contrast 0, apart from none).
    fn key(&self, index: usize) -> Option<([u8; 3], u8)> {
        let color = (*self.colors.get(index)?)?;
        let opacity = self.opacities.get(index).copied().unwrap_or(u8::MAX);
        Some((color, disccraft_project::layer_contrast(opacity)))
    }

    /// Whether a button of `other`'s colours goes into this group: each colour both have is the same (M6.1464: a
    /// button without a `(=2)` layer goes with one that has it).
    fn takes(&self, other: &Self) -> bool {
        (0..3).all(|index| match (self.key(index), other.key(index)) {
            (Some(own), Some(theirs)) => own == theirs,
            _ => true,
        })
    }

    /// Takes the colours of `other`, a button put into this group, that the group has none of yet.
    fn add(&mut self, other: &Self) {
        for index in 0..3 {
            if let (Some(slot @ None), Some(Some(color))) =
                (self.colors.get_mut(index), other.colors.get(index))
            {
                *slot = Some(*color);
                if let (Some(opacity), Some(theirs)) =
                    (self.opacities.get_mut(index), other.opacities.get(index))
                {
                    *opacity = *theirs;
                }
            }
        }
    }
}

/// Encore's automatic colour set of a PSD menu (M6.336): the colours of highlight groups 1 and 2, and each button's
/// group.
struct PsdGroups {
    /// Group 1's colours: those of the first button with subpicture layers and of the buttons put with it.
    first: GroupColors,
    /// Group 2's colours: the next button's whose colours differ, and those of the buttons put with it.
    second: GroupColors,
    /// Each button's highlight group (1 or 2).
    groups: Vec<u8>,
}

impl PsdGroups {
    /// Those of the buttons of page `index` of `pages`, when `self` is of all of them in order (the colours are the
    /// whole menu's).
    fn page(&self, pages: &[Vec<PsdMenuButton>], index: usize) -> Self {
        let start: usize = pages.iter().take(index).map(Vec::len).sum();
        let count = pages.get(index).map_or(0, Vec::len);
        Self {
            groups: self
                .groups
                .iter()
                .skip(start)
                .take(count)
                .copied()
                .collect(),
            first: self.first,
            second: self.second,
        }
    }
}

/// Groups a PSD menu's buttons by their subpicture layers' colours as Encore's automatic colour set does: the first
/// button's colours are group 1, the next different ones group 2; a button whose colours go with a group's is in it
/// (the first such group), any other (or one without layers) in group 1. Colours go with each other when each layer
/// both have is of the same colour and draws at the same contrast ([`disccraft_project::layer_contrast`], M6.1464:
/// Encore puts a button of `(=1)` at 40 % into another group than one of `(=1)` at 100 %, and one with a `(=2)` layer
/// with one without), and a group takes the colours of the layers of the buttons put into it that it has none of
/// yet. The buttons of a menu of pages are all its pages' in order, the first page's first: Encore has one colour set
/// for the menu (M6.1267).
fn psd_groups<'a>(buttons: impl IntoIterator<Item = &'a PsdMenuButton>) -> PsdGroups {
    psd_groups_after(Vec::new(), buttons)
}

/// [`psd_groups`] going on from the colours of groups already `found` (a PSD taken in as a page of a menu with
/// them).
fn psd_groups_after<'a>(
    mut found: Vec<GroupColors>,
    buttons: impl IntoIterator<Item = &'a PsdMenuButton>,
) -> PsdGroups {
    let groups = buttons
        .into_iter()
        .map(|button| {
            let colors = &button.subpicture_colors;
            if colors.is_empty() {
                return 1;
            }
            if let Some((index, group)) = found
                .iter_mut()
                .enumerate()
                .find(|(_, group)| group.takes(colors))
            {
                group.add(colors);
                return u8::try_from(index + 1).unwrap_or(1);
            }
            if found.len() < 2 {
                found.push(*colors);
                return u8::try_from(found.len()).unwrap_or(1);
            }
            1
        })
        .collect();
    PsdGroups {
        first: found.first().copied().unwrap_or_default(),
        second: found.get(1).copied().unwrap_or_default(),
        groups,
    }
}

/// How a PSD taken in for a menu lies in the menu's frame (M6.1285, [`disccraft_project::Menu::psd_fit`]).
#[derive(Clone, Copy)]
enum Fitting {
    /// Fitted at its own shape, as Encore fits it, into a frame that is 16:9 when `wide`: a PSD imported, or replacing
    /// a menu's design.
    New { wide: bool },
    /// An edited PSD a menu follows: where `kept` (the menu's, `None` for a menu whose PSD is stretched over the frame,
    /// made before M6.1285 or not from a PSD) puts it, while its canvas is the size `kept` was made for (its pixel
    /// aspect ratio may not have been written back); fitted anew into a frame 16:9 when `wide` at another size.
    Again { kept: Option<PsdFit>, wide: bool },
}

impl Fitting {
    /// Where a PSD at `path` of `canvas` pixels lies in the `frame`.
    fn fit(self, path: &str, canvas: (u32, u32), frame: (u16, u16)) -> Option<PsdFit> {
        let anew = |wide| {
            let pixel = disccraft_photo::stated_pixel_aspect(std::path::Path::new(path));
            Some(disccraft_project::fit_document(canvas, pixel, frame, wide))
        };
        match self {
            Self::New { wide } => anew(wide),
            Self::Again {
                kept: Some(kept),
                wide,
            } if kept.canvas != [canvas.0, canvas.1] => anew(wide),
            Self::Again { kept, .. } => kept,
        }
    }
}

/// A PSD button's subpicture as a button keeps it: its `(=n)` layers' values, and the layers in their own colours
/// (M6.335, for rich-colour Blu-ray highlights).
pub(crate) fn psd_subpicture(
    sub: &disccraft_photo::PsdSubpicture,
) -> Option<disccraft_project::Subpicture> {
    let (width, height) = (
        u16::try_from(sub.width).ok()?,
        u16::try_from(sub.height).ok()?,
    );
    let mut made = disccraft_project::Subpicture::from_values(width, height, &sub.values)?;
    made.color_layers = sub.layers.each_ref().map(|layer| {
        layer
            .as_deref()
            .and_then(|rgba| disccraft_project::ColorLayer::from_rgba(width, height, rgba))
    });
    Some(made)
}

/// The buttons of a layered PSD menu (their names, places in the project's frame and video thumbnails) by page
/// (the top level's first, then each `(#)` group's, M10.27; one page without groups), the PSD as an image asset (the
/// same path reuses it), and where the PSD lies in the frame, as `fitting` says (M6.1285). An error for a PSD with more
/// buttons than a menu takes ([`few_enough`]).
fn psd_buttons(
    session: &mut Session,
    path: &str,
    fitting: Fitting,
) -> Result<(Vec<Vec<PsdMenuButton>>, AssetId, Option<PsdFit>), String> {
    let psd = disccraft_photo::load_psd_menu(std::path::Path::new(path))
        .map_err(|error| error.to_string())?;
    few_enough(psd.buttons.len())?;
    for (_, buttons) in &psd.pages {
        few_enough(buttons.len())?;
    }
    let frame = disccraft_project::frame_size(&session.project.settings);
    let fit = fitting.fit(path, (psd.width, psd.height), frame);
    let place = disccraft_project::CanvasPlace::new((psd.width, psd.height), frame, fit.as_ref());
    let convert = |button: &disccraft_photo::PsdButton| psd_menu_button(&place, button);
    let pages: Vec<Vec<PsdMenuButton>> = std::iter::once(&psd.buttons)
        .chain(psd.pages.iter().map(|(_, buttons)| buttons))
        .map(|buttons| buttons.iter().map(convert).collect())
        .collect();

    let asset = match session
        .project
        .assets
        .values()
        .find(|asset| std::path::Path::new(&asset.path) == std::path::Path::new(path))
    {
        Some(asset) => asset.id,
        None => session
            .project
            .add_asset(std::path::Path::new(path))
            .map_err(|error| error.to_string())
            .inspect(|id| {
                // Part of its menu, not listed among the assets (Encore, M6.399).
                if let Some(added) = session.project.assets.get_mut(id) {
                    added.menu_file = true;
                }
            })?,
    };
    Ok((pages, asset, fit))
}

/// A button of a read PSD menu as the menu takes it, its canvas `place` in the frame.
pub(super) fn psd_menu_button(
    place: &disccraft_project::CanvasPlace,
    button: &disccraft_photo::PsdButton,
) -> PsdMenuButton {
    // The same place the menu's PSD writer compares the button with (M6.589: a set whose button is elsewhere moves
    // there).
    let rect = place.button_rect([button.x, button.y, button.width, button.height]);
    let thumbnail = button
        .thumbnail
        .and_then(|area| disccraft_project::ThumbnailArea::within(rect, place.to_frame(area)));
    let subpicture = button.subpicture.as_ref().and_then(psd_subpicture);
    PsdMenuButton {
        name: button.name.clone(),
        kind: match button.kind {
            disccraft_photo::PsdButtonKind::Normal => disccraft_project::ButtonKind::Normal,
            disccraft_photo::PsdButtonKind::Chapter => disccraft_project::ButtonKind::Chapter,
            disccraft_photo::PsdButtonKind::Next => disccraft_project::ButtonKind::Next,
            disccraft_photo::PsdButtonKind::Previous => disccraft_project::ButtonKind::Previous,
        },
        rect,
        thumbnail,
        subpicture,
        subpicture_colors: GroupColors::of_button(button.subpicture.as_ref()),
        layer_id: button.layer_id,
    }
}

/// Encore's 新規ページを追加: an empty page after the menu's last page, with the first page's look and settings; M6.1467:
/// with the buttons of "spec", a menu of the library (Encore's Create New Menu Page there).
fn run_add_page(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    if session.project.menu(menu_id).is_none() {
        return Err(format!("menu {} does not exist", menu_id.0));
    }
    let page = match params.get("spec") {
        None => session.project.add_menu_page(menu_id),
        Some(spec) => {
            let spec: disccraft_project::MenuSpec = serde_json::from_value(spec.clone())
                .map_err(|error| format!("parameter \"spec\" is not a menu spec: {error}"))?;
            check_spec_buttons(&spec)?;
            session.project.add_menu_page_from_spec(menu_id, &spec)
        }
    }
    .map_err(|error| error.to_string())?;
    let number = session.project.menu_page_number(page);
    Ok(object(&[
        ("menu", Value::from(page.0)),
        (
            "page",
            Value::from(u64::try_from(number).unwrap_or(u64::MAX)),
        ),
    ]))
}

/// Encore's メニューを置き換え: a layered PSD ("path"), a library menu ("preset") or a user's library menu ("spec")
/// becomes the menu's design; the menu's settings and its buttons' links (by number) stay.
fn run_replace(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let Some(wide) = session.project.menu(menu_id).map(|menu| menu.widescreen) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    // M6.1285: a PSD design fitted into the frame at its own shape; a library design has no PSD.
    let mut fit = None;
    let design = match (
        opt_str(params, "path")?,
        opt_str(params, "preset")?,
        params.get("spec"),
    ) {
        (Some(path), None, None) => {
            let (pages, asset, psd_fit) = psd_buttons(session, &path, Fitting::New { wide })?;
            fit = psd_fit;
            let rects = pages.into_iter().next().unwrap_or_default();
            let groups = psd_groups(&rects);
            let (mut colors, mut opacities) = ([[None; 3]; 2], [[None; 3]; 2]);
            for ((group, colors), opacities) in [groups.first, groups.second]
                .iter()
                .zip(&mut colors)
                .zip(&mut opacities)
            {
                group.give(colors, opacities);
            }
            let [first_colors, second_colors] = colors;
            let [first_opacities, second_opacities] = opacities;
            disccraft_project::MenuDesign {
                background: MenuBackground::image(asset),
                colors: None,
                subpicture_colors: first_colors,
                second_subpicture_colors: second_colors,
                subpicture_opacities: first_opacities,
                second_subpicture_opacities: second_opacities,
                buttons: rects
                    .into_iter()
                    .zip(groups.groups.iter().copied().chain(std::iter::repeat(1)))
                    .map(|(found, group)| disccraft_project::DesignButton {
                        rect: found.rect,
                        name: Some(found.name),
                        // The button texts are part of the picture.
                        label: Some(String::new()),
                        thumbnail: found.thumbnail,
                        subpicture: found.subpicture,
                        highlight_group: Some(group),
                    })
                    .collect(),
            }
        }
        (None, Some(preset), None) => {
            let item = disccraft_project::library_item(&preset)
                .filter(|item| item.kind == disccraft_project::LibraryKind::Menu)
                .ok_or_else(|| format!("\"{preset}\" is not a library menu"))?;
            session
                .project
                .menu_design_from_spec(&disccraft_project::MenuSpec::from(item))
        }
        (None, None, Some(spec)) => {
            let spec: disccraft_project::MenuSpec = serde_json::from_value(spec.clone())
                .map_err(|error| format!("parameter \"spec\" is not a menu spec: {error}"))?;
            check_spec_buttons(&spec)?;
            session.project.menu_design_from_spec(&spec)
        }
        _ => return Err("give exactly one of \"path\", \"preset\" or \"spec\"".to_string()),
    };
    session
        .project
        .replace_menu(menu_id, design)
        .map_err(|error| error.to_string())?;
    if let Some(menu) = session.project.menu_mut(menu_id) {
        menu.psd_fit = fit;
    }
    // The menu's own file it followed before goes (M6.399).
    session.project.drop_unused_menu_files();
    Ok(object(&[(
        "buttonsNotOnDisc",
        past_the_disc(&session.project, &[menu_id]),
    )]))
}

/// Make a movie rendered from the menu (EffectCraft) the menu's motion background: the movie becomes a video
/// asset (the same path reuses it) looped for its length, and the button texts and text objects
/// are cleared, as they are in the movie.
fn run_apply_motion(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let path = req_str(params, "path")?;
    if session.project.menu(menu_id).is_none() {
        return Err(format!("menu {} does not exist", menu_id.0));
    }
    let _ = disccraft_transcode::probe_video(std::path::Path::new(&path))
        .map_err(|error| error.to_string())?;
    let asset = match session
        .project
        .assets
        .values()
        .find(|asset| std::path::Path::new(&asset.path) == std::path::Path::new(&path))
    {
        Some(asset) => asset.id,
        None => session
            .project
            .add_asset(std::path::Path::new(&path))
            .map_err(|error| error.to_string())?,
    };
    let seconds =
        disccraft_dvd::loop_seconds(&session.project, asset).unwrap_or(UNKNOWN_LOOP_SECONDS);
    let Some(menu) = session.project.menu_mut(menu_id) else {
        return Err(format!("menu {} does not exist", menu_id.0));
    };
    // The movie shows the whole menu, its PSD's layers too.
    menu.background = MenuBackground::Video {
        asset,
        seconds,
        layers: None,
    };
    menu.psd_layer_eyes.clear();
    menu.psd_layer_locks.clear();
    menu.psd_layer_places.clear();
    menu.deleted_psd_layers.clear();
    menu.psd_layer_sets.clear();
    menu.psd_replacement_layers.clear();
    // No PSD is drawn over the movie (M6.1285).
    menu.psd_fit = None;
    menu.texts.clear();
    for button in &mut menu.buttons {
        button.label.clear();
    }
    Ok(object(&[
        ("asset", Value::from(asset.0)),
        ("seconds", Value::from(seconds)),
    ]))
}

/// Set the remote operations a menu prohibits (an empty list allows everything).
fn run_set_user_ops(session: &mut Session, params: &Value) -> CommandResult {
    let menu_id = MenuId(req_u64(params, "menu")?);
    let ops = super::user_ops_param(params)?;
    set_on_pages(session, menu_id, &ops, |menu| &mut menu.prohibited_ops)
}

fn run_list(session: &mut Session, _params: &Value) -> CommandResult {
    let mut menus = Vec::new();

    for menu in session.project.menus.values() {
        let mut buttons = Vec::new();

        for button in &menu.buttons {
            let mut map = Map::new();
            map.insert("label".to_string(), Value::String(button.label.clone()));
            map.insert("rect".to_string(), to_json_value(&button.rect)?);
            map.insert("link".to_string(), to_json_value(&button.link)?);
            buttons.push(Value::Object(map));
        }

        let mut map = Map::new();
        map.insert("id".to_string(), Value::from(menu.id.0));
        map.insert("name".to_string(), Value::String(menu.name.clone()));
        map.insert("buttons".to_string(), Value::Array(buttons));
        map.insert(
            "defaultButton".to_string(),
            Value::from(u64::from(menu.default_button)),
        );
        menus.push(Value::Object(map));
    }

    Ok(Value::Array(menus))
}

fn to_json_value<T: Serialize>(value: &T) -> Result<Value, String> {
    serde_json::to_value(value).map_err(|error| error.to_string())
}

fn opt_link(params: &Value, name: &str) -> Result<Link, String> {
    match opt_value(params, name) {
        Some(value) => serde_json::from_value::<Link>(value.clone())
            .map_err(|error| format!("parameter \"{name}\" must be a valid link: {error}")),
        None => Ok(Link::NotSet),
    }
}

fn opt_rect(params: &Value, name: &str) -> Result<Option<Rect>, String> {
    match opt_value(params, name) {
        Some(value) => serde_json::from_value::<Rect>(value.clone())
            .map(Some)
            .map_err(|error| format!("parameter \"{name}\" must be a rect: {error}")),
        None => Ok(None),
    }
}

fn req_rect(params: &Value, name: &str) -> Result<Rect, String> {
    let value = req_value(params, name)?;
    serde_json::from_value::<Rect>(value.clone())
        .map_err(|error| format!("parameter \"{name}\" must be a rect: {error}"))
}

pub(crate) fn parse_color(text: &str) -> Result<[u8; 3], String> {
    let mut chars = text.chars();
    if chars.next() != Some('#') {
        return Err(COLOR_ERROR.to_string());
    }

    let mut color = [0u8; 3];
    for channel in color.iter_mut() {
        let hi = chars
            .next()
            .and_then(hex_value)
            .ok_or_else(|| COLOR_ERROR.to_string())?;
        let lo = chars
            .next()
            .and_then(hex_value)
            .ok_or_else(|| COLOR_ERROR.to_string())?;
        *channel = hi.saturating_mul(16).saturating_add(lo);
    }

    if chars.next().is_some() {
        return Err(COLOR_ERROR.to_string());
    }

    Ok(color)
}

fn hex_value(ch: char) -> Option<u8> {
    let value = ch.to_digit(16)?;
    u8::try_from(value).ok()
}

#[cfg(test)]
mod tests {
    use crate::Session;
    use disccraft_project::{Link, MenuId};
    use serde_json::{Map, Value};
    use std::error::Error;

    /// M6.284: Edit ▸ Paste as Subpicture — a copied layer's shape becomes colour 1 of the button's subpicture, added
    /// to what it had. M6.1318: as in Encore, the shape is centred on the button wherever the layer lay (a layer away
    /// from the button too). M6.329: a shape that reaches past the button widens the subpicture and the button to it,
    /// the text staying where it was.
    #[test]
    fn a_layer_is_pasted_as_a_buttons_subpicture() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let menu = session.project.add_menu(None)?;
        let rect = disccraft_project::Rect {
            x: 100,
            y: 100,
            w: 200,
            h: 80,
        };
        let _ = session
            .project
            .add_button(menu, "Play".to_owned(), Some(rect), Link::NotSet)?;
        let shape = |x: u16, y: u16, w: u16, h: u16| {
            serde_json::json!({
                "rect": { "x": x, "y": y, "w": w, "h": h },
                "kind": { "shape": { "shape": "rectangle", "color": [0, 0, 255] } },
                "opacity": 20,
            })
        };
        // A 50 x 40 box over the button's left part: centred on the button, x 75..125 and y 20..60 in it.
        session.execute(
            "button.pasteSubpicture",
            &serde_json::json!({ "menu": menu.0, "button": 0, "graphic": shape(150, 110, 50, 40) }),
        )?;
        let values = |session: &Session| {
            session
                .project
                .menu(menu)
                .and_then(|menu| menu.buttons.first())
                .and_then(|button| button.subpicture.as_ref())
                .and_then(|subpicture| {
                    Some((subpicture.width, subpicture.height, subpicture.values()?))
                })
        };
        let (width, height, pixels) = values(&session).ok_or("no subpicture")?;
        assert_eq!((width, height), (200, 80));
        let at = |pixels: &[u8], x: usize, y: usize| pixels.get(y * 200 + x).copied();
        assert_eq!(at(&pixels, 75, 20), Some(1));
        assert_eq!(at(&pixels, 124, 59), Some(1));
        assert_eq!(at(&pixels, 125, 20), Some(0));
        assert_eq!(at(&pixels, 74, 20), Some(0));
        assert_eq!(at(&pixels, 100, 19), Some(0));
        assert_eq!(pixels.iter().filter(|value| **value == 1).count(), 50 * 40);
        let button = |session: &Session| {
            session
                .project
                .menu(menu)
                .and_then(|menu| menu.buttons.first())
                .cloned()
        };
        assert_eq!(button(&session).ok_or("button")?.rect, rect);
        // A second, 100 x 100, adds to it: centred on the button it reaches 10 above and below it, so the subpicture
        // covers both, the button widens to it and its content box (where the text is) stays.
        session.execute(
            "button.pasteSubpicture",
            &serde_json::json!({ "menu": menu.0, "button": 0, "graphic": shape(250, 150, 100, 100) }),
        )?;
        let (width, height, pixels) = values(&session).ok_or("no subpicture")?;
        assert_eq!((width, height), (200, 100));
        let wide = |pixels: &[u8], x: usize, y: usize| pixels.get(y * 200 + x).copied();
        // The first shape where it was (now 10 lower in the taller area), the second x 50..150 over the whole height.
        assert_eq!(wide(&pixels, 76, 35), Some(1));
        assert_eq!(wide(&pixels, 50, 0), Some(1));
        assert_eq!(wide(&pixels, 149, 99), Some(1));
        assert_eq!(wide(&pixels, 49, 5), Some(0));
        assert_eq!(wide(&pixels, 10, 50), Some(0));
        let widened = button(&session).ok_or("button")?;
        let tall = disccraft_project::Rect {
            x: 100,
            y: 90,
            w: 200,
            h: 100,
        };
        assert_eq!(widened.rect, tall);
        assert_eq!(widened.content_box(), rect);
        assert_eq!(widened.subpicture_rect(), Some(tall));
        // Taking the subpicture away fits the button to its content again.
        session.execute(
            "button.setSubpicture",
            &serde_json::json!({ "menu": menu.0, "button": 0, "path": null }),
        )?;
        let fitted = button(&session).ok_or("button")?;
        assert_eq!((fitted.rect, fitted.body), (rect, None));
        // A layer away from the button is pasted on it too (Encore's).
        session.execute(
            "button.pasteSubpicture",
            &serde_json::json!({ "menu": menu.0, "button": 0, "graphic": shape(0, 0, 50, 50) }),
        )?;
        let (width, height, pixels) = values(&session).ok_or("no subpicture")?;
        assert_eq!((width, height), (200, 80));
        assert_eq!(at(&pixels, 100, 40), Some(1));
        assert_eq!(at(&pixels, 74, 40), Some(0));
        assert_eq!(button(&session).ok_or("button")?.rect, rect);
        assert!(
            session
                .execute(
                    "button.pasteSubpicture",
                    &serde_json::json!({ "menu": menu.0, "button": 0, "graphic": { "rect": 1 } }),
                )
                .is_err()
        );
        Ok(())
    }

    /// M6.1339: as Encore CS6 pastes (encore-behavior 9.87): a shape centred past the frame's left edge is cut there,
    /// not moved in (300 wide on a button at x 10..110: x 0..209), and an image's pixels are marked from alpha 64 of
    /// 255 on (a layer whose alpha runs 0 to 255 left to right: from its 65th column).
    #[test]
    fn a_pasted_layer_is_cut_at_the_frame_and_marked_from_a_quarter() -> Result<(), Box<dyn Error>>
    {
        let dir = disccraft_test_support::TempDir::new("paste-subpicture")?;
        let ramp = dir.join("ramp.png");
        let mut data = Vec::with_capacity(256 * 40 * 4);
        for _ in 0..40 {
            for alpha in 0..=255_u8 {
                data.extend_from_slice(&[255, 255, 255, alpha]);
            }
        }
        let mut encoder = png::Encoder::new(std::fs::File::create(&ramp)?, 256, 40);
        encoder.set_color(png::ColorType::Rgba);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.write_header()?.write_image_data(&data)?;
        let mut session = Session::new();
        let asset = session.project.add_asset(&ramp)?;
        let menu = session.project.add_menu(None)?;
        let rect = |x: u16, y: u16, w: u16, h: u16| disccraft_project::Rect { x, y, w, h };
        for place in [rect(10, 300, 100, 70), rect(200, 100, 200, 70)] {
            let _ = session
                .project
                .add_button(menu, String::new(), Some(place), Link::NotSet)?;
        }
        session.execute(
            "button.pasteSubpicture",
            &serde_json::json!({ "menu": menu.0, "button": 0, "graphic": {
                "rect": { "x": 400, "y": 20, "w": 300, "h": 20 },
                "kind": { "shape": { "shape": "rectangle", "color": [255, 255, 0] } },
            } }),
        )?;
        session.execute(
            "button.pasteSubpicture",
            &serde_json::json!({ "menu": menu.0, "button": 1, "graphic": {
                "rect": { "x": 232, "y": 400, "w": 256, "h": 40 },
                "kind": { "image": { "asset": asset.0 } },
            } }),
        )?;
        let buttons = session.project.menu(menu).ok_or("menu")?.buttons.clone();
        let marked = |index: usize| -> Result<_, Box<dyn Error>> {
            let button = buttons.get(index).ok_or("button")?;
            let area = button.subpicture_rect().ok_or("no subpicture")?;
            let values = button
                .subpicture
                .as_ref()
                .and_then(|subpicture| subpicture.values())
                .ok_or("no values")?;
            let at = move |x: u16, y: u16| {
                values
                    .get(usize::from(y - area.y) * usize::from(area.w) + usize::from(x - area.x))
                    .copied()
            };
            Ok((button.rect, area, at))
        };
        // Centred, the shape is x -90..210 and y 325..345: cut at the left edge.
        let (button, area, at) = marked(0)?;
        assert_eq!(area, rect(0, 300, 210, 70));
        assert_eq!(button, area);
        assert_eq!((at(0, 325), at(209, 344)), (Some(1), Some(1)));
        assert_eq!((at(0, 324), at(100, 345)), (Some(0), Some(0)));
        // The image, x 172..428 and y 115..155: alpha 63 at x 235 is not marked, alpha 64 at x 236 is. M6.1386: the
        // button reaches its pixels that are not transparent, from x 173 (alpha 1), as Encore's (before, from 172).
        let (button, area, at) = marked(1)?;
        assert_eq!(area, rect(173, 100, 255, 70));
        assert_eq!(button, area);
        assert_eq!((at(235, 130), at(236, 130)), (Some(0), Some(1)));
        assert_eq!((at(427, 115), at(427, 154)), (Some(1), Some(1)));
        assert_eq!((at(300, 114), at(300, 155)), (Some(0), Some(0)));
        Ok(())
    }

    /// M6.1386, as Encore CS6 pastes a layer of a menu's PSD (docs/encore-behavior.md 9.79, 9.87): the layer (hidden
    /// too) as the menu draws it, its pixels' box centred on the button, marked from alpha 64; the button reaches its
    /// pixels that are not transparent. Where the menu scaled it (the Direct Selection tool), as it is drawn there; on
    /// a button of another menu too. A layer the PSD does not have, a menu without a PSD, and both or neither of the
    /// two parameters are refused.
    #[test]
    fn a_psd_layer_is_pasted_as_a_buttons_subpicture() -> Result<(), Box<dyn Error>> {
        use disccraft_photo::PsdLayer;
        let dir = disccraft_test_support::TempDir::new("paste-psd-layer")?;
        // A hidden ramp at x 233..488, y 400..440: alpha 1 to 255, left to right.
        let mut ramp = vec![0_u8; 720 * 480 * 4];
        for y in 400..440_usize {
            for x in 233..488_usize {
                let at = (y * 720 + x) * 4;
                if let Some(pixel) = ramp.get_mut(at..at + 4) {
                    pixel.copy_from_slice(&[255, 255, 0, u8::try_from(x - 232)?]);
                }
            }
        }
        let set = |name: &str, (x, y): (u32, u32)| {
            psd_group(
                &format!("(+) {name}"),
                vec![psd_raster(
                    "art",
                    psd_fill(x, y, x + 200, y + 60, [200, 40, 40, 255]),
                )],
            )
        };
        let path = dir.join("Paste.psd");
        write_menu_psd(
            &path,
            720,
            480,
            &[
                psd_raster("Background", psd_fill(0, 0, 720, 480, [20, 30, 90, 255])),
                PsdLayer::Raster {
                    name: "Ramp".to_owned(),
                    rgba: ramp,
                    visible: false,
                },
                set("A", (200, 100)),
                set("B", (420, 300)),
            ],
        )?;
        let mut session = Session::new();
        let imported = session.execute(
            "menu.import",
            &serde_json::json!({ "path": path.to_string_lossy() }),
        )?;
        let menu = MenuId(value_u64(&imported, "menu")?);
        let tree = disccraft_photo::psd_layer_tree(&path)?;
        let layer = psd_node(&tree, "Ramp")
            .and_then(|node| node.id)
            .ok_or("Ramp")?;
        let rect = |x: u16, y: u16, w: u16, h: u16| disccraft_project::Rect { x, y, w, h };
        let index = |session: &Session, name: &str| -> Result<usize, Box<dyn Error>> {
            let found = session.project.menu(menu).ok_or("menu")?;
            Ok(found
                .buttons
                .iter()
                .position(|button| button.name == name)
                .ok_or("button")?)
        };
        let a = index(&session, "A")?;
        assert_eq!(
            session.project.menu(menu).ok_or("menu")?.buttons[a].rect,
            rect(200, 100, 200, 60)
        );
        let paste = |session: &mut Session, menu: MenuId, button: usize, from: Value| {
            session.execute(
                "button.pasteSubpicture",
                &serde_json::json!({ "menu": menu.0, "button": button, "psdLayer": from }),
            )
        };
        paste(
            &mut session,
            menu,
            a,
            serde_json::json!({ "menu": menu.0, "layer": layer }),
        )?;
        let marked = |session: &Session, menu: MenuId, index: usize| -> Result<_, Box<dyn Error>> {
            let button = session
                .project
                .menu(menu)
                .and_then(|menu| menu.buttons.get(index))
                .cloned()
                .ok_or("button")?;
            let area = button.subpicture_rect().ok_or("no subpicture")?;
            let values = button
                .subpicture
                .as_ref()
                .and_then(|subpicture| subpicture.values())
                .ok_or("no values")?;
            let at = move |x: u16, y: u16| {
                values
                    .get(usize::from(y - area.y) * usize::from(area.w) + usize::from(x - area.x))
                    .copied()
            };
            Ok((button.rect, area, at))
        };
        // Its 255 x 40 pixels centred on A (x 200..400, y 100..160): x 172..427, y 110..150, alpha a at x 171 + a.
        let (button, area, at) = marked(&session, menu, a)?;
        assert_eq!(area, rect(172, 100, 255, 60));
        assert_eq!(button, area);
        assert_eq!((at(234, 130), at(235, 130)), (Some(0), Some(1)));
        assert_eq!((at(426, 110), at(426, 149)), (Some(1), Some(1)));
        assert_eq!((at(300, 109), at(300, 150)), (Some(0), Some(0)));

        // Scaled to 255 x 80 on the menu: pasted on B (x 420..620, y 300..360) as it is drawn, y 290..370.
        session.execute(
            "menu.scalePsdLayers",
            &serde_json::json!({"menu": menu.0, "layers": [
                {"layer": layer, "x": 233, "y": 360, "width": 255, "height": 80}
            ]}),
        )?;
        let b = index(&session, "B")?;
        paste(
            &mut session,
            menu,
            b,
            serde_json::json!({ "menu": menu.0, "layer": layer }),
        )?;
        // (Resampled: its edges within a pixel or two. Unscaled, it would be y 310..350.)
        let (_, area, at) = marked(&session, menu, b)?;
        assert!(
            area.x.abs_diff(392) <= 2
                && area.w.abs_diff(255) <= 2
                && area.y.abs_diff(290) <= 1
                && area.h.abs_diff(80) <= 2,
            "{area:?}"
        );
        assert_eq!((at(600, 300), at(600, 360)), (Some(1), Some(1)));

        // On a button of another menu.
        let other = session.project.add_menu(None)?;
        let _ = session.project.add_button(
            other,
            "Play".to_owned(),
            Some(rect(100, 100, 300, 60)),
            Link::NotSet,
        )?;
        paste(
            &mut session,
            other,
            0,
            serde_json::json!({ "menu": menu.0, "layer": layer }),
        )?;
        let (_, area, at) = marked(&session, other, 0)?;
        assert!(
            (area.x, area.w) == (100, 300) && area.y.abs_diff(90) <= 1 && area.h.abs_diff(80) <= 2,
            "{area:?}"
        );
        assert_eq!((at(300, 95), at(300, 165)), (Some(1), Some(1)));

        // Refused: a layer it does not have, a menu without a PSD, both and neither.
        let refused = [
            serde_json::json!({ "menu": menu.0, "button": a, "psdLayer": { "menu": menu.0, "layer": 9_999 } }),
            serde_json::json!({ "menu": menu.0, "button": a, "psdLayer": { "menu": other.0, "layer": layer } }),
            serde_json::json!({ "menu": menu.0, "button": a, "psdLayer": { "menu": menu.0, "layer": layer },
                "graphic": { "rect": { "x": 0, "y": 0, "w": 10, "h": 10 },
                    "kind": { "shape": { "shape": "rectangle", "color": [0, 0, 255] } } } }),
            serde_json::json!({ "menu": menu.0, "button": a }),
        ];
        for params in refused {
            assert!(
                session.execute("button.pasteSubpicture", &params).is_err(),
                "{params}"
            );
        }
        Ok(())
    }

    /// M6.360: on a button turned a quarter clockwise, a shape that reaches past it widens the subpicture in the
    /// button's upright frame: drawn turned, the subpicture covers the shape where it lies on screen (M6.1318: centred
    /// on the button there).
    #[test]
    fn a_layer_is_pasted_on_a_turned_button() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let menu = session.project.add_menu(None)?;
        let rect = disccraft_project::Rect {
            x: 200,
            y: 200,
            w: 200,
            h: 80,
        };
        let _ = session
            .project
            .add_button(menu, String::new(), Some(rect), Link::NotSet)?;
        if let Some(button) = session
            .project
            .menu_mut(menu)
            .and_then(|menu| menu.buttons.first_mut())
        {
            button.orientation.angle = 900;
        }
        // On screen the button covers x 260..340, y 140..340; the 60 x 240 shape, centred on it, x 270..330 and
        // y 120..360, reaches past its top and bottom.
        session.execute(
            "button.pasteSubpicture",
            &serde_json::json!({ "menu": menu.0, "button": 0, "graphic": {
                "rect": { "x": 0, "y": 0, "w": 60, "h": 240 },
                "kind": { "shape": { "shape": "rectangle", "color": [0, 0, 255] } },
            } }),
        )?;
        let button = session
            .project
            .menu(menu)
            .and_then(|menu| menu.buttons.first())
            .cloned()
            .ok_or("button")?;
        // Upright, the shape is x 180..420, y 210..270: the area holds it and the content box.
        let near = |a: u16, b: u16| a.abs_diff(b) <= 1;
        let area = button.subpicture_rect().ok_or("no subpicture")?;
        assert!(
            near(area.x, 180) && area.y == 200 && near(area.w, 240) && area.h == 80,
            "{area:?}"
        );
        assert_eq!(button.content_box(), rect);
        let subpicture = button.subpicture.as_ref().ok_or("no subpicture")?;
        let pixels = subpicture.values().ok_or("no values")?;
        let at = |x: u16, y: u16| {
            pixels
                .get(usize::from(y - area.y) * usize::from(area.w) + usize::from(x - area.x))
                .copied()
        };
        assert_eq!(at(190, 240), Some(1));
        assert_eq!(at(410, 265), Some(1));
        assert_eq!(at(300, 240), Some(1));
        assert_eq!(at(190, 205), Some(0));
        assert_eq!(at(250, 275), Some(0));
        let count = pixels.iter().filter(|value| **value == 1).count();
        assert!((14_000..=14_800).contains(&count), "{count}");
        // The button's rectangle takes in the turned area: x 260..340, y 120..360 on screen.
        assert!(
            near(button.rect.x, 260)
                && near(button.rect.y, 120)
                && near(button.rect.w, 80)
                && near(button.rect.h, 240),
            "{:?}",
            button.rect
        );
        // The highlight shows the shape where it lies on screen.
        let highlight = disccraft_menu::render_menu(
            &session.project,
            session.project.menu(menu).ok_or("menu")?,
        )?
        .highlight;
        let shown = |x: u16, y: u16| {
            let (dx, dy) = (x - highlight.x, y - highlight.y);
            highlight
                .pixels
                .get(usize::from(dy) * usize::from(highlight.width) + usize::from(dx))
                .copied()
        };
        assert_ne!(shown(300, 125), Some(0));
        assert_ne!(shown(275, 355), Some(0));
        assert_eq!(shown(265, 240), Some(0));
        Ok(())
    }

    /// M10.29: Set as Blu-ray Pop-up Menu on any page of a menu sets it for all its pages (Encore's pages are one
    /// menu), so they pop up together.
    #[test]
    fn the_popup_setting_goes_to_every_page() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let menu = session.project.add_menu(Some("Scenes".to_owned()))?;
        let page = session.project.add_menu_page(menu)?;
        session.execute(
            "menu.setPopup",
            &serde_json::json!({ "menu": page.0, "on": true }),
        )?;
        let popup = |id| session.project.menu(id).is_some_and(|menu| menu.popup);
        assert!(popup(menu) && popup(page));
        session.execute(
            "menu.setPopup",
            &serde_json::json!({ "menu": menu.0, "on": false }),
        )?;
        let popup = |id| session.project.menu(id).is_some_and(|menu| menu.popup);
        assert!(!popup(menu) && !popup(page));
        Ok(())
    }

    /// M6.579: Encore's timeline "Set Pop-up Menu" takes only a pop-up menu (its first page, whichever page is
    /// named), opens it over the title (also with the remote menu left at Return to Last Menu), and goes when the
    /// menu stops being a pop-up; the pop-up's background frame is every page's.
    #[test]
    fn a_timelines_popup_menu_is_a_popup() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let asset = session
            .project
            .add_asset(std::path::Path::new("movie.m2v"))?;
        let timeline = session.project.add_timeline(asset, None)?;
        let menu = session.project.add_menu(Some("Pop".to_owned()))?;
        let page = session.project.add_menu_page(menu)?;
        let set = |session: &mut Session, menu: Value| {
            session.execute(
                "timeline.setPopupMenu",
                &serde_json::json!({ "timeline": timeline.0, "menu": menu }),
            )
        };
        assert!(
            set(&mut session, Value::from(menu.0)).is_err(),
            "not a pop-up yet"
        );
        session.execute(
            "menu.setPopup",
            &serde_json::json!({ "menu": menu.0, "on": true }),
        )?;
        set(&mut session, Value::from(page.0))?;
        let found = session.project.timeline(timeline).ok_or("timeline")?;
        assert_eq!(
            found.popup_menu,
            Link::Menu {
                id: menu,
                button: None
            }
        );
        assert_eq!(found.menu_remote, Link::LastMenu);
        assert_eq!(
            session.project.timeline_popup(found),
            None,
            "no buttons yet"
        );
        session
            .project
            .add_button(menu, "Play".to_owned(), None, Link::Stop)?;
        let found = session.project.timeline(timeline).ok_or("timeline")?;
        assert_eq!(session.project.timeline_popup(found), Some(menu));

        session.execute(
            "menu.setPopupBackground",
            &serde_json::json!({ "menu": page.0, "timeline": timeline.0 }),
        )?;
        let background = |id| {
            session
                .project
                .menu(id)
                .and_then(|menu| menu.popup_background)
                .map(|background| background.timeline)
        };
        assert_eq!(background(menu), Some(timeline));
        assert_eq!(background(page), Some(timeline));

        session.execute(
            "menu.setPopup",
            &serde_json::json!({ "menu": page.0, "on": false }),
        )?;
        let found = session.project.timeline(timeline).ok_or("timeline")?;
        assert_eq!(found.popup_menu, Link::NotSet);
        session.undo()?;
        set(&mut session, Value::Null)?;
        let found = session.project.timeline(timeline).ok_or("timeline")?;
        assert_eq!(found.popup_menu, Link::NotSet);
        Ok(())
    }

    #[test]
    fn a_popup_background_is_set_and_goes_with_its_timeline() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let asset = session
            .project
            .add_asset(std::path::Path::new("movie.m2v"))?;
        let timeline = session.project.add_timeline(asset, None)?.0;
        let menu = session
            .execute("menu.create", &serde_json::json!({"name": "Pop"}))?
            .get("menu")
            .and_then(Value::as_u64)
            .ok_or("menu")?;
        session.execute(
            "menu.setPopupBackground",
            &serde_json::json!({"menu": menu, "timeline": timeline, "timecode": "00;00;02;00"}),
        )?;
        let background = session
            .project
            .menu(MenuId(menu))
            .and_then(|menu| menu.popup_background)
            .ok_or("background")?;
        assert_eq!(background.timeline.0, timeline);
        assert!((background.time.seconds() - 2.0).abs() < 0.1);
        assert!(
            session
                .execute(
                    "menu.setPopupBackground",
                    &serde_json::json!({"menu": menu, "timeline": 999}),
                )
                .is_err()
        );
        session.execute(
            "project.remove",
            &serde_json::json!({"kind": "timeline", "id": timeline}),
        )?;
        assert!(
            session
                .project
                .menu(MenuId(menu))
                .is_some_and(|menu| menu.popup_background.is_none())
        );
        Ok(())
    }

    /// A 640 x 480 PSD (no pixel aspect ratio said: square pixels) of white with a red `(+)` set at (40, 40), 60 x 40,
    /// whose `(=1)` layer covers it, at `path`.
    fn square_pixel_psd(path: &std::path::Path) -> Result<(), Box<dyn Error>> {
        square_pixel_psd_of(path, (640, 480))
    }

    /// M6.1296: a test PSD as DiscCraft writes one for a menu: `layers` on a `w` x `h` canvas, stating the NTSC 4:3
    /// frame's own pixels when it is the frame's size, so that it lies over the whole frame (one that states none is
    /// of square pixels, as in Encore).
    fn write_menu_psd(
        path: &std::path::Path,
        w: u32,
        h: u32,
        layers: &[disccraft_photo::PsdLayer],
    ) -> Result<(), disccraft_photo::PhotoError> {
        disccraft_photo::write_layered_psd(path, w, h, layers)?;
        if (w, h) == (720, 480) {
            disccraft_photo::state_pixel_aspect(path, (10, 11))?;
        }
        Ok(())
    }

    /// [`square_pixel_psd`] of `w` x `h` pixels.
    fn square_pixel_psd_of(
        path: &std::path::Path,
        (w, h): (u32, u32),
    ) -> Result<(), Box<dyn Error>> {
        use disccraft_photo::PsdLayer;
        let red_box = || {
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            for (index, pixel) in rgba.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let (x, y) = (index as u32 % w, index as u32 / w);
                if (40..100).contains(&x) && (40..80).contains(&y) {
                    pixel.copy_from_slice(&[230, 20, 20, 255]);
                }
            }
            rgba
        };
        disccraft_photo::write_layered_psd(
            path,
            w,
            h,
            &[
                // (M6.1324: a Background, as Photoshop keeps one: a picture set takes its place.)
                PsdLayer::Background {
                    rgba: [255, 255, 255, 255].repeat((w * h) as usize),
                },
                PsdLayer::Group {
                    name: "(+) Play".to_owned(),
                    id: None,
                    children: vec![
                        PsdLayer::Raster {
                            name: "(=1) hl".to_owned(),
                            rgba: red_box(),
                            visible: false,
                        },
                        PsdLayer::Raster {
                            name: "art".to_owned(),
                            rgba: red_box(),
                            visible: true,
                        },
                    ],
                },
            ],
        )?;
        Ok(())
    }

    /// M6.1289: a PSD taken in as a DVD menu makes the menu 4:3 or 16:9 as Encore decides it for the PSD, not by the
    /// disc's aspect ratio; changing the menu's aspect ratio fits an 864 x 480 PSD anew, its button with it, and keeps a
    /// 640 x 480 one where it lies, as Encore does (docs/encore-behavior.md 9.62). A menu stretched over the frame
    /// (made before M6.1285) stays stretched.
    #[test]
    fn a_psd_menu_takes_its_aspect_ratio_and_keeps_its_fit_as_encore_does()
    -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("engine-psd-aspect")?;
        let rect = |x, y, w, h| disccraft_project::Rect { x, y, w, h };
        let mut session = Session::new();
        session.project.settings.widescreen = true;
        let mut import = |name: &str, size: (u32, u32)| -> Result<MenuId, Box<dyn Error>> {
            let path = dir.path().join(name);
            square_pixel_psd_of(&path, size)?;
            let path = path.to_string_lossy().into_owned();
            let imported = session.execute("menu.import", &serde_json::json!({ "path": path }))?;
            Ok(MenuId(value_u64(&imported, "menu")?))
        };
        let narrow = import("narrow.psd", (640, 480))?;
        let wide = import("wide.psd", (864, 480))?;
        let fit_of = |session: &Session, id: MenuId| {
            session
                .project
                .menu(id)
                .map(|menu| (menu.widescreen, menu.psd_fit.map(|fit| fit.rect)))
        };
        // M6.1479: over the pixels Encore draws their pictures in (704 from x 8 and 713 from x 3 before).
        assert_eq!(
            fit_of(&session, narrow),
            Some((false, Some(rect(9, 0, 703, 480))))
        );
        assert_eq!(
            fit_of(&session, wide),
            Some((true, Some(rect(4, 0, 713, 480))))
        );
        let button_of = |session: &Session, id: MenuId| {
            session
                .project
                .menu(id)
                .and_then(|menu| menu.buttons.first().map(|button| button.rect))
        };
        // 864 x 480's (40, 40) 60 x 40 on 16:9: across by the PSD's exact place (M6.1479; its exact width M6.1366,
        // 712.8 from x 3.6), from 3.6 + 40 x 712.8 / 864 (36.6, the nearest 37) to 3.6 + 100 x 712.8 / 864 (86.1). On
        // 4:3 it moves with the PSD from 713 wide at x 4 to 719 at x 1 (37 x 719 / 713 - 3.03, 34) and to y 59 + 40 x
        // 363 / 480 (89.25).
        assert_eq!(button_of(&session, wide), Some(rect(37, 40, 49, 40)));
        session.execute(
            "menu.setAspect",
            &serde_json::json!({ "menu": wide.0, "aspect": "4:3" }),
        )?;
        assert_eq!(
            fit_of(&session, wide),
            Some((false, Some(rect(1, 59, 719, 363))))
        );
        assert_eq!(button_of(&session, wide), Some(rect(34, 89, 49, 30)));
        session.execute(
            "menu.setAspect",
            &serde_json::json!({ "menu": narrow.0, "aspect": "16:9" }),
        )?;
        assert_eq!(
            fit_of(&session, narrow),
            Some((true, Some(rect(9, 0, 703, 480))))
        );
        assert_eq!(button_of(&session, narrow), Some(rect(52, 40, 66, 40)));
        // Made before M6.1285: stretched, and stays so.
        if let Some(menu) = session.project.menu_mut(wide) {
            menu.psd_fit = None;
        }
        let before = button_of(&session, wide);
        session.execute(
            "menu.setAspect",
            &serde_json::json!({ "menu": wide.0, "aspect": "16:9" }),
        )?;
        assert_eq!(fit_of(&session, wide), Some((true, None)));
        assert_eq!(button_of(&session, wide), before);
        Ok(())
    }

    /// M6.1285: a PSD of square pixels taken in as a DVD menu lies where Encore fits it (docs/encore-behavior.md 9.62):
    /// 640 x 480 703 wide from x 9 (M6.1479, 9.122), black at the sides, its button (40, 40) 60 x 40 at x 52, 66 wide,
    /// the button's picture and highlight there. Written for editing and taken in again, it stays where it is
    /// (a button moved since goes back to its place in the PSD and comes back there); a menu made before (stretched
    /// over the frame) stays stretched; a Blu-ray menu of HD takes it at its own shape too (M6.1289).
    #[test]
    fn a_psd_of_square_pixels_is_fitted_into_the_frame() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("engine-psd-fit")?;
        let path = dir.path().join("square.psd");
        square_pixel_psd(&path)?;
        let path_text = path.to_string_lossy().into_owned();
        let mut session = Session::new();
        let imported = session.execute("menu.import", &serde_json::json!({ "path": path_text }))?;
        let id = MenuId(value_u64(&imported, "menu")?);
        let rect = |x, y, w, h| disccraft_project::Rect { x, y, w, h };
        let menu = session.project.menu(id).ok_or("menu")?;
        assert_eq!(
            menu.psd_fit,
            Some(disccraft_project::PsdFit {
                canvas: [640, 480],
                rect: rect(9, 0, 703, 480),
                nearest: true,
                exact_width: None,
                exact_place: Some([72_760, 0, 6_400_000, 4_363_680, 9091]),
            })
        );
        let button = menu.buttons.first().ok_or("button")?;
        assert_eq!(button.rect, rect(52, 40, 66, 40));
        let drawn = disccraft_menu::render_menu(&session.project, menu)?;
        let at = |x: usize, y: usize| {
            let i = (y * 720 + x) * 3;
            drawn.rgb.get(i..i + 3).map(<[u8]>::to_vec)
        };
        let (black, white, red) = (vec![0, 0, 0], vec![255, 255, 255], vec![230, 20, 20]);
        assert_eq!(
            (at(3, 200), at(716, 200)),
            (Some(black.clone()), Some(black))
        );
        assert_eq!(
            (at(10, 200), at(709, 200)),
            (Some(white.clone()), Some(white))
        );
        assert_eq!((at(54, 42), at(115, 77)), (Some(red.clone()), Some(red)));
        let highlight = &drawn.highlight;
        let lit = |x: u16, y: u16| {
            let inside = x >= highlight.x && y >= highlight.y;
            let at = usize::from(y.saturating_sub(highlight.y)) * usize::from(highlight.width)
                + usize::from(x.saturating_sub(highlight.x));
            inside
                && x < highlight.x + highlight.width
                && highlight.pixels.get(at).is_some_and(|v| *v != 0)
        };
        assert!(lit(53, 41) && lit(116, 78), "the highlight over the button");
        assert!(!lit(50, 60) && !lit(119, 60));

        // Moved 22 pixels right, written for editing: its set goes to the canvas's x 60; taken in again, it is there.
        let written = dir.path().join("edited.psd");
        let menu = session.project.menu_mut(id).ok_or("menu")?;
        if let Some(button) = menu.buttons.first_mut() {
            button.set_rect(rect(74, 40, 66, 40));
        }
        let menu = menu.clone();
        disccraft_menu::export_menu_psd(&session.project, &menu, None, &written)?;
        let read = disccraft_photo::load_psd_menu(&written)?;
        let set = read.buttons.first().ok_or("set")?;
        assert_eq!((set.x, set.y, set.width, set.height), (60, 40, 60, 40));
        let written_text = written.to_string_lossy().into_owned();
        session.execute(
            "menu.applyPsd",
            &serde_json::json!({ "menu": id.0, "path": written_text }),
        )?;
        let menu = session.project.menu(id).ok_or("menu")?;
        assert_eq!(
            menu.buttons.first().map(|b| b.rect),
            Some(rect(74, 40, 66, 40))
        );
        assert_eq!(menu.psd_fit.map(|fit| fit.rect), Some(rect(9, 0, 703, 480)));

        // A menu made before M6.1285 (no fit): its PSD taken in again stays stretched over the frame.
        session.project.menu_mut(id).ok_or("menu")?.psd_fit = None;
        session.execute(
            "menu.applyPsd",
            &serde_json::json!({ "menu": id.0, "path": path_text }),
        )?;
        let menu = session.project.menu(id).ok_or("menu")?;
        assert_eq!(menu.psd_fit, None);
        assert_eq!(
            menu.buttons.first().map(|b| b.rect),
            Some(rect(45, 40, 67, 40))
        );

        // M6.1289: a Blu-ray menu of HD (square pixels): the 4:3 PSD 1440 x 1080 from x 240, as Encore put it.
        let mut session = Session::new();
        session.project.settings.kind = disccraft_project::DiscKind::BluRay;
        session.project.settings.bd_video = disccraft_project::BdVideo::Hd1080p23;
        let imported = session.execute("menu.import", &serde_json::json!({ "path": path_text }))?;
        let menu = session
            .project
            .menu(MenuId(value_u64(&imported, "menu")?))
            .ok_or("menu")?;
        assert_eq!(
            menu.psd_fit.map(|fit| fit.rect),
            Some(rect(240, 0, 1440, 1080))
        );
        assert_eq!(
            menu.buttons.first().map(|b| b.rect),
            Some(rect(330, 90, 135, 90))
        );
        Ok(())
    }

    fn obj(entries: &[(&str, Value)]) -> Value {
        let mut map = Map::new();
        for (key, value) in entries {
            map.insert((*key).to_string(), (*value).clone());
        }
        Value::Object(map)
    }

    fn value_u64(value: &Value, key: &str) -> Result<u64, Box<dyn Error>> {
        value
            .get(key)
            .and_then(Value::as_u64)
            .ok_or_else(|| format!("missing {key}").into())
    }

    #[test]
    fn a_rendered_movie_becomes_the_motion_background() -> Result<(), Box<dyn Error>> {
        let movie = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("..")
            .join("target")
            .join("fixtures")
            .join("h264_aac.mp4");
        if !movie.is_file() {
            disccraft_test_support::skipped(
                "no target/fixtures/h264_aac.mp4 (made by the transcode tests with ffmpeg)",
            );
            return Ok(());
        }
        let mut session = Session::new();
        let menu_id = value_u64(&session.execute("menu.create", &obj(&[]))?, "menu")?;
        session.execute(
            "menu.addButton",
            &obj(&[
                ("menu", Value::from(menu_id)),
                ("label", Value::String("Play".to_string())),
            ]),
        )?;
        let path = movie.to_string_lossy().into_owned();
        let applied = session.execute(
            "menu.applyMotion",
            &obj(&[
                ("menu", Value::from(menu_id)),
                ("path", Value::String(path)),
            ]),
        )?;
        let menu = session
            .project
            .menu(MenuId(menu_id))
            .ok_or("missing menu")?;
        assert!(matches!(
            menu.background,
            disccraft_project::MenuBackground::Video { seconds: 6, .. }
        ));
        assert_eq!(value_u64(&applied, "seconds")?, 6);
        assert!(menu.buttons.iter().all(|button| button.label.is_empty()));
        assert!(
            session
                .execute(
                    "menu.applyMotion",
                    &obj(&[
                        ("menu", Value::from(menu_id)),
                        ("path", Value::String("missing.mp4".to_owned())),
                    ]),
                )
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn a_menu_has_its_own_aspect() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let first = value_u64(&session.execute("menu.create", &obj(&[]))?, "menu")?;
        session.execute(
            "menu.setAspect",
            &obj(&[
                ("menu", Value::from(first)),
                ("aspect", Value::from("16:9")),
            ]),
        )?;
        assert!(session.project.menus_wide());
        assert!(
            session
                .execute(
                    "menu.setAspect",
                    &obj(&[
                        ("menu", Value::from(first)),
                        ("aspect", Value::from("wide"))
                    ]),
                )
                .is_err()
        );
        // A second 4:3 menu: a DVD puts it into a title set's menus (M6.1301), an SD Blu-ray shows it at 16:9 (a
        // warning, not an error).
        let second = value_u64(&session.execute("menu.create", &obj(&[]))?, "menu")?;
        assert!(
            !session
                .project
                .menu(MenuId(second))
                .ok_or("menu")?
                .widescreen
        );
        let mixes = |project: &disccraft_project::Project| {
            project
                .check()
                .iter()
                .any(|problem| problem.code == "menuAspectMix")
        };
        assert!(!mixes(&session.project));
        let mut sd_bluray = session.project.clone();
        sd_bluray.settings.kind = disccraft_project::DiscKind::BluRay;
        assert!(mixes(&sd_bluray));
        session.undo()?;
        session.undo()?;
        assert!(!session.project.menus_wide());
        Ok(())
    }

    #[test]
    fn menu_overrides_are_set_and_undone() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let menu_id = value_u64(&session.execute("menu.create", &obj(&[]))?, "menu")?;
        let set = |target: Value| obj(&[("menu", Value::from(menu_id)), ("target", target)]);
        session.execute("menu.setOverride", &set(Value::String("stop".to_owned())))?;
        let current = |session: &Session| {
            session
                .project
                .menu(MenuId(menu_id))
                .and_then(|menu| menu.override_link.clone())
        };
        assert_eq!(current(&session), Some(Link::Stop));
        assert!(
            session
                .execute("menu.setOverride", &set(obj(&[("menu", Value::from(999))])))
                .is_err()
        );
        session.execute("menu.setOverride", &set(Value::Null))?;
        assert_eq!(current(&session), None);
        session.undo()?;
        assert_eq!(current(&session), Some(Link::Stop));
        Ok(())
    }

    #[test]
    fn button_offsets_are_bounded() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let menu_id = value_u64(&session.execute("menu.create", &obj(&[]))?, "menu")?;
        session.execute(
            "menu.addButton",
            &obj(&[
                ("menu", Value::from(menu_id)),
                ("label", Value::String("A".to_string())),
            ]),
        )?;
        session.execute(
            "menu.setButtonOffset",
            &obj(&[("menu", Value::from(menu_id)), ("offset", Value::from(6))]),
        )?;
        assert_eq!(
            session
                .project
                .menu(MenuId(menu_id))
                .map(|menu| menu.button_offset),
            Some(6)
        );
        for offset in [36_u64, 35] {
            // 35 + one button = 36 fits; 36 does not.
            let result = session.execute(
                "menu.setButtonOffset",
                &obj(&[
                    ("menu", Value::from(menu_id)),
                    ("offset", Value::from(offset)),
                ]),
            );
            assert_eq!(result.is_ok(), offset == 35, "{offset}");
        }
        session.undo()?;
        assert_eq!(
            session
                .project
                .menu(MenuId(menu_id))
                .map(|menu| menu.button_offset),
            Some(6)
        );
        Ok(())
    }

    /// M6.1391 (docs/encore-behavior.md 9.104): a DVD project's menu takes more buttons than the 36 of a DVD's page, added,
    /// pasted and from its library item, up to 254; the project check says so and the number keys' offset is held to the
    /// buttons that the disc has. (The 37th was refused.)
    #[test]
    fn a_menu_takes_more_buttons_than_a_dvd_has() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let menu = value_u64(&session.execute("menu.create", &obj(&[]))?, "menu")?;
        let on = |rest: &[(&str, Value)]| {
            let mut all = vec![("menu", Value::from(menu))];
            all.extend(rest.iter().cloned());
            obj(&all)
        };
        let add = on(&[("label", Value::from("More"))]);
        for _ in 0..37 {
            session.execute("menu.addButton", &add)?;
        }
        let buttons = |session: &Session| -> Result<Vec<disccraft_project::Button>, String> {
            let found = session.project.menu(MenuId(menu));
            Ok(found.ok_or("menu")?.buttons.clone())
        };
        let few: Vec<_> = buttons(&session)?.into_iter().take(3).collect();
        let copies = on(&[("buttons", serde_json::to_value(&few)?)]);
        session.execute("menu.pasteButtons", &copies)?;
        assert_eq!(buttons(&session)?.len(), 40);
        let said = |session: &Session| {
            let problems = session.project.check().into_iter();
            problems
                .filter(|found| found.code == "tooManyButtons")
                .count()
        };
        assert_eq!(said(&session), 1);
        let offset = |value: u64| on(&[("offset", Value::from(value))]);
        session.execute("menu.setButtonOffset", &offset(0))?;
        assert!(session.execute("menu.setButtonOffset", &offset(1)).is_err());

        // A Blu-ray's page has them all.
        session.project.settings.kind = disccraft_project::DiscKind::BluRay;
        assert_eq!(said(&session), 0);
        session.execute("menu.setButtonOffset", &offset(1))?;

        let spec = session.project.menu_spec(MenuId(menu)).ok_or("spec")?;
        let spec = serde_json::to_value(&spec)?;
        let made = session.execute("library.newMenu", &obj(&[("spec", spec)]))?;
        let made = MenuId(value_u64(&made, "menu")?);
        let found = session.project.menu(made).ok_or("library menu")?;
        assert_eq!(found.buttons.len(), 40);

        for _ in 40..disccraft_project::MOST_MENU_BUTTONS {
            session.execute("menu.addButton", &add)?;
        }
        assert!(session.execute("menu.addButton", &add).is_err());
        assert!(session.execute("menu.pasteButtons", &copies).is_err());
        Ok(())
    }

    #[test]
    fn routes_are_automatic_until_set_by_hand() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let menu_id = value_u64(&session.execute("menu.create", &obj(&[]))?, "menu")?;
        for label in ["A", "B", "C"] {
            session.execute(
                "menu.addButton",
                &obj(&[
                    ("menu", Value::from(menu_id)),
                    ("label", Value::String(label.to_string())),
                ]),
            )?;
        }
        let routes = |session: &Session| {
            session
                .project
                .menu(MenuId(menu_id))
                .map(|menu| disccraft_menu::button_routes(menu, &session.project.settings.routing))
                .unwrap_or_default()
        };
        // Three buttons in a column: 1 → down 2, 2 → down 3.
        assert_eq!(routes(&session).first().map(|r| r.1), Some(2));
        session.execute(
            "button.setRoutes",
            &obj(&[
                ("menu", Value::from(menu_id)),
                ("button", Value::from(0)),
                ("down", Value::from(3)),
            ]),
        )?;
        // Still automatic while the menu routes by itself.
        assert_eq!(routes(&session).first().map(|r| r.1), Some(2));
        session.execute(
            "menu.setAutoRoute",
            &obj(&[("menu", Value::from(menu_id)), ("on", Value::Bool(false))]),
        )?;
        assert_eq!(routes(&session).first().map(|r| r.1), Some(3));
        // The other directions kept the automatic values; buttons without routes keep theirs.
        assert_eq!(routes(&session).get(1).map(|r| r.1), Some(3));
        assert!(
            session
                .execute(
                    "button.setRoutes",
                    &obj(&[
                        ("menu", Value::from(menu_id)),
                        ("button", Value::from(0)),
                        ("up", Value::from(9)),
                    ]),
                )
                .is_err()
        );
        session.undo()?;
        assert_eq!(routes(&session).first().map(|r| r.1), Some(2));
        Ok(())
    }

    #[test]
    fn button_names_follow_the_text_or_the_link() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let menu_id = value_u64(
            &session.execute("menu.create", &obj(&[("name", Value::from("Main"))]))?,
            "menu",
        )?;
        let extras = value_u64(
            &session.execute("menu.create", &obj(&[("name", Value::from("Extras"))]))?,
            "menu",
        )?;
        session.execute(
            "menu.addButton",
            &obj(&[
                ("menu", Value::from(menu_id)),
                ("label", Value::String("Play".to_string())),
            ]),
        )?;
        let button = |session: &Session| {
            session
                .project
                .menu(MenuId(menu_id))
                .and_then(|menu| menu.buttons.first().cloned())
        };
        // A new button is named after its text; the text keeps the name in step.
        assert_eq!(button(&session).map(|b| b.name), Some("Play".to_string()));
        session.execute(
            "button.setLabel",
            &obj(&[
                ("menu", Value::from(menu_id)),
                ("button", Value::from(0)),
                ("label", Value::from("Start")),
            ]),
        )?;
        assert_eq!(button(&session).map(|b| b.name), Some("Start".to_string()));
        // Without the sync the name stays.
        session.execute(
            "button.setNameOptions",
            &obj(&[
                ("menu", Value::from(menu_id)),
                ("button", Value::from(0)),
                ("syncName", Value::Bool(false)),
            ]),
        )?;
        session.execute(
            "button.setLabel",
            &obj(&[
                ("menu", Value::from(menu_id)),
                ("button", Value::from(0)),
                ("label", Value::from("Go")),
            ]),
        )?;
        assert_eq!(
            button(&session).map(|b| (b.name, b.label)),
            Some(("Start".to_string(), "Go".to_string()))
        );
        // The name from the link: the target's name.
        session.execute(
            "button.setNameOptions",
            &obj(&[
                ("menu", Value::from(menu_id)),
                ("button", Value::from(0)),
                ("nameFromLink", Value::Bool(true)),
            ]),
        )?;
        session.execute(
            "button.setLink",
            &obj(&[
                ("menu", Value::from(menu_id)),
                ("button", Value::from(0)),
                ("target", obj(&[("menu", Value::from(extras))])),
            ]),
        )?;
        assert_eq!(button(&session).map(|b| b.name), Some("Extras".to_string()));
        session.execute(
            "button.setName",
            &obj(&[
                ("menu", Value::from(menu_id)),
                ("button", Value::from(0)),
                ("name", Value::from("Bonus")),
            ]),
        )?;
        assert_eq!(button(&session).map(|b| b.name), Some("Bonus".to_string()));
        session.undo()?;
        assert_eq!(button(&session).map(|b| b.name), Some("Extras".to_string()));
        Ok(())
    }

    /// M6.1467: a pop-up menu does not become the title button, as in Encore (it did); a page made with a menu of the
    /// library has its buttons over the menu's own background.
    #[test]
    fn a_popup_is_no_title_menu_and_a_page_takes_a_librarys_buttons() -> Result<(), Box<dyn Error>>
    {
        let mut session = Session::default();
        let popup = serde_json::json!({ "popup": true });
        let popup = value_u64(&session.execute("menu.create", &popup)?, "menu")?;
        assert!(
            session
                .project
                .menu(MenuId(popup))
                .is_some_and(|menu| menu.popup)
        );
        assert_eq!(session.project.settings.title_remote, Link::NotSet);
        let spec = disccraft_project::library_item("menu.plain-light")
            .map(disccraft_project::MenuSpec::from)
            .ok_or("no preset")?;
        let from_library = serde_json::json!({ "spec": spec, "popup": true });
        let made = session.execute("library.newMenu", &from_library)?;
        let made = value_u64(&made, "menu")?;
        assert!(
            session
                .project
                .menu(MenuId(made))
                .is_some_and(|menu| menu.popup)
        );
        let root = value_u64(
            &session.execute("menu.create", &serde_json::json!({}))?,
            "menu",
        )?;
        let title = Link::Menu {
            id: MenuId(root),
            button: None,
        };
        assert_eq!(session.project.settings.title_remote, title);

        let colour = serde_json::json!({ "menu": root, "color": "#0a141e" });
        session.execute("menu.setBackground", &colour)?;
        let page = serde_json::json!({ "menu": root, "spec": spec });
        let page = value_u64(&session.execute("menu.addPage", &page)?, "menu")?;
        let first = session.project.menu(MenuId(root)).ok_or("no menu")?;
        let page = session.project.menu(MenuId(page)).ok_or("no page")?;
        assert_eq!(page.page_of, Some(MenuId(root)));
        assert_eq!(page.background, first.background);
        assert_eq!(page.text_color, spec.text);
        let labels = page.buttons.iter().map(|button| button.label.clone());
        let wanted = spec.buttons.iter().map(|button| button.label.clone());
        assert_eq!(labels.collect::<Vec<_>>(), wanted.collect::<Vec<_>>());
        let wrong = serde_json::json!({ "menu": root, "spec": 3 });
        assert!(session.execute("menu.addPage", &wrong).is_err());
        Ok(())
    }

    /// M6.1267: a menu's colour set, highlight colour and Automatically Route Buttons set on any page are the whole
    /// menu's, as Encore has one of each for a menu (docs/encore-behavior.md 9.51); one undo takes the change back on
    /// every page. The end action stays the page's.
    #[test]
    fn a_pages_colour_set_and_routing_are_the_whole_menus() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let first = value_u64(&session.execute("menu.create", &obj(&[]))?, "menu")?;
        let second = value_u64(
            &session.execute("menu.addPage", &obj(&[("menu", Value::from(first))]))?,
            "menu",
        )?;
        let other = value_u64(&session.execute("menu.create", &obj(&[]))?, "menu")?;
        let pages = [first, second];
        let menu_of =
            |session: &Session, id: u64| -> Result<disccraft_project::Menu, Box<dyn Error>> {
                Ok(session
                    .project
                    .menu(MenuId(id))
                    .cloned()
                    .ok_or("missing menu")?)
            };
        let page = |id: u64| Value::from(id);
        session.execute(
            "menu.setColorSet",
            &obj(&[
                ("menu", page(second)),
                ("group", Value::from(2)),
                ("selected", Value::from("#FF0000")),
            ]),
        )?;
        session.execute(
            "menu.setAutoRoute",
            &obj(&[("menu", page(second)), ("on", Value::Bool(false))]),
        )?;
        session.execute(
            "menu.setColors",
            &obj(&[("menu", page(first)), ("highlight", Value::from("#0000FF"))]),
        )?;
        session.execute(
            "menu.setEndAction",
            &obj(&[("menu", page(second)), ("target", Value::from("stop"))]),
        )?;
        for id in pages {
            let menu = menu_of(&session, id)?;
            assert_eq!(menu.highlight_group(2).selected, [255, 0, 0]);
            assert_eq!(menu.highlight_group(1).selected, [0, 0, 255]);
            assert_eq!(menu.highlight_color, [0, 0, 255]);
            assert!(!menu.auto_route);
        }
        assert_eq!(menu_of(&session, first)?.end_action, Link::NotSet);
        assert_eq!(menu_of(&session, second)?.end_action, Link::Stop);
        let alone = menu_of(&session, other)?;
        assert!(alone.auto_route && alone.color_set.is_none());

        // Back to the automatic set from the first page: the second follows.
        session.execute(
            "menu.replaceColorSet",
            &obj(&[("menu", page(first)), ("colorSet", Value::Null)]),
        )?;
        assert!(menu_of(&session, second)?.color_set.is_none());
        // Undo the automatic set, the end action and the highlight colour: both pages have their colour set's group 1
        // again.
        session.undo()?;
        session.undo()?;
        session.undo()?;
        for id in pages {
            let menu = menu_of(&session, id)?;
            assert_eq!(
                menu.highlight_group(1).selected,
                menu_of(&session, first)?.highlight_color
            );
            assert!(menu.color_set.is_some());
            assert_ne!(menu.highlight_color, [0, 0, 255]);
        }
        session.undo()?;
        for id in pages {
            assert!(menu_of(&session, id)?.auto_route);
        }
        Ok(())
    }

    /// M6.1267: the automatic colour set of a PSD of pages is the whole menu's, as Encore makes it
    /// (docs/encore-behavior.md 9.51): the first page's red buttons are group 1 and the next page's green ones group
    /// 2, on every page, read in and again after the PSD is applied; and a PSD taken in as a page joins the menu's.
    #[test]
    fn a_psd_of_pages_has_one_automatic_colour_set() -> Result<(), Box<dyn Error>> {
        use disccraft_photo::PsdLayer;
        let dir = disccraft_test_support::TempDir::new("psd-page-groups")?;
        let (w, h) = (720_u32, 480_u32);
        let fill = |x0: u32, y0: u32, colour: [u8; 4]| {
            let mut rgba = vec![0_u8; (w * h * 4) as usize];
            for y in y0..y0 + 60 {
                for x in x0..x0 + 160 {
                    let i = ((y * w + x) * 4) as usize;
                    rgba[i..i + 4].copy_from_slice(&colour);
                }
            }
            rgba
        };
        let button = |name: &str, x: u32, y: u32, colour: [u8; 4]| PsdLayer::Group {
            name: format!("(+) {name}"),
            id: None,
            children: vec![
                PsdLayer::Raster {
                    name: "(=1) hl".to_owned(),
                    rgba: fill(x, y, colour),
                    visible: false,
                },
                PsdLayer::Raster {
                    name: "art".to_owned(),
                    rgba: fill(x, y, [200, 200, 200, 255]),
                    visible: true,
                },
            ],
        };
        let (red, green) = ([230, 20, 20, 255], [20, 200, 20, 255]);
        let path = dir.path().join("pages.psd");
        write_menu_psd(
            &path,
            w,
            h,
            &[
                PsdLayer::Raster {
                    name: "Background".to_owned(),
                    rgba: [0, 0, 80, 255].repeat((w * h) as usize),
                    visible: true,
                },
                button("A", 100, 100, red),
                button("B", 100, 260, red),
                PsdLayer::Group {
                    name: "(#) Page 1".to_owned(),
                    id: None,
                    children: vec![
                        button("C", 420, 100, green),
                        button("D", 420, 260, green),
                        button("E", 100, 360, green),
                    ],
                },
            ],
        )?;
        let path_text = path.to_string_lossy().into_owned();
        let mut session = Session::new();
        let imported = session.execute("menu.import", &serde_json::json!({ "path": path_text }))?;
        let first = MenuId(value_u64(&imported, "menu")?);
        let pages = session.project.menu_pages(first);
        assert_eq!(pages.len(), 2);
        let check = |session: &Session| -> Result<(), Box<dyn Error>> {
            let menus: Vec<&disccraft_project::Menu> = pages
                .iter()
                .map(|id| session.project.menu(*id).ok_or("missing page"))
                .collect::<Result<_, _>>()?;
            for menu in &menus {
                assert_eq!(menu.subpicture_colors, [Some([230, 20, 20]), None, None]);
                assert_eq!(
                    menu.second_subpicture_colors,
                    [Some([20, 200, 20]), None, None]
                );
            }
            let groups: Vec<Vec<u8>> = menus
                .iter()
                .map(|menu| {
                    menu.buttons
                        .iter()
                        .map(|button| button.highlight_group)
                        .collect()
                })
                .collect();
            assert_eq!(groups, [vec![1, 1], vec![2, 2, 2]]);
            Ok(())
        };
        check(&session)?;
        session.execute(
            "menu.applyPsd",
            &serde_json::json!({ "menu": first.0, "path": path_text }),
        )?;
        check(&session)?;

        // A PSD taken in as a page goes on from the menu's colours: its green buttons are group 2 of a red menu, and
        // the first page has the green too.
        let background = PsdLayer::Raster {
            name: "Background".to_owned(),
            rgba: [0, 0, 80, 255].repeat((w * h) as usize),
            visible: true,
        };
        let (red_path, green_path) = (dir.path().join("red.psd"), dir.path().join("green.psd"));
        write_menu_psd(
            &red_path,
            w,
            h,
            &[background.clone(), button("A", 100, 100, red)],
        )?;
        write_menu_psd(
            &green_path,
            w,
            h,
            &[
                background,
                button("C", 420, 100, green),
                button("D", 420, 260, green),
            ],
        )?;
        let menu = value_u64(
            &session.execute(
                "menu.import",
                &serde_json::json!({ "path": red_path.to_string_lossy() }),
            )?,
            "menu",
        )?;
        let page = value_u64(
            &session.execute(
                "menu.import",
                &serde_json::json!({ "path": green_path.to_string_lossy(), "pageOf": menu }),
            )?,
            "menu",
        )?;
        for id in [menu, page] {
            let menu = session.project.menu(MenuId(id)).ok_or("missing page")?;
            assert_eq!(menu.subpicture_colors, [Some([230, 20, 20]), None, None]);
            assert_eq!(
                menu.second_subpicture_colors,
                [Some([20, 200, 20]), None, None]
            );
        }
        let page_groups: Vec<u8> = session
            .project
            .menu(MenuId(page))
            .ok_or("missing page")?
            .buttons
            .iter()
            .map(|button| button.highlight_group)
            .collect();
        assert_eq!(page_groups, [2, 2]);
        Ok(())
    }

    #[test]
    fn colour_sets_and_highlight_groups_are_set_and_undone() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let menu_id = value_u64(&session.execute("menu.create", &obj(&[]))?, "menu")?;
        session.execute(
            "menu.addButton",
            &obj(&[
                ("menu", Value::from(menu_id)),
                ("label", Value::String("Play".to_string())),
            ]),
        )?;
        session.execute(
            "menu.setColorSet",
            &obj(&[
                ("menu", Value::from(menu_id)),
                ("group", Value::from(2)),
                ("selected", Value::from("#FF0000")),
                ("activated", Value::from("#00FF00")),
            ]),
        )?;
        session.execute(
            "button.setHighlightGroup",
            &obj(&[
                ("menu", Value::from(menu_id)),
                ("button", Value::from(0)),
                ("group", Value::from(2)),
            ]),
        )?;
        let menu = session
            .project
            .menu(MenuId(menu_id))
            .ok_or("missing menu")?;
        assert_eq!(menu.highlight_group(2).selected, [255, 0, 0]);
        assert_eq!(menu.highlight_group(2).activated, [0, 255, 0]);
        // Group 1 keeps the highlight colour; group 3 copied it.
        assert_eq!(menu.highlight_group(1).selected, menu.highlight_color);
        assert_eq!(menu.highlight_group(3).selected, menu.highlight_color);
        assert_eq!(
            menu.buttons.first().map(|button| button.highlight_group),
            Some(2)
        );
        assert!(
            session
                .execute(
                    "button.setHighlightGroup",
                    &obj(&[
                        ("menu", Value::from(menu_id)),
                        ("button", Value::from(0)),
                        ("group", Value::from(4)),
                    ]),
                )
                .is_err()
        );
        session.undo()?;
        session.undo()?;
        let menu = session
            .project
            .menu(MenuId(menu_id))
            .ok_or("missing menu")?;
        assert!(menu.color_set.is_none());
        assert_eq!(
            menu.buttons.first().map(|button| button.highlight_group),
            Some(1)
        );
        Ok(())
    }

    /// M6.1298: a new menu offers Encore's two highlight groups: group 3 is refused for a button and for the colour
    /// set, and a whole set of two groups keeps the menu's third, one with a third that differs is refused. A menu
    /// made before with a button in group 3 keeps it: its other buttons can join it, its colours can be changed, and
    /// it loads and saves as it was.
    #[test]
    fn new_menus_offer_two_highlight_groups_and_old_ones_keep_the_third()
    -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let menu = value_u64(&session.execute("menu.create", &obj(&[]))?, "menu")?;
        for label in ["One", "Two"] {
            session.execute(
                "menu.addButton",
                &obj(&[("menu", Value::from(menu)), ("label", Value::from(label))]),
            )?;
        }
        let group = |button: u64, group: u64| {
            obj(&[
                ("menu", Value::from(menu)),
                ("button", Value::from(button)),
                ("group", Value::from(group)),
            ])
        };
        let colour = |group: u64| {
            obj(&[
                ("menu", Value::from(menu)),
                ("group", Value::from(group)),
                ("selected", Value::from("#00FF00")),
            ])
        };
        session.execute("button.setHighlightGroup", &group(0, 2))?;
        session.execute("menu.setColorSet", &colour(2))?;
        let refused = session
            .execute("button.setHighlightGroup", &group(1, 3))
            .err()
            .ok_or("group 3 taken")?;
        assert!(refused.contains("must be 1 or 2"), "{refused}");
        assert!(session.execute("menu.setColorSet", &colour(3)).is_err());
        let third = |session: &Session| {
            session
                .project
                .menu(MenuId(menu))
                .map(|found| found.color_set_or_default().groups[2])
        };
        let before = third(&session).ok_or("menu")?;
        let mut set = serde_json::to_value(
            session
                .project
                .menu(MenuId(menu))
                .ok_or("menu")?
                .color_set_or_default(),
        )?;
        // Two groups: the third stays the menu's.
        let mut changed = set.clone();
        if let Some(groups) = changed["groups"].as_array_mut() {
            groups.truncate(2);
            groups[1]["selected"] = serde_json::json!([1, 2, 3]);
        }
        session.execute(
            "menu.replaceColorSet",
            &obj(&[("menu", Value::from(menu)), ("colorSet", changed)]),
        )?;
        assert_eq!(third(&session), Some(before));
        // A third that differs is refused, the same one taken (a set read and given back).
        set["groups"][2]["selected"] = serde_json::json!([9, 9, 9]);
        let replace = |set: &Value| obj(&[("menu", Value::from(menu)), ("colorSet", set.clone())]);
        assert!(
            session
                .execute("menu.replaceColorSet", &replace(&set))
                .is_err()
        );
        set["groups"][2] = serde_json::to_value(before)?;
        session.execute("menu.replaceColorSet", &replace(&set))?;

        // A menu made before with a button in group 3: as saved, it loads, keeps its set and saves the same.
        session
            .project
            .menu_mut(MenuId(menu))
            .and_then(|found| found.buttons.get_mut(1))
            .ok_or("button")?
            .highlight_group = 3;
        let saved = disccraft_project::to_json(&session.project)?;
        let loaded = disccraft_project::from_json(&saved)?;
        assert_eq!(disccraft_project::to_json(&loaded)?, saved);
        assert_eq!(loaded.highlight_groups(MenuId(menu)), 3);
        // Its buttons can join group 3 and its colours change.
        session.execute("button.setHighlightGroup", &group(0, 3))?;
        session.execute("menu.setColorSet", &colour(3))?;
        assert_eq!(
            third(&session).map(|group| group.selected),
            Some([0, 255, 0])
        );
        set["groups"][2]["selected"] = serde_json::json!([9, 9, 9]);
        session.execute("menu.replaceColorSet", &replace(&set))?;
        assert_eq!(third(&session).map(|group| group.selected), Some([9, 9, 9]));
        Ok(())
    }

    /// M6.898: the sound and the play of a menu set on one of its pages after the page was added go to all of them (the
    /// other page was silent, and on a Blu-ray disc its video started over), and the end action stays the page's.
    #[test]
    fn the_settings_of_a_menu_go_to_its_pages() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("page-settings")?;
        let sound = dir.path().join("music.wav");
        std::fs::write(&sound, b"RIFF")?;
        let mut session = Session::new();
        let first = value_u64(&session.execute("menu.create", &obj(&[]))?, "menu")?;
        let page = obj(&[("menu", Value::from(first))]);
        let second = value_u64(&session.execute("menu.addPage", &page)?, "menu")?;
        let asset = session.project.add_asset(&sound)?;
        let clip = dir.path().join("clip.m2v");
        std::fs::write(&clip, b"")?;
        let video = session.project.add_asset(&clip)?;
        let found = session.project.assets.get_mut(&video).ok_or("asset")?;
        found.kind = disccraft_project::AssetKind::Video;
        let settings = [
            ("menu.setBackground", "video", Value::from(video.0)),
            ("menu.setAudio", "asset", Value::from(asset.0)),
            ("menu.setDuration", "seconds", Value::from(9)),
            ("menu.setAnimateButtons", "on", Value::from(true)),
            ("menu.setLoopPoint", "timecode", Value::from("00;00;02;00")),
            ("menu.setLoops", "loops", Value::from(3)),
            ("menu.setAspect", "aspect", Value::from("16:9")),
            ("menu.setRichHighlights", "on", Value::from(true)),
            ("menu.setEndAction", "target", Value::from("stop")),
        ];
        // Some on the first page, some on the second.
        for (index, (command, name, value)) in settings.into_iter().enumerate() {
            let menu = if index % 2 == 1 { first } else { second };
            session.execute(command, &obj(&[("menu", Value::from(menu)), (name, value)]))?;
        }
        let found = |id: u64| session.project.menu(MenuId(id)).cloned().ok_or("menu");
        let (first, second) = (found(first)?, found(second)?);
        for menu in [&first, &second] {
            assert_eq!(menu.audio, Some(asset));
            assert_eq!(menu.duration_seconds, Some(9));
            assert!(menu.animate_buttons && menu.widescreen && menu.rich_highlights);
            assert_eq!(menu.loops, Some(disccraft_project::MenuLoops::Times(3)));
            assert!(menu.effective_loop_point().is_some());
        }
        assert_eq!(
            (first.end_action, second.end_action),
            (Link::NotSet, Link::Stop)
        );
        Ok(())
    }

    #[test]
    fn a_motion_menu_gets_a_loop_point_inside_its_motion() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let menu_id = value_u64(&session.execute("menu.create", &obj(&[]))?, "menu")?;
        let set = |timecode: Value| obj(&[("menu", Value::from(menu_id)), ("timecode", timecode)]);
        // A still menu has no loop point.
        assert!(
            session
                .execute(
                    "menu.setLoopPoint",
                    &set(Value::String("00;00;02;00".to_owned()))
                )
                .is_err()
        );
        if let Some(menu) = session.project.menu_mut(MenuId(menu_id)) {
            menu.background = disccraft_project::MenuBackground::Video {
                asset: disccraft_project::AssetId(1),
                seconds: 6,
                layers: None,
            };
        }
        session.execute(
            "menu.setLoopPoint",
            &set(Value::String("00;00;02;00".to_owned())),
        )?;
        let point = |session: &Session| {
            session
                .project
                .menu(MenuId(menu_id))
                .and_then(|menu| menu.effective_loop_point())
                .map(|point| (point.seconds() * 10.0).round() / 10.0)
        };
        assert_eq!(point(&session), Some(2.0));
        // Past the end of the motion.
        assert!(
            session
                .execute(
                    "menu.setLoopPoint",
                    &set(Value::String("00;00;06;00".to_owned()))
                )
                .is_err()
        );
        session.execute("menu.setLoopPoint", &set(Value::Null))?;
        assert_eq!(point(&session), None);
        session.undo()?;
        assert_eq!(point(&session), Some(2.0));
        Ok(())
    }

    #[test]
    fn button_overrides_are_set_and_undone() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let menu_id = value_u64(&session.execute("menu.create", &obj(&[]))?, "menu")?;
        session.execute(
            "menu.addButton",
            &obj(&[
                ("menu", Value::from(menu_id)),
                ("label", Value::String("Play".to_string())),
            ]),
        )?;
        let set = |target: Value| {
            obj(&[
                ("menu", Value::from(menu_id)),
                ("button", Value::from(0)),
                ("target", target),
            ])
        };
        session.execute("button.setOverride", &set(Value::String("stop".to_owned())))?;
        let current = |session: &Session| {
            session
                .project
                .menu(MenuId(menu_id))
                .and_then(|menu| menu.buttons.first())
                .and_then(|button| button.override_link.clone())
        };
        assert_eq!(current(&session), Some(Link::Stop));
        assert!(
            session
                .execute(
                    "button.setOverride",
                    &set(obj(&[("menu", Value::from(999))]))
                )
                .is_err()
        );
        session.execute("button.setOverride", &set(Value::Null))?;
        assert_eq!(current(&session), None);
        session.undo()?;
        assert_eq!(current(&session), Some(Link::Stop));
        Ok(())
    }

    /// M6.399 (GitHub issue #13: a menu made in DiscCraft, edited in PhotoCraft and written out again, came out
    /// flat, and its PSD was listed among the assets): once the menu follows its PSD, writing it out keeps the
    /// PSD's layers, with a text, a new button and a button's new text added over them; the PSD is the menu's own
    /// file, not listed, and goes with the menu.
    #[test]
    fn a_menu_following_its_psd_keeps_the_layers_when_written_out() -> Result<(), Box<dyn Error>> {
        let dir = std::env::temp_dir().join(format!("disccraft-psd-over-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let mut session = Session::new();
        // The layer names in the display language (M6.433): Japanese, as Encore's own.
        session.set_words(disccraft_project::Words::Japanese);
        let created = session.execute(
            "library.newMenu",
            &serde_json::json!({ "preset": "menu.bottom-bar" }),
        )?;
        let menu_id = value_u64(&created, "menu")?;
        session.execute(
            "menu.addText",
            &serde_json::json!({"menu": menu_id, "text": "Title", "x": 60, "y": 40}),
        )?;
        session.execute(
            "menu.addShape",
            &serde_json::json!({"menu": menu_id, "shape": "rectangle"}),
        )?;
        // Edited in an image editor: the menu as a PSD, saved as it is and taken back.
        let first = dir.join("first.psd");
        let menu = session.project.menu(MenuId(menu_id)).ok_or("menu")?.clone();
        disccraft_menu::export_menu_psd(&session.project, &menu, None, &first)?;
        session.execute(
            "menu.applyPsd",
            &serde_json::json!({"menu": menu_id, "path": first.to_string_lossy()}),
        )?;
        let menu = session.project.menu(MenuId(menu_id)).ok_or("menu")?;
        let disccraft_project::MenuBackground::Image { asset, .. } = menu.background else {
            return Err("the PSD is not the background".into());
        };
        // The texts and the shape are in the PSD now, not drawn again over it.
        assert!(menu.texts.is_empty() && menu.graphics.is_empty());
        assert!(session.project.assets.get(&asset).ok_or("asset")?.menu_file);

        // Added in DiscCraft since: a text, a button, and a text for the first button.
        session.execute(
            "menu.addText",
            &serde_json::json!({"menu": menu_id, "text": "Added", "x": 60, "y": 200}),
        )?;
        session.execute(
            "menu.addButton",
            &serde_json::json!({"menu": menu_id, "label": "New",
                "rect": {"x": 60, "y": 300, "w": 120, "h": 40}}),
        )?;
        session.execute(
            "button.setLabel",
            &serde_json::json!({"menu": menu_id, "button": 0, "label": "Again"}),
        )?;
        let second = dir.join("second.psd");
        let menu = session.project.menu(MenuId(menu_id)).ok_or("menu")?.clone();
        disccraft_menu::export_menu_psd(&session.project, &menu, None, &second)?;
        let tree = disccraft_photo::psd_layer_tree(&second)?;
        let names: Vec<&str> = tree.iter().map(|node| node.name.as_str()).collect();
        // The PSD's own layers are all there, the additions over them (the top first).
        assert_eq!(
            names,
            [
                "(+) New",
                "Added",
                "(+) Extras",
                "(+) Chapters",
                "(+) Play",
                "Title",
                // M6.433: in the words of the rest (it was "Rectangle" next to "背景").
                "長方形",
                "背景"
            ]
        );
        let play = tree
            .iter()
            .find(|node| node.name == "(+) Play")
            .ok_or("no Play set")?;
        let inside: Vec<&str> = play
            .children
            .iter()
            .map(|node| node.name.as_str())
            .collect();
        // The button's new text (its name follows it) over the set's own layers.
        assert_eq!(inside, ["Again", "(=1) ハイライト", "Play"]);

        // The PSD goes with its menu.
        session.execute(
            "project.remove",
            &serde_json::json!({"kind": "menu", "id": menu_id}),
        )?;
        assert!(!session.project.assets.contains_key(&asset));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M6.401 (GitHub issue #13): a menu of pages made in DiscCraft is written whole, from whichever page, its later
    /// pages as `(#)` groups (only the page given was written); taken back, each page follows its group, its texts
    /// staying in DiscCraft, and a group added in the editor becomes a new page.
    #[test]
    fn a_menu_of_pages_is_written_whole_and_taken_back_by_page() -> Result<(), Box<dyn Error>> {
        use disccraft_photo::{PsdAdditions, PsdButtonAddition, PsdLayer};
        let dir = std::env::temp_dir().join(format!("disccraft-psd-pages-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let mut session = Session::new();
        // The layer names in the display language (M6.433): Japanese, as Encore's own.
        session.set_words(disccraft_project::Words::Japanese);
        let created = session.execute(
            "library.newMenu",
            &serde_json::json!({ "preset": "menu.bottom-bar" }),
        )?;
        let root = MenuId(value_u64(&created, "menu")?);
        session.execute(
            "menu.addText",
            &serde_json::json!({"menu": root.0, "text": "Title", "x": 60, "y": 40}),
        )?;
        let page = MenuId(value_u64(
            &session.execute("menu.addPage", &serde_json::json!({"menu": root.0}))?,
            "menu",
        )?);
        session.execute(
            "menu.addButton",
            &serde_json::json!({"menu": page.0, "label": "Episode",
                "rect": {"x": 60, "y": 300, "w": 160, "h": 40}}),
        )?;
        let names = |session: &Session, id: MenuId| -> Vec<String> {
            session
                .project
                .menu(id)
                .map(|menu| {
                    menu.buttons
                        .iter()
                        .map(|button| button.name.clone())
                        .collect()
                })
                .unwrap_or_default()
        };

        // Written from the second page: the whole menu.
        let written = dir.join("pages.psd");
        let menu = session.project.menu(page).ok_or("page")?.clone();
        disccraft_menu::export_menu_psd(&session.project, &menu, None, &written)?;
        let tree = disccraft_photo::psd_layer_tree(&written)?;
        let top: Vec<&str> = tree.iter().map(|node| node.name.as_str()).collect();
        assert_eq!(
            top,
            [
                "(#) ページ 1",
                "(+) Extras",
                "(+) Chapters",
                "(+) Play",
                "背景"
            ]
        );
        let group = tree.first().ok_or("page group")?;
        assert_eq!(group.page, Some(1));
        let inside: Vec<&str> = group
            .children
            .iter()
            .map(|node| node.name.as_str())
            .collect();
        assert_eq!(inside, ["(+) Episode"]);

        // Taken back (saved from the page): each page from its group.
        session.execute(
            "menu.applyPsd",
            &serde_json::json!({"menu": page.0, "path": written.to_string_lossy()}),
        )?;
        assert_eq!(session.project.menu_pages(root), [root, page]);
        assert_eq!(names(&session, root), ["Play", "Chapters", "Extras"]);
        assert_eq!(names(&session, page), ["Episode"]);
        let psd_page =
            |session: &Session, id: MenuId| session.project.menu(id).and_then(|menu| menu.psd_page);
        assert_eq!(
            (psd_page(&session, root), psd_page(&session, page)),
            (Some(0), Some(1))
        );
        // The title stays a text of the first page (in the PSD it would be on every page).
        assert_eq!(
            session.project.menu(root).map(|menu| menu.texts.len()),
            Some(1)
        );

        // A group added in the editor: a new page.
        let (w, h) = disccraft_project::frame_size(&session.project.settings);
        let mut rgba = vec![0u8; usize::from(w) * usize::from(h) * 4];
        for y in 100..140 {
            for x in 60..220 {
                let i = (y * usize::from(w) + x) * 4;
                if let Some(pixel) = rgba.get_mut(i..i + 4) {
                    pixel.copy_from_slice(&[255, 255, 255, 255]);
                }
            }
        }
        let edited = dir.join("edited.psd");
        disccraft_photo::write_psd_over(
            &written,
            &edited,
            (u32::from(w), u32::from(h)),
            &[PsdAdditions {
                page: 2,
                removed: Vec::new(),
                objects: Vec::new(),
                eyes: Vec::new(),
                locks: Vec::new(),
                places: Vec::new(),
                sets: Vec::new(),
                replacements: Vec::new(),
                name: "ページ 2".to_owned(),
                layers: Vec::new(),
                buttons: vec![PsdButtonAddition {
                    id: None,
                    name: "More".to_owned(),
                    into: Vec::new(),
                    set: PsdLayer::Group {
                        name: "(+) More".to_owned(),
                        id: None,
                        children: vec![PsdLayer::Raster {
                            name: "More".to_owned(),
                            rgba,
                            visible: true,
                        }],
                    },
                    place: None,
                }],
            }],
        )?;
        let applied = session.execute(
            "menu.applyPsd",
            &serde_json::json!({"menu": root.0, "path": edited.to_string_lossy()}),
        )?;
        let pages = session.project.menu_pages(root);
        assert_eq!(pages.len(), 3);
        let third = *pages.get(2).ok_or("third page")?;
        assert_eq!(applied.get("pages"), Some(&serde_json::json!([third.0])));
        assert_eq!(names(&session, third), ["More"]);
        assert_eq!(psd_page(&session, third), Some(2));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M6.402 (GitHub issue #13, Encore: docs/encore-behavior.md 9.18): a video given to a menu made from a PSD plays
    /// under the PSD's layers, in the place of its bottom layer (the whole PSD was replaced by the video); writing
    /// the menu out writes its PSD, taking an edited PSD in keeps the video. M6.1278 (9.18, as Encore): no video leaves
    /// black in the bottom layer's place, the other layers over it (it went back to the whole PSD); a video given
    /// again takes the place again, and Undo and an edited PSD keep the black. A PSD's `"asset"` alone is still the
    /// whole PSD; the black goes with a layered document only.
    #[test]
    fn a_video_goes_under_a_psd_menus_layers() -> Result<(), Box<dyn Error>> {
        use disccraft_photo::PsdLayer;
        use disccraft_project::MenuBackground;
        let dir = std::env::temp_dir().join(format!("disccraft-psd-motion-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let (w, h) = (720u32, 480u32);
        let fill = |x0: u32, y0: u32, x1: u32, y1: u32, colour: [u8; 4]| {
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * w + x) * 4) as usize;
                    if let Some(pixel) = rgba.get_mut(i..i + 4) {
                        pixel.copy_from_slice(&colour);
                    }
                }
            }
            rgba
        };
        let raster = |name: &str, rgba: Vec<u8>| PsdLayer::Raster {
            name: name.to_owned(),
            rgba,
            visible: true,
        };
        let path = dir.join("Paper.psd");
        write_menu_psd(
            &path,
            w,
            h,
            &[
                raster("Paper", fill(0, 0, w, h, [0, 120, 0, 255])),
                raster("Deco", fill(100, 50, 200, 150, [255, 0, 0, 255])),
                PsdLayer::Group {
                    name: "(+) Play".to_owned(),
                    id: None,
                    children: vec![raster(
                        "art",
                        fill(300, 300, 500, 340, [255, 255, 255, 255]),
                    )],
                },
            ],
        )?;
        let mut session = Session::new();
        let imported = session.execute(
            "menu.import",
            &serde_json::json!({ "path": path.to_string_lossy() }),
        )?;
        let menu_id = value_u64(&imported, "menu")?;
        let psd = disccraft_project::AssetId(value_u64(&imported, "asset")?);
        let video = session.project.add_asset(&dir.join("loop.mp4"))?;
        session.execute(
            "menu.setBackground",
            &serde_json::json!({"menu": menu_id, "video": video.0, "seconds": 5}),
        )?;
        let menu = session.project.menu(MenuId(menu_id)).ok_or("menu")?.clone();
        assert_eq!(
            menu.background,
            MenuBackground::Video {
                asset: video,
                seconds: 5,
                layers: Some(psd),
            }
        );

        // A frame of the video (magenta) under the PSD's layers but its bottom one.
        let frame: Vec<u8> = [255u8, 0, 255].repeat((w * h) as usize);
        let drawn = disccraft_menu::render_menu_over_picture(
            &session.project,
            &menu,
            &frame,
            w as usize,
            h as usize,
        )?;
        let at = |x: usize, y: usize| {
            let i = (y * usize::from(drawn.width) + x) * 3;
            drawn.rgb.get(i..i + 3).map(<[u8]>::to_vec)
        };
        assert_eq!(at(20, 20), Some(vec![255, 0, 255]), "the video");
        assert_eq!(at(150, 100), Some(vec![255, 0, 0]), "the PSD's Deco");
        assert_eq!(at(400, 320), Some(vec![255, 255, 255]), "the button's art");

        // Written out: the PSD with its layers, not the video's frame.
        let written = dir.join("written.psd");
        disccraft_menu::export_menu_psd(&session.project, &menu, None, &written)?;
        let tree = disccraft_photo::psd_layer_tree(&written)?;
        let names: Vec<&str> = tree.iter().map(|node| node.name.as_str()).collect();
        assert_eq!(names, ["(+) Play", "Deco", "Paper"]);

        // Taken in again: the video stays under the edited PSD.
        session.execute(
            "menu.applyPsd",
            &serde_json::json!({"menu": menu_id, "path": written.to_string_lossy()}),
        )?;
        let background = session
            .project
            .menu(MenuId(menu_id))
            .ok_or("menu")?
            .background
            .clone();
        let MenuBackground::Video {
            asset,
            layers: Some(layers),
            ..
        } = background
        else {
            return Err(format!("{background:?}").into());
        };
        assert_eq!(asset, video);
        assert_ne!(layers, psd);

        // No video (the Motion tab's None): black in the bottom layer's place, the PSD's other layers over it.
        session.execute(
            "menu.setBackground",
            &serde_json::json!({"menu": menu_id, "asset": layers.0, "withoutBottomLayer": true}),
        )?;
        let black = MenuBackground::Image {
            asset: layers,
            without_bottom_layer: true,
            bottom: None,
        };
        let background = |session: &Session| {
            session
                .project
                .menu(MenuId(menu_id))
                .map(|menu| menu.background.clone())
        };
        assert_eq!(background(&session), Some(black.clone()));
        let menu = session.project.menu(MenuId(menu_id)).ok_or("menu")?.clone();
        let drawn = disccraft_menu::render_menu(&session.project, &menu)?;
        let at = |x: usize, y: usize| {
            let i = (y * usize::from(drawn.width) + x) * 3;
            drawn.rgb.get(i..i + 3).map(<[u8]>::to_vec)
        };
        assert_eq!(at(20, 20), Some(vec![0, 0, 0]), "black, not the Paper");
        assert_eq!(at(150, 100), Some(vec![255, 0, 0]), "the PSD's Deco");
        assert_eq!(at(400, 320), Some(vec![255, 255, 255]), "the button's art");

        // A video again takes the bottom layer's place; Undo leaves the black again.
        session.execute(
            "menu.setBackground",
            &serde_json::json!({"menu": menu_id, "video": video.0, "seconds": 5}),
        )?;
        assert_eq!(
            background(&session),
            Some(MenuBackground::Video {
                asset: video,
                seconds: 5,
                layers: Some(layers),
            })
        );
        session.execute("edit.undo", &serde_json::json!({}))?;
        assert_eq!(background(&session), Some(black));

        // An edited PSD taken in keeps the black.
        let again = dir.join("again.psd");
        let menu = session.project.menu(MenuId(menu_id)).ok_or("menu")?.clone();
        disccraft_menu::export_menu_psd(&session.project, &menu, None, &again)?;
        session.execute(
            "menu.applyPsd",
            &serde_json::json!({"menu": menu_id, "path": again.to_string_lossy()}),
        )?;
        let Some(MenuBackground::Image {
            asset: edited,
            without_bottom_layer: true,
            bottom: None,
        }) = background(&session)
        else {
            return Err(format!("{:?}", background(&session)).into());
        };
        assert_ne!(edited, layers);

        // The PSD's asset alone: the whole PSD, as before.
        session.execute(
            "menu.setBackground",
            &serde_json::json!({"menu": menu_id, "asset": edited.0}),
        )?;
        assert_eq!(background(&session), Some(MenuBackground::image(edited)));

        // No black under a picture that is no layered document, nor with a colour or a video.
        let picture = session.project.add_asset(&dir.join("photo.png"))?;
        for refused in [
            serde_json::json!({"menu": menu_id, "asset": picture.0, "withoutBottomLayer": true}),
            serde_json::json!({"menu": menu_id, "color": "#102030", "withoutBottomLayer": true}),
            serde_json::json!({"menu": menu_id, "asset": edited.0, "color": "#102030", "withoutBottomLayer": true}),
            serde_json::json!({"menu": menu_id, "video": video.0, "withoutBottomLayer": true}),
        ] {
            assert!(
                session.execute("menu.setBackground", &refused).is_err(),
                "{refused}"
            );
        }
        assert_eq!(background(&session), Some(MenuBackground::image(edited)));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M6.1296: a PSD of the frame's size that does not state its pixels is of square pixels, as Encore takes it: a
    /// 720 x 480 one makes a 4:3 menu (on a 16:9 disc too) 720 x 436 from y 22, black above and below, its button
    /// with it. The PSD DiscCraft writes of a menu that is no PSD's states the frame's own pixels (10:11, 40:33 on
    /// 16:9) and lies over the whole frame when it is taken in. A menu that has such a PSD over the whole frame from
    /// before (as one that stated nothing was taken in) keeps it there when it is edited and taken in again and when
    /// its aspect ratio changes, and the PSD written of it states the frame's pixels.
    #[test]
    fn a_frame_sized_psd_that_states_no_pixels_is_of_square_pixels() -> Result<(), Box<dyn Error>> {
        use disccraft_project::{PsdFit, Rect};
        let dir = disccraft_test_support::TempDir::new("psd-square-frame")?;
        let rect = |x, y, w, h| Rect { x, y, w, h };
        let bare = dir.path().join("bare.psd");
        disccraft_photo::write_layered_psd(
            &bare,
            720,
            480,
            &[
                psd_raster("Background", psd_fill(0, 0, 720, 480, [0, 0, 200, 255])),
                psd_group(
                    "(+) Play",
                    vec![psd_raster(
                        "art",
                        psd_fill(100, 100, 300, 140, [255, 255, 255, 255]),
                    )],
                ),
            ],
        )?;
        assert_eq!(disccraft_photo::stated_pixel_aspect(&bare), None);
        let mut session = Session::new();
        session.project.settings.widescreen = true;
        let import =
            |session: &mut Session, path: &std::path::Path| -> Result<MenuId, Box<dyn Error>> {
                let imported = session.execute(
                    "menu.import",
                    &serde_json::json!({ "path": path.to_string_lossy() }),
                )?;
                Ok(MenuId(value_u64(&imported, "menu")?))
            };
        let id = import(&mut session, &bare)?;
        let menu = session.project.menu(id).ok_or("menu")?;
        assert!(!menu.widescreen);
        // M6.1479: over the pixels Encore draws its picture in, 719 from x 1 (the whole width before).
        assert_eq!(
            menu.psd_fit.map(|fit| fit.rect),
            Some(rect(1, 22, 719, 436))
        );
        let place = disccraft_project::CanvasPlace::of(menu, (720, 480), (720, 480));
        let button = menu.buttons.first().map(|button| button.rect);
        assert_eq!(button, Some(place.button_rect([100, 100, 200, 40])));
        // 22 + 100 x 436 / 480 (112.8): the nearest 113, Encore's (M6.1366).
        assert_eq!(button.map(|button| button.y), Some(113));
        let drawn = disccraft_menu::render_menu(&session.project, menu)?;
        let at = |x: usize, y: usize| {
            drawn
                .rgb
                .get((y * 720 + x) * 3..(y * 720 + x) * 3 + 3)
                .map(<[u8]>::to_vec)
        };
        assert_eq!(
            (at(360, 10), at(360, 470)),
            (Some(vec![0, 0, 0]), Some(vec![0, 0, 0]))
        );
        assert_eq!(at(360, 30), Some(vec![0, 0, 200]));

        // DiscCraft's own PSD of a menu that is no PSD's: the frame's own pixels, over the whole frame again.
        for (wide, pixel) in [(false, (10, 11)), (true, (40, 33))] {
            let created = session.execute("menu.create", &serde_json::json!({}))?;
            let plain = MenuId(value_u64(&created, "menu")?);
            if let Some(menu) = session.project.menu_mut(plain) {
                menu.widescreen = wide;
            }
            let written = dir.path().join(format!("plain-{wide}.psd"));
            let menu = session.project.menu(plain).ok_or("menu")?.clone();
            disccraft_menu::export_menu_psd(&session.project, &menu, None, &written)?;
            assert_eq!(disccraft_photo::stated_pixel_aspect(&written), Some(pixel));
            let again = import(&mut session, &written)?;
            let menu = session.project.menu(again).ok_or("menu")?;
            assert_eq!(
                (
                    menu.widescreen,
                    menu.psd_fit.map(|fit| fit.fills((720, 480)))
                ),
                (wide, Some(true))
            );
        }

        // A menu from before: the PSD over the whole frame stays there.
        let whole = PsdFit {
            canvas: [720, 480],
            rect: rect(0, 0, 720, 480),
            nearest: false,
            exact_width: None,
            exact_place: None,
        };
        if let Some(menu) = session.project.menu_mut(id) {
            menu.psd_fit = Some(whole);
        }
        let written = dir.path().join("edited.psd");
        let menu = session.project.menu(id).ok_or("menu")?.clone();
        disccraft_menu::export_menu_psd(&session.project, &menu, None, &written)?;
        assert_eq!(
            disccraft_photo::stated_pixel_aspect(&written),
            Some((10, 11))
        );
        session.execute(
            "menu.applyPsd",
            &serde_json::json!({ "menu": id.0, "path": written.to_string_lossy() }),
        )?;
        assert_eq!(
            session.project.menu(id).and_then(|menu| menu.psd_fit),
            Some(whole)
        );
        session.execute(
            "menu.setAspect",
            &serde_json::json!({ "menu": id.0, "aspect": "16:9" }),
        )?;
        let menu = session.project.menu(id).ok_or("menu")?;
        assert_eq!((menu.widescreen, menu.psd_fit), (true, Some(whole)));
        Ok(())
    }

    /// M6.1293: a still picture given to a menu made from a PSD takes the place of the PSD's bottom layer, as Encore's
    /// Library ▸ Set Background puts it (docs/encore-behavior.md 9.62): at its own size and shape in the middle of the
    /// PSD, one of its lines one of the PSD's, white where it does not reach and cut to the PSD, over white by its
    /// opacity, the PSD's other layers (its button's art) over it and black beside the PSD as before. Undo gives the
    /// whole PSD back; a menu of no PSD takes the picture over its whole frame, as before.
    #[test]
    fn a_picture_set_on_a_psd_menu_takes_the_place_of_its_bottom_layer()
    -> Result<(), Box<dyn Error>> {
        use disccraft_project::{AssetId, MenuBackground};
        let dir = disccraft_test_support::TempDir::new("psd-bottom-picture")?;
        let psd = dir.path().join("square.psd");
        square_pixel_psd(&psd)?;
        let write_png = |name: &str, (w, h): (u32, u32), colour: [u8; 4]| {
            let path = dir.path().join(name);
            let mut encoder = png::Encoder::new(std::fs::File::create(&path)?, w, h);
            encoder.set_color(png::ColorType::Rgba);
            let mut writer = encoder.write_header()?;
            writer.write_image_data(&colour.repeat((w * h) as usize))?;
            writer.finish()?;
            Ok::<_, Box<dyn Error>>(path.to_string_lossy().into_owned())
        };
        let small = write_png("small.png", (100, 50), [0, 200, 0, 255])?;
        let wide = write_png("wide.png", (1000, 100), [0, 0, 200, 128])?;
        let mut session = Session::new();
        let imported = session.execute(
            "menu.import",
            &serde_json::json!({ "path": psd.to_string_lossy() }),
        )?;
        let menu = value_u64(&imported, "menu")?;
        let document = AssetId(value_u64(&imported, "asset")?);
        let mut asset = |path: &str| -> Result<AssetId, Box<dyn Error>> {
            let imported = session.execute("asset.import", &serde_json::json!({ "path": path }))?;
            Ok(AssetId(value_u64(&imported, "asset")?))
        };
        let (small, wide) = (asset(&small)?, asset(&wide)?);
        let fit = session.project.menu(MenuId(menu)).ok_or("menu")?.psd_fit;
        let set = |session: &mut Session, picture: AssetId| {
            session.execute(
                "menu.setBackground",
                &serde_json::json!({ "menu": menu, "asset": picture.0 }),
            )
        };
        let drawn_at = |session: &Session,
                        points: &[(usize, usize)]|
         -> Result<Vec<Vec<u8>>, Box<dyn Error>> {
            let found = session.project.menu(MenuId(menu)).ok_or("menu")?;
            let drawn = disccraft_menu::render_menu(&session.project, found)?;
            Ok(points
                .iter()
                .map(|(x, y)| {
                    let i = (y * 720 + x) * 3;
                    drawn
                        .rgb
                        .get(i..i + 3)
                        .map(<[u8]>::to_vec)
                        .unwrap_or_default()
                })
                .collect())
        };
        let (black, white, green, red) = (
            vec![0, 0, 0],
            vec![255, 255, 255],
            vec![0, 200, 0],
            vec![230, 20, 20],
        );

        // 100 x 50 on the 640 x 480 PSD of square pixels (x 8, 704 wide): 110 x 50 from (305, 215).
        set(&mut session, small)?;
        let found = session.project.menu(MenuId(menu)).ok_or("menu")?;
        assert_eq!(
            found.background,
            MenuBackground::document_over_picture(document, small)
        );
        assert_eq!(found.psd_fit, fit);
        let points = [
            (306, 216),
            (413, 263),
            (302, 240),
            (418, 240),
            (360, 211),
            (360, 268),
        ];
        let got = drawn_at(&session, &points)?;
        assert_eq!(&got[..2], [green.clone(), green]);
        assert!(got[2..].iter().all(|pixel| *pixel == white), "{got:?}");
        let got = drawn_at(&session, &[(3, 200), (716, 200), (54, 42), (115, 77)])?;
        assert_eq!(got, [black.clone(), black.clone(), red.clone(), red]);

        // 1000 x 100, half see-through: 1100 wide, cut to the PSD; over white.
        set(&mut session, wide)?;
        let got = drawn_at(&session, &[(9, 240), (710, 240), (360, 192), (360, 287)])?;
        for pixel in got {
            let near = pixel
                .iter()
                .zip([127, 127, 227])
                .all(|(a, b)| a.abs_diff(b) <= 2);
            assert!(near, "{pixel:?}");
        }
        let got = drawn_at(&session, &[(3, 240), (716, 240), (360, 186), (360, 293)])?;
        assert_eq!(got, [black.clone(), black, white.clone(), white.clone()]);

        // Undo: the first picture, then the whole PSD, its own white bottom layer.
        session.undo()?;
        let found = session.project.menu(MenuId(menu)).ok_or("menu")?;
        assert_eq!(found.background.bottom_picture(), Some(small));
        session.undo()?;
        let found = session.project.menu(MenuId(menu)).ok_or("menu")?;
        assert_eq!(found.background, MenuBackground::image(document));
        assert_eq!(drawn_at(&session, &[(360, 240)])?, [white]);

        // A menu of a colour takes the picture over its whole frame.
        let added = session.execute("menu.create", &serde_json::json!({}))?;
        let plain = value_u64(&added, "menu")?;
        session.execute(
            "menu.setBackground",
            &serde_json::json!({ "menu": plain, "asset": small.0 }),
        )?;
        let found = session.project.menu(MenuId(plain)).ok_or("menu")?;
        assert_eq!(found.background, MenuBackground::image(small));

        // M6.1324: a PSD whose bottom layer is no Background (it has a transparency channel; this one is white over its
        // top half, clear under it) takes the picture under all its layers, its bottom layer kept, as Encore adds a
        // Background layer there (docs/encore-behavior.md 9.79).
        let clear = dir.path().join("clear.psd");
        let mut paper = vec![0u8; 640 * 480 * 4];
        for pixel in paper.as_chunks_mut::<4>().0.iter_mut().take(640 * 240) {
            *pixel = [255, 255, 255, 255];
        }
        let mut mark = vec![0u8; 640 * 480 * 4];
        for pixel in mark.as_chunks_mut::<4>().0.iter_mut().take(640 * 20) {
            *pixel = [230, 20, 20, 255];
        }
        disccraft_photo::write_layered_psd(
            &clear,
            640,
            480,
            &[
                disccraft_photo::PsdLayer::Raster {
                    name: "paper".to_owned(),
                    rgba: paper,
                    visible: true,
                },
                disccraft_photo::PsdLayer::Group {
                    name: "(+) Play".to_owned(),
                    id: None,
                    children: vec![disccraft_photo::PsdLayer::Raster {
                        name: "art".to_owned(),
                        rgba: mark,
                        visible: true,
                    }],
                },
            ],
        )?;
        let imported = session.execute(
            "menu.import",
            &serde_json::json!({ "path": clear.to_string_lossy() }),
        )?;
        let (under, document) = (
            value_u64(&imported, "menu")?,
            AssetId(value_u64(&imported, "asset")?),
        );
        session.execute(
            "menu.setBackground",
            &serde_json::json!({ "menu": under, "asset": small.0 }),
        )?;
        let found = session.project.menu(MenuId(under)).ok_or("menu")?;
        assert_eq!(
            found.background,
            MenuBackground::document_under_picture(document, small)
        );
        assert!(found.background.picture_under_layers());
        let drawn = disccraft_menu::render_menu(&session.project, found)?;
        let at = |x: usize, y: usize| {
            let i = (y * 720 + x) * 3;
            drawn
                .rgb
                .get(i..i + 3)
                .map(<[u8]>::to_vec)
                .unwrap_or_default()
        };
        // The paper over the picture's top half; the picture under its clear half, white round the picture.
        assert_eq!(
            [at(360, 225), at(360, 258), at(100, 400), at(3, 400)],
            [vec![255; 3], vec![0, 200, 0], vec![255; 3], vec![0; 3]]
        );
        Ok(())
    }

    /// A 720x480 picture of `colour` in `x0..x1`, `y0..y1`, clear elsewhere.
    fn psd_fill(x0: u32, y0: u32, x1: u32, y1: u32, colour: [u8; 4]) -> Vec<u8> {
        let mut rgba = vec![0u8; 720 * 480 * 4];
        for y in y0..y1 {
            for x in x0..x1 {
                let i = ((y * 720 + x) * 4) as usize;
                if let Some(pixel) = rgba.get_mut(i..i + 4) {
                    pixel.copy_from_slice(&colour);
                }
            }
        }
        rgba
    }

    /// A raster layer of a test PSD.
    fn psd_raster(name: &str, rgba: Vec<u8>) -> disccraft_photo::PsdLayer {
        disccraft_photo::PsdLayer::Raster {
            name: name.to_owned(),
            rgba,
            visible: true,
        }
    }

    /// A group of a test PSD.
    fn psd_group(
        name: &str,
        children: Vec<disccraft_photo::PsdLayer>,
    ) -> disccraft_photo::PsdLayer {
        disccraft_photo::PsdLayer::Group {
            name: name.to_owned(),
            id: None,
            children,
        }
    }

    /// M6.407 (GitHub issue #13), Encore CS6 2026-11-22 (docs/encore-behavior.md 9.20): a pop-up menu made from a
    /// PSD without pages shows over the title its button sets (a gap between a button's pieces too stays clear), not
    /// its white Background or the other layers outside the buttons. It showed nothing but the highlights.
    #[test]
    fn a_psd_pop_up_shows_only_its_buttons_over_the_title() -> Result<(), Box<dyn Error>> {
        let dir = std::env::temp_dir().join(format!("disccraft-psd-popup-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("Pop.psd");
        write_menu_psd(
            &path,
            720,
            480,
            &[
                psd_raster("Background", psd_fill(0, 0, 720, 480, [255, 255, 255, 255])),
                psd_raster("Panel", psd_fill(0, 400, 720, 480, [255, 0, 0, 255])),
                psd_group(
                    "(+) Play",
                    vec![
                        psd_raster("left", psd_fill(300, 300, 340, 340, [0, 0, 255, 255])),
                        psd_raster("right", psd_fill(460, 300, 500, 340, [0, 0, 255, 255])),
                    ],
                ),
            ],
        )?;
        let mut session = Session::new();
        let imported = session.execute(
            "menu.import",
            &serde_json::json!({ "path": path.to_string_lossy(), "popup": true }),
        )?;
        let menu_id = value_u64(&imported, "menu")?;
        let menu = session.project.menu(MenuId(menu_id)).ok_or("menu")?.clone();
        assert!(menu.popup);
        // The title (magenta) under it.
        let frame: Vec<u8> = [255u8, 0, 255].repeat(720 * 480);
        let drawn =
            disccraft_menu::render_menu_over_picture(&session.project, &menu, &frame, 720, 480)?;
        let at = |x: usize, y: usize| {
            let i = (y * usize::from(drawn.width) + x) * 3;
            drawn.rgb.get(i..i + 3).map(<[u8]>::to_vec)
        };
        assert_eq!(at(20, 20), Some(vec![255, 0, 255]), "no Background");
        assert_eq!(at(20, 440), Some(vec![255, 0, 255]), "no Panel");
        assert_eq!(at(320, 320), Some(vec![0, 0, 255]), "the button's art");
        assert_eq!(
            at(400, 320),
            Some(vec![255, 0, 255]),
            "the gap in the button"
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M6.407 (GitHub issue #13): a motion video on a menu of PSD pages goes under every page that shows the same
    /// background (Encore's pages are one menu with one background); it went under the first page only. A page with
    /// a background of its own keeps it.
    #[test]
    fn a_motion_video_goes_under_every_page_of_a_psd_menu() -> Result<(), Box<dyn Error>> {
        use disccraft_project::MenuBackground;
        let dir =
            std::env::temp_dir().join(format!("disccraft-psd-pages-motion-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("Pages.psd");
        let button = |name: &str, x: u32| {
            psd_group(
                name,
                vec![psd_raster(
                    "art",
                    psd_fill(x, 300, x + 100, 340, [0, 0, 255, 255]),
                )],
            )
        };
        write_menu_psd(
            &path,
            720,
            480,
            &[
                psd_raster("Background", psd_fill(0, 0, 720, 480, [255, 255, 255, 255])),
                psd_group("(#) Two", vec![button("(+) B", 400)]),
                psd_group("(#) One", vec![button("(+) A", 100)]),
            ],
        )?;
        let mut session = Session::new();
        let imported = session.execute(
            "menu.import",
            &serde_json::json!({ "path": path.to_string_lossy() }),
        )?;
        let first = MenuId(value_u64(&imported, "menu")?);
        let psd = disccraft_project::AssetId(value_u64(&imported, "asset")?);
        let pages = session.project.menu_pages(first);
        assert_eq!(pages.len(), 2);
        let video = session.project.add_asset(&dir.join("loop.mp4"))?;
        // Set on the second page: the first follows.
        let second = pages.get(1).copied().ok_or("page")?;
        session.execute(
            "menu.setBackground",
            &serde_json::json!({"menu": second.0, "video": video.0, "seconds": 5}),
        )?;
        let motion = MenuBackground::Video {
            asset: video,
            seconds: 5,
            layers: Some(psd),
        };
        for page in &pages {
            assert_eq!(
                session.project.menu(*page).map(|menu| &menu.background),
                Some(&motion)
            );
        }
        // A page with a background of its own keeps it.
        if let Some(menu) = session.project.menu_mut(second) {
            menu.background = MenuBackground::Color {
                color: [16, 32, 48],
            };
        }
        session.execute(
            "menu.setBackground",
            &serde_json::json!({"menu": first.0, "asset": psd.0}),
        )?;
        assert_eq!(
            session.project.menu(first).map(|menu| &menu.background),
            Some(&MenuBackground::image(psd))
        );
        assert!(matches!(
            session.project.menu(second).map(|menu| &menu.background),
            Some(MenuBackground::Color { .. })
        ));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M6.401 (GitHub issue #13): a menu's PSD of another size than the frame (a 1920x1080 PSD in a PAL DVD
    /// project) keeps its size, its layers and its pages when the menu is written out (it was flattened into the
    /// frame); a button added since is scaled into it and comes back where it was.
    #[test]
    fn a_psd_of_another_size_keeps_its_size_and_layers() -> Result<(), Box<dyn Error>> {
        use disccraft_photo::PsdLayer;
        let dir = std::env::temp_dir().join(format!("disccraft-psd-size-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let (w, h) = (360u32, 240u32);
        let fill = |x0: u32, y0: u32, x1: u32, y1: u32, colour: [u8; 4]| {
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * w + x) * 4) as usize;
                    if let Some(pixel) = rgba.get_mut(i..i + 4) {
                        pixel.copy_from_slice(&colour);
                    }
                }
            }
            rgba
        };
        let raster = |name: &str, rgba: Vec<u8>| PsdLayer::Raster {
            name: name.to_owned(),
            rgba,
            visible: true,
        };
        let set = |name: &str, x: u32, y: u32| PsdLayer::Group {
            name: format!("(+) {name}"),
            id: None,
            children: vec![raster(
                "art",
                fill(x, y, x + 100, y + 20, [255, 255, 255, 255]),
            )],
        };
        let path = dir.join("Small.psd");
        write_menu_psd(
            &path,
            w,
            h,
            &[
                raster("背景", fill(0, 0, w, h, [0, 0, 120, 255])),
                raster("layer copy", fill(10, 10, 60, 60, [200, 0, 0, 255])),
                set("Play", 50, 150),
                PsdLayer::Group {
                    name: "(#) Two".to_owned(),
                    id: None,
                    children: vec![set("Back", 50, 200)],
                },
            ],
        )?;
        let mut session = Session::new();
        let imported = session.execute(
            "menu.import",
            &serde_json::json!({ "path": path.to_string_lossy() }),
        )?;
        let root = MenuId(value_u64(&imported, "menu")?);
        assert_eq!(session.project.menu_pages(root).len(), 2);
        session.execute(
            "menu.addButton",
            &serde_json::json!({"menu": root.0, "label": "New",
                "rect": {"x": 400, "y": 300, "w": 200, "h": 40}}),
        )?;
        let written = dir.join("written.psd");
        let menu = session.project.menu(root).ok_or("menu")?.clone();
        disccraft_menu::export_menu_psd(&session.project, &menu, None, &written)?;
        let image = disccraft_photo::load_image(&written)?;
        assert_eq!((image.width, image.height), (w, h));
        let tree = disccraft_photo::psd_layer_tree(&written)?;
        let names: Vec<&str> = tree.iter().map(|node| node.name.as_str()).collect();
        assert_eq!(
            names,
            ["(+) New", "(#) Two", "(+) Play", "layer copy", "背景"]
        );

        session.execute(
            "menu.applyPsd",
            &serde_json::json!({"menu": root.0, "path": written.to_string_lossy()}),
        )?;
        let menu = session.project.menu(root).ok_or("menu")?;
        let added = menu
            .buttons
            .iter()
            .find(|button| button.name == "New")
            .ok_or("the new button")?;
        let near = |a: u16, b: u16| a.abs_diff(b) <= 4;
        assert!(
            near(added.rect.x, 400)
                && near(added.rect.y, 300)
                && near(added.rect.w, 200)
                && near(added.rect.h, 40),
            "{:?}",
            added.rect
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn a_library_menu_replaces_the_design_and_keeps_the_links() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let menu_id = value_u64(&session.execute("menu.create", &obj(&[]))?, "menu")?;
        session.execute(
            "menu.addButton",
            &obj(&[
                ("menu", Value::from(menu_id)),
                ("label", Value::String("Play".to_string())),
                ("target", Value::String("stop".to_string())),
            ]),
        )?;
        session.execute(
            "menu.addText",
            &serde_json::json!({"menu": menu_id, "text": "Title", "x": 10, "y": 10}),
        )?;
        let replace = |preset: &str| {
            obj(&[
                ("menu", Value::from(menu_id)),
                ("preset", Value::String(preset.to_owned())),
            ])
        };
        session.execute("menu.replace", &replace("menu.bottom-bar"))?;
        let preset = disccraft_project::library_item("menu.bottom-bar").ok_or("no preset")?;
        let menu = session
            .project
            .menu(MenuId(menu_id))
            .ok_or("missing menu")?;
        assert_eq!(menu.buttons.len(), preset.buttons.len().max(1));
        let first = menu.buttons.first().ok_or("no button")?;
        assert_eq!(first.link, Link::Stop);
        assert_eq!(first.label, "Play");
        assert!(menu.texts.is_empty());
        assert!(
            session
                .execute("menu.replace", &replace("button.wide"))
                .is_err()
        );

        session.undo()?;
        let menu = session
            .project
            .menu(MenuId(menu_id))
            .ok_or("missing menu")?;
        assert_eq!(menu.buttons.len(), 1);
        assert_eq!(menu.texts.len(), 1);
        Ok(())
    }

    /// M10.27 (Encore's `(#)` page groups, GitHub issue #13): a PSD with page groups becomes a menu of pages. The top
    /// level's buttons are the first page's, each group's (the lowest first) its own page's, every page shows the
    /// PSD by its page; drawn, a page has the shared layers and its own, not the other pages'. A page added later
    /// shows only the shared layers.
    #[test]
    fn a_psds_page_groups_become_the_menus_pages() -> Result<(), Box<dyn Error>> {
        use disccraft_photo::PsdLayer;
        let dir =
            std::env::temp_dir().join(format!("disccraft-import-pages-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let (w, h) = (720u32, 480u32);
        let fill = |x0: u32, y0: u32, x1: u32, y1: u32, colour: [u8; 4]| {
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * w + x) * 4) as usize;
                    rgba[i..i + 4].copy_from_slice(&colour);
                }
            }
            rgba
        };
        let raster = |name: &str, rgba: Vec<u8>| PsdLayer::Raster {
            name: name.to_owned(),
            rgba,
            visible: true,
        };
        let button = |name: &str, x: u32, y: u32| PsdLayer::Group {
            name: format!("(+) {name}"),
            id: None,
            children: vec![raster(
                "text",
                fill(x, y, x + 200, y + 40, [255, 255, 255, 255]),
            )],
        };
        let path = dir.join("Paged.psd");
        write_menu_psd(
            &path,
            w,
            h,
            &[
                raster("背景", fill(0, 0, w, h, [0, 0, 120, 255])),
                button("Play", 100, 300),
                button("Next", 400, 300),
                PsdLayer::Group {
                    name: "(#) Episodes".to_owned(),
                    id: None,
                    children: vec![
                        raster("art", fill(500, 40, 600, 100, [255, 0, 0, 255])),
                        button("Episode 1", 100, 380),
                        button("Back", 400, 380),
                        button("Episode 2", 100, 200),
                    ],
                },
            ],
        )?;
        let path_text = path.to_string_lossy().into_owned();
        let mut session = Session::new();
        let imported = session.execute("menu.import", &serde_json::json!({ "path": path_text }))?;
        let first = MenuId(value_u64(&imported, "menu")?);
        let pages = session.project.menu_pages(first);
        assert_eq!(pages.len(), 2);
        let second = *pages.get(1).ok_or("missing page")?;
        let names = |project: &disccraft_project::Project, id: MenuId| -> Vec<String> {
            project
                .menu(id)
                .map(|menu| {
                    menu.buttons
                        .iter()
                        .map(|button| button.name.clone())
                        .collect()
                })
                .unwrap_or_default()
        };
        assert_eq!(names(&session.project, first), ["Play", "Next"]);
        assert_eq!(
            names(&session.project, second),
            ["Episode 1", "Back", "Episode 2"]
        );
        let page_of = |project: &disccraft_project::Project, id: MenuId| {
            project.menu(id).and_then(|menu| menu.psd_page)
        };
        assert_eq!(
            (
                page_of(&session.project, first),
                page_of(&session.project, second)
            ),
            (Some(0), Some(1))
        );
        let second_menu = session.project.menu(second).ok_or("missing page")?;
        assert_eq!(
            second_menu.background,
            session
                .project
                .menu(first)
                .ok_or("missing menu")?
                .background
        );

        // Drawn: the shared background everywhere, each page's own buttons only on it (not the page's other art,
        // as on Encore's Blu-ray pages).
        let at = |project: &disccraft_project::Project,
                  menu: MenuId,
                  x: usize,
                  y: usize|
         -> Result<[u8; 3], Box<dyn Error>> {
            let menu = project.menu(menu).ok_or("missing menu")?;
            let drawn = disccraft_menu::render_menu(project, menu)?;
            let i = (y * usize::from(drawn.width) + x) * 3;
            Ok([drawn.rgb[i], drawn.rgb[i + 1], drawn.rgb[i + 2]])
        };
        let white = |colour: [u8; 3]| colour.iter().all(|value| *value > 200);
        assert!(
            white(at(&session.project, first, 150, 310)?),
            "Play on the first page"
        );
        assert!(
            !white(at(&session.project, first, 150, 390)?),
            "Episode 1 not on the first page"
        );
        assert!(
            white(at(&session.project, second, 150, 390)?),
            "Episode 1 on the second page"
        );
        assert!(
            !white(at(&session.project, second, 150, 310)?),
            "Play not on the second page"
        );
        assert!(
            at(&session.project, second, 550, 70)?[0] < 50,
            "no art of the page's own but its buttons"
        );
        assert!(
            at(&session.project, first, 550, 70)?[0] < 50,
            "no page art on the first page"
        );
        assert!(
            at(&session.project, first, 20, 20)?[2] > 100,
            "the shared background"
        );

        // The issue's form: no buttons at the top level, two page groups: they are the two pages.
        let bare = dir.join("Bare.psd");
        write_menu_psd(
            &bare,
            w,
            h,
            &[
                raster("背景", fill(0, 0, w, h, [0, 60, 0, 255])),
                PsdLayer::Group {
                    name: "(#) Main Page".to_owned(),
                    id: None,
                    children: vec![button("Play", 100, 300), button("Episodes", 400, 300)],
                },
                PsdLayer::Group {
                    name: "(#) Episodes Page".to_owned(),
                    id: None,
                    children: vec![button("Episode 1", 100, 380), button("Back", 400, 380)],
                },
            ],
        )?;
        let imported = session.execute(
            "menu.import",
            &serde_json::json!({ "path": bare.to_string_lossy() }),
        )?;
        let main = MenuId(value_u64(&imported, "menu")?);
        let bare_pages = session.project.menu_pages(main);
        assert_eq!(bare_pages.len(), 2);
        let episodes = *bare_pages.get(1).ok_or("missing page")?;
        assert_eq!(names(&session.project, main), ["Play", "Episodes"]);
        assert_eq!(names(&session.project, episodes), ["Episode 1", "Back"]);
        assert_eq!(
            (
                page_of(&session.project, main),
                page_of(&session.project, episodes)
            ),
            (Some(1), Some(2))
        );

        // A page added later: the shared layers only.
        let added = session.project.add_menu_page(first)?;
        if let Some(menu) = session.project.menu_mut(added) {
            menu.buttons.clear();
        }
        session.project.add_button(
            added,
            "Go".to_owned(),
            None,
            disccraft_project::Link::NotSet,
        )?;
        assert_eq!(
            page_of(&session.project, added),
            Some(disccraft_project::NO_PSD_PAGE)
        );
        assert!(
            !white(at(&session.project, added, 150, 310)?)
                && !white(at(&session.project, added, 150, 390)?)
        );
        assert!(at(&session.project, added, 550, 70)?[0] < 50);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// The button sets of a chapter index Encore writes come in with their kinds (Encore routes `(+>)` / `(+<)` as
    /// next / previous buttons, GitHub issue #13); applying the PSD again keeps a kind set by hand on a `(+)`.
    #[test]
    fn a_psds_chapter_index_buttons_keep_their_kinds() -> Result<(), Box<dyn Error>> {
        use disccraft_photo::PsdLayer;
        use disccraft_project::ButtonKind;
        let dir =
            std::env::temp_dir().join(format!("disccraft-import-kinds-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let (w, h) = (720u32, 480u32);
        let button = |name: &str, x: u32| {
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            for y in 300..340 {
                for x in x..x + 100 {
                    let i = ((y * w + x) * 4) as usize;
                    rgba[i..i + 4].copy_from_slice(&[255, 255, 255, 255]);
                }
            }
            PsdLayer::Group {
                name: name.to_owned(),
                id: None,
                children: vec![PsdLayer::Raster {
                    name: "art".to_owned(),
                    rgba,
                    visible: true,
                }],
            }
        };
        let path = dir.join("Index.psd");
        write_menu_psd(
            &path,
            w,
            h,
            &[
                button("(+) Play", 20),
                button("(+#) Chapter 1", 140),
                button("(+>) next", 260),
                button("(+<) Previous", 380),
            ],
        )?;
        let path_text = path.to_string_lossy().into_owned();
        let mut session = Session::new();
        let imported = session.execute("menu.import", &serde_json::json!({ "path": path_text }))?;
        let menu = MenuId(value_u64(&imported, "menu")?);
        let kinds = |session: &Session| -> Vec<ButtonKind> {
            session
                .project
                .menu(menu)
                .map(|menu| menu.buttons.iter().map(|button| button.kind).collect())
                .unwrap_or_default()
        };
        assert_eq!(
            kinds(&session),
            [
                ButtonKind::Normal,
                ButtonKind::Chapter,
                ButtonKind::Next,
                ButtonKind::Previous
            ]
        );
        if let Some(play) = session
            .project
            .menu_mut(menu)
            .and_then(|menu| menu.buttons.first_mut())
        {
            play.kind = ButtonKind::Main;
        }
        session.execute(
            "menu.applyPsd",
            &serde_json::json!({ "menu": menu.0, "path": path_text }),
        )?;
        assert_eq!(kinds(&session).first(), Some(&ButtonKind::Main));
        assert_eq!(kinds(&session).get(2), Some(&ButtonKind::Next));
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M6.517: a PSD's button set is drawn where its button is, as Encore moves and scales a button set's layers with
    /// the button: moved or resized, its video frame and its text go with it (they stayed where the PSD had them,
    /// the video frame away from the video, GitHub reporter's test).
    /// A menu imported from a 720x480 PSD with one button set, "(+) Chapter 1" (layer id 10): a grey `(%)` video
    /// frame at (100, 80)-(300, 200) and a white text at (120, 210)-(280, 240) over a dark blue background.
    fn menu_of_one_psd_set(dir: &std::path::Path) -> Result<(Session, MenuId), Box<dyn Error>> {
        use disccraft_photo::PsdLayer;
        std::fs::create_dir_all(dir)?;
        let (w, h) = (720u32, 480u32);
        let filled = |x0: u32, y0: u32, x1: u32, y1: u32, color: [u8; 4]| {
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * w + x) * 4) as usize;
                    rgba[i..i + 4].copy_from_slice(&color);
                }
            }
            rgba
        };
        let path = dir.join("Sets.psd");
        write_menu_psd(
            &path,
            w,
            h,
            &[
                PsdLayer::Raster {
                    name: "Background".to_owned(),
                    rgba: [20, 20, 60, 255].repeat((w * h) as usize),
                    visible: true,
                },
                PsdLayer::Group {
                    name: "(+) Chapter 1".to_owned(),
                    id: Some(10),
                    children: vec![
                        PsdLayer::Raster {
                            name: "(%) video".to_owned(),
                            rgba: filled(100, 80, 300, 200, [128, 128, 128, 255]),
                            visible: true,
                        },
                        PsdLayer::Raster {
                            name: "Chapter 1".to_owned(),
                            rgba: filled(120, 210, 280, 240, [240, 240, 240, 255]),
                            visible: true,
                        },
                    ],
                },
            ],
        )?;
        let mut session = Session::new();
        let imported = session.execute(
            "menu.import",
            &serde_json::json!({ "path": path.to_string_lossy() }),
        )?;
        let menu = MenuId(value_u64(&imported, "menu")?);
        Ok((session, menu))
    }

    /// The colour of the frame pixel (`x`, `y`) of the menu as it is drawn.
    fn drawn_pixel(
        session: &Session,
        menu: MenuId,
        x: usize,
        y: usize,
    ) -> Result<[u8; 3], Box<dyn Error>> {
        let drawn = disccraft_menu::render_menu(
            &session.project,
            session.project.menu(menu).ok_or("menu")?,
        )?;
        let i = (y * usize::from(drawn.width) + x) * 3;
        Ok([drawn.rgb[i], drawn.rgb[i + 1], drawn.rgb[i + 2]])
    }

    /// M6.536: a PSD's layers above its button sets (a shade over the lower part of the menu) are drawn over the
    /// buttons, not under them, and a button set inside an ordinary group leaves nothing behind when its button moves
    /// (the group's picture still had it).
    #[test]
    fn a_psd_shade_over_the_buttons_stays_over_them() -> Result<(), Box<dyn Error>> {
        use disccraft_photo::PsdLayer;
        let dir = std::env::temp_dir().join(format!("disccraft-set-over-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let (w, h) = (720u32, 480u32);
        let filled = |x0: u32, y0: u32, x1: u32, y1: u32, color: [u8; 4]| {
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * w + x) * 4) as usize;
                    rgba[i..i + 4].copy_from_slice(&color);
                }
            }
            rgba
        };
        let path = dir.join("Shade.psd");
        write_menu_psd(
            &path,
            w,
            h,
            &[
                PsdLayer::Raster {
                    name: "Background".to_owned(),
                    rgba: [20, 20, 60, 255].repeat((w * h) as usize),
                    visible: true,
                },
                PsdLayer::Group {
                    name: "MAIN".to_owned(),
                    id: None,
                    children: vec![PsdLayer::Group {
                        name: "(+) Play".to_owned(),
                        id: Some(10),
                        children: vec![PsdLayer::Raster {
                            name: "Play".to_owned(),
                            rgba: filled(120, 210, 280, 240, [240, 240, 240, 255]),
                            visible: true,
                        }],
                    }],
                },
                PsdLayer::Raster {
                    name: "Shade".to_owned(),
                    rgba: filled(0, 200, w, 260, [0, 0, 0, 128]),
                    visible: true,
                },
            ],
        )?;
        let mut session = Session::new();
        let imported = session.execute(
            "menu.import",
            &serde_json::json!({ "path": path.to_string_lossy() }),
        )?;
        let menu = MenuId(value_u64(&imported, "menu")?);
        let at = |session: &Session, x: usize, y: usize| drawn_pixel(session, menu, x, y);
        let shaded_white = |c: [u8; 3]| c.iter().all(|v| (90..=150).contains(v));
        let shaded_background = |c: [u8; 3]| c[0] < 20 && c[2] < 45;
        assert!(
            shaded_white(at(&session, 200, 225)?),
            "the shade over the button: {:?}",
            at(&session, 200, 225)?
        );

        let rect = session.project.menu(menu).ok_or("menu")?.buttons[0].rect;
        session.execute(
            "button.setRect",
            &serde_json::json!({"menu": menu.0, "button": 0,
                "rect": {"x": rect.x + 300, "y": rect.y, "w": rect.w, "h": rect.h}}),
        )?;
        assert!(
            shaded_white(at(&session, 500, 225)?),
            "the moved button under the shade: {:?}",
            at(&session, 500, 225)?
        );
        assert!(
            shaded_background(at(&session, 200, 225)?),
            "nothing left where the button was: {:?}",
            at(&session, 200, 225)?
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M6.535: a PSD button set turned with its button. Half a turn takes the text above the frame; a quarter turn
    /// clockwise lays the text down the button's left side (the set stayed upright while its highlight turned).
    #[test]
    fn a_psd_button_set_turns_with_the_button() -> Result<(), Box<dyn Error>> {
        let dir = std::env::temp_dir().join(format!("disccraft-set-turns-{}", std::process::id()));
        let (mut session, menu) = menu_of_one_psd_set(&dir)?;
        let at = |session: &Session, x: usize, y: usize| drawn_pixel(session, menu, x, y);
        let grey = |c: [u8; 3]| c.iter().all(|v| (100..=160).contains(v));
        let white = |c: [u8; 3]| c.iter().all(|v| *v > 200);
        assert!(grey(at(&session, 200, 95)?) && white(at(&session, 200, 225)?));

        session.execute(
            "menu.setAngle",
            &serde_json::json!({"menu": menu.0, "buttons": [0], "degrees": 180}),
        )?;
        assert!(white(at(&session, 200, 95)?), "the text turned to the top");
        assert!(
            grey(at(&session, 200, 225)?),
            "the frame turned to the bottom"
        );

        session.execute(
            "menu.setAngle",
            &serde_json::json!({"menu": menu.0, "buttons": [0], "degrees": 0}),
        )?;
        session.execute(
            "menu.orient",
            &serde_json::json!({"menu": menu.0, "buttons": [0], "rotate": 90}),
        )?;
        let button = &session.project.menu(menu).ok_or("menu")?.buttons[0];
        assert!(
            button.rect.h > button.rect.w,
            "the button stands: {:?}",
            button.rect
        );
        assert!(
            white(at(&session, 135, 160)?),
            "the text down the left side"
        );
        assert!(grey(at(&session, 230, 160)?), "the frame on the right");
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn a_psd_button_sets_layers_move_and_scale_with_the_button() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("set-moves")?;
        let (mut session, menu) = menu_of_one_psd_set(&dir)?;
        let at = |session: &Session, x: usize, y: usize| drawn_pixel(session, menu, x, y);
        let grey = |c: [u8; 3]| c.iter().all(|v| (100..=160).contains(v));
        let white = |c: [u8; 3]| c.iter().all(|v| *v > 200);
        let background = |c: [u8; 3]| c[2] > c[0] + 20 && c[0] < 60;
        assert!(
            grey(at(&session, 200, 140)?) && white(at(&session, 200, 225)?),
            "as the PSD has it"
        );

        // Moved 300 pixels to the right in DiscCraft: the frame and the text with it, nothing left behind.
        let rect = session.project.menu(menu).ok_or("menu")?.buttons[0].rect;
        session.execute(
            "button.setRect",
            &serde_json::json!({"menu": menu.0, "button": 0,
                "rect": {"x": rect.x + 300, "y": rect.y, "w": rect.w, "h": rect.h}}),
        )?;
        assert!(
            grey(at(&session, 500, 140)?),
            "the frame moved with the button"
        );
        assert!(
            white(at(&session, 500, 225)?),
            "the text moved with the button"
        );
        assert!(
            background(at(&session, 200, 140)?),
            "nothing left where the frame was"
        );
        assert!(
            background(at(&session, 200, 225)?),
            "nothing left where the text was"
        );

        // Made half as large again: the frame grows with it and is where the button's video goes.
        session.execute(
            "button.setRect",
            &serde_json::json!({"menu": menu.0, "button": 0,
                "rect": {"x": rect.x + 300, "y": rect.y, "w": rect.w * 3 / 2, "h": rect.h * 3 / 2}}),
        )?;
        let button = &session.project.menu(menu).ok_or("menu")?.buttons[0];
        let frame = button.thumbnail_placed().ok_or("no frame")?;
        assert!(frame.w >= 290, "the frame scaled: {frame:?}");
        let (cx, cy) = (
            usize::from(frame.x + frame.w - 10),
            usize::from(frame.y + frame.h - 10),
        );
        assert!(
            grey(at(&session, cx, cy)?),
            "the scaled frame reaches its new corner"
        );
        Ok(())
    }

    /// M6.589: a PSD button moved and resized in DiscCraft is there in the PSD written for PhotoCraft, so the PSD
    /// taken in again (as saved by PhotoCraft) keeps it there; it went back to where the PSD first had it.
    #[test]
    fn a_moved_psd_button_stays_moved_through_photocraft() -> Result<(), Box<dyn Error>> {
        let dir = std::env::temp_dir().join(format!("disccraft-set-trip-{}", std::process::id()));
        let (mut session, menu) = menu_of_one_psd_set(&dir)?;
        let rect = session.project.menu(menu).ok_or("menu")?.buttons[0].rect;
        let wanted = disccraft_project::Rect {
            x: rect.x + 300,
            y: rect.y + 40,
            w: rect.w * 3 / 2,
            h: rect.h * 3 / 2,
        };
        session.execute(
            "button.setRect",
            &serde_json::json!({"menu": menu.0, "button": 0,
                "rect": {"x": wanted.x, "y": wanted.y, "w": wanted.w, "h": wanted.h}}),
        )?;
        let frame_before = session.project.menu(menu).ok_or("menu")?.buttons[0]
            .thumbnail_placed()
            .ok_or("no frame")?;
        let shown = |session: &Session| -> Result<Vec<[u8; 3]>, Box<dyn Error>> {
            [(520, 160), (560, 300), (200, 140)]
                .iter()
                .map(|(x, y)| drawn_pixel(session, menu, *x, *y))
                .collect()
        };
        let before = shown(&session)?;

        let written = dir.join("For PhotoCraft.psd");
        let page = session.project.menu(menu).ok_or("menu")?.clone();
        disccraft_menu::export_menu_psd(&session.project, &page, None, &written)?;
        session.execute(
            "menu.applyPsd",
            &serde_json::json!({ "menu": menu.0, "path": written.to_string_lossy() }),
        )?;
        let button = &session.project.menu(menu).ok_or("menu")?.buttons[0];
        let near = |a: u16, b: u16| a.abs_diff(b) <= 2;
        assert!(
            near(button.rect.x, wanted.x)
                && near(button.rect.y, wanted.y)
                && near(button.rect.w, wanted.w)
                && near(button.rect.h, wanted.h),
            "{:?} for {wanted:?}",
            button.rect
        );
        let frame = button.thumbnail_placed().ok_or("no frame")?;
        assert!(
            near(frame.x, frame_before.x)
                && near(frame.y, frame_before.y)
                && near(frame.w, frame_before.w)
                && near(frame.h, frame_before.h),
            "{frame:?} for {frame_before:?}"
        );
        // Drawn as before: the frame and the text at the new place, nothing at the old one.
        let after = shown(&session)?;
        for (a, b) in after.iter().zip(&before) {
            assert!(
                a.iter().zip(b).all(|(x, y)| x.abs_diff(*y) <= 24),
                "{after:?} for {before:?}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M6.592: a PSD button turned or mirrored in DiscCraft (a quarter turn; a mirror and a free angle; half a turn and
    /// a free angle the other way) is turned in the PSD written for PhotoCraft too: taken in again, the button is no
    /// longer turned by DiscCraft (the PSD's layers are) and the menu looks as it did (the PSD had the set upright, so
    /// PhotoCraft showed it so).
    #[test]
    fn a_turned_psd_button_stays_turned_through_photocraft() -> Result<(), Box<dyn Error>> {
        let turns: [&[(&str, Value)]; 3] = [
            &[("menu.orient", serde_json::json!({"rotate": 90}))],
            &[
                ("menu.orient", serde_json::json!({"flip": "horizontal"})),
                ("menu.setAngle", serde_json::json!({"degrees": 20})),
            ],
            &[
                ("menu.orient", serde_json::json!({"rotate": 180})),
                ("menu.setAngle", serde_json::json!({"degrees": -15})),
            ],
        ];
        for (at, steps) in turns.iter().enumerate() {
            let dir = std::env::temp_dir()
                .join(format!("disccraft-set-turn-{}-{at}", std::process::id()));
            let (mut session, menu) = menu_of_one_psd_set(&dir)?;
            for (command, extra) in *steps {
                let mut params = serde_json::json!({"menu": menu.0, "buttons": [0]});
                if let (Some(params), Some(extra)) = (params.as_object_mut(), extra.as_object()) {
                    params.extend(extra.clone());
                }
                session.execute(command, &params)?;
            }
            let drawn = |session: &Session| -> Result<Vec<u8>, Box<dyn Error>> {
                Ok(disccraft_menu::render_menu(
                    &session.project,
                    session.project.menu(menu).ok_or("menu")?,
                )?
                .rgb)
            };
            let before = drawn(&session)?;
            let page = session.project.menu(menu).ok_or("menu")?.clone();
            assert!(
                !disccraft_menu::document_shows_menu(&session.project, &page),
                "{steps:?}: the PSD as it is shows the set upright"
            );
            let written = dir.join("For PhotoCraft.psd");
            disccraft_menu::export_menu_psd(&session.project, &page, None, &written)?;
            session.execute(
                "menu.applyPsd",
                &serde_json::json!({ "menu": menu.0, "path": written.to_string_lossy() }),
            )?;
            let button = &session.project.menu(menu).ok_or("menu")?.buttons[0];
            assert!(button.orientation.is_identity(), "{steps:?}");
            // Drawn as before, from the PSD's own (turned) layers: all but a few edge pixels the same.
            let after = drawn(&session)?;
            let differing = after
                .as_chunks::<3>()
                .0
                .iter()
                .zip(before.as_chunks::<3>().0)
                .filter(|(a, b)| a.iter().zip(b.iter()).any(|(x, y)| x.abs_diff(*y) > 40))
                .count();
            let pixels = before.len() / 3;
            assert!(
                differing * 200 < pixels,
                "{steps:?}: {differing} of {pixels} pixels differ"
            );
            let _ = std::fs::remove_dir_all(&dir);
        }
        Ok(())
    }

    /// M6.589: a menu's PSD is opened in PhotoCraft as it is only while it shows the menu: a button moved, a
    /// graphic or a text added since, and it is written out instead (a graphic was lost: the PSD opened as it was
    /// did not have it, and the menu taken in again let the PSD show its graphics).
    #[test]
    fn a_psd_is_opened_as_it_is_only_while_it_shows_the_menu() -> Result<(), Box<dyn Error>> {
        let shows = |session: &Session, menu: MenuId| -> Result<bool, Box<dyn Error>> {
            let page = session.project.menu(menu).ok_or("menu")?;
            Ok(disccraft_menu::document_shows_menu(&session.project, page))
        };
        let dir = std::env::temp_dir().join(format!("disccraft-set-shows-{}", std::process::id()));
        let (mut session, menu) = menu_of_one_psd_set(&dir)?;
        assert!(shows(&session, menu)?, "as it was made");
        let rect = session.project.menu(menu).ok_or("menu")?.buttons[0].rect;
        session.execute(
            "button.setRect",
            &serde_json::json!({"menu": menu.0, "button": 0,
                "rect": {"x": rect.x + 10, "y": rect.y, "w": rect.w, "h": rect.h}}),
        )?;
        assert!(!shows(&session, menu)?, "a button moved");
        session.execute(
            "button.setRect",
            &serde_json::json!({"menu": menu.0, "button": 0,
                "rect": {"x": rect.x, "y": rect.y, "w": rect.w, "h": rect.h}}),
        )?;
        assert!(shows(&session, menu)?, "moved back");
        session.execute(
            "menu.addShape",
            &serde_json::json!({ "menu": menu.0, "shape": "rectangle", "x": 10, "y": 10, "w": 40, "h": 40 }),
        )?;
        assert!(!shows(&session, menu)?, "a graphic added");
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M6.579: a PSD button copied and pasted draws its set at its own place too, and the button it was copied
    /// from keeps its own.
    #[test]
    fn a_pasted_psd_button_draws_its_set() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("set-pasted")?;
        let (mut session, menu) = menu_of_one_psd_set(&dir)?;
        let at = |session: &Session, x: usize, y: usize| drawn_pixel(session, menu, x, y);
        let grey = |c: [u8; 3]| c.iter().all(|v| (100..=160).contains(v));
        let white = |c: [u8; 3]| c.iter().all(|v| *v > 200);
        let background = |c: [u8; 3]| c[2] > c[0] + 20 && c[0] < 60;
        assert!(background(at(&session, 500, 140)?), "nothing there yet");
        let original = session.project.menu(menu).ok_or("menu")?.buttons[0].clone();
        assert!(original.psd_layer.is_some(), "the PSD's set has an id");
        let rect = original.rect;
        session.execute(
            "menu.pasteButtons",
            &serde_json::json!({"menu": menu.0, "buttons": [{
                "label": original.label,
                "rect": {"x": rect.x + 300, "y": rect.y, "w": rect.w, "h": rect.h},
                "button": serde_json::to_value(&original)?,
            }]}),
        )?;
        assert!(grey(at(&session, 500, 140)?), "the copy's frame");
        assert!(white(at(&session, 500, 225)?), "the copy's text");
        assert!(grey(at(&session, 200, 140)?), "the original's frame stays");
        assert!(white(at(&session, 200, 225)?), "the original's text stays");
        Ok(())
    }

    /// A menu imported from a 720x480 PSD with three button sets over a dark blue background: "(+) One" red at
    /// (100, 100)-(300, 160) (layer id 11), "(+) Two" green at (420, 100)-(620, 160) (12), "(+) Three" blue at
    /// (100, 300)-(300, 360) (13), each with a hidden `(=1)` highlight under it.
    fn menu_of_three_psd_sets(dir: &std::path::Path) -> Result<(Session, MenuId), Box<dyn Error>> {
        use disccraft_photo::PsdLayer;
        let set = |name: &str, id: u32, (x, y): (u32, u32), colour: [u8; 4]| PsdLayer::Group {
            name: format!("(+) {name}"),
            id: Some(id),
            children: vec![
                psd_raster("art", psd_fill(x, y, x + 200, y + 60, colour)),
                PsdLayer::Raster {
                    name: "(=1) hl".to_owned(),
                    rgba: psd_fill(x, y + 64, x + 200, y + 70, [255, 255, 255, 255]),
                    visible: false,
                },
            ],
        };
        let path = dir.join("Three.psd");
        write_menu_psd(
            &path,
            720,
            480,
            &[
                psd_raster("Background", psd_fill(0, 0, 720, 480, [20, 30, 60, 255])),
                set("One", 11, (100, 100), [220, 40, 40, 255]),
                set("Two", 12, (420, 100), [40, 200, 40, 255]),
                set("Three", 13, (100, 300), [60, 90, 240, 255]),
            ],
        )?;
        let mut session = Session::new();
        let imported = session.execute(
            "menu.import",
            &serde_json::json!({ "path": path.to_string_lossy() }),
        )?;
        Ok((session, MenuId(value_u64(&imported, "menu")?)))
    }

    /// Which of [`menu_of_three_psd_sets`]'s pictures the menu shows: red, green, blue.
    fn three_sets_shown(session: &Session, menu: MenuId) -> Result<[bool; 3], Box<dyn Error>> {
        let red = drawn_pixel(session, menu, 200, 130)?;
        let green = drawn_pixel(session, menu, 520, 130)?;
        let blue = drawn_pixel(session, menu, 200, 330)?;
        Ok([red[0] > 150, green[1] > 150, blue[2] > 150 && blue[0] < 150])
    }

    /// M6.1254, Encore CS6 2026-12-16 (docs/encore-behavior.md 9.43): Delete takes a PSD button's picture away with
    /// it, Convert to Object keeps it, Undo brings it back, and the menu's PSD is written without the deleted set. The
    /// deleted button's text and graphics stayed on the menu, only its highlight and link went (a 24-button menu split
    /// in two by deleting a column of each copy showed all 24 labels on both).
    #[test]
    fn a_deleted_psd_button_takes_its_picture_with_it() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("set-deleted")?;
        let (mut session, menu) = menu_of_three_psd_sets(&dir)?;
        assert_eq!(three_sets_shown(&session, menu)?, [true, true, true]);
        let shows = |session: &Session| -> Result<bool, Box<dyn Error>> {
            let page = session.project.menu(menu).ok_or("menu")?;
            Ok(disccraft_menu::document_shows_menu(&session.project, page))
        };
        assert!(shows(&session)?, "as it was made");

        session.execute(
            "menu.removeButtons",
            &serde_json::json!({"menu": menu.0, "buttons": [1]}),
        )?;
        assert_eq!(
            three_sets_shown(&session, menu)?,
            [true, false, true],
            "Two's picture went with it"
        );
        assert!(!shows(&session)?, "its PSD still has the set");

        // Written out, the PSD has no set for it (Encore's copy of the PSD lost it too), and taken in again, the menu
        // has two buttons and nothing more to leave out.
        let written = dir.join("written.psd");
        let page = session.project.menu(menu).ok_or("menu")?.clone();
        disccraft_menu::export_menu_psd(&session.project, &page, None, &written)?;
        let names: Vec<String> = disccraft_photo::psd_layer_tree(&written)?
            .into_iter()
            .map(|node| node.name)
            .collect();
        assert_eq!(names, ["(+) Three", "(+) One", "Background"]);

        // Undo brings the button and its picture back.
        session.undo()?;
        assert_eq!(three_sets_shown(&session, menu)?, [true, true, true]);
        assert_eq!(session.project.menu(menu).ok_or("menu")?.buttons.len(), 3);
        assert!(shows(&session)?, "undone");

        // Convert to Object keeps the picture; Delete of one button with menu.removeButton takes it.
        session.execute(
            "menu.convertToObject",
            &serde_json::json!({"menu": menu.0, "button": 2}),
        )?;
        assert_eq!(three_sets_shown(&session, menu)?, [true, true, true]);
        session.execute(
            "menu.removeButton",
            &serde_json::json!({"menu": menu.0, "button": 0}),
        )?;
        assert_eq!(three_sets_shown(&session, menu)?, [false, true, true]);

        // The edited PSD taken in: its sets are the menu's buttons, and nothing is left out of it.
        session.undo()?;
        session.undo()?;
        session.execute(
            "menu.removeButtons",
            &serde_json::json!({"menu": menu.0, "buttons": [1]}),
        )?;
        session.execute(
            "menu.applyPsd",
            &serde_json::json!({"menu": menu.0, "path": written.to_string_lossy()}),
        )?;
        let taken = session.project.menu(menu).ok_or("menu")?;
        assert_eq!(taken.buttons.len(), 2);
        assert!(taken.deleted_psd_sets.is_empty());
        assert_eq!(three_sets_shown(&session, menu)?, [true, false, true]);
        Ok(())
    }

    /// M6.1254: a menu's copy (Edit ▸ Duplicate) leaves out the sets the menu left out, and a button deleted in the
    /// copy keeps its picture on the menu it was copied from (Encore CS6 2026-12-16).
    #[test]
    fn a_menus_copy_has_its_own_deleted_psd_buttons() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("set-deleted-copy")?;
        let (mut session, menu) = menu_of_three_psd_sets(&dir)?;
        session.execute(
            "menu.removeButtons",
            &serde_json::json!({"menu": menu.0, "buttons": [0]}),
        )?;
        let made = session.execute(
            "project.duplicate",
            &serde_json::json!({"kind": "menu", "id": menu.0}),
        )?;
        let copy = MenuId(value_u64(&made, "id")?);
        assert_ne!(copy, menu);
        assert_eq!(three_sets_shown(&session, copy)?, [false, true, true]);
        // Two goes from the copy (the button 0 of its two).
        session.execute(
            "menu.removeButtons",
            &serde_json::json!({"menu": copy.0, "buttons": [0]}),
        )?;
        assert_eq!(three_sets_shown(&session, copy)?, [false, false, true]);
        assert_eq!(three_sets_shown(&session, menu)?, [false, true, true]);
        Ok(())
    }

    /// M6.1254: a menu from before the PSD layer ids were kept (M10.49: its buttons know their sets by name) leaves
    /// out a deleted button's set by its name; Convert to Object keeps another's.
    #[test]
    fn a_deleted_psd_button_without_a_layer_id_goes_by_its_name() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("set-deleted-named")?;
        let (mut session, menu) = menu_of_three_psd_sets(&dir)?;
        for button in &mut session.project.menu_mut(menu).ok_or("menu")?.buttons {
            button.psd_layer = None;
        }
        assert_eq!(three_sets_shown(&session, menu)?, [true, true, true]);
        session.execute(
            "menu.removeButtons",
            &serde_json::json!({"menu": menu.0, "buttons": [1]}),
        )?;
        assert_eq!(three_sets_shown(&session, menu)?, [true, false, true]);
        assert_eq!(
            session.project.menu(menu).ok_or("menu")?.deleted_psd_sets,
            [disccraft_project::DeletedPsdSet {
                layer: None,
                name: "Two".to_owned()
            }]
        );
        session.execute(
            "menu.convertToObject",
            &serde_json::json!({"menu": menu.0, "button": 1}),
        )?;
        assert_eq!(three_sets_shown(&session, menu)?, [true, false, true]);
        Ok(())
    }

    /// A menu imported from a 720x480 PSD like the one M6.1261 tried in Encore (docs/encore-behavior.md 9.45): over
    /// a dark blue "Background", "Deco" a white bar at (100, 220)-(620, 240), "Spare" a hidden magenta block at
    /// (300, 20)-(420, 80), the group "Titles" of "Title A" yellow at (100, 400)-(300, 430) and "Title B" cyan at
    /// (420, 400)-(620, 430), and the button sets "(+) One" (its "art" red at (100, 100)-(300, 160)) and "(+) Two"
    /// (green at (420, 100)-(620, 160)), each with a hidden `(=1)` highlight under it.
    fn menu_of_psd_layers(dir: &std::path::Path) -> Result<(Session, MenuId), Box<dyn Error>> {
        use disccraft_photo::PsdLayer;
        let set = |name: &str, x: u32, colour: [u8; 4]| PsdLayer::Group {
            name: format!("(+) {name}"),
            id: None,
            children: vec![
                psd_raster("art", psd_fill(x, 100, x + 200, 160, colour)),
                PsdLayer::Raster {
                    name: "(=1) hl".to_owned(),
                    rgba: psd_fill(x, 164, x + 200, 170, [255, 255, 255, 255]),
                    visible: false,
                },
            ],
        };
        let path = dir.join("Layers.psd");
        write_menu_psd(
            &path,
            720,
            480,
            &[
                psd_raster("Background", psd_fill(0, 0, 720, 480, [20, 30, 90, 255])),
                psd_raster("Deco", psd_fill(100, 220, 620, 240, [255, 255, 255, 255])),
                PsdLayer::Raster {
                    name: "Spare".to_owned(),
                    rgba: psd_fill(300, 20, 420, 80, [200, 40, 200, 255]),
                    visible: false,
                },
                psd_group(
                    "Titles",
                    vec![
                        psd_raster("Title A", psd_fill(100, 400, 300, 430, [240, 220, 40, 255])),
                        psd_raster("Title B", psd_fill(420, 400, 620, 430, [40, 220, 240, 255])),
                    ],
                ),
                set("One", 100, [220, 40, 40, 255]),
                set("Two", 420, [40, 200, 40, 255]),
            ],
        )?;
        let mut session = Session::new();
        let imported = session.execute(
            "menu.import",
            &serde_json::json!({ "path": path.to_string_lossy() }),
        )?;
        Ok((session, MenuId(value_u64(&imported, "menu")?)))
    }

    /// Which of [`menu_of_psd_layers`]'s layers the menu shows: Background, Deco, Spare, Title A, Title B, One's art.
    fn psd_layers_shown(session: &Session, menu: MenuId) -> Result<[bool; 6], Box<dyn Error>> {
        let at = |x, y| drawn_pixel(session, menu, x, y);
        let background = at(40, 300)?;
        let deco = at(360, 230)?;
        let spare = at(360, 50)?;
        let title_a = at(200, 415)?;
        let title_b = at(520, 415)?;
        let one = at(200, 130)?;
        Ok([
            background[2] > 60,
            deco.iter().all(|value| *value > 200),
            spare[0] > 150 && spare[2] > 150 && spare[1] < 100,
            title_a[0] > 200 && title_a[1] > 180 && title_a[2] < 100,
            title_b[1] > 180 && title_b[2] > 200 && title_b[0] < 100,
            one[0] > 180 && one[1] < 100,
        ])
    }

    /// [`menu_of_psd_layers`]'s menu with the eye of its PSD's layer named `name` (the topmost of that name, as
    /// `menu.setPsdLayerHidden` takes it) set to `hidden`; the layer's id.
    fn set_psd_eye(
        session: &mut Session,
        menu: MenuId,
        name: &str,
        hidden: bool,
    ) -> Result<u64, Box<dyn Error>> {
        let set = session.execute(
            "menu.setPsdLayerHidden",
            &serde_json::json!({"menu": menu.0, "name": name, "hidden": hidden}),
        )?;
        value_u64(&set, "layer")
    }

    /// The first layer named `name` of a PSD's layer tree (the top first).
    fn psd_node<'a>(
        nodes: &'a [disccraft_photo::PsdTreeNode],
        name: &str,
    ) -> Option<&'a disccraft_photo::PsdTreeNode> {
        nodes.iter().find_map(|node| {
            (node.name == name)
                .then_some(node)
                .or_else(|| psd_node(&node.children, name))
        })
    }

    /// The "art" layer of the button set `set` of a PSD's layer tree: its id and whether it is shown.
    fn set_art(tree: &[disccraft_photo::PsdTreeNode], set: &str) -> Option<(Option<u32>, bool)> {
        psd_node(tree, set)
            .and_then(|set| set.children.iter().find(|node| node.name == "art"))
            .map(|art| (art.id, art.visible))
    }

    /// M6.1261, Encore CS6 2026-12-16 (docs/encore-behavior.md 9.45): the eye of a layer of a menu's PSD that is no
    /// button set shows or hides it on that menu (a plain layer, a hidden one, a group, a layer in a group, a layer in
    /// a button set, the background), undoably. Before, DiscCraft drew the PSD's eyes only.
    #[test]
    fn the_eye_of_a_psd_layer_shows_or_hides_it_on_its_menu() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("psd-layer-eyes")?;
        let (mut session, menu) = menu_of_psd_layers(&dir)?;
        let all = [true, true, false, true, true, true];
        assert_eq!(psd_layers_shown(&session, menu)?, all);
        let shows = |session: &Session| -> Result<bool, Box<dyn Error>> {
            let page = session.project.menu(menu).ok_or("menu")?;
            Ok(disccraft_menu::document_shows_menu(&session.project, page))
        };
        assert!(shows(&session)?);

        // A plain layer: gone from the menu, undoably, under the command's name.
        set_psd_eye(&mut session, menu, "Deco", true)?;
        assert_eq!(
            psd_layers_shown(&session, menu)?,
            [true, false, false, true, true, true]
        );
        assert_eq!(session.undo_label(), Some("Change Layer Visibility"));
        assert!(!shows(&session)?, "the PSD shows Deco");
        session.undo()?;
        assert_eq!(psd_layers_shown(&session, menu)?, all);
        let eyes = |session: &Session| -> Result<usize, Box<dyn Error>> {
            Ok(session
                .project
                .menu(menu)
                .ok_or("menu")?
                .psd_layer_eyes
                .len())
        };
        assert_eq!(eyes(&session)?, 0);

        // A hidden layer shown; a group hidden, and a layer in it; a layer in a button set; the background.
        set_psd_eye(&mut session, menu, "Spare", false)?;
        assert_eq!(psd_layers_shown(&session, menu)?, [true; 6]);
        set_psd_eye(&mut session, menu, "Titles", true)?;
        assert_eq!(
            psd_layers_shown(&session, menu)?,
            [true, true, true, false, false, true]
        );
        set_psd_eye(&mut session, menu, "Titles", false)?;
        assert_eq!(
            eyes(&session)?,
            1,
            "Titles as the PSD has it: Spare's alone"
        );
        set_psd_eye(&mut session, menu, "Title A", true)?;
        assert_eq!(
            psd_layers_shown(&session, menu)?,
            [true, true, true, false, true, true]
        );
        // (One's art by its id: Two's is the topmost "art".)
        let source = disccraft_photo::psd_layer_tree(&dir.join("Layers.psd"))?;
        let one_art = set_art(&source, "(+) One")
            .and_then(|(id, _)| id)
            .ok_or("One's art")?;
        session.execute(
            "menu.setPsdLayerHidden",
            &serde_json::json!({"menu": menu.0, "layer": one_art, "hidden": true}),
        )?;
        assert_eq!(
            psd_layers_shown(&session, menu)?,
            [true, true, true, false, true, false]
        );
        let buttons = session.project.menu(menu).ok_or("menu")?.buttons.len();
        assert_eq!(buttons, 2, "One is still a button");
        set_psd_eye(&mut session, menu, "Background", true)?;
        assert!(!psd_layers_shown(&session, menu)?[0], "no background");
        Ok(())
    }

    /// M6.1331, Encore CS6 2026-12-22 (docs/encore-behavior.md 9.85): the Direct Selection tool moves one layer of a
    /// menu's PSD (Encore's Move step) or scales it (Scale) on the menu, undoably; a button over the set the layer is in
    /// takes in the set as it is then (Encore's button covers its set's layers), and its video frame and highlight go
    /// with their layers. A layer the PSD does not have, a group and a place outside reason are refused.
    #[test]
    fn a_psd_layer_is_moved_and_scaled_its_button_following() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("psd-layer-places")?;
        let (mut session, menu) = menu_of_psd_layers(&dir)?;
        let tree = disccraft_photo::psd_layer_tree(&dir.join("Layers.psd"))?;
        let deco = psd_node(&tree, "Deco")
            .and_then(|node| node.id)
            .ok_or("Deco")?;
        let white = |pixel: [u8; 3]| pixel.iter().all(|value| *value > 200);
        assert!(white(drawn_pixel(&session, menu, 360, 230)?));

        // Deco (100, 220, 520 x 20) moved 80 down: drawn there, undoably, as Encore's "Move".
        let place = |layer: u32, [x, y, width, height]: [i64; 4]| serde_json::json!({"layer": layer, "x": x, "y": y, "width": width, "height": height});
        let moved = session.execute(
            "menu.movePsdLayers",
            &serde_json::json!({"menu": menu.0, "layers": [place(deco, [100, 300, 520, 20])]}),
        )?;
        assert_eq!(moved["buttons"], serde_json::json!([]), "no set holds Deco");
        assert_eq!(session.undo_label(), Some("Move"));
        assert!(
            white(drawn_pixel(&session, menu, 360, 310)?),
            "where it went"
        );
        assert!(
            !white(drawn_pixel(&session, menu, 360, 230)?),
            "not where it was"
        );
        session.undo()?;
        assert!(white(drawn_pixel(&session, menu, 360, 230)?));
        assert!(
            session
                .project
                .menu(menu)
                .ok_or("menu")?
                .psd_layer_places
                .is_empty()
        );
        // Put where the PSD has it: no place kept.
        session.execute(
            "menu.movePsdLayers",
            &serde_json::json!({"menu": menu.0, "layers": [place(deco, [100, 220, 520, 20])]}),
        )?;
        assert!(
            session
                .project
                .menu(menu)
                .ok_or("menu")?
                .psd_layer_places
                .is_empty()
        );

        // One's art (100, 100, 200 x 60, its highlight under it to 170) scaled to 300 x 90: One's button takes in
        // the set as it is then, as Encore's "Scale".
        let art = set_art(&tree, "(+) One")
            .and_then(|(id, _)| id)
            .ok_or("One's art")?;
        let one = |session: &Session| -> Result<disccraft_project::Button, Box<dyn Error>> {
            Ok(session.project.menu(menu).ok_or("menu")?.buttons[0].clone())
        };
        let before = one(&session)?;
        let scaled = session.execute(
            "menu.scalePsdLayers",
            &serde_json::json!({"menu": menu.0, "layers": [place(art, [100, 100, 300, 90])]}),
        )?;
        assert_eq!(scaled["buttons"], serde_json::json!([0]));
        assert_eq!(session.undo_label(), Some("Scale"));
        let after = one(&session)?;
        assert_eq!((after.rect.x, after.rect.y), (before.rect.x, before.rect.y));
        assert!(
            u32::from(after.rect.w) * 2 >= u32::from(before.rect.w) * 3 - 4
                && u32::from(after.rect.w) * 2 <= u32::from(before.rect.w) * 3 + 4,
            "{before:?} -> {after:?}"
        );
        assert!(after.rect.h > before.rect.h, "{before:?} -> {after:?}");
        let red = |pixel: [u8; 3]| pixel[0] > 180 && pixel[1] < 100;
        assert!(
            red(drawn_pixel(&session, menu, 380, 180)?),
            "the art scaled"
        );
        // The highlight stayed where it is: the subpicture made again over the button as it is now.
        let sub = after.subpicture.as_ref().ok_or("no subpicture")?;
        assert_eq!((sub.width, sub.height), (300, 90));
        session.undo()?;
        assert_eq!(one(&session)?, before);

        // Refused: a layer the PSD does not have, a group, a place outside reason, no layers.
        let titles = psd_node(&tree, "Titles")
            .and_then(|node| node.id)
            .ok_or("Titles")?;
        for layers in [
            serde_json::json!([place(99_999, [0, 0, 10, 10])]),
            serde_json::json!([place(titles, [0, 0, 10, 10])]),
            serde_json::json!([place(deco, [0, 0, 0, 10])]),
            serde_json::json!([place(deco, [0, 0, 9000, 10])]),
            serde_json::json!([place(deco, [99_999, 0, 10, 10])]),
            serde_json::json!([]),
            serde_json::json!("Deco"),
        ] {
            let params = serde_json::json!({"menu": menu.0, "layers": layers});
            assert!(
                session.execute("menu.movePsdLayers", &params).is_err(),
                "{params}"
            );
        }
        Ok(())
    }

    /// M6.1505, Encore CS6 2026-12-25 (docs/encore-behavior.md 9.128): Clear on a layer of a menu's PSD chosen with the
    /// Direct Selection tool takes that layer away on the menu, undoably in one step ("Clear Objects"): a button over its
    /// set stays (its name and links), fitted to the layers left (One without its art: its highlight's place; without
    /// its highlight: the art's, and no subpicture), and the menu is drawn without it. A layer in no set goes as well.
    /// Refused: all that a set draws (its button is deleted instead: encore-behavior.md 10), a group, a layer the PSD
    /// does not have or one deleted already (nor is a deleted layer moved). M6.1512 (9.131): the bottom layer with a
    /// transparency channel goes too (`a_psds_background_is_not_deleted`).
    #[test]
    fn a_psd_layer_is_deleted_its_button_kept_on_the_layers_left() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("psd-layer-delete")?;
        let (mut session, menu) = menu_of_psd_layers(&dir)?;
        let tree = disccraft_photo::psd_layer_tree(&dir.join("Layers.psd"))?;
        let id = |name: &str| {
            psd_node(&tree, name)
                .and_then(|node| node.id)
                .ok_or(name.to_owned())
        };
        let art = set_art(&tree, "(+) One")
            .and_then(|(id, _)| id)
            .ok_or("One's art")?;
        let one_hl = psd_node(&tree, "(+) One")
            .and_then(|set| set.children.iter().find(|node| node.name == "(=1) hl"))
            .and_then(|node| node.id)
            .ok_or("One's highlight")?;
        let (deco, titles) = (id("Deco")?, id("Titles")?);
        let one = |session: &Session| -> Result<disccraft_project::Button, Box<dyn Error>> {
            Ok(session.project.menu(menu).ok_or("menu")?.buttons[0].clone())
        };
        let delete = |session: &mut Session, layers: &[u32]| {
            session.execute(
                "menu.deletePsdLayers",
                &serde_json::json!({"menu": menu.0, "layers": layers}),
            )
        };
        let red = |pixel: [u8; 3]| pixel[0] > 180 && pixel[1] < 100;
        let before = one(&session)?;
        assert_eq!(
            (before.rect.x, before.rect.y, before.rect.w, before.rect.h),
            (100, 100, 200, 70)
        );
        assert!(red(drawn_pixel(&session, menu, 200, 130)?));
        let saved = session.project.clone();

        // One's art: the button stays over its highlight.
        let steps = session.undo_depth();
        let deleted = delete(&mut session, &[art])?;
        assert_eq!(deleted["buttons"], serde_json::json!([0]));
        assert_eq!(session.undo_label(), Some("Clear Objects"));
        assert_eq!(session.undo_depth(), steps + 1, "one step");
        let after = one(&session)?;
        // (6 rows high, made 8 as every PSD button is: a Blu-ray's least.)
        assert_eq!(
            (after.rect.x, after.rect.y, after.rect.w, after.rect.h),
            (100, 164, 200, 8)
        );
        assert_eq!((after.name.as_str(), &after.link), ("One", &before.link));
        assert_eq!(after.psd_layer, before.psd_layer);
        assert!(after.subpicture.is_some(), "its highlight");
        let page = session.project.menu(menu).ok_or("menu")?;
        assert_eq!(page.deleted_psd_layers, [art]);
        assert_eq!(page.buttons.len(), 2);
        assert!(
            !disccraft_menu::document_shows_menu(&session.project, page),
            "its PSD still has the art"
        );
        assert!(!red(drawn_pixel(&session, menu, 200, 130)?), "no art");
        // Deleted already: refused, and not moved either.
        assert!(delete(&mut session, &[art]).is_err());
        let moved = serde_json::json!({"menu": menu.0, "layers": [{"layer": art, "x": 0, "y": 0, "width": 10, "height": 10}]});
        assert!(session.execute("menu.movePsdLayers", &moved).is_err());
        session.undo()?;
        assert_eq!(session.project, saved);
        assert!(red(drawn_pixel(&session, menu, 200, 130)?));

        // One's highlight: the art's place, no subpicture.
        delete(&mut session, &[one_hl])?;
        let after = one(&session)?;
        assert_eq!(
            (after.rect.x, after.rect.y, after.rect.w, after.rect.h),
            (100, 100, 200, 60)
        );
        assert!(after.subpicture.is_none());
        session.undo()?;

        // Deco, in no set: no button fitted.
        let white = |pixel: [u8; 3]| pixel.iter().all(|value| *value > 200);
        assert!(white(drawn_pixel(&session, menu, 360, 230)?));
        let deleted = delete(&mut session, &[deco])?;
        assert_eq!(deleted["buttons"], serde_json::json!([]));
        assert!(!white(drawn_pixel(&session, menu, 360, 230)?));
        session.undo()?;
        assert_eq!(session.project, saved);

        // Refused, nothing changed: all of One, a group, a layer the PSD does not have, none. (M6.1512: the bottom
        // layer is not, as Encore deletes one with a transparency channel: `a_psds_background_is_not_deleted`.)
        let refused = [
            serde_json::json!([art, one_hl]),
            serde_json::json!([titles]),
            serde_json::json!([99_999]),
            serde_json::json!([deco, 99_999]),
            serde_json::json!([]),
            serde_json::json!("Deco"),
        ];
        deletes_refused(&mut session, menu, &refused);
        assert_eq!(session.project, saved);
        Ok(())
    }

    /// M6.1514: another PSD set as a menu's background comes with its own layers: the layers deleted from the PSD it had,
    /// the eyes set on them and the places they were moved to are that PSD's, by their layer ids. They stayed, and the new
    /// PSD's layers of the same ids were left out (Deco here), shown or hidden as they were. A picture put under the PSD it
    /// has keeps them.
    #[test]
    fn another_psd_as_the_background_has_its_own_layers() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("psd-layer-another")?;
        let (mut session, menu) = menu_of_psd_layers(&dir)?;
        let tree = disccraft_photo::psd_layer_tree(&dir.join("Layers.psd"))?;
        let deco = psd_node(&tree, "Deco")
            .and_then(|node| node.id)
            .ok_or("Deco")?;
        let _ = session.execute(
            "menu.deletePsdLayers",
            &serde_json::json!({"menu": menu.0, "layers": [deco]}),
        )?;
        let _ = set_psd_eye(&mut session, menu, "Spare", false)?;
        // M6.1702: and the locks set on them.
        let _ = session.execute(
            "menu.setPsdLayerLocked",
            &serde_json::json!({"menu": menu.0, "name": "Spare", "locked": true}),
        )?;
        let moved = serde_json::json!({"menu": menu.0, "layers": [
            {"layer": psd_node(&tree, "Title A").and_then(|node| node.id).ok_or("Title A")?,
             "x": 100, "y": 300, "width": 200, "height": 30}]});
        let _ = session.execute("menu.movePsdLayers", &moved)?;
        let page = session.project.menu(menu).ok_or("menu")?;
        assert!(
            !page.deleted_psd_layers.is_empty()
                && !page.psd_layer_eyes.is_empty()
                && !page.psd_layer_locks.is_empty()
                && !page.psd_layer_places.is_empty()
        );
        assert_eq!(
            psd_layers_shown(&session, menu)?,
            [true, false, true, false, true, true]
        );

        // A picture under it keeps them.
        let picture = dir.join("under.png");
        let mut encoder = png::Encoder::new(std::fs::File::create(&picture)?, 720, 480);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(&[90, 20, 20, 255].repeat(720 * 480))?;
        writer.finish()?;
        let picture = session.execute(
            "asset.import",
            &serde_json::json!({ "path": picture.to_string_lossy() }),
        )?;
        let _ = session.execute(
            "menu.setBackground",
            &serde_json::json!({"menu": menu.0, "asset": value_u64(&picture, "asset")?}),
        )?;
        let page = session.project.menu(menu).ok_or("menu")?;
        assert_eq!(page.deleted_psd_layers, [deco]);
        assert!(!page.psd_layer_eyes.is_empty() && !page.psd_layer_places.is_empty());
        assert!(!page.psd_layer_locks.is_empty());

        // Another PSD (of the same layer ids): its own layers, as it has them.
        let other = dir.join("Other.psd");
        let _ = std::fs::copy(dir.join("Layers.psd"), &other)?;
        let other = session.execute(
            "asset.import",
            &serde_json::json!({ "path": other.to_string_lossy() }),
        )?;
        let _ = session.execute(
            "menu.setBackground",
            &serde_json::json!({"menu": menu.0, "asset": value_u64(&other, "asset")?}),
        )?;
        let page = session.project.menu(menu).ok_or("menu")?;
        assert!(
            page.deleted_psd_layers.is_empty(),
            "{:?}",
            page.deleted_psd_layers
        );
        assert!(page.psd_layer_eyes.is_empty() && page.psd_layer_places.is_empty());
        assert!(page.psd_layer_locks.is_empty());
        assert_eq!(
            psd_layers_shown(&session, menu)?,
            [true, true, false, true, true, true]
        );
        Ok(())
    }

    /// M6.1512, Encore CS6 2026-12-25 (docs/encore-behavior.md 9.131): a bottom layer with a transparency channel is
    /// deleted as any other, whatever its name (Encore draws black where nothing is left; it was refused before), and the
    /// bottom layer Encore locks is not: the PSD's Background (no transparency channel, as Photoshop keeps it; its Layers
    /// panel shows a lock, its Direct Selection picks nothing there and Delete does nothing), and a bottom layer a
    /// picture or a motion video takes the place of. Layers over it are.
    #[test]
    fn a_psds_background_is_not_deleted() -> Result<(), Box<dyn Error>> {
        use disccraft_photo::PsdLayer;
        let dir = disccraft_test_support::TempDir::new("psd-background-delete")?;
        let (mut session, menu) = menu_of_psd_layers(&dir)?;
        let tree = disccraft_photo::psd_layer_tree(&dir.join("Layers.psd"))?;
        let named = psd_node(&tree, "Background")
            .and_then(|node| node.id)
            .ok_or("Background")?;
        let delete = |session: &mut Session, menu: MenuId, layers: &[u32]| {
            session.execute(
                "menu.deletePsdLayers",
                &serde_json::json!({"menu": menu.0, "layers": layers}),
            )
        };
        let saved = session.project.clone();
        assert!(drawn_pixel(&session, menu, 40, 300)?[2] > 60);
        let deleted = delete(&mut session, menu, &[named])?;
        assert_eq!(deleted["buttons"], serde_json::json!([]));
        assert_eq!(drawn_pixel(&session, menu, 40, 300)?, [0, 0, 0]);
        session.undo()?;
        assert_eq!(session.project, saved);
        // Once a picture takes its place (as a motion video does), it is locked.
        let document = saved
            .menu(menu)
            .and_then(|page| page.background.document())
            .ok_or("document")?;
        if let Some(found) = session.project.menu_mut(menu) {
            found.background =
                disccraft_project::MenuBackground::document_over_picture(document, document);
        }
        let replaced = session.project.clone();
        assert!(delete(&mut session, menu, &[named]).is_err());
        assert_eq!(session.project, replaced);

        // The PSD's Background.
        let path = dir.join("Flat.psd");
        write_menu_psd(
            &path,
            720,
            480,
            &[
                PsdLayer::Background {
                    rgba: [20, 30, 90, 255].repeat(720 * 480),
                },
                psd_raster("Deco", psd_fill(100, 220, 620, 240, [255, 255, 255, 255])),
            ],
        )?;
        let imported = session.execute(
            "menu.import",
            &serde_json::json!({ "path": path.to_string_lossy() }),
        )?;
        let flat = MenuId(value_u64(&imported, "menu")?);
        let shown = session.project.menu(flat).ok_or("menu")?.clone();
        let boxes = disccraft_photo::psd_layer_boxes(
            &path,
            &disccraft_menu::layer_eyes(&shown),
            &disccraft_menu::layer_places(&shown),
        )?;
        let bottom = boxes.iter().find(|found| found.bottom).ok_or("no bottom")?;
        assert!(bottom.background, "the PSD's Background");
        assert!(disccraft_menu::psd_layer_locked(&shown, bottom));
        let deco = boxes
            .iter()
            .find(|found| !found.bottom)
            .ok_or("no deco")?
            .id;
        let before = session.project.clone();
        let refused = delete(&mut session, flat, &[bottom.id])
            .err()
            .ok_or("the Background deleted")?;
        assert!(refused.contains("locked bottom layer"), "{refused}");
        assert_eq!(session.project, before);
        delete(&mut session, flat, &[deco])?;
        Ok(())
    }

    /// M6.1512, Encore CS6 2026-12-25 (docs/encore-behavior.md 9.131): deleting a button set's video frame (`(%)`) takes
    /// its button's video thumbnail away, as Encore's (the button stays, with its link and highlight): the layers under
    /// it show there on the menu and on the disc. A set converted to an object loses the picture its frame kept. Before,
    /// the button (and the object) kept showing the video where the frame had been.
    #[test]
    fn a_deleted_video_frame_takes_the_thumbnail_away() -> Result<(), Box<dyn Error>> {
        use disccraft_photo::PsdLayer;
        let dir = disccraft_test_support::TempDir::new("psd-frame-delete")?;
        let path = dir.join("Frame.psd");
        write_menu_psd(
            &path,
            720,
            480,
            &[
                psd_raster("Background", psd_fill(0, 0, 720, 480, [20, 20, 60, 255])),
                PsdLayer::Group {
                    name: "(+) V".to_owned(),
                    id: Some(10),
                    children: vec![
                        psd_raster("art", psd_fill(90, 50, 310, 205, [240, 240, 240, 255])),
                        psd_raster(
                            "(%) frame",
                            psd_fill(100, 60, 300, 180, [128, 128, 128, 255]),
                        ),
                        PsdLayer::Raster {
                            name: "(=1) hl".to_owned(),
                            rgba: psd_fill(100, 190, 300, 198, [255, 255, 255, 255]),
                            visible: false,
                        },
                    ],
                },
            ],
        )?;
        let mut session = Session::new();
        let imported = session.execute(
            "menu.import",
            &serde_json::json!({ "path": path.to_string_lossy() }),
        )?;
        let menu = MenuId(value_u64(&imported, "menu")?);
        let tree = disccraft_photo::psd_layer_tree(&path)?;
        let frame = psd_node(&tree, "(+) V")
            .and_then(|set| set.children.iter().find(|node| node.name == "(%) frame"))
            .and_then(|node| node.id)
            .ok_or("the frame")?;
        let link = Link::Timeline {
            id: disccraft_project::TimelineId(7),
            chapter: 0,
        };
        if let Some(button) = session
            .project
            .menu_mut(menu)
            .and_then(|found| found.buttons.first_mut())
        {
            button.link = link.clone();
        }
        // On the disc, with the video's picture (green) given to the first thumbnail: in the frame, the art beside it.
        let green = [0u8, 200, 0].repeat(4);
        let disc = |session: &Session| -> Result<String, Box<dyn Error>> {
            let page = session.project.menu(menu).ok_or("menu")?;
            let drawn = disccraft_menu::render_disc_menu(
                &session.project,
                page,
                disccraft_menu::MenuPictures {
                    background: None,
                    thumbnails: &[disccraft_menu::ThumbnailPicture {
                        button: 0,
                        rgb: &green,
                        width: 2,
                        height: 2,
                    }],
                },
            )?;
            Ok([(200usize, 120usize), (95, 200)]
                .iter()
                .map(|(x, y)| {
                    let i = (y * usize::from(drawn.width) + x) * 3;
                    match drawn.rgb.get(i..i + 3) {
                        Some([r, g, b]) if *r > 200 && *g > 200 && *b > 200 => 'w',
                        Some([r, g, b]) if *g > 150 && *r < 50 && *b < 50 => 'v',
                        _ => '.',
                    }
                })
                .collect())
        };
        assert_eq!(disc(&session)?, "vw", "the video in the frame");
        let before = session.project.menu(menu).ok_or("menu")?.buttons[0].clone();
        assert!(before.thumbnail.is_some());
        let deleted = session.execute(
            "menu.deletePsdLayers",
            &serde_json::json!({"menu": menu.0, "layers": [frame]}),
        )?;
        assert_eq!(deleted["buttons"], serde_json::json!([0]));
        let after = session.project.menu(menu).ok_or("menu")?.buttons[0].clone();
        assert_eq!(after.thumbnail, None, "no video thumbnail");
        assert_eq!(after.thumbnail_offset, [0, 0]);
        assert_eq!((&after.name, &after.link), (&before.name, &link));
        assert!(after.subpicture.is_some(), "its highlight");
        assert_eq!(disc(&session)?, "ww", "the art where the frame was");
        assert_eq!(drawn_pixel(&session, menu, 200, 120)?, [240, 240, 240]);
        session.undo()?;
        assert_eq!(session.project.menu(menu).ok_or("menu")?.buttons[0], before);

        // Converted to an object: its frame keeps the picture, and loses it with the frame.
        session.execute(
            "menu.convertToObject",
            &serde_json::json!({"menu": menu.0, "button": 0}),
        )?;
        let converted = session.project.menu(menu).ok_or("menu")?;
        assert!(converted.converted_psd_sets[0].thumbnail.is_some());
        assert!(converted.thumbnail_holder(0).is_some());
        assert_eq!(disc(&session)?, "vw", "the object's frame");
        session.execute(
            "menu.deletePsdLayers",
            &serde_json::json!({"menu": menu.0, "layers": [frame]}),
        )?;
        let converted = session.project.menu(menu).ok_or("menu")?;
        assert_eq!(converted.converted_psd_sets[0].thumbnail, None);
        assert!(converted.thumbnail_holder(0).is_none());
        assert_eq!(disc(&session)?, "ww", "the art where the frame was");
        Ok(())
    }

    /// The menu `menu` drawn as the monitor shows it, and on the disc over black and over white (a Blu-ray menu's page
    /// is drawn so for its buttons, M6.407).
    fn menu_looks(session: &Session, menu: MenuId) -> Result<[Vec<u8>; 3], Box<dyn Error>> {
        let page = session.project.menu(menu).ok_or("menu")?;
        let shown = disccraft_menu::render_menu(&session.project, page)?;
        let size = usize::from(shown.width) * usize::from(shown.height) * 3;
        let over = |level: u8| -> Result<Vec<u8>, Box<dyn Error>> {
            let ground = vec![level; size];
            let drawn = disccraft_menu::render_disc_menu(
                &session.project,
                page,
                disccraft_menu::MenuPictures {
                    background: Some((
                        &ground,
                        usize::from(shown.width),
                        usize::from(shown.height),
                    )),
                    thumbnails: &[],
                },
            )?;
            Ok(drawn.rgb)
        };
        Ok([shown.rgb.clone(), over(0)?, over(255)?])
    }

    /// The PSD layer id of the layer `name` of [`menu_of_psd_layers`]'s PSD.
    fn psd_layer_id(dir: &std::path::Path, name: &str) -> Result<u32, Box<dyn Error>> {
        let tree = disccraft_photo::psd_layer_tree(&dir.join("Layers.psd"))?;
        Ok(psd_node(&tree, name)
            .and_then(|node| node.id)
            .ok_or_else(|| format!("no layer {name}"))?)
    }

    /// M6.1523, Encore CS6 2026-12-25 (docs/encore-behavior.md 9.133): Object ▸ Convert to Button on layers of a menu's
    /// PSD chosen with the Direct Selection tool (`menu.convertPsdLayersToButtons`) wraps each where it is (in a plain
    /// group too) into a `(+)` set of its name with a hidden `(=1)` of its shape in the colour set's first group's
    /// selected colour, under new ids after the PSD's; the buttons come after the others, the lowest layer first, named
    /// as the layers, linked nowhere, as the buttons of a PSD that has the sets; one undo. The menu looks as it did, on
    /// the monitor and on the disc, until a button moves: then its set is drawn there. Before, the command did not
    /// exist (Convert to Button was grey for a PSD layer).
    #[test]
    fn psd_layers_made_buttons_are_encores_sets_and_look_the_same() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("psd-layer-buttons")?;
        let (mut session, menu) = menu_of_psd_layers(&dir)?;
        let (deco, title_a) = (psd_layer_id(&dir, "Deco")?, psd_layer_id(&dir, "Title A")?);
        let saved = session.project.clone();
        let before = menu_looks(&session, menu)?;
        let made = session.execute(
            "menu.convertPsdLayersToButtons",
            &serde_json::json!({"menu": menu.0, "layers": [title_a, deco]}),
        )?;
        assert_eq!(made["buttons"], serde_json::json!([2, 3]));
        let page = session.project.menu(menu).ok_or("menu")?.clone();
        let names: Vec<&str> = page
            .buttons
            .iter()
            .map(|button| button.name.as_str())
            .collect();
        assert_eq!(names, ["One", "Two", "Deco", "Title A"]);
        let largest = {
            fn largest(nodes: &[disccraft_photo::PsdTreeNode]) -> u32 {
                nodes
                    .iter()
                    .map(|node| node.id.unwrap_or(0).max(largest(&node.children)))
                    .max()
                    .unwrap_or(0)
            }
            largest(&disccraft_photo::psd_layer_tree(&dir.join("Layers.psd"))?)
        };
        let color = page.highlight_group(1).selected;
        assert_eq!(
            page.psd_layer_sets,
            [
                disccraft_project::PsdLayerSet {
                    layer: deco,
                    set: largest + 1,
                    highlight: largest + 2,
                    color
                },
                disccraft_project::PsdLayerSet {
                    layer: title_a,
                    set: largest + 3,
                    highlight: largest + 4,
                    color
                },
            ]
        );
        for (button, set) in page.buttons[2..].iter().zip([largest + 1, largest + 3]) {
            assert_eq!(button.link, Link::NotSet);
            assert_eq!(button.psd_layer, Some(set));
            assert_eq!(button.highlight_group, 1);
            assert!(button.sync_name);
        }
        // In the Layers panel's tree: Deco's set at the top level, Title A's in its group.
        let sets = disccraft_menu::layer_sets(&page);
        let tree = disccraft_photo::psd_layer_tree_with_sets(&dir.join("Layers.psd"), &sets)?;
        let set = psd_node(&tree, "(+) Deco").ok_or("Deco's set")?;
        let children: Vec<(&str, bool, Option<u32>)> = set
            .children
            .iter()
            .map(|node| (node.name.as_str(), node.visible, node.id))
            .collect();
        assert_eq!(
            children,
            [
                ("(=1)", false, Some(largest + 2)),
                ("Deco", true, Some(deco))
            ]
        );
        assert_eq!(set.id, Some(largest + 1));
        assert!(set.button.is_some());
        let titles = psd_node(&tree, "Titles").ok_or("Titles")?;
        assert!(
            titles
                .children
                .iter()
                .any(|node| node.name == "(+) Title A")
        );
        // As the buttons of a PSD that has the sets.
        like_a_psds_sets(&dir, &page.buttons[2..], color)?;
        // The menu looks the same, byte for byte.
        assert!(
            menu_looks(&session, menu)? == before,
            "the menu looks otherwise"
        );
        // One step to undo.
        session.undo()?;
        assert_eq!(session.project, saved);
        session.redo()?;
        let converted = session.project.clone();

        drawn_where_its_button_is(&mut session, menu, (&converted, &before), color)?;
        // The bottom layer made a button (Encore's, with a transparency channel): still under the others.
        session.project = saved;
        let bottom = psd_layer_id(&dir, "Background")?;
        session.execute(
            "menu.convertPsdLayersToButtons",
            &serde_json::json!({"menu": menu.0, "layers": [bottom]}),
        )?;
        assert!(
            menu_looks(&session, menu)? == before,
            "the bottom layer a button"
        );
        Ok(())
    }

    /// That the buttons `made` of PSD layers made sets (Deco and Title A of [`menu_of_psd_layers`]) are as the buttons of a
    /// PSD that has the sets: their places and highlights.
    fn like_a_psds_sets(
        dir: &std::path::Path,
        made: &[disccraft_project::Button],
        color: [u8; 3],
    ) -> Result<(), Box<dyn Error>> {
        use disccraft_photo::PsdLayer;
        let path = dir.join("Made.psd");
        let hl = |rgba: Vec<u8>| PsdLayer::Raster {
            name: "(=1)".to_owned(),
            rgba: rgba
                .chunks(4)
                .flat_map(|pixel| [color[0], color[1], color[2], pixel[3]])
                .collect(),
            visible: false,
        };
        let deco_art = psd_fill(100, 220, 620, 240, [255, 255, 255, 255]);
        let title_art = psd_fill(100, 400, 300, 430, [240, 220, 40, 255]);
        write_menu_psd(
            &path,
            720,
            480,
            &[
                psd_raster("Background", psd_fill(0, 0, 720, 480, [20, 30, 90, 255])),
                psd_group(
                    "(+) Deco",
                    vec![psd_raster("Deco", deco_art.clone()), hl(deco_art)],
                ),
                psd_group(
                    "(+) Title A",
                    vec![psd_raster("Title A", title_art.clone()), hl(title_art)],
                ),
            ],
        )?;
        let mut elsewhere = Session::new();
        let imported = elsewhere.execute(
            "menu.import",
            &serde_json::json!({ "path": path.to_string_lossy() }),
        )?;
        let other = elsewhere
            .project
            .menu(MenuId(value_u64(&imported, "menu")?))
            .ok_or("menu")?
            .clone();
        for (button, like) in made.iter().zip(&other.buttons) {
            assert_eq!(button.rect, like.rect, "{}", button.name);
            assert_eq!(
                button.subpicture.as_ref().and_then(|sub| sub.values()),
                like.subpicture.as_ref().and_then(|sub| sub.values()),
                "{}",
                button.name
            );
            assert_eq!(
                button.subpicture.as_ref().map(|sub| &sub.color_layers),
                like.subpicture.as_ref().map(|sub| &sub.color_layers),
                "{}",
                button.name
            );
        }
        Ok(())
    }

    /// That the button 2 of `menu` (Deco made a button, `converted`) draws its set where it is moved, hidden draws none,
    /// deleted takes its set away and converted to an object is drawn where it was, its `(=1)` shown.
    fn drawn_where_its_button_is(
        session: &mut Session,
        menu: MenuId,
        (converted, before): (&disccraft_project::Project, &[Vec<u8>; 3]),
        color: [u8; 3],
    ) -> Result<(), Box<dyn Error>> {
        // Its button moved, its set is drawn there; moved back, the menu is as it was.
        let rect = converted
            .menu(menu)
            .and_then(|page| page.buttons.get(2))
            .ok_or("button 2")?
            .rect;
        let at = |rect: disccraft_project::Rect| {
            serde_json::json!({"menu": menu.0, "button": 2,
            "rect": {"x": rect.x, "y": rect.y, "w": rect.w, "h": rect.h}})
        };
        let moved = disccraft_project::Rect {
            y: rect.y + 100,
            ..rect
        };
        session.execute("button.setRect", &at(moved))?;
        assert!(
            drawn_pixel(session, menu, 360, 230)?[2] > 60,
            "Deco gone from its place"
        );
        assert_eq!(drawn_pixel(session, menu, 360, 330)?, [255, 255, 255]);
        session.execute("button.setRect", &at(rect))?;
        assert!(menu_looks(session, menu)? == *before, "moved back");
        // Hidden, it is not drawn; deleted, the set goes with it, its layer too (as a set of the PSD's).
        session.project = converted.clone();
        session.project.menu_mut(menu).ok_or("menu")?.buttons[2].hidden = true;
        assert!(drawn_pixel(session, menu, 360, 230)?[2] > 60, "hidden");
        session.project = converted.clone();
        session.execute(
            "menu.removeButtons",
            &serde_json::json!({"menu": menu.0, "buttons": [2]}),
        )?;
        assert!(drawn_pixel(session, menu, 360, 230)?[2] > 60, "deleted");
        assert_eq!(
            drawn_pixel(session, menu, 200, 415)?,
            [240, 220, 40],
            "Title A stays"
        );
        // Converted to an object, it is drawn where it was, its `(=1)` shown (as Encore's, M6.1259).
        session.project = converted.clone();
        session.execute(
            "menu.convertToObject",
            &serde_json::json!({"menu": menu.0, "button": 2}),
        )?;
        assert_eq!(drawn_pixel(session, menu, 360, 230)?, color, "as an object");
        assert!(
            drawn_pixel(session, menu, 360, 330)?[2] > 60,
            "where it was"
        );
        Ok(())
    }

    /// M6.1523: what is not made a button, as Encore greys Convert to Button for it or its Direct Selection does not
    /// pick it (docs/encore-behavior.md 9.133, 9.131): a layer of a set, a set, a group, the locked bottom layer, a
    /// layer the PSD lacks, one made a button already. Nothing changes. (M6.1535: a hidden layer is made one, as in
    /// Encore: 9.134.)
    #[test]
    fn psd_layers_not_free_are_not_made_buttons() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("psd-layer-buttons-refused")?;
        let (mut session, menu) = menu_of_psd_layers(&dir)?;
        let tree = disccraft_photo::psd_layer_tree(&dir.join("Layers.psd"))?;
        let id = |name: &str| {
            psd_node(&tree, name)
                .and_then(|node| node.id)
                .ok_or(name.to_owned())
        };
        let art = set_art(&tree, "(+) One")
            .and_then(|(id, _)| id)
            .ok_or("art")?;
        let deco = id("Deco")?;
        let refused = [
            serde_json::json!([art]),
            serde_json::json!([id("(+) Two")?]),
            serde_json::json!([id("Titles")?]),
            serde_json::json!([9999]),
            serde_json::json!([deco, art]),
            serde_json::json!("Deco"),
        ];
        let before = session.project.clone();
        for layers in &refused {
            assert!(
                session
                    .execute(
                        "menu.convertPsdLayersToButtons",
                        &serde_json::json!({"menu": menu.0, "layers": layers}),
                    )
                    .is_err(),
                "{layers}"
            );
            assert_eq!(session.project, before, "{layers}");
        }
        session.execute(
            "menu.convertPsdLayersToButtons",
            &serde_json::json!({"menu": menu.0, "layers": [deco]}),
        )?;
        let once = session.project.clone();
        assert!(
            session
                .execute(
                    "menu.convertPsdLayersToButtons",
                    &serde_json::json!({"menu": menu.0, "layers": [deco]}),
                )
                .is_err(),
            "made twice"
        );
        assert_eq!(session.project, once);
        // The PSD's Background (locked).
        let path = dir.join("Flat.psd");
        write_menu_psd(
            &path,
            720,
            480,
            &[disccraft_photo::PsdLayer::Background {
                rgba: [20, 30, 90, 255].repeat(720 * 480),
            }],
        )?;
        let imported = session.execute(
            "menu.import",
            &serde_json::json!({ "path": path.to_string_lossy() }),
        )?;
        let flat = MenuId(value_u64(&imported, "menu")?);
        let bottom = disccraft_photo::psd_layer_boxes(&path, &[], &[])?
            .first()
            .map(|found| found.id)
            .ok_or("bottom")?;
        assert!(
            session
                .execute(
                    "menu.convertPsdLayersToButtons",
                    &serde_json::json!({"menu": flat.0, "layers": [bottom]}),
                )
                .is_err()
        );
        Ok(())
    }

    /// M6.1535, Encore CS6 2026-12-25 (docs/encore-behavior.md 9.134): Convert to Button takes the layers in no set that
    /// it refused, as Encore makes them buttons: a `(=1)` layer is its set's highlight itself (hidden, no `(=1)` made),
    /// a `(%)` one goes into a set named without its mark with a `(=1)`, a hidden one stays hidden in its set; the
    /// buttons are named so, the lowest first, in one undo. Convert to Replacement Layer takes a `(=1)` and a `(%)` layer
    /// in no set, written with the `(!)` in the place of the mark. Before, all were refused.
    #[test]
    fn psd_layers_of_marks_and_hidden_are_made_buttons_as_encore_makes_them()
    -> Result<(), Box<dyn Error>> {
        use disccraft_photo::PsdLayer;
        let dir = disccraft_test_support::TempDir::new("psd-layer-buttons-marks")?;
        let path = dir.join("Marks.psd");
        write_menu_psd(
            &path,
            720,
            480,
            &[
                psd_raster("Background", psd_fill(0, 0, 720, 480, [20, 30, 90, 255])),
                psd_raster("(=1) fh", psd_fill(40, 40, 200, 100, [200, 200, 60, 255])),
                psd_raster("(%) vf", psd_fill(300, 40, 460, 100, [60, 60, 200, 255])),
                PsdLayer::Raster {
                    name: "hid".to_owned(),
                    rgba: psd_fill(40, 160, 200, 220, [200, 60, 200, 255]),
                    visible: false,
                },
                psd_raster("(=1) gh", psd_fill(500, 40, 660, 100, [60, 200, 60, 255])),
                psd_raster("(%) wf", psd_fill(500, 160, 660, 220, [200, 60, 60, 255])),
            ],
        )?;
        let mut session = Session::new();
        let imported = session.execute(
            "menu.import",
            &serde_json::json!({ "path": path.to_string_lossy() }),
        )?;
        let menu = MenuId(value_u64(&imported, "menu")?);
        let tree = disccraft_photo::psd_layer_tree(&path)?;
        let id = |name: &str| {
            psd_node(&tree, name)
                .and_then(|node| node.id)
                .ok_or(name.to_owned())
        };
        let (fh, vf, hid, gh, wf) = (
            id("(=1) fh")?,
            id("(%) vf")?,
            id("hid")?,
            id("(=1) gh")?,
            id("(%) wf")?,
        );
        let start = session.project.menu(menu).ok_or("menu")?.clone();
        let made = session.execute(
            "menu.convertPsdLayersToButtons",
            &serde_json::json!({"menu": menu.0, "layers": [hid, vf, fh]}),
        )?;
        assert_eq!(session.undo_label(), Some("Convert to Buttons"));
        let page = session.project.menu(menu).ok_or("menu")?.clone();
        let names: Vec<&str> = (page.buttons.iter().skip(start.buttons.len()))
            .map(|button| button.name.as_str())
            .collect();
        assert_eq!(names, ["fh", "vf", "hid"]);
        assert_eq!(made["buttons"].as_array().map(Vec::len), Some(3));
        let sets = disccraft_menu::layer_sets(&page);
        let tree = disccraft_photo::psd_layer_tree_with_sets(&path, &sets)?;
        let set_of = |name: &str| {
            psd_node(&tree, name).map(|set| {
                (set.children.iter())
                    .map(|node| (node.name.clone(), node.visible))
                    .collect::<Vec<_>>()
            })
        };
        let layer = |name: &str, visible: bool| (name.to_owned(), visible);
        assert_eq!(set_of("(+) fh"), Some(vec![layer("(=1) fh", false)]));
        assert_eq!(
            set_of("(+) vf"),
            Some(vec![layer("(=1)", false), layer("(%) vf", true)])
        );
        assert_eq!(
            set_of("(+) hid"),
            Some(vec![layer("(=1)", false), layer("hid", false)])
        );
        session.undo()?;
        assert_eq!(session.project.menu(menu).ok_or("menu")?, &start);

        // Replacement layers: the `(!)` in the place of the mark.
        session.execute(
            "menu.convertPsdLayersToReplacementLayers",
            &serde_json::json!({"menu": menu.0, "layers": [gh, wf]}),
        )?;
        let page = session.project.menu(menu).ok_or("menu")?.clone();
        assert_eq!(page.psd_replacement_layers, [gh, wf]);
        let written = dir.join("written.psd");
        disccraft_menu::export_menu_psd(&session.project, &page, None, &written)?;
        let tree = disccraft_photo::psd_layer_tree(&written)?;
        let named = |name: &str| psd_node(&tree, name).and_then(|node| node.id);
        assert_eq!(
            [
                named("(!) gh"),
                named("(!) wf"),
                named("(=1) gh"),
                named("(%) wf")
            ],
            [Some(gh), Some(wf), None, None]
        );
        // A still dropped on one goes into it (M6.1537 took only those made of plain layers).
        let square = (session.project).add_asset(&yellow_still(&dir, "square.png", (100, 100))?)?;
        replace_psd_layer(&mut session, menu, gh, square)?;
        assert_eq!(session.undo_label(), Some("Replace"));
        Ok(())
    }

    /// M6.1548 (docs/encore-behavior.md 9.134: "(!) fh" made of "(=1) fh", Convert to Button gives "(+) fh" of a `(=1)`
    /// and "(!) fh"): a `(=1)` and a `(%)` layer made replacement layers and then buttons are wrapped as the replacement
    /// layers they are, shown, with a `(=1)` of their shape, and written so. The `(=1)` one was the set's highlight
    /// itself (hidden: its picture went), the `(%)` one its video frame.
    #[test]
    fn replacement_layers_of_marks_made_buttons_stay_replacement_layers()
    -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("psd-layer-buttons-replaced-marks")?;
        let path = dir.join("Marks.psd");
        let (green, red) = ([60, 200, 60], [200, 60, 60]);
        write_menu_psd(
            &path,
            720,
            480,
            &[
                psd_raster("Background", psd_fill(0, 0, 720, 480, [20, 30, 90, 255])),
                psd_raster("(=1) gh", psd_fill(500, 40, 660, 100, [60, 200, 60, 255])),
                psd_raster("(%) wf", psd_fill(500, 160, 660, 220, [200, 60, 60, 255])),
            ],
        )?;
        let mut session = Session::new();
        let imported = session.execute(
            "menu.import",
            &serde_json::json!({ "path": path.to_string_lossy() }),
        )?;
        let menu = MenuId(value_u64(&imported, "menu")?);
        let tree = disccraft_photo::psd_layer_tree(&path)?;
        let id = |name: &str| {
            psd_node(&tree, name)
                .and_then(|node| node.id)
                .ok_or(name.to_owned())
        };
        let (gh, wf) = (id("(=1) gh")?, id("(%) wf")?);
        session.execute(
            "menu.convertPsdLayersToReplacementLayers",
            &serde_json::json!({"menu": menu.0, "layers": [gh, wf]}),
        )?;
        let replaced = session.project.menu(menu).ok_or("menu")?.clone();
        let looks = menu_looks(&session, menu)?;
        assert_eq!(
            [
                drawn_pixel(&session, menu, 580, 70)?,
                drawn_pixel(&session, menu, 580, 190)?
            ],
            [green, red]
        );
        session.execute(
            "menu.convertPsdLayersToButtons",
            &serde_json::json!({"menu": menu.0, "layers": [gh, wf]}),
        )?;
        let page = session.project.menu(menu).ok_or("menu")?.clone();
        let names: Vec<&str> = (page.buttons.iter().skip(replaced.buttons.len()))
            .map(|button| button.name.as_str())
            .collect();
        assert_eq!(names, ["gh", "wf"]);
        // Shown as they were.
        assert_eq!(
            [
                drawn_pixel(&session, menu, 580, 70)?,
                drawn_pixel(&session, menu, 580, 190)?
            ],
            [green, red]
        );
        assert!(
            menu_looks(&session, menu)?[0] == looks[0],
            "the picture is the same"
        );
        // Over a motion menu's frame, black and white, the buttons draw nothing of their own: their pictures are the
        // menu's background, as the replacement layers' were (the `(%)` one was drawn as the set's video frame).
        let disc = menu_looks(&session, menu)?;
        for (drawn, level) in disc.iter().skip(1).zip([0u8, 255]) {
            let at = |x: usize, y: usize| {
                let at = (y * 720 + x) * 3;
                drawn.get(at..at + 3).map(<[u8]>::to_vec)
            };
            assert_eq!(
                [at(580, 70), at(580, 190)],
                [Some(vec![level; 3]), Some(vec![level; 3])],
                "over {level}"
            );
        }
        let set_of = |tree: &[disccraft_photo::PsdTreeNode], name: &str| {
            psd_node(tree, name).map(|set| {
                (set.children.iter())
                    .map(|node| (node.name.clone(), node.visible))
                    .collect::<Vec<_>>()
            })
        };
        let layer = |name: &str, visible: bool| (name.to_owned(), visible);
        let tree =
            disccraft_photo::psd_layer_tree_with_sets(&path, &disccraft_menu::layer_sets(&page))?;
        let written = dir.join("written.psd");
        disccraft_menu::export_menu_psd(&session.project, &page, None, &written)?;
        let out = disccraft_photo::psd_layer_tree(&written)?;
        for tree in [&tree, &out] {
            assert_eq!(
                [set_of(tree, "(+) gh"), set_of(tree, "(+) wf")],
                [
                    Some(vec![layer("(=1)", false), layer("(!) gh", true)]),
                    Some(vec![layer("(=1)", false), layer("(!) wf", true)])
                ]
            );
        }
        session.undo()?;
        assert_eq!(session.project.menu(menu).ok_or("menu")?, &replaced);
        Ok(())
    }

    /// M6.1584: a base and the layer clipped to it chosen together for Convert to Button are two buttons, as Encore makes
    /// them (docs/encore-behavior.md 9.139): the base's set holds the base alone, the clipped layer's its layer, no longer
    /// clipped (its button is as wide as it draws, past the base), the base's button first (it is lower), in whatever order
    /// they are given. Undone, the menu is as it was. Before, they were refused (M6.1553: the base's set took the clipped
    /// layer). Alone, the base takes it, as before (9.134).
    #[test]
    fn a_base_and_its_clipped_layer_chosen_together_are_two_buttons() -> Result<(), Box<dyn Error>>
    {
        let dir = disccraft_test_support::TempDir::new("psd-layer-buttons-clipped")?;
        let path = dir.join("Clipped.psd");
        write_menu_psd(
            &path,
            720,
            480,
            &[
                psd_raster("Background", psd_fill(0, 0, 720, 480, [20, 30, 90, 255])),
                psd_raster("cb", psd_fill(100, 100, 300, 200, [60, 60, 200, 255])),
                psd_raster("cc", psd_fill(150, 120, 400, 180, [60, 200, 60, 255])),
            ],
        )?;
        // The clipping byte of cc's record (after its blend mode's "8BIM" and key, and its opacity), the third from the
        // bottom.
        let mut bytes = std::fs::read(&path)?;
        let records: Vec<usize> = (bytes.windows(8).enumerate())
            .filter(|(_, at)| *at == b"8BIMnorm")
            .map(|(at, _)| at)
            .collect();
        let clipping = records.get(2).ok_or("three layer records")? + 9;
        *bytes.get_mut(clipping).ok_or("clipping")? = 1;
        std::fs::write(&path, bytes)?;
        let mut session = Session::new();
        let imported = session.execute(
            "menu.import",
            &serde_json::json!({ "path": path.to_string_lossy() }),
        )?;
        let menu = MenuId(value_u64(&imported, "menu")?);
        let tree = disccraft_photo::psd_layer_tree(&path)?;
        let id = |name: &str| {
            psd_node(&tree, name)
                .and_then(|node| node.id)
                .ok_or(name.to_owned())
        };
        let (cb, cc) = (id("cb")?, id("cc")?);
        let before = session.project.clone();
        for layers in [[cb, cc], [cc, cb]] {
            let made = session.execute(
                "menu.convertPsdLayersToButtons",
                &serde_json::json!({"menu": menu.0, "layers": layers}),
            )?;
            assert_eq!(made.get("buttons"), Some(&serde_json::json!([0, 1])));
            let page = session.project.menu(menu).ok_or("menu")?.clone();
            let buttons: Vec<(&str, u16, u16, u16, u16)> = (page.buttons.iter())
                .map(|button| {
                    let rect = button.rect;
                    (button.name.as_str(), rect.x, rect.y, rect.w, rect.h)
                })
                .collect();
            assert_eq!(
                buttons,
                [("cb", 100, 100, 200, 100), ("cc", 150, 120, 250, 60)],
                "{layers:?}"
            );
            let tree = disccraft_photo::psd_layer_tree_with_sets(
                &path,
                &disccraft_menu::layer_sets(&page),
            )?;
            let names = |set: &str| -> Vec<String> {
                psd_node(&tree, set)
                    .map(|set| set.children.iter().map(|node| node.name.clone()).collect())
                    .unwrap_or_default()
            };
            assert_eq!(
                [names("(+) cb"), names("(+) cc")],
                [["(=1)", "cb"], ["(=1)", "cc"]],
                "{layers:?}"
            );
            session.undo()?;
            assert_eq!(session.project, before);
        }
        // Alone, the base takes it.
        session.execute(
            "menu.convertPsdLayersToButtons",
            &serde_json::json!({"menu": menu.0, "layers": [cb]}),
        )?;
        let page = session.project.menu(menu).ok_or("menu")?.clone();
        let tree =
            disccraft_photo::psd_layer_tree_with_sets(&path, &disccraft_menu::layer_sets(&page))?;
        let names: Vec<String> = psd_node(&tree, "(+) cb")
            .map(|set| set.children.iter().map(|node| node.name.clone()).collect())
            .unwrap_or_default();
        assert_eq!(names, ["(=1)", "cc", "cb"]);
        Ok(())
    }

    /// M6.1535: a layer the pages of a PSD share (one above their groups that is no button) made a button on the
    /// first page is a set at the top level, a top-level set being the first page's button (docs/encore-behavior.md
    /// 9.5g): the first page looks as it did, the later page no longer shows it, and the PSD written out of either page
    /// has the set once. Undone, both pages are as they were. A later page does not make it. Encore does the same
    /// (M6.1584, 9.139).
    #[test]
    fn a_layer_the_pages_share_made_a_button_is_the_first_pages() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("psd-layer-buttons-pages")?;
        let path = dir.join("Pages.psd");
        let button = |name: &str, x: u32| {
            psd_group(
                name,
                vec![psd_raster(
                    "art",
                    psd_fill(x, 300, x + 100, 340, [0, 0, 255, 255]),
                )],
            )
        };
        write_menu_psd(
            &path,
            720,
            480,
            &[
                psd_raster("Background", psd_fill(0, 0, 720, 480, [255, 255, 255, 255])),
                button("(+) A", 100),
                psd_group("(#) Two", vec![button("(+) B", 400)]),
                psd_raster("Logo", psd_fill(300, 40, 420, 100, [200, 30, 30, 255])),
            ],
        )?;
        let mut session = Session::new();
        let imported = session.execute(
            "menu.import",
            &serde_json::json!({ "path": path.to_string_lossy() }),
        )?;
        let first = MenuId(value_u64(&imported, "menu")?);
        let second = (session.project.menu_pages(first).get(1).copied()).ok_or("page")?;
        let tree = disccraft_photo::psd_layer_tree(&path)?;
        let logo = psd_node(&tree, "Logo")
            .and_then(|node| node.id)
            .ok_or("Logo")?;
        let saved = session.project.clone();
        let before = [menu_looks(&session, first)?, menu_looks(&session, second)?];
        assert_eq!(drawn_pixel(&session, second, 360, 70)?, [200, 30, 30]);
        let refused = session
            .execute(
                "menu.convertPsdLayersToButtons",
                &serde_json::json!({"menu": second.0, "layers": [logo]}),
            )
            .err();
        assert!(
            refused.is_some_and(|error| error.contains("later page")),
            "on the later page"
        );
        assert_eq!(session.project, saved);
        session.execute(
            "menu.convertPsdLayersToButtons",
            &serde_json::json!({"menu": first.0, "layers": [logo]}),
        )?;
        let count = |menu: MenuId| session.project.menu(menu).map(|page| page.buttons.len());
        assert_eq!((count(first), count(second)), (Some(2), Some(1)));
        assert!(
            menu_looks(&session, first)? == before[0],
            "the first page looks the same"
        );
        assert_eq!(drawn_pixel(&session, second, 360, 70)?, [255, 255, 255]);
        for (name, page) in [("first", first), ("second", second)] {
            let exported = dir.join(format!("{name}.psd"));
            let shown = session.project.menu(page).ok_or("menu")?.clone();
            disccraft_menu::export_menu_psd(&session.project, &shown, None, &exported)?;
            let mut layers = Vec::new();
            tree_layers(&disccraft_photo::psd_layer_tree(&exported)?, &mut layers);
            let names: Vec<&str> = layers.iter().map(|(name, _)| name.as_str()).collect();
            assert_eq!(
                names,
                [
                    "(+) Logo",
                    "(=1)",
                    "Logo",
                    "(#) Two",
                    "(+) B",
                    "art",
                    "(+) A",
                    "art",
                    "Background"
                ],
                "{name}"
            );
        }
        session.undo()?;
        assert_eq!(session.project, saved);
        assert!(
            [menu_looks(&session, first)?, menu_looks(&session, second)?] == before,
            "undone"
        );
        Ok(())
    }

    /// M6.1523, Encore CS6 2026-12-25 (docs/encore-behavior.md 9.133): the PSD written for a menu whose layers were made
    /// buttons has each set once, with the ids the menu gave it (the layer keeps its own); saved again in PhotoCraft and
    /// taken in, the sets are the PSD's own (the menu's list is emptied, not made twice) and the buttons keep their
    /// numbers and links, a set moved to the top of the stack too, and a set added comes after them (Encore's Edit Menu
    /// in Photoshop). Before, the buttons took the PSD's order (M10.46).
    #[test]
    fn psd_layers_made_buttons_are_written_and_taken_in_once() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("psd-layer-buttons-written")?;
        let (mut session, menu) = menu_of_psd_layers(&dir)?;
        let deco = psd_layer_id(&dir, "Deco")?;
        session.execute(
            "menu.convertPsdLayersToButtons",
            &serde_json::json!({"menu": menu.0, "layers": [deco]}),
        )?;
        let link = Link::Timeline {
            id: disccraft_project::TimelineId(7),
            chapter: 0,
        };
        let page = session.project.menu_mut(menu).ok_or("menu")?;
        page.buttons[2].link = link.clone();
        let set = page.psd_layer_sets[0];
        let page = page.clone();
        let written = dir.join("written.psd");
        disccraft_menu::export_menu_psd(&session.project, &page, None, &written)?;
        let tree = disccraft_photo::psd_layer_tree(&written)?;
        fn all(nodes: &[disccraft_photo::PsdTreeNode], out: &mut Vec<(String, Option<u32>)>) {
            for node in nodes {
                out.push((node.name.clone(), node.id));
                all(&node.children, out);
            }
        }
        let mut layers = Vec::new();
        all(&tree, &mut layers);
        let sets: Vec<&(String, Option<u32>)> = layers
            .iter()
            .filter(|(name, _)| name == "(+) Deco")
            .collect();
        assert_eq!(sets, [&("(+) Deco".to_owned(), Some(set.set))]);
        let deco_set = psd_node(&tree, "(+) Deco").ok_or("set")?;
        let children: Vec<(&str, Option<u32>)> = deco_set
            .children
            .iter()
            .map(|node| (node.name.as_str(), node.id))
            .collect();
        assert_eq!(
            children,
            [("(=1)", Some(set.highlight)), ("Deco", Some(deco))]
        );
        let mut ids: Vec<u32> = layers.iter().filter_map(|(_, id)| *id).collect();
        let count = ids.len();
        ids.sort_unstable();
        ids.dedup();
        assert_eq!(ids.len(), count, "the ids are the layers' own");
        // The written PSD read with the menu's sets again (a menu whose PSD was replaced by it): not made twice.
        let again = disccraft_photo::psd_layer_tree_with_sets(
            &written,
            &disccraft_menu::layer_sets(&page),
        )?;
        let mut twice = Vec::new();
        all(&again, &mut twice);
        assert_eq!(twice, layers);

        // Saved again in PhotoCraft and taken in.
        let saved = dir.join("saved.psd");
        let document = disccraft_photo::import_document(&written, &std::fs::read(&written)?)?;
        disccraft_photo::save_document(&document, "psd", &saved)?;
        session.execute(
            "menu.applyPsd",
            &serde_json::json!({"menu": menu.0, "path": saved.to_string_lossy()}),
        )?;
        let taken = session.project.menu(menu).ok_or("menu")?;
        assert!(taken.psd_layer_sets.is_empty());
        let names: Vec<&str> = taken
            .buttons
            .iter()
            .map(|button| button.name.as_str())
            .collect();
        assert_eq!(names, ["One", "Two", "Deco"]);
        assert_eq!(taken.buttons[2].link, link);
        let tree = disccraft_photo::psd_layer_tree(&saved)?;
        let mut kept = Vec::new();
        all(&tree, &mut kept);
        assert_eq!(
            kept.iter().filter(|(name, _)| name == "(+) Deco").count(),
            1,
            "{kept:?}"
        );
        assert_eq!(
            taken.buttons[2].psd_layer,
            psd_node(&tree, "(+) Deco").and_then(|node| node.id)
        );

        // Its set moved to the top in an editor and another added: the buttons keep their numbers, the new one after.
        let edited = dir.join("edited.psd");
        let set = |name: &str, x: u32, colour: [u8; 4]| {
            psd_group(
                &format!("(+) {name}"),
                vec![psd_raster(name, psd_fill(x, 100, x + 200, 160, colour))],
            )
        };
        write_menu_psd(
            &edited,
            720,
            480,
            &[
                psd_raster("Background", psd_fill(0, 0, 720, 480, [20, 30, 90, 255])),
                set("One", 100, [220, 40, 40, 255]),
                set("Two", 420, [40, 200, 40, 255]),
                set("New", 260, [40, 40, 200, 255]),
                psd_group(
                    "(+) Deco",
                    vec![psd_raster(
                        "Deco",
                        psd_fill(100, 220, 620, 240, [255, 255, 255, 255]),
                    )],
                ),
            ],
        )?;
        session.project.menu_mut(menu).ok_or("menu")?.default_button = 2;
        session.execute(
            "menu.applyPsd",
            &serde_json::json!({"menu": menu.0, "path": edited.to_string_lossy()}),
        )?;
        let taken = session.project.menu(menu).ok_or("menu")?;
        let names: Vec<&str> = taken
            .buttons
            .iter()
            .map(|button| button.name.as_str())
            .collect();
        assert_eq!(names, ["One", "Two", "Deco", "New"]);
        assert_eq!(taken.buttons[2].link, link);
        assert_eq!(taken.buttons[3].link, Link::NotSet);
        assert_eq!(taken.default_button, 2);
        Ok(())
    }

    /// M6.1523: the ids a menu gave the sets made of its PSD's layers taken in the PSD since (another PSD put in its
    /// place, a layer added with that id outside): the set is not made, the PSD's layer stays as it is (a set of that
    /// id is the button's set); another PSD made the background, the list goes with the PSD (M6.1514). Lists of sets
    /// out of reason (ids not there, the same id twice, rings of sets, many) are left out, and nothing fails.
    #[test]
    fn psd_layer_sets_out_of_reason_are_left_out() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("psd-layer-buttons-taken")?;
        let (mut session, menu) = menu_of_psd_layers(&dir)?;
        let before = menu_looks(&session, menu)?;
        let tree = disccraft_photo::psd_layer_tree(&dir.join("Layers.psd"))?;
        let deco = psd_layer_id(&dir, "Deco")?;
        let title_a = psd_layer_id(&dir, "Title A")?;
        let spare = psd_layer_id(&dir, "Spare")?;
        let two = psd_node(&tree, "(+) Two")
            .and_then(|node| node.id)
            .ok_or("Two")?;
        let set = |layer: u32, set: u32, highlight: u32| disccraft_project::PsdLayerSet {
            layer,
            set,
            highlight,
            color: [255, 0, 0],
        };
        let mut junk = vec![
            // Ids the PSD has.
            set(deco, two, 9000),
            set(deco, 9000, spare),
            // Not three ids.
            set(deco, deco, 9001),
            set(deco, 9001, 9001),
            // No such layer, a set, a group's.
            set(9999, 9002, 9003),
            set(two, 9004, 9005),
            // A ring: the second wraps the first's set.
            set(title_a, 9006, 9007),
            set(9006, 9008, 9009),
            set(9008, 9006, 9010),
        ];
        junk.extend((0..10_000u32).map(|index| set(deco, 20_000 + index * 2, 20_001 + index * 2)));
        session.project.menu_mut(menu).ok_or("menu")?.psd_layer_sets = junk;
        let page = session.project.menu(menu).ok_or("menu")?.clone();
        let sets = disccraft_menu::layer_sets(&page);
        assert_eq!(sets.len(), disccraft_photo::MOST_LAYER_SETS);
        let tree = disccraft_photo::psd_layer_tree_with_sets(&dir.join("Layers.psd"), &sets)?;
        let mut made = Vec::new();
        fn sets_of(nodes: &[disccraft_photo::PsdTreeNode], out: &mut Vec<(String, Option<u32>)>) {
            for node in nodes {
                if node.button.is_some() {
                    out.push((node.name.clone(), node.id));
                }
                sets_of(&node.children, out);
            }
        }
        sets_of(&tree, &mut made);
        // Title A's set made once; Deco's of the first good ids (the others for the same layer find it in a set).
        let one = psd_node(&tree, "(+) One").and_then(|node| node.id);
        assert_eq!(
            made,
            [
                ("(+) Two".to_owned(), Some(two)),
                ("(+) One".to_owned(), one),
                ("(+) Title A".to_owned(), Some(9006)),
                ("(+) Deco".to_owned(), Some(20_000)),
            ]
        );
        // No button draws them: drawn where the layers are.
        assert_eq!(drawn_pixel(&session, menu, 360, 230)?, [255, 255, 255]);
        assert_eq!(drawn_pixel(&session, menu, 200, 415)?, [240, 220, 40]);
        assert_eq!(menu_looks(&session, menu)?[0].len(), before[0].len());
        disccraft_menu::export_menu_psd(&session.project, &page, None, &dir.join("junk.psd"))?;
        disccraft_photo::psd_layer_boxes_with_sets(&dir.join("Layers.psd"), (&[], &[]), &sets)?;

        // Another PSD of the same ids: the sets go with the old one.
        session
            .project
            .menu_mut(menu)
            .ok_or("menu")?
            .psd_layer_sets
            .clear();
        session.execute(
            "menu.convertPsdLayersToButtons",
            &serde_json::json!({"menu": menu.0, "layers": [deco]}),
        )?;
        let made = session.project.menu(menu).ok_or("menu")?.psd_layer_sets[0];
        let other = dir.join("Other.psd");
        write_menu_psd(
            &other,
            720,
            480,
            &[psd_raster(
                "Background",
                psd_fill(0, 0, 720, 480, [90, 30, 20, 255]),
            )],
        )?;
        let asset = session.execute(
            "asset.import",
            &serde_json::json!({ "path": other.to_string_lossy() }),
        )?;
        session.execute(
            "menu.setBackground",
            &serde_json::json!({"menu": menu.0, "asset": value_u64(&asset, "asset")?}),
        )?;
        assert!(
            session
                .project
                .menu(menu)
                .ok_or("menu")?
                .psd_layer_sets
                .is_empty()
        );
        session.undo()?;
        assert_eq!(
            session.project.menu(menu).ok_or("menu")?.psd_layer_sets,
            [made]
        );

        // A layer added outside with the set's id: the set is not made, the layer is drawn as it is; a set added with it
        // is the button's.
        let outside = |set: &str| -> Result<(), Box<dyn Error>> {
            write_menu_psd(
                &dir.join("Layers.psd"),
                720,
                480,
                &[
                    psd_raster("Background", psd_fill(0, 0, 720, 480, [20, 30, 90, 255])),
                    psd_raster("Deco", psd_fill(100, 220, 620, 240, [255, 255, 255, 255])),
                    disccraft_photo::PsdLayer::Group {
                        name: set.to_owned(),
                        id: Some(made.set),
                        children: vec![psd_raster(
                            "Extra",
                            psd_fill(500, 20, 560, 60, [0, 200, 0, 255]),
                        )],
                    },
                ],
            )?;
            Ok(())
        };
        outside("Extra")?;
        let page = session.project.menu(menu).ok_or("menu")?.clone();
        let sets = disccraft_menu::layer_sets(&page);
        let tree = disccraft_photo::psd_layer_tree_with_sets(&dir.join("Layers.psd"), &sets)?;
        let mut found = Vec::new();
        sets_of(&tree, &mut found);
        assert_eq!(found, []);
        assert_eq!(
            psd_node(&tree, "Extra").and_then(|node| node.id),
            Some(made.set)
        );
        assert_eq!(drawn_pixel(&session, menu, 360, 230)?, [255, 255, 255]);
        assert_eq!(drawn_pixel(&session, menu, 530, 40)?, [0, 200, 0]);
        outside("(+) Extra")?;
        let tree = disccraft_photo::psd_layer_tree_with_sets(&dir.join("Layers.psd"), &sets)?;
        let mut found = Vec::new();
        sets_of(&tree, &mut found);
        assert_eq!(found, [("(+) Extra".to_owned(), Some(made.set))]);
        let page = session.project.menu(menu).ok_or("menu")?;
        assert!(disccraft_menu::draws_psd_set(&session.project, page, 2));
        Ok(())
    }

    /// The names and ids of the layers of a PSD's layer tree, the top one first, each group before its layers.
    fn tree_layers(nodes: &[disccraft_photo::PsdTreeNode], out: &mut Vec<(String, Option<u32>)>) {
        for node in nodes {
            out.push((node.name.clone(), node.id));
            tree_layers(&node.children, out);
        }
    }

    /// M6.1524, Encore CS6 2026-12-25 (docs/encore-behavior.md 9.132, 9.133): Object ▸ Convert to Replacement Layer on
    /// layers of a menu's PSD chosen with the Direct Selection tool (`menu.convertPsdLayersToReplacementLayers`) puts
    /// `(!)` in front of each one's name, in a button set or not, a hidden one too, on every page, in one undo ("Convert
    /// to Replacement Layers"); the buttons stay and the menu looks as it did on the monitor and the disc. The menu's PSD
    /// is written with the names (a layer made a button too in its set), and taken in again it brings them once, the
    /// buttons kept. A layer the PSD does not have, a group, a highlight, the locked bottom layer and one made already are
    /// refused; another PSD takes them away. Before, the command did not exist (the PSD's layers kept their names).
    #[test]
    fn psd_layers_made_replacement_layers_are_named_so() -> Result<(), Box<dyn Error>> {
        use disccraft_photo::PsdLayer;
        let dir = disccraft_test_support::TempDir::new("psd-layer-replacements")?;
        let (mut session, menu) = menu_of_psd_layers(&dir)?;
        let (deco, spare, art) = (
            psd_layer_id(&dir, "Deco")?,
            psd_layer_id(&dir, "Spare")?,
            psd_layer_id(&dir, "art")?,
        );
        let start = session.project.menu(menu).ok_or("menu")?.clone();
        let before = menu_looks(&session, menu)?;
        let convert = |session: &mut Session, layers: serde_json::Value| {
            session.execute(
                "menu.convertPsdLayersToReplacementLayers",
                &serde_json::json!({"menu": menu.0, "layers": layers}),
            )
        };
        let made = convert(&mut session, serde_json::json!([art, deco, spare]))?;
        assert_eq!(made["layers"], serde_json::json!([art, deco, spare]));
        assert_eq!(session.undo_label(), Some("Convert to Replacement Layers"));
        let page = session.project.menu(menu).ok_or("menu")?.clone();
        assert_eq!(page.psd_replacement_layers, [art, deco, spare]);
        assert_eq!(page.buttons, start.buttons);
        assert_eq!(
            menu_looks(&session, menu)?,
            before,
            "the menu looks as it did"
        );

        // Refused: made already, one the PSD does not have, a group, a highlight, not a list.
        let tree = disccraft_photo::psd_layer_tree(&dir.join("Layers.psd"))?;
        let titles = psd_node(&tree, "Titles").and_then(|node| node.id);
        let highlight = psd_layer_id(&dir, "(=1) hl")?;
        let mut refused = vec![
            (serde_json::json!([deco]), "a replacement layer already"),
            (serde_json::json!([9999]), "has no layer"),
            (serde_json::json!([highlight]), "highlight"),
            (serde_json::json!([]), "a list of layer ids"),
            (serde_json::json!(["Deco"]), "u32"),
        ];
        if let Some(titles) = titles {
            refused.push((serde_json::json!([titles]), "has no layer"));
        }
        for (layers, why) in refused {
            let error = convert(&mut session, layers.clone())
                .err()
                .ok_or_else(|| format!("{layers} made"))?;
            assert!(error.contains(why), "{layers}: {error}");
        }
        assert_eq!(session.project.menu(menu).ok_or("menu")?, &page);

        // Written with the names, by the same ids; nothing else renamed.
        let written = dir.join("written.psd");
        disccraft_menu::export_menu_psd(&session.project, &page, None, &written)?;
        let mut layers = Vec::new();
        tree_layers(&disccraft_photo::psd_layer_tree(&written)?, &mut layers);
        let mut marked: Vec<&(String, Option<u32>)> = (layers.iter())
            .filter(|(name, _)| name.starts_with("(!)"))
            .collect();
        marked.sort();
        assert_eq!(
            marked,
            [
                &("(!) Deco".to_owned(), Some(deco)),
                &("(!) Spare".to_owned(), Some(spare)),
                &("(!) art".to_owned(), Some(art)),
            ]
        );
        assert!(
            !layers
                .iter()
                .any(|(name, _)| name == "Deco" || name == "Spare"),
            "{layers:?}"
        );
        // The art of a set, the set still one; the other set's as it was.
        let tree = disccraft_photo::psd_layer_tree(&written)?;
        let mut sets: Vec<(bool, Vec<String>)> = ["(+) One", "(+) Two"]
            .iter()
            .filter_map(|set| psd_node(&tree, set))
            .map(|set| {
                let mut names: Vec<String> =
                    set.children.iter().map(|node| node.name.clone()).collect();
                names.sort();
                (set.children.iter().any(|node| node.id == Some(art)), names)
            })
            .collect();
        sets.sort();
        assert_eq!(
            sets,
            [
                (false, vec!["(=1) hl".to_owned(), "art".to_owned()]),
                (true, vec!["(!) art".to_owned(), "(=1) hl".to_owned()]),
            ]
        );
        session.undo()?;
        assert!(
            (session.project.menu(menu).ok_or("menu")?)
                .psd_replacement_layers
                .is_empty()
        );
        session.redo()?;

        // Saved again in PhotoCraft and taken in: the names once, as the PSD's own; the buttons kept.
        let saved = dir.join("saved.psd");
        let document = disccraft_photo::import_document(&written, &std::fs::read(&written)?)?;
        disccraft_photo::save_document(&document, "psd", &saved)?;
        session.execute(
            "menu.applyPsd",
            &serde_json::json!({"menu": menu.0, "path": saved.to_string_lossy()}),
        )?;
        let taken = session.project.menu(menu).ok_or("menu")?.clone();
        assert!(taken.psd_replacement_layers.is_empty());
        let names: Vec<&str> = (taken.buttons.iter())
            .map(|button| button.name.as_str())
            .collect();
        assert_eq!(names, ["One", "Two"]);
        let error = convert(&mut session, serde_json::json!([deco]))
            .err()
            .ok_or("made twice")?;
        assert!(error.contains("a replacement layer already"), "{error}");
        let again = dir.join("again.psd");
        disccraft_menu::export_menu_psd(&session.project, &taken, None, &again)?;
        let mut layers = Vec::new();
        tree_layers(&disccraft_photo::psd_layer_tree(&again)?, &mut layers);
        assert_eq!(
            layers
                .iter()
                .filter(|(name, _)| name.starts_with("(!)"))
                .count(),
            3,
            "{layers:?}"
        );
        assert!(!layers.iter().any(|(name, _)| name.contains("(!) (!)")));

        // A layer made a button, then a replacement layer: in its set.
        let (mut session, menu) = menu_of_psd_layers(&dir)?;
        session.execute(
            "menu.convertPsdLayersToButtons",
            &serde_json::json!({"menu": menu.0, "layers": [deco]}),
        )?;
        let made = session.project.menu(menu).ok_or("menu")?.psd_layer_sets[0];
        let before = menu_looks(&session, menu)?;
        convert(&mut session, serde_json::json!([deco]))?;
        assert_eq!(menu_looks(&session, menu)?, before);
        let page = session.project.menu(menu).ok_or("menu")?.clone();
        disccraft_menu::export_menu_psd(&session.project, &page, None, &written)?;
        let set = psd_node(&disccraft_photo::psd_layer_tree(&written)?, "(+) Deco")
            .map(|set| {
                (set.children.iter())
                    .map(|node| (node.name.clone(), node.id))
                    .collect::<Vec<_>>()
            })
            .ok_or("(+) Deco")?;
        assert_eq!(
            set,
            [
                ("(=1)".to_owned(), Some(made.highlight)),
                ("(!) Deco".to_owned(), Some(deco)),
            ]
        );

        // Another PSD: they go with the old one (undone, they are back); its Background is locked.
        let other = dir.join("Other.psd");
        write_menu_psd(
            &other,
            720,
            480,
            &[
                PsdLayer::Background {
                    rgba: [90, 30, 20, 255].repeat(720 * 480),
                },
                psd_raster("Deco", psd_fill(100, 220, 620, 240, [255, 255, 255, 255])),
            ],
        )?;
        let asset = session.execute(
            "asset.import",
            &serde_json::json!({ "path": other.to_string_lossy() }),
        )?;
        session.execute(
            "menu.setBackground",
            &serde_json::json!({"menu": menu.0, "asset": value_u64(&asset, "asset")?}),
        )?;
        assert!(
            (session.project.menu(menu).ok_or("menu")?)
                .psd_replacement_layers
                .is_empty()
        );
        let tree = disccraft_photo::psd_layer_tree(&other)?;
        let bottom = (tree.last().and_then(|node| node.id)).ok_or("bottom")?;
        let error = convert(&mut session, serde_json::json!([bottom]))
            .err()
            .ok_or("the Background made one")?;
        assert!(error.contains("locked bottom layer"), "{error}");
        session.undo()?;
        assert_eq!(
            (session.project.menu(menu).ok_or("menu")?).psd_replacement_layers,
            [deco]
        );
        Ok(())
    }

    /// A menu of a 720 x 480 PSD of NTSC's pixels as Encore's of docs/encore-behavior.md 9.133: its replacement layer
    /// "(!) p" (300, 40 to 460, 100), "q" made a replacement layer (M6.1524) and "a" made a button (M6.1523), in no set,
    /// and the set One; their ids.
    fn menu_of_replacement_layers(
        dir: &std::path::Path,
    ) -> Result<(Session, MenuId, [u32; 3]), Box<dyn Error>> {
        let path = dir.join("Replace.psd");
        write_menu_psd(
            &path,
            720,
            480,
            &[
                psd_raster("Background", psd_fill(0, 0, 720, 480, [20, 30, 90, 255])),
                psd_raster("(!) p", psd_fill(300, 40, 460, 100, [220, 40, 40, 255])),
                psd_raster("q", psd_fill(40, 300, 200, 360, [40, 200, 40, 255])),
                psd_raster("a", psd_fill(40, 150, 200, 210, [40, 40, 220, 255])),
                disccraft_photo::PsdLayer::Group {
                    name: "(+) One".to_owned(),
                    id: None,
                    children: vec![
                        psd_raster("art", psd_fill(420, 300, 620, 360, [200, 200, 40, 255])),
                        disccraft_photo::PsdLayer::Raster {
                            name: "(=1) hl".to_owned(),
                            rgba: psd_fill(420, 364, 620, 370, [255, 255, 255, 255]),
                            visible: false,
                        },
                    ],
                },
            ],
        )?;
        let mut session = Session::new();
        let imported = session.execute(
            "menu.import",
            &serde_json::json!({ "path": path.to_string_lossy() }),
        )?;
        let menu = MenuId(value_u64(&imported, "menu")?);
        let tree = disccraft_photo::psd_layer_tree(&path)?;
        let id = |name: &str| {
            psd_node(&tree, name)
                .and_then(|node| node.id)
                .ok_or("layer")
        };
        let (p, q, a) = (id("(!) p")?, id("q")?, id("a")?);
        session.execute(
            "menu.convertPsdLayersToButtons",
            &serde_json::json!({"menu": menu.0, "layers": [a]}),
        )?;
        session.execute(
            "menu.convertPsdLayersToReplacementLayers",
            &serde_json::json!({"menu": menu.0, "layers": [q]}),
        )?;
        Ok((session, menu, [p, q, a]))
    }

    /// A yellow PNG of `w` x `h` pixels at `name` in `dir`.
    fn yellow_still(
        dir: &std::path::Path,
        name: &str,
        (w, h): (u32, u32),
    ) -> Result<std::path::PathBuf, Box<dyn Error>> {
        let file = dir.join(name);
        let mut encoder = png::Encoder::new(std::fs::File::create(&file)?, w, h);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder
            .write_header()?
            .write_image_data(&[250, 250, 0].repeat((w * h) as usize))?;
        Ok(file)
    }

    /// `menu.replacePsdLayer` of `layer` of `menu`'s PSD with `asset`.
    fn replace_psd_layer(
        session: &mut Session,
        menu: MenuId,
        layer: u32,
        asset: disccraft_project::AssetId,
    ) -> crate::CommandResult {
        session.execute(
            "menu.replacePsdLayer",
            &serde_json::json!({"menu": menu.0, "layer": layer, "asset": asset.0}),
        )
    }

    /// `page` of [`menu_of_replacement_layers`] written, saved again in PhotoCraft and taken in: one of each set and
    /// replacement layer, the buttons in their order, the still drawn.
    fn replaced_taken_in_again(
        session: &mut Session,
        page: &disccraft_project::Menu,
        dir: &std::path::Path,
    ) -> Result<(), Box<dyn Error>> {
        let exported = dir.join("exported.psd");
        disccraft_menu::export_menu_psd(&session.project, page, None, &exported)?;
        let mut layers = Vec::new();
        tree_layers(&disccraft_photo::psd_layer_tree(&exported)?, &mut layers);
        for name in ["(!) p", "(!) q", "(+) a", "(+) One"] {
            let count = layers.iter().filter(|(found, _)| found == name).count();
            assert_eq!(count, 1, "{name}: {layers:?}");
        }
        let saved = dir.join("saved.psd");
        let photo = disccraft_photo::import_document(&exported, &std::fs::read(&exported)?)?;
        disccraft_photo::save_document(&photo, "psd", &saved)?;
        session.execute(
            "menu.applyPsd",
            &serde_json::json!({"menu": page.id.0, "path": saved.to_string_lossy()}),
        )?;
        let taken = session.project.menu(page.id).ok_or("menu")?;
        let names: Vec<&str> = (taken.buttons.iter())
            .map(|button| button.name.as_str())
            .collect();
        assert_eq!(names, ["One", "a"]);
        let mut layers = Vec::new();
        tree_layers(&disccraft_photo::psd_layer_tree(&saved)?, &mut layers);
        assert_eq!(layers.iter().filter(|(name, _)| name == "(+) a").count(), 1);
        assert_eq!(drawn_pixel(session, page.id, 380, 70)?, [250, 250, 0]);
        Ok(())
    }

    /// M6.1525, Encore CS6 2026-12-25 (docs/encore-behavior.md 9.133): a still dropped on a replacement layer of a menu's
    /// PSD (`menu.replacePsdLayer`; `(!)` in its name in the file, or made one: M6.1524) becomes its picture: Encore's 100
    /// x 100 one in the box 300, 40 to 460, 100 of a 720 x 480 PSD of 0.9091's pixels at 347, 40 to 412, 100, the name
    /// and id kept, in one undo ("Replace"). The menu's PSD is written again among the menu files with it, the other layers,
    /// the sets made of layers (M6.1523) and the names made (M6.1524) kept; a layer moved is replaced where it is shown
    /// (its move gone into the file). Saved again in PhotoCraft and taken in, the buttons keep their order and the sets
    /// are not made twice. A layer that is none, one the PSD does not have and an asset that is no still are refused.
    /// Before, the command did not exist (the still was placed over the menu as a new image).
    #[test]
    fn a_still_dropped_on_a_psds_replacement_layer_takes_its_place() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("psd-layer-replace")?;
        let (mut session, menu, [p, q, a]) = menu_of_replacement_layers(&dir)?;
        let square = (session.project).add_asset(&yellow_still(&dir, "square.png", (100, 100))?)?;
        let wide = (session.project).add_asset(&yellow_still(&dir, "wide.png", (200, 50))?)?;
        let start = session.project.menu(menu).ok_or("menu")?.clone();
        assert_eq!(drawn_pixel(&session, menu, 310, 70)?, [220, 40, 40]);

        // Encore's square in Encore's place; the layer's name and id kept. Made HD Anamorphic's 1.333 by Interpret
        // Footage, it is still put as its file has it (M6.1535: as Encore puts it, docs/encore-behavior.md 9.134).
        session.execute(
            "asset.setPixelAspect",
            &serde_json::json!({"asset": square.0, "aspect": [4, 3]}),
        )?;
        let done = replace_psd_layer(&mut session, menu, p, square)?;
        assert_eq!(done["place"], serde_json::json!([347, 40, 65, 60]));
        assert_eq!(session.undo_label(), Some("Replace"));
        let page = session.project.menu(menu).ok_or("menu")?.clone();
        let document = page.background.document().ok_or("document")?;
        assert_eq!(done["asset"], serde_json::json!(document.0));
        assert_ne!(Some(document), start.background.document());
        let written = session.project.assets.get(&document).ok_or("asset")?;
        assert!(written.menu_file);
        let written = std::path::PathBuf::from(&written.path);
        assert!(written.starts_with(session.menu_folder()), "{written:?}");
        let tree = disccraft_photo::psd_layer_tree(&written)?;
        assert_eq!(psd_node(&tree, "(!) p").and_then(|node| node.id), Some(p));
        let boxes = disccraft_photo::psd_layer_boxes(&written, &[], &[])?;
        let shown = boxes.iter().find(|found| found.id == p).ok_or("p")?;
        assert_eq!(shown.shown_box, [347, 40, 65, 60]);
        // The still, the layer's old pixels gone, q as it was.
        let drawn =
            [(380, 70), (310, 70), (100, 330)].map(|(x, y)| drawn_pixel(&session, menu, x, y).ok());
        assert_eq!(
            drawn,
            [Some([250, 250, 0]), Some([20, 30, 90]), Some([40, 200, 40])]
        );
        assert_eq!(page.buttons, start.buttons);
        assert_eq!(page.psd_layer_sets, start.psd_layer_sets);
        assert_eq!(page.psd_replacement_layers, [q]);

        // Undone: the PSD it was, the layer's pixels back; the file stays for the redo.
        session.undo()?;
        assert_eq!(session.project.menu(menu).ok_or("menu")?, &start);
        assert_eq!(drawn_pixel(&session, menu, 310, 70)?, [220, 40, 40]);
        session.redo()?;
        assert_eq!(drawn_pixel(&session, menu, 380, 70)?, [250, 250, 0]);

        // The layer made a replacement layer, moved 20 to the right: the wide still is as high as its box where it is
        // shown, standing out of it across (M6.1535: Encore's, docs/encore-behavior.md 9.134).
        let moved = serde_json::json!({"layer": q, "x": 60, "y": 300, "width": 160, "height": 60});
        session.execute(
            "menu.movePsdLayers",
            &serde_json::json!({"menu": menu.0, "layers": [moved]}),
        )?;
        let done = replace_psd_layer(&mut session, menu, q, wide)?;
        assert_eq!(done["place"], serde_json::json!([8, 300, 263, 60]));
        let page = session.project.menu(menu).ok_or("menu")?.clone();
        assert!(!page.psd_layer_places.iter().any(|placed| placed.layer == q));
        let drawn =
            [(140, 330), (250, 330), (3, 330)].map(|(x, y)| drawn_pixel(&session, menu, x, y).ok());
        assert_eq!(
            drawn,
            [Some([250, 250, 0]), Some([250, 250, 0]), Some([20, 30, 90])]
        );

        // Refused, the menu as it is: a layer that is none, one the PSD does not have, an asset that is no still (a PSD
        // is one) or none.
        let words = dir.join("words.srt");
        std::fs::write(&words, "1\n00:00:01,000 --> 00:00:02,000\nHi\n")?;
        let words = session.project.add_asset(&words)?;
        for (layer, asset, why) in [
            (a, square, "is no replacement layer"),
            (9_999, square, "has no layer"),
            (p, words, "is no still picture"),
            (p, disccraft_project::AssetId(9_999), "does not exist"),
        ] {
            let error = replace_psd_layer(&mut session, menu, layer, asset).err();
            assert!(
                error.as_ref().is_some_and(|error| error.contains(why)),
                "{layer} {asset:?}: {error:?}"
            );
        }
        assert_eq!(session.project.menu(menu).ok_or("menu")?, &page);
        replaced_taken_in_again(&mut session, &page, &dir)
    }

    /// A menu of a 720 x 480 PSD whose button set One holds the replacement layer "(!) art" (420, 300 to 620, 360) over a
    /// highlight narrower than it ("(=1) hl", 500, 364 to 540, 370); the ids of the two.
    fn menu_of_a_set_to_replace(
        dir: &std::path::Path,
    ) -> Result<(Session, MenuId, [u32; 2]), Box<dyn Error>> {
        let path = dir.join("Set.psd");
        write_menu_psd(
            &path,
            720,
            480,
            &[
                psd_raster("Background", psd_fill(0, 0, 720, 480, [20, 30, 90, 255])),
                disccraft_photo::PsdLayer::Group {
                    name: "(+) One".to_owned(),
                    id: None,
                    children: vec![
                        psd_raster("(!) art", psd_fill(420, 300, 620, 360, [200, 200, 40, 255])),
                        disccraft_photo::PsdLayer::Raster {
                            name: "(=1) hl".to_owned(),
                            rgba: psd_fill(500, 364, 540, 370, [255, 255, 255, 255]),
                            visible: false,
                        },
                    ],
                },
            ],
        )?;
        let mut session = Session::new();
        let imported = session.execute(
            "menu.import",
            &serde_json::json!({ "path": path.to_string_lossy() }),
        )?;
        let menu = MenuId(value_u64(&imported, "menu")?);
        let tree = disccraft_photo::psd_layer_tree(&path)?;
        let id = |name: &str| {
            psd_node(&tree, name)
                .and_then(|node| node.id)
                .ok_or("layer")
        };
        Ok((session, menu, [id("(!) art")?, id("(=1) hl")?]))
    }

    /// M6.1537: a still dropped on a replacement layer in a button set (`menu.replacePsdLayer`) leaves the set's button
    /// over the set as it is now, as when a layer of the set is moved or deleted: the still in the middle of the layer's
    /// box, and the menu drawn as its PSD is. Undone, the button is where it was. Before, the button kept the box the
    /// set had, and the set's picture, narrower now, was stretched over it (the still from 420 to 620).
    #[test]
    fn a_still_dropped_in_a_set_leaves_its_button_over_the_set() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("psd-set-replace")?;
        let (mut session, menu, [art, _]) = menu_of_a_set_to_replace(&dir)?;
        let square = (session.project).add_asset(&yellow_still(&dir, "square.png", (100, 100))?)?;
        let start = session.project.menu(menu).ok_or("menu")?.clone();
        let was = disccraft_project::Rect {
            x: 420,
            y: 300,
            w: 200,
            h: 70,
        };
        assert_eq!(start.buttons[0].content_box(), was);

        let done = replace_psd_layer(&mut session, menu, art, square)?;
        assert_eq!(done["place"], serde_json::json!([487, 300, 65, 60]));
        let page = session.project.menu(menu).ok_or("menu")?.clone();
        let written = (session.project.assets)
            .get(&page.background.document().ok_or("document")?)
            .map(|asset| std::path::PathBuf::from(&asset.path))
            .ok_or("asset")?;
        let set = disccraft_photo::load_psd_menu(&written)?.buttons;
        let set = set.first().ok_or("set")?;
        assert_eq!(
            (set.x, set.y, set.width, set.height),
            (487, 300, 65, 70),
            "the still and the highlight"
        );
        assert_eq!(
            page.buttons[0].content_box(),
            disccraft_project::Rect {
                x: 487,
                y: 300,
                w: 65,
                h: 70
            }
        );
        let drawn = [(430, 330), (520, 330), (610, 330)]
            .map(|(x, y)| drawn_pixel(&session, menu, x, y).ok());
        assert_eq!(
            drawn,
            [Some([20, 30, 90]), Some([250, 250, 0]), Some([20, 30, 90])],
            "the still in the middle of the layer's box, as the PSD has it"
        );
        session.undo()?;
        assert_eq!(session.project.menu(menu).ok_or("menu")?, &start);
        Ok(())
    }

    /// M6.1537: the replacement layers a project file gives a menu (`psdReplacementLayers`) are those whose names say
    /// nothing else: a highlight listed there is not written `(!) (=1) hl` into the menu's PSD (taken in again it was no
    /// highlight) and takes no still; a layer named a replacement layer in the file still does.
    #[test]
    fn a_highlight_a_file_lists_is_no_replacement_layer() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("psd-replace-hostile")?;
        let (mut session, menu, [art, highlight]) = menu_of_a_set_to_replace(&dir)?;
        let square = (session.project).add_asset(&yellow_still(&dir, "square.png", (100, 100))?)?;
        session
            .project
            .menu_mut(menu)
            .ok_or("menu")?
            .psd_replacement_layers = vec![highlight];
        let page = session.project.menu(menu).ok_or("menu")?.clone();
        let exported = dir.join("exported.psd");
        disccraft_menu::export_menu_psd(&session.project, &page, None, &exported)?;
        let mut layers = Vec::new();
        tree_layers(&disccraft_photo::psd_layer_tree(&exported)?, &mut layers);
        let names: Vec<&str> = layers.iter().map(|(name, _)| name.as_str()).collect();
        assert_eq!(names, ["(+) One", "(=1) hl", "(!) art", "Background"]);
        let refused = replace_psd_layer(&mut session, menu, highlight, square).err();
        assert!(
            refused
                .as_ref()
                .is_some_and(|error| error.contains("is no replacement layer")),
            "{refused:?}"
        );
        assert_eq!(session.project.menu(menu).ok_or("menu")?, &page);
        replace_psd_layer(&mut session, menu, art, square)?;
        Ok(())
    }

    /// M6.1537: stills dropped on one replacement layer again and again write the menu's PSD under its name numbered on
    /// ("Replace", "Replace-2", "Replace-3"): it was named after the one before ("Replace-2-2" and on, to 48 letters).
    #[test]
    fn a_psd_written_again_and_again_is_numbered_on() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("psd-replace-names")?;
        let (mut session, menu, [p, _, _]) = menu_of_replacement_layers(&dir)?;
        let square = (session.project).add_asset(&yellow_still(&dir, "square.png", (100, 100))?)?;
        let mut names = Vec::new();
        for _ in 0..3 {
            let done = replace_psd_layer(&mut session, menu, p, square)?;
            let document = disccraft_project::AssetId(value_u64(&done, "asset")?);
            let asset = session.project.assets.get(&document).ok_or("asset")?;
            let file = std::path::Path::new(&asset.path).file_name();
            names.push(file.map(|name| name.to_string_lossy().into_owned()));
        }
        assert_eq!(
            names,
            ["Replace.psd", "Replace-2.psd", "Replace-3.psd"].map(|name| Some(name.to_owned()))
        );
        Ok(())
    }

    /// Each of `refused`, as the layers of `menu.deletePsdLayers` on `menu`, is refused.
    fn deletes_refused(session: &mut Session, menu: MenuId, refused: &[serde_json::Value]) {
        for layers in refused {
            let params = serde_json::json!({"menu": menu.0, "layers": layers});
            assert!(
                session.execute("menu.deletePsdLayers", &params).is_err(),
                "{params}"
            );
        }
    }

    /// M6.1261 (docs/encore-behavior.md 9.45): a button set's eye is no PSD layer's (M6.1277: it changes nothing),
    /// and the eye of a `(=n)` layer in a set (the button's highlight) is not flipped, as in Encore; a layer the menu's
    /// PSD does not have, or an eye that is no boolean, is refused.
    #[test]
    fn a_button_sets_eye_is_not_a_psd_layers() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("psd-layer-eyes-refused")?;
        let (mut session, menu) = menu_of_psd_layers(&dir)?;
        let one = session.project.menu(menu).ok_or("menu")?.buttons[0].psd_layer;
        assert!(one.is_some());
        let set_one = serde_json::json!({"menu": menu.0, "layer": one, "hidden": true});
        assert!(session.execute("menu.setPsdLayerHidden", &set_one).is_err());
        assert!(set_psd_eye(&mut session, menu, "(+) One", true).is_err());
        // A button's highlight: Encore's eye of a `(=n)` layer in a set does not flip.
        assert!(set_psd_eye(&mut session, menu, "(=1) hl", false).is_err());
        let tree = disccraft_photo::psd_layer_tree(&dir.join("Layers.psd"))?;
        let highlight = psd_node(&tree, "(=1) hl").and_then(|node| node.id);
        let show = serde_json::json!({"menu": menu.0, "layer": highlight, "hidden": false});
        assert!(session.execute("menu.setPsdLayerHidden", &show).is_err());
        assert!(set_psd_eye(&mut session, menu, "Nothing", true).is_err());
        let bad = serde_json::json!({"menu": menu.0, "name": "Deco", "hidden": "yes"});
        assert!(session.execute("menu.setPsdLayerHidden", &bad).is_err());
        let unnamed = serde_json::json!({"menu": menu.0, "hidden": true});
        assert!(session.execute("menu.setPsdLayerHidden", &unnamed).is_err());
        assert!(
            session
                .project
                .menu(menu)
                .ok_or("menu")?
                .psd_layer_eyes
                .is_empty()
        );
        Ok(())
    }

    /// M6.1277, Encore CS6 2026-12-17 (docs/encore-behavior.md 9.45): the eye of a button set of a menu's PSD does not
    /// hide its button, nor a copy of it (M10.47 hid them); a button hidden so before is shown again by it, undoably,
    /// and stays hidden until then; a button DiscCraft added and a text are hidden by theirs as before.
    #[test]
    fn a_button_sets_eye_does_not_hide_its_button() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("psd-set-eye")?;
        let (mut session, menu) = menu_of_psd_layers(&dir)?;
        let eye = |kind: &str, index: usize, hidden: bool| serde_json::json!({"menu": menu.0, "kind": kind, "index": index, "hidden": hidden});
        assert!(
            session
                .execute("menu.setLayer", &eye("button", 0, true))
                .is_err()
        );
        assert!(psd_layers_shown(&session, menu)?[5]);
        // A copy of the button draws the same set: its eye is the set's too.
        let first = session.project.menu(menu).ok_or("menu")?.buttons[0].clone();
        let rect = serde_json::json!({"x": 100, "y": 300, "w": first.rect.w, "h": first.rect.h});
        session.execute(
            "menu.pasteButtons",
            &serde_json::json!({"menu": menu.0, "buttons": [
                {"label": first.label, "rect": rect, "button": serde_json::to_value(&first)?}
            ]}),
        )?;
        let copy = session.project.menu(menu).ok_or("menu")?.buttons.len() - 1;
        assert!(
            session
                .execute("menu.setLayer", &eye("button", copy, true))
                .is_err()
        );
        // DiscCraft's own button and text: their eyes hide them.
        session.execute(
            "menu.addButton",
            &serde_json::json!({"menu": menu.0, "label": "Own"}),
        )?;
        let own = session.project.menu(menu).ok_or("menu")?.buttons.len() - 1;
        session.execute("menu.setLayer", &eye("button", own, true))?;
        session.execute(
            "menu.addText",
            &serde_json::json!({"menu": menu.0, "text": "Hello", "x": 10, "y": 10}),
        )?;
        session.execute("menu.setLayer", &eye("text", 0, true))?;
        let hidden = |session: &Session, index: usize| {
            session
                .project
                .menu(menu)
                .and_then(|found| found.buttons.get(index))
                .map(|button| button.hidden)
        };
        assert_eq!(hidden(&session, own), Some(true));
        assert_eq!(
            hidden(&session, 0).zip(hidden(&session, copy)),
            Some((false, false))
        );

        // A project from before M6.1277 whose set's eye hid its button: it stays hidden, and shows again by the eye.
        session.project.menu_mut(menu).ok_or("menu")?.buttons[0].hidden = true;
        assert!(!psd_layers_shown(&session, menu)?[5]);
        session.execute("menu.setLayer", &eye("button", 0, false))?;
        assert_eq!(hidden(&session, 0), Some(false));
        assert!(psd_layers_shown(&session, menu)?[5]);
        session.execute("edit.undo", &serde_json::json!({}))?;
        assert_eq!(hidden(&session, 0), Some(true));
        assert!(
            session
                .execute("menu.setLayer", &eye("button", 0, true))
                .is_err()
        );
        Ok(())
    }

    /// M6.1702, Encore CS6 2026-12-30 (docs/encore-behavior.md 9.159): a click on the lock of a layer or group of a
    /// menu's PSD in the Layers panel locks or unlocks it on that menu, one step each ("Change Layer Lock"), set back as
    /// the PSD has it nothing is kept; a locked layer, and a layer of a locked group, is not moved, scaled, deleted nor
    /// made a button or a replacement layer (Encore's Direct Selection does not pick it); a button's highlight has no
    /// lock. The menu draws as before, and its PSD is written with the locks (all of Photoshop's, or none, as Encore
    /// writes them); a copy keeps them; the PSD edited outside taken in again brings its own, which the menu reads.
    /// Before, DiscCraft read no lock.
    #[test]
    fn a_psd_layers_lock_is_set_on_its_menu_written_and_taken_in() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("psd-layer-locks")?;
        let (mut session, menu) = menu_of_psd_layers(&dir)?;
        let tree = disccraft_photo::psd_layer_tree(&dir.join("Layers.psd"))?;
        let id = |name: &str| -> Result<u32, Box<dyn Error>> {
            Ok(psd_node(&tree, name)
                .and_then(|node| node.id)
                .ok_or(name.to_owned())?)
        };
        let two_art = set_art(&tree, "(+) Two")
            .and_then(|(id, _)| id)
            .ok_or("Two's art")?;
        let (deco, title_a) = (id("Deco")?, id("Title A")?);
        let lock = |session: &mut Session, name: &str, locked: bool| {
            session.execute(
                "menu.setPsdLayerLocked",
                &serde_json::json!({"menu": menu.0, "name": name, "locked": locked}),
            )
        };
        let locks =
            |session: &Session| -> Result<Vec<disccraft_project::PsdLayerLock>, Box<dyn Error>> {
                Ok(session
                    .project
                    .menu(menu)
                    .ok_or("menu")?
                    .psd_layer_locks
                    .clone())
            };
        let shown = psd_layers_shown(&session, menu)?;
        let place = |layer: u32| {
            serde_json::json!({"menu": menu.0, "layers": [
                {"layer": layer, "x": 10, "y": 10, "width": 40, "height": 20}]})
        };
        let refused = |session: &mut Session, layer: u32| -> Vec<bool> {
            let layers = serde_json::json!({"menu": menu.0, "layers": [layer]});
            [
                session.execute("menu.movePsdLayers", &place(layer)),
                session.execute("menu.scalePsdLayers", &place(layer)),
                session.execute("menu.deletePsdLayers", &layers),
                session.execute("menu.convertPsdLayersToButtons", &layers),
                session.execute("menu.convertPsdLayersToReplacementLayers", &layers),
            ]
            .map(|done| done.is_err_and(|error| error.contains("is locked")))
            .to_vec()
        };

        // Deco locked: one step, undone and done again; drawn as before, and no longer the PSD as the menu is.
        assert_eq!(lock(&mut session, "Deco", true)?["layer"], deco);
        assert_eq!(session.undo_label(), Some("Change Layer Lock"));
        assert_eq!(
            locks(&session)?,
            [disccraft_project::PsdLayerLock {
                layer: deco,
                locked: true
            }]
        );
        assert_eq!(psd_layers_shown(&session, menu)?, shown);
        let page = session.project.menu(menu).ok_or("menu")?;
        assert!(!disccraft_menu::document_shows_menu(&session.project, page));
        session.undo()?;
        assert!(locks(&session)?.is_empty());
        session.redo()?;
        let saved = session.project.clone();
        assert_eq!(refused(&mut session, deco), [true; 5]);
        assert_eq!(session.project, saved, "nothing done");

        // A group locked: its layers with it (a button set's art too); its highlight has no lock.
        let _ = lock(&mut session, "Titles", true)?;
        let _ = lock(&mut session, "(+) Two", true)?;
        assert_eq!(refused(&mut session, title_a), [true; 5]);
        let (moved, deleted) = (
            session.execute("menu.movePsdLayers", &place(two_art)),
            session.execute(
                "menu.deletePsdLayers",
                &serde_json::json!({"menu": menu.0, "layers": [two_art]}),
            ),
        );
        assert!(moved.is_err_and(|error| error.contains("is locked")));
        assert!(deleted.is_err_and(|error| error.contains("is locked")));
        let highlight = psd_node(&tree, "(+) Two")
            .and_then(|set| set.children.iter().find(|node| node.name == "(=1) hl"))
            .and_then(|node| node.id)
            .ok_or("Two's highlight")?;
        let lit = session.execute(
            "menu.setPsdLayerLocked",
            &serde_json::json!({"menu": menu.0, "layer": highlight, "locked": true}),
        );
        assert!(lit.is_err_and(|error| error.contains("highlight")));
        // A layer unlocked again as the PSD has it: nothing kept for it.
        let _ = lock(&mut session, "Spare", true)?;
        assert_eq!(locks(&session)?.len(), 4);
        let _ = lock(&mut session, "Spare", false)?;
        assert_eq!(locks(&session)?.len(), 3);
        assert!(lock(&mut session, "Nothing", true).is_err());

        // Written out: Deco, Titles and Two locked, the others not; drawn the same.
        let written = dir.join("written.psd");
        let page = session.project.menu(menu).ok_or("menu")?.clone();
        disccraft_menu::export_menu_psd(&session.project, &page, None, &written)?;
        let out = disccraft_photo::psd_layer_tree(&written)?;
        let locked = |name: &str| psd_node(&out, name).map(|node| node.locked);
        assert_eq!(
            [
                "Deco",
                "Titles",
                "(+) Two",
                "Spare",
                "Title A",
                "(+) One",
                "Background"
            ]
            .map(locked),
            [
                Some(true),
                Some(true),
                Some(true),
                Some(false),
                Some(false),
                Some(false),
                Some(false)
            ]
        );

        // A copy keeps the locks.
        let made = session.execute(
            "project.duplicate",
            &serde_json::json!({"kind": "menu", "id": menu.0}),
        )?;
        let copy = MenuId(value_u64(&made, "id")?);
        assert_eq!(
            session.project.menu(copy).ok_or("copy")?.psd_layer_locks,
            locks(&session)?
        );

        // The PSD edited outside (here: the one written) taken in again: its own locks hold, nothing set on the menu;
        // Deco is still locked, and unlocked it is kept as the menu's.
        session.execute(
            "menu.applyPsd",
            &serde_json::json!({"menu": menu.0, "path": written.to_string_lossy()}),
        )?;
        assert!(locks(&session)?.is_empty());
        assert_eq!(psd_layers_shown(&session, menu)?, shown);
        let saved = session.project.clone();
        assert_eq!(refused(&mut session, deco), [true; 5]);
        assert_eq!(session.project, saved);
        let _ = lock(&mut session, "Deco", false)?;
        assert_eq!(
            locks(&session)?,
            [disccraft_project::PsdLayerLock {
                layer: deco,
                locked: false
            }]
        );
        let moved = session.execute("menu.movePsdLayers", &place(deco))?;
        assert_eq!(moved["layers"], serde_json::json!([deco]));
        Ok(())
    }

    /// M6.1261 (docs/encore-behavior.md 9.45): a menu's PSD is written with its eyes (Encore writes them into its copy
    /// of the PSD), a copy of the menu keeps them and its own change stays its own, and the PSD edited outside taken
    /// in again brings its own eyes.
    #[test]
    fn a_psd_menus_eyes_are_written_copied_and_taken_in() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("psd-layer-eyes-written")?;
        let (mut session, menu) = menu_of_psd_layers(&dir)?;
        set_psd_eye(&mut session, menu, "Spare", false)?;
        set_psd_eye(&mut session, menu, "Title A", true)?;
        let source = disccraft_photo::psd_layer_tree(&dir.join("Layers.psd"))?;
        let one_art = set_art(&source, "(+) One")
            .and_then(|(id, _)| id)
            .ok_or("One's art")?;
        session.execute(
            "menu.setPsdLayerHidden",
            &serde_json::json!({"menu": menu.0, "layer": one_art, "hidden": true}),
        )?;
        let now = psd_layers_shown(&session, menu)?;
        assert_eq!(now, [true, true, true, false, true, false]);

        // Written out: Spare shown, Title A and One's art hidden, the others as they were.
        let written = dir.join("written.psd");
        let page = session.project.menu(menu).ok_or("menu")?.clone();
        disccraft_menu::export_menu_psd(&session.project, &page, None, &written)?;
        let tree = disccraft_photo::psd_layer_tree(&written)?;
        let visible = |name: &str| psd_node(&tree, name).map(|node| node.visible);
        assert_eq!(visible("Spare"), Some(true));
        assert_eq!(visible("Deco"), Some(true));
        assert_eq!(visible("Title A"), Some(false));
        assert_eq!(visible("Titles"), Some(true));
        assert_eq!(
            set_art(&tree, "(+) One").map(|(_, shown)| shown),
            Some(false)
        );
        assert_eq!(
            set_art(&tree, "(+) Two").map(|(_, shown)| shown),
            Some(true)
        );

        // A copy keeps the eyes, and its own change stays its own.
        let made = session.execute(
            "project.duplicate",
            &serde_json::json!({"kind": "menu", "id": menu.0}),
        )?;
        let copy = MenuId(value_u64(&made, "id")?);
        assert_eq!(psd_layers_shown(&session, copy)?, now);
        set_psd_eye(&mut session, copy, "Deco", true)?;
        assert!(!psd_layers_shown(&session, copy)?[1]);
        assert!(
            psd_layers_shown(&session, menu)?[1],
            "the original keeps Deco"
        );

        // The PSD edited outside (here: the one written) taken in again: its own eyes hold, nothing set on the menu.
        session.execute(
            "menu.applyPsd",
            &serde_json::json!({"menu": menu.0, "path": written.to_string_lossy()}),
        )?;
        let taken = session.project.menu(menu).ok_or("menu")?;
        assert!(taken.psd_layer_eyes.is_empty());
        assert_eq!(psd_layers_shown(&session, menu)?, now);
        Ok(())
    }

    /// M6.1261 with M6.1259: a button set converted to an object is a plain group of the menu, and its eye and those of
    /// its layers, its `(=1)` layer shown now, are the menu's as any group's: drawn, and written into the menu's PSD.
    #[test]
    fn the_eyes_of_a_set_converted_to_an_object_are_the_menus() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("psd-object-eyes")?;
        let (mut session, menu) = menu_of_psd_layers(&dir)?;
        let source = dir.join("Layers.psd");
        let tree = disccraft_photo::psd_layer_tree(&source)?;
        let one = psd_node(&tree, "(+) One").ok_or("One")?;
        let (one_id, bar_id) = (
            one.id.ok_or("One's id")?,
            one.children
                .iter()
                .find(|node| node.name == "(=1) hl")
                .and_then(|node| node.id)
                .ok_or("the (=1) layer's id")?,
        );
        // One's `(=1)` layer, a white bar at y 164-170.
        let bar = |session: &Session| -> Result<bool, Box<dyn Error>> {
            Ok(drawn_pixel(session, menu, 200, 167)?
                .iter()
                .all(|value| *value > 200))
        };
        let eye = |session: &mut Session, layer: u32, hidden: bool| {
            session.execute(
                "menu.setPsdLayerHidden",
                &serde_json::json!({"menu": menu.0, "layer": layer, "hidden": hidden}),
            )
        };
        assert!(eye(&mut session, one_id, true).is_err(), "a button's set");
        session.execute(
            "menu.convertToObject",
            &serde_json::json!({"menu": menu.0, "button": 0}),
        )?;
        assert!(bar(&session)?, "the object shows its (=1) layer");
        assert!(psd_layers_shown(&session, menu)?[5]);

        eye(&mut session, bar_id, true)?;
        assert!(!bar(&session)?, "its (=1) layer hidden");
        assert!(psd_layers_shown(&session, menu)?[5], "its art still shown");
        eye(&mut session, one_id, true)?;
        assert!(!psd_layers_shown(&session, menu)?[5], "the object hidden");
        let written = dir.join("written.psd");
        let page = session.project.menu(menu).ok_or("menu")?.clone();
        disccraft_menu::export_menu_psd(&session.project, &page, None, &written)?;
        let tree = disccraft_photo::psd_layer_tree(&written)?;
        let object = psd_node(&tree, "One").ok_or("One as a plain group")?;
        assert!(!object.visible);
        assert_eq!(
            object
                .children
                .iter()
                .map(|node| (node.name.as_str(), node.visible))
                .collect::<Vec<_>>(),
            [("(=1) hl", false), ("art", true)]
        );

        // Shown again as the object shows it: no eye of the menu's left.
        eye(&mut session, one_id, false)?;
        eye(&mut session, bar_id, false)?;
        assert!(bar(&session)?);
        assert!(
            session
                .project
                .menu(menu)
                .ok_or("menu")?
                .psd_layer_eyes
                .is_empty()
        );
        Ok(())
    }

    /// M6.1259, Encore CS6 2026-12-16 (docs/encore-behavior.md 9.43): Convert to Object leaves a PSD button's set a
    /// plain group of the menu, its `(=1)` layer shown as part of the picture (white under the blue), and the menu's
    /// PSD has it so (no `(+)`, the `(=1)` layer visible), so that taken in again it stays an object and still shows
    /// the layer. Undo makes it a button again; a menu's copy keeps it an object, and a copy's own conversion leaves
    /// the menu it was copied from as it is. Before, only the set's shown layers stayed, and the PSD had it as a
    /// button set, a button again once taken in.
    #[test]
    fn a_psd_button_converted_to_an_object_is_a_plain_group() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("set-converted")?;
        let (mut session, menu) = menu_of_three_psd_sets(&dir)?;
        // The `(=1)` layers under One (y 164-170) and under Three (y 364-370): white when shown.
        let bars = |session: &Session, menu: MenuId| -> Result<[bool; 2], Box<dyn Error>> {
            let white = |[r, g, b]: [u8; 3]| r > 200 && g > 200 && b > 200;
            Ok([
                white(drawn_pixel(session, menu, 200, 167)?),
                white(drawn_pixel(session, menu, 200, 367)?),
            ])
        };
        let shows = |session: &Session| -> Result<bool, Box<dyn Error>> {
            let page = session.project.menu(menu).ok_or("menu")?;
            Ok(disccraft_menu::document_shows_menu(&session.project, page))
        };
        assert_eq!(
            bars(&session, menu)?,
            [false, false],
            "highlights, no pictures"
        );

        session.execute(
            "menu.convertToObject",
            &serde_json::json!({"menu": menu.0, "button": 2}),
        )?;
        assert_eq!(three_sets_shown(&session, menu)?, [true, true, true]);
        assert_eq!(
            bars(&session, menu)?,
            [false, true],
            "Three's (=1) layer is part of the picture now; One's is still its highlight"
        );
        assert!(
            !shows(&session)?,
            "its PSD still has the set as a button set"
        );

        // Written out, the set is a plain group named as the button was, its (=1) layer shown.
        let written = dir.join("written.psd");
        let page = session.project.menu(menu).ok_or("menu")?.clone();
        disccraft_menu::export_menu_psd(&session.project, &page, None, &written)?;
        let tree = disccraft_photo::psd_layer_tree(&written)?;
        let names: Vec<&str> = tree.iter().map(|node| node.name.as_str()).collect();
        assert_eq!(names, ["Three", "(+) Two", "(+) One", "Background"]);
        let shown = |node: &disccraft_photo::PsdTreeNode| -> Vec<(String, bool)> {
            node.children
                .iter()
                .map(|child| (child.name.clone(), child.visible))
                .collect()
        };
        assert_eq!(tree[0].button, None);
        assert_eq!(
            shown(&tree[0]),
            [("(=1) hl".to_owned(), true), ("art".to_owned(), true)]
        );
        assert_eq!(
            shown(&tree[1]),
            [("(=1) hl".to_owned(), false), ("art".to_owned(), true)],
            "a button's highlight stays hidden"
        );

        // Undo: a button again, its (=1) layer its highlight.
        session.undo()?;
        assert_eq!(session.project.menu(menu).ok_or("menu")?.buttons.len(), 3);
        assert_eq!(bars(&session, menu)?, [false, false]);
        assert!(shows(&session)?, "undone");

        // A copy of the menu keeps the object; converting One in the copy leaves the menu as it is.
        session.redo()?;
        let made = session.execute(
            "project.duplicate",
            &serde_json::json!({"kind": "menu", "id": menu.0}),
        )?;
        let copy = MenuId(value_u64(&made, "id")?);
        assert_eq!(bars(&session, copy)?, [false, true]);
        session.execute(
            "menu.convertToObject",
            &serde_json::json!({"menu": copy.0, "button": 0}),
        )?;
        assert_eq!(bars(&session, copy)?, [true, true]);
        assert_eq!(bars(&session, menu)?, [false, true]);

        // Taken in again, the written PSD keeps Three an object, its (=1) layer shown, with nothing listed.
        session.execute(
            "menu.applyPsd",
            &serde_json::json!({"menu": menu.0, "path": written.to_string_lossy()}),
        )?;
        let taken = session.project.menu(menu).ok_or("menu")?;
        let names: Vec<&str> = taken.buttons.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["One", "Two"]);
        assert!(taken.converted_psd_sets.is_empty());
        assert_eq!(three_sets_shown(&session, menu)?, [true, true, true]);
        assert_eq!(bars(&session, menu)?, [false, true]);
        Ok(())
    }

    /// M6.1263, Encore CS6 2026-12-17 (docs/encore-behavior.md 9.48): a PSD button moved, resized or turned before it
    /// is converted to an object stays where the button had it, as Encore's object does (Encore moves the set's layers
    /// with its button): on the menu (and so on the disc, which draws the menu so), with the eyes of the menu's layers
    /// (M6.1261), in the menu's PSD (its layers where the button had them) and in a menu made from that PSD. Undo makes
    /// it the moved button again. Before, the object went back to where the PSD has the set.
    #[test]
    fn a_moved_psd_button_converted_to_an_object_stays_where_it_was() -> Result<(), Box<dyn Error>>
    {
        let dir = disccraft_test_support::TempDir::new("set-moved-converted")?;
        let (mut session, menu) = menu_of_three_psd_sets(&dir)?;
        // What the menu shows at a point: red, green, blue, white or the background.
        let seen = |session: &Session, menu: MenuId, points: &[(usize, usize)]| {
            let drawn = disccraft_menu::render_menu(
                &session.project,
                session.project.menu(menu).ok_or("menu")?,
            )?;
            points
                .iter()
                .map(|(x, y)| {
                    let i = (y * usize::from(drawn.width) + x) * 3;
                    let [r, g, b] = [drawn.rgb[i], drawn.rgb[i + 1], drawn.rgb[i + 2]];
                    Ok(match (r > 150, g > 150, b > 150) {
                        (true, true, true) => 'w',
                        (true, false, false) => 'r',
                        (false, true, false) => 'g',
                        (false, false, true) => 'b',
                        _ => '.',
                    })
                })
                .collect::<Result<String, Box<dyn Error>>>()
        };
        // One's art and (=1) bar moved by (60, 40), and where the PSD has One; Two's art and bar, resized from 200 x
        // 70 to 260 x 100 (the bar at 191-200); Three's bar and art upside down (the bar at 300-306 on top).
        let points = [
            (260, 170),
            (260, 207),
            (130, 120),
            (650, 150),
            (650, 196),
            (200, 303),
            (200, 340),
        ];
        let rect =
            |x: u16, y: u16, w: u16, h: u16| serde_json::json!({"x": x, "y": y, "w": w, "h": h});
        session.execute(
            "button.setRect",
            &serde_json::json!({"menu": menu.0, "button": 0, "rect": rect(160, 140, 200, 70)}),
        )?;
        session.execute(
            "button.setRect",
            &serde_json::json!({"menu": menu.0, "button": 1, "rect": rect(420, 100, 260, 100)}),
        )?;
        session.execute(
            "menu.orient",
            &serde_json::json!({"menu": menu.0, "buttons": [2], "flip": "vertical"}),
        )?;
        assert_eq!(
            seen(&session, menu, &points)?,
            "r..g..b",
            "buttons: their bars are highlights"
        );

        for _ in 0..3 {
            session.execute(
                "menu.convertToObject",
                &serde_json::json!({"menu": menu.0, "button": 0}),
            )?;
        }
        assert!(session.project.menu(menu).ok_or("menu")?.buttons.is_empty());
        assert_eq!(
            seen(&session, menu, &points)?,
            "rw.gwwb",
            "objects where the buttons were, their bars shown"
        );

        // The menu's eye on the moved object hides it where it is.
        session.execute(
            "menu.setPsdLayerHidden",
            &serde_json::json!({"menu": menu.0, "layer": 11, "hidden": true}),
        )?;
        assert_eq!(seen(&session, menu, &points)?, "...gwwb");
        session.undo()?;

        // Written out, the groups' layers are where the buttons had them: a menu made from that PSD shows them so.
        let written = dir.join("written.psd");
        let page = session.project.menu(menu).ok_or("menu")?.clone();
        disccraft_menu::export_menu_psd(&session.project, &page, None, &written)?;
        let names: Vec<String> = disccraft_photo::psd_layer_tree(&written)?
            .into_iter()
            .map(|node| node.name)
            .collect();
        assert_eq!(names, ["Three", "Two", "One", "Background"]);
        let imported = session.execute(
            "menu.import",
            &serde_json::json!({ "path": written.to_string_lossy() }),
        )?;
        let again = MenuId(value_u64(&imported, "menu")?);
        assert_eq!(seen(&session, again, &points)?, "rw.gwwb");

        // Undo: buttons again, where they were moved to.
        session.undo()?;
        for _ in 0..3 {
            session.undo()?;
        }
        let undone = session.project.menu(menu).ok_or("menu")?;
        assert_eq!(undone.buttons.len(), 3);
        assert!(undone.converted_psd_sets.is_empty());
        assert_eq!(seen(&session, menu, &points)?, "r..g..b");
        Ok(())
    }

    /// M6.1324, Encore CS6 2026-12-18 (docs/encore-behavior.md 9.79, D10): a PSD button whose video frame was moved
    /// inside it (the Direct Select tool) and then converted to an object keeps the frame where it was moved, with the
    /// picture the button showed in it, as Encore's object does: on the menu (the frame drawn there, the picture in it,
    /// numbered after the buttons' thumbnails), in the menu's PSD (its `(%)` layer where it was moved) and in a menu
    /// made from that PSD. Before, the frame went back to where the PSD has it, its own grey. (The picture kept as its
    /// pixels: `a_converted_buttons_frame_keeps_its_picture_as_pixels`.)
    #[test]
    fn a_converted_buttons_moved_video_frame_stays_and_shows_its_link() -> Result<(), Box<dyn Error>>
    {
        use disccraft_photo::PsdLayer;
        let dir = disccraft_test_support::TempDir::new("converted-frame")?;
        let (w, h) = (720u32, 480u32);
        let filled = |x0: u32, y0: u32, x1: u32, y1: u32, color: [u8; 4]| {
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * w + x) * 4) as usize;
                    rgba[i..i + 4].copy_from_slice(&color);
                }
            }
            rgba
        };
        let path = dir.join("Frames.psd");
        write_menu_psd(
            &path,
            w,
            h,
            &[
                PsdLayer::Raster {
                    name: "Background".to_owned(),
                    rgba: [20, 20, 60, 255].repeat((w * h) as usize),
                    visible: true,
                },
                PsdLayer::Group {
                    name: "(+) Chapter 1".to_owned(),
                    id: Some(10),
                    children: vec![
                        PsdLayer::Raster {
                            name: "(%) video".to_owned(),
                            rgba: filled(100, 80, 300, 200, [128, 128, 128, 255]),
                            visible: true,
                        },
                        PsdLayer::Raster {
                            name: "Chapter 1".to_owned(),
                            rgba: filled(120, 210, 280, 240, [240, 240, 240, 255]),
                            visible: true,
                        },
                    ],
                },
                PsdLayer::Group {
                    name: "(+) Play".to_owned(),
                    id: Some(11),
                    children: vec![PsdLayer::Raster {
                        name: "Play".to_owned(),
                        rgba: filled(500, 400, 600, 440, [240, 240, 240, 255]),
                        visible: true,
                    }],
                },
            ],
        )?;
        let mut session = Session::new();
        let imported = session.execute(
            "menu.import",
            &serde_json::json!({ "path": path.to_string_lossy() }),
        )?;
        let menu = MenuId(value_u64(&imported, "menu")?);
        // What a menu shows at a point: the grey frame, white, green (the video's picture) or the background.
        let classify = |drawn: &disccraft_menu::RenderedMenu, points: &[(usize, usize)]| {
            points
                .iter()
                .map(|(x, y)| {
                    let i = (y * usize::from(drawn.width) + x) * 3;
                    match drawn.rgb.get(i..i + 3) {
                        Some([r, g, b]) if *r > 200 && *g > 200 && *b > 200 => 'w',
                        Some([r, g, b]) if (100..160).contains(r) && r == g && g == b => 'g',
                        Some([r, g, b]) if *g > 150 && *r < 50 && *b < 50 => 'v',
                        _ => '.',
                    }
                })
                .collect::<String>()
        };
        let seen = |session: &Session, menu: MenuId, points: &[(usize, usize)]| {
            let drawn = disccraft_menu::render_menu(
                &session.project,
                session.project.menu(menu).ok_or("menu")?,
            )?;
            Ok::<_, Box<dyn Error>>(classify(&drawn, points))
        };
        // Where the PSD has the frame only, where it was moved to only, both, and the text.
        let points = [(130, 85), (330, 205), (200, 150), (200, 225)];
        session.execute(
            "button.setThumbnailOffset",
            &serde_json::json!({"menu": menu.0, "button": 0, "x": 60, "y": 10}),
        )?;
        let link = Link::Timeline {
            id: disccraft_project::TimelineId(7),
            chapter: 0,
        };
        if let Some(button) = session
            .project
            .menu_mut(menu)
            .and_then(|found| found.buttons.first_mut())
        {
            button.link = link.clone();
        }
        assert_eq!(
            seen(&session, menu, &points)?,
            ".ggw",
            "the button's frame, moved"
        );

        session.execute(
            "menu.convertToObject",
            &serde_json::json!({"menu": menu.0, "button": 0}),
        )?;
        let converted = session.project.menu(menu).ok_or("menu")?;
        assert_eq!(converted.buttons.len(), 1);
        assert_eq!(
            seen(&session, menu, &points)?,
            ".ggw",
            "the object's frame, where it was moved"
        );
        // Its video thumbnail comes after the buttons', with the moved frame (no picture kept: the button linked to
        // no video).
        let holder = converted.thumbnail_holder(1).ok_or("no frame")?;
        let frame = holder.thumbnail_placed().ok_or("no frame")?;
        assert_eq!((frame.x, frame.y, frame.w, frame.h), (160, 90, 200, 120));
        assert!(converted.thumbnail_holder(2).is_none());
        // The video's picture in it, over the frame.
        let green = [0u8, 200, 0].repeat(4);
        let drawn = disccraft_menu::render_disc_menu(
            &session.project,
            converted,
            disccraft_menu::MenuPictures {
                background: None,
                thumbnails: &[disccraft_menu::ThumbnailPicture {
                    button: 1,
                    rgb: &green,
                    width: 2,
                    height: 2,
                }],
            },
        )?;
        assert_eq!(classify(&drawn, &points), ".vvw");
        // Hidden with the object by the menu's eye on its group.
        session.execute(
            "menu.setPsdLayerHidden",
            &serde_json::json!({"menu": menu.0, "layer": 10, "hidden": true}),
        )?;
        let hidden = session.project.menu(menu).ok_or("menu")?;
        assert!(
            hidden
                .thumbnail_holder(1)
                .is_some_and(|holder| holder.hidden)
        );
        assert_eq!(seen(&session, menu, &points)?, "....");
        session.undo()?;

        // Written out, the frame is where it was moved: a menu made from that PSD shows it there.
        let written = dir.join("written.psd");
        let page = session.project.menu(menu).ok_or("menu")?.clone();
        disccraft_menu::export_menu_psd(&session.project, &page, None, &written)?;
        let imported = session.execute(
            "menu.import",
            &serde_json::json!({ "path": written.to_string_lossy() }),
        )?;
        let again = MenuId(value_u64(&imported, "menu")?);
        assert_eq!(seen(&session, again, &points)?, ".ggw");

        // Undo: the button again, its frame moved.
        session.undo()?;
        session.undo()?;
        let undone = session.project.menu(menu).ok_or("menu")?;
        assert_eq!(undone.buttons.len(), 2);
        assert!(undone.converted_psd_sets.is_empty());
        assert_eq!(seen(&session, menu, &points)?, ".ggw");
        Ok(())
    }

    /// M6.1330, Encore CS6 2026-12-18 (docs/encore-behavior.md 9.79, D10): the picture a converted button's video frame
    /// keeps is its pixels, as Encore's object keeps it: drawn on the menu where the frame was moved without being given
    /// a thumbnail, kept when what it was taken from (a slideshow and its picture) is taken away, painted into the
    /// frame's `(%)` layer of the menu's PSD, saved in the project file; a frame of a project saved by an M6.1324 build,
    /// which keeps the picture of an asset, gets its pixels when the project is opened. Before (M6.1324), the asset
    /// could not be taken away while the frame showed it.
    #[test]
    fn a_converted_buttons_frame_keeps_its_picture_as_pixels() -> Result<(), Box<dyn Error>> {
        use disccraft_photo::PsdLayer;
        let dir = disccraft_test_support::TempDir::new("converted-pixels")?;
        let (w, h) = (720u32, 480u32);
        let filled = |x0: u32, y0: u32, x1: u32, y1: u32, color: [u8; 4]| {
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * w + x) * 4) as usize;
                    rgba[i..i + 4].copy_from_slice(&color);
                }
            }
            rgba
        };
        let path = dir.join("Frames.psd");
        write_menu_psd(
            &path,
            w,
            h,
            &[
                PsdLayer::Raster {
                    name: "Background".to_owned(),
                    rgba: [20, 20, 60, 255].repeat((w * h) as usize),
                    visible: true,
                },
                PsdLayer::Group {
                    name: "(+) Chapter 1".to_owned(),
                    id: Some(10),
                    children: vec![
                        PsdLayer::Raster {
                            name: "(%) video".to_owned(),
                            rgba: filled(100, 80, 300, 200, [128, 128, 128, 255]),
                            visible: true,
                        },
                        PsdLayer::Raster {
                            name: "Chapter 1".to_owned(),
                            rgba: filled(120, 210, 280, 240, [240, 240, 240, 255]),
                            visible: true,
                        },
                    ],
                },
                PsdLayer::Group {
                    name: "(+) Play".to_owned(),
                    id: Some(11),
                    children: vec![PsdLayer::Raster {
                        name: "Play".to_owned(),
                        rgba: filled(500, 400, 600, 440, [240, 240, 240, 255]),
                        visible: true,
                    }],
                },
            ],
        )?;
        // A green picture, the slide of a slideshow the button links to.
        let green = |name: &str| -> Result<std::path::PathBuf, Box<dyn Error>> {
            let path = dir.join(name);
            let mut encoder = png::Encoder::new(std::fs::File::create(&path)?, 16, 16);
            encoder.set_color(png::ColorType::Rgb);
            encoder.set_depth(png::BitDepth::Eight);
            encoder
                .write_header()?
                .write_image_data(&[0, 200, 0].repeat(16 * 16))?;
            Ok(path)
        };
        let mut session = Session::new();
        let imported = session.execute(
            "menu.import",
            &serde_json::json!({ "path": path.to_string_lossy() }),
        )?;
        let menu = MenuId(value_u64(&imported, "menu")?);
        let picture = session.project.add_asset(&green("green.png")?)?;
        let show = session.project.add_slideshow(None)?;
        let _ =
            session
                .project
                .add_slide(show, picture, disccraft_project::Tick(254_016_000_000))?;
        session.execute(
            "button.setThumbnailOffset",
            &serde_json::json!({"menu": menu.0, "button": 0, "x": 60, "y": 10}),
        )?;
        if let Some(button) = session
            .project
            .menu_mut(menu)
            .and_then(|found| found.buttons.first_mut())
        {
            button.link = Link::Slideshow { id: show };
        }
        // Where the PSD has the frame only, where it was moved to only, both, and the text: background, green (the
        // picture), grey (the frame's own) or white.
        let points = [(130, 85), (330, 205), (200, 150), (200, 225)];
        let seen = |session: &Session, menu: MenuId| {
            let drawn = disccraft_menu::render_menu(
                &session.project,
                session.project.menu(menu).ok_or("menu")?,
            )?;
            Ok::<_, Box<dyn Error>>(
                points
                    .iter()
                    .map(|(x, y)| {
                        let i = (y * usize::from(drawn.width) + x) * 3;
                        match drawn.rgb.get(i..i + 3) {
                            Some([r, g, b]) if *r > 200 && *g > 200 && *b > 200 => 'w',
                            Some([r, g, b]) if (100..160).contains(r) && r == g && g == b => 'g',
                            Some([r, g, b]) if *g > 150 && *r < 50 && *b < 50 => 'v',
                            _ => '.',
                        }
                    })
                    .collect::<String>(),
            )
        };
        let kept = |session: &Session, menu: MenuId| {
            session
                .project
                .menu(menu)
                .and_then(|found| found.converted_thumbnails().next())
                .map(|(_, kept)| kept.clone())
        };

        session.execute(
            "menu.convertToObject",
            &serde_json::json!({"menu": menu.0, "button": 0}),
        )?;
        let pixels = kept(&session, menu)
            .and_then(|kept| kept.pixels)
            .ok_or("no pixels kept")?;
        assert_eq!((pixels.width(), pixels.height()), (200, 120));
        assert_eq!(
            seen(&session, menu)?,
            ".vvw",
            "drawn without a thumbnail given"
        );

        // The slideshow and its picture go (as Encore lets them); the picture stays.
        for (kind, id) in [("slideshow", show), ("asset", picture.0)] {
            session.execute(
                "project.remove",
                &serde_json::json!({"kind": kind, "id": id}),
            )?;
        }
        assert!(!session.project.assets.contains_key(&picture));
        assert_eq!(seen(&session, menu)?, ".vvw", "its asset gone");

        // In the menu's PSD, the frame's layer has the picture where the frame was moved.
        let written = dir.join("written.psd");
        let page = session.project.menu(menu).ok_or("menu")?.clone();
        disccraft_menu::export_menu_psd(&session.project, &page, None, &written)?;
        let imported = session.execute(
            "menu.import",
            &serde_json::json!({ "path": written.to_string_lossy() }),
        )?;
        let again = MenuId(value_u64(&imported, "menu")?);
        assert_eq!(seen(&session, again)?, ".vvw", "the PSD written out");

        // Saved and opened again.
        let file = dir.join("kept.dcproj");
        let _ = session.save(Some(&file))?;
        let opened = Session::open(&file)?;
        assert_eq!(
            kept(&opened, menu).and_then(|kept| kept.pixels),
            Some(pixels)
        );
        assert_eq!(seen(&opened, menu)?, ".vvw", "opened again");

        // As an M6.1324 build saved it: the picture of an asset, which gets its pixels when the project is opened.
        let mut older = opened.project.clone();
        let asset = older.add_asset(&green("again.png")?)?;
        if let Some(frame) = older
            .menu_mut(menu)
            .and_then(|found| found.converted_psd_sets.first_mut())
            .and_then(|converted| converted.thumbnail.as_mut())
        {
            frame.pixels = None;
            frame.picture = Some(disccraft_project::ThumbnailSource {
                asset,
                start: disccraft_project::Tick::ZERO,
                end: None,
                on_timeline: None,
                poster: false,
                still: true,
            });
        }
        let reopened = Session::of(older, None);
        let frame = kept(&reopened, menu).ok_or("frame")?;
        assert_eq!(
            frame.pixels.map(|pixels| (pixels.width(), pixels.height())),
            Some((200, 120))
        );
        assert_eq!(frame.picture, None);
        assert_eq!(seen(&reopened, menu)?, ".vvw", "an older project's");
        Ok(())
    }

    /// M10.46: a PSD edited outside is taken in by name. The first page's groups come back reordered (Scenes now
    /// below Play), Play moved, a new Extras group added; the second page's Back moved. Applied from the second
    /// page, both pages follow: the buttons keep their numbers (M6.1523, as Encore's Edit Menu in Photoshop,
    /// docs/encore-behavior.md 9.133; they took the PSD's order before), Play keeps its link, the default button stays
    /// Scenes, Extras is a new button after them, and Back has its new place.
    #[test]
    fn an_edited_psd_is_taken_in_by_name_on_every_page() -> Result<(), Box<dyn Error>> {
        use disccraft_photo::PsdLayer;
        let dir =
            std::env::temp_dir().join(format!("disccraft-apply-by-name-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let (w, h) = (720u32, 480u32);
        let block = |x0: u32, y0: u32| {
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            for y in y0..y0 + 40 {
                for x in x0..x0 + 120 {
                    let i = ((y * w + x) * 4) as usize;
                    rgba[i..i + 4].copy_from_slice(&[220, 220, 220, 255]);
                }
            }
            rgba
        };
        let button = |name: &str, x: u32, y: u32| PsdLayer::Group {
            name: format!("(+) {name}"),
            id: None,
            children: vec![PsdLayer::Raster {
                name: name.to_owned(),
                rgba: block(x, y),
                visible: true,
            }],
        };
        let page = |children: Vec<PsdLayer>| PsdLayer::Group {
            name: "(#) Page 1".to_owned(),
            id: None,
            children,
        };
        let background = || PsdLayer::Raster {
            name: "Background".to_owned(),
            rgba: [20, 20, 60, 255].repeat((w * h) as usize),
            visible: true,
        };
        let path = dir.join("Paged.psd");
        write_menu_psd(
            &path,
            w,
            h,
            &[
                background(),
                page(vec![button("Back", 40, 400)]),
                button("Play", 40, 40),
                button("Scenes", 40, 100),
            ],
        )?;
        let path_text = path.to_string_lossy().into_owned();
        let mut session = Session::new();
        let imported = session.execute("menu.import", &serde_json::json!({ "path": path_text }))?;
        let first = MenuId(
            imported
                .get("menu")
                .and_then(Value::as_u64)
                .ok_or("no menu")?,
        );
        let second = MenuId(
            imported
                .get("pages")
                .and_then(|pages| pages.get(0))
                .and_then(Value::as_u64)
                .ok_or("no page")?,
        );
        if let Some(menu) = session.project.menu_mut(first) {
            if let Some(play) = menu.buttons.first_mut() {
                play.link = Link::Menu {
                    id: second,
                    button: None,
                };
            }
            menu.default_button = 1;
        }

        write_menu_psd(
            &path,
            w,
            h,
            &[
                background(),
                page(vec![button("Back", 300, 400)]),
                button("Scenes", 40, 100),
                button("Play", 200, 40),
                button("Extras", 40, 200),
            ],
        )?;
        session.execute(
            "menu.applyPsd",
            &serde_json::json!({ "menu": second.0, "path": path_text }),
        )?;
        let menu = session.project.menu(first).ok_or("no first page")?;
        let names: Vec<&str> = menu
            .buttons
            .iter()
            .map(|button| button.name.as_str())
            .collect();
        assert_eq!(names, ["Play", "Scenes", "Extras"]);
        let play = menu.buttons.first().ok_or("no Play")?;
        assert_eq!(
            play.link,
            Link::Menu {
                id: second,
                button: None
            }
        );
        assert_eq!((play.rect.x, play.rect.y), (200, 40));
        assert_eq!(menu.default_button, 1);
        assert_eq!(
            menu.buttons.get(2).map(|button| button.link.clone()),
            Some(Link::NotSet)
        );
        let back = session
            .project
            .menu(second)
            .and_then(|menu| menu.buttons.first())
            .ok_or("no Back")?;
        assert_eq!(
            (back.name.as_str(), back.rect.x, back.rect.y),
            ("Back", 300, 400)
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// A button set's text and video frame moved in DiscCraft, then the set moved in PhotoCraft: taken in again, the
    /// frame is where the PSD's `(%)` layer is (it was moved again by what DiscCraft had moved it, away from its
    /// picture).
    #[test]
    fn a_psd_taken_in_again_places_the_video_frame_where_its_layer_is() -> Result<(), Box<dyn Error>>
    {
        use disccraft_photo::PsdLayer;
        let dir = disccraft_test_support::TempDir::new("apply-frame")?;
        let (w, h) = (720u32, 480u32);
        let filled = |x0: u32, y0: u32, x1: u32, y1: u32, color: [u8; 4]| {
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * w + x) * 4) as usize;
                    rgba[i..i + 4].copy_from_slice(&color);
                }
            }
            rgba
        };
        // A chapter button: a grey video frame and its text under it, `dx` pixels from the left.
        let write = |dx: u32| -> Result<(), Box<dyn Error>> {
            write_menu_psd(
                &dir.join("Frames.psd"),
                w,
                h,
                &[
                    PsdLayer::Raster {
                        name: "Background".to_owned(),
                        rgba: [20, 20, 60, 255].repeat((w * h) as usize),
                        visible: true,
                    },
                    PsdLayer::Group {
                        name: "(+) Chapter 1".to_owned(),
                        id: Some(10),
                        children: vec![
                            PsdLayer::Raster {
                                name: "(%) video".to_owned(),
                                rgba: filled(100 + dx, 80, 300 + dx, 200, [128, 128, 128, 255]),
                                visible: true,
                            },
                            PsdLayer::Raster {
                                name: "Chapter 1".to_owned(),
                                rgba: filled(120 + dx, 210, 280 + dx, 240, [240, 240, 240, 255]),
                                visible: true,
                            },
                        ],
                    },
                ],
            )?;
            Ok(())
        };
        write(0)?;
        let path = dir.join("Frames.psd").to_string_lossy().into_owned();
        let mut session = Session::new();
        let imported = session.execute("menu.import", &serde_json::json!({ "path": path }))?;
        let menu = MenuId(value_u64(&imported, "menu")?);
        // Moved in DiscCraft: the frame and the text, with the Direct Select tool.
        for (command, x, y) in [
            ("button.setThumbnailOffset", 30, 10),
            ("button.setLabelOffset", -20, 5),
        ] {
            session.execute(
                command,
                &serde_json::json!({"menu": menu.0, "button": 0, "x": x, "y": y}),
            )?;
        }
        // Then the whole set 100 pixels to the right in PhotoCraft, and taken in again.
        write(100)?;
        session.execute(
            "menu.applyPsd",
            &serde_json::json!({ "menu": menu.0, "path": path }),
        )?;
        let button = session
            .project
            .menu(menu)
            .and_then(|menu| menu.buttons.first())
            .ok_or("button")?;
        assert_eq!(
            (button.label_offset, button.thumbnail_offset, button.body),
            ([0, 0], [0, 0], None)
        );
        let frame = button.thumbnail_placed().ok_or("no video frame")?;
        assert_eq!((frame.x, frame.y, frame.w, frame.h), (200, 80, 200, 120));
        Ok(())
    }

    /// M10.49 (found with the GitHub issue #13 reporter's menu edited in Photoshop CS6): a set copied below the
    /// lowest one, a set deleted and a set renamed. The copy is a new button without a link (before, it took the
    /// deleted set's link, the two paired in order), the renamed set keeps its button and link, and the links to a
    /// button by number and the default button follow their buttons. Buttons from before M10.49 (no layer ids) are
    /// paired with a renamed set where it overlaps them, so the copy, elsewhere, is still new. M6.1523: the buttons
    /// keep their numbers and the copy comes after them, as in Encore (docs/encore-behavior.md 9.133; the copy, the
    /// lowest set, was the first before).
    #[test]
    fn an_edited_psds_sets_are_known_by_their_layer_ids() -> Result<(), Box<dyn Error>> {
        use disccraft_photo::PsdLayer;
        let dir = std::env::temp_dir().join(format!("disccraft-apply-lyid-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let (w, h) = (720u32, 480u32);
        let set = |name: &str, id: u32, x0: u32, y0: u32| {
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            for y in y0..y0 + 40 {
                for x in x0..x0 + 120 {
                    let i = ((y * w + x) * 4) as usize;
                    rgba[i..i + 4].copy_from_slice(&[220, 220, 220, 255]);
                }
            }
            PsdLayer::Group {
                name: format!("(+) {name}"),
                id: Some(id),
                children: vec![PsdLayer::Raster {
                    name: name.to_owned(),
                    rgba,
                    visible: true,
                }],
            }
        };
        let background = || PsdLayer::Raster {
            name: "Background".to_owned(),
            rgba: [20, 20, 60, 255].repeat((w * h) as usize),
            visible: true,
        };
        let path = dir.join("Edited.psd");
        let path_text = path.to_string_lossy().into_owned();
        let edited = |forget_ids: bool| -> Result<Vec<(String, Link)>, Box<dyn Error>> {
            write_menu_psd(
                &path,
                w,
                h,
                &[
                    background(),
                    set("Doctor", 10, 40, 40),
                    set("Play", 11, 40, 100),
                    set("Subtitles", 12, 40, 160),
                    set("Audio", 13, 40, 220),
                ],
            )?;
            let mut session = Session::new();
            let imported =
                session.execute("menu.import", &serde_json::json!({ "path": path_text }))?;
            let menu = MenuId(value_u64(&imported, "menu")?);
            if let Some(found) = session.project.menu_mut(menu) {
                let links = [
                    Link::NotSet,
                    Link::Stop,
                    Link::LastMenu,
                    Link::Menu {
                        id: menu,
                        button: Some(1),
                    },
                ];
                for (button, link) in found.buttons.iter_mut().zip(links) {
                    assert!(button.psd_layer.is_some());
                    if forget_ids {
                        button.psd_layer = None;
                    }
                    button.link = link;
                }
                found.default_button = 1;
            }
            // In Photoshop: Doctor copied below itself (a new id) and moved right, Subtitles deleted, Audio renamed.
            write_menu_psd(
                &path,
                w,
                h,
                &[
                    background(),
                    set("Doctor copy", 20, 400, 40),
                    set("Doctor", 10, 40, 40),
                    set("Play", 11, 40, 100),
                    set("Audio Setup", 13, 40, 220),
                ],
            )?;
            session.execute(
                "menu.applyPsd",
                &serde_json::json!({ "menu": menu.0, "path": path_text }),
            )?;
            let found = session.project.menu(menu).ok_or("no menu")?;
            assert_eq!(found.default_button, 1, "the default button is still Play");
            assert!(
                found
                    .buttons
                    .iter()
                    .all(|button| button.psd_layer.is_some())
            );
            Ok(found
                .buttons
                .iter()
                .map(|button| (button.name.clone(), button.link.clone()))
                .collect())
        };
        for forget_ids in [false, true] {
            let buttons = edited(forget_ids)?;
            let menu = match buttons.get(2).map(|(_, link)| link) {
                Some(Link::Menu { id, .. }) => *id,
                other => return Err(format!("Audio Setup's link: {other:?}").into()),
            };
            assert_eq!(
                buttons,
                [
                    ("Doctor".to_owned(), Link::NotSet),
                    ("Play".to_owned(), Link::Stop),
                    (
                        "Audio Setup".to_owned(),
                        Link::Menu {
                            id: menu,
                            button: Some(1)
                        }
                    ),
                    ("Doctor copy".to_owned(), Link::NotSet),
                ],
                "layer ids forgotten: {forget_ids}"
            );
        }
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn a_psd_is_imported_as_a_menu_a_pop_up_menu_or_a_page() -> Result<(), Box<dyn Error>> {
        let dir =
            std::env::temp_dir().join(format!("disccraft-import-menu-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let (w, h) = (720u32, 480u32);
        let fill = |x0: u32, y0: u32, x1: u32, y1: u32| {
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * w + x) * 4) as usize;
                    rgba[i..i + 4].copy_from_slice(&[200, 200, 200, 255]);
                }
            }
            rgba
        };
        let group = |name: &str, y: u32| disccraft_photo::PsdLayer::Group {
            name: format!("(+){name}"),
            id: None,
            children: vec![disccraft_photo::PsdLayer::Raster {
                name: "text".to_owned(),
                rgba: fill(100, y, 300, y + 40),
                visible: true,
            }],
        };
        let path = dir.join("Scenes.psd");
        write_menu_psd(
            &path,
            w,
            h,
            &[
                disccraft_photo::PsdLayer::Raster {
                    name: "背景".to_owned(),
                    rgba: fill(0, 0, w, h),
                    visible: true,
                },
                // Encore numbers the groups from the bottom of the stack, wherever they are on the screen.
                group("First", 200),
                group("Second", 100),
            ],
        )?;
        let path_text = path.to_string_lossy().into_owned();

        let mut session = Session::new();
        let imported = session.execute("menu.import", &serde_json::json!({ "path": path_text }))?;
        let menu_id = MenuId(value_u64(&imported, "menu")?);
        let menu = session.project.menu(menu_id).ok_or("missing menu")?;
        assert_eq!(menu.name, "Scenes");
        assert!(matches!(
            menu.background,
            disccraft_project::MenuBackground::Image { .. }
        ));
        let names: Vec<&str> = menu
            .buttons
            .iter()
            .map(|button| button.name.as_str())
            .collect();
        assert_eq!(names, ["First", "Second"]);
        assert!(menu.buttons.iter().all(|button| button.label.is_empty()));
        assert!(!menu.popup);

        let popup = session.execute(
            "menu.import",
            &serde_json::json!({ "path": path_text, "popup": true }),
        )?;
        let popup = MenuId(value_u64(&popup, "menu")?);
        assert!(session.project.menu(popup).ok_or("missing pop-up")?.popup);

        let page = session.execute(
            "menu.import",
            &serde_json::json!({ "path": path_text, "pageOf": menu_id.0 }),
        )?;
        let page = MenuId(value_u64(&page, "menu")?);
        assert_eq!(session.project.menu_pages(menu_id), [menu_id, page]);
        assert_eq!(
            session
                .project
                .menu(page)
                .ok_or("missing page")?
                .buttons
                .len(),
            2
        );
        // One PSD asset for all three.
        assert_eq!(session.project.assets.len(), 1);

        assert!(
            session
                .execute(
                    "menu.import",
                    &serde_json::json!({ "path": path_text, "pageOf": 999 })
                )
                .is_err()
        );
        session.undo()?;
        assert_eq!(session.project.menus.len(), 2);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M6.193 (Encore): a button's text moved out of the button grows the button to take it in (its content keeps
    /// a box of its own) and moved back gives the plain button again; a part moved onto another button is allowed,
    /// as Encore allows it, and the project check reports the overlap (M6.194); a button turned freely covers its
    /// turned content; all undo.
    #[test]
    fn a_button_grows_to_its_moved_or_turned_content() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let menu = session.project.add_menu(None)?;
        let rect = disccraft_project::Rect {
            x: 100,
            y: 100,
            w: 200,
            h: 60,
        };
        let _ = session
            .project
            .add_button(menu, "Play".to_owned(), Some(rect), Link::NotSet)?;
        let other = disccraft_project::Rect {
            x: 100,
            y: 300,
            w: 200,
            h: 60,
        };
        let _ = session
            .project
            .add_button(menu, "Other".to_owned(), Some(other), Link::NotSet)?;
        let first = |session: &Session| {
            session
                .project
                .menu(menu)
                .and_then(|m| m.buttons.first())
                .cloned()
                .ok_or("no button")
        };
        // Out to the right: the rectangle reaches the text; the content box stays where the button was.
        session.execute(
            "button.setLabelOffset",
            &serde_json::json!({"menu": menu.0, "button": 0, "x": 220, "y": 0}),
        )?;
        let grown = first(&session)?;
        assert_eq!((grown.rect.x, grown.rect.y, grown.rect.h), (100, 100, 60));
        assert!(grown.rect.w > 300, "{:?}", grown.rect);
        assert_eq!(grown.content_box(), rect);
        // Back to its place: the plain button again.
        session.execute(
            "button.setLabelOffset",
            &serde_json::json!({"menu": menu.0, "button": 0, "x": 0, "y": 0}),
        )?;
        let back = first(&session)?;
        assert_eq!((back.rect, back.body), (rect, None));
        // Down onto the other button: allowed (Encore), and the check reports the overlap until it is undone.
        session.execute(
            "button.setLabelOffset",
            &serde_json::json!({"menu": menu.0, "button": 0, "x": 0, "y": 200}),
        )?;
        assert!(first(&session)?.rect.h > 200);
        assert!(
            session
                .project
                .check()
                .iter()
                .any(|problem| problem.code == "buttonsOverlap")
        );
        session.execute("edit.undo", &serde_json::json!({}))?;
        assert_eq!(first(&session)?.rect, rect);
        // Turned a quarter: on its side about (200, 130), 60 wide and 200 high.
        session.execute(
            "menu.setAngle",
            &serde_json::json!({"menu": menu.0, "buttons": [0], "degrees": 90}),
        )?;
        let turned = first(&session)?;
        assert_eq!(
            turned.rect,
            disccraft_project::Rect {
                x: 170,
                y: 30,
                w: 60,
                h: 200
            }
        );
        assert_eq!(turned.content_box(), rect);
        // Moving the turned button moves its content with it.
        session.execute(
            "button.setRect",
            &serde_json::json!({"menu": menu.0, "button": 0, "rect": {"x": 180, "y": 40, "w": 60, "h": 200}}),
        )?;
        assert_eq!(
            first(&session)?.content_box(),
            disccraft_project::Rect {
                x: 110,
                y: 110,
                ..rect
            }
        );
        session.execute("edit.undo", &serde_json::json!({}))?;
        session.execute("edit.undo", &serde_json::json!({}))?;
        assert_eq!((first(&session)?.rect, first(&session)?.body), (rect, None));
        Ok(())
    }

    /// M6.190: the Direct Select tool's commands move a button's text inside the button and place its video
    /// thumbnail inside it; anything leaving the button is refused, and both undo.
    #[test]
    fn a_buttons_text_and_thumbnail_move_inside_it() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let menu = session.project.add_menu(None)?;
        let rect = disccraft_project::Rect {
            x: 100,
            y: 100,
            w: 300,
            h: 100,
        };
        let _ = session
            .project
            .add_button(menu, "Go".to_owned(), Some(rect), Link::NotSet)?;
        let at = |session: &Session| {
            session
                .project
                .menu(menu)
                .and_then(|m| m.buttons.first())
                .map(|b| (b.label_offset, b.thumbnail))
        };
        session.execute(
            "button.setLabelOffset",
            &serde_json::json!({"menu": menu.0, "button": 0, "x": 60, "y": -5}),
        )?;
        assert_eq!(at(&session).map(|a| a.0), Some([60, -5]));
        assert!(
            session
                .execute(
                    "button.setLabelOffset",
                    &serde_json::json!({"menu": menu.0, "button": 0, "x": 900, "y": 0}),
                )
                .is_err()
        );
        session.execute(
            "button.setThumbnailArea",
            &serde_json::json!({"menu": menu.0, "button": 0, "area": {"x": 100, "y": 100, "w": 150, "h": 50}}),
        )?;
        assert_eq!(
            at(&session).and_then(|a| a.1),
            Some(disccraft_project::ThumbnailArea {
                x: 0,
                y: 0,
                w: 5_000,
                h: 5_000
            })
        );
        assert!(
            session
                .execute(
                    "button.setThumbnailArea",
                    &serde_json::json!({"menu": menu.0, "button": 0, "area": {"x": 90, "y": 100, "w": 50, "h": 50}}),
                )
                .is_err()
        );
        session.execute("edit.undo", &serde_json::json!({}))?;
        session.execute("edit.undo", &serde_json::json!({}))?;
        assert_eq!(at(&session), Some(([0, 0], None)));
        Ok(())
    }

    #[test]
    fn a_thumbnail_layer_becomes_the_buttons_video_thumbnail() -> Result<(), Box<dyn Error>> {
        let dir =
            std::env::temp_dir().join(format!("disccraft-import-thumb-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let (w, h) = (720u32, 480u32);
        let fill = |x0: u32, y0: u32, x1: u32, y1: u32| {
            let mut rgba = vec![0u8; (w * h * 4) as usize];
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * w + x) * 4) as usize;
                    rgba[i..i + 4].copy_from_slice(&[128, 128, 128, 255]);
                }
            }
            rgba
        };
        let path = dir.join("thumbs.psd");
        write_menu_psd(
            &path,
            w,
            h,
            &[
                disccraft_photo::PsdLayer::Raster {
                    name: "背景".to_owned(),
                    rgba: fill(0, 0, w, h),
                    visible: true,
                },
                disccraft_photo::PsdLayer::Group {
                    name: "(+)Scene".to_owned(),
                    id: None,
                    children: vec![
                        disccraft_photo::PsdLayer::Raster {
                            name: "frame".to_owned(),
                            rgba: fill(100, 100, 300, 260),
                            visible: true,
                        },
                        disccraft_photo::PsdLayer::Raster {
                            name: "(%)video".to_owned(),
                            rgba: fill(100, 100, 300, 220),
                            visible: true,
                        },
                    ],
                },
            ],
        )?;
        let mut session = Session::new();
        let imported = session.execute(
            "menu.import",
            &serde_json::json!({ "path": path.to_string_lossy() }),
        )?;
        let menu_id = MenuId(value_u64(&imported, "menu")?);
        let button = session
            .project
            .menu(menu_id)
            .and_then(|menu| menu.buttons.first())
            .ok_or("no button")?;
        // NTSC keeps the PSD's 720 x 480 places.
        assert_eq!(
            button.thumbnail_rect(),
            Some(disccraft_project::Rect {
                x: 100,
                y: 100,
                w: 200,
                h: 120
            })
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn rich_highlights_are_a_menu_setting_that_can_be_undone() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let created = session.execute("menu.create", &serde_json::json!({}))?;
        let menu_id = created["menu"].as_u64().ok_or("menu id")?;
        session.execute(
            "menu.setRichHighlights",
            &serde_json::json!({ "menu": menu_id, "on": true }),
        )?;
        assert!(
            session
                .project
                .menu(MenuId(menu_id))
                .ok_or("menu")?
                .rich_highlights
        );
        assert_eq!(session.undo_label(), Some("Change Rich Color Highlights"));
        session.undo()?;
        assert!(
            !session
                .project
                .menu(MenuId(menu_id))
                .ok_or("menu")?
                .rich_highlights
        );
        assert!(
            session
                .execute(
                    "menu.setRichHighlights",
                    &serde_json::json!({ "menu": menu_id })
                )
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn motion_buttons_make_a_fifteen_second_motion_menu() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let menu_id = value_u64(&session.execute("menu.create", &obj(&[]))?, "menu")?;
        session.execute(
            "menu.addButton",
            &obj(&[
                ("menu", Value::from(menu_id)),
                ("label", Value::String("Scene".to_string())),
            ]),
        )?;
        if let Some(button) = session
            .project
            .menu_mut(MenuId(menu_id))
            .and_then(|menu| menu.buttons.first_mut())
        {
            button.thumbnail = Some(disccraft_project::ThumbnailArea::WHOLE);
        }
        let loop_point = |session: &mut Session| {
            session.execute(
                "menu.setLoopPoint",
                &serde_json::json!({ "menu": menu_id, "timecode": "00;00;05;00" }),
            )
        };
        // A still menu has no loop point.
        assert!(loop_point(&mut session).is_err());

        session.execute(
            "menu.setAnimateButtons",
            &serde_json::json!({ "menu": menu_id, "on": true }),
        )?;
        let menu = session.project.menu(MenuId(menu_id)).ok_or("menu")?;
        assert!(menu.plays_buttons());
        assert_eq!(menu.motion_seconds(), Some(15));
        assert_eq!(menu.duration_seconds, None);
        loop_point(&mut session)?;
        let menu = session.project.menu(MenuId(menu_id)).ok_or("menu")?;
        assert!(menu.effective_loop_point().is_some());
        // Past the 15 seconds: no.
        assert!(
            session
                .execute(
                    "menu.setLoopPoint",
                    &serde_json::json!({ "menu": menu_id, "timecode": "00;00;20;00" }),
                )
                .is_err()
        );

        session.undo()?;
        session.undo()?;
        let menu = session.project.menu(MenuId(menu_id)).ok_or("menu")?;
        assert!(!menu.animate_buttons);
        assert_eq!(menu.motion_seconds(), None);
        assert!(
            session
                .execute(
                    "menu.setAnimateButtons",
                    &serde_json::json!({ "menu": menu_id, "on": "yes" }),
                )
                .is_err()
        );
        Ok(())
    }

    #[test]
    fn an_edited_psd_becomes_the_menu() -> Result<(), Box<dyn Error>> {
        let dir = std::env::temp_dir().join(format!("disccraft-apply-psd-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let mut session = Session::new();
        let menu_id = value_u64(&session.execute("menu.create", &obj(&[]))?, "menu")?;
        for label in ["Play", "Extras"] {
            session.execute(
                "menu.addButton",
                &obj(&[
                    ("menu", Value::from(menu_id)),
                    ("label", Value::String(label.to_string())),
                ]),
            )?;
        }
        session.execute(
            "menu.addText",
            &serde_json::json!({"menu": menu_id, "text": "Title", "x": 10, "y": 10}),
        )?;

        // The edited PSD has one button, moved to x 100..300, y 200..260.
        let (w, h) = (720_usize, 480_usize);
        let mut label = vec![0u8; w * h * 4];
        for y in 200..260 {
            for x in 100..300 {
                let i = (y * w + x) * 4;
                if let Some(pixel) = label.get_mut(i..i + 4) {
                    pixel.copy_from_slice(&[255, 255, 255, 255]);
                }
            }
        }
        let path = dir.join("menu.psd");
        write_menu_psd(
            &path,
            720,
            480,
            &[
                disccraft_photo::PsdLayer::Raster {
                    name: "背景".to_owned(),
                    rgba: [0, 0, 80, 255].repeat(w * h),
                    visible: true,
                },
                disccraft_photo::PsdLayer::Group {
                    name: "(+) Play".to_owned(),
                    id: None,
                    children: vec![disccraft_photo::PsdLayer::Raster {
                        name: "Play".to_owned(),
                        rgba: label,
                        visible: true,
                    }],
                },
            ],
        )?;
        let path_text = path.to_string_lossy().into_owned();
        session.execute(
            "menu.applyPsd",
            &obj(&[
                ("menu", Value::from(menu_id)),
                ("path", Value::String(path_text.clone())),
            ]),
        )?;

        let menu = session
            .project
            .menu(MenuId(menu_id))
            .ok_or("missing menu")?;
        assert_eq!(menu.buttons.len(), 1);
        let button = menu.buttons.first().ok_or("no button")?;
        assert_eq!(
            (button.rect.x, button.rect.y, button.rect.w, button.rect.h),
            (100, 200, 200, 60)
        );
        assert!(button.label.is_empty());
        assert!(menu.texts.is_empty());
        let asset = match &menu.background {
            disccraft_project::MenuBackground::Image { asset, .. } => *asset,
            other => return Err(format!("background {other:?}").into()),
        };
        assert_eq!(
            session
                .project
                .assets
                .get(&asset)
                .map(|asset| asset.path.clone()),
            Some(path_text.clone())
        );
        // Applying again reuses the asset.
        session.execute(
            "menu.applyPsd",
            &obj(&[
                ("menu", Value::from(menu_id)),
                ("path", Value::String(path_text)),
            ]),
        )?;
        assert_eq!(session.project.assets.len(), 1);

        // Applying the same PSD again changed nothing, so one undo goes back to before the edit.
        session.undo()?;
        let menu = session
            .project
            .menu(MenuId(menu_id))
            .ok_or("missing menu")?;
        assert_eq!(menu.buttons.len(), 2);
        assert_eq!(menu.texts.len(), 1);
        assert!(
            session
                .execute(
                    "menu.applyPsd",
                    &obj(&[
                        ("menu", Value::from(menu_id)),
                        ("path", Value::String("missing.psd".to_owned())),
                    ]),
                )
                .is_err()
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M6.256: Create Subpicture gives a PSD menu's button a highlight in the shape of its artwork; M6.330: a moved
    /// one by its name, and a button made in DiscCraft the shape of its text.
    #[test]
    fn create_subpicture_takes_the_shape_of_a_psd_buttons_artwork() -> Result<(), Box<dyn Error>> {
        let dir = std::env::temp_dir().join(format!(
            "disccraft-create-subpicture-{}",
            std::process::id()
        ));
        std::fs::create_dir_all(&dir)?;
        let (w, h) = (720_usize, 480_usize);
        // A button's artwork: a bar over x 100..300, y 200..240 with a hole in its middle (x 180..220).
        let mut art = vec![0u8; w * h * 4];
        for y in 200..240 {
            for x in (100..180).chain(220..300) {
                let i = (y * w + x) * 4;
                if let Some(pixel) = art.get_mut(i..i + 4) {
                    pixel.copy_from_slice(&[240, 200, 40, 255]);
                }
            }
        }
        let path = dir.join("menu.psd");
        write_menu_psd(
            &path,
            720,
            480,
            &[
                disccraft_photo::PsdLayer::Raster {
                    name: "背景".to_owned(),
                    rgba: [0, 0, 80, 255].repeat(w * h),
                    visible: true,
                },
                disccraft_photo::PsdLayer::Group {
                    name: "(+) Play".to_owned(),
                    id: None,
                    children: vec![disccraft_photo::PsdLayer::Raster {
                        name: "bar".to_owned(),
                        rgba: art,
                        visible: true,
                    }],
                },
            ],
        )?;
        let mut session = Session::new();
        let imported = session.execute(
            "menu.import",
            &obj(&[("path", Value::String(path.to_string_lossy().into_owned()))]),
        )?;
        let menu_id = MenuId(value_u64(&imported, "menu")?);
        let button = |session: &Session| {
            session
                .project
                .menu(menu_id)
                .and_then(|menu| menu.buttons.first().cloned())
        };
        // No `(=1)` layer: the button has no subpicture of its own (a frame).
        assert!(button(&session).ok_or("button")?.subpicture.is_none());
        let made = session.execute(
            "button.createSubpicture",
            &serde_json::json!({"menu": menu_id.0, "buttons": [0]}),
        )?;
        assert_eq!(made.get("buttons"), Some(&Value::from(1)));
        let subpicture = button(&session)
            .and_then(|button| button.subpicture)
            .ok_or("no subpicture")?;
        assert_eq!((subpicture.width, subpicture.height), (200, 40));
        // Each row: 80 pixels of colour 1, the hole of 40, 80 of colour 1.
        let values = subpicture.values().ok_or("values")?;
        let row = values.get(..200).ok_or("row")?;
        assert!(row.iter().take(80).all(|value| *value == 1));
        assert!(row.iter().skip(80).take(40).all(|value| *value == 0));
        assert!(row.iter().skip(120).all(|value| *value == 1));
        // One step back: the frame again.
        session.execute("edit.undo", &Value::Null)?;
        assert!(button(&session).ok_or("button")?.subpicture.is_none());

        // M6.330: a button that was moved and resized finds its set by name: the same shape, stretched over it.
        session.execute(
            "button.setRect",
            &serde_json::json!({"menu": menu_id.0, "button": 0, "rect": {"x": 300, "y": 100, "w": 400, "h": 40}}),
        )?;
        session.execute(
            "button.createSubpicture",
            &serde_json::json!({"menu": menu_id.0, "buttons": [0]}),
        )?;
        let moved = button(&session).ok_or("button")?;
        assert_eq!(
            moved.subpicture_rect().map(|rect| (rect.w, rect.h)),
            Some((400, 40))
        );
        let values = moved
            .subpicture
            .as_ref()
            .and_then(disccraft_project::Subpicture::values)
            .ok_or("values")?;
        assert_eq!(values.len(), 200 * 40);
        assert_eq!(values.get(100), Some(&0));
        assert_eq!(values.get(10), Some(&1));

        // M6.330: a button made in DiscCraft takes the shape of its text (as Encore makes a `(=1)` of a text
        // button); one with neither text nor a thumbnail has nothing to make one of.
        let plain = value_u64(&session.execute("menu.create", &Value::Null)?, "menu")?;
        session.execute(
            "menu.addButton",
            &serde_json::json!({"menu": plain, "label": "Play", "rect": {"x": 100, "y": 100, "w": 200, "h": 60}}),
        )?;
        session.execute(
            "button.createSubpicture",
            &serde_json::json!({"menu": plain, "buttons": [0]}),
        )?;
        let text = session
            .project
            .menu(MenuId(plain))
            .and_then(|menu| menu.buttons.first().cloned())
            .ok_or("button")?;
        let sub = text.subpicture.as_ref().ok_or("no subpicture")?;
        let lit = sub
            .values()
            .ok_or("values")?
            .iter()
            .filter(|value| **value == 1)
            .count();
        // The letters, not the whole box: some of it lit, most of it not.
        let area = usize::from(sub.width) * usize::from(sub.height);
        assert!(lit > 100 && lit < area / 3, "{lit} of {area}");
        // The same shape as the text subpicture highlights.
        let menu = session.project.menu(MenuId(plain)).ok_or("menu")?.clone();
        let mut by_text = menu.clone();
        if let Some(button) = by_text.buttons.first_mut() {
            button.subpicture = None;
            button.text_subpicture = true;
        }
        let ours = disccraft_menu::render_menu(&session.project, &menu)?.highlight;
        let theirs = disccraft_menu::render_menu(&session.project, &by_text)?.highlight;
        let lit_pixels = |highlight: &disccraft_menu::HighlightLayer| {
            highlight.pixels.iter().filter(|value| **value == 1).count()
        };
        assert_eq!(lit_pixels(&ours), lit_pixels(&theirs));
        session.execute(
            "menu.addButton",
            &serde_json::json!({"menu": plain, "label": "", "rect": {"x": 100, "y": 300, "w": 200, "h": 60}}),
        )?;
        assert!(
            session
                .execute(
                    "button.createSubpicture",
                    &serde_json::json!({"menu": plain, "buttons": [1]}),
                )
                .is_err()
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    #[test]
    fn a_psds_subpictures_and_their_colours_come_in() -> Result<(), Box<dyn Error>> {
        let dir =
            std::env::temp_dir().join(format!("disccraft-psd-colours-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let (w, h) = (720_usize, 480_usize);
        // A layer of `colour` over x 100..300, y `top`..`top + 20`.
        let strip = |top: usize, colour: [u8; 4]| {
            let mut rgba = vec![0u8; w * h * 4];
            for y in top..top + 20 {
                for x in 100..300 {
                    let i = (y * w + x) * 4;
                    if let Some(pixel) = rgba.get_mut(i..i + 4) {
                        pixel.copy_from_slice(&colour);
                    }
                }
            }
            rgba
        };
        let path = dir.join("menu.psd");
        write_menu_psd(
            &path,
            720,
            480,
            &[
                disccraft_photo::PsdLayer::Raster {
                    name: "背景".to_owned(),
                    rgba: [0, 0, 80, 255].repeat(w * h),
                    visible: true,
                },
                disccraft_photo::PsdLayer::Group {
                    name: "(+) Play".to_owned(),
                    id: None,
                    children: vec![
                        disccraft_photo::PsdLayer::Raster {
                            name: "(=1)".to_owned(),
                            rgba: strip(200, [255, 0, 0, 255]),
                            visible: false,
                        },
                        disccraft_photo::PsdLayer::Raster {
                            name: "(=2)".to_owned(),
                            rgba: strip(220, [0, 255, 0, 255]),
                            visible: false,
                        },
                    ],
                },
            ],
        )?;
        let path = path.to_string_lossy().into_owned();
        let mut session = Session::new();
        let imported = session.execute(
            "menu.import",
            &obj(&[("path", Value::String(path.clone()))]),
        )?;
        let menu_id = MenuId(value_u64(&imported, "menu")?);
        let menu = session.project.menu(menu_id).ok_or("menu")?;
        assert_eq!(
            menu.subpicture_colors,
            [Some([255, 0, 0]), Some([0, 255, 0]), None]
        );
        let values = menu
            .buttons
            .first()
            .and_then(|button| button.subpicture.as_ref())
            .and_then(disccraft_project::Subpicture::values)
            .ok_or("subpicture")?;
        assert_eq!((values.first(), values.last()), (Some(&1), Some(&2)));
        // Encore's automatic set: group 1 in the layers' colours.
        let group = menu.color_set_or_default().groups[0];
        assert_eq!(group.selected_color(1), ([255, 0, 0], 100));
        assert_eq!(group.activated_color(2), ([0, 255, 0], 100));

        // メニューを置き換え with the PSD brings them too.
        let other = value_u64(&session.execute("menu.create", &obj(&[]))?, "menu")?;
        session.execute(
            "menu.addButton",
            &obj(&[
                ("menu", Value::from(other)),
                ("label", Value::String("A".to_owned())),
            ]),
        )?;
        session.execute(
            "menu.replace",
            &obj(&[("menu", Value::from(other)), ("path", Value::String(path))]),
        )?;
        let replaced = session.project.menu(MenuId(other)).ok_or("menu")?;
        assert_eq!(replaced.subpicture_colors[0], Some([255, 0, 0]));
        assert!(
            replaced
                .buttons
                .first()
                .is_some_and(|button| button.subpicture.is_some())
        );
        // Setting the highlight colour by hand: the automatic set follows it.
        session.execute(
            "menu.setColors",
            &obj(&[
                ("menu", Value::from(other)),
                ("highlight", Value::String("#0000FF".to_owned())),
            ]),
        )?;
        let replaced = session.project.menu(MenuId(other)).ok_or("menu")?;
        assert_eq!(
            replaced.color_set_or_default().groups[0].selected,
            [0, 0, 255]
        );
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M6.336: Encore's automatic colour set of a PSD menu: the first button's layer colours are group 1, the next
    /// different ones group 2, a button with a group's colours is in it and any other in group 1 (red, blue, blue,
    /// green: groups 1, 2, 2, 1).
    #[test]
    fn a_psds_buttons_get_highlight_groups_by_their_colours() -> Result<(), Box<dyn Error>> {
        let dir = std::env::temp_dir().join(format!("disccraft-psd-groups-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let (w, h) = (720_usize, 480_usize);
        let group = |index: usize, colour: [u8; 4]| {
            let mut rgba = vec![0u8; w * h * 4];
            for y in 200..220 {
                for x in 20 + index * 150..120 + index * 150 {
                    let i = (y * w + x) * 4;
                    if let Some(pixel) = rgba.get_mut(i..i + 4) {
                        pixel.copy_from_slice(&colour);
                    }
                }
            }
            disccraft_photo::PsdLayer::Group {
                name: format!("(+) B{index}"),
                id: None,
                children: vec![disccraft_photo::PsdLayer::Raster {
                    name: "(=1)".to_owned(),
                    rgba,
                    visible: false,
                }],
            }
        };
        let (red, blue, green) = ([230, 20, 20, 255], [20, 20, 230, 255], [20, 200, 20, 255]);
        let mut layers = vec![disccraft_photo::PsdLayer::Raster {
            name: "背景".to_owned(),
            rgba: [0, 0, 80, 255].repeat(w * h),
            visible: true,
        }];
        layers.extend(
            [red, blue, blue, green]
                .into_iter()
                .enumerate()
                .map(|(i, c)| group(i, c)),
        );
        let path = dir.join("groups.psd");
        write_menu_psd(&path, 720, 480, &layers)?;
        let mut session = Session::new();
        let imported = session.execute(
            "menu.import",
            &obj(&[("path", Value::String(path.to_string_lossy().into_owned()))]),
        )?;
        let _ = std::fs::remove_dir_all(&dir);
        let menu = session
            .project
            .menu(MenuId(value_u64(&imported, "menu")?))
            .ok_or("menu")?;
        let groups: Vec<u8> = menu
            .buttons
            .iter()
            .map(|button| button.highlight_group)
            .collect();
        assert_eq!(groups, vec![1, 2, 2, 1]);
        assert_eq!(menu.subpicture_colors, [Some([230, 20, 20]), None, None]);
        assert_eq!(
            menu.second_subpicture_colors,
            [Some([20, 20, 230]), None, None]
        );
        let set = menu.color_set_or_default();
        assert_eq!(set.groups[1].selected_color(1), ([20, 20, 230], 100));
        Ok(())
    }

    /// M6.1464: Encore's automatic colour set tells the colours of `(=n)` layers apart by their colour and the contrast
    /// their opacity gives, and puts a button into the first group whose colours go with its own (each layer both have
    /// alike), which takes the colours it has none of (docs/encore-behavior.md 9.115; each case one of the PSDs measured
    /// there, the buttons from the bottom set up).
    #[test]
    fn a_psds_buttons_are_grouped_as_encores_by_opacity_and_layers() {
        const WHITE: [u8; 3] = [255, 255, 255];
        const RED: [u8; 3] = [255, 0, 0];
        const GREEN: [u8; 3] = [0, 255, 0];
        let button = |layers: [Option<([u8; 3], u8)>; 3]| super::PsdMenuButton {
            name: String::new(),
            rect: disccraft_project::Rect {
                x: 0,
                y: 0,
                w: 10,
                h: 10,
            },
            thumbnail: None,
            subpicture: None,
            subpicture_colors: super::GroupColors {
                colors: layers.map(|layer| layer.map(|(color, _)| color)),
                opacities: layers.map(|layer| layer.map_or(u8::MAX, |(_, opacity)| opacity)),
            },
            kind: disccraft_project::ButtonKind::Normal,
            layer_id: None,
        };
        let one = |opacity: u8| button([Some((WHITE, opacity)), None, None]);
        let two = |color: [u8; 3], opacity: u8| {
            button([Some((WHITE, 255)), Some((color, opacity)), None])
        };
        let cases: [(&str, Vec<super::PsdMenuButton>, Vec<u8>); 9] = [
            // 20 %, 40 %, 100 %: the third goes with neither, into group 1.
            ("k5", vec![one(51), one(102), one(255)], vec![1, 2, 1]),
            ("k6", vec![one(102), one(255), one(255)], vec![1, 2, 2]),
            // 5 % and 10 % both draw at contrast 0.
            ("p1", vec![one(13), one(26)], vec![1, 1]),
            // A button with a (=2) layer goes with one without.
            ("k8", vec![one(255), two(RED, 255), one(255)], vec![1, 1, 1]),
            ("n1", vec![two(RED, 255), two(GREEN, 255)], vec![1, 2]),
            (
                "n2",
                vec![one(255), two(RED, 255), two(GREEN, 255)],
                vec![1, 1, 2],
            ),
            ("n3", vec![two(RED, 102), two(RED, 255)], vec![1, 2]),
            (
                "n4",
                vec![
                    one(255),
                    button([Some((WHITE, 255)), None, Some((GREEN, 255))]),
                ],
                vec![1, 1],
            ),
            // M6.336's red, blue, blue, green.
            (
                "richf",
                [RED, [0, 0, 255], [0, 0, 255], GREEN]
                    .map(|color| button([Some((color, 255)), None, None]))
                    .into_iter()
                    .collect(),
                vec![1, 2, 2, 1],
            ),
        ];
        for (name, buttons, groups) in &cases {
            assert_eq!(&super::psd_groups(buttons).groups, groups, "{name}");
        }
        // The groups' colours as a menu keeps them: k5's group 1 is the 20 % white and group 2 the 40 % one (the 100 %
        // button in group 1 draws at group 1's); n2's group 1 took the red (=2) of its second button.
        let mut menu = disccraft_project::Menu::default();
        let k5 = super::psd_groups(&cases[0].1);
        k5.first
            .give(&mut menu.subpicture_colors, &mut menu.subpicture_opacities);
        k5.second.give(
            &mut menu.second_subpicture_colors,
            &mut menu.second_subpicture_opacities,
        );
        assert_eq!(menu.subpicture_opacities, [Some(51), None, None]);
        assert_eq!(menu.second_subpicture_opacities, [Some(102), None, None]);
        let n2 = super::psd_groups(&cases[5].1);
        assert_eq!(n2.first.colors, [Some(WHITE), Some(RED), None]);
        assert_eq!(n2.second.colors, [Some(WHITE), Some(GREEN), None]);
        let n4 = super::psd_groups(&cases[7].1);
        assert_eq!(n4.first.colors, [Some(WHITE), None, Some(GREEN)]);
    }

    #[test]
    fn create_menu_and_auto_buttons() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let created = session.execute("menu.create", &obj(&[]))?;
        let menu_id = value_u64(&created, "menu")?;

        for label in ["Play", "Setup", "Quit"] {
            session.execute(
                "menu.addButton",
                &obj(&[
                    ("menu", Value::from(menu_id)),
                    ("label", Value::String(label.to_string())),
                ]),
            )?;
        }

        let menu = session
            .project
            .menu(MenuId(menu_id))
            .ok_or("missing menu")?;

        assert_eq!(menu.buttons.len(), 3);

        let y_values: Vec<u16> = menu.buttons.iter().map(|button| button.rect.y).collect();
        assert_eq!(y_values, vec![120, 184, 248]);

        let x_values: Vec<u16> = menu.buttons.iter().map(|button| button.rect.x).collect();
        assert_eq!(x_values, vec![160, 160, 160]);

        Ok(())
    }

    #[test]
    fn set_link_missing_timeline_rolls_back() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let created = session.execute("menu.create", &obj(&[]))?;
        let menu_id = value_u64(&created, "menu")?;

        session.execute(
            "menu.addButton",
            &obj(&[
                ("menu", Value::from(menu_id)),
                ("label", Value::String("Play".to_string())),
                ("target", Value::String("stop".to_string())),
            ]),
        )?;

        let result = session.execute(
            "button.setLink",
            &obj(&[
                ("menu", Value::from(menu_id)),
                ("button", Value::from(0)),
                (
                    "target",
                    obj(&[("timeline", Value::from(999)), ("chapter", Value::from(0))]),
                ),
            ]),
        );

        assert!(result.is_err());

        let menu = session
            .project
            .menu(MenuId(menu_id))
            .ok_or("missing menu")?;
        assert_eq!(
            menu.buttons.first().ok_or("missing button")?.link,
            Link::Stop
        );

        Ok(())
    }

    #[test]
    fn set_background_requires_one_parameter() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let created = session.execute("menu.create", &obj(&[]))?;
        let menu_id = value_u64(&created, "menu")?;

        let result = session.execute(
            "menu.setBackground",
            &obj(&[
                ("menu", Value::from(menu_id)),
                ("color", Value::String("#ff0000".to_string())),
                ("asset", Value::from(1)),
            ]),
        );

        assert!(result.is_err());
        Ok(())
    }

    #[test]
    fn remove_button_fixes_default_button() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let created = session.execute("menu.create", &obj(&[]))?;
        let menu_id = value_u64(&created, "menu")?;

        for label in ["A", "B", "C"] {
            session.execute(
                "menu.addButton",
                &obj(&[
                    ("menu", Value::from(menu_id)),
                    ("label", Value::String(label.to_string())),
                ]),
            )?;
        }

        session.execute(
            "menu.setDefaultButton",
            &obj(&[("menu", Value::from(menu_id)), ("button", Value::from(2))]),
        )?;

        session.execute(
            "menu.removeButton",
            &obj(&[("menu", Value::from(menu_id)), ("button", Value::from(2))]),
        )?;

        let menu = session
            .project
            .menu(MenuId(menu_id))
            .ok_or("missing menu")?;
        assert_eq!(menu.default_button, 0);

        Ok(())
    }

    #[test]
    fn set_button_rect() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let created = session.execute("menu.create", &obj(&[]))?;
        let menu_id = value_u64(&created, "menu")?;

        session.execute(
            "menu.addButton",
            &obj(&[
                ("menu", Value::from(menu_id)),
                ("label", Value::String("Play".to_string())),
            ]),
        )?;

        session.execute(
            "button.setRect",
            &obj(&[
                ("menu", Value::from(menu_id)),
                ("button", Value::from(0)),
                (
                    "rect",
                    obj(&[
                        ("x", Value::from(64)),
                        ("y", Value::from(200)),
                        ("w", Value::from(300)),
                        ("h", Value::from(60)),
                    ]),
                ),
            ]),
        )?;

        let menu = session
            .project
            .menu(MenuId(menu_id))
            .ok_or("missing menu")?;
        let rect = menu.buttons.first().ok_or("missing button")?.rect;

        assert_eq!((rect.x, rect.y, rect.w, rect.h), (64, 200, 300, 60));

        // 枠外は check が検出し、コマンドはロールバックされる。
        let out_of_frame = session.execute(
            "button.setRect",
            &obj(&[
                ("menu", Value::from(menu_id)),
                ("button", Value::from(0)),
                (
                    "rect",
                    obj(&[
                        ("x", Value::from(700)),
                        ("y", Value::from(0)),
                        ("w", Value::from(300)),
                        ("h", Value::from(60)),
                    ]),
                ),
            ]),
        );
        assert!(out_of_frame.is_err());

        let menu = session
            .project
            .menu(MenuId(menu_id))
            .ok_or("missing menu")?;
        assert_eq!(menu.buttons.first().ok_or("missing button")?.rect, rect);

        Ok(())
    }

    #[test]
    fn menu_list_output() -> Result<(), Box<dyn Error>> {
        let mut session = Session::new();
        let created = session.execute("menu.create", &obj(&[]))?;
        let menu_id = value_u64(&created, "menu")?;

        session.execute(
            "menu.addButton",
            &obj(&[
                ("menu", Value::from(menu_id)),
                ("label", Value::String("Play".to_string())),
                ("target", Value::String("stop".to_string())),
            ]),
        )?;

        let list = session.execute("menu.list", &obj(&[]))?;
        let menus = list.as_array().ok_or("expected array")?;
        let menu = menus
            .first()
            .ok_or("missing menu")?
            .as_object()
            .ok_or("expected object")?;

        assert_eq!(menu.get("id").and_then(Value::as_u64), Some(menu_id));
        // M6.1444: the first menu's name has no number, as in Encore (it was the item number, "Menu 1").
        assert_eq!(menu.get("name").and_then(Value::as_str), Some("Menu"));
        assert_eq!(menu.get("defaultButton").and_then(Value::as_u64), Some(0));

        let buttons = menu
            .get("buttons")
            .and_then(Value::as_array)
            .ok_or("missing buttons")?;
        let button = buttons
            .first()
            .ok_or("missing button")?
            .as_object()
            .ok_or("expected object")?;

        assert_eq!(button.get("label").and_then(Value::as_str), Some("Play"));
        assert_eq!(button.get("link").and_then(Value::as_str), Some("stop"));

        let rect = button
            .get("rect")
            .and_then(Value::as_object)
            .ok_or("missing rect")?;
        assert_eq!(rect.get("x").and_then(Value::as_u64), Some(160));
        assert_eq!(rect.get("y").and_then(Value::as_u64), Some(120));
        assert_eq!(rect.get("w").and_then(Value::as_u64), Some(400));
        assert_eq!(rect.get("h").and_then(Value::as_u64), Some(48));

        Ok(())
    }
}
