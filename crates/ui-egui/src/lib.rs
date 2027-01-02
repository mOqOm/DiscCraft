#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable,
    clippy::indexing_slicing
)]

//! egui desktop UI for DiscCraft.

mod about;
mod accessible;
mod actions;
mod app;
mod audio_out;
mod background;
mod bluray_import;
mod build_done;
mod build_failure;
mod build_panel;
mod build_progress;
mod build_source;
mod build_view;
mod button_edit;
mod chapter_playlist_view;
mod check_window;
mod clip_sheets;
mod clip_thumbs;
mod color_set_dialog;
mod combined;
mod confirm;
mod context_menus;
mod control;
mod craft_timeline;
mod crash_log;
mod disc_check;
mod disc_label;
mod disc_writer;
mod doc_capture;
mod dock;
mod document_reads;
mod effects_dialog;
mod extra_panels;
mod failures;
mod file_dialogs;
mod file_drop;
mod file_watch;
mod filmcraft;
mod flowchart;
mod fonts;
pub mod framework;
pub mod graphics;
mod gui_params;
mod guides;
mod help;
mod hidden_window;
mod hot_text;
mod i18n;
mod icons;
mod image_script;
#[cfg(not(target_arch = "wasm32"))]
pub mod instance;
mod interpret_footage;
mod json_file;
mod layer_break_view;
mod layers_panel;
mod library_files;
mod library_icons;
mod library_panel;
mod link_dialog;
mod list_keys;
mod many_buttons;
mod menu_choice;
mod menu_commands;
mod menu_editor;
mod menu_graphic;
mod menu_model;
mod menu_text;
mod menu_tools;
mod menubar;
mod metadata_panel;
mod monitor;
mod monitor_controls;
mod monitor_show;
mod new_project;
mod orient;
mod panel_keys;
mod panels;
mod photocraft;
mod pickwhip;
mod picture_subtitles;
mod playback;
mod popup_prepare;
mod prefs;
mod preview_playback;
mod project_panel;
mod project_preview;
mod properties;
mod psd_layer_tool;
mod put_off;
mod put_off_numbers;
mod recovery;
mod refresh;
mod render_lines;
mod reset_question;
mod room_check;
mod route_drag;
mod sandbox;
mod saved_outside;
mod scroll_bars;
mod select;
mod shadow_dialog;
mod shorter_file;
mod slideshow_view;
#[cfg(test)]
mod small_window_tests;
mod still_duration;
mod styles_panel;
mod subtitle_clips;
mod subtitle_edit;
mod subtitles;
mod theme;
mod theme_choice;
mod timeline_picks;
mod timeline_view;
mod title_formats;
mod tool_icons;
mod track_dialog;
mod transcode_settings;
mod transition_options;
mod undecoded;
mod updates;
mod user_library;
mod user_ops;
mod video_out;
mod view_memory;
mod waveforms;
mod welcome;
mod widgets;
mod workspace;
mod xor_line;

pub use app::DiscCraftApp;
pub use control::{Control, TOKEN_VAR as CONTROL_TOKEN_VAR};
pub use crash_log::{install_crash_log, log_the_end};
pub use fonts::install_fonts;
pub use help::enable_media_cache;
pub use reset_question::ResetQuestion;
pub use theme::apply_theme;
pub use updates::UPDATE_APP;
pub use xor_line::XorLines;

#[cfg(test)]
mod ac3_read_tests;
#[cfg(test)]
mod big_project_tests;
#[cfg(test)]
mod built_status_tests;
#[cfg(test)]
mod context_menu_tests;
#[cfg(test)]
mod cover_tests;
#[cfg(test)]
mod disc_writer_tests;
#[cfg(test)]
mod earlier_cache_tests;
#[cfg(test)]
mod evening_tests;
#[cfg(test)]
mod flac_read_tests;
#[cfg(test)]
mod keyboard_walk_tests;
#[cfg(test)]
mod last_frame_tests;
#[cfg(test)]
mod menu_bar_tests;
#[cfg(test)]
mod popup_frame_tests;
#[cfg(test)]
mod replace_reads_tests;
#[cfg(test)]
mod settle_tests;
#[cfg(test)]
mod sweep_tests;
#[cfg(test)]
mod ui_test;
#[cfg(test)]
mod undo_steps_tests;
#[cfg(test)]
mod window_reads_tests;

#[cfg(test)]
mod tests {
    use super::app::{hex_to_rgb, rgb_to_hex};
    use super::build_panel::{BuildJob, BuildState};
    use super::menu_editor::link_targets;
    use disccraft_build::{BuildOptions, BuildReport, OutputKind};
    use disccraft_project::{Link, Project};
    use std::path::PathBuf;

