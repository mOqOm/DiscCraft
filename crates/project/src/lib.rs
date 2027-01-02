//! DiscCraft プロジェクト文書モデル（L1）。
//!
//! This crate owns the serializable document model for a DVD / Blu-ray authoring
//! project. It intentionally contains no engine, UI, or filesystem side effects
//! except for the explicit save/load helpers in [`io`] and the putting of a finished
//! file in its place that every crate above shares ([`finish_file`], M6.1183).

#![deny(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::unimplemented,
    clippy::todo,
    clippy::unreachable
)]

mod arrange;
mod ass_place;
pub use ass_place::AssPlaces;
mod built_layer_break;
pub use built_layer_break::{ImageLayerBreak, LayerBreak, LayerBreakPlace};
mod chapter_index;
mod chapter_parts;
mod chapter_playlist;
mod chapter_refs;
mod check;
mod check_lists;
mod check_menu;
mod color_set_file;
pub use check_menu::{has_overlapping_buttons, overlapping_buttons};
mod document_fit;
mod faults;
mod file_names;
pub use document_fit::{
    CanvasPlace, PsdFit, bottom_picture_place, document_menu_wide, document_rect,
    encore_frame_pixel, fit_document, frame_pixel, refit_for_aspect,
};
pub use file_names::{
    MOST_STEM_UNITS, clear_of_devices, file_characters, file_stem_for, fit_file_stem,
    is_device_name,
};
mod duplicate;
mod effects;
pub use duplicate::Duplicate;
mod folder;
mod graphic;
mod hd_frame;
mod ids;
mod in_place;
pub use in_place::{
    finish_cached, finish_file, left_by_its_writer, part_of, part_tag, removable, rename, retried,
};
mod io;
mod kept_picture;
pub use kept_picture::{KeptPicture, MAX_KEPT_HEIGHT, MAX_KEPT_WIDTH};
mod library;
mod library_layers;
mod link;
mod lists;
mod located;
mod main_title;
mod menu;
mod menu_default;
mod menu_named_sets;
mod subtitle_named_sets;
pub use subtitle_named_sets::SubtitleSetHolder;
mod model;
mod name_order;
pub use name_order::name_order;
mod names;
pub use names::free_name;
mod pages;
pub use pages::{MAX_COMPOSED_BUTTONS, MAX_COMPOSED_PAGES};
mod parental_bd;
mod programs;
pub use programs::program_on_path;
mod quantize;
mod reach;
mod references;
mod relink;
mod remove;
mod replace;
mod rom;
mod stamp;
pub use stamp::{ProjectStamp, SinceStamp};
mod standard;
mod subpicture;
mod subtitle_span;
mod temporary;
mod text_span;
mod thumbnail;
mod timecode;
mod transition;
pub use parental_bd::ParentalClip;

