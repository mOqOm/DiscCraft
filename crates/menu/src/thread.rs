//! Threaded text (M6.766, GitHub #97): a paragraph text whose lines go on from one box into the next, as a text
//! frame's overset text is threaded into another frame in a layout program. Encore has no such thing; a text left
//! out of its box there stays left out (its overset mark).
//!
//! The frames of a thread are menu texts that share a [`TextThread::id`], in the order of their
//! [`TextThread::part`]. The first frame holds the whole text and its character formatting. [`flow_threads`] sets
//! every later frame's text to the text from where it starts (the first line the frame before it leaves out) with
//! the first frame's character formatting, so that each frame draws, exports and prints as a text of its own, and
//! is called after every edit.

use disccraft_project::{Menu, MenuText, TextSpan, TextThread};
use std::collections::BTreeSet;

/// The texts of thread `id` in `menu`, in their order (by part, then by their place among the menu's texts).
#[must_use]
pub fn thread_frames(menu: &Menu, id: u32) -> Vec<usize> {
    let mut frames: Vec<(u16, usize)> = menu
        .texts
        .iter()
        .enumerate()
        .filter_map(|(index, text)| {
            text.thread
                .filter(|thread| thread.id == id)
                .map(|thread| (thread.part, index))
        })
        .collect();
    frames.sort_unstable();
    frames.into_iter().map(|(_, index)| index).collect()
}

/// The frames of the thread text `index` is in (none for a text on its own).
#[must_use]
pub fn frames_of(menu: &Menu, index: usize) -> Vec<usize> {
    menu.texts
        .get(index)
        .and_then(|text| text.thread)
        .map(|thread| thread_frames(menu, thread.id))
        .unwrap_or_default()
}

/// The frame that goes on from text `index` (none when it is the last of its thread, or on its own).
#[must_use]
pub fn next_frame(menu: &Menu, index: usize) -> Option<usize> {
    let frames = frames_of(menu, index);
    let at = frames.iter().position(|frame| *frame == index)?;
    frames.get(at.saturating_add(1)).copied()
}

/// The frame text `index` goes on from (none for the first frame of a thread, or a text on its own).
#[must_use]
pub fn previous_frame(menu: &Menu, index: usize) -> Option<usize> {
    let frames = frames_of(menu, index);
    let at = frames.iter().position(|frame| *frame == index)?;
    frames.get(at.checked_sub(1)?).copied()
}

/// The text that holds the text of text `index`, and the character it starts from there: the first frame of its
/// thread for a later frame, the text itself (from 0) for a text on its own or a first frame.
#[must_use]
pub fn story_of(menu: &Menu, index: usize) -> (usize, usize) {
    let Some(thread) = menu.texts.get(index).and_then(|text| text.thread) else {
        return (index, 0);
    };
    match thread_frames(menu, thread.id).first() {
        Some(first) if *first != index => {
            (*first, usize::try_from(thread.from).unwrap_or(usize::MAX))
        }
        _ => (index, 0),
    }
}

/// Whether a text can be a frame of a thread: a horizontal paragraph text (it has a box's width and height).
#[must_use]
pub fn threadable(text: &MenuText) -> bool {
    !text.vertical && text.box_width.is_some() && text.box_height.is_some()
}

/// An id no thread of `menu` has.
#[must_use]
pub fn new_thread_id(menu: &Menu) -> u32 {
    menu.texts
        .iter()
        .filter_map(|text| text.thread.map(|thread| thread.id))
        .max()
        .map_or(0, |id| id.saturating_add(1))
}

/// Flows every threaded text of `menu` through its frames (see the module's description). A thread left with one
/// frame, or whose first frame is no longer a horizontal paragraph text, is undone: its frames become texts of
/// their own as they are.
pub fn flow_threads(menu: &mut Menu) {
    let ids: BTreeSet<u32> = menu
        .texts
        .iter()
        .filter_map(|text| text.thread.map(|thread| thread.id))
        .collect();
    for id in ids {
        flow_thread(menu, id);
    }
}

