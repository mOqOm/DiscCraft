//! M6.1725: the window's thread does not open the new file of a Replace. Replace Asset and Locate Asset (one way, from
//! the Project panel, its context menu, the Properties panel and the File menu) pointed the asset at the new file at
//! once, on the window's thread, which opened it there: all of a program or transport stream read for its index
//! (M6.1723's measuring test, [`crate::window_reads_tests`]: 30 to 66 MiB of files of 12 seconds in one pass), each
//! reading a tenth of a second or more on a network drive. Now what the Replace asks of the new file is asked ahead on
//! a thread of its own, the file opened there as a timeline's is, and the Replace is put off until it is, as any edit
//! put off ([`crate::put_off`]): the status bar says the file is being read, it is one Edit ▸ Undo, and what is asked
//! for meanwhile is made after it, in order. A command of the control channel waits for it so too (its reply comes once
//! it is made, as before: `control`'s tests). And files dropped with a PSD, imported once the PSD is read, are imported
//! as they are without one: what they play is worked out on threads of their own, not by reading them on the window's
//! thread.

#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use crate::confirm::PendingAction;
use crate::i18n::{tl, tlf};
use crate::ui_test::Window;
use disccraft_project::AssetId;
use disccraft_test_support::{LONGEST_WAIT, TempDir, ffmpeg};
use serde_json::json;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

/// How much longer each reading of the files the test slows takes: asking a file ahead takes a few readings, longer
/// than the moment the window waits for it.
const SLOW: Duration = Duration::from_millis(250);

/// A DVD's program stream (NTSC MPEG-2 and AC-3) at `path`, its pictures `pictures` seconds long and its sound `sound`
/// seconds, made by ffmpeg; whether it could be made (not without ffmpeg).
pub(crate) fn program_stream(path: &Path, pictures: u32, sound: u32) -> bool {
    let Some(ffmpeg) = ffmpeg() else {
        eprintln!("ffmpeg not found; skipping");
        return false;
    };
    Command::new(ffmpeg)
        .args(["-v", "error", "-y", "-f", "lavfi", "-t"])
        .arg(pictures.to_string())
        .args([
            "-i",
            "testsrc2=size=720x480:rate=30000/1001",
            "-f",
            "lavfi",
            "-t",
        ])
        .arg(sound.to_string())
        .args(["-i", "sine=frequency=440:sample_rate=48000"])
        .args(["-target", "ntsc-dvd", "-aspect", "4:3", "-f", "dvd"])
        .arg(path)
        .status()
        .is_ok_and(|status| status.success())
}

/// A window that does not wait for what is read on threads of their own (as the user's), in English, with the videos
/// `paths` imported (each made first: a short MPEG-2 stream), and their asset ids.
fn window_with(paths: &[PathBuf]) -> (Window, Vec<AssetId>) {
    let mut window = Window::new();
    window.app.language = crate::i18n::Language::En;
    window.app.new_project();
    let ids = paths
        .iter()
        .map(|path| {
            crate::evening_tests::video(path, 2);
            let imported = window.run("asset.import", json!({ "path": path }));
            AssetId(imported["asset"].as_u64().unwrap())
        })
        .collect();
    window.app.wait_reads = false;
    let _ = window.settle();
    (window, ids)
}

/// `gesture` as the window's pass makes it (which does not wait for what is read on threads of their own); what this
/// thread read of media files meanwhile, in bytes.
fn in_a_pass(window: &mut Window, gesture: impl FnOnce(&mut Window)) -> u64 {
    disccraft_transcode::count_reads_for_tests();
    let before = disccraft_transcode::reads_here_for_tests().bytes;
    {
        let _pass = disccraft_build::NoWait::begin(true);
        let _documents = disccraft_photo::NoWait::begin(true);
        gesture(window);
    }
    disccraft_transcode::reads_here_for_tests().bytes - before
}

