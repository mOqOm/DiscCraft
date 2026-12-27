//! M6.1603: what a file put in the place of an asset's did to its clips (Replace Asset…, Locate Asset…). As in Encore CS6
//! (docs/encore-behavior.md 9.142) they stay where they were: of a shorter file, black and silence where it ends, which a
//! notice says, naming the timelines whose chapters are now on that black; of a longer one, they keep their length, which
//! the status bar says.

use crate::app::DiscCraftApp;
use crate::i18n::{tl, tlf};
use craft_ui::sections::DialogRole;
use disccraft_project::TimelineId;
use serde_json::Value;

/// The dialog's width.
const WIDTH: f32 = 440.0;
/// The timelines that it names.
const NAMED: usize = 6;

/// The open notice: the timelines it names, with the chapters on the black and the clips with nothing left to play.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct ShorterFile {
    pub(crate) timelines: Vec<(String, u64, u64)>,
}

impl DiscCraftApp {
    /// Says what `answer` (of `asset.setPath`) did: a shorter file the notice, a longer one the status bar. (With a notice
    /// already open, its timelines are named there too.)
    pub(crate) fn tell_of_replaced_file(&mut self, answer: &Value) {
        let listed = |key: &str| {
            answer
                .get(key)
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
        };
        if listed("unused").next().is_some() {
            self.status = tl!(
                "The new file is longer than the one it replaces: its clips keep their length, and the rest of it is not used."
            )
            .to_owned();
        }
        let shorter: Vec<&Value> = listed("shorter").collect();
        if shorter.is_empty() {
            return;
        }
        let named = shorter.iter().filter_map(|found| {
            let number = |key: &str| found.get(key).and_then(Value::as_u64).unwrap_or(0);
            let timeline = TimelineId(found.get("timeline").and_then(Value::as_u64)?);
            let name = self.session.project.timeline(timeline)?.name.clone();
            let (chapters, empty) = (number("chapters"), number("empty"));
            (chapters > 0 || empty > 0).then_some((name, chapters, empty))
        });
        let timelines: Vec<(String, u64, u64)> = named.collect();
        match &mut self.shorter_file {
            Some(open) => open.timelines.extend(timelines),
            None => self.shorter_file = Some(ShorterFile { timelines }),
        }
    }

    /// The dialog of [`Self::tell_of_replaced_file`].
    pub(crate) fn show_shorter_file(&mut self, ui: &mut egui::Ui) {
        let Some(open) = &self.shorter_file else {
            return;
        };
        let answer = crate::widgets::dialog("shorter_file", tl!("Shorter File"))
            .button(tl!("OK"), DialogRole::Accept)
            .show(ui, |ui| {
                ui.set_width(WIDTH);
                ui.label(tl!(
                    "The new file is shorter than the one it replaces. Its clips stay where they were, and black and silence play where the file ends."
                ));
                let mut chapters = false;
                for (name, on_black, empty) in open.timelines.iter().take(NAMED) {
                    ui.add_space(crate::theme::GAP);
                    if *on_black > 0 {
                        chapters = true;
                        ui.label(tlf!(
                            "Chapters now on the black in “{name}”: {count}",
                            name = name,
                            count = on_black
                        ));
                    }
                    if *empty > 0 {
                        ui.label(tlf!(
                            "Clips of “{name}” with nothing left to play: {count}",
                            name = name,
                            count = empty
                        ));
                    }
                }
                let more = open.timelines.len().saturating_sub(NAMED);
                if more > 0 {
                    ui.label(tlf!("and {n} more", n = more));
                }
                if chapters {
                    ui.add_space(crate::theme::GAP);
                    ui.label(tl!("Move those chapters if they are to start on a picture."));
                }
                if open.timelines.iter().any(|(_, _, empty)| *empty > 0) {
                    ui.add_space(crate::theme::GAP);
                    ui.label(tl!(
                        "A clip with nothing left to play stops the build: choose Edit ▸ Undo, or put another file in its place."
                    ));
                }
            })
            .accepted();
        if answer.is_some() {
            self.shorter_file = None;
        }
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]

    use crate::ui_test::Window;
    use serde_json::json;

    /// M6.1603: Replace Asset… of a shorter file: the clips stay where they were, and the notice names the timeline whose
    /// chapter is now on the black. Of a longer one, the status bar says the rest is not used, and nothing is asked.
    #[test]
    fn a_shorter_file_is_told_and_a_longer_one_said() {
        let dir = disccraft_test_support::TempDir::new("shorter-file").unwrap();
        let (long, other, short, longer) = (
            dir.join("long.m2v"),
            dir.join("other.m2v"),
            dir.join("short.m2v"),
            dir.join("longer.m2v"),
        );
        crate::evening_tests::video(&long, 4);
        crate::evening_tests::video(&other, 2);
        crate::evening_tests::video(&short, 1);
        crate::evening_tests::video(&longer, 6);
        let mut window = Window::new();
        window.app.language = crate::i18n::Language::En;
        let asset = window.run("asset.import", json!({ "path": long }))["asset"]
            .as_u64()
            .unwrap();
        let two = window.run("asset.import", json!({ "path": other }))["asset"]
            .as_u64()
            .unwrap();
        let made = window.run("timeline.create", json!({ "asset": asset, "name": "Film" }));
        let timeline = made["timeline"].as_u64().unwrap();
        let _ = window.run(
            "timeline.appendVideo",
            json!({ "timeline": timeline, "asset": two }),
        );
        // A chapter at 2 s, on the part of the first clip that the shorter file leaves out.
        let rate = window.app.session.project.settings.frame_rate();
        let at = json!({ "timeline": timeline, "time": rate.tick_of(60).0 });
        let _ = window.run("timeline.addChapter", at);
        let _ = window.settle();
        let id = disccraft_project::AssetId(asset);
        window.app.relink_asset_to(id, &short);
        let _ = window.settle();
        let told = window.app.shorter_file.clone().unwrap();
        assert_eq!(told.timelines, [("Film".to_owned(), 1, 0)]);
        for words in [
            "The new file is shorter than the one it replaces. Its clips stay where they were, and black and silence play where the file ends.",
            "Chapters now on the black in “Film”: 1",
            "Move those chapters if they are to start on a picture.",
        ] {
            assert!(window.shows(words), "{words}");
        }
        // The second clip is where it was.
        let clips = window.run("timeline.clips", json!({ "timeline": timeline }));
        let starts: Vec<i64> = clips["clips"]
            .as_array()
            .unwrap()
            .iter()
            .map(|clip| rate.frame_at(disccraft_project::Tick(clip["start"].as_i64().unwrap())))
            .collect();
        assert_eq!(starts, [0, 120]);
        let _ = window.click("OK");
        assert_eq!(window.app.shorter_file, None);

        window.run("edit.undo", json!({}));
        window.app.relink_asset_to(id, &longer);
        let _ = window.settle();
        assert_eq!(window.app.shorter_file, None);
        assert_eq!(
            window.app.status,
            "The new file is longer than the one it replaces: its clips keep their length, and the rest of it is not used."
        );
    }
}
