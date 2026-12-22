//! M6.1286: Encore's options of a transition in the Properties panel (a slide's own transition, a slideshow's): the
//! rows of those its kind's tab shows (docs/encore-behavior.md 9.65), Direction, Reverse, Border Width, Border Color,
//! Anti-Aliasing and Position.

use crate::i18n::tl;
use crate::properties::{field_width, prop_label, sheet_check};
use crate::widgets::CraftWidgets as _;
use disccraft_project::{
    TransitionAntiAliasing, TransitionDirection, TransitionKind, TransitionOptions,
};
use egui::Ui;
use serde_json::{Value, json};

/// The largest border width the field takes, in pixels (as the engine's command).
const MAX_BORDER_WIDTH: u32 = 1000;

/// The largest coordinate of the position the fields take, in pixels (as the engine's command).
const MAX_POSITION: u32 = 10_000;

/// The widest a drop-down of the options is.
const CHOICE_WIDTH: f32 = 200.0;

/// Where the items chosen together (the combined sheet) differ in each option: its field is empty, its check box
/// shows the mixed mark.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Mixed {
    direction: bool,
    reverse: bool,
    border_width: bool,
    border_color: bool,
    anti_aliasing: bool,
    position: bool,
}

/// What one option of an item reads, to be compared with another's.
type Key<'a> = &'a dyn Fn(&TransitionOptions) -> Value;

impl Mixed {
    /// The options the chosen items differ in, `differs` telling whether they differ in what a key reads.
    pub(crate) fn of(differs: impl Fn(Key<'_>) -> bool) -> Self {
        Mixed {
            direction: differs(&|options: &TransitionOptions| json!(options.direction.as_str())),
            reverse: differs(&|options: &TransitionOptions| json!(options.reverse)),
            border_width: differs(&|options: &TransitionOptions| json!(options.border_width)),
            border_color: differs(&|options: &TransitionOptions| json!(options.border_color)),
            anti_aliasing: differs(&|options: &TransitionOptions| {
                json!(options.anti_aliasing.as_str())
            }),
            position: differs(&|options: &TransitionOptions| json!(options.position)),
        }
    }
}

/// Encore's direction of a transition as the list names it (the words of a slide's pan).
pub(crate) fn direction_label(direction: TransitionDirection) -> &'static str {
    match direction {
        TransitionDirection::WestToEast => tl!("West to East"),
        TransitionDirection::EastToWest => tl!("East to West"),
        TransitionDirection::NorthToSouth => tl!("North to South"),
        TransitionDirection::SouthToNorth => tl!("South to North"),
        TransitionDirection::NorthwestToSoutheast => tl!("Northwest to Southeast"),
        TransitionDirection::NortheastToSouthwest => tl!("Northeast to Southwest"),
        TransitionDirection::SoutheastToNorthwest => tl!("Southeast to Northwest"),
        TransitionDirection::SouthwestToNortheast => tl!("Southwest to Northeast"),
    }
}

/// How soft a transition's edges are, as the list names it.
fn anti_aliasing_label(anti_aliasing: TransitionAntiAliasing) -> &'static str {
    match anti_aliasing {
        TransitionAntiAliasing::Off => tl!("Off"),
        TransitionAntiAliasing::Low => tl!("Low"),
        TransitionAntiAliasing::Medium => tl!("Medium"),
        TransitionAntiAliasing::High => tl!("High"),
    }
}

/// The rows of the options a transition of `kind` takes (none for Cross Dissolve, Dip to Black, Stretch Out and none
/// at all), showing `options`, empty where `mixed`; the option changed, as the parameter of `slideshow.setTransition`
/// and `slideshow.setSlideTransition` and its value.
pub(crate) fn rows(
    ui: &mut Ui,
    id_source: &str,
    kind: TransitionKind,
    options: TransitionOptions,
    mixed: Mixed,
) -> Option<(&'static str, Value)> {
    let takes = disccraft_build::slide_transitions::takes(disccraft_build::slide_transition(kind));
    let mut changed = None;
    if takes.direction {
        changed = changed.or(direction_row(ui, id_source, options, mixed));
    }
    if takes.reverse {
        ui.horizontal(|ui| {
            prop_label(ui, "");
            let shown = (!mixed.reverse).then_some(options.reverse);
            let (_, picked) = sheet_check(ui, shown, tl!("Reverse"));
            if let Some(reverse) = picked {
                changed = Some(("reverse", json!(reverse)));
            }
        });
    }
    if takes.border {
        changed = changed.or(border_rows(ui, id_source, options, mixed));
    }
    if takes.position {
        changed = changed.or(position_row(ui, options, mixed));
    }
    changed
}