fn flow_thread(menu: &mut Menu, id: u32) {
    let frames = thread_frames(menu, id);
    let first = frames
        .first()
        .and_then(|index| menu.texts.get(*index))
        .filter(|text| threadable(text))
        .cloned();
    let Some(first) = first.filter(|_| frames.len() > 1) else {
        for index in frames {
            if let Some(text) = menu.texts.get_mut(index) {
                text.thread = None;
            }
        }
        return;
    };
    let story: Vec<char> = first.text.chars().collect();
    let total = story.len();
    let mut start = 0_usize;
    let last = frames.len().saturating_sub(1);
    for (part, index) in frames.into_iter().enumerate() {
        let Some(text) = menu.texts.get_mut(index) else {
            continue;
        };
        if part > 0 {
            text.text = story.get(start..).unwrap_or_default().iter().collect();
            text.spans = spans_from(&first.spans, start, total);
            text.size = first.size;
            text.color = first.color;
            text.font.clone_from(&first.font);
            text.font_style.clone_from(&first.font_style);
            text.format = first.format;
            text.frame_scale = first.frame_scale;
            text.vertical = false;
            text.box_width = text.box_width.or(first.box_width);
            text.box_height = text.box_height.or(first.box_height);
        }
        text.thread = Some(TextThread {
            id,
            part: u16::try_from(part).unwrap_or(u16::MAX),
            from: u32::try_from(start).unwrap_or(u32::MAX),
        });
        if part < last {
            let shown = text.clone();
            let rest = shown.text.chars().count();
            let advance = crate::draw::text_flow_break(menu, &shown).unwrap_or(rest);
            start = start.saturating_add(advance).min(total);
        }
    }
}

/// The spans of characters `start..total` of a text, counted from `start`.
fn spans_from(spans: &[TextSpan], start: usize, total: usize) -> Vec<TextSpan> {
    let (Ok(start), Ok(total)) = (u32::try_from(start), u32::try_from(total)) else {
        return Vec::new();
    };
    spans
        .iter()
        .filter_map(|span| {
            let (from, to) = (span.start.max(start), span.end.min(total));
            (from < to).then(|| TextSpan {
                start: from - start,
                end: to - start,
                style: span.style.clone(),
            })
        })
        .collect()
}

/// Whether text `index` passes on the lines its box leaves out to a frame after it (and so shows no overset mark).
#[must_use]
pub fn flows_on(menu: &Menu, text: &MenuText) -> bool {
    text.thread.is_some_and(|thread| {
        menu.texts.iter().any(|other| {
            other
                .thread
                .is_some_and(|later| later.id == thread.id && later.part > thread.part)
        })
    })
}

/// Undoes the thread text `index` is in: every frame keeps, as a text of its own, the text it shows (the last one
/// all the rest, as before); a frame the text did not reach goes. Returns the texts that went (their indices
/// before, the lowest first), or `None` when the text is not threaded.
pub fn unthread(menu: &mut Menu, index: usize) -> Option<Vec<usize>> {
    let frames = frames_of(menu, index);
    if frames.is_empty() {
        return None;
    }
    flow_threads(menu);
    let last = frames.len().saturating_sub(1);
    for (part, frame) in frames.iter().enumerate() {
        let shown = (part < last)
            .then(|| menu.texts.get(*frame).cloned())
            .flatten()
            .and_then(|text| crate::draw::text_flow_break(menu, &text).map(|end| (text, end)));
        let Some(text) = menu.texts.get_mut(*frame) else {
            continue;
        };
        if let Some((whole, end)) = shown {
            let kept: String = whole.text.chars().take(end).collect();
            text.text = kept.trim_end().to_owned();
            let count = text.text.chars().count();
            text.spans = spans_from(&whole.spans, 0, count);
        }
        text.thread = None;
    }
    let mut empty: Vec<usize> = frames
        .into_iter()
        .filter(|frame| {
            menu.texts
                .get(*frame)
                .is_some_and(|text| text.text.trim().is_empty())
        })
        .collect();
    empty.sort_unstable();
    for frame in empty.iter().rev() {
        let _ = menu.texts.remove(*frame);
    }
    Some(empty)
}

#[cfg(test)]
mod tests {
    use disccraft_project::{
        LayerEffects, Link, MenuBackground, MenuText, Orientation, Project, Rect, TextFormat,
        TextThread,
    };
    use std::error::Error;

    const STORY: &str = "The quick brown fox jumps over the lazy dog and runs into the forest where the birds \
        sing all day long";

