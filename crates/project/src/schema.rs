//! Which DiscCraft can open a project file (M6.1212).
//!
//! The file's `version` is the oldest schema a reader must know to keep everything in it. 1 is what 0.1.0-alpha.29
//! and the versions before it read. A project is written as version 1 unless it holds something alpha.29 would drop
//! without a word, or read otherwise ([`NEWER`]): then it gets the version that keeps it, which alpha.29 refuses
//! instead, as an older Encore refuses a newer one's project. (0.1.0-alpha.28 reads version 1 too, but knows less: it
//! drops what alpha.29 added, docs/manual 2.3. Only the releases from alpha.29 on are kept whole.)
//!
//! The guard (this module's tests) reads the source of the types the file is made of: each field and each variant
//! the newest listed release does not know (`schema/3.txt`, alpha.31's; `schema/2.txt` is alpha.30's and
//! `schema/1.txt` alpha.29's) has to be in [`NEWER`] with a version past that release's, or among those it drops
//! without losing anything. Schema 3 went out with 0.1.0-alpha.31 (2026-12-28), so what is new from now on needs
//! version 4. When a release goes out that reads a newer schema, its own list goes beside it
//! (`schema/<version>.txt`, docs/backlog.md "リリースのとき").

use crate::link::LinkStreams;
use crate::model::Project;
use crate::{TransitionAntiAliasing, TransitionDirection, TransitionKind, TransitionOptions};

/// Something a project can hold that a reader of an older schema drops or reads otherwise.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "M6.1212: only the guard reads the names")
)]
pub(crate) struct Newer {
    /// What it is in the guard's lists: `Type.field: type`, `Type::variant`, or a key of the file's envelope.
    pub(crate) name: &'static str,
    /// The oldest schema version that keeps it.
    pub(crate) version: u32,
    /// Whether the project holds it.
    pub(crate) used: fn(&Project) -> bool,
}

