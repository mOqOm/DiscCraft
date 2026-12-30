//! What a user does with the window on an ordinary evening (M6.1061 and after): one project after another, files that
//! come and go.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::app::Selection;
use crate::i18n::Language;
use crate::ui_test::Window;
use crate::workspace::Panel;
use disccraft_project::{AssetId, TimelineId};
use serde_json::{Value, json};
use std::path::Path;

/// A second in the project's ticks.
const SECOND: i64 = 254_016_000_000;

/// An NTSC MPEG-2 stream of `seconds` seconds: the headers of its pictures, whose lengths are all that is asked for.
pub(crate) fn video(path: &Path, seconds: usize) {
    let mut stream = Vec::new();
    for picture in 0..seconds * 30 {
        if picture % 15 == 0 {
            // The sequence (720 x 480, 4:3, 29.97 frames a second) and its extension, and a closed group.
            stream.extend([
                0, 0, 1, 0xB3, 0x2D, 0x01, 0xE0, 0x24, 0x4E, 0x20, 0x23, 0x80,
            ]);
            stream.extend([0, 0, 1, 0xB5, 0x14, 0x82, 0x00, 0x01, 0x00, 0x00]);
            stream.extend([0, 0, 1, 0xB8, 0x00, 0x08, 0x00, 0x40]);
        }
        // An I picture, its coding extension and a slice of nothing.
        let order = u8::try_from(picture % 15).unwrap();
        stream.extend([0, 0, 1, 0x00, order >> 2, (order << 6) | 0x0F, 0xFF, 0xF8]);
        stream.extend([0, 0, 1, 0xB5, 0x8F, 0xFF, 0xF3, 0x41, 0x80]);
        stream.extend([0, 0, 1, 0x01, 0x22, 0x80, 0x80]);
    }
    std::fs::write(path, stream).unwrap();
}

fn number(value: &Value, key: &str) -> u64 {
    value[key].as_u64().unwrap()
}

/// A project of one timeline with the video at `path` and `chapters` chapter points a second apart, its timeline in the
/// viewer.
pub(crate) fn film(window: &mut Window, path: &Path, chapters: u32) -> (AssetId, TimelineId) {
    window.app.new_project();
    let asset = number(
        &window.run("asset.import", json!({ "path": path })),
        "asset",
    );
    let made = window.run("timeline.create", json!({ "asset": asset }));
    let timeline = number(&made, "timeline");
    for at in 1..=chapters {
        let time = i64::from(at) * SECOND;
        let _ = window.run(
            "timeline.addChapter",
            json!({ "timeline": timeline, "time": time }),
        );
    }
    let id = TimelineId(timeline);
    window.app.select(Selection::Timeline(id));
    window.app.show_panel(Panel::TimelineViewer);
    let _ = window.settle_media();
    (AssetId(asset), id)
}

/// The length the timeline viewer has for `timeline`, in whole seconds.
fn length(window: &Window, timeline: TimelineId) -> i64 {
    let measured = window.app.timeline_lengths.get(&timeline.0);
    measured.map_or(0, |length| length.seconds().round() as i64)
}

/// M6.1061: the second project of an evening opens at its own start: its timeline has the number the first one's had,
/// and opened with that one's length, playhead and chosen chapter (which Delete then took off this one).
#[test]
fn the_next_projects_timeline_starts_afresh() {
    let dir = disccraft_test_support::TempDir::new("next-project").unwrap();
    let (short, long) = (dir.join("short.m2v"), dir.join("long.m2v"));
    video(&short, 10);
    video(&long, 40);
    let mut window = Window::new();
    window.app.language = Language::En;
    let (_, first) = film(&mut window, &long, 4);
    assert_eq!(length(&window, first), 40);
    crate::timeline_view::set_playhead_seconds(&window.ctx, first, 33.0);
    crate::timeline_view::set_selected_chapter(&window.ctx, first, Some(3));
    let _ = window.settle();

    let (asset, second) = film(&mut window, &short, 4);
    assert_eq!(first, second, "the same number in both projects");
    assert_eq!(length(&window, second), 10);
    let playhead = crate::timeline_view::playhead_seconds(&window.ctx, second);
    assert!(playhead < 0.01, "{playhead}");
    let chosen = crate::timeline_view::selected_chapter(&window.ctx, second);
    assert_eq!(chosen, None);

    // Another file in the asset's place, a longer one: M6.1603, the clip keeps its length, as in Encore CS6.
    window.app.relink_asset_to(asset, &long);
    let _ = window.settle_media();
    assert_eq!(length(&window, second), 10, "{}", window.app.status);
    window.run("edit.undo", json!({}));
    let _ = window.settle_media();
    assert_eq!(length(&window, second), 10, "undone");
}