/// Passes until the edits put off are made (and what waited for them goes on).
fn until_made(window: &mut Window) {
    let started = Instant::now();
    while !window.app.put_off.is_empty() || window.app.after_put_off.is_some() {
        assert!(started.elapsed() < LONGEST_WAIT, "never made");
        let _ = window.pass(Vec::new());
        std::thread::sleep(Duration::from_millis(5));
    }
    let _ = window.settle();
}

/// The files of the assets `ids` of `window`'s project.
fn paths_of(window: &Window, ids: &[AssetId]) -> Vec<Option<PathBuf>> {
    let assets = &window.app.session.project.assets;
    ids.iter()
        .map(|id| assets.get(id).map(|asset| PathBuf::from(&asset.path)))
        .collect()
}

/// The name of the asset `id` of `window`'s project.
fn name_of(window: &Window, id: AssetId) -> Option<String> {
    let assets = &window.app.session.project.assets;
    assets.get(&id).map(|asset| asset.name.clone())
}

/// The readings of the files whose paths have `mark` in them are troubled (slowed by `by`, failing from `after` bytes
/// into a file on) until this goes, also when the test fails before it lets them be.
struct Troubled(&'static str);

impl Troubled {
    fn on(mark: &'static str, by: Duration, after: Option<u64>) -> Self {
        disccraft_transcode::troubled_reads_for_tests(mark, by, Some(after.unwrap_or(u64::MAX)));
        Self(mark)
    }
}

impl Drop for Troubled {
    fn drop(&mut self) {
        disccraft_transcode::troubled_reads_for_tests(self.0, Duration::ZERO, None);
    }
}

/// A Replace whose new file is read slowly (a network drive) is put off, the window's thread reading nothing of it: the
/// status bar says it is being read, the asset keeps its file meanwhile, and once the file is asked the asset is
/// pointed at it, as one Edit ▸ Undo. The window's thread opened the file at once, every reading of it waited for.
#[test]
fn a_replace_asks_of_its_new_file_off_the_windows_thread() {
    let mark = "m1725-replaced-off";
    let dir = TempDir::new(mark).unwrap();
    let old = dir.join("old.m2v");
    let (mut window, ids) = window_with(std::slice::from_ref(&old));
    let new = dir.join(format!("{mark}.m2v"));
    crate::evening_tests::video(&new, 3);
    let steps = window.app.session.undo_depth();
    let troubled = Troubled::on(mark, SLOW, None);
    let read = in_a_pass(&mut window, |window| {
        window.app.relink_asset_to(ids[0], &new)
    });
    let waits = (
        window.app.put_off.len(),
        window.app.status.clone(),
        paths_of(&window, &ids),
    );
    drop(troubled);
    until_made(&mut window);
    let made = (
        paths_of(&window, &ids),
        window.app.session.undo_depth() - steps,
    );
    let _ = window.run("edit.undo", json!({}));
    let undone = paths_of(&window, &ids);
    let reading = tlf!("Reading {name}…", name = format!("{mark}.m2v"));
    assert_eq!(
        (read, waits),
        (0, (1, reading, vec![Some(old.clone())])),
        "put off, nothing of it read on the window's thread"
    );
    assert_eq!(made, (vec![Some(new)], 1));
    assert_eq!(undone, vec![Some(old)]);
}

/// What is asked for while a Replace waits for its new file is made after it, in the order it was asked for, each one
/// Edit ▸ Undo: another Replace (of a file asked at once), a name, an asset deleted, and Undo, which takes back the
/// deletion (the last asked for before it), not the Replace. None goes to another asset.
#[test]
fn what_is_asked_for_while_a_replace_waits_is_made_after_it() {
    let mark = "m1725-replace-in-line";
    let dir = TempDir::new(mark).unwrap();
    let olds = ["a.m2v", "b.m2v", "c.m2v"].map(|name| dir.join(name));
    let (mut window, ids) = window_with(&olds);
    let (new, other) = (dir.join(format!("{mark}.m2v")), dir.join("other.m2v"));
    crate::evening_tests::video(&new, 3);
    crate::evening_tests::video(&other, 3);
    let (steps, named) = (window.app.session.undo_depth(), name_of(&window, ids[0]));
    // (A Replace names the asset after its new file, as Encore CS6's does, when it was named after the old one.)
    let renamed = Some(mark.to_owned());
    let troubled = Troubled::on(mark, SLOW, None);
    let mut answers = Vec::new();
    let _ = in_a_pass(&mut window, |window| {
        window.app.relink_asset_to(ids[0], &new);
        window.app.relink_asset_to(ids[1], &other);
        let rename = json!({ "kind": "asset", "id": ids[0].0, "name": "Renamed" });
        answers.push(window.app.run_command_for("project.rename", rename));
        let remove = json!({ "kind": "asset", "id": ids[2].0 });
        answers.push(window.app.run_command_for("project.remove", remove));
        answers.push(window.app.run_command_for("edit.undo", json!({})));
    });
    let waiting = (window.app.put_off.len(), paths_of(&window, &ids));
    drop(troubled);
    until_made(&mut window);
    let made = (
        paths_of(&window, &ids),
        name_of(&window, ids[0]),
        window.app.session.undo_depth() - steps,
    );
    let mut undone = Vec::new();
    for _ in 0..3 {
        let _ = window.run("edit.undo", json!({}));
        undone.push((paths_of(&window, &ids), name_of(&window, ids[0])));
    }
    let still = Err(disccraft_engine::STILL_READING.to_owned());
    let at = |paths: [&PathBuf; 3]| paths.map(|path| Some(path.clone())).to_vec();
    assert_eq!(answers, vec![still.clone(), still.clone(), still]);
    assert_eq!(waiting, (5, at([&olds[0], &olds[1], &olds[2]])));
    assert_eq!(
        made,
        (at([&new, &other, &olds[2]]), Some("Renamed".to_owned()), 3)
    );
    assert_eq!(
        undone,
        vec![
            (at([&new, &other, &olds[2]]), renamed.clone()),
            (at([&new, &olds[1], &olds[2]]), renamed),
            (at([&olds[0], &olds[1], &olds[2]]), named),
        ]
    );
}

/// A new project asked for while a Replace waits waits for it (as for any edit put off, M6.1413): the Replace goes into
/// the project it was asked in, and the question about its unsaved changes comes then; the new project has nothing of
/// it.
#[test]
fn a_replace_goes_into_the_project_it_was_asked_in() {
    let mark = "m1725-replace-then-new";
    let dir = TempDir::new(mark).unwrap();
    let (mut window, ids) = window_with(&[dir.join("old.m2v")]);
    let new = dir.join(format!("{mark}.m2v"));
    crate::evening_tests::video(&new, 3);
    let troubled = Troubled::on(mark, SLOW, None);
    let _ = in_a_pass(&mut window, |window| {
        window.app.relink_asset_to(ids[0], &new)
    });
    let ctx = window.ctx.clone();
    let form = crate::new_project::NewProjectForm::default();
    window
        .app
        .confirm_or_run(&ctx, PendingAction::NewProject(Box::new(form)));
    let waits = window.app.after_put_off.is_some();
    drop(troubled);
    until_made(&mut window);
    let question = tlf!("Save changes to {name}?", name = tl!("Untitled"));
    let asked = (window.shows(&question), paths_of(&window, &ids));
    let _ = window.click(tl!("No"));
    let after = window.app.session.project.assets.len();
    assert!(waits, "the new project waits");
    assert_eq!(asked, (true, vec![Some(new)]), "{:?}", window.shown);
    assert_eq!(after, 0);
}

/// What a Replace of `old`'s asset with the new file `new` (troubled from `after` bytes into it on, slowly) says and
/// makes, in a window that waits for the file at once on its thread (`at_once`, as before M6.1725) or puts it off: the
/// status bar's words once the files are read (the folder of the files said as `<dir>`), the asset's file, and whether it
/// was put off.
fn replaced(
    old: &Path,
    new: &Path,
    mark: &'static str,
    after: Option<u64>,
    at_once: bool,
) -> (String, Vec<Option<PathBuf>>, bool) {
    let (mut window, ids) = window_with(&[old.to_path_buf()]);
    let troubled = Troubled::on(mark, Duration::from_millis(20), after);
    // (At once as the window's thread made it before: nothing asked ahead.)
    window.app.wait_reads = at_once;
    let _ = in_a_pass(&mut window, |window| {
        window.app.relink_asset_to(ids[0], new)
    });
    window.app.wait_reads = false;
    let put_off = !window.app.put_off.is_empty();
    // (What the status bar says once it is made: after the pass that makes it, or one after it at once.)
    let started = Instant::now();
    loop {
        let _ = window.pass(Vec::new());
        if window.app.put_off.is_empty() {
            break;
        }
        assert!(started.elapsed() < LONGEST_WAIT, "never made");
        std::thread::sleep(Duration::from_millis(5));
    }
    // (Then what it says once the files are read, which "Reading media…" gives way to.)
    let _ = window.settle_media();
    drop(troubled);
    let dir = new.parent().unwrap().display().to_string();
    let status = window.app.status.replace(&dir, "<dir>");
    let paths = paths_of(&window, &ids).into_iter().map(|path| {
        path.map(|path| PathBuf::from(path.display().to_string().replace(&dir, "<dir>")))
    });
    (status, paths.collect(), put_off)
}

/// A Replace with a file that is no media, and with one whose drive goes away while it is read, put off while it is
/// asked ahead, is made once the asking ends (it does not wait on), and says and does what it did at once: the same
/// words once the files are read (not "Reading media…"), the asset's file as at once.
#[test]
fn a_replace_with_a_file_that_cannot_be_read_ends_as_at_once() {
    let mark = "m1725-replace-unread";
    let dirs = ["at-once", "put-off"].map(|name| TempDir::new(&format!("{mark}-{name}")).unwrap());
    let mut results = Vec::new();
    for (dir, at_once) in dirs.iter().zip([true, false]) {
        let old = dir.join("old.m2v");
        // (No media at all, and a program stream whose drive goes after its first 64 KiB.)
        let junk = dir.join(format!("{mark}-junk.mpg"));
        std::fs::write(&junk, vec![0x5a_u8; 256 << 10]).unwrap();
        let going = dir.join(format!("{mark}-going.mpg"));
        if !program_stream(&going, 2, 2) {
            return;
        }
        results.push((
            replaced(&old, &junk, mark, None, at_once),
            replaced(&old, &going, mark, Some(64 << 10), at_once),
        ));
    }
    let (once, put_off) = (&results[0], &results[1]);
    println!("M1725 at once: {once:?}\nM1725 put off: {put_off:?}");
    assert!(put_off.0.2 && put_off.1.2, "put off while asked");
    let reading = tl!("Reading media…");
    assert!(
        [&once.0, &once.1, &put_off.0, &put_off.1]
            .iter()
            .all(|(status, _, _)| status.as_str() != &*reading),
        "still reading"
    );
    let said =
        |(status, paths, _): &(String, Vec<Option<PathBuf>>, bool)| (status.clone(), paths.clone());
    assert_eq!(said(&put_off.0), said(&once.0), "a file that is no media");
    assert_eq!(said(&put_off.1), said(&once.1), "a drive that goes");
}

/// Locate Asset of an asset whose file was moved with another's (both offline): the file chosen is asked ahead off the
/// window's thread (put off meanwhile), and the other is found with it, in the same Edit ▸ Undo, as at once.
#[test]
fn a_located_file_is_asked_ahead_and_finds_the_others_moved_with_it() {
    let mark = "m1725-located";
    let dir = TempDir::new(mark).unwrap();
    let (was, moved) = (dir.join("was"), dir.join(format!("{mark}-now")));
    std::fs::create_dir_all(&moved).unwrap();
    let olds = [was.join("one.m2v"), was.join("two.m2v")];
    let nows = [moved.join("one.m2v"), moved.join("two.m2v")];
    // (Imported where they are now, then taken as moved from where they were: the window holds the files open, which
    // cannot be moved then on Windows. Made again, the files are new to what was asked of them.)
    let (mut window, ids) = window_with(&nows);
    for (id, old) in ids.iter().zip(&olds) {
        let asset = window.app.session.project.assets.get_mut(id).unwrap();
        asset.path = old.display().to_string();
        asset.offline = true;
    }
    for now in &nows {
        crate::evening_tests::video(now, 3);
    }
    let _ = window.settle();
    let steps = window.app.session.undo_depth();
    let chosen = nows[0].clone();
    let troubled = Troubled::on(mark, SLOW, None);
    let answer = craft_dialogs::Answer::Paths(vec![chosen.clone()]);
    let ctx = window.ctx.clone();
    let read = in_a_pass(&mut window, |window| {
        window.app.relink_asset(ids[0]);
        window
            .app
            .dialogs
            .set_override(Some(Box::new(move |_request| answer.clone())));
        for _ in 0..4 {
            window.app.pump_dialogs(&ctx);
            window.app.dialogs.show_pending(None::<&eframe::Frame>);
        }
        window.app.pump_dialogs(&ctx);
    });
    let waits = (window.app.put_off.len(), paths_of(&window, &ids));
    drop(troubled);
    until_made(&mut window);
    let made = (
        paths_of(&window, &ids),
        window.app.session.undo_depth() - steps,
    );
    let _ = window.run("edit.undo", json!({}));
    let undone = paths_of(&window, &ids);
    let at = |paths: &[PathBuf; 2]| paths.iter().cloned().map(Some).collect::<Vec<_>>();
    assert_eq!((read, waits), (0, (1, at(&olds))));
    assert_eq!(made, (at(&nows), 1));
    assert_eq!(undone, at(&olds));
}

/// Files dropped with a PSD are imported once the PSD is read, as they are without one: the window's thread does not
/// read a program stream through for whether its sound plays on after its pictures (that is worked out on a thread of
/// its own, and the video is marked so once it is, without an edit). Imported after the PSD, it waited for that on the
/// window's thread, which read all of the file.
#[test]
fn files_dropped_with_a_psd_are_not_read_through_on_the_windows_thread() {
    let mark = "m1725-dropped-with-a-psd";
    let dir = TempDir::new(mark).unwrap();
    let (video, psd) = (
        dir.join(format!("{mark}.mpg")),
        dir.join(format!("{mark}.psd")),
    );
    // (Its sound plays on two seconds after its pictures.)
    if !program_stream(&video, 2, 4) {
        return;
    }
    let layer = disccraft_photo::PsdLayer::Raster {
        name: "Background".to_owned(),
        rgba: vec![200_u8; 64 * 64 * 4],
        visible: true,
    };
    disccraft_photo::write_layered_psd(&psd, 64, 64, &[layer]).unwrap();
    let size = std::fs::metadata(&video).unwrap().len();
    let mut window = Window::new();
    window.app.language = crate::i18n::Language::En;
    window.app.new_project();
    window.app.wait_reads = false;
    let _ = window.settle();
    disccraft_transcode::count_reads_for_tests();
    let before = disccraft_transcode::reads_here_for_tests().bytes;
    let _ = window.drop_pass(&[psd, video.clone()]);
    let mark_of = |window: &Window| {
        let assets = &window.app.session.project.assets;
        let asset = assets
            .values()
            .find(|asset| Path::new(&asset.path) == video);
        asset.map(|asset| (asset.sound_past_pictures, asset.sound_unknown))
    };
    let started = Instant::now();
    while mark_of(&window) != Some((true, false))
        || !window.app.pending_reads.is_empty()
        || !window.app.put_off.is_empty()
    {
        if started.elapsed() > LONGEST_WAIT {
            break;
        }
        let _ = window.pass(Vec::new());
        std::thread::sleep(Duration::from_millis(5));
    }
    let read = disccraft_transcode::reads_here_for_tests().bytes - before;
    println!("M1725 read {read} of {size} on the window's thread");
    assert_eq!(
        (mark_of(&window), read < size / 2),
        (Some((true, false)), true),
        "{read} of {size}"
    );
}