/// What 0.1.0-alpha.29 (schema 1) would drop without a word, or read otherwise, with the version that keeps it, and
/// beside each what alpha.29 would do with it. A thing that needs a newer schema than [`crate::io::SCHEMA_VERSION`]
/// raises it (`migrate` too).
///
/// Version 2: a PSD menu's deleted button sets (M6.1254) and those converted to objects (M6.1259, with where their
/// buttons had them: M6.1263), the audio and subtitle of end actions and overrides ([`LinkStreams`], M6.1256) and of
/// the other links that select them (M6.1262: a button's override, the disc's override, the Title button, a Menu
/// Remote, a playlist's items), the eyes set on a PSD menu's layers ([`PsdLayerEye`](crate::PsdLayerEye), M6.1261),
/// a link to an entry of a chapter playlist (M6.1266), a playlist's item that plays from a chapter or an entry
/// (M6.1274), Encore's other twelve pans of a slide (M6.1273), a menu's colour set of its own with the project's
/// Menu Default when no menu is on it (M6.1275), Random Pan & Zoom beside a slide whose pan and zoom is off
/// (M6.1276), a PSD menu drawn without its bottom layer over black once its video was taken away (M6.1278), the
/// pan and zoom a slide keeps while it is off (M6.1280), a slide's own transition out of it with Encore's other
/// fourteen transitions (M6.1283), where a PSD lies in its menu's frame when it does not fill it (M6.1285), and the
/// options of a slide's or a show's transition (M6.1286). alpha.29 knows none of these fields and would drop them, or
/// (a link's entry, a pan, a transition) refuse the file, or (the slide) give it a random pan and zoom.
///
/// Version 3 (past 0.1.0-alpha.30, which reads version 2): a subtitle's own text frame (M6.1306), a chapter's end
/// action and override and the disc's main timeline (M6.1310), an asset's own GOP and Dolby Digital rate for a DVD
/// (M6.1322), and for a Blu-ray, and its least bit rate for either (M6.1328), the order of its fields for either
/// (M6.1332), the project's Timeline Default colour set (M6.1320), a converted button's video frame and the picture
/// under a PSD menu's layers (M6.1324), where a PSD menu's layers moved or scaled draw (M6.1331), a timeline's
/// still clips (M6.1336), how much wider than tall a menu's text is drawn (M6.1345), and how a PSD fitted since
/// M6.1366 puts its places in the frame (to the nearest pixel, its buttons by its exact width, or since M6.1479 by the
/// exact place Encore fits it at). alpha.30 would drop them:
/// set the subtitle in its old subtitle area, play the chapter on, number a DVD's titles as before, transcode with
/// DiscCraft's GOP and the rate of the sound's channels, without a floor, in the source's field order, show
/// DiscCraft's subtitle colours, put the frame back, show black through the PSD's clear parts, put the layers back,
/// stop at the still clip's picture as a video it cannot read, draw the text as narrow as before and take the PSD's
/// buttons for moved a pixel (drawing their pictures there) and its pictures a pixel off. And it would take
/// an audio track left empty (M6.1357) for one of a missing sound file, and a menu on a named colour set (M6.1377),
/// or a timeline or a slideshow on a named subtitle colour set (M6.1382), for one with colours of its own, which the
/// set no longer changes. It would end a video's sound with its pictures (M6.1380), and hear a recording's sound that
/// moved to another PID on the way apart again, its one track silent after the move (M6.1456). It would draw the
/// highlights of a PSD menu's faint `(=n)` layers opaque (M6.1464), put a guide that lies above or left of a
/// menu's picture on its edge (M6.1469), and draw the layers deleted from a PSD menu again (M6.1505). It would end a
/// timeline with the file of its last clip, which a shorter one replaced, where the title kept the black (M6.1605).
///
/// Version 4 (past 0.1.0-alpha.31, which reads version 3): the locks set on a PSD menu's layers in the Layers panel
/// (M6.1702). alpha.31 would drop them: saved there and opened again in a later version, the layers would be locked as
/// the PSD locks them.
pub(crate) const NEWER: [Newer; 173] = [
    // M6.1254: alpha.29 drops the list of a PSD menu's button sets that went with their deleted buttons: their
    // pictures are on the menu again.
    Newer {
        name: "Menu.deletedPsdSets: Vec<DeletedPsdSet>",
        version: 2,
        used: deleted_psd_sets,
    },
    Newer {
        name: "DeletedPsdSet",
        version: 2,
        used: listed_psd_sets,
    },
    Newer {
        name: "DeletedPsdSet.layer: Option<u32>",
        version: 2,
        used: listed_psd_sets,
    },
    Newer {
        name: "DeletedPsdSet.name: String",
        version: 2,
        used: listed_psd_sets,
    },
    // M6.1259: alpha.29 drops the list of a PSD menu's button sets whose buttons were converted to objects: their
    // `(=n)` layers no longer show, and the PSD written for the menu has them as button sets again.
    Newer {
        name: "Menu.convertedPsdSets: Vec<ConvertedPsdSet>",
        version: 2,
        used: converted_psd_sets,
    },
    Newer {
        name: "ConvertedPsdSet",
        version: 2,
        used: converted_psd_sets,
    },
    Newer {
        name: "ConvertedPsdSet.set: DeletedPsdSet",
        version: 2,
        used: converted_psd_sets,
    },
    // M6.1263: where the converted button had its set (moved, resized, mirrored or turned), as Encore's object stays.
    Newer {
        name: "ConvertedPsdSet.rect: Option<Rect>",
        version: 2,
        used: converted_psd_sets,
    },
    Newer {
        name: "ConvertedPsdSet.orientation: Orientation",
        version: 2,
        used: converted_psd_sets,
    },
    // M6.1256: alpha.29 drops the audio and subtitle an end action or an override selects: the disc would no longer
    // select the tracks.
    Newer {
        name: "LinkStreams",
        version: 2,
        used: any_link_streams,
    },
    Newer {
        name: "LinkStreams.audio: Option<u8>",
        version: 2,
        used: any_link_streams,
    },
    Newer {
        name: "LinkStreams.subtitle: SubtitleDefault",
        version: 2,
        used: any_link_streams,
    },
    Newer {
        name: "Timeline.endActionStreams: LinkStreams",
        version: 2,
        used: |project| {
            project
                .timelines
                .values()
                .any(|timeline| !timeline.end_action_streams.is_no_change())
        },
    },
    Newer {
        name: "Timeline.overrideStreams: LinkStreams",
        version: 2,
        used: |project| {
            project
                .timelines
                .values()
                .any(|timeline| !timeline.override_streams.is_no_change())
        },
    },
    Newer {
        name: "Slideshow.endActionStreams: LinkStreams",
        version: 2,
        used: |project| {
            project
                .slideshows
                .values()
                .any(|show| !show.end_action_streams.is_no_change())
        },
    },
    Newer {
        name: "Slideshow.overrideStreams: LinkStreams",
        version: 2,
        used: |project| {
            project
                .slideshows
                .values()
                .any(|show| !show.override_streams.is_no_change())
        },
    },
    Newer {
        name: "Playlist.endActionStreams: LinkStreams",
        version: 2,
        used: |project| {
            project
                .playlists
                .values()
                .any(|list| !list.end_action_streams.is_no_change())
        },
    },
    Newer {
        name: "ChapterPlaylist.endActionStreams: LinkStreams",
        version: 2,
        used: |project| {
            project
                .chapter_playlists
                .values()
                .any(|list| !list.end_action_streams.is_no_change())
        },
    },
    Newer {
        name: "ChapterPlaylist.overrideStreams: LinkStreams",
        version: 2,
        used: |project| {
            project
                .chapter_playlists
                .values()
                .any(|list| !list.override_streams.is_no_change())
        },
    },
    Newer {
        name: "Menu.endActionStreams: LinkStreams",
        version: 2,
        used: |project| {
            project
                .menus
                .values()
                .any(|menu| !menu.end_action_streams.is_no_change())
        },
    },
    Newer {
        name: "Menu.overrideStreams: LinkStreams",
        version: 2,
        used: |project| {
            project
                .menus
                .values()
                .any(|menu| !menu.override_streams.is_no_change())
        },
    },
    // M6.1262: the same for a button's override, the disc's override, the Title button, a Menu Remote and each item of
    // a playlist.
    Newer {
        name: "Button.overrideStreams: LinkStreams",
        version: 2,
        used: |project| {
            project.menus.values().any(|menu| {
                menu.buttons
                    .iter()
                    .any(|button| !button.override_streams.is_no_change())
            })
        },
    },
    Newer {
        name: "DiscSettings.firstPlayOverrideStreams: LinkStreams",
        version: 2,
        used: |project| !project.settings.first_play_override_streams.is_no_change(),
    },
    Newer {
        name: "DiscSettings.titleRemoteStreams: LinkStreams",
        version: 2,
        used: |project| !project.settings.title_remote_streams.is_no_change(),
    },
    Newer {
        name: "Timeline.menuRemoteStreams: LinkStreams",
        version: 2,
        used: |project| {
            project
                .timelines
                .values()
                .any(|timeline| !timeline.menu_remote_streams.is_no_change())
        },
    },
    Newer {
        name: "Slideshow.menuRemoteStreams: LinkStreams",
        version: 2,
        used: |project| {
            project
                .slideshows
                .values()
                .any(|show| !show.menu_remote_streams.is_no_change())
        },
    },
    Newer {
        name: "Playlist.itemStreams: Vec<LinkStreams>",
        version: 2,
        used: |project| {
            project.playlists.values().any(|list| {
                list.item_streams
                    .iter()
                    .any(|streams| !streams.is_no_change())
            })
        },
    },
    // M6.1261: alpha.29 drops the eyes set on the layers of a PSD menu in the Layers panel: the layers are shown or
    // hidden as the PSD has them again.
    Newer {
        name: "Menu.psdLayerEyes: Vec<PsdLayerEye>",
        version: 2,
        used: psd_layer_eyes,
    },
    Newer {
        name: "PsdLayerEye",
        version: 2,
        used: psd_layer_eyes,
    },
    Newer {
        name: "PsdLayerEye.layer: u32",
        version: 2,
        used: psd_layer_eyes,
    },
    Newer {
        name: "PsdLayerEye.hidden: bool",
        version: 2,
        used: psd_layer_eyes,
    },
    // M6.1266: a link to an entry of a chapter playlist. alpha.29 refuses a link with a key it does not know, and so
    // the whole file.
    Newer {
        name: "Link::chapterPlaylist.entry: Option<u32>",
        version: 2,
        used: chapter_playlist_entries,
    },
    Newer {
        name: "LinkObj.entry: Option<u32>",
        version: 2,
        used: chapter_playlist_entries,
    },
    // M6.1274: a playlist's item that plays a timeline from a chapter or a chapter playlist from an entry. alpha.29
    // drops the chapter or the entry and plays the whole title.
    Newer {
        name: "PlaylistItem::timelineChapter",
        version: 2,
        used: playlist_items_from_chapters,
    },
    Newer {
        name: "PlaylistItem::timelineChapter.id: TimelineId",
        version: 2,
        used: playlist_items_from_chapters,
    },
    Newer {
        name: "PlaylistItem::timelineChapter.chapter: u32",
        version: 2,
        used: playlist_items_from_chapters,
    },
    Newer {
        name: "PlaylistItemObject.chapter: Option<u32>",
        version: 2,
        used: playlist_items_from_chapters,
    },
    Newer {
        name: "PlaylistItem::chapterPlaylistEntry",
        version: 2,
        used: playlist_items_from_entries,
    },
    Newer {
        name: "PlaylistItem::chapterPlaylistEntry.id: u64",
        version: 2,
        used: playlist_items_from_entries,
    },
    Newer {
        name: "PlaylistItem::chapterPlaylistEntry.entry: u32",
        version: 2,
        used: playlist_items_from_entries,
    },
    Newer {
        name: "PlaylistItemObject.entry: Option<u32>",
        version: 2,
        used: playlist_items_from_entries,
    },
    // M6.1273: Encore's other twelve pans of a slide. alpha.29 refuses a pan it does not know, and so the whole file.
    Newer {
        name: "SlidePan::northwestToSoutheast",
        version: 2,
        used: new_pans,
    },
    Newer {
        name: "SlidePan::northeastToSouthwest",
        version: 2,
        used: new_pans,
    },
    Newer {
        name: "SlidePan::southeastToNorthwest",
        version: 2,
        used: new_pans,
    },
    Newer {
        name: "SlidePan::southwestToNortheast",
        version: 2,
        used: new_pans,
    },
    Newer {
        name: "SlidePan::northToCenter",
        version: 2,
        used: new_pans,
    },
    Newer {
        name: "SlidePan::eastToCenter",
        version: 2,
        used: new_pans,
    },
    Newer {
        name: "SlidePan::southToCenter",
        version: 2,
        used: new_pans,
    },
    Newer {
        name: "SlidePan::westToCenter",
        version: 2,
        used: new_pans,
    },
    Newer {
        name: "SlidePan::northwestToCenter",
        version: 2,
        used: new_pans,
    },
    Newer {
        name: "SlidePan::northeastToCenter",
        version: 2,
        used: new_pans,
    },
    Newer {
        name: "SlidePan::southeastToCenter",
        version: 2,
        used: new_pans,
    },
    Newer {
        name: "SlidePan::southwestToCenter",
        version: 2,
        used: new_pans,
    },
    // M6.1275: the project's one Menu Default colour set, written only when no menu is on it (the menus on it carry
    // it), and the menus with a set of their own (Custom). alpha.29 would drop the set, and read a menu's own set as
    // its Menu Default (the next read would put it on the project's when its colours are the most menus').
    Newer {
        name: "Project.menuDefaultColorSet: Option<crate::ColorSet>",
        version: 2,
        used: Project::writes_menu_default,
    },
    Newer {
        name: "Menu.ownColorSet: bool",
        version: 2,
        used: |project| project.menus.values().any(|menu| menu.own_color_set),
    },
    // M6.1276: Random Pan & Zoom writes its picks into the slides (as Encore's); a slide whose pan and zoom is off beside
    // it stays still. alpha.29 would give that slide a random one (it read the switch so), and this build reads a file
    // of schema 1 as alpha.29 does (`Project::write_random_pan_zoom`).
    Newer {
        name: "Slideshow.randomPanZoom: bool",
        version: 2,
        used: still_slides_beside_random,
    },
    // M6.1278: a menu made from a PSD whose video was taken away, its layers but the bottom one over black, as Encore
    // leaves it. alpha.29 drops the mark and shows the PSD's bottom layer again.
    Newer {
        name: "MenuBackground::image.withoutBottomLayer: bool",
        version: 2,
        used: |project| {
            project.menus.values().any(|menu| {
                matches!(
                    menu.background,
                    crate::MenuBackground::Image {
                        without_bottom_layer: true,
                        ..
                    }
                )
            })
        },
    },
    // M6.1293: a still picture set in the place of a PSD menu's bottom layer, as Encore's Set Background puts it.
    // alpha.29 drops it (and the mark above, so it shows the PSD's own bottom layer).
    Newer {
        name: "MenuBackground::image.bottomPicture: Option<AssetId>",
        version: 2,
        used: |project| {
            project
                .menus
                .values()
                .any(|menu| menu.background.bottom_picture().is_some())
        },
    },
    // M6.1280: the pan and zoom a slide keeps while its Pan & Zoom is off (as Encore's, greyed). alpha.29 would drop
    // them: turned on again there, the slide would pan as a new one does.
    Newer {
        name: "Slide.keptEffect: Option<SlideEffect>",
        version: 2,
        used: kept_pan_zoom,
    },
    // M6.1283: a slide's own transition is the cut out of it, as in Encore (`transition`, the cut into it, is read from
    // older files and moved onto the slide before: `Project::move_slide_transitions_out`). alpha.29 would drop it: the
    // show would cut with the show's transition there.
    Newer {
        name: "Slide.transitionOut: Option<SlideTransition>",
        version: 2,
        used: |project| {
            project.slideshows.values().any(|show| {
                show.slides
                    .iter()
                    .any(|slide| slide.transition_out.is_some())
            })
        },
    },
    // M6.1283: Encore's other fourteen transitions, for a show or a slide. alpha.29 would refuse the file.
    Newer {
        name: "TransitionKind::gradientWipe",
        version: 2,
        used: |project| uses_transition(project, TransitionKind::GradientWipe),
    },
    Newer {
        name: "TransitionKind::clockWipe",
        version: 2,
        used: |project| uses_transition(project, TransitionKind::ClockWipe),
    },
    Newer {
        name: "TransitionKind::zoom",
        version: 2,
        used: |project| uses_transition(project, TransitionKind::Zoom),
    },
    Newer {
        name: "TransitionKind::push",
        version: 2,
        used: |project| uses_transition(project, TransitionKind::Push),
    },
    Newer {
        name: "TransitionKind::slide",
        version: 2,
        used: |project| uses_transition(project, TransitionKind::Slide),
    },
    Newer {
        name: "TransitionKind::pageTurn",
        version: 2,
        used: |project| uses_transition(project, TransitionKind::PageTurn),
    },
    Newer {
        name: "TransitionKind::crossStretch",
        version: 2,
        used: |project| uses_transition(project, TransitionKind::CrossStretch),
    },
    Newer {
        name: "TransitionKind::stretch",
        version: 2,
        used: |project| uses_transition(project, TransitionKind::Stretch),
    },
    Newer {
        name: "TransitionKind::stretchIn",
        version: 2,
        used: |project| uses_transition(project, TransitionKind::StretchIn),
    },
    Newer {
        name: "TransitionKind::stretchOut",
        version: 2,
        used: |project| uses_transition(project, TransitionKind::StretchOut),
    },
    Newer {
        name: "TransitionKind::stretchOver",
        version: 2,
        used: |project| uses_transition(project, TransitionKind::StretchOver),
    },
    Newer {
        name: "TransitionKind::cubeSpin",
        version: 2,
        used: |project| uses_transition(project, TransitionKind::CubeSpin),
    },
    Newer {
        name: "TransitionKind::tumbleAway",
        version: 2,
        used: |project| uses_transition(project, TransitionKind::TumbleAway),
    },
    Newer {
        name: "TransitionKind::irisRound",
        version: 2,
        used: |project| uses_transition(project, TransitionKind::IrisRound),
    },
    // M6.1285: where a PSD taken in since lies in its menu's frame, fitted at its own shape as Encore fits it. alpha.29
    // drops it and stretches the PSD over the whole frame, away from the buttons made from it (a PSD that fills the
    // frame, such as one of the DVD's own pixels, is drawn the same, and that file stays version 1).
    Newer {
        name: "Menu.psdFit: Option<crate::PsdFit>",
        version: 2,
        used: fitted_psds,
    },
    Newer {
        name: "PsdFit",
        version: 2,
        used: fitted_psds,
    },
    Newer {
        name: "PsdFit.canvas: [u32; 2]",
        version: 2,
        used: fitted_psds,
    },
    Newer {
        name: "PsdFit.rect: Rect",
        version: 2,
        used: fitted_psds,
    },
    // M6.1286: the options of a slide's or a show's transition (Encore's Direction, Reverse, Border Width and Border
    // Color, Anti-Aliasing and Position). alpha.29 would drop them: the transition would play at Encore's first
    // settings.
    Newer {
        name: "Slide.transitionOptions: TransitionOptions",
        version: 2,
        used: slide_transition_options,
    },
    Newer {
        name: "Slideshow.transitionOptions: TransitionOptions",
        version: 2,
        used: show_transition_options,
    },
    Newer {
        name: "TransitionOptions",
        version: 2,
        used: transition_options,
    },
    Newer {
        name: "TransitionOptions.direction: TransitionDirection",
        version: 2,
        used: |project| {
            transition_options_with(project, |options| {
                options.direction != TransitionOptions::default().direction
            })
        },
    },
    Newer {
        name: "TransitionOptions.reverse: bool",
        version: 2,
        used: |project| {
            transition_options_with(project, |options| {
                options.reverse != TransitionOptions::default().reverse
            })
        },
    },
    Newer {
        name: "TransitionOptions.borderWidth: u32",
        version: 2,
        used: |project| {
            transition_options_with(project, |options| {
                options.border_width != TransitionOptions::default().border_width
            })
        },
    },
    Newer {
        name: "TransitionOptions.borderColor: [u8; 3]",
        version: 2,
        used: |project| {
            transition_options_with(project, |options| {
                options.border_color != TransitionOptions::default().border_color
            })
        },
    },
    Newer {
        name: "TransitionOptions.antiAliasing: TransitionAntiAliasing",
        version: 2,
        used: |project| {
            transition_options_with(project, |options| {
                options.anti_aliasing != TransitionOptions::default().anti_aliasing
            })
        },
    },
    Newer {
        name: "TransitionOptions.position: [u32; 2]",
        version: 2,
        used: |project| {
            transition_options_with(project, |options| {
                options.position != TransitionOptions::default().position
            })
        },
    },
    Newer {
        name: "TransitionDirection",
        version: 2,
        used: |project| {
            transition_options_with(project, |options| {
                options.direction != TransitionDirection::WestToEast
            })
        },
    },
    Newer {
        name: "TransitionDirection::northwestToSoutheast",
        version: 2,
        used: |project| {
            transition_options_with(project, |options| {
                options.direction == TransitionDirection::NorthwestToSoutheast
            })
        },
    },
    Newer {
        name: "TransitionDirection::northToSouth",
        version: 2,
        used: |project| {
            transition_options_with(project, |options| {
                options.direction == TransitionDirection::NorthToSouth
            })
        },
    },
    Newer {
        name: "TransitionDirection::northeastToSouthwest",
        version: 2,
        used: |project| {
            transition_options_with(project, |options| {
                options.direction == TransitionDirection::NortheastToSouthwest
            })
        },
    },
    Newer {
        name: "TransitionDirection::eastToWest",
        version: 2,
        used: |project| {
            transition_options_with(project, |options| {
                options.direction == TransitionDirection::EastToWest
            })
        },
    },
    Newer {
        name: "TransitionDirection::southeastToNorthwest",
        version: 2,
        used: |project| {
            transition_options_with(project, |options| {
                options.direction == TransitionDirection::SoutheastToNorthwest
            })
        },
    },
    Newer {
        name: "TransitionDirection::southToNorth",
        version: 2,
        used: |project| {
            transition_options_with(project, |options| {
                options.direction == TransitionDirection::SouthToNorth
            })
        },
    },
    Newer {
        name: "TransitionDirection::southwestToNortheast",
        version: 2,
        used: |project| {
            transition_options_with(project, |options| {
                options.direction == TransitionDirection::SouthwestToNortheast
            })
        },
    },
    // The first settings are never written (left out of the file).
    Newer {
        name: "TransitionDirection::westToEast",
        version: 2,
        used: |_| false,
    },
    Newer {
        name: "TransitionAntiAliasing",
        version: 2,
        used: |project| {
            transition_options_with(project, |options| {
                options.anti_aliasing != TransitionAntiAliasing::Off
            })
        },
    },
    Newer {
        name: "TransitionAntiAliasing::off",
        version: 2,
        used: |_| false,
    },
    Newer {
        name: "TransitionAntiAliasing::low",
        version: 2,
        used: |project| {
            transition_options_with(project, |options| {
                options.anti_aliasing == TransitionAntiAliasing::Low
            })
        },
    },
    Newer {
        name: "TransitionAntiAliasing::medium",
        version: 2,
        used: |project| {
            transition_options_with(project, |options| {
                options.anti_aliasing == TransitionAntiAliasing::Medium
            })
        },
    },
    Newer {
        name: "TransitionAntiAliasing::high",
        version: 2,
        used: |project| {
            transition_options_with(project, |options| {
                options.anti_aliasing == TransitionAntiAliasing::High
            })
        },
    },
    // M6.1306: alpha.30 drops a subtitle's own text frame (Encore's box on the Monitor): the subtitle would be set in
    // DiscCraft's old subtitle area, lower and wider apart than its frame.
    Newer {
        name: "CueLook.frame: Option<[u16; 4]>",
        version: 3,
        used: subtitle_frames,
    },
    // M6.1324: alpha.30 does not draw a picture set under all the layers of a PSD menu whose bottom layer is no
    // Background (Encore's Set Background adds one there): the menu would show black through the PSD's clear parts.
    Newer {
        name: "MenuBackground::image.bottomPicture: Option<AssetId>",
        version: 3,
        used: |project| {
            project
                .menus
                .values()
                .any(|menu| menu.background.picture_under_layers())
        },
    },
    // M6.1324: alpha.30 drops the video frame of a button converted to an object: the frame goes back to where the PSD
    // has it, showing its own pixels in place of the picture kept in it.
    Newer {
        name: "ConvertedPsdSet.thumbnail: Option<ConvertedThumbnail>",
        version: 3,
        used: converted_thumbnails,
    },
    Newer {
        name: "ConvertedThumbnail",
        version: 3,
        used: converted_thumbnails,
    },
    Newer {
        name: "ConvertedThumbnail.area: crate::thumbnail::ThumbnailArea",
        version: 3,
        used: converted_thumbnails,
    },
    Newer {
        name: "ConvertedThumbnail.offset: [i16; 2]",
        version: 3,
        used: converted_thumbnails,
    },
    Newer {
        name: "ConvertedThumbnail.picture: Option<crate::thumbnail::ThumbnailSource>",
        version: 3,
        used: converted_thumbnails,
    },
    // M6.1330: the picture as its pixels (a PNG in base64), which alpha.30 drops with the frame.
    Newer {
        name: "ConvertedThumbnail.pixels: Option<crate::KeptPicture>",
        version: 3,
        used: converted_thumbnails,
    },
    Newer {
        name: "ThumbnailSource",
        version: 3,
        used: converted_thumbnails,
    },
    Newer {
        name: "ThumbnailSource.asset: AssetId",
        version: 3,
        used: converted_thumbnails,
    },
    Newer {
        name: "ThumbnailSource.start: Tick",
        version: 3,
        used: converted_thumbnails,
    },
    Newer {
        name: "ThumbnailSource.end: Option<Tick>",
        version: 3,
        used: converted_thumbnails,
    },
    Newer {
        name: "ThumbnailSource.onTimeline: Option<(TimelineId, Tick)>",
        version: 3,
        used: converted_thumbnails,
    },
    Newer {
        name: "ThumbnailSource.poster: bool",
        version: 3,
        used: converted_thumbnails,
    },
    Newer {
        name: "ThumbnailSource.still: bool",
        version: 3,
        used: converted_thumbnails,
    },
    // M6.1310: alpha.30 drops a chapter's end action and override (Encore's chapter End Action and Override) and their
    // audio and subtitle: the chapter would play on into the next.
    Newer {
        name: "Chapter.endAction: Link",
        version: 3,
        used: |project| chapter_links(project, |chapter| !chapter.end_action.is_not_set()),
    },
    Newer {
        name: "Chapter.endActionStreams: LinkStreams",
        version: 3,
        used: |project| {
            chapter_links(project, |chapter| {
                !chapter.end_action_streams.is_no_change()
            })
        },
    },
    Newer {
        name: "Chapter.overrideLink: Option<Link>",
        version: 3,
        used: |project| chapter_links(project, |chapter| chapter.override_link.is_some()),
    },
    Newer {
        name: "Chapter.overrideStreams: LinkStreams",
        version: 3,
        used: |project| chapter_links(project, |chapter| !chapter.override_streams.is_no_change()),
    },
    // M6.1310: alpha.30 drops the disc's Main Timeline (Encore's) when it is not the first timeline: a DVD would number
    // its titles as before.
    Newer {
        name: "DiscSettings.mainTimeline: Link",
        version: 3,
        used: |project| !project.settings.main_timeline.is_not_set(),
    },
    // M6.1322: alpha.30 drops an asset's own GOP (Encore's GOP Settings ▸ M Frames and N Frames) and the rate of its Dolby
    // Digital (Audio ▸ Bitrate) for a DVD: it would be transcoded with DiscCraft's GOP and the rate of its channels.
    Newer {
        name: "Asset.transcodeGopM: Option<u8>",
        version: 3,
        used: |project| {
            project
                .assets
                .values()
                .any(|asset| asset.transcode_gop_m.is_some())
        },
    },
    Newer {
        name: "Asset.transcodeGopN: Option<u8>",
        version: 3,
        used: |project| {
            project
                .assets
                .values()
                .any(|asset| asset.transcode_gop_n.is_some())
        },
    },
    Newer {
        name: "Asset.transcodeAudioKbps: Option<u32>",
        version: 3,
        used: |project| {
            project
                .assets
                .values()
                .any(|asset| asset.transcode_audio_kbps.is_some())
        },
    },
    // M6.1328: and an asset's least bit rate (Minimum Bitrate) for either disc, and its own GOP and Dolby Digital rate for a
    // Blu-ray: it would be transcoded without a floor, with DiscCraft's GOP and the rate of its channels.
    Newer {
        name: "Asset.transcodeMinKbps: Option<u32>",
        version: 3,
        used: |project| {
            project
                .assets
                .values()
                .any(|asset| asset.transcode_min_kbps.is_some())
        },
    },
    Newer {
        name: "Asset.blurayMinKbps: Option<u32>",
        version: 3,
        used: |project| {
            project
                .assets
                .values()
                .any(|asset| asset.bluray_min_kbps.is_some())
        },
    },
    Newer {
        name: "Asset.blurayGopM: Option<u8>",
        version: 3,
        used: |project| {
            project
                .assets
                .values()
                .any(|asset| asset.bluray_gop_m.is_some())
        },
    },
    Newer {
        name: "Asset.blurayGopN: Option<u8>",
        version: 3,
        used: |project| {
            project
                .assets
                .values()
                .any(|asset| asset.bluray_gop_n.is_some())
        },
    },
    Newer {
        name: "Asset.blurayAudioKbps: Option<u32>",
        version: 3,
        used: |project| {
            project
                .assets
                .values()
                .any(|asset| asset.bluray_audio_kbps.is_some())
        },
    },
    // M6.1332: and the order of the fields of an asset's transcode for either disc (Encore's Field Order of a preset): it
    // would be made in the source's order, a DVD's of a progressive source of another rate the bottom field first.
    Newer {
        name: "FieldOrder",
        version: 3,
        used: any_field_order,
    },
    Newer {
        name: "FieldOrder::progressive",
        version: 3,
        used: |project| field_order_used(project, crate::FieldOrder::Progressive),
    },
    Newer {
        name: "FieldOrder::upper",
        version: 3,
        used: |project| field_order_used(project, crate::FieldOrder::Upper),
    },
    Newer {
        name: "FieldOrder::lower",
        version: 3,
        used: |project| field_order_used(project, crate::FieldOrder::Lower),
    },
    Newer {
        name: "Asset.transcodeFieldOrder: Option<FieldOrder>",
        version: 3,
        used: |project| {
            project
                .assets
                .values()
                .any(|asset| asset.transcode_field_order.is_some())
        },
    },
    Newer {
        name: "Asset.blurayFieldOrder: Option<FieldOrder>",
        version: 3,
        used: |project| {
            project
                .assets
                .values()
                .any(|asset| asset.bluray_field_order.is_some())
        },
    },
    // M6.1320: alpha.30 drops the project's Timeline Default colour set (Encore's, which the timelines and slideshows
    // without a set of their own share): their subtitles would have DiscCraft's colours.
    Newer {
        name: "Project.timelineDefaultColorSet: Option<SubtitleColorSet>",
        version: 3,
        used: |project| project.timeline_default_color_set.is_some(),
    },
    // M6.1377: a menu on one of the project's named colour sets shares it, as in Encore. alpha.30 drops the name and
    // keeps the menu's colours as its own: changing the set would no longer change the menu, and deleting it would not
    // put the menu on Menu Default.
    Newer {
        name: "Menu.colorSetName: Option<String>",
        version: 3,
        used: |project| {
            project
                .menus
                .values()
                .any(|menu| menu.named_color_set().is_some())
        },
    },
    // M6.1382: a timeline or a slideshow on one of the project's named subtitle colour sets shares it, as in Encore.
    // alpha.30 drops the name and keeps the colours as its own: changing the set would no longer change it, and
    // deleting it would not put it on the Timeline Default.
    Newer {
        name: "Timeline.subtitleColorSetName: Option<String>",
        version: 3,
        used: |project| {
            project
                .timelines
                .values()
                .any(|timeline| timeline.named_subtitle_set().is_some())
        },
    },
    Newer {
        name: "Slideshow.subtitleColorSetName: Option<String>",
        version: 3,
        used: |project| {
            project
                .slideshows
                .values()
                .any(|show| show.named_subtitle_set().is_some())
        },
    },
    // M6.1331: alpha.30 drops where the layers of a PSD menu moved or scaled with the Direct Selection tool draw: they
    // go back to where the PSD has them, and the buttons over their sets keep the places they had with them.
    Newer {
        name: "Menu.psdLayerPlaces: Vec<PsdLayerPlace>",
        version: 3,
        used: psd_layer_places,
    },
    Newer {
        name: "PsdLayerPlace",
        version: 3,
        used: psd_layer_places,
    },
    Newer {
        name: "PsdLayerPlace.layer: u32",
        version: 3,
        used: psd_layer_places,
    },
    Newer {
        name: "PsdLayerPlace.x: i32",
        version: 3,
        used: psd_layer_places,
    },
    Newer {
        name: "PsdLayerPlace.y: i32",
        version: 3,
        used: psd_layer_places,
    },
    Newer {
        name: "PsdLayerPlace.width: u32",
        version: 3,
        used: psd_layer_places,
    },
    Newer {
        name: "PsdLayerPlace.height: u32",
        version: 3,
        used: psd_layer_places,
    },
    // M6.1336: alpha.30 drops how a still clip fills the frame, and takes the picture on a timeline's video track for a
    // video it cannot read: a project with a still clip gets this version, whatever its scale.
    Newer {
        name: "Timeline.stillScales: Vec<SlideScale>",
        version: 3,
        used: |project| {
            project.timelines.values().any(|timeline| {
                !timeline.still_scales.is_empty()
                    || timeline.videos().into_iter().any(|video| {
                        project
                            .assets
                            .get(&video)
                            .is_some_and(|asset| asset.kind == crate::AssetKind::Image)
                    })
            })
        },
    },
    // M6.1357: alpha.30 takes an audio track whose every clip was taken off (Encore keeps it, empty) for a track of a
    // sound file that is missing: its check would stop the build.
    Newer {
        name: "AudioTrack.asset: AssetId",
        version: 3,
        used: |project| {
            project
                .timelines
                .values()
                .any(|timeline| timeline.audio.iter().any(crate::AudioTrack::is_empty))
        },
    },
    // M6.1345: alpha.30 drops how much wider than tall a text made on a menu is drawn (Encore's 1 / the pixel aspect
    // ratio): it would draw the text as narrow as before, 1 on 4:3 and 3/4 on 16:9. A button without a text of its
    // own loses nothing.
    Newer {
        name: "MenuText.frameScale: Option<u16>",
        version: 3,
        used: frame_scales,
    },
    Newer {
        name: "Button.labelFrameScale: Option<u16>",
        version: 3,
        used: frame_scales,
    },
    // M6.1366: alpha.30 drops that a PSD fitted since puts each edge of its places at the nearest pixel, and its
    // buttons across by its exact width: it would round them down, take the buttons for moved (drawing their pictures
    // where they are, a pixel from where it would) and draw the pictures a pixel off. One drawn at its own size loses
    // nothing.
    Newer {
        name: "PsdFit.nearest: bool",
        version: 3,
        used: nearest_psd_fits,
    },
    Newer {
        name: "PsdFit.exactWidth: Option<[u64; 2]>",
        version: 3,
        used: |project| psd_fits(project).any(|fit| nearest_fit(&fit) && fit.exact_width.is_some()),
    },
    // M6.1479: alpha.30 drops the place before rounding that a DVD menu's PSD of square pixels imported since lies at
    // and puts its buttons by, as Encore does: it would take the buttons for moved a pixel (drawing their pictures
    // where they are). Written only for a fit where it moves an edge.
    Newer {
        name: "PsdFit.exactPlace: Option<[u64; 5]>",
        version: 3,
        used: |project| psd_fits(project).any(|fit| nearest_fit(&fit) && fit.exact_place.is_some()),
    },
    // M6.1380: alpha.30 drops that the sound of a program stream or a QuickTime movie imported since plays on after its
    // pictures, to its own end: it would end it with them, and play the gap before a clip put after it in silence. One
    // whose sound ends with its pictures loses nothing, but telling which takes reading the file.
    Newer {
        name: "Asset.soundPastPictures: bool",
        version: 3,
        used: |project| {
            project
                .assets
                .values()
                .any(|asset| asset.sound_past_pictures)
        },
    },
    // M6.1456: alpha.30 drops that the sound of a recording imported since, which moved to another PID on the way, is heard
    // as one: its one audio track would be silent after the move.
    Newer {
        name: "Asset.joinsMovedSound: bool",
        version: 3,
        used: |project| project.assets.values().any(|asset| asset.joins_moved_sound),
    },
    // M6.1464: alpha.30 drops the opacity of the `(=n)` layers a PSD menu imported since took its automatic colours
    // from: it would draw the highlight of a layer below 100 % fully opaque (Encore draws it fainter). A menu of layers
    // of 100 % has none.
    Newer {
        name: "Menu.subpictureOpacities: [Option<u8>; 3]",
        version: 3,
        used: |project| {
            project
                .menus
                .values()
                .any(|menu| menu.subpicture_opacities.iter().any(Option::is_some))
        },
    },
    Newer {
        name: "Menu.secondSubpictureOpacities: [Option<u8>; 3]",
        version: 3,
        used: |project| {
            project
                .menus
                .values()
                .any(|menu| menu.second_subpicture_opacities.iter().any(Option::is_some))
        },
    },
    // M6.1469: alpha.30 drops how far above or left of the picture a guide lies (as in Encore, a guide dropped on the
    // viewer's ground stays there): it would put the guide on the picture's top or left edge. A guide on the picture
    // or past it has none.
    Newer {
        name: "Guide.before: u16",
        version: 3,
        used: |project| {
            project
                .menus
                .values()
                .any(|menu| menu.guides.iter().any(|guide| guide.before > 0))
        },
    },
    // M6.1505: alpha.30 drops the layers of a PSD menu deleted with the Direct Selection tool: they would be drawn
    // again, and the buttons over their sets keep the places they had without them. A menu without one has none.
    Newer {
        name: "Menu.deletedPsdLayers: Vec<u32>",
        version: 3,
        used: |project| {
            project
                .menus
                .values()
                .any(|menu| !menu.deleted_psd_layers.is_empty())
        },
    },
    // M6.1523: alpha.30 drops the layers of a PSD menu made buttons: they would be drawn as plain layers again, and their
    // buttons would draw no set (their highlights kept). A menu without one has none.
    Newer {
        name: "Menu.psdLayerSets: Vec<PsdLayerSet>",
        version: 3,
        used: psd_layer_sets,
    },
    Newer {
        name: "PsdLayerSet",
        version: 3,
        used: psd_layer_sets,
    },
    Newer {
        name: "PsdLayerSet.layer: u32",
        version: 3,
        used: psd_layer_sets,
    },
    Newer {
        name: "PsdLayerSet.set: u32",
        version: 3,
        used: psd_layer_sets,
    },
    Newer {
        name: "PsdLayerSet.highlight: u32",
        version: 3,
        used: psd_layer_sets,
    },
    Newer {
        name: "PsdLayerSet.color: [u8; 3]",
        version: 3,
        used: psd_layer_sets,
    },
    // M6.1524: alpha.30 drops the replacement layers a PSD menu made of its layers: they would be listed and written
    // without their `(!)`, and a still dropped on one would not replace it. A menu without one has none.
    Newer {
        name: "Menu.psdReplacementLayers: Vec<u32>",
        version: 3,
        used: psd_replacement_layers,
    },
    // M6.1605: alpha.30 drops the black a timeline keeps after its last clip (the clip's file replaced by a shorter one):
    // the title would end with the file. A timeline without it writes none.
    Newer {
        name: "Timeline.endGap: u32",
        version: 3,
        used: |project| {
            project
                .timelines
                .values()
                .any(|timeline| timeline.end_gap > 0)
        },
    },
    // M6.1619: and the black an audio clip keeps after its sound (its file replaced by a shorter one): the title would end
    // with the sound. A clip without it writes none. The first clip of a track, whose fields are the track's:
    Newer {
        name: "AudioTrack.endGap: u32",
        version: 3,
        used: |project| {
            (project.timelines.values())
                .any(|timeline| timeline.audio.iter().any(|track| track.end_gap > 0))
        },
    },
    // ... and the clips after it.
    Newer {
        name: "AudioClip.endGap: u32",
        version: 3,
        used: |project| {
            project.timelines.values().any(|timeline| {
                (timeline.audio.iter()).any(|track| track.more.iter().any(|clip| clip.end_gap > 0))
            })
        },
    },
    // M6.1702: alpha.31 drops the locks set on the layers of a PSD menu in the Layers panel (it reads no lock): saved
    // there and opened again in a later version, the layers would be locked as the PSD locks them.
    Newer {
        name: "Menu.psdLayerLocks: Vec<PsdLayerLock>",
        version: 4,
        used: psd_layer_locks,
    },
    Newer {
        name: "PsdLayerLock",
        version: 4,
        used: psd_layer_locks,
    },
    Newer {
        name: "PsdLayerLock.layer: u32",
        version: 4,
        used: psd_layer_locks,
    },
    Newer {
        name: "PsdLayerLock.locked: bool",
        version: 4,
        used: psd_layer_locks,
    },
];

