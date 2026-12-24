//! Drop-down choices on craft-ui's `Select` (M9.83), the one the other Craft apps show: a field with the picked entry
//! that opens a list of them (keys, type-ahead and the wheel as in every Craft app). In place of egui's `ComboBox`.

use craft_ui::contract::{Bind, Entry, Props as _, Show as _, Sizing};
use craft_ui::pickers::Select;

/// How wide craft-ui draws a field no width is asked for.
const OWN_WIDTH: f32 = 192.0;
/// The narrowest a field gets in a narrow panel.
const LEAST_WIDTH: f32 = 64.0;

/// A choice among options, built and then shown: `Choice::new(name, current).option(value, text)…show(ui)`.
pub(crate) struct Choice<T> {
    /// The accessible name (the field's own label is drawn beside it).
    label: String,
    current: T,
    entries: Vec<Entry<T>>,
    /// The field's width, in points; the widest option's without it.
    width: Option<f32>,
    /// The face for a current value that is none of the options.
    unlisted: Option<String>,
    /// The open list is at least this wide, in points.
    list_width: Option<f32>,
    /// A filter field above the list narrows it as the user types (a long list: fonts).
    searchable: bool,
    /// Salts the field's id (a row shown by a shared function); its place among its siblings without it.
    id_source: Option<egui::IdSalt>,
    enabled: bool,
    /// The field's hover text, given to the field itself (M6.582: one attached to its response afterwards claimed the
    /// field's layer a second time while its list was open, and a debug build stopped).
    tooltip: Option<String>,
    /// The value changes only by a pick in the open list ([`Choice::pick_only`]).
    pick_only: bool,
    /// The field stands for several values that differ ([`Choice::mixed`]).
    mixed: bool,
    /// The field is as wide as its widest option ([`Choice::fit`]).
    fit: bool,
}

/// What a shown [`Choice`] gives back.
pub(crate) struct Chosen<T> {
    /// The field's response (for a hover text, or where a pick whip lands).
    pub(crate) response: egui::Response,
    /// The option picked in this pass, when it differs from the current value.
    pub(crate) picked: Option<T>,
}