/// M6.1061: a button copied in one project and pasted in the next keeps its look; its link goes nowhere, unless the
/// item of that number is the same one there (the project opened again).
#[test]
fn a_copied_button_does_not_play_the_next_projects_items() {
    let dir = disccraft_test_support::TempDir::new("copied-button").unwrap();
    let (one, other) = (dir.join("one.m2v"), dir.join("other.m2v"));
    video(&one, 2);
    video(&other, 2);
    let mut window = Window::new();
    window.app.language = Language::En;
    let menu = |window: &mut Window| {
        let made = window.run("menu.create", json!({ "name": "Main" }));
        let menu = disccraft_project::MenuId(number(&made, "menu"));
        window.app.select(Selection::Menu(menu));
        window.app.show_panel(Panel::MenuViewer);
        let _ = window.settle();
        menu
    };
    let (_, timeline) = film(&mut window, &one, 0);
    let from = menu(&mut window);
    let link = json!({ "timeline": timeline.0, "chapter": 0 });
    let button = window.run(
        "menu.addButton",
        json!({ "menu": from.0, "label": "Play", "target": link }),
    );
    let linked = |window: &Window, menu| {
        let menu = window.app.session.project.menu(menu).unwrap();
        menu.buttons.last().unwrap().link.clone()
    };
    assert_ne!(
        linked(&window, from),
        disccraft_project::Link::NotSet,
        "{button}"
    );
    window.app.selected_buttons = vec![0];
    let ctx = window.ctx.clone();
    assert!(window.app.copy_buttons(&ctx));

    for (path, kept) in [(&other, false), (&one, true)] {
        let (_, next) = film(&mut window, path, 0);
        assert_eq!(next, timeline, "the same number in every project");
        let menu = menu(&mut window);
        window.app.paste_buttons();
        let pasted = window.app.session.project.menu(menu).unwrap().buttons[0].clone();
        assert_eq!(pasted.label, "Play");
        let goes = pasted.link != disccraft_project::Link::NotSet;
        assert_eq!(goes, kept, "{}: {:?}", path.display(), pasted.link);
        assert_eq!(window.app.status.contains("another project"), !kept);
    }
}

/// M6.1061: the Project Preview of the project open before closes when another takes its place.
#[test]
fn the_preview_closes_with_its_project() {
    let dir = disccraft_test_support::TempDir::new("preview-closes").unwrap();
    let path = dir.join("film.m2v");
    video(&path, 2);
    let mut window = Window::new();
    window.app.language = Language::En;
    let (_, timeline) = film(&mut window, &path, 0);
    let link = json!({ "timeline": timeline.0, "chapter": 0 });
    let _ = window.run("nav.setFirstPlay", json!({ "target": link }));
    window.app.open_project_preview(json!({}));
    let _ = window.settle();
    assert!(
        window.app.project_preview.is_some(),
        "{}",
        window.app.status
    );
    window.app.new_project();
    let _ = window.settle();
    assert!(window.app.project_preview.is_none());
}

/// Passes until `done`, at most [`disccraft_test_support::LONGEST_WAIT`] (M6.1369: it was 500 passes, about 10 s,
/// which a busy machine can take).
fn until(window: &mut Window, done: impl Fn(&Window) -> bool) -> bool {
    until_in(window, disccraft_test_support::LONGEST_WAIT, done)
}