/// Whether `project` has a menu with layers of its PSD made buttons ([`crate::Menu::psd_layer_sets`], M6.1523).
fn psd_layer_sets(project: &Project) -> bool {
    project
        .menus
        .values()
        .any(|menu| !menu.psd_layer_sets.is_empty())
}

/// Whether `project` has a menu with layers of its PSD made replacement layers ([`crate::Menu::psd_replacement_layers`],
/// M6.1524).
fn psd_replacement_layers(project: &Project) -> bool {
    project
        .menus
        .values()
        .any(|menu| !menu.psd_replacement_layers.is_empty())
}

/// The PSD fits of `project`'s menus ([`crate::Menu::psd_fit`]).
fn psd_fits(project: &Project) -> impl Iterator<Item = crate::PsdFit> + '_ {
    project.menus.values().filter_map(|menu| menu.psd_fit)
}

/// Whether `fit` puts its places at the nearest pixel (M6.1366) and draws its canvas larger or smaller than it is.
fn nearest_fit(fit: &crate::PsdFit) -> bool {
    fit.nearest && fit.canvas != [u32::from(fit.rect.w), u32::from(fit.rect.h)]
}

/// Whether a menu of `project` has a PSD fitted since M6.1366 that is drawn larger or smaller than it is.
fn nearest_psd_fits(project: &Project) -> bool {
    psd_fits(project).any(|fit| nearest_fit(&fit))
}

/// Whether a text of a menu of `project`, or the text of a button, has a frame scale of its own (M6.1345).
fn frame_scales(project: &Project) -> bool {
    project.menus.values().any(|menu| {
        menu.texts.iter().any(|text| text.frame_scale.is_some())
            || menu
                .buttons
                .iter()
                .any(|button| button.label_frame_scale.is_some() && !button.label.is_empty())
    })
}

/// M6.1332: whether an asset of `project` has a transcode of its own field order.
fn any_field_order(project: &Project) -> bool {
    crate::FieldOrder::ALL
        .into_iter()
        .any(|order| field_order_used(project, order))
}

/// M6.1332: whether an asset of `project` has a transcode in field order `order`.
fn field_order_used(project: &Project, order: crate::FieldOrder) -> bool {
    project.assets.values().any(|asset| {
        asset.transcode_field_order == Some(order) || asset.bluray_field_order == Some(order)
    })
}

/// Whether a chapter of a timeline of `project` has `what` (M6.1310).
fn chapter_links(project: &Project, what: impl Fn(&crate::Chapter) -> bool) -> bool {
    project
        .timelines
        .values()
        .any(|timeline| timeline.chapters.iter().any(&what))
}

/// Whether a subtitle kept in `project` has a text frame of its own (M6.1306).
fn subtitle_frames(project: &Project) -> bool {
    project.assets.values().any(|asset| {
        asset
            .cues
            .iter()
            .flatten()
            .any(|cue| cue.look.frame.is_some())
    })
}

/// Whether a menu of `project` lists PSD button sets that went with their deleted buttons (M6.1254).
fn deleted_psd_sets(project: &Project) -> bool {
    project
        .menus
        .values()
        .any(|menu| !menu.deleted_psd_sets.is_empty())
}

/// Whether a menu of `project` lists PSD button sets whose buttons were converted to objects (M6.1259).
fn converted_psd_sets(project: &Project) -> bool {
    project
        .menus
        .values()
        .any(|menu| !menu.converted_psd_sets.is_empty())
}

/// Whether a menu of `project` lists PSD button sets ([`DeletedPsdSet`](crate::DeletedPsdSet)): deleted or converted.
fn listed_psd_sets(project: &Project) -> bool {
    deleted_psd_sets(project) || converted_psd_sets(project)
}

/// Whether any end action, override or other link of `project` selects an audio track or a subtitle with
/// [`LinkStreams`] (M6.1256, M6.1262).
fn any_link_streams(project: &Project) -> bool {
    let set = |streams: &LinkStreams| !streams.is_no_change();
    let settings = &project.settings;
    set(&settings.first_play_override_streams)
        || set(&settings.title_remote_streams)
        || project.timelines.values().any(|timeline| {
            set(&timeline.end_action_streams)
                || set(&timeline.override_streams)
                || set(&timeline.menu_remote_streams)
        })
        || project.slideshows.values().any(|show| {
            set(&show.end_action_streams)
                || set(&show.override_streams)
                || set(&show.menu_remote_streams)
        })
        || project
            .playlists
            .values()
            .any(|list| set(&list.end_action_streams) || list.item_streams.iter().any(set))
        || project
            .chapter_playlists
            .values()
            .any(|list| set(&list.end_action_streams) || set(&list.override_streams))
        || project.menus.values().any(|menu| {
            set(&menu.end_action_streams)
                || set(&menu.override_streams)
                || menu
                    .buttons
                    .iter()
                    .any(|button| set(&button.override_streams))
        })
}

/// Whether a menu of `project` has the video frame of a button converted to an object (M6.1324).
fn converted_thumbnails(project: &Project) -> bool {
    project.menus.values().any(|menu| {
        menu.converted_psd_sets
            .iter()
            .any(|converted| converted.thumbnail.is_some())
    })
}

/// Whether a link of `project` goes to an entry of a chapter playlist (M6.1266).
fn chapter_playlist_entries(project: &Project) -> bool {
    project
        .links()
        .into_iter()
        .any(|link| matches!(link, crate::Link::ChapterPlaylist { entry: Some(_), .. }))
}

/// Whether a playlist of `project` has an item that plays a timeline from a chapter (M6.1274).
fn playlist_items_from_chapters(project: &Project) -> bool {
    project.playlists.values().any(|list| {
        list.items
            .iter()
            .any(|item| matches!(item, crate::PlaylistItem::TimelineChapter { .. }))
    })
}

/// Whether a playlist of `project` has an item that plays a chapter playlist from an entry (M6.1274).
fn playlist_items_from_entries(project: &Project) -> bool {
    project.playlists.values().any(|list| {
        list.items
            .iter()
            .any(|item| matches!(item, crate::PlaylistItem::ChapterPlaylistEntry { .. }))
    })
}

/// Whether a slide of `project` pans in one of the ways from M6.1273 (Encore's diagonals and pans to the middle).
fn new_pans(project: &Project) -> bool {
    project.slideshows.values().any(|show| {
        show.slides
            .iter()
            .filter_map(|slide| slide.effect)
            .any(|effect| !effect.pan.first_four())
    })
}

/// Whether a slideshow of `project` has Random Pan & Zoom on beside a slide whose pan and zoom is off (M6.1276).
fn still_slides_beside_random(project: &Project) -> bool {
    project
        .slideshows
        .values()
        .any(|show| show.random_pan_zoom && show.slides.iter().any(|slide| slide.effect.is_none()))
}

/// Whether a slideshow of `project`, or one of its slides, has the transition `kind` (M6.1283).
fn uses_transition(project: &Project, kind: TransitionKind) -> bool {
    project.slideshows.values().any(|show| {
        show.transition == kind
            || show
                .slides
                .iter()
                .any(|slide| slide.transition_out.is_some_and(|own| own.kind == kind))
    })
}

/// Whether a slide of `project` has transition options that are not Encore's first settings (M6.1286).
fn slide_transition_options(project: &Project) -> bool {
    project.slideshows.values().any(|show| {
        show.slides
            .iter()
            .any(|slide| !slide.transition_options.is_default())
    })
}

/// Whether a slideshow of `project` has transition options that are not Encore's first settings (M6.1286).
fn show_transition_options(project: &Project) -> bool {
    project
        .slideshows
        .values()
        .any(|show| !show.transition_options.is_default())
}

/// Whether a slideshow of `project`, or one of its slides, has transition options that are not Encore's first settings
/// (M6.1286).
fn transition_options(project: &Project) -> bool {
    slide_transition_options(project) || show_transition_options(project)
}

/// Whether a slideshow of `project`, or one of its slides, has transition options for which `test` holds and which are
/// written (not Encore's first settings; M6.1286).
fn transition_options_with(project: &Project, test: impl Fn(&TransitionOptions) -> bool) -> bool {
    let written = |options: &TransitionOptions| !options.is_default() && test(options);
    project.slideshows.values().any(|show| {
        written(&show.transition_options)
            || show
                .slides
                .iter()
                .any(|slide| written(&slide.transition_options))
    })
}

/// Whether a slide of `project` keeps pan and zoom values while its Pan & Zoom is off (M6.1280).
fn kept_pan_zoom(project: &Project) -> bool {
    project
        .slideshows
        .values()
        .any(|show| show.slides.iter().any(|slide| slide.kept_effect.is_some()))
}

/// Whether a menu of `project` has its PSD fitted into its frame elsewhere than over the whole of it (M6.1285).
fn fitted_psds(project: &Project) -> bool {
    let frame = crate::frame_size(&project.settings);
    project
        .menus
        .values()
        .any(|menu| menu.psd_fit.is_some_and(|fit| !fit.fills(frame)))
}

/// Whether a menu of `project` sets the eyes of layers of its PSD (M6.1261).
fn psd_layer_eyes(project: &Project) -> bool {
    project
        .menus
        .values()
        .any(|menu| !menu.psd_layer_eyes.is_empty())
}

/// Whether a menu of `project` sets the locks of layers of its PSD (M6.1702).
fn psd_layer_locks(project: &Project) -> bool {
    project
        .menus
        .values()
        .any(|menu| !menu.psd_layer_locks.is_empty())
}

/// Whether a menu of `project` has a layer of its PSD moved or scaled (M6.1331).
fn psd_layer_places(project: &Project) -> bool {
    project
        .menus
        .values()
        .any(|menu| !menu.psd_layer_places.is_empty())
}

/// The oldest schema version a reader needs to keep everything in `project`: 1 (0.1.0-alpha.29's) unless it holds
/// something of [`NEWER`] (2 for a PSD menu's deleted or converted button sets, M6.1254 and M6.1259, the audio and
/// subtitle of an end action, an override or another link, M6.1256 and M6.1262, the eyes set on a PSD menu's layers,
/// M6.1261, a link to an entry of a chapter playlist, M6.1266, a playlist's item from a chapter or an entry,
/// M6.1274, a slide's pan from M6.1273, a menu's own colour set or a Menu Default colour set no menu is on,
/// M6.1275, Random Pan & Zoom beside a still slide, M6.1276, a PSD menu without its bottom layer over black,
/// M6.1278, a slide's pan and zoom kept while it is off, M6.1280, a slide's own transition out of it or one of
/// Encore's other fourteen transitions, M6.1283, a PSD fitted into part of its menu's frame, M6.1285, and a
/// transition's options, M6.1286; 3 for a subtitle's own text frame, M6.1306, a chapter's end action or override
/// or a main timeline other than the first, M6.1310, and an asset's own GOP or Dolby Digital rate, M6.1322; 4 for
/// the locks set on a PSD menu's layers, M6.1702).
#[must_use]
pub fn reader_version(project: &Project) -> u32 {
    version_for(project, &NEWER)
}

/// [`reader_version`] by the list `newer`.
fn version_for(project: &Project, newer: &[Newer]) -> u32 {
    newer
        .iter()
        .filter(|newer| (newer.used)(project))
        .map(|newer| newer.version)
        .max()
        .unwrap_or(1)
}