impl<T: Clone + PartialEq + Send + Sync + 'static> Choice<T> {
    /// A choice named `label` (a field label's colon is left out) with `current` picked.
    pub(crate) fn new(label: impl Into<String>, current: T) -> Self {
        let label: String = label.into();
        Self {
            label: label.trim_end_matches([':', '：']).to_owned(),
            current,
            entries: Vec::new(),
            width: None,
            unlisted: None,
            list_width: None,
            searchable: false,
            id_source: None,
            enabled: true,
            tooltip: None,
            pick_only: false,
            mixed: false,
            fit: false,
        }
    }

    /// An option: `value`, shown as `text`.
    pub(crate) fn option(mut self, value: T, text: impl Into<String>) -> Self {
        self.add(value, text);
        self
    }

    /// The options `(value, text)` in order.
    pub(crate) fn options<S: Into<String>>(
        mut self,
        options: impl IntoIterator<Item = (T, S)>,
    ) -> Self {
        for (value, text) in options {
            self.add(value, text);
        }
        self
    }

    /// Adds an option (in a loop).
    pub(crate) fn add(&mut self, value: T, text: impl Into<String>) {
        self.entries.push(Entry::new(value, text.into()));
    }

    /// Adds an option that is shown but cannot be picked unless `enabled`.
    pub(crate) fn add_enabled(&mut self, value: T, text: impl Into<String>, enabled: bool) {
        self.entries
            .push(Entry::new(value, text.into()).enabled(enabled));
    }

    /// Adds an option as craft-ui's `Entry` (one with a description or with why it cannot be picked).
    pub(crate) fn add_entry(&mut self, entry: Entry<T>) {
        self.entries.push(entry);
    }

    /// Adds a line between the options before and after it.
    pub(crate) fn add_separator(&mut self) {
        self.entries.push(Entry::separator());
    }

    /// The field is `width` points wide.
    pub(crate) fn width(mut self, width: f32) -> Self {
        self.width = Some(width);
        self
    }

    /// The open list is at least `width` points wide.
    pub(crate) fn list_width(mut self, width: f32) -> Self {
        self.list_width = Some(width);
        self
    }

    /// Adds `id_source` to the field's id, so that it keeps its open list and state whatever is shown before it.
    pub(crate) fn id_source(mut self, id_source: impl std::hash::Hash + std::fmt::Debug) -> Self {
        self.id_source = Some(egui::IdSalt::new(id_source));
        self
    }

    /// A filter field above the open list narrows it as the user types.
    pub(crate) fn searchable(mut self) -> Self {
        self.searchable = true;
        self
    }

    /// The field shows `text` while the current value is none of the options.
    pub(crate) fn unlisted(mut self, text: impl Into<String>) -> Self {
        self.unlisted = Some(text.into());
        self
    }

    /// The field takes no input unless `enabled`.
    /// The field's hover text.
    pub(crate) fn tooltip(mut self, text: impl Into<String>) -> Self {
        self.tooltip = Some(text.into());
        self
    }

    pub(crate) fn enabled(mut self, enabled: bool) -> Self {
        self.enabled = enabled;
        self
    }

    /// The value changes only by a pick in the open list (M6.1255, M6.1258): no option is a stop of a step over the
    /// closed field (the arrows, Home, End, the wheel), and the wheel over it scrolls what it is in. Once opened, the
    /// list keeps the keyboard until a press elsewhere, so the keys and the wheel of the panel around it stepped such a
    /// value unseen: a language, which the disc gives the players.
    pub(crate) fn pick_only(mut self) -> Self {
        self.pick_only = true;
        self
    }

    /// M6.1270: when `mixed`, the field stands for several items whose values differ (a combined sheet in the
    /// Properties panel): no option is ticked, the field shows the [`Choice::unlisted`] text (empty without one), and
    /// any option picked is given back, the current value's too.
    pub(crate) fn mixed(mut self, mixed: bool) -> Self {
        self.mixed = mixed;
        self
    }

    /// M6.1315: the field is as wide as its widest option, not a field's own width: a short value in a long row (a
    /// quality preset's frame rate). In a dialog's row the width asked for with [`Choice::width`] gave way to it.
    pub(crate) fn fit(mut self) -> Self {
        self.fit = true;
        self
    }

    /// Shows the field.
    pub(crate) fn show(self, ui: &mut egui::Ui) -> Chosen<T> {
        if self.pick_only {
            use craft_ui::runtime::env::{WheelScope, with_env};
            with_env(
                ui,
                |set| set.wheel = Some(WheelScope::Scroll),
                |ui| self.show_here(ui),
            )
        } else {
            self.show_here(ui)
        }
    }

    /// Shows the field in `ui` as it is.
    fn show_here(self, ui: &mut egui::Ui) -> Chosen<T> {
        let Self {
            label,
            current,
            entries,
            width,
            unlisted,
            list_width,
            searchable,
            id_source,
            enabled,
            tooltip,
            pick_only,
            mixed,
            fit,
        } = self;
        let entries: Vec<Entry<T>> = if pick_only {
            entries
                .into_iter()
                .map(|entry| entry.stepped(false))
                .collect()
        } else {
            entries
        };
        if mixed {
            // The options as `Some`, bound to `None`, which none of them is.
            let lifted: Vec<Entry<Option<T>>> = entries.iter().map(lift).collect();
            let shown = Shown {
                label,
                current: None,
                entries: &lifted,
                width,
                unlisted: Some(unlisted.unwrap_or_default()),
                list_width,
                searchable,
                id_source,
                enabled,
                tooltip,
                fit,
            }
            .show(ui);
            return Chosen {
                response: shown.response,
                picked: shown.picked.flatten(),
            };
        }
        Shown {
            label,
            current,
            entries: &entries,
            width,
            unlisted,
            list_width,
            searchable,
            id_source,
            enabled,
            tooltip,
            fit,
        }
        .show(ui)
    }
}

/// M6.1411: what [`in_use`] keeps of a field with a long list from the pass before.
#[derive(Clone)]
struct Seen<V> {
    /// The field's id (its response's).
    field: egui::Id,
    rect: egui::Rect,
    /// The field may have opened its list: it was pointed at, pressed or had the keyboard, and a list or a menu has
    /// been open since.
    open: bool,
    /// The options were all given to it in the pass before, as they were then.
    all: Option<V>,
}

