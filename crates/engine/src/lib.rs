//! DiscCraft エンジン（L4）。
//!
//! This crate owns the interactive editing session, the command registry, and
//! undo/redo state. It operates on the serializable document model from
//! `disccraft-project` and exposes commands in the same shape as FilmCraft's
//! `CommandSpec`.

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

use serde_json::Value;

mod commands;
pub mod files;
mod gop;
mod kept_pictures;
pub mod metadata;
pub mod metadata_edit;
mod old_lengths;
mod own_files;
pub mod own_folders;
mod params;
mod player;
mod session;
mod small_pictures;
mod time_stretch;
mod undecoded;
pub mod waveform;
pub mod xmp_schemas;

/// Keeps what media files were found to be (length, picture size, thumbnails) in `dir` between runs, so a long
/// video is not read again each time (`disccraft_transcode::enable_probe_cache`). Called by an application once
/// at start.
pub fn enable_media_cache(dir: &std::path::Path) {
    disccraft_transcode::enable_probe_cache(dir);
}

/// The folder of the media cache ([`enable_media_cache`]), when one is kept.
#[must_use]
pub fn media_cache_dir() -> Option<std::path::PathBuf> {
    disccraft_transcode::probe_cache_dir()
}

/// M6.1457: while one is held, nothing is written to the media cache's folder (what is learnt is known until the program
/// ends): a tool that says it changes nothing holds one (`disccraft_transcode::NoCacheWrites`).
pub use disccraft_transcode::NoCacheWrites;

/// Empties the media cache (Encore's Preferences ▸ Media ▸ Media Cache Database ▸ Clean): what was remembered of
/// media files is forgotten and read again when next needed. Says how many files went, and (M6.1502) how many could not be
/// removed and why.
pub fn clear_media_cache() -> MediaCacheCleaned {
    disccraft_transcode::clear_probe_cache()
}

/// What [`clear_media_cache`] did (M6.1502).
pub use disccraft_transcode::Cleaned as MediaCacheCleaned;

/// M6.1393: how long a video whose last picture is held after its pictures is shown (a QuickTime movie whose sound plays
/// on after them).
pub use disccraft_dvd::held_seconds;
/// M6.1424: a slideshow as the Monitor plays it, and where its slides are.
pub use disccraft_dvd::{show_black, shown_black, viewed_slideshow};
/// M6.1431: one look at the media files for several questions about a project (each file is looked at once), as the
/// window's check and estimate made together.
pub use disccraft_transcode::OneLook;
/// M6.1519: the look this thread holds sees many files a few at a time.
pub use disccraft_transcode::look_at_files;
/// Reads a media file again that could not be opened while another program held it (M6.1062).
pub use disccraft_transcode::open_again as open_media_again;
pub use disccraft_transcode::slideshow::{SlidePlace, ViewedShow};
/// M6.1660: opens again, each on a thread of its own, the media files that could not be opened because they could not be
/// read then, once their time is up (M6.1666: those the caller wants, the window's project's); and those that opened since it
/// was last asked (the window finds their pictures anew). M6.1667: since the window that asks was last told (each its own).
pub use disccraft_transcode::{
    OpenedAgainTold as MediaOpenedAgainTold, open_again_when_due as open_media_again_when_due,
    opened_again as media_opened_again,
};
pub use player::{
    AudioFeed, AudioOutlet, FrameLoader, FrameOf, FrameRequest, FrameSource, MAX_HEARD_SPEED,
    OutputTime, Player, PlayerAudio, PlayerAudioPart, PlayerFrame, PlayerStatus, StillClip,
    audio_stream_count, audio_track_parts, audio_track_until, held_player_opens_for_tests,
    hold_player_opens_for_tests, kept_fields, player_workers_for_tests, remember_timeline_picture,
    remembered_timeline_picture, show_sound_parts, still_clip, still_clip_frame,
    unmade_pictures_for_tests,
};
pub use session::{OutsideChange, SAVED_OUTSIDE, Session, UNDO_LIMIT};
pub use undecoded::{UndecodedMessage, is_dts_track, undecoded_file_message, undecoded_message};

/// Result type returned by engine commands.
pub type CommandResult = Result<Value, String>;

/// A declarative engine command.
#[derive(Clone, Copy)]
pub struct CommandSpec {
    /// Stable command id, for example `timeline.addChapter`.
    pub id: &'static str,
    /// Human-readable label.
    pub label: &'static str,
    /// Menu paths. An empty slice means the command is hidden from menus.
    pub menu: &'static [&'static str],
    /// Optional keyboard shortcut.
    pub shortcut: Option<&'static str>,
    /// Short parameter description intended for agents.
    pub params: &'static str,
    /// Returns `Err(reason)` when the command cannot currently run.
    pub enabled: fn(&Session) -> Result<(), String>,
    /// Executes the command.
    pub run: fn(&mut Session, &Value) -> CommandResult,
    /// Whether the command is an undoable project edit.
    pub journal: bool,
}

/// M6.1399: the error of a command run while its edits are put off (`disccraft_build::PutOff`, the window's) that needed an
/// MPEG-2 video's GOPs still being read on a thread of their own (`disccraft_build::unread` names the files): nothing was
/// changed, and the command is to be run again once they are read.
pub const STILL_READING: &str = "still reading what the edit needs of a video";

pub use commands::{
    CHAPTER_GOP_TAKEN, CHAPTER_TOO_NEAR, FrameAnswer, FrameAsked, FrameMaking, FramePicture,
    NO_DOLBY_DIGITAL, NOT_IN_CLIP, NOT_MENU_SOUND, POPUP_NOT_MADE, commands, find_command,
    frames_in_json, frames_made_here, subtitle_language_from_name, subtitles_in_file,
    take_bluray_subtitle,
};
/// M6.1678: the program's caches in the temporary folder, tidied at a start.
pub use disccraft_transcode::temp_cache::tidy_temporary_caches;
pub use own_files::{clean_up as clean_up_left_files, subtitle_folder_of};