/// Direction's row.
fn direction_row(
    ui: &mut Ui,
    id_source: &str,
    options: TransitionOptions,
    mixed: Mixed,
) -> Option<(&'static str, Value)> {
    let mut changed = None;
    ui.horizontal(|ui| {
        prop_label(ui, tl!("Direction:"));
        let picked = crate::select::Choice::new(tl!("Direction:"), options.direction)
            .id_source(("transition direction", id_source))
            .options(
                TransitionDirection::ALL.map(|direction| (direction, direction_label(direction))),
            )
            .unlisted("")
            .mixed(mixed.direction)
            .width(field_width(ui, 0.0).min(CHOICE_WIDTH))
            .show(ui)
            .picked;
        if let Some(direction) =
            picked.filter(|direction| *direction != options.direction || mixed.direction)
        {
            changed = Some(("direction", json!(direction.as_str())));
        }
    });
    changed
}

/// The rows of the border (its width and colour) and of Anti-Aliasing.
fn border_rows(
    ui: &mut Ui,
    id_source: &str,
    options: TransitionOptions,
    mixed: Mixed,
) -> Option<(&'static str, Value)> {
    let mut changed = None;
    ui.horizontal(|ui| {
        prop_label(ui, tl!("Border width:"));
        let mut width = options.border_width;
        let response = ui.add(
            crate::widgets::Number::new(&mut width)
                .label(tl!("Border width:"))
                .range(0..=MAX_BORDER_WIDTH)
                .blank(mixed.border_width),
        );
        if (response.drag_stopped() || (response.changed() && !response.dragged()))
            && (width != options.border_width || mixed.border_width)
        {
            changed = Some(("borderWidth", json!(width)));
        }
    });
    ui.horizontal(|ui| {
        prop_label(ui, tl!("Border color:"));
        let mut color = options.border_color;
        if ui.color_well_u8(tl!("Border color:"), &mut color).changed() {
            changed = Some(("borderColor", json!(color)));
        }
        if mixed.border_color {
            ui.weak(crate::combined::DIFFERS);
        }
    });
    ui.horizontal(|ui| {
        prop_label(ui, tl!("Anti-aliasing:"));
        let picked = crate::select::Choice::new(tl!("Anti-aliasing:"), options.anti_aliasing)
            .id_source(("transition anti-aliasing", id_source))
            .options(TransitionAntiAliasing::ALL.map(|level| (level, anti_aliasing_label(level))))
            .unlisted("")
            .mixed(mixed.anti_aliasing)
            .width(field_width(ui, 0.0).min(CHOICE_WIDTH))
            .show(ui)
            .picked;
        if let Some(level) =
            picked.filter(|level| *level != options.anti_aliasing || mixed.anti_aliasing)
        {
            changed = Some(("antiAliasing", json!(level.as_str())));
        }
    });
    changed
}

/// Position's row: where Zoom and Iris Round grow from, in pixels of the frame.
fn position_row(
    ui: &mut Ui,
    options: TransitionOptions,
    mixed: Mixed,
) -> Option<(&'static str, Value)> {
    let mut changed = None;
    ui.horizontal(|ui| {
        prop_label(ui, tl!("Position:"));
        let mut position = options.position;
        let mut moved = false;
        for (label, value) in [tl!("X:"), tl!("Y:")].into_iter().zip(position.iter_mut()) {
            ui.label(label);
            let response = ui.add(
                crate::widgets::Number::new(value)
                    .label(label)
                    .range(0..=MAX_POSITION)
                    .blank(mixed.position),
            );
            moved |= response.drag_stopped() || (response.changed() && !response.dragged());
        }
        if moved && (position != options.position || mixed.position) {
            changed = Some(("position", json!(position)));
        }
    });
    changed
}