/// M6.1411: whether the field of a long list kept as `key` ([`note_use`]) is given all its options in this pass, whose
/// options are as `options` tells (a project's revision, say). craft-ui's `Select` measures every option it is given,
/// its list closed too: once, and again whenever they change (a rename changes the names of a link field's targets).
/// A field nobody has used since its options changed needs only the option it shows; one in use needs them all: the
/// pointer is over it (the wheel steps it, a press opens its list), it has the keyboard (the arrows, Home, End and
/// type-ahead step it), an accessibility client asks something, or it was in use when a list or a menu opened that is
/// still open. Once given them, it keeps them until they change (each change of the options it is given is measured
/// again). A field not shown in the pass before has none of them.
pub(crate) fn in_use<V: Clone + PartialEq + Send + Sync + 'static>(
    ui: &egui::Ui,
    key: egui::Id,
    options: &V,
) -> bool {
    let Some(seen) = ui.data(|data| data.get_temp::<Seen<V>>(key)) else {
        return false;
    };
    if seen.all.as_ref() == Some(options) {
        return true;
    }
    let ctx = ui.ctx();
    let near = ctx.read_response(seen.field).is_some_and(|response| {
        response.contains_pointer()
            || response.hovered()
            || response.has_focus()
            || response.is_pointer_button_down_on()
    }) || ui.input(|input| {
        input
            .pointer
            .hover_pos()
            .is_some_and(|at| seen.rect.contains(at))
    });
    let asked = ui.input(|input| {
        input
            .events
            .iter()
            .any(|event| matches!(event, egui::Event::AccessKitActionRequest(_)))
    });
    near || ctx.memory(|memory| memory.has_focus(seen.field)) || asked || listed(ctx, &seen)
}

/// Whether the field may have its list open ([`Seen::open`]).
fn listed<V>(ctx: &egui::Context, seen: &Seen<V>) -> bool {
    seen.open
        && craft_ui::runtime::overlay::any_open(ctx, craft_ui::runtime::overlay::OpenFilter::Keys)
}

/// M6.1411: keeps the field of a long list shown in this pass as `key` (its `response`), given all its options as
/// `options` tells when `all` ([`in_use`]).
pub(crate) fn note_use<V: Clone + PartialEq + Send + Sync + 'static>(
    ui: &egui::Ui,
    key: egui::Id,
    options: &V,
    all: bool,
    response: &egui::Response,
) {
    let ctx = ui.ctx();
    let before = ui
        .data(|data| data.get_temp::<Seen<V>>(key))
        .is_some_and(|seen| listed(ctx, &seen));
    let open = before
        || response.contains_pointer()
        || response.has_focus()
        || response.clicked()
        || response.is_pointer_button_down_on();
    let seen = Seen {
        field: response.id,
        rect: response.rect,
        open,
        all: all.then(|| options.clone()),
    };
    ui.data_mut(|data| data.insert_temp(key, seen));
}

/// An option of a [`Choice`] as one of a mixed choice's ([`Choice::mixed`]).
fn lift<T: Clone>(entry: &Entry<T>) -> Entry<Option<T>> {
    if entry.is_emphasized_separator() {
        return Entry::emphasized_separator();
    }
    if entry.is_separator() {
        return Entry::separator();
    }
    let Some(value) = entry.value() else {
        return Entry::heading(entry.label().clone());
    };
    let mut lifted = Entry::new(Some(value.clone()), entry.label().clone())
        .enabled(entry.is_enabled())
        .checked(entry.is_checked())
        .stepped(entry.is_stepped());
    if entry.face_label() != entry.label() {
        lifted = lifted.closed_label(entry.face_label().clone());
    }
    if let Some(icon) = entry.icon_spec() {
        lifted = lifted.icon(icon.clone());
    }
    if let Some(reason) = entry.why_disabled() {
        lifted = lifted.disabled_reason(reason.clone());
    }
    if let Some(text) = entry.description_text() {
        lifted = lifted.description(text.clone());
    }
    if let Some(key) = entry.key_text() {
        lifted = lifted.key(key);
    }
    if let Some(key) = entry.full_key_text() {
        lifted = lifted.full_key(key);
    }
    lifted
}