mod schema;
mod user_ops;
pub mod version;
mod words;
pub use arrange::{
    Align, Arrange, Axis, align_rects, arranged_order, bounds, distribute_rects, free_offset,
    moved_order, safe_area,
};
pub use chapter_index::FillChapterIndexError;
pub use chapter_index::{CHAPTERS_PER_PAGE, ChapterIndexLabels, MAX_SINGLE_PAGE, chapter_grid};
pub use chapter_playlist::{ChapterPlaylist, MAX_CHAPTER_PLAYLIST_ENTRIES, PlaybackOrder};
pub use check::{Problem, Severity, has_errors};
pub use color_set_file::{
    ColorSetFileError, ENCORE_COLOR_SET_ID, encore_color_set_file, encore_subtitle_color_set_file,
    is_xml_color_set, read_encore_color_set, read_encore_subtitle_color_set,
};
pub use effects::{
    BevelEffect, GlowEffect, LayerEffects, MAX_EFFECT_SIZE, OverlayEffect, StrokeEffect,
};
pub use filmcraft_time::{FrameRate, Tick};
pub use folder::{Folder, MAX_FOLDERS};
pub use graphic::{
    FULL_OPACITY, GraphicKind, MAX_MENU_GRAPHICS, MenuGraphic, ShapeKind, checked_graphic_rect,
};
pub use hd_frame::{design_rect, hd_frame};
pub use ids::{AssetId, MenuId, TimelineId};
pub use io::{
    FORMAT, MAX_FILE_BYTES, MOST_NAME_UNITS, ProjectError, SCHEMA_VERSION, fitted_name, from_json,
    from_recovery_json, load, load_stamped, name_units, save, save_stamped, to_json,
    to_recovery_json,
};
pub use library::{
    ButtonSpec, LIBRARY, LibraryItem, LibraryKind, MenuSpec, PresetButton, library_item,
    preset_rect,
};
pub use library_layers::{LAYER_PRESETS, LayerPreset, PresetLayer, layer_preset};
pub use link::{Link, LinkStreams};
pub use lists::{
    DEFAULT_SLIDE_DURATION, DEFAULT_SLIDE_SECONDS, DEFAULT_TRANSITION_DURATION, MAX_SLIDE_DURATION,
    MAX_SLIDES, MAX_SOUNDS, MAX_TRANSITION_DURATION, MIN_SLIDE_DURATION, MIN_TRANSITION_DURATION,
    Playlist, PlaylistItem, SHORTEST_FITTED, Slide, SlideAttributes, SlideEffect, SlidePan,
    SlideScale, SlideStroke, SlideTransition, SlideZoom, Slideshow, TransitionAntiAliasing,
    TransitionDirection, TransitionKind, TransitionOptions,
};
pub use menu::{ACTIVE_WIDTH, PAL_ACTIVE_WIDTH, active_width};
pub use menu::{AUTO_LEADING, LINE_PITCHES, MAX_LINE_PITCH, MIN_LINE_PITCH};
pub use menu::{
    Button, DEFAULT_TEXT_SIZE, LETTERBOX_MOST_BUTTONS, MAX_BUTTONS, MAX_FONT_NAME_CHARS,
    MAX_LEADING, MAX_MENU_SECONDS, MAX_MENU_TEXTS, MAX_MOVING_MENU_SECONDS, MAX_TEXT_CHARS,
    MAX_TEXT_SIZE, MAX_TRACKING, MIN_LEADING, MIN_TEXT_SIZE, MIN_TRACKING, MOST_MENU_BUTTONS,
    MenuBackground, MenuText, OLD_MAX_LOOP_SECONDS, Rect, TextAlign, TextCaps, TextFormat,
    TextThread, auto_button_rect, frame_size, safe_area_guides,
};
pub use menu::{
    ButtonDefaults, ButtonKind, ConvertedPsdSet, ConvertedThumbnail, DeletedPsdSet,
    MAX_LAYER_PLACE_OFF, MAX_LAYER_PLACE_SIDE, MAX_PSD_LAYER_LOCKS, MAX_PSD_LAYER_SETS,
    MAX_PSD_REPLACEMENT_LAYERS, NO_PSD_PAGE, PopupBackground, PsdLayerEye, PsdLayerLock,
    PsdLayerPlace, PsdLayerSet, RouteOptions, WrapMode,
};
pub use menu::{
    ColorSet, DEFAULT_ACTIVATED_COLOR, Guide, GuideOrientation, HighlightGroup, MAX_BUTTON_OFFSET,
    MAX_GUIDE_PLACE, MAX_MENU_GUIDES, MenuColorSetKind,
};
pub use menu::{ContentBox, normalized_angle, rotated_bounds, rotated_bounds_about};
pub use menu::{
    DEFAULT_NORMAL_MORE, GroupColor, HIGHLIGHT_GROUPS, NormalColor, layer_contrast,
    opacity_to_alpha, opacity_to_contrast, tint,
};
pub use menu::{
    DropShadow, MAX_BASELINE, MAX_SHADOW_DISTANCE, MAX_SHADOW_SIZE, MIN_BASELINE, Orientation,
};
pub use menu::{
    FRAME_SCALE_UNIT, MAX_FRAME_SCALE, MIN_FRAME_SCALE, drawn_frame_scale, new_frame_scale,
    pasted_width_scale, widened_frame_scale, widened_side, widened_x,
};
pub use menu::{MAX_MENU_LOOPS, MOTION_BUTTONS_SECONDS, MenuLoops};
pub use menu::{
    MAX_RECT_SIDE, MAX_TEXT_BOX, MAX_TSUME, MIN_TEXT_BOX, TextKinsoku, TextKinsokuMethod,
    TextMojikumi,
};
pub use menu::{MAX_TEXT_SCALE, MIN_TEXT_SCALE, TextAntialias, TextScript};
pub use model::BdVideo;
pub use model::{
    Asset, AssetKind, AudioClip, AudioTrack, Capacity, Chapter, DiscKind, DiscSettings,
    IMAGE_EXTENSIONS, MAX_AUDIO_CLIPS, MAX_AUDIO_TRACKS, Menu, Project, SubtitleColor,
    SubtitleColorSet, SubtitleDefault, SubtitleGroup, SubtitleTrack, Timeline, VideoStandard,
};
pub use model::{
    BD_AC3_KBPS, BD_GOP_M_FRAMES, BEST_QUALITY, BdCodec, BlurayTranscode, DVD_AC3_KBPS, FieldOrder,
    GOP_M_FRAMES, MAX_BD_GOP_N_FRAMES, MAX_GOP_N_FRAMES, MAX_TRANSCODE_KBPS, MIN_QUALITY,
    MIN_TRANSCODE_KBPS, TranscodeAudio, TranscodeMode, bd_gop_most, dvd_gop_most,
};
pub use model::{
    ClipTrim, CueImage, CueLook, ImageCueColors, LocatedTranscode, MAX_COLOR_SET_NAME,
    MAX_COLOR_SETS, MAX_SUBTITLE_CUES, MAX_SUBTITLE_TRACKS, MAX_TIMELINE_CLIPS, SubtitleCue,
    SubtitleJustify,
};
pub use model::{FLOWCHART_DISC, FLOWCHART_LIMIT, FlowPoint, LayerBreakPoint};
pub use model::{MAX_PARENTAL_CHAPTERS, ParentalChapter, ParentalVariant, bd_parental_age};
pub use model::{NO_SOUND, NO_VIDEO};
pub use quantize::{diffuse_colors, reduce_colors};
pub use reach::Reached;
pub use replace::{DesignButton, MenuDesign};
pub use rom::{
    BD_ROOT_NAMES, MAX_ROM_DEPTH, MAX_ROM_ENTRIES, RomContent, RomFile, rom_content, rom_disc_bytes,
};
pub use subpicture::{ColorLayer, MAX_LAYER_COLORS, MAX_SUBPICTURE_SIDE, Subpicture};
pub use subtitle_span::{MAX_SUBTITLE_SPANS, SubtitleSpan};
pub use temporary::{
    create_private_dir, is_own_folder, is_private_folder, open_own_file, private_folder,
    temporary_folder,
};
pub use text_span::{MAX_TEXT_SPANS, SpanStyle, TextSpan};
pub use thumbnail::{ClipFrames, MenuThumbnail, THUMBNAIL_PARTS, ThumbnailArea, ThumbnailSource};
pub use timecode::{
    counts_drop_frame, format_frames, format_time, format_time_at, parse_time, parse_time_at,
};
pub use user_ops::{UserOp, dvd_uop_mask, normalized_ops};
pub use words::{Words, default_chapter_number};