    /// A frame of thread 7.
    fn frame(text: &str, (x, y): (u16, u16), part: u16) -> MenuText {
        MenuText {
            frame_scale: None,
            text: text.to_owned(),
            x,
            y,
            size: 32,
            box_width: Some(220),
            box_height: Some(120),
            thread: Some(TextThread {
                id: 7,
                part,
                from: 0,
            }),
            color: None,
            font: None,
            font_style: None,
            format: TextFormat::default(),
            shadow: None,
            effects: LayerEffects::default(),
            orientation: Orientation::default(),
            hidden: false,
            locked: false,
            vertical: false,
            spans: Vec::new(),
        }
    }

    /// M6.766: the frames take the story from where each starts; a frame the story does not reach is empty, takes
    /// its box for its outline, and draws and goes into a PSD as the others do; undone, each keeps its lines.
    #[test]
    fn a_story_flows_through_its_frames() -> Result<(), Box<dyn Error>> {
        let mut project = Project::default();
        let menu_id = project.add_menu(None)?;
        let place = Rect {
            x: 500,
            y: 420,
            w: 120,
            h: 40,
        };
        let _ = project.add_button(menu_id, "Play".to_owned(), Some(place), Link::NotSet)?;
        let menu = project.menu_mut(menu_id).ok_or("menu")?;
        menu.background = MenuBackground::Color { color: [0, 0, 0] };
        menu.texts = (0..6_u16)
            .map(|part| {
                let story = if part == 0 { STORY } else { "" };
                let place = (20 + 230 * (part % 3), 40 + 200 * (part / 3));
                frame(story, place, part)
            })
            .collect();
        super::flow_threads(menu);
        let menu = menu.clone();
        let parts: Vec<(u32, String)> = menu
            .texts
            .iter()
            .map(|text| {
                (
                    text.thread.map_or(0, |thread| thread.from),
                    text.text.clone(),
                )
            })
            .collect();
        let mut last = 0;
        for (at, (from, text)) in parts.iter().enumerate() {
            let rest: String = STORY.chars().skip(usize::try_from(*from)?).collect();
            assert_eq!(&rest, text, "frame {at}");
            assert!(at == 0 || *from >= last, "{parts:?}");
            last = *from;
        }
        assert!(parts.get(1).is_some_and(|(from, _)| *from > 0), "{parts:?}");
        // The last frame is empty: the story ends before it.
        let empty = menu.texts.last().ok_or("no frame")?;
        assert!(empty.text.is_empty(), "{parts:?}");
        let rect = super::super::text_rect(&menu, empty);
        assert_eq!((rect.w, rect.h), (220, 120));
        // Only the last frame could show the overset mark.
        for text in menu.texts.iter().take(5) {
            assert!(!super::super::text_overset(&menu, text));
        }
        let _ = super::super::render_menu(&project, &menu)?;
        let (_, _, layers) = super::super::menu_psd_layers(&project, &menu, None)?;
        // The background, the six frames and the button.
        assert_eq!(layers.len(), 8);
        let dir = disccraft_test_support::TempDir::new("menu-thread")?;
        super::super::export_menu_psd(&project, &menu, None, &dir.join("threaded.psd"))?;
        // Undone: the words in order, the empty frames gone.
        let mut undone = menu.clone();
        let removed = super::unthread(&mut undone, 1).ok_or("not threaded")?;
        assert!(
            removed.contains(&5) && removed.iter().all(|index| *index > 1),
            "{removed:?}"
        );
        assert_eq!(undone.texts.len(), 6 - removed.len());
        let words: Vec<&str> = undone
            .texts
            .iter()
            .flat_map(|text| text.text.split_whitespace())
            .collect();
        assert_eq!(words, STORY.split_whitespace().collect::<Vec<_>>());
        assert!(undone.texts.iter().all(|text| text.thread.is_none()));
        // A thread left with one frame, or with a vertical first frame, is no thread.
        let mut single = menu.clone();
        single.texts.truncate(1);
        super::flow_threads(&mut single);
        assert_eq!(single.texts.first().and_then(|text| text.thread), None);
        let mut vertical = menu;
        if let Some(first) = vertical.texts.first_mut() {
            first.vertical = true;
        }
        super::flow_threads(&mut vertical);
        assert!(vertical.texts.iter().all(|text| text.thread.is_none()));
        Ok(())
    }
}