/// M6.1667: [`until`], at most `most`.
fn until_in(
    window: &mut Window,
    most: std::time::Duration,
    done: impl Fn(&Window) -> bool,
) -> bool {
    let started = std::time::Instant::now();
    while started.elapsed() < most {
        let _ = window.pass(Vec::new());
        if done(window) {
            return true;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    false
}

/// M6.1062: a USB stick pulled out and put back while the project is open: its files are said to be gone, and are there
/// again (their length too) without opening the project anew.
#[test]
fn files_that_go_and_come_back_are_followed() {
    let dir = disccraft_test_support::TempDir::new("files-come-back").unwrap();
    let path = dir.join("film.m2v");
    video(&path, 20);
    let mut window = Window::new();
    window.app.language = Language::En;
    let (asset, timeline) = film(&mut window, &path, 0);
    assert_eq!(length(&window, timeline), 20);
    let revision = window.app.session.revision;
    let offline = move |window: &Window| window.app.session.project.assets[&asset].offline;
    let problem = |window: &Window| {
        let problems = &window.app.problems;
        problems
            .iter()
            .any(|problem| problem.code == "assetOffline")
    };

    std::fs::rename(&path, dir.join("away.m2v")).unwrap();
    window.focus(false);
    let _ = window.settle();
    assert!(!offline(&window));
    window.focus(true);
    assert!(until(&mut window, offline), "{}", window.app.status);
    let status = window.app.status.clone();
    assert!(status.contains("not found any more: 1 (film"), "{status}");
    let _ = window.settle();
    assert!(problem(&window), "{:?}", window.app.problems);
    // Neither an edit nor something to undo.
    assert_eq!(window.app.session.revision, revision);
    // What an edit says stays: the disc's size cannot be worked out without the file, which was said in its place.
    window.run("disc.setName", json!({ "name": "FILM" }));
    let edited = window.app.status.clone();
    let _ = window.settle();
    assert_eq!(window.app.status, edited);

    // Put back while the window has the focus.
    std::fs::rename(dir.join("away.m2v"), &path).unwrap();
    assert!(until(&mut window, move |window| !offline(window)));
    let status = window.app.status.clone();
    assert!(status.contains("found again: 1 (film"), "{status}");
    let _ = window.settle_media();
    assert!(!problem(&window));
    assert_eq!(length(&window, timeline), 20);
}

/// M6.1062: what an import could not take in, and which files cannot be read, is still said once the others are read
/// ("Media read" was all).
#[test]
fn what_an_import_lacks_stays_said() {
    let dir = disccraft_test_support::TempDir::new("import-lacks").unwrap();
    let [film, notes, damaged] =
        ["film.m2v", "notes.docx", "cut off.mp4"].map(|name| dir.join(name));
    video(&film, 5);
    std::fs::write(&notes, b"no media").unwrap();
    std::fs::write(&damaged, b"not a video at all").unwrap();
    let mut window = Window::new();
    window.app.language = Language::En;
    let _ = window.drop_files(&[film, notes]);
    let _ = window.settle_media();
    let said = "Imported 1 files. Not imported: 1 (notes.docx first).";
    assert_eq!(window.app.status, said);

    let _ = window.drop_files(&[damaged]);
    let _ = window.settle_media();
    let status = window.app.status.clone();
    assert!(
        status.starts_with("Files that cannot be read: 1 (cut off"),
        "{status}"
    );
    let asset = *window.app.session.project.assets.keys().last().unwrap();
    window.app.create_timeline(asset);
    let _ = window.settle_media();
    let status = window.app.status.clone();
    assert!(
        status.starts_with("“cut off.mp4” cannot be read"),
        "{status}"
    );
}

/// M6.1062: a file that another program still has for itself (a recording being finished) is read when it lets go. It was
/// taken for one that cannot be read until DiscCraft was started anew.
#[cfg(windows)]
#[test]
fn a_file_another_program_holds_is_read_when_it_lets_go() {
    use std::os::windows::fs::OpenOptionsExt as _;
    let dir = disccraft_test_support::TempDir::new("held-file").unwrap();
    let path = dir.join("recording.m2v");
    video(&path, 5);
    let mut alone = std::fs::OpenOptions::new();
    let held = alone.read(true).share_mode(0).open(&path).unwrap();
    let mut window = Window::new();
    window.app.language = Language::En;
    let _ = window.drop_files(&[path]);
    let _ = window.settle_media();
    let says = |words: &'static str| move |window: &Window| window.app.status.starts_with(words);
    let opened = "Files that cannot be opened now: 1 (recording";
    assert!(until(&mut window, says(opened)), "{}", window.app.status);
    drop(held);
    assert!(until(&mut window, says("Files found again: 1 (recording")));
    let asset = *window.app.session.project.assets.keys().last().unwrap();
    window.app.create_timeline(asset);
    let timeline = *window.app.session.project.timelines.keys().last().unwrap();
    window.app.select(Selection::Timeline(timeline));
    window.app.show_panel(Panel::TimelineViewer);
    let read = until(&mut window, |window| length(window, timeline) == 5);
    assert!(read, "{}", window.app.status);
}

/// M6.1660: a project of a timeline made of the video at `path` (whose path has `mark` in it) while it could not be read
/// (each reading of it failed), its timeline in the viewer; the file can be read once it is made.
fn made_unread(window: &mut Window, path: &Path, mark: &str) -> TimelineId {
    disccraft_transcode::troubled_reads_for_tests(mark, std::time::Duration::ZERO, Some(0));
    window.app.language = Language::En;
    window.app.new_project();
    let _ = window.drop_files(&[path.to_path_buf()]);
    let _ = window.settle_media();
    let asset = *window.app.session.project.assets.keys().last().unwrap();
    window.app.create_timeline(asset);
    let _ = window.settle_media();
    let timeline = *window.app.session.project.timelines.keys().last().unwrap();
    window.app.select(Selection::Timeline(timeline));
    window.app.show_panel(Panel::TimelineViewer);
    let _ = window.settle_media();
    disccraft_transcode::troubled_reads_for_tests(mark, std::time::Duration::ZERO, None);
    timeline
}

/// M6.1660: a file that could not be read while it was opened (a network drive that went for a while, a disk that gave an
/// error) is read once it can be, in a while, without the user doing anything: it stayed one that cannot be read until
/// DiscCraft was started anew.
#[test]
fn a_file_that_could_not_be_read_is_read_once_it_can_be() {
    let mark = "read-once-it-can-be";
    let dir = disccraft_test_support::TempDir::new(mark).unwrap();
    let path = dir.join(format!("{mark}.m2v"));
    video(&path, 5);
    let wait = std::time::Duration::from_millis(200);
    disccraft_transcode::again_waits_for_tests(mark, Some(wait));
    let mut window = Window::new();
    let timeline = made_unread(&mut window, &path, mark);
    let unread = (length(&window, timeline), window.app.status.clone());
    let read = until(&mut window, |window| length(window, timeline) == 5);
    disccraft_transcode::again_waits_for_tests(mark, None);
    assert!(
        unread.0 == 0 && unread.1.contains("cannot be read"),
        "{unread:?}"
    );
    assert!(read, "{}", window.app.status);
}

/// M6.1667: a file that could not be read while it was opened is read once it can be also in a window of another DiscCraft
/// of the same program (as tests are run): the first window to ask took the files opened again, and another's timeline
/// stayed without its length (`a_file_that_could_not_be_read_is_read_once_it_can_be` did not end, run beside others).
#[test]
fn a_file_opened_again_is_told_to_each_window() {
    use std::time::Duration;
    let mark = "told-to-each-window";
    let dir = disccraft_test_support::TempDir::new(mark).unwrap();
    let path = dir.join(format!("{mark}.m2v"));
    video(&path, 5);
    let wait = Duration::from_millis(300);
    disccraft_transcode::again_waits_for_tests(mark, Some(wait));
    let mut window = Window::new();
    let timeline = made_unread(&mut window, &path, mark);
    let unread = length(&window, timeline);
    // Another window, of the same project, opens it again once its time is up, and asks first what was opened again.
    // (M6.1666: one of another project does not open it again.)
    let mut other = Window::new();
    other.app.session.project = window.app.session.project.clone();
    disccraft_transcode::slow_opens_for_tests(mark, wait);
    std::thread::sleep(wait + wait / 2);
    let most = Duration::from_secs(20);
    let started = until_in(&mut other, most, |_| disccraft_transcode::warming(&path));
    let opened = until_in(&mut other, most, |_| !disccraft_transcode::warming(&path));
    let _ = other.pass(Vec::new());
    disccraft_transcode::slow_opens_for_tests(mark, Duration::ZERO);
    let read = until_in(&mut window, most, |window| length(window, timeline) == 5);
    disccraft_transcode::again_waits_for_tests(mark, None);
    assert_eq!(unread, 0, "while it could not be read");
    assert!(started, "opened again by the other window");
    assert!(opened && read, "{}", window.app.status);
}

/// M6.1667: two files that could not be read while they were opened, opened again at other times, are both read once they
/// can be.
#[test]
fn two_files_that_could_not_be_read_are_read_once_they_can_be() {
    use std::time::Duration;
    let marks = ["read-once-first", "read-once-second"];
    let dir = disccraft_test_support::TempDir::new("read-once-two").unwrap();
    let paths = marks.map(|mark| dir.join(format!("{mark}.m2v")));
    for (mark, (path, wait)) in marks.iter().zip(paths.iter().zip([200, 600])) {
        video(path, 5);
        disccraft_transcode::again_waits_for_tests(mark, Some(Duration::from_millis(wait)));
        disccraft_transcode::troubled_reads_for_tests(mark, Duration::ZERO, Some(0));
    }
    let mut window = Window::new();
    window.app.language = Language::En;
    let _ = window.drop_files(&paths);
    let _ = window.settle_media();
    let assets: Vec<AssetId> = window.app.session.project.assets.keys().copied().collect();
    let mut timelines = Vec::new();
    for asset in &assets {
        window.app.create_timeline(*asset);
        let _ = window.settle_media();
        timelines.push(*window.app.session.project.timelines.keys().last().unwrap());
    }
    window.app.show_panel(Panel::TimelineViewer);
    let mut unread = Vec::new();
    for timeline in &timelines {
        window.app.select(Selection::Timeline(*timeline));
        let _ = window.settle_media();
        unread.push(length(&window, *timeline));
    }
    for mark in marks {
        disccraft_transcode::troubled_reads_for_tests(mark, Duration::ZERO, None);
    }
    let most = Duration::from_secs(20);
    let mut lengths = Vec::new();
    for timeline in &timelines {
        window.app.select(Selection::Timeline(*timeline));
        let _ = until_in(&mut window, most, |window| length(window, *timeline) == 5);
        lengths.push(length(&window, *timeline));
    }
    for mark in marks {
        disccraft_transcode::again_waits_for_tests(mark, None);
    }
    assert_eq!(
        (assets.len(), unread),
        (2, vec![0, 0]),
        "while they could not be read"
    );
    assert_eq!(lengths, [5, 5], "{}", window.app.status);
}

/// M6.1667: a window with nothing else to do shows a file that could not be read as read a moment after it is opened again:
/// it was drawn again only when the next time to open one again was up (twice the wait before it, up to an hour), or at the
/// user's next move.
#[test]
fn an_idle_window_shows_a_file_read_once_it_is_opened_again() {
    use std::time::{Duration, Instant};
    let mark = "shown-once-opened-again";
    let dir = disccraft_test_support::TempDir::new(mark).unwrap();
    let path = dir.join(format!("{mark}.m2v"));
    video(&path, 5);
    let wait = Duration::from_secs(3);
    disccraft_transcode::again_waits_for_tests(mark, Some(wait));
    let mut window = Window::new();
    let timeline = made_unread(&mut window, &path, mark);
    let unread = length(&window, timeline);
    // Its opening again takes a second.
    disccraft_transcode::slow_opens_for_tests(mark, Duration::from_secs(1));
    // Drawn only when it asks to be (as eframe draws it).
    let began = Instant::now();
    let most = Duration::from_secs(30);
    let (mut opening, mut shown) = (None, None);
    while shown.is_none() && began.elapsed() < most {
        std::thread::sleep(window.drawn_again.min(most.saturating_sub(began.elapsed())));
        let _ = window.pass(Vec::new());
        if opening.is_none() && disccraft_transcode::warming(&path) {
            opening = Some(Instant::now());
        }
        if length(&window, timeline) == 5 {
            shown = opening.map(|opening| opening.elapsed());
        }
    }
    disccraft_transcode::slow_opens_for_tests(mark, Duration::ZERO);
    disccraft_transcode::again_waits_for_tests(mark, None);
    assert_eq!(unread, 0, "while it could not be read");
    // (Twice the wait before the fix.)
    let soon = shown.is_some_and(|shown| shown < Duration::from_secs(4));
    assert!(soon, "{opening:?} {shown:?}: {}", window.app.status);
}

/// M6.1660: a file that could not be read while it was opened, chosen again with Replace Asset once it can be, is read at
/// once: it stayed one that cannot be read until DiscCraft was started anew.
#[test]
fn a_file_that_could_not_be_read_is_read_when_it_is_chosen_again() {
    let mark = "chosen-again-once-read";
    let dir = disccraft_test_support::TempDir::new(mark).unwrap();
    let path = dir.join(format!("{mark}.m2v"));
    video(&path, 5);
    // (Not opened again in the meantime.)
    let hour = std::time::Duration::from_secs(60 * 60);
    disccraft_transcode::again_waits_for_tests(mark, Some(hour));
    let mut window = Window::new();
    let timeline = made_unread(&mut window, &path, mark);
    let unread = length(&window, timeline);
    let asset = *window.app.session.project.assets.keys().last().unwrap();
    window.app.relink_asset_to(asset, &path);
    let read = until(&mut window, |window| length(window, timeline) == 5);
    disccraft_transcode::again_waits_for_tests(mark, None);
    assert_eq!(unread, 0, "while it could not be read");
    assert!(read, "{}", window.app.status);
}

/// M6.1660: a file that could not be read while it was opened, as its drive was going, is read once the drive is back and
/// the file is found again: it stayed one that cannot be read until DiscCraft was started anew.
#[test]
fn a_file_that_could_not_be_read_is_read_when_its_drive_comes_back() {
    let mark = "drive-comes-back";
    let dir = disccraft_test_support::TempDir::new(mark).unwrap();
    let (path, away) = (dir.join(format!("{mark}.m2v")), dir.join("away.m2v"));
    video(&path, 5);
    // (Not opened again in the meantime.)
    let hour = std::time::Duration::from_secs(60 * 60);
    disccraft_transcode::again_waits_for_tests(mark, Some(hour));
    let mut window = Window::new();
    let timeline = made_unread(&mut window, &path, mark);
    let unread = length(&window, timeline);
    let asset = *window.app.session.project.assets.keys().last().unwrap();
    let offline = move |window: &Window| window.app.session.project.assets[&asset].offline;
    std::fs::rename(&path, &away).unwrap();
    // (Looked for when the window is back in front.)
    window.focus(false);
    let _ = window.settle();
    window.focus(true);
    let gone = until(&mut window, offline);
    std::fs::rename(&away, &path).unwrap();
    let back = until(&mut window, move |window| !offline(window));
    let read = until(&mut window, |window| length(window, timeline) == 5);
    disccraft_transcode::again_waits_for_tests(mark, None);
    assert_eq!(unread, 0, "while it could not be read");
    assert!(gone && back && read, "{}", window.app.status);
}

/// M6.1666: a file that could not be read while it was opened, of a project closed since, is not opened again in a while:
/// it was for as long as DiscCraft ran (10, 30, 70 and 150 seconds after, then every hour), a network drive that went too.
#[test]
fn a_file_of_a_project_closed_since_is_not_opened_again() {
    use std::time::{Duration, Instant};
    let mark = "closed-since-unread";
    let dir = disccraft_test_support::TempDir::new(mark).unwrap();
    let path = dir.join(format!("{mark}.m2v"));
    video(&path, 5);
    disccraft_transcode::again_waits_for_tests(mark, Some(Duration::from_millis(100)));
    let began = Instant::now();
    disccraft_transcode::troubled_reads_for_tests(mark, Duration::ZERO, Some(0));
    let mut window = Window::new();
    window.app.language = Language::En;
    window.app.new_project();
    let _ = window.drop_files(std::slice::from_ref(&path));
    let _ = window.settle_media();
    let asset = *window.app.session.project.assets.keys().last().unwrap();
    window.app.create_timeline(asset);
    let _ = window.settle_media();
    let unread = window.app.status.clone();
    window.app.new_project();
    let _ = window.settle();
    let opening = |_: &Window| disccraft_transcode::warming(&path);
    let settled = until(&mut window, |window| !opening(window));
    // Each reading of it now waits, as one of a network drive that went does: it is seen being opened again. (Its time
    // to be opened again, doubled each time from a tenth of a second, is up within twice as long as it has been refused.)
    disccraft_transcode::troubled_reads_for_tests(mark, Duration::from_secs(60), Some(0));
    let watched = began.elapsed().saturating_mul(2) + Duration::from_secs(1);
    let watched = watched.min(disccraft_test_support::LONGEST_WAIT);
    let from = Instant::now();
    let mut opened = false;
    while from.elapsed() < watched && !opened {
        let _ = window.pass(Vec::new());
        opened = opening(&window);
        std::thread::sleep(Duration::from_millis(20));
    }
    disccraft_transcode::troubled_reads_for_tests(mark, Duration::ZERO, None);
    let done = until(&mut window, |window| !opening(window));
    disccraft_transcode::close_media(&path);
    disccraft_transcode::again_waits_for_tests(mark, None);
    assert!(unread.contains("cannot be read"), "{unread}");
    assert!(settled && done);
    assert!(
        !opened,
        "opened again {:?} after its project was closed",
        from.elapsed()
    );
}

/// M6.1080: photos saved again in another app are the new ones, in the Project panel and in the menu that shows one, once
/// the window is back in front: the old ones stayed until the project was opened again.
#[test]
fn photos_saved_in_another_app_are_shown_anew() {
    let photo = |path: &Path, (width, height): (u32, u32)| {
        let file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
        let mut png = png::Encoder::new(file, width, height);
        png.set_color(png::ColorType::Grayscale);
        let mut png = png.write_header().unwrap();
        let shade = u8::try_from(width % 256).unwrap();
        png.write_image_data(&vec![shade; (width * height) as usize])
            .unwrap();
    };
    let dir = disccraft_test_support::TempDir::new("photo-saved").unwrap();
    let paths = ["beach.png", "harbour.png"].map(|name| dir.join(name));
    for path in &paths {
        photo(path, (96, 48));
    }
    let mut window = Window::new();
    window.app.language = Language::En;
    window.app.new_project();
    let assets = paths.clone().map(|path| {
        let asset = window.run("asset.import", json!({ "path": path }));
        AssetId(number(&asset, "asset"))
    });
    let menu = number(
        &window.run("menu.create", json!({ "name": "Main" })),
        "menu",
    );
    let background = json!({ "menu": menu, "asset": assets[0].0 });
    let _ = window.run("menu.setBackground", background);
    let menu = disccraft_project::MenuId(menu);
    window.app.select(Selection::Menu(menu));
    window.app.show_panel(Panel::MenuViewer);
    let ctx = window.ctx.clone();
    let thumbnail = move |window: &mut Window, asset| {
        let started = std::time::Instant::now();
        while started.elapsed() < disccraft_test_support::LONGEST_WAIT {
            if let Some(texture) = window.app.asset_thumbnail(&ctx, asset) {
                return texture.size();
            }
            let _ = window.pass(Vec::new());
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        panic!("no thumbnail: {}", window.app.status)
    };
    let drawn = |window: &Window| {
        window
            .app
            .menu_texture
            .as_ref()
            .map(|menu| menu.handle.id())
    };
    let _ = window.settle_media();
    let wide = assets.map(|asset| thumbnail(&mut window, asset));
    assert!(wide[0][0] > wide[0][1] && wide[0] == wide[1], "{wide:?}");
    let first = drawn(&window);
    assert!(first.is_some(), "{}", window.app.status);

    // One of them, while the other app has the focus.
    let says = |words: &'static str| move |window: &Window| window.app.status.starts_with(words);
    window.focus(false);
    let _ = window.settle();
    photo(&paths[0], (48, 96));
    let _ = window.settle();
    assert_eq!(drawn(&window), first);
    window.focus(true);
    assert!(
        until(&mut window, says("Updated beach")),
        "{}",
        window.app.status
    );
    // (Not while it may still be being written.)
    let written = std::fs::metadata(&paths[0]).unwrap().modified().unwrap();
    assert!(written.elapsed().unwrap() >= std::time::Duration::from_secs(2));
    let _ = window.settle_media();
    let tall = assets.map(|asset| thumbnail(&mut window, asset));
    assert!(tall[0][0] < tall[0][1] && tall[1] == wide[1], "{tall:?}");
    let second = drawn(&window);
    assert!(second.is_some() && second != first);

    // Both, the first of them once more.
    window.focus(false);
    let _ = window.settle();
    photo(&paths[0], (64, 64));
    photo(&paths[1], (48, 96));
    window.focus(true);
    let both = "Files saved by another app, read again: 2 (beach";
    assert!(until(&mut window, says(both)), "{}", window.app.status);
    let _ = window.settle_media();
    let now = assets.map(|asset| thumbnail(&mut window, asset));
    assert!(now[0][0] == now[0][1] && now[1] == tall[0], "{now:?}");
    assert_ne!(drawn(&window), second);

    // M6.1169: one saved a while after the other (a set of photos exported to the project's folder): each is read once it
    // is written, the first while the second may still be being written, and both are told of. (It said "Updated
    // harbour." alone.)
    window.focus(false);
    let _ = window.settle();
    photo(&paths[0], (96, 48));
    let earlier = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    let first = std::fs::File::options().write(true).open(&paths[0]);
    first.unwrap().set_modified(earlier).unwrap();
    photo(&paths[1], (96, 48));
    window.app.status.clear();
    window.focus(true);
    assert!(
        until(&mut window, says("Updated beach")),
        "{}",
        window.app.status
    );
    assert!(until(&mut window, says(both)), "{}", window.app.status);
    // One saved later is told of alone again.
    window.focus(false);
    let _ = window.settle();
    photo(&paths[1], (64, 64));
    window.focus(true);
    assert!(
        until(&mut window, says("Updated harbour")),
        "{}",
        window.app.status
    );
}

/// M6.1558: a photo still being written when the files were looked at waits until it is written, however late the window
/// takes the answer (a busy computer): it was read as if it were done once the answer came more than two seconds after it
/// was written, together with the one saved before it (M6.1169's "read again: 2" at once, in place of the first alone).
#[test]
fn a_photo_being_written_when_looked_at_waits_however_late_the_answer_is() {
    let photo = |path: &Path, width: u32| {
        let file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
        let mut png = png::Encoder::new(file, width, 48);
        png.set_color(png::ColorType::Grayscale);
        let mut png = png.write_header().unwrap();
        png.write_image_data(&vec![128; (width * 48) as usize])
            .unwrap();
    };
    let dir = disccraft_test_support::TempDir::new("photo-late").unwrap();
    let paths = ["beach.png", "harbour.png"].map(|name| dir.join(name));
    for path in &paths {
        photo(path, 96);
    }
    let mut window = Window::new();
    window.app.language = Language::En;
    window.app.new_project();
    for path in &paths {
        let _ = window.run("asset.import", json!({ "path": path }));
    }
    let _ = window.settle_media();
    window.focus(false);
    let _ = window.settle();
    // The first saved a while ago, the second just now.
    photo(&paths[0], 64);
    let earlier = std::time::SystemTime::now() - std::time::Duration::from_secs(60);
    let first = std::fs::File::options().write(true).open(&paths[0]);
    first.unwrap().set_modified(earlier).unwrap();
    photo(&paths[1], 64);
    window.app.status.clear();
    // The look starts on the next pass, and its answer is taken a pass later, when the second is three seconds old.
    window.app.file_watch.held = 1;
    window.focus(true);
    let _ = window.pass(Vec::new());
    std::thread::sleep(std::time::Duration::from_secs(3));
    // The first alone, then both.
    let both = "Files saved by another app, read again: 2 (beach";
    let told = |window: &Window| {
        let status = &window.app.status;
        status.starts_with("Updated beach") || status.starts_with(both)
    };
    assert!(until(&mut window, told), "{}", window.app.status);
    assert!(
        window.app.status.starts_with("Updated beach"),
        "{}",
        window.app.status
    );
    let says = |window: &Window| window.app.status.starts_with(both);
    assert!(until(&mut window, says), "{}", window.app.status);
}

/// M6.1064: the computer is asked to stay awake while a job runs, the window minimized or not, and while a film plays in
/// sight; not after.
#[test]
fn the_computer_stays_awake_for_a_job() {
    use disccraft_platform::Awake;
    let mut window = Window::new();
    let awake = |window: &Window| window.app.progress_watch.awake;
    // M6.1054: its threads come after the window's and the other programs' for as long.
    let gives_way = |window: &Window| window.app.progress_watch.gives_way;
    let _ = window.settle();
    assert_eq!(
        (awake(&window), gives_way(&window)),
        (Awake::No, (false, false))
    );

    let (end, ends) = std::sync::mpsc::channel::<()>();
    let options = disccraft_build::BuildOptions {
        output: disccraft_build::OutputKind::Folder,
        path: std::path::PathBuf::from("nowhere"),
        cache: None,
        audio_language: None,
        project_cache: None,
    };
    let project = window.app.session.project.clone();
    let job = move |_: &disccraft_project::Project,
                    _: &disccraft_build::BuildOptions,
                    _: &mut dyn FnMut(&str, f32)| {
        let _ = ends.recv();
        Err("ended".to_owned())
    };
    window.app.transcode_job.start(project, options, job, true);
    let _ = window.settle();
    assert_eq!(
        (awake(&window), gives_way(&window)),
        (Awake::Working, (true, true))
    );
    let _ = window.hidden_pass();
    assert_eq!(
        (awake(&window), gives_way(&window)),
        (Awake::Working, (true, true))
    );
    end.send(()).unwrap();
    let started = std::time::Instant::now();
    while started.elapsed() < disccraft_test_support::LONGEST_WAIT {
        let _ = window.hidden_pass();
        if awake(&window) == Awake::No {
            assert_eq!(gives_way(&window), (false, false));
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    panic!("still kept awake: {}", window.app.status);
}

/// M6.1623: the window's thread comes before DiscCraft's others while the project's menus whose still picture plays under a
/// sound are coded on threads of their own (several at a time, which fill the processor), and not after. It did not.
#[test]
fn the_window_comes_first_while_its_still_menus_are_coded() {
    let dir = disccraft_test_support::TempDir::new("disccraft-window-first").unwrap();
    let sound = dir.path().join("sound.wav");
    disccraft_test_support::made::tone(&sound).unwrap();
    let mut window = Window::new();
    let _ = window.settle();
    assert_eq!(window.app.progress_watch.gives_way, (false, false));
    let project = &mut window.app.session.project;
    project.settings.kind = disccraft_project::DiscKind::BluRay;
    project.settings.bd_video = disccraft_project::BdVideo::Hd1080p23;
    let sound = project.add_asset(&sound).unwrap();
    // (A colour of its own: a picture coded before in this run, or remembered from another, is not coded again.)
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap();
    let colour = now.subsec_nanos().to_le_bytes();
    let menu = project.add_menu(None).unwrap();
    let found = project.menu_mut(menu).unwrap();
    found.background = disccraft_project::MenuBackground::Color {
        color: [colour[0], colour[1], colour[2]],
    };
    found.audio = Some(sound);
    let coded = disccraft_build::still_looked_at(&window.app.session.project);
    assert_eq!(coded.len(), 1);
    let _ = window.hidden_pass();
    assert_eq!(window.app.progress_watch.gives_way, (true, false));
    let started = std::time::Instant::now();
    while coded
        .iter()
        .any(|path| disccraft_build::file_still_looked_at(path))
    {
        assert!(
            started.elapsed() < disccraft_test_support::LONGEST_WAIT,
            "not coded"
        );
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let _ = window.hidden_pass();
    assert_eq!(window.app.progress_watch.gives_way, (false, false));
}

/// M6.1145: a video put behind a menu makes the menu as long as it is (it was 10 seconds whatever the video; M6.1401: and at
/// most 30); a length of one's own stays.
#[test]
fn a_menu_is_as_long_as_the_video_behind_it() {
    let dir = disccraft_test_support::TempDir::new("menu-length").unwrap();
    let mut window = Window::new();
    window.app.language = Language::En;
    window.app.new_project();
    let menu = number(
        &window.run("menu.create", json!({ "name": "Main" })),
        "menu",
    );
    let id = disccraft_project::MenuId(menu);
    let seconds = |window: &Window| {
        let menu = window.app.session.project.menu(id).unwrap();
        menu.motion_seconds()
    };
    for (length, expected) in [(8, 8), (14, 14), (40, 40)] {
        let path = dir.join(format!("loop{length}.m2v"));
        video(&path, length);
        let asset = window.run("asset.import", json!({ "path": path }));
        let asset = AssetId(number(&asset, "asset"));
        window.app.set_background_video(id, asset, None);
        assert_eq!(seconds(&window), Some(expected), "{}", window.app.status);
        window.app.set_background_video(id, asset, Some(5));
        assert_eq!(seconds(&window), Some(5), "{}", window.app.status);
    }
}
