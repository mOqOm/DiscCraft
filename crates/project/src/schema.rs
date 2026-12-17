//! Which DiscCraft can open a project file (M6.1212).
//!
//! The file's `version` is the oldest schema a reader must know to keep everything in it. 1 is what 0.1.0-alpha.29
//! and the versions before it read. A project is written as version 1 unless it holds something alpha.29 would drop
//! without a word, or read otherwise ([`NEWER`]): then it gets the version that keeps it, which alpha.29 refuses
//! instead, as an older Encore refuses a newer one's project. (0.1.0-alpha.28 reads version 1 too, but knows less: it
//! drops what alpha.29 added, docs/manual 2.3. Only the releases from alpha.29 on are kept whole.)
//!
//! The guard (this module's tests) reads the source of the types the file is made of: each field and each variant
//! the newest listed release does not know (`schema/2.txt`, alpha.30's; `schema/1.txt` is alpha.29's) has to be in
//! [`NEWER`] with a version past that release's, or among those it drops without losing anything. When a release goes
//! out that reads a newer schema, its own list goes beside it (`schema/<version>.txt`, docs/backlog.md "リリースのとき").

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
pub(crate) const NEWER: [Newer; 101] = [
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
];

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

/// The oldest schema version a reader needs to keep everything in `project`: 1 (0.1.0-alpha.29's) unless it holds
/// something of [`NEWER`] (2 for a PSD menu's deleted or converted button sets, M6.1254 and M6.1259, the audio and
/// subtitle of an end action, an override or another link, M6.1256 and M6.1262, the eyes set on a PSD menu's layers,
/// M6.1261, a link to an entry of a chapter playlist, M6.1266, a playlist's item from a chapter or an entry,
/// M6.1274, a slide's pan from M6.1273, a menu's own colour set or a Menu Default colour set no menu is on,
/// M6.1275, Random Pan & Zoom beside a still slide, M6.1276, a PSD menu without its bottom layer over black,
/// M6.1278, a slide's pan and zoom kept while it is off, M6.1280, a slide's own transition out of it or one of
/// Encore's other fourteen transitions, M6.1283, a PSD fitted into part of its menu's frame, M6.1285, and a
/// transition's options, M6.1286).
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

    /// What 0.1.0-alpha.29 does not know and drops without losing anything, and why. (Envelope keys have no type.)
    const DROPPED_HARMLESSLY: [(&str, &str); 0] = [];

    /// The envelope's keys that alpha.29 knows.
    const ENVELOPE: [&str; 4] = ["format", "version", "menuFilesKnown", "project"];

    /// The envelope's keys besides [`ENVELOPE`] that alpha.29 drops without losing anything.
    const ENVELOPE_DROPPED_HARMLESSLY: [&str; 1] = ["savedBy"];

    /// The newest schema version a release has left its list for (`schema/<version>.txt`).
    const LISTED: u32 = 2;

    /// The names a reader of schema `version` knows, from the list a release that reads it left.
    fn known(version: u32) -> BTreeSet<String> {
        let list = match version {
            1 => include_str!("../schema/1.txt"),
            2 => include_str!("../schema/2.txt"),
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
    /// and a menu from before (none) is written as before.
    #[test]
    fn a_psd_fitted_into_part_of_the_frame_needs_schema_2() -> Result<(), Box<dyn Error>> {
        let mut project = known_kinds()?;
        let frame = crate::frame_size(&project.settings);
        let menu = project.menus.get_mut(&MenuId(3)).ok_or("menu")?;
        menu.psd_fit = Some(crate::fit_document((640, 480), None, frame, false));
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
}