    #[test]
    fn link_targets_include_base_and_menu() -> Result<(), String> {
        let mut project = Project::default();
        let menu_id = project
            .add_menu(Some("メイン".to_string()))
            .map_err(|error| error.to_string())?;

        let targets = link_targets(&project, true);

        assert_eq!(targets.len(), 4);
        assert!(targets.iter().any(|(_, link)| *link == Link::NotSet));
        assert!(targets.iter().any(|(_, link)| *link == Link::Stop));
        assert!(targets.iter().any(|(_, link)| *link == Link::LastMenu));
        assert!(targets.iter().any(|(_, link)| matches!(
            link,
            Link::Menu { id, button: None } if *id == menu_id
        )));

        Ok(())
    }

    /// M6.885: a project whose files are gone says so when it opens, and showing it one of them brings back the
    /// others that moved with it.
    #[test]
    fn one_file_found_again_brings_the_others() -> Result<(), String> {
        use crate::i18n::tlf;
        let dir = disccraft_test_support::TempDir::new("ui-relink").map_err(|e| e.to_string())?;
        let old = dir.join("media");
        std::fs::create_dir_all(&old).map_err(|e| e.to_string())?;
        let mut window = crate::ui_test::Window::new();
        for file in ["a.png", "b.png", "c.png"] {
            std::fs::write(old.join(file), b"\x89PNG\r\n\x1a\n").map_err(|e| e.to_string())?;
            window.run(
                "asset.import",
                serde_json::json!({ "path": old.join(file) }),
            );
        }
        let project = dir.join("p").join("disc.dcproj");
        std::fs::create_dir_all(dir.join("p")).map_err(|e| e.to_string())?;
        window.run("file.saveAs", serde_json::json!({ "path": project }));
        let new = dir.join("clips");
        std::fs::rename(&old, &new).map_err(|e| e.to_string())?;

        window.app.open_path(&project)?;
        let shown = project.display();
        assert_eq!(
            window.app.status,
            tlf!(
                "Opened: {path}. Files not found: {count} ({name} first). Choose Replace Asset… for one, and the others that moved with it are found too.",
                path = shown,
                count = 3,
                name = "a"
            )
        );
        let first = *window
            .app
            .session
            .project
            .assets
            .keys()
            .next()
            .ok_or("no asset")?;
        window.app.relink_asset_to(first, &new.join("a.png"));
        assert_eq!(
            window.app.status,
            tlf!(
                "Other files found that had moved with it: {count}",
                count = 2
            )
        );
        for asset in window.app.session.project.assets.values() {
            assert!(
                !asset.offline && asset.path.contains("clips"),
                "{}",
                asset.path
            );
        }
        window.run("file.save", serde_json::json!({}));
        window.app.open_path(&project)?;
        assert_eq!(window.app.status, tlf!("Opened: {path}", path = shown));
        Ok(())
    }

    #[test]
    fn hex_colors_round_trip() {
        assert_eq!(rgb_to_hex([255, 0, 128]), "#ff0080");
        assert_eq!(hex_to_rgb("#FF0080"), Some([255, 0, 128]));
        assert_eq!(hex_to_rgb("ff0080"), Some([255, 0, 128]));
        assert_eq!(hex_to_rgb("bad"), None);
    }

    #[test]
    fn build_job_state_machine() -> Result<(), String> {
        let report = BuildReport {
            output: PathBuf::from("out"),
            titles: 1,
            chapters: 2,
            total_bytes: 3,
            seconds: 4.0,
            layer_break: None,
            left_off: Vec::new(),
            warnings: Vec::new(),
            other_discs: Vec::new(),
            over_bytes: 0,
            fit: None,
            fitted_bytes: 0,
        };

        let mut job = BuildJob::default();
        assert_eq!(job.state, BuildState::Idle);

        job.begin();
        assert_eq!(job.state, BuildState::Running);

        job.finish(Ok(report.clone()));
        assert_eq!(job.state, BuildState::Finished);
        assert!(job.result.as_ref().is_some_and(|result| result.is_ok()));

        let options = BuildOptions {
            output: OutputKind::Folder,
            path: PathBuf::from("out"),
            cache: None,
            audio_language: None,
            project_cache: None,
        };

        let mut job2 = BuildJob::default();
        job2.start(
            Project::default(),
            options,
            move |_, _, progress| {
                progress("movie", 0.5);
                Ok(report)
            },
            false,
        );
        assert_eq!(job2.current_progress(), Some(("movie".to_owned(), 0.5)));
        assert_eq!(job2.state, BuildState::Finished);

        Ok(())
    }
}