/// A [`Choice`]'s field as it is shown.
struct Shown<'a, V> {
    label: String,
    current: V,
    entries: &'a [Entry<V>],
    width: Option<f32>,
    unlisted: Option<String>,
    list_width: Option<f32>,
    searchable: bool,
    id_source: Option<egui::IdSalt>,
    enabled: bool,
    tooltip: Option<String>,
    fit: bool,
}

impl<V: Clone + PartialEq + Send + Sync + 'static> Shown<'_, V> {
    fn show(self, ui: &mut egui::Ui) -> Chosen<V> {
        let Self {
            label,
            current,
            entries,
            width,
            unlisted,
            list_width,
            searchable,
            id_source,
            enabled,
            tooltip,
            fit,
        } = self;
        // A field in a disabled part of the window is disabled too, as egui's own are.
        let mut select = Select::new(label, Bind::given(current.clone()), entries)
            .enabled(enabled && ui.is_enabled());
        if let Some(text) = unlisted {
            select = select.unlisted_label(text);
        }
        if let Some(width) = list_width {
            select = select.list_width(width);
        }
        if searchable {
            select = select.searchable();
        }
        if let Some(id_source) = id_source {
            select = select.id_salt(id_source);
        }
        if let Some(text) = tooltip {
            select = select.tooltip(text);
        }
        // M6.1004: no wider than the room the row has left (in a narrow panel its end, with the arrow, lay outside).
        let room = if ui.layout().main_wrap() {
            ui.max_rect().width()
        } else {
            ui.available_width()
        }
        .max(LEAST_WIDTH);
        let width = match width {
            None if room < OWN_WIDTH => Some(room),
            width => width.map(|width| width.min(room)),
        };
        let output = match width {
            _ if fit => select.sizing(Sizing::Content).show(ui),
            Some(width) => {
                let size = egui::vec2(width, ui.spacing().interact_size.y);
                let layout = egui::Layout::left_to_right(egui::Align::Center);
                ui.allocate_ui_with_layout(size, layout, |ui| {
                    ui.set_max_width(width);
                    select.sizing(Sizing::FillWidth).show(ui)
                })
                .inner
            }
            None => select.show(ui),
        };
        let picked = output
            .events
            .committed()
            .cloned()
            .filter(|picked| *picked != current);
        Chosen {
            response: output.response,
            picked,
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

    use super::Choice;

    /// A choice shows in a window with the UI runtime, as wide as asked, and picks nothing until a person does.
    #[test]
    fn a_choice_shows_at_its_width_and_picks_nothing_by_itself() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        let mut shown = None;
        for _ in 0..3 {
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let chosen = Choice::new("Size:", 2_u8)
                    .options([(1, "One"), (2, "Two"), (3, "Three")])
                    .width(180.0)
                    .show(ui);
                shown = Some((chosen.response.rect.width(), chosen.picked));
            });
            output.textures_delta.clear();
        }
        let (width, picked) = shown.unwrap();
        assert!((width - 180.0).abs() < 1.0, "{width}");
        assert_eq!(picked, None);
    }

    /// M6.1004: in a row with less room than its width, and than the width it has by itself, a choice ends with the row.
    #[test]
    fn a_choice_is_no_wider_than_its_row() {
        let ctx = egui::Context::default();
        crate::framework::install_headless(&ctx);
        for (row, asked, wide) in [
            (400.0, None, super::OWN_WIDTH),
            (400.0, Some(180.0), 180.0),
            (120.0, None, 120.0),
            (120.0, Some(180.0), 120.0),
        ] {
            let mut shown = 0.0;
            for _ in 0..3 {
                let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                    ui.set_max_width(row);
                    let mut choice = Choice::new("Size:", 2_u8).options([(1, "One"), (2, "Two")]);
                    if let Some(asked) = asked {
                        choice = choice.width(asked);
                    }
                    shown = choice.show(ui).response.rect.width();
                });
                output.textures_delta.clear();
            }
            assert!((shown - wide).abs() < 1.0, "{row} {asked:?}: {shown}");
        }
    }
}