#[cfg(test)]
mod tests {
    use super::{NEWER, Newer, reader_version, version_for};
    use crate::io::{SCHEMA_VERSION, from_json, to_json};
    use crate::model::{Project, SubtitleTrack};
    use crate::{AssetId, Link, MenuId, TimelineId};
    use serde_json::Value;
    use std::collections::BTreeSet;
    use std::error::Error;
    use std::path::{Path, PathBuf};

    /// What the newest listed release (schema [`LISTED`]: 0.1.0-alpha.31) does not know and drops without losing
    /// anything, and why. (Envelope keys have no type.)
    const DROPPED_HARMLESSLY: [(&str, &str); 0] = [];

    /// The envelope's keys that alpha.29 knows.
    const ENVELOPE: [&str; 4] = ["format", "version", "menuFilesKnown", "project"];

    /// The envelope's keys besides [`ENVELOPE`] that alpha.29 drops without losing anything.
    const ENVELOPE_DROPPED_HARMLESSLY: [&str; 1] = ["savedBy"];

    /// The newest schema version a release has left its list for (`schema/<version>.txt`).
    const LISTED: u32 = 3;

    /// The names a reader of schema `version` knows, from the list a release that reads it left.
    fn known(version: u32) -> BTreeSet<String> {
        let list = match version {
            1 => include_str!("../schema/1.txt"),
            2 => include_str!("../schema/2.txt"),
            3 => include_str!("../schema/3.txt"),
            _ => "",
        };
        list.lines()
            .filter(|line| !line.is_empty() && !line.starts_with('#'))
            .map(str::to_owned)
            .collect()
    }

    // -------------------------------------------------------------------------------------------------------------
    // The guard: the names of the fields and variants in this crate's source.

    /// The serde name of a Rust field or variant name under `rename_all = "camelCase"`.
    fn camel(name: &str) -> String {
        let mut out = String::new();
        let mut upper = false;
        for (index, ch) in name.chars().enumerate() {
            if ch == '_' {
                upper = true;
            } else if upper {
                out.extend(ch.to_uppercase());
                upper = false;
            } else if index == 0 {
                out.extend(ch.to_lowercase());
            } else {
                out.push(ch);
            }
        }
        out
    }

    /// The `rename = "…"` of serde attributes, if one has it.
    fn renamed(attributes: &[String]) -> Option<String> {
        attributes.iter().find_map(|attribute| {
            let start = attribute.find("rename = \"")?.saturating_add(10);
            let rest = attribute.get(start..)?;
            Some(rest.get(..rest.find('"')?)?.to_owned())
        })
    }

    /// Whether serde attributes leave the field out of the file altogether.
    fn skipped(attributes: &[String]) -> bool {
        attributes
            .iter()
            .any(|attribute| attribute.contains("serde(skip)") || attribute.contains("serde(skip,"))
    }

    /// The lines of `source` with each attribute on one line (rustfmt breaks long ones), indented as its first.
    fn logical_lines(source: &str) -> Vec<String> {
        let mut lines: Vec<String> = Vec::new();
        let mut open = 0_usize;
        for line in source.lines() {
            let (opens, closes) = (line.matches('[').count(), line.matches(']').count());
            if open > 0 {
                if let Some(last) = lines.last_mut() {
                    last.push_str(line.trim());
                }
                open = open.saturating_add(opens).saturating_sub(closes);
                continue;
            }
            lines.push(line.to_owned());
            if line.trim_start().starts_with("#[") {
                open = opens.saturating_sub(closes);
            }
        }
        lines
    }

    /// A serialized type's name, and the serde attributes that change its shape (`tag`, `untagged`, `transparent`,
    /// `from` / `into`…), from its item line and its `#[serde(…)]` lines.
    fn type_name<'a>(
        item: &'a str,
        container: &[String],
    ) -> Option<(&'static str, String, &'a str)> {
        let item = item
            .trim_start_matches("pub(crate) ")
            .trim_start_matches("pub ");
        let (kind, rest) = if let Some(rest) = item.strip_prefix("struct ") {
            ("struct", rest)
        } else {
            ("enum", item.strip_prefix("enum ")?)
        };
        let name: String = rest
            .chars()
            .take_while(|ch| ch.is_alphanumeric() || *ch == '_')
            .collect();
        let after = rest.get(name.len()..).unwrap_or_default().trim();
        let shape: Vec<&str> = container
            .iter()
            .flat_map(|attribute| attribute.split([',', '(', ')']))
            .map(str::trim)
            .filter(|part| {
                !part.is_empty()
                    && !part.starts_with("#[serde")
                    && !part.starts_with("rename_all")
                    && *part != "]"
            })
            .collect();
        let line = if shape.is_empty() {
            name.clone()
        } else {
            format!("{name} [{}]", shape.join(", "))
        };
        Some((kind, line, after))
    }

    /// A struct's field or an enum's variant (or a field of one) on a line of the type's body, as the file names it.
    struct Member<'a> {
        /// The type's name.
        name: &'a str,
        /// The `#[serde(…)]` lines above the line.
        attributes: Vec<String>,
        /// The struct variant whose fields come next.
        variant: Option<String>,
    }

    impl Member<'_> {
        /// The name of what `text` declares at `depth` in a `kind` ("struct" or "enum").
        fn read(&mut self, kind: &str, depth: usize, text: &str) -> Option<String> {
            let attributes = std::mem::take(&mut self.attributes);
            let serde_name = |rust: &str| renamed(&attributes).unwrap_or_else(|| camel(rust));
            match (kind, depth) {
                ("struct", 4) => {
                    let field = text
                        .trim_start_matches("pub(crate) ")
                        .trim_start_matches("pub ");
                    let (field, ty) = field.split_once(": ")?;
                    (!skipped(&attributes)).then(|| {
                        format!(
                            "{}.{}: {}",
                            self.name,
                            serde_name(field),
                            ty.trim_end_matches(',')
                        )
                    })
                }
                // (M6.1414: a variant no file has.)
                ("enum", 4) if skipped(&attributes) => {
                    self.variant = None;
                    None
                }
                ("enum", 4) => {
                    let word: String = text
                        .chars()
                        .take_while(|ch| ch.is_alphanumeric() || *ch == '_')
                        .collect();
                    let variant = format!("{}::{}", self.name, serde_name(&word));
                    let tail = text
                        .get(word.len()..)
                        .unwrap_or_default()
                        .trim_end_matches(',');
                    self.variant = (tail.trim() == "{").then(|| variant.clone());
                    (!word.is_empty()).then(|| {
                        if self.variant.is_some() {
                            variant
                        } else {
                            variant + tail
                        }
                    })
                }
                ("enum", 8) => {
                    let (field, ty) = text.split_once(": ")?;
                    let variant = self.variant.as_ref()?;
                    Some(format!(
                        "{variant}.{}: {}",
                        serde_name(field),
                        ty.trim_end_matches(',')
                    ))
                }
                _ => None,
            }
        }
    }

    /// The names of a type's body from `lines[index]` to its closing brace; the index after it.
    fn body_names(
        kind: &str,
        name: &str,
        lines: &[String],
        mut index: usize,
        names: &mut Vec<String>,
    ) -> usize {
        let mut member = Member {
            name,
            attributes: Vec::new(),
            variant: None,
        };
        while let Some(body) = lines.get(index) {
            if body.starts_with('}') {
                break;
            }
            index += 1;
            let text = body.trim();
            if text.starts_with("#[serde(") {
                member.attributes.push(text.to_owned());
            } else if !(text.starts_with("#[") || text.starts_with("//") || text.is_empty()) {
                let depth = body.len().saturating_sub(body.trim_start().len());
                names.extend(member.read(kind, depth, text));
            }
        }
        index
    }

    /// The fields and variants of the serialized types in `source` (one file of this crate, formatted by rustfmt), as
    /// `Type`, `Type.field: type`, `Type::variant`, `Type::variant(types)` and `Type::variant.field: type`, with the
    /// serde attributes that change a type's shape on the type's own line. Test modules at the end are left out.
    fn names_in(source: &str) -> Vec<String> {
        let lines = logical_lines(source);
        let mut names = Vec::new();
        let mut index = 0;
        while let Some(line) = lines.get(index) {
            if line.starts_with("#[cfg(test)]") {
                break;
            }
            index += 1;
            let serialized = line.starts_with("#[derive(")
                && (line.contains("Serialize") || line.contains("Deserialize"));
            if !serialized {
                continue;
            }
            let mut container = Vec::new();
            while let Some(next) = lines
                .get(index)
                .filter(|next| next.starts_with("#[") || next.starts_with("//"))
            {
                if next.starts_with("#[serde(") {
                    container.push(next.clone());
                }
                index += 1;
            }
            let Some((kind, type_line, after)) = lines
                .get(index)
                .and_then(|item| type_name(item, &container))
            else {
                continue;
            };
            index += 1;
            let name = type_line.split(' ').next().unwrap_or_default().to_owned();
            names.push(type_line);
            if after.starts_with('(') {
                names.push(format!("{name}{}", after.trim_end_matches(';')));
            } else if !after.starts_with(';') {
                index = body_names(kind, &name, &lines, index, &mut names);
            }
        }
        names
    }

    /// [`names_in`] for every source file of the crate in `folder`.
    fn names_under(folder: &Path) -> Result<BTreeSet<String>, Box<dyn Error>> {
        let mut names = BTreeSet::new();
        let mut files: Vec<PathBuf> = std::fs::read_dir(folder)?
            .filter_map(Result::ok)
            .map(|entry| entry.path())
            .filter(|path| path.extension().is_some_and(|ext| ext == "rs"))
            .collect();
        files.sort();
        for file in files {
            names.extend(names_in(&std::fs::read_to_string(file)?));
        }
        Ok(names)
    }

    fn this_source() -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR")).join("src")
    }

    /// The guard: every field and variant that the newest release's reader does not know is either needed (with a
    /// version past that reader's) or dropped without loss, and none that a release reads has gone (it might need it to
    /// open the file).
    #[test]
    fn every_new_field_says_which_reader_keeps_it() -> Result<(), Box<dyn Error>> {
        let now = names_under(&this_source())?;
        let newest = known(LISTED);
        assert!(newest.len() > 600, "the list of schema {LISTED} is there");
        let unclassified: Vec<&String> = now
            .difference(&newest)
            .filter(|name| {
                let needed = NEWER
                    .iter()
                    .any(|newer| newer.name == name.as_str() && newer.version > LISTED);
                let harmless = DROPPED_HARMLESSLY
                    .iter()
                    .any(|(harmless, _)| harmless == name);
                !needed && !harmless
            })
            .collect();
        assert!(
            unclassified.is_empty(),
            "new in the project file since the release that reads schema {LISTED}: put each in schema::NEWER with a \
             version past it if that release would drop it or read it otherwise, or among those it drops without \
             losing anything: {unclassified:#?}"
        );
        for version in 1..=LISTED {
            let gone: Vec<String> = known(version).difference(&now).cloned().collect();
            assert!(
                gone.is_empty(),
                "no longer written, though a reader of schema {version} reads it (and may need it to open the \
                 file): {gone:#?}"
            );
        }
        // Every entry names something there is.
        let entries = NEWER
            .iter()
            .map(|newer| newer.name)
            .chain(DROPPED_HARMLESSLY.iter().map(|(name, _)| *name));
        for name in entries {
            let envelope = !name.contains(['.', ':']) && name.starts_with(char::is_lowercase);
            assert!(
                envelope || now.contains(name),
                "{name} is no longer in the source"
            );
        }
        Ok(())
    }

    /// Each newer thing needs a schema this build reads and no release's reader before it, and one that a release
    /// reads is in that release's list.
    #[test]
    fn each_newer_thing_needs_a_schema_this_build_reads() {
        for newer in &NEWER {
            assert!(newer.version > 1, "{}: {}", newer.name, newer.version);
            assert!(
                newer.version <= SCHEMA_VERSION,
                "{}: {} (raise io::SCHEMA_VERSION)",
                newer.name,
                newer.version
            );
            let envelope = !newer.name.contains(['.', ':']);
            for version in newer.version..=LISTED {
                assert!(
                    envelope || known(version).contains(newer.name),
                    "{}",
                    newer.name
                );
            }
        }
    }

    /// The guard reads a type's fields and variants as serde writes them.
    #[test]
    fn the_guard_reads_fields_and_variants_as_they_are_written() {
        let source = "\
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = \"camelCase\")]
pub struct Shown {
    /// Kept.
    pub first_field: u8,
    #[serde(skip)]
    pub words: String,
    #[serde(rename = \"time90k\")]
    pub(crate) time: u64,
}

#[derive(Serialize, Deserialize)]
#[serde(tag = \"kind\", rename_all = \"camelCase\")]
pub enum Kind {
    Plain,
    #[serde(rename = \"1080i50\", alias = \"1080p25\")]
    Interlaced,
    Tuple(u64),
    #[serde(skip)]
    Unwritten,
    Shaped {
        side_count: u16,
    },
}

#[derive(Serialize, Deserialize)]
#[serde(transparent)]
pub struct Id(pub u64);

#[cfg(test)]
mod tests {
    #[derive(Serialize)]
    struct Hidden {
        pub field: u8,
    }
}
";
        assert_eq!(
            names_in(source),
            [
                "Shown",
                "Shown.firstField: u8",
                "Shown.time90k: u64",
                "Kind [tag = \"kind\"]",
                "Kind::plain",
                "Kind::1080i50",
                "Kind::tuple(u64)",
                "Kind::shaped",
                "Kind::shaped.sideCount: u16",
                "Id [transparent]",
                "Id(pub u64)",
            ]
        );
    }

    /// Writes the names of this crate's source (or of the one in `DISCCRAFT_SCHEMA_SOURCE`, a `crates/project/src`
    /// of a release) to `DISCCRAFT_SCHEMA_OUT`: the list a release leaves for the schema it reads.
    #[test]
    #[ignore = "writes schema/<version>.txt when a release goes out (docs/backlog.md)"]
    fn write_the_list_of_a_release() -> Result<(), Box<dyn Error>> {
        let source =
            std::env::var_os("DISCCRAFT_SCHEMA_SOURCE").map_or_else(this_source, PathBuf::from);
        let out = std::env::var_os("DISCCRAFT_SCHEMA_OUT").ok_or("DISCCRAFT_SCHEMA_OUT")?;
        let names = names_under(&source)?;
        let mut text = String::from(
            "# The fields and variants of a project file that a reader of this schema version knows (M6.1212),\n\
             # written by schema::tests::write_the_list_of_a_release from the release's crates/project/src.\n",
        );
        for name in names {
            text.push_str(&name);
            text.push('\n');
        }
        std::fs::write(out, text)?;
        Ok(())
    }

    // -------------------------------------------------------------------------------------------------------------
    // What a project is written as.

    /// A project with what alpha.29 knows: assets, a timeline with chapters and a subtitle track that follows its clips
    /// (another stream of its file), a menu with a button, a threaded text and a background from the Project panel, a
    /// slideshow with its own Menu key, Override and prohibited operations, a playlist, the first play, and Require LPCM
    /// for FLAC.
    fn known_kinds() -> Result<Project, Box<dyn Error>> {
        let json = serde_json::json!({
            "format": "disccraft-project",
            "version": 1,
            "project": {
                "settings": { "kind": "bluRay", "standard": "pal", "firstPlay": { "menu": 3 } },
                "assets": {
                    "1": { "id": 1, "name": "film.mp4", "path": "C:/media/film.mp4", "kind": "video", "offline": true },
                    "2": { "id": 2, "name": "film.srt", "path": "C:/media/film.srt", "kind": "subtitle", "offline": true },
                    "4": {
                        "id": 4, "name": "menu.psd", "path": "C:/media/menu.psd", "kind": "image", "offline": true,
                        "menuFile": true
                    },
                    "5": { "id": 5, "name": "photo.jpg", "path": "C:/media/photo.jpg", "kind": "image", "offline": true }
                },
                "timelines": {
                    "1": {
                        "id": 1,
                        "name": "Film",
                        "video": 1,
                        "chapters": [{ "time": 0, "name": "Start" }, { "time": 2540160000_u64, "name": "Two" }],
                        "subtitles": [{ "asset": 2, "language": "ja" }],
                        "endAction": { "menu": 3 }
                    }
                },
                "menus": {
                    "3": {
                        "id": 3,
                        "name": "Top",
                        "background": { "kind": "image", "asset": 4 },
                        "buttons": [{
                            "name": "Play",
                            "rect": { "x": 100, "y": 100, "w": 200, "h": 60 },
                            "link": { "timeline": 1 }
                        }],
                        "texts": [{ "text": "Film", "x": 100, "y": 40 }]
                    }
                },
                "slideshows": {
                    "6": { "id": 6, "name": "Photos", "slides": [{ "asset": 5, "duration": 1270080000_u64 }], "endAction": "lastMenu" }
                },
                "playlists": { "7": { "id": 7, "name": "All", "items": [1, { "slideshow": 6 }] } },
                "nextId": 8
            }
        });
        let mut project = from_json(&json.to_string())?;
        project.settings.bd_require_flac_lpcm = true;
        let menu = project.menus.get_mut(&MenuId(3)).ok_or("menu")?;
        let text = menu.texts.first_mut().ok_or("text")?;
        text.box_width = Some(300);
        text.thread = Some(crate::menu::TextThread {
            id: 1,
            part: 0,
            from: 0,
        });
        let show = project.slideshows.get_mut(&6).ok_or("slideshow")?;
        show.menu_remote = Link::Menu {
            id: MenuId(3),
            button: Some(1),
        };
        show.override_link = Some(Link::Stop);
        show.prohibited_ops = vec![crate::UserOp::TitlePlay];
        let track: &mut SubtitleTrack = project
            .timelines
            .get_mut(&TimelineId(1))
            .and_then(|timeline| timeline.subtitles.first_mut())
            .ok_or("track")?;
        track.stream = 1;
        track.spans = vec![crate::SubtitleSpan {
            start: crate::Tick(0),
            end: None,
            offset: crate::Tick(-254_016_000),
        }];
        project
            .assets
            .get_mut(&AssetId(4))
            .ok_or("menu's PSD")?
            .menu_file = false;
        assert_eq!(project.timelines.len(), 1);
        assert_eq!(project.menus.len(), 1);
        assert_eq!(project.slideshows.len(), 1);
        Ok(project)
    }

    /// The keys of every object in `value`, but those of maps by id.
    fn keys(value: &Value, into: &mut BTreeSet<String>) {
        match value {
            Value::Object(map) => {
                for (key, inner) in map {
                    if !key.chars().all(|ch| ch.is_ascii_digit()) {
                        into.insert(key.clone());
                    }
                    keys(inner, into);
                }
            }
            Value::Array(items) => items.iter().for_each(|item| keys(item, into)),
            _ => {}
        }
    }

    /// A project made of what alpha.29 knows is written as version 1, which alpha.29 opens, with no key it does not
    /// know.
    #[test]
    fn a_project_alpha_29_knows_is_written_for_it() -> Result<(), Box<dyn Error>> {
        let project = known_kinds()?;
        assert_eq!(reader_version(&project), 1);
        let json: Value = serde_json::from_str(&to_json(&project)?)?;
        assert_eq!(json["version"], 1);
        assert_eq!(from_json(&json.to_string())?, project);
        let mut found = BTreeSet::new();
        keys(&json, &mut found);
        let words: BTreeSet<String> = known(1)
            .iter()
            .filter_map(|name| {
                let name = name.split(" [").next()?;
                let tail = match name.split_once('.') {
                    Some((_, field)) => field,
                    None => name.rsplit("::").next()?,
                };
                Some(tail.split([':', '(']).next()?.trim().to_owned())
            })
            .chain(ENVELOPE.map(str::to_owned))
            .chain(ENVELOPE_DROPPED_HARMLESSLY.map(str::to_owned))
            .chain(
                NEWER
                    .iter()
                    .filter(|newer| !newer.name.contains(['.', ':']))
                    .map(|newer| newer.name.to_owned()),
            )
            .collect();
        let strange: Vec<&String> = found.difference(&words).collect();
        assert!(strange.is_empty(), "{strange:?}");
        Ok(())
    }

    /// M6.1256: the audio and subtitle of an end action or an override make a project version 2 (alpha.29 would drop
    /// them), each read back as it was; without them it stays version 1, and a file without them reads them as no
    /// change.
    #[test]
    fn the_streams_of_end_actions_and_overrides_need_schema_2() -> Result<(), Box<dyn Error>> {
        use crate::{LinkStreams, SubtitleDefault};
        let mut base = known_kinds()?;
        let list = base.add_chapter_playlist(TimelineId(1), None)?;
        assert_eq!(reader_version(&base), 1);
        let json: Value = serde_json::from_str(&to_json(&base)?)?;
        assert_eq!(json["version"], 1);
        let read = from_json(&json.to_string())?;
        assert!(read.timelines.values().all(|timeline| {
            timeline.end_action_streams.is_no_change() && timeline.override_streams.is_no_change()
        }));
        let streams = LinkStreams {
            audio: Some(3),
            subtitle: SubtitleDefault::Stream(2),
        };
        let sets: [(&str, fn(&mut Project, LinkStreams, u64)); 9] = [
            ("Timeline.endActionStreams", |project, streams, _| {
                for timeline in project.timelines.values_mut() {
                    timeline.end_action_streams = streams;
                }
            }),
            ("Timeline.overrideStreams", |project, streams, _| {
                for timeline in project.timelines.values_mut() {
                    timeline.override_streams = streams;
                }
            }),
            ("Slideshow.endActionStreams", |project, streams, _| {
                for show in project.slideshows.values_mut() {
                    show.end_action_streams = streams;
                }
            }),
            ("Slideshow.overrideStreams", |project, streams, _| {
                for show in project.slideshows.values_mut() {
                    show.override_streams = streams;
                }
            }),
            ("Playlist.endActionStreams", |project, streams, _| {
                for list in project.playlists.values_mut() {
                    list.end_action_streams = streams;
                }
            }),
            (
                "ChapterPlaylist.endActionStreams",
                |project, streams, id| {
                    if let Some(list) = project.chapter_playlists.get_mut(&id) {
                        list.end_action_streams = streams;
                    }
                },
            ),
            ("ChapterPlaylist.overrideStreams", |project, streams, id| {
                if let Some(list) = project.chapter_playlists.get_mut(&id) {
                    list.override_streams = streams;
                }
            }),
            ("Menu.endActionStreams", |project, streams, _| {
                for menu in project.menus.values_mut() {
                    menu.end_action_streams = streams;
                }
            }),
            ("Menu.overrideStreams", |project, streams, _| {
                for menu in project.menus.values_mut() {
                    menu.override_streams = streams;
                }
            }),
        ];
        for (name, set) in sets {
            let mut project = base.clone();
            set(&mut project, streams, list);
            assert_eq!(reader_version(&project), 2, "{name}");
            let used: Vec<&str> = NEWER
                .iter()
                .filter(|newer| (newer.used)(&project))
                .map(|newer| newer.name)
                .collect();
            assert!(
                used.iter().any(|used| used.starts_with(name)),
                "{name}: {used:?}"
            );
            let json: Value = serde_json::from_str(&to_json(&project)?)?;
            assert_eq!(json["version"], 2, "{name}");
            assert_eq!(from_json(&json.to_string())?, project, "{name}");
        }
        // As the file has them: the numbers alone, no change left out.
        let mut project = base.clone();
        if let Some(timeline) = project.timelines.get_mut(&TimelineId(1)) {
            timeline.end_action_streams = streams;
            timeline.override_streams = LinkStreams {
                audio: None,
                subtitle: SubtitleDefault::Off,
            };
        }
        let json: Value = serde_json::from_str(&to_json(&project)?)?;
        let timeline = &json["project"]["timelines"]["1"];
        assert_eq!(
            timeline["endActionStreams"],
            serde_json::json!({ "audio": 3, "subtitle": { "stream": 2 } })
        );
        assert_eq!(
            timeline["overrideStreams"],
            serde_json::json!({ "subtitle": "off" })
        );
        Ok(())
    }

    /// M6.1262: the audio and subtitle of a button's override, the disc's override, the Title button, a Menu Remote and
    /// a playlist's items make a project version 2 as well, each read back as it was. A playlist's items keep theirs
    /// beside them as they are added, moved and removed, and as their timeline goes; without any the file has none.
    #[test]
    fn the_streams_of_the_other_links_need_schema_2() -> Result<(), Box<dyn Error>> {
        use crate::{LinkStreams, PlaylistItem, SubtitleDefault};
        let base = known_kinds()?;
        assert_eq!(reader_version(&base), 1);
        let streams = LinkStreams {
            audio: Some(3),
            subtitle: SubtitleDefault::Off,
        };
        let sets: [(&str, fn(&mut Project, LinkStreams)); 6] = [
            ("Button.overrideStreams", |project, streams| {
                for menu in project.menus.values_mut() {
                    for button in &mut menu.buttons {
                        button.override_link = Some(Link::Stop);
                        button.override_streams = streams;
                    }
                }
            }),
            (
                "DiscSettings.firstPlayOverrideStreams",
                |project, streams| {
                    project.settings.first_play_override = Some(Link::Stop);
                    project.settings.first_play_override_streams = streams;
                },
            ),
            ("DiscSettings.titleRemoteStreams", |project, streams| {
                project.settings.title_remote_streams = streams;
            }),
            ("Timeline.menuRemoteStreams", |project, streams| {
                for timeline in project.timelines.values_mut() {
                    timeline.menu_remote_streams = streams;
                }
            }),
            ("Slideshow.menuRemoteStreams", |project, streams| {
                for show in project.slideshows.values_mut() {
                    show.menu_remote_streams = streams;
                }
            }),
            ("Playlist.itemStreams", |project, streams| {
                for list in project.playlists.values_mut() {
                    list.set_item_streams(1, streams);
                }
            }),
        ];
        for (name, set) in sets {
            let mut project = base.clone();
            set(&mut project, streams);
            assert_eq!(reader_version(&project), 2, "{name}");
            let used: Vec<&str> = NEWER
                .iter()
                .filter(|newer| (newer.used)(&project))
                .map(|newer| newer.name)
                .collect();
            assert!(
                used.iter().any(|used| used.starts_with(name)),
                "{name}: {used:?}"
            );
            assert!(used.contains(&"LinkStreams"), "{name}: {used:?}");
            let json: Value = serde_json::from_str(&to_json(&project)?)?;
            assert_eq!(json["version"], 2, "{name}");
            assert_eq!(from_json(&json.to_string())?, project, "{name}");
        }
        // The playlist [timeline 1, slideshow 6]: the slideshow selects audio 3, subtitles off. The file has an entry
        // for each item up to the last that selects something.
        let mut project = base.clone();
        let list = project.playlists.get_mut(&7).ok_or("playlist")?;
        list.set_item_streams(1, streams);
        let json: Value = serde_json::from_str(&to_json(&project)?)?;
        assert_eq!(
            json["project"]["playlists"]["7"]["itemStreams"],
            serde_json::json!([{}, { "audio": 3, "subtitle": "off" }])
        );
        // Added in front, moved and removed, the slideshow keeps its numbers.
        let two = LinkStreams {
            audio: Some(2),
            subtitle: SubtitleDefault::Stream(1),
        };
        let at = project.add_playlist_entry_with(
            7,
            PlaylistItem::Timeline(TimelineId(1)),
            Some(0),
            two,
        )?;
        assert_eq!(at, 0);
        let list = project.playlists.get(&7).ok_or("playlist")?;
        assert_eq!(
            (0..4)
                .map(|index| list.item_streams_of(index))
                .collect::<Vec<_>>(),
            vec![two, LinkStreams::default(), streams, LinkStreams::default()]
        );
        project.move_playlist_item(7, 2, 0)?;
        let list = project.playlists.get(&7).ok_or("playlist")?;
        assert_eq!(list.items.first(), Some(&PlaylistItem::Slideshow(6)));
        assert_eq!(list.item_streams_of(0), streams);
        assert_eq!(list.item_streams_of(1), two);
        project.remove_playlist_item(7, 1)?;
        let list = project.playlists.get(&7).ok_or("playlist")?;
        assert_eq!(
            list.items,
            vec![
                PlaylistItem::Slideshow(6),
                PlaylistItem::Timeline(TimelineId(1))
            ]
        );
        assert_eq!(list.item_streams, vec![streams]);
        // The timeline goes, and the slideshow keeps its numbers; when it goes too, there are none left.
        project.remove_timeline(TimelineId(1))?;
        let list = project.playlists.get(&7).ok_or("playlist")?;
        assert_eq!(list.items, vec![PlaylistItem::Slideshow(6)]);
        assert_eq!(list.item_streams_of(0), streams);
        project.remove_slideshow(6)?;
        let list = project.playlists.get(&7).ok_or("playlist")?;
        assert!(list.items.is_empty() && list.item_streams.is_empty());
        // A file with more entries than items reads them as it may: the items past them select nothing.
        let mut json: Value = serde_json::from_str(&to_json(&base)?)?;
        json["project"]["playlists"]["7"]["itemStreams"] =
            serde_json::json!([{ "audio": 1 }, {}, { "audio": 4 }]);
        let read = from_json(&json.to_string())?;
        let list = read.playlists.get(&7).ok_or("playlist")?;
        assert_eq!(list.item_streams_of(0).audio, Some(1));
        assert_eq!(list.item_streams_of(2), LinkStreams::default());
        Ok(())
    }

    /// A project that holds something of the list is written as the newest version that keeps what it holds, and one
    /// without stays version 1.
    #[test]
    fn a_project_with_something_newer_gets_the_version_that_keeps_it() -> Result<(), Box<dyn Error>>
    {
        let newer = [
            Newer {
                name: "DiscSettings.bdRequireFlacLpcm: bool",
                version: 2,
                used: |project| project.settings.bd_require_flac_lpcm,
            },
            Newer {
                name: "Slideshow.overrideLink: Option<Link>",
                version: 3,
                used: |project| {
                    project
                        .slideshows
                        .values()
                        .any(|show| show.override_link.is_some())
                },
            },
        ];
        let mut project = known_kinds()?;
        assert_eq!(version_for(&project, &newer), 3);
        if let Some(show) = project.slideshows.get_mut(&6) {
            show.override_link = None;
        }
        assert_eq!(version_for(&project, &newer), 2);
        project.settings.bd_require_flac_lpcm = false;
        assert_eq!(version_for(&project, &newer), 1);
        assert_eq!(version_for(&project, &[]), 1);
        Ok(())
    }

    /// M6.1266: a link to an entry of a chapter playlist, from anywhere a link is, makes a project version 2 (alpha.29
    /// would refuse the file) and is read back as it was; a link to the whole list stays version 1.
    #[test]
    fn a_link_to_a_chapter_playlist_entry_needs_schema_2() -> Result<(), Box<dyn Error>> {
        let mut project = known_kinds()?;
        let list = project.add_chapter_playlist(TimelineId(1), None)?;
        let _ = project.add_chapter_playlist_entry(list, 1, None)?;
        let _ = project.add_chapter_playlist_entry(list, 0, None)?;
        let whole = Link::chapter_playlist(list);
        let entry = Link::ChapterPlaylist {
            id: list,
            entry: Some(1),
        };
        project.settings.first_play = whole.clone();
        assert_eq!(reader_version(&project), 1);
        let places: [fn(&mut Project, Link); 3] = [
            |project, link| project.settings.first_play = link,
            |project, link| {
                for menu in project.menus.values_mut() {
                    for button in &mut menu.buttons {
                        button.override_link = Some(link.clone());
                    }
                }
            },
            |project, link| {
                for list in project.chapter_playlists.values_mut() {
                    list.end_action = link.clone();
                }
            },
        ];
        for place in places {
            let mut changed = project.clone();
            place(&mut changed, entry.clone());
            assert_eq!(reader_version(&changed), 2);
            let json = to_json(&changed)?;
            let value: Value = serde_json::from_str(&json)?;
            assert_eq!(value["version"], 2);
            assert!(json.contains("\"entry\": 1"), "{json}");
            assert_eq!(from_json(&json)?, changed);
            place(&mut changed, whole.clone());
            assert_eq!(reader_version(&changed), 1);
        }
        Ok(())
    }

    /// M6.1274: a playlist's item that plays a timeline from a chapter, or a chapter playlist from an entry, makes a
    /// project version 2 (alpha.29 would drop the chapter or the entry and play the whole title) and is read back as it
    /// was; one from the timeline's first chapter is the whole timeline, version 1.
    #[test]
    fn a_playlist_item_from_a_chapter_or_an_entry_needs_schema_2() -> Result<(), Box<dyn Error>> {
        use crate::PlaylistItem;
        let mut project = known_kinds()?;
        let list = project.add_chapter_playlist(TimelineId(1), None)?;
        let _ = project.add_chapter_playlist_entry(list, 1, None)?;
        project.add_playlist_entry(7, PlaylistItem::timeline_chapter(TimelineId(1), 0), None)?;
        assert_eq!(reader_version(&project), 1);
        for (item, name) in [
            (
                PlaylistItem::TimelineChapter {
                    id: TimelineId(1),
                    chapter: 1,
                },
                "PlaylistItem::timelineChapter",
            ),
            (
                PlaylistItem::ChapterPlaylistEntry { id: list, entry: 0 },
                "PlaylistItem::chapterPlaylistEntry",
            ),
        ] {
            let mut changed = project.clone();
            changed.add_playlist_entry(7, item, Some(0))?;
            assert_eq!(reader_version(&changed), 2, "{name}");
            let used: Vec<&str> = NEWER
                .iter()
                .filter(|newer| (newer.used)(&changed))
                .map(|newer| newer.name)
                .collect();
            assert!(used.contains(&name), "{used:?}");
            let json: Value = serde_json::from_str(&to_json(&changed)?)?;
            assert_eq!(json["version"], 2);
            assert_eq!(from_json(&json.to_string())?, changed);
        }
        Ok(())
    }

    /// M6.1306: a subtitle with its own text frame (one added in the Monitor) makes the project version 3 (alpha.30 would
    /// drop the frame and set the subtitle lower) and is read back so; subtitles without one stay as they were.
    #[test]
    fn a_subtitle_with_its_own_frame_needs_schema_3() -> Result<(), Box<dyn Error>> {
        use crate::{CueLook, SubtitleCue, Tick};
        let mut project = known_kinds()?;
        let cue = |look: CueLook| SubtitleCue {
            start: Tick(0),
            end: Tick(254_016_000_000),
            text: "Hello".to_owned(),
            look,
            image: None,
        };
        let asset = project.assets.get_mut(&AssetId(2)).ok_or("asset")?;
        asset.cues = Some(vec![cue(CueLook::default())]);
        assert_eq!(reader_version(&project), 1);
        let mut framed = project.clone();
        let asset = framed.assets.get_mut(&AssetId(2)).ok_or("asset")?;
        asset.cues = Some(vec![cue(CueLook::added())]);
        assert_eq!(reader_version(&framed), 3);
        let json = to_json(&framed)?;
        let value: Value = serde_json::from_str(&json)?;
        assert_eq!(value["version"], 3);
        assert!(json.contains("\"frame\": ["), "{json}");
        assert_eq!(from_json(&json)?, framed);
        Ok(())
    }

    /// M6.1702: a lock set on a layer of a PSD menu (locked or unlocked in the Layers panel) makes the project version 4
    /// (alpha.31 would drop it) and is read back so; set back as the PSD has it, it is gone and the project is written
    /// byte for byte as before. From a file, an entry that does not read (a layer id past `u32`, a negative one, another
    /// shape) is dropped and the file opens, all but the last of one layer too, past `MAX_PSD_LAYER_LOCKS` as well.
    #[test]
    fn a_layer_lock_needs_schema_4() -> Result<(), Box<dyn Error>> {
        use crate::{MAX_PSD_LAYER_LOCKS, PsdLayerLock};
        let project = known_kinds()?;
        let before = to_json(&project)?;
        let version = serde_json::from_str::<Value>(&before)?["version"].clone();
        assert!(
            version.as_u64().is_some_and(|version| version < 4),
            "{version}"
        );
        let mut locked = project.clone();
        let menu = locked.menus.get_mut(&MenuId(3)).ok_or("menu")?;
        menu.set_psd_layer_lock(5, true, Some(false));
        menu.set_psd_layer_lock(7, false, Some(true));
        menu.set_psd_layer_lock(9, true, None);
        assert_eq!(menu.psd_layer_lock(5), Some(true));
        assert_eq!(menu.psd_layer_lock(7), Some(false));
        assert_eq!(menu.psd_layer_lock(8), None);
        assert_eq!(reader_version(&locked), 4);
        let json = to_json(&locked)?;
        let value: Value = serde_json::from_str(&json)?;
        assert_eq!(value["version"], 4);
        assert!(json.contains("\"psdLayerLocks\": ["), "{json}");
        assert_eq!(from_json(&json)?, locked);
        // Set back as the PSD has them: as before, to the byte.
        let menu = locked.menus.get_mut(&MenuId(3)).ok_or("menu")?;
        menu.set_psd_layer_lock(5, false, Some(false));
        menu.set_psd_layer_lock(7, true, Some(true));
        menu.set_psd_layer_lock(9, false, Some(false));
        assert!(menu.psd_layer_locks.is_empty());
        assert_eq!(to_json(&locked)?, before);
        // What does not read is dropped.
        let mut odd: Value = serde_json::from_str(&json)?;
        let mut entries = vec![
            serde_json::json!({ "layer": 1_u64 << 40, "locked": true }),
            serde_json::json!({ "layer": -3, "locked": true }),
            serde_json::json!({ "layer": 4, "locked": "yes" }),
            serde_json::json!({ "layer": 6 }),
            serde_json::json!("lock"),
            serde_json::json!(12),
            serde_json::json!({ "layer": 5, "locked": false }),
            serde_json::json!({ "layer": 5, "locked": true }),
            serde_json::json!({ "layer": 11, "locked": true, "more": 1 }),
        ];
        let many = u32::try_from(MAX_PSD_LAYER_LOCKS)?;
        entries.extend(
            (100..100 + many + 5)
                .map(|layer| serde_json::json!({ "layer": layer, "locked": true })),
        );
        odd["project"]["menus"]["3"]["psdLayerLocks"] = Value::from(entries);
        let read = from_json(&odd.to_string())?;
        let locks = &read.menus.get(&MenuId(3)).ok_or("menu")?.psd_layer_locks;
        assert_eq!(locks.len(), MAX_PSD_LAYER_LOCKS);
        assert_eq!(
            locks.get(..3),
            Some(
                &[
                    PsdLayerLock {
                        layer: 5,
                        locked: true
                    },
                    PsdLayerLock {
                        layer: 11,
                        locked: true
                    },
                    PsdLayerLock {
                        layer: 100,
                        locked: true
                    },
                ][..]
            )
        );
        Ok(())
    }

    /// M6.1310: a chapter's end action (and its override) and a main timeline other than the first make the project
    /// version 3 (alpha.30 would drop them: play the chapter on, number a DVD's titles as before) and are read back so;
    /// the first timeline as the main one is not written.
    #[test]
    fn a_chapters_end_action_and_a_main_timeline_need_schema_3() -> Result<(), Box<dyn Error>> {
        let project = known_kinds()?;
        assert_eq!(reader_version(&project), 1);
        let mut ending = project.clone();
        let chapter = ending
            .timelines
            .get_mut(&TimelineId(1))
            .and_then(|timeline| timeline.chapters.first_mut())
            .ok_or("chapter")?;
        chapter.end_action = Link::Menu {
            id: MenuId(3),
            button: None,
        };
        chapter.override_link = Some(Link::Stop);
        assert_eq!(reader_version(&ending), 3);
        let json = to_json(&ending)?;
        let value: Value = serde_json::from_str(&json)?;
        assert_eq!(value["version"], 3);
        let written = &value["project"]["timelines"]["1"]["chapters"][0];
        assert!(written["endAction"].is_object(), "{json}");
        assert!(written["overrideLink"].is_string(), "{json}");
        assert_eq!(from_json(&json)?, ending);

        let mut first = project.clone();
        first.set_main_timeline(&Link::Timeline {
            id: TimelineId(1),
            chapter: 1,
        })?;
        assert_eq!(first.settings.main_timeline, Link::NotSet);
        assert_eq!(reader_version(&first), 1);
        let mut main = project;
        let second = main.add_timeline(AssetId(1), None)?;
        main.set_main_timeline(&Link::Timeline {
            id: second,
            chapter: 0,
        })?;
        assert_eq!(reader_version(&main), 3);
        let json = to_json(&main)?;
        assert!(json.contains("\"mainTimeline\""), "{json}");
        assert_eq!(from_json(&json)?, main);
        Ok(())
    }

    /// M6.1505: the layers deleted from a PSD menu with the Direct Selection tool make the project version 3 (alpha.30
    /// would draw them again) and are read back so, each once; a menu without one keeps version 1.
    #[test]
    fn a_deleted_psd_layer_needs_schema_3() -> Result<(), Box<dyn Error>> {
        let mut project = known_kinds()?;
        assert_eq!(reader_version(&project), 1);
        let json = to_json(&project)?;
        assert!(!json.contains("deletedPsdLayers"), "{json}");
        let menu = project.menus.get_mut(&MenuId(3)).ok_or("menu")?;
        menu.delete_psd_layer(7);
        menu.delete_psd_layer(7);
        assert!(menu.psd_layer_deleted(7) && !menu.psd_layer_deleted(8));
        assert_eq!(menu.deleted_psd_layers, [7]);
        assert_eq!(reader_version(&project), 3);
        let json = to_json(&project)?;
        let value: Value = serde_json::from_str(&json)?;
        assert_eq!(value["version"], 3);
        assert_eq!(
            value["project"]["menus"]["3"]["deletedPsdLayers"],
            serde_json::json!([7])
        );
        assert_eq!(from_json(&json)?, project);
        Ok(())
    }

    /// M6.1523: the layers of a PSD menu made buttons make the project version 3 (alpha.30 would draw them as plain layers)
    /// and are read back so; of a file, one whose ids are not three, or whose layer or new ids an earlier one has, is
    /// dropped, and more than [`crate::MAX_PSD_LAYER_SETS`] too. A menu without one keeps version 1.
    #[test]
    fn a_psd_layer_made_a_button_needs_schema_3() -> Result<(), Box<dyn Error>> {
        let mut project = known_kinds()?;
        assert_eq!(reader_version(&project), 1);
        assert!(!to_json(&project)?.contains("psdLayerSets"));
        let set = crate::PsdLayerSet {
            layer: 2,
            set: 12,
            highlight: 13,
            color: [255, 163, 14],
        };
        project
            .menus
            .get_mut(&MenuId(3))
            .ok_or("menu")?
            .psd_layer_sets
            .push(set);
        assert_eq!(reader_version(&project), 3);
        let json = to_json(&project)?;
        let mut value: Value = serde_json::from_str(&json)?;
        assert_eq!(value["version"], 3);
        assert_eq!(
            value["project"]["menus"]["3"]["psdLayerSets"],
            serde_json::json!([{ "layer": 2, "set": 12, "highlight": 13, "color": [255, 163, 14] }])
        );
        assert_eq!(from_json(&json)?, project);

        // Of a file: the first of each id, three that differ, at most 256.
        let entry = |layer: u32, set: u32, highlight: u32| serde_json::json!({ "layer": layer, "set": set, "highlight": highlight, "color": [1, 2, 3] });
        let mut sets = vec![
            entry(2, 12, 13),
            entry(2, 14, 15),
            entry(4, 12, 16),
            entry(5, 5, 17),
            entry(6, 18, 18),
            entry(13, 19, 20),
            entry(7, 21, 22),
        ];
        sets.extend((0..400).map(|n| entry(1000 + n * 3, 1001 + n * 3, 1002 + n * 3)));
        value["project"]["menus"]["3"]["psdLayerSets"] = Value::Array(sets);
        let read = from_json(&serde_json::to_string(&value)?)?;
        let kept = &read.menus.get(&MenuId(3)).ok_or("menu")?.psd_layer_sets;
        assert_eq!(kept.len(), crate::MAX_PSD_LAYER_SETS);
        let layers: Vec<u32> = kept.iter().take(3).map(|set| set.layer).collect();
        assert_eq!(layers, [2, 7, 1000]);
        // A damaged entry is the file's error, as one of any other field (nothing panics).
        value["project"]["menus"]["3"]["psdLayerSets"] = serde_json::json!([{ "layer": -1 }]);
        assert!(from_json(&serde_json::to_string(&value)?).is_err());
        Ok(())
    }

    /// M6.1524: the layers of a PSD menu made replacement layers make the project version 3 (alpha.30 would list and
    /// write them without their `(!)`) and are read back so; of a file, each layer once and at most
    /// [`crate::MAX_PSD_REPLACEMENT_LAYERS`]. A menu without one keeps version 1.
    #[test]
    fn a_psd_layer_made_a_replacement_layer_needs_schema_3() -> Result<(), Box<dyn Error>> {
        let mut project = known_kinds()?;
        assert_eq!(reader_version(&project), 1);
        assert!(!to_json(&project)?.contains("psdReplacementLayers"));
        project
            .menus
            .get_mut(&MenuId(3))
            .ok_or("menu")?
            .psd_replacement_layers = vec![9, 4];
        assert_eq!(reader_version(&project), 3);
        let json = to_json(&project)?;
        let mut value: Value = serde_json::from_str(&json)?;
        assert_eq!(value["version"], 3);
        assert_eq!(
            value["project"]["menus"]["3"]["psdReplacementLayers"],
            serde_json::json!([9, 4])
        );
        assert_eq!(from_json(&json)?, project);

        // Of a file: each layer once, at most 4,096.
        let mut layers = vec![Value::from(9), Value::from(4), Value::from(9)];
        layers.extend((0..5000_u32).map(|n| Value::from(100 + n)));
        value["project"]["menus"]["3"]["psdReplacementLayers"] = Value::Array(layers);
        let read = from_json(&serde_json::to_string(&value)?)?;
        let kept = &read
            .menus
            .get(&MenuId(3))
            .ok_or("menu")?
            .psd_replacement_layers;
        assert_eq!(kept.len(), crate::MAX_PSD_REPLACEMENT_LAYERS);
        assert_eq!(kept[..3], [9, 4, 100]);
        // A damaged entry is the file's error, as one of any other field (nothing panics).
        value["project"]["menus"]["3"]["psdReplacementLayers"] = serde_json::json!([-1]);
        assert!(from_json(&serde_json::to_string(&value)?).is_err());
        value["project"]["menus"]["3"]["psdReplacementLayers"] =
            serde_json::json!([4294967296_u64]);
        assert!(from_json(&serde_json::to_string(&value)?).is_err());
        Ok(())
    }

    /// M6.1331: the places of a PSD menu's layers moved with the Direct Selection tool make the project version 3
    /// (alpha.30 would put the layers back) and are read back so; a place outside reason in a file is dropped, and only
    /// the last of one layer's kept.
    #[test]
    fn a_placed_psd_layer_needs_schema_3() -> Result<(), Box<dyn Error>> {
        use crate::PsdLayerPlace;
        let mut project = known_kinds()?;
        assert_eq!(reader_version(&project), 1);
        let place = PsdLayerPlace {
            layer: 7,
            x: -4,
            y: 20,
            width: 30,
            height: 10,
        };
        let menu = project.menus.get_mut(&MenuId(3)).ok_or("menu")?;
        menu.set_psd_layer_place(place, Some([0, 0, 30, 10]));
        assert_eq!(menu.psd_layer_place(7), Some(place));
        // Put back where the PSD has it: placed no longer.
        menu.set_psd_layer_place(
            PsdLayerPlace {
                x: 0,
                y: 0,
                ..place
            },
            Some([0, 0, 30, 10]),
        );
        assert_eq!(menu.psd_layer_place(7), None);
        menu.set_psd_layer_place(place, Some([0, 0, 30, 10]));
        assert_eq!(reader_version(&project), 3);
        let json = to_json(&project)?;
        let value: Value = serde_json::from_str(&json)?;
        assert_eq!(value["version"], 3);
        assert!(json.contains("\"psdLayerPlaces\""), "{json}");
        assert_eq!(from_json(&json)?, project);

        // Hostile places: too large, too far, empty; the last of a layer's twice.
        let mut value: Value = serde_json::from_str(&json)?;
        value["project"]["menus"]["3"]["psdLayerPlaces"] = serde_json::json!([
            { "layer": 1, "x": 0, "y": 0, "width": 9000, "height": 10 },
            { "layer": 2, "x": 99999, "y": 0, "width": 10, "height": 10 },
            { "layer": 3, "x": 0, "y": 0, "width": 0, "height": 10 },
            { "layer": 4, "x": 1, "y": 1, "width": 5, "height": 5 },
            { "layer": 4, "x": 2, "y": 2, "width": 6, "height": 6 }
        ]);
        let read = from_json(&value.to_string())?;
        let menu = read.menus.get(&MenuId(3)).ok_or("menu")?;
        assert_eq!(
            menu.psd_layer_places,
            [PsdLayerPlace {
                layer: 4,
                x: 2,
                y: 2,
                width: 6,
                height: 6
            }]
        );
        Ok(())
    }

    /// M6.1345: a menu's text, or a button's text, drawn as wide as Encore draws one (a frame scale of its own) makes
    /// the project version 3 (alpha.30 would draw it as narrow as before) and is read back so, within reason; a button
    /// without a text of its own keeps version 1 with it.
    #[test]
    fn a_text_s_frame_scale_needs_schema_3() -> Result<(), Box<dyn Error>> {
        let mut project = known_kinds()?;
        let menu = project.menus.get_mut(&MenuId(3)).ok_or("menu")?;
        let button = menu.buttons.first_mut().ok_or("button")?;
        button.label_frame_scale = Some(9_141);
        button.label.clear();
        assert_eq!(reader_version(&project), 1);
        let menu = project.menus.get_mut(&MenuId(3)).ok_or("menu")?;
        let button = menu.buttons.first_mut().ok_or("button")?;
        button.label = "Play".to_owned();
        assert_eq!(reader_version(&project), 3);
        let json = to_json(&project)?;
        let value: Value = serde_json::from_str(&json)?;
        assert_eq!(value["version"], 3);
        assert_eq!(
            value["project"]["menus"]["3"]["buttons"][0]["labelFrameScale"],
            9_141
        );
        assert_eq!(from_json(&json)?, project);

        let menu = project.menus.get_mut(&MenuId(3)).ok_or("menu")?;
        menu.buttons.first_mut().ok_or("button")?.label_frame_scale = None;
        assert_eq!(reader_version(&project), 1);
        let menu = project.menus.get_mut(&MenuId(3)).ok_or("menu")?;
        menu.texts.first_mut().ok_or("text")?.frame_scale = Some(6_855);
        assert_eq!(reader_version(&project), 3);
        let json = to_json(&project)?;
        let value: Value = serde_json::from_str(&json)?;
        assert_eq!(value["version"], 3);
        assert_eq!(
            value["project"]["menus"]["3"]["texts"][0]["frameScale"],
            6_855
        );
        assert_eq!(from_json(&json)?, project);

        // Hostile scales are read within reason.
        let mut value = value;
        value["project"]["menus"]["3"]["texts"][0]["frameScale"] = serde_json::json!(0);
        value["project"]["menus"]["3"]["buttons"][0]["labelFrameScale"] = serde_json::json!(65_535);
        let read = from_json(&value.to_string())?;
        let menu = read.menus.get(&MenuId(3)).ok_or("menu")?;
        assert_eq!(
            menu.texts.first().and_then(|text| text.frame_scale),
            Some(crate::MIN_FRAME_SCALE)
        );
        assert_eq!(
            menu.buttons
                .first()
                .and_then(|button| button.label_frame_scale),
            Some(crate::MAX_FRAME_SCALE)
        );
        Ok(())
    }

    /// M6.1357: an audio track whose every clip was taken off (Encore keeps it, empty) makes the project version 3
    /// (alpha.30 would take it for a track of a missing sound file) and is read back so; a track with a clip keeps version
    /// 1.
    #[test]
    fn an_empty_audio_track_needs_schema_3() -> Result<(), Box<dyn Error>> {
        let mut project = known_kinds()?;
        let timeline = project
            .timelines
            .get_mut(&TimelineId(1))
            .ok_or("timeline")?;
        timeline.audio.push(crate::AudioTrack::of(AssetId(1)));
        assert_eq!(reader_version(&project), 1);
        let track = project
            .timelines
            .get_mut(&TimelineId(1))
            .and_then(|timeline| timeline.audio.first_mut())
            .ok_or("track")?;
        track.language = "ja".to_owned();
        assert!(track.remove_clip(0));
        assert!(track.is_empty() && track.clips().is_empty() && track.assets().next().is_none());
        assert!(!track.remove_clip(0));
        assert_eq!(reader_version(&project), 3);
        let used: Vec<&str> = NEWER
            .iter()
            .filter(|newer| (newer.used)(&project))
            .map(|newer| newer.name)
            .collect();
        assert_eq!(used, ["AudioTrack.asset: AssetId"]);
        let json = to_json(&project)?;
        let value: Value = serde_json::from_str(&json)?;
        assert_eq!(value["version"], 3);
        assert_eq!(
            value["project"]["timelines"]["1"]["audio"][0],
            serde_json::json!({ "asset": 0, "language": "ja" })
        );
        let read = from_json(&json)?;
        assert_eq!(read, project);
        // A clip put on it is its first.
        let mut read = read;
        let track = read
            .timelines
            .get_mut(&TimelineId(1))
            .and_then(|timeline| timeline.audio.first_mut())
            .ok_or("track")?;
        let clip = crate::AudioTrack::of(AssetId(1)).first_clip();
        assert_eq!(track.add_clip(clip), 0);
        assert_eq!(track.clips().len(), 1);
        assert_eq!(reader_version(&read), 1);
        Ok(())
    }

    /// M6.1605: the black a timeline keeps after its last clip makes the project version 3 (alpha.30 would end the title with
    /// the file) and is read back so; none is not written, and the project stays version 1.
    #[test]
    fn black_kept_after_the_last_clip_needs_schema_3() -> Result<(), Box<dyn Error>> {
        let mut project = known_kinds()?;
        assert_eq!(reader_version(&project), 1);
        let value: Value = serde_json::from_str(&to_json(&project)?)?;
        assert!(value["project"]["timelines"]["1"].get("endGap").is_none());
        project
            .timelines
            .get_mut(&TimelineId(1))
            .ok_or("timeline")?
            .end_gap = 45;
        assert_eq!(reader_version(&project), 3);
        let used: Vec<&str> = NEWER
            .iter()
            .filter(|newer| (newer.used)(&project))
            .map(|newer| newer.name)
            .collect();
        assert_eq!(used, ["Timeline.endGap: u32"]);
        let json = to_json(&project)?;
        let value: Value = serde_json::from_str(&json)?;
        assert_eq!(value["version"], 3);
        assert_eq!(value["project"]["timelines"]["1"]["endGap"], 45);
        assert_eq!(from_json(&json)?, project);
        Ok(())
    }

    /// M6.1619: the black an audio clip keeps after its sound (the first clip's, and a later one's) makes the project version
    /// 3, as the timeline's does (alpha.30 would end the title with the sound), and is read back so; none is not written.
    #[test]
    fn black_kept_after_a_sound_needs_schema_3() -> Result<(), Box<dyn Error>> {
        let mut project = known_kinds()?;
        let timeline = project
            .timelines
            .get_mut(&TimelineId(1))
            .ok_or("timeline")?;
        timeline.audio = vec![crate::AudioTrack::of(AssetId(1))];
        assert_eq!(reader_version(&project), 1);
        let value: Value = serde_json::from_str(&to_json(&project)?)?;
        assert!(
            value["project"]["timelines"]["1"]["audio"][0]
                .get("endGap")
                .is_none()
        );
        for later in [false, true] {
            let track = project
                .timelines
                .get_mut(&TimelineId(1))
                .and_then(|timeline| timeline.audio.first_mut())
                .ok_or("track")?;
            if later {
                track.end_gap = 0;
                let clip = crate::AudioClip {
                    start: 90,
                    end_gap: 45,
                    ..track.first_clip()
                };
                let _ = track.add_clip(clip);
            } else {
                track.end_gap = 45;
            }
            assert_eq!(reader_version(&project), 3, "later {later}");
            let used: Vec<&str> = NEWER
                .iter()
                .filter(|newer| (newer.used)(&project))
                .map(|newer| newer.name)
                .collect();
            let named = if later {
                "AudioClip.endGap: u32"
            } else {
                "AudioTrack.endGap: u32"
            };
            assert_eq!(used, [named], "later {later}");
            let json = to_json(&project)?;
            let value: Value = serde_json::from_str(&json)?;
            assert_eq!(value["version"], 3);
            let track = &value["project"]["timelines"]["1"]["audio"][0];
            let kept = if later {
                &track["more"][0]["endGap"]
            } else {
                &track["endGap"]
            };
            assert_eq!(*kept, 45, "later {later}");
            assert_eq!(from_json(&json)?, project, "later {later}");
        }
        Ok(())
    }

    /// M6.1600: a track whose first clip is of no file while it has clips after it (a video joined behind a track left
    /// empty made one) is read with the next as its first, its language and stream kept; the others are read as they
    /// are.
    #[test]
    fn a_track_with_a_first_clip_of_no_file_is_read_with_the_next_first()
    -> Result<(), Box<dyn Error>> {
        let mut project = known_kinds()?;
        let clip = |asset: u64, start: u32| crate::AudioClip {
            asset: AssetId(asset),
            start,
            trim_start: 3,
            trim_end: Some(40),
            end_gap: 0,
        };
        let timeline = project
            .timelines
            .get_mut(&TimelineId(1))
            .ok_or("timeline")?;
        let mut broken = crate::AudioTrack::empty();
        broken.language = "ja".to_owned();
        broken.stream = 1;
        broken.more = vec![clip(1, 60), clip(1, 20)];
        let mut empty = crate::AudioTrack::empty();
        empty.language = "en".to_owned();
        let whole = crate::AudioTrack::of(AssetId(1));
        timeline.audio = vec![broken, empty.clone(), whole.clone()];
        let read = from_json(&to_json(&project)?)?;
        let tracks = &read.timelines.get(&TimelineId(1)).ok_or("timeline")?.audio;
        let first = tracks.first().ok_or("track")?;
        let clips: Vec<crate::AudioClip> =
            first.clips().into_iter().map(|(_, clip)| clip).collect();
        assert_eq!(clips, [clip(1, 20), clip(1, 60)]);
        assert_eq!((first.language.as_str(), first.stream), ("ja", 1));
        assert_eq!(tracks.get(1..), Some(&[empty, whole][..]));
        Ok(())
    }

    /// M6.1320: a project's Timeline Default colour set other than DiscCraft's makes it version 3 (alpha.30 would drop
    /// it: the timelines on it would show DiscCraft's colours) and is read back so; DiscCraft's colours are not written.
    #[test]
    fn a_timeline_default_color_set_needs_schema_3() -> Result<(), Box<dyn Error>> {
        let mut project = known_kinds()?;
        project.set_timeline_default_colors(Some(crate::SubtitleColorSet::default()))?;
        assert_eq!(project.timeline_default_color_set, None);
        assert_eq!(reader_version(&project), 1);
        let mut red = crate::SubtitleColorSet::default();
        if let Some(group) = red.groups.first_mut() {
            group.fill.rgb = [255, 0, 0];
        }
        project.set_timeline_default_colors(Some(red))?;
        assert_eq!(reader_version(&project), 3);
        let json = to_json(&project)?;
        let value: Value = serde_json::from_str(&json)?;
        assert_eq!(value["version"], 3);
        assert!(
            value["project"]["timelineDefaultColorSet"].is_object(),
            "{json}"
        );
        let read = from_json(&json)?;
        assert_eq!(read, project);
        assert_eq!(read.timeline_subtitle_colors(TimelineId(1)), red);
        Ok(())
    }

    /// M6.1332: an asset's own field order for either disc makes the project version 3 (alpha.30 would drop it and make
    /// the fields in the source's order) and is read back so.
    #[test]
    fn an_assets_own_field_order_needs_schema_3() -> Result<(), Box<dyn Error>> {
        let base = known_kinds()?;
        assert_eq!(reader_version(&base), 1);
        for order in crate::FieldOrder::ALL {
            for bluray in [false, true] {
                let mut project = base.clone();
                let asset = project.assets.get_mut(&AssetId(1)).ok_or("asset")?;
                if bluray {
                    asset.bluray_field_order = Some(order);
                } else {
                    asset.transcode_field_order = Some(order);
                }
                assert_eq!(reader_version(&project), 3, "{order:?} {bluray}");
                let json = to_json(&project)?;
                let value: Value = serde_json::from_str(&json)?;
                let key = if bluray {
                    "blurayFieldOrder"
                } else {
                    "transcodeFieldOrder"
                };
                assert_eq!(value["project"]["assets"]["1"][key], order.id(), "{json}");
                assert_eq!(from_json(&json)?, project);
            }
        }
        Ok(())
    }

    /// M6.1340: an asset's own M Frames of 2 to 8 for a DVD makes the project version 3 (alpha.30 would drop it and
    /// transcode with DiscCraft's GOP, as its M of 2 and 3 since M6.1322) and is read back so.
    #[test]
    fn an_assets_own_m_frames_need_schema_3() -> Result<(), Box<dyn Error>> {
        let base = known_kinds()?;
        assert_eq!(reader_version(&base), 1);
        for m in crate::GOP_M_FRAMES {
            let mut project = base.clone();
            let asset = project.assets.get_mut(&AssetId(1)).ok_or("asset")?;
            asset.transcode_kbps = Some(6_000);
            asset.transcode_gop_m = Some(m);
            assert_eq!(reader_version(&project), 3, "{m}");
            let json = to_json(&project)?;
            let value: Value = serde_json::from_str(&json)?;
            assert_eq!(
                value["project"]["assets"]["1"]["transcodeGopM"], m,
                "{json}"
            );
            assert_eq!(from_json(&json)?, project);
        }
        Ok(())
    }

    /// M6.1380: a program stream's or a QuickTime movie's video imported since, whose sound plays on after its pictures,
    /// makes the project version 3 (alpha.30 would drop the mark and end the sound with the pictures) and is read back
    /// so.
    #[test]
    fn a_video_whose_sound_plays_on_needs_schema_3() -> Result<(), Box<dyn Error>> {
        let mut project = known_kinds()?;
        assert_eq!(reader_version(&project), 1);
        let asset = project.assets.get_mut(&AssetId(1)).ok_or("asset")?;
        asset.sound_past_pictures = true;
        assert_eq!(reader_version(&project), 3);
        let json = to_json(&project)?;
        let value: Value = serde_json::from_str(&json)?;
        assert_eq!(
            value["project"]["assets"]["1"]["soundPastPictures"], true,
            "{json}"
        );
        assert_eq!(from_json(&json)?, project);
        Ok(())
    }

    /// M6.1456: a recording imported since whose sound that moved is heard as one makes the project version 3 (alpha.30
    /// would drop the mark, and the one track would be silent after the move) and is read back so.
    #[test]
    fn a_recording_whose_moved_sound_is_one_needs_schema_3() -> Result<(), Box<dyn Error>> {
        let mut project = known_kinds()?;
        assert_eq!(reader_version(&project), 1);
        let asset = project.assets.get_mut(&AssetId(1)).ok_or("asset")?;
        asset.joins_moved_sound = true;
        assert_eq!(reader_version(&project), 3);
        let json = to_json(&project)?;
        let value: Value = serde_json::from_str(&json)?;
        assert_eq!(
            value["project"]["assets"]["1"]["joinsMovedSound"], true,
            "{json}"
        );
        assert_eq!(from_json(&json)?, project);
        Ok(())
    }

    /// M6.1469: a guide above or left of a menu's picture (Encore keeps one dropped on the viewer's ground there) needs
    /// schema 3, as alpha.30 would put it on the edge; one past the picture does not (alpha.30 reads its position).
    #[test]
    fn a_menu_with_a_guide_above_its_picture_needs_schema_3() -> Result<(), Box<dyn Error>> {
        use crate::menu::{Guide, GuideOrientation};
        let mut project = known_kinds()?;
        let menu = project.menus.get_mut(&MenuId(3)).ok_or("menu")?;
        menu.guides = vec![Guide::at(GuideOrientation::Horizontal, 600)];
        assert_eq!(reader_version(&project), 1);
        let json = to_json(&project)?;
        assert!(!json.contains("\"before\""), "{json}");
        let menu = project.menus.get_mut(&MenuId(3)).ok_or("menu")?;
        menu.guides.push(Guide::at(GuideOrientation::Vertical, -20));
        assert_eq!(reader_version(&project), 3);
        let json = to_json(&project)?;
        let value: Value = serde_json::from_str(&json)?;
        assert_eq!(
            value["project"]["menus"]["3"]["guides"][1],
            serde_json::json!({"orientation": "vertical", "position": 0, "before": 20})
        );
        assert_eq!(from_json(&json)?, project);
        Ok(())
    }

    /// M6.1464: a PSD menu whose automatic colours came from `(=n)` layers below 100 % keeps their opacities, version 3
    /// (alpha.30 would drop them and draw the highlights fully opaque), and is read back with them; one of layers of
    /// 100 % writes none.
    #[test]
    fn a_menu_of_faint_subpicture_layers_needs_schema_3() -> Result<(), Box<dyn Error>> {
        let mut project = known_kinds()?;
        let menu = project.menus.get_mut(&MenuId(3)).ok_or("menu")?;
        menu.subpicture_colors = [Some([255, 255, 255]), None, None];
        menu.second_subpicture_colors = [Some([255, 255, 255]), None, None];
        assert_eq!(reader_version(&project), 1);
        let json = to_json(&project)?;
        assert!(!json.contains("ubpictureOpacities"), "{json}");
        for (first, second) in [(Some(102), None), (None, Some(51))] {
            let menu = project.menus.get_mut(&MenuId(3)).ok_or("menu")?;
            menu.subpicture_opacities = [first, None, None];
            menu.second_subpicture_opacities = [second, None, None];
            assert_eq!(reader_version(&project), 3);
            let json = to_json(&project)?;
            let value: Value = serde_json::from_str(&json)?;
            let menu = &value["project"]["menus"]["3"];
            if first.is_some() {
                assert_eq!(
                    menu["subpictureOpacities"],
                    serde_json::json!([102, null, null])
                );
            } else {
                assert_eq!(
                    menu["secondSubpictureOpacities"],
                    serde_json::json!([51, null, null])
                );
            }
            assert_eq!(from_json(&json)?, project);
        }
        Ok(())
    }

    /// M6.1479: a DVD menu's PSD of square pixels fitted now keeps the place before rounding that Encore fits it at
    /// (its buttons go by it; alpha.30 would take them for moved a pixel), and is read back with it; a fit where that
    /// place moves no edge (547 x 576 lies exactly 500 wide from x 110 on a 4:3 PAL frame) writes none.
    #[test]
    fn a_psd_fitted_at_encores_place_needs_schema_3() -> Result<(), Box<dyn Error>> {
        let mut project = known_kinds()?;
        let frame = crate::frame_size(&project.settings);
        let used = |project: &Project| {
            NEWER
                .iter()
                .any(|newer| newer.name.starts_with("PsdFit.exactPlace") && (newer.used)(project))
        };
        let menu = project.menus.get_mut(&MenuId(3)).ok_or("menu")?;
        menu.psd_fit = Some(crate::fit_document((800, 576), None, frame, false));
        assert!(used(&project));
        assert_eq!(reader_version(&project), 3);
        let json = to_json(&project)?;
        let value: Value = serde_json::from_str(&json)?;
        assert_eq!(
            value["project"]["menus"]["3"]["psdFit"]["exactPlace"],
            serde_json::json!([4250, 63_999, 9_837_500, 7_748_802, 13_675])
        );
        assert_eq!(from_json(&json)?, project);
        let menu = project.menus.get_mut(&MenuId(3)).ok_or("menu")?;
        let exact = crate::fit_document((547, 576), None, frame, false);
        assert_eq!(exact.exact_place, None);
        menu.psd_fit = Some(exact);
        assert!(!used(&project));
        let json = to_json(&project)?;
        assert!(!json.contains("exactPlace"), "{json}");
        assert_eq!(from_json(&json)?, project);
        Ok(())
    }

    /// M6.1273: a slide that pans in one of Encore's other twelve ways (a diagonal, or to the middle) makes the project
    /// version 2 (alpha.29 would refuse the file) and is read back so; the first four pans stay version 1.
    #[test]
    fn a_slide_with_a_new_pan_needs_schema_2() -> Result<(), Box<dyn Error>> {
        use crate::{SlideEffect, SlidePan, SlideZoom};
        let mut project = known_kinds()?;
        let set = |project: &mut Project, pan: SlidePan| -> Result<(), Box<dyn Error>> {
            let effect = SlideEffect {
                pan,
                zoom: SlideZoom::None,
            };
            project.set_slide_effect(6, 0, Some(effect))?;
            Ok(())
        };
        for pan in SlidePan::ALL {
            set(&mut project, pan)?;
            let version = if pan.first_four() { 1 } else { 2 };
            assert_eq!(reader_version(&project), version, "{pan:?}");
            let json = to_json(&project)?;
            let value: Value = serde_json::from_str(&json)?;
            assert_eq!(value["version"], version);
            assert_eq!(
                value["project"]["slideshows"]["6"]["slides"][0]["effect"]["pan"],
                pan.as_str()
            );
            assert_eq!(from_json(&json)?, project);
        }
        Ok(())
    }

    /// M6.1280: a slide whose Pan & Zoom is off keeps its values in the file (`keptEffect`), version 2 (alpha.29 would
    /// drop them), and is read back with them; a file without them reads as before (nothing kept).
    #[test]
    fn a_slide_s_kept_pan_and_zoom_needs_schema_2() -> Result<(), Box<dyn Error>> {
        use crate::{SlideEffect, SlidePan, SlideZoom};
        let mut project = known_kinds()?;
        let values = SlideEffect {
            pan: SlidePan::Down,
            zoom: SlideZoom::Out,
        };
        project.set_slide_effect(6, 0, Some(values))?;
        assert_eq!(reader_version(&project), 1);
        let on: Value = serde_json::from_str(&to_json(&project)?)?;
        project.set_slide_effect(6, 0, None)?;
        assert_eq!(reader_version(&project), 2);
        let used: Vec<&str> = NEWER
            .iter()
            .filter(|newer| (newer.used)(&project))
            .map(|newer| newer.name)
            .collect();
        assert_eq!(used, ["Slide.keptEffect: Option<SlideEffect>"]);
        let json = to_json(&project)?;
        let value: Value = serde_json::from_str(&json)?;
        assert_eq!(value["version"], 2);
        let slide = &value["project"]["slideshows"]["6"]["slides"][0];
        assert_eq!(slide.get("effect"), None);
        assert_eq!(slide["keptEffect"]["pan"], "down");
        let read = from_json(&json)?;
        assert_eq!(read, project);
        // An older file (no keptEffect): the slide turned off keeps nothing, as alpha.29 read it.
        let mut old = on.clone();
        if let Some(slide) = old["project"]["slideshows"]["6"]["slides"][0].as_object_mut() {
            slide.remove("effect");
        }
        let read = from_json(&old.to_string())?;
        let slide = read
            .slideshow(6)
            .and_then(|show| show.slides.first())
            .ok_or("slide")?;
        assert_eq!((slide.effect, slide.kept_effect), (None, None));
        assert_eq!(reader_version(&read), 1);
        Ok(())
    }

    /// M6.1283: a slide's own transition (out of it) makes a project version 2 (alpha.29 would drop it), as does one of
    /// Encore's other fourteen transitions on the show (alpha.29 would refuse the file); the four alpha.29 knows on the
    /// show leave it version 1.
    #[test]
    fn a_slide_s_own_transition_and_the_new_kinds_need_schema_2() -> Result<(), Box<dyn Error>> {
        use crate::{SlideTransition, TransitionKind};
        let mut project = known_kinds()?;
        let two_seconds = crate::Tick(508_032_000_000);
        for kind in TransitionKind::ALL {
            project.set_transition(6, kind, two_seconds)?;
            let old = matches!(
                kind,
                TransitionKind::None
                    | TransitionKind::CrossDissolve
                    | TransitionKind::DipToBlack
                    | TransitionKind::Wipe
            );
            assert_eq!(
                reader_version(&project),
                if old { 1 } else { 2 },
                "{kind:?}"
            );
            let read = from_json(&to_json(&project)?)?;
            assert_eq!(read.slideshow(6).map(|show| show.transition), Some(kind));
        }
        project.set_transition(6, TransitionKind::Wipe, two_seconds)?;
        let own = SlideTransition {
            kind: TransitionKind::DipToBlack,
            duration: two_seconds,
        };
        project.set_slide_transition(6, 0, Some(own))?;
        let used: Vec<&str> = NEWER
            .iter()
            .filter(|newer| (newer.used)(&project))
            .map(|newer| newer.name)
            .collect();
        assert_eq!(used, ["Slide.transitionOut: Option<SlideTransition>"]);
        let json = to_json(&project)?;
        let value: Value = serde_json::from_str(&json)?;
        assert_eq!(value["version"], 2);
        assert_eq!(
            value["project"]["slideshows"]["6"]["slides"][0]["transitionOut"]["kind"],
            "dipToBlack"
        );
        assert_eq!(from_json(&json)?, project);
        Ok(())
    }

    /// M6.1286: a transition's options (a slide's, kept also while it matches the show, or the show's) make a project
    /// version 2 (alpha.29 would drop them); each row names what the file then holds, and Encore's first settings leave
    /// it version 1.
    #[test]
    fn transition_options_need_schema_2() -> Result<(), Box<dyn Error>> {
        use crate::{
            TransitionAntiAliasing, TransitionDirection, TransitionKind, TransitionOptions,
        };
        let mut project = known_kinds()?;
        let two_seconds = crate::Tick(508_032_000_000);
        project.set_transition(6, TransitionKind::Wipe, two_seconds)?;
        project.set_transition_options(6, TransitionOptions::default())?;
        assert_eq!(reader_version(&project), 1);
        let used = |project: &Project| -> Vec<&str> {
            NEWER
                .iter()
                .filter(|newer| (newer.used)(project))
                .map(|newer| newer.name)
                .collect()
        };
        // A slide matching the show keeps its own options.
        let options = TransitionOptions {
            direction: TransitionDirection::SouthToNorth,
            border_width: 12,
            ..TransitionOptions::default()
        };
        project.set_slide_transition_options(6, 0, options)?;
        assert_eq!(
            used(&project),
            [
                "Slide.transitionOptions: TransitionOptions",
                "TransitionOptions",
                "TransitionOptions.direction: TransitionDirection",
                "TransitionOptions.borderWidth: u32",
                "TransitionDirection",
                "TransitionDirection::southToNorth",
            ]
        );
        let json = to_json(&project)?;
        let value: Value = serde_json::from_str(&json)?;
        assert_eq!(value["version"], 2);
        assert_eq!(from_json(&json)?, project);
        project.set_slide_transition_options(6, 0, TransitionOptions::default())?;
        let show = TransitionOptions {
            reverse: true,
            border_color: [255, 0, 255],
            anti_aliasing: TransitionAntiAliasing::Medium,
            position: [360, 240],
            ..TransitionOptions::default()
        };
        project.set_transition_options(6, show)?;
        assert_eq!(
            used(&project),
            [
                "Slideshow.transitionOptions: TransitionOptions",
                "TransitionOptions",
                "TransitionOptions.reverse: bool",
                "TransitionOptions.borderColor: [u8; 3]",
                "TransitionOptions.antiAliasing: TransitionAntiAliasing",
                "TransitionOptions.position: [u32; 2]",
                "TransitionAntiAliasing",
                "TransitionAntiAliasing::medium",
            ]
        );
        let json = to_json(&project)?;
        assert_eq!(from_json(&json)?, project);
        project.set_transition_options(6, TransitionOptions::default())?;
        assert_eq!(reader_version(&project), 1);
        Ok(())
    }

    /// M6.1261: a menu that sets the eyes of its PSD's layers is written as version 2 (alpha.29 would show the layers
    /// as the PSD has them) and read back with them; an eye set back as the PSD has it is set no longer, and the
    /// project is version 1 again.
    #[test]
    fn a_menu_with_layer_eyes_is_written_as_version_2() -> Result<(), Box<dyn Error>> {
        let mut project = known_kinds()?;
        let menu = project.menus.get_mut(&MenuId(3)).ok_or("menu")?;
        menu.set_psd_layer_hidden(7, true, Some(false));
        menu.set_psd_layer_hidden(9, false, Some(true));
        menu.set_psd_layer_hidden(11, true, None);
        assert_eq!(menu.psd_layer_hidden(7), Some(true));
        assert_eq!(menu.psd_layer_hidden(9), Some(false));
        assert_eq!(menu.psd_layer_hidden(8), None);
        assert_eq!(reader_version(&project), 2);
        let json: Value = serde_json::from_str(&to_json(&project)?)?;
        assert_eq!(json["version"], 2);
        assert_eq!(
            json["project"]["menus"]["3"]["psdLayerEyes"],
            serde_json::json!([
                { "layer": 7, "hidden": true },
                { "layer": 9, "hidden": false },
                { "layer": 11, "hidden": true }
            ])
        );
        assert_eq!(from_json(&json.to_string())?, project);
        let menu = project.menus.get_mut(&MenuId(3)).ok_or("menu")?;
        menu.set_psd_layer_hidden(7, false, Some(false));
        menu.set_psd_layer_hidden(9, true, Some(true));
        menu.set_psd_layer_hidden(11, false, Some(false));
        assert!(menu.psd_layer_eyes.is_empty());
        assert_eq!(reader_version(&project), 1);
        Ok(())
    }

    /// M6.1278: a menu made from a PSD whose video was taken away, its layers but the bottom one over black, is written
    /// as version 2 with its mark (alpha.29 would drop it and show the bottom layer again); the whole PSD stays version
    /// 1, written as before.
    #[test]
    fn a_psd_menu_without_its_bottom_layer_needs_schema_2() -> Result<(), Box<dyn Error>> {
        use crate::MenuBackground;
        let mut project = known_kinds()?;
        let menu = project.menus.get_mut(&MenuId(3)).ok_or("menu")?;
        assert_eq!(menu.background, MenuBackground::image(AssetId(4)));
        menu.background = MenuBackground::Image {
            asset: AssetId(4),
            without_bottom_layer: true,
            bottom: None,
        };
        assert_eq!(reader_version(&project), 2);
        let json: Value = serde_json::from_str(&to_json(&project)?)?;
        assert_eq!(json["version"], 2);
        assert_eq!(
            json["project"]["menus"]["3"]["background"],
            serde_json::json!({ "kind": "image", "asset": 4, "withoutBottomLayer": true })
        );
        assert_eq!(from_json(&json.to_string())?, project);
        let menu = project.menus.get_mut(&MenuId(3)).ok_or("menu")?;
        menu.background = MenuBackground::image(AssetId(4));
        assert_eq!(reader_version(&project), 1);
        let json: Value = serde_json::from_str(&to_json(&project)?)?;
        assert_eq!(
            json["project"]["menus"]["3"]["background"],
            serde_json::json!({ "kind": "image", "asset": 4 })
        );
        Ok(())
    }

    /// M6.1293: a picture set in the place of a PSD menu's bottom layer (Encore's Set Background) is written as
    /// version 2 with the picture, and read back so.
    #[test]
    fn a_picture_in_place_of_a_psd_bottom_layer_needs_schema_2() -> Result<(), Box<dyn Error>> {
        use crate::MenuBackground;
        let mut project = known_kinds()?;
        let menu = project.menus.get_mut(&MenuId(3)).ok_or("menu")?;
        menu.background = MenuBackground::document_over_picture(AssetId(4), AssetId(5));
        assert_eq!(menu.background.bottom_picture(), Some(AssetId(5)));
        assert_eq!(reader_version(&project), 2);
        let json: Value = serde_json::from_str(&to_json(&project)?)?;
        assert_eq!(json["version"], 2);
        assert_eq!(
            json["project"]["menus"]["3"]["background"],
            serde_json::json!({
                "kind": "image", "asset": 4, "withoutBottomLayer": true, "bottomPicture": 5
            })
        );
        assert_eq!(from_json(&json.to_string())?, project);
        Ok(())
    }

    /// M6.1285: a menu whose PSD is fitted into part of its frame (square pixels of 640 x 480: on this PAL disc the
    /// middle 702 from x 9) is written as version 2 with where it lies (alpha.29 would stretch the PSD over the frame,
    /// away from its buttons) and read back so; one fitted over the whole frame (the DVD's own pixels) stays version 1,
    /// and a menu from before (none) is written as before. M6.1366: one fitted since (to the nearest pixel, with its
    /// exact width) is version 3; one fitted since over the whole frame stays version 1. M6.1479: one fitted now lies
    /// where Encore draws its picture (703 from x 9), with the place before rounding its buttons go by.
    #[test]
    fn a_psd_fitted_into_part_of_the_frame_needs_schema_2() -> Result<(), Box<dyn Error>> {
        let mut project = known_kinds()?;
        let frame = crate::frame_size(&project.settings);
        let menu = project.menus.get_mut(&MenuId(3)).ok_or("menu")?;
        let anew = crate::fit_document((640, 480), None, frame, false);
        menu.psd_fit = Some(anew);
        assert_eq!(reader_version(&project), 3);
        let json: Value = serde_json::from_str(&to_json(&project)?)?;
        assert_eq!(json["version"], 3);
        assert_eq!(
            json["project"]["menus"]["3"]["psdFit"],
            serde_json::json!({
                "canvas": [640, 480],
                "rect": { "x": 9, "y": 0, "w": 703, "h": 576 },
                "nearest": true,
                "exactPlace": [4920, 0, 384_000, 315_072, 547]
            })
        );
        assert_eq!(from_json(&json.to_string())?, project);
        // Fitted before M6.1366 (702 wide, as DiscCraft fitted it then).
        let menu = project.menus.get_mut(&MenuId(3)).ok_or("menu")?;
        menu.psd_fit = Some(crate::PsdFit {
            canvas: [640, 480],
            rect: crate::Rect {
                x: 9,
                y: 0,
                w: 702,
                h: 576,
            },
            nearest: false,
            exact_width: None,
            exact_place: None,
        });
        assert_eq!(reader_version(&project), 2);
        let used: Vec<&str> = NEWER
            .iter()
            .filter(|newer| (newer.used)(&project))
            .map(|newer| newer.name)
            .collect();
        assert_eq!(
            used,
            [
                "Menu.psdFit: Option<crate::PsdFit>",
                "PsdFit",
                "PsdFit.canvas: [u32; 2]",
                "PsdFit.rect: Rect"
            ]
        );
        let json: Value = serde_json::from_str(&to_json(&project)?)?;
        assert_eq!(json["version"], 2);
        assert_eq!(
            json["project"]["menus"]["3"]["psdFit"],
            serde_json::json!({ "canvas": [640, 480], "rect": { "x": 9, "y": 0, "w": 702, "h": 576 } })
        );
        assert_eq!(from_json(&json.to_string())?, project);
        // The DVD's own pixels (PAL's 1.0940) fill the frame: drawn as alpha.29 draws it.
        let menu = project.menus.get_mut(&MenuId(3)).ok_or("menu")?;
        menu.psd_fit = Some(crate::fit_document(
            (720, 576),
            Some((128, 117)),
            frame,
            false,
        ));
        assert_eq!(reader_version(&project), 1);
        let json = to_json(&project)?;
        assert_eq!(from_json(&json)?, project);
        let menu = project.menus.get_mut(&MenuId(3)).ok_or("menu")?;
        menu.psd_fit = None;
        let json: Value = serde_json::from_str(&to_json(&project)?)?;
        assert_eq!(json["project"]["menus"]["3"].get("psdFit"), None);
        Ok(())
    }

    /// M6.1275: a project whose coloured menus are all on Menu Default stays version 1 (the menus carry the project's
    /// set, and an alpha.29 file's menus are on it). A menu with a set of its own (Custom) and a Menu Default no menu
    /// is on make it version 2 (alpha.29 would read the menu's own set as its Menu Default, and drop the project's);
    /// each is read back as it was.
    #[test]
    fn a_menu_s_own_colour_set_needs_schema_2() -> Result<(), Box<dyn Error>> {
        use crate::MenuColorSetKind;
        let base = known_kinds()?;
        assert_eq!(reader_version(&base), 1);
        let mut set = base
            .menus
            .get(&MenuId(3))
            .ok_or("menu")?
            .color_set_or_default();
        set.groups[0].selected = [1, 2, 3];
        let mut json: Value = serde_json::from_str(&to_json(&base)?)?;
        json["project"]["menus"]["3"]["colorSet"] = serde_json::to_value(set)?;
        let read = from_json(&json.to_string())?;
        let menu = read.menus.get(&MenuId(3)).ok_or("menu")?;
        assert_eq!(
            (menu.color_set_kind(), menu.color_set),
            (MenuColorSetKind::MenuDefault, Some(set))
        );
        assert_eq!(read.menu_default_color_set, Some(set));
        assert_eq!(reader_version(&read), 1);
        let written: Value = serde_json::from_str(&to_json(&read)?)?;
        assert_eq!(written["version"], 1);
        assert_eq!(written["project"].get("menuDefaultColorSet"), None);
        assert_eq!(from_json(&written.to_string())?, read);

        let used = |project: &Project| -> Vec<&str> {
            NEWER
                .iter()
                .filter(|newer| (newer.used)(project))
                .map(|newer| newer.name)
                .collect()
        };
        // Its own set: the Menu Default no menu is on any more goes into the file too.
        let mut own = read.clone();
        own.menus.get_mut(&MenuId(3)).ok_or("menu")?.own_color_set = true;
        assert_eq!(reader_version(&own), 2);
        assert_eq!(
            used(&own),
            [
                "Project.menuDefaultColorSet: Option<crate::ColorSet>",
                "Menu.ownColorSet: bool"
            ]
        );
        let written: Value = serde_json::from_str(&to_json(&own)?)?;
        assert_eq!(written["version"], 2);
        assert_eq!(written["project"]["menus"]["3"]["ownColorSet"], true);
        assert_eq!(from_json(&written.to_string())?, own);
        // Automatic again: only the Menu Default.
        let mut plain = own.clone();
        let menu = plain.menus.get_mut(&MenuId(3)).ok_or("menu")?;
        menu.color_set = None;
        menu.own_color_set = false;
        assert_eq!(
            used(&plain),
            ["Project.menuDefaultColorSet: Option<crate::ColorSet>"]
        );
        let written: Value = serde_json::from_str(&to_json(&plain)?)?;
        assert_eq!(written["version"], 2);
        assert_eq!(from_json(&written.to_string())?, plain);
        Ok(())
    }

    /// M6.1377: a menu on one of the project's named colour sets makes it version 3 (alpha.30 would keep the menu's
    /// colours as its own, which the set no longer changes) and is read back on it. A project of schema 2 whose menu
    /// took a copy of a named set before is read as it was: written again, it is the same file, and the menu keeps its
    /// colours as its own.
    #[test]
    fn a_menu_on_a_named_colour_set_needs_schema_3() -> Result<(), Box<dyn Error>> {
        use crate::MenuColorSetKind;
        let mut base = known_kinds()?;
        let mut set = base
            .menus
            .get(&MenuId(3))
            .ok_or("menu")?
            .color_set_or_default();
        set.groups[0].selected = [1, 2, 3];
        base.save_menu_color_set("Warm", set)?;
        let menu = base.menus.get_mut(&MenuId(3)).ok_or("menu")?;
        menu.color_set = Some(set);
        menu.own_color_set = true;
        assert_eq!(reader_version(&base), 2);
        let file = to_json(&base)?;
        let read = from_json(&file)?;
        assert_eq!(read, base);
        assert_eq!(to_json(&read)?, file, "written again the same");
        let menu = read.menus.get(&MenuId(3)).ok_or("menu")?;
        assert_eq!(
            (menu.color_set_kind(), menu.color_set),
            (MenuColorSetKind::Custom, Some(set))
        );

        let mut named = base.clone();
        named.use_named_color_set(MenuId(3), "Warm", None)?;
        assert_eq!(reader_version(&named), 3);
        let written: Value = serde_json::from_str(&to_json(&named)?)?;
        assert_eq!(written["version"], 3);
        assert_eq!(written["project"]["menus"]["3"]["colorSetName"], "Warm");
        let read = from_json(&written.to_string())?;
        assert_eq!(read, named);
        let menu = read.menus.get(&MenuId(3)).ok_or("menu")?;
        assert_eq!(
            (menu.color_set_kind(), menu.color_set),
            (MenuColorSetKind::Named, Some(set))
        );
        Ok(())
    }

    /// M6.1382: a timeline or a slideshow on one of the project's named subtitle colour sets makes it version 3
    /// (alpha.30 would keep its colours as its own, which the set no longer changes) and is read back on it. A project
    /// of schema 2 whose timeline and slideshow took a copy of a named set before is read as it was: written again, it
    /// is the same file, and they keep the colours as their own.
    #[test]
    fn a_timeline_on_a_named_subtitle_set_needs_schema_3() -> Result<(), Box<dyn Error>> {
        use crate::{SubtitleColorSet, SubtitleSetHolder};
        let mut base = known_kinds()?;
        let mut set = SubtitleColorSet::default();
        set.groups[0].fill.rgb = [1, 2, 3];
        base.save_subtitle_color_set("TS1", set)?;
        base.set_timeline_subtitle_colors(TimelineId(1), Some(set))?;
        base.set_slideshow_subtitle_colors(6, Some(set))?;
        assert!(reader_version(&base) < 3);
        let file = to_json(&base)?;
        let read = from_json(&file)?;
        assert_eq!(read, base);
        assert_eq!(to_json(&read)?, file, "written again the same");
        let holders = [
            SubtitleSetHolder::Timeline(TimelineId(1)),
            SubtitleSetHolder::Slideshow(6),
        ];
        for holder in holders {
            assert_eq!(read.named_subtitle_set_of(holder), None);
        }
        assert_eq!(
            read.timeline(TimelineId(1))
                .and_then(|timeline| timeline.subtitle_colors),
            Some(set)
        );

        for (holder, [kind, id]) in [
            (holders[0], ["timelines", "1"]),
            (holders[1], ["slideshows", "6"]),
        ] {
            let mut named = base.clone();
            named.use_named_subtitle_set(holder, "TS1", None)?;
            assert_eq!(reader_version(&named), 3);
            let written: Value = serde_json::from_str(&to_json(&named)?)?;
            assert_eq!(written["version"], 3);
            assert_eq!(written["project"][kind][id]["subtitleColorSetName"], "TS1");
            let read = from_json(&written.to_string())?;
            assert_eq!(read, named);
            assert_eq!(read.named_subtitle_set_of(holder), Some("TS1"));
        }
        Ok(())
    }
}
