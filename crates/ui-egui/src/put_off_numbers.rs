//! M6.1695: an edit asked for behind an edit put off that may number the items of a list again is not made when it names
//! items of that list by their numbers.
//!
//! The window shows the project as it is until the edits put off are made ([`crate::put_off`]), and an edit asked for
//! meanwhile names what it acts on as the window shows it: a button, a chapter, a slide, a subtitle by its number. It is
//! made once those before it are, and one of them that takes away, adds or moves items of the same list (a button deleted,
//! a chapter added among the others, slides moved) gives the number to another item then: a button's label changed after
//! the button before it was deleted, while an import waited, went to the button after it. Such an edit is not made now, nor
//! put in line: the status bar says what it waits for, to make it again once those before it are made
//! ([`DiscCraftApp::numbers_wait`]). An edit of another list, or that names nothing by its number (a name, the disc's
//! settings, an import, what is named by its id) is put in line as before, and so is an edit asked for by the control
//! channel, which waits for those put off to be made first (its numbers are those of the project then).
//!
//! What an edit may number again is told by its command ([`renumbered`]): one not known may number every list (Undo and
//! Redo too). An edit that adds an item at the end of a list leaves the others their numbers, but where that is not sure the
//! command is taken to number the list again. What an edit names by numbers is read from its parameters ([`named`]): the
//! items of the lists, and those a link goes to (a chapter, a button, an item of a chapter playlist).

use crate::app::DiscCraftApp;
use crate::i18n::tlf;
use serde_json::{Map, Value};

/// A kind of list whose items the commands name by their numbers.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Kind {
    /// A menu's buttons.
    Buttons,
    /// A menu's text objects.
    Texts,
    /// A menu's graphics (images, shapes and layers placed).
    Graphics,
    /// A menu's guides.
    Guides,
    /// A slideshow's slides.
    Slides,
    /// A slideshow's audio clips.
    SlideAudio,
    /// A timeline's chapters.
    Chapters,
    /// A timeline's video clips.
    VideoClips,
    /// A timeline's audio tracks.
    AudioTracks,
    /// The clips of a timeline's audio tracks.
    AudioClips,
    /// A timeline's subtitle tracks.
    SubtitleTracks,
    /// A subtitle file's subtitles (the subtitle commands' numbers are those of the file, which several tracks may show).
    Cues,
    /// A playlist's items.
    Items,
    /// A chapter playlist's items.
    Entries,
}

/// The kinds of the lists of a menu.
const MENU: &[Kind] = &[Kind::Buttons, Kind::Texts, Kind::Graphics, Kind::Guides];

/// The kinds of the lists of a timeline (and the subtitles of its tracks, any).
const TIMELINE: &[Kind] = &[
    Kind::Chapters,
    Kind::VideoClips,
    Kind::AudioTracks,
    Kind::AudioClips,
    Kind::SubtitleTracks,
    Kind::Cues,
];

impl Kind {
    /// The parameter that names whose list it is (`None` for the subtitles, counted of any file: a track whose file another
    /// shows gets a copy of its own as it is edited).
    fn owner(self) -> Option<&'static str> {
        match self {
            Self::Buttons | Self::Texts | Self::Graphics | Self::Guides => Some("menu"),
            Self::Slides | Self::SlideAudio => Some("slideshow"),
            Self::Chapters
            | Self::VideoClips
            | Self::AudioTracks
            | Self::AudioClips
            | Self::SubtitleTracks => Some("timeline"),
            Self::Cues => None,
            Self::Items => Some("playlist"),
            Self::Entries => Some("chapterPlaylist"),
        }
    }
}

/// A list: its kind, and whose it is (`None`: any of that kind).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct List {
    pub(crate) kind: Kind,
    pub(crate) of: Option<u64>,
}

impl List {
    /// Whether it may be `other`.
    fn meets(self, other: Self) -> bool {
        self.kind == other.kind && (self.of.is_none() || other.of.is_none() || self.of == other.of)
    }
}

/// What an edit put off may number again.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Renumbers {
    /// Any list: an edit not known.
    All,
    /// These lists.
    Lists(Vec<List>),
}

impl Renumbers {
    /// No list.
    pub(crate) fn nothing() -> Self {
        Self::Lists(Vec::new())
    }

    /// The lists of the menu `menu` (a video dropped on it makes a button that plays it: M6.1467).
    pub(crate) fn menu(menu: u64) -> Self {
        Self::Lists(
            MENU.iter()
                .map(|kind| List {
                    kind: *kind,
                    of: Some(menu),
                })
                .collect(),
        )
    }

    /// The subtitles (a time typed in the Subtitle Clip sheet).
    pub(crate) fn cues() -> Self {
        Self::Lists(vec![List {
            kind: Kind::Cues,
            of: None,
        }])
    }

    /// Whether it may number again an item of `named`.
    pub(crate) fn meets(&self, named: &[List]) -> bool {
        match self {
            Self::All => !named.is_empty(),
            Self::Lists(lists) => lists
                .iter()
                .any(|list| named.iter().any(|name| list.meets(*name))),
        }
    }

    /// It and `other`.
    fn and(self, other: Self) -> Self {
        match (self, other) {
            (Self::Lists(mut lists), Self::Lists(more)) => {
                lists.extend(more);
                Self::Lists(lists)
            }
            _ => Self::All,
        }
    }
}

/// What the command `id` may number again, of the kinds of lists its parameters' owners have (`None`: not known).
fn renumbering(id: &str) -> Option<&'static [Kind]> {
    use Kind::{AudioClips, AudioTracks, Buttons, Chapters, Cues, Entries, Guides, Items};
    use Kind::{Graphics, SlideAudio, Slides, SubtitleTracks, Texts};
    Some(match id {
        // A menu's buttons, texts, graphics and guides.
        "menu.addButton"
        | "menu.pasteButtons"
        | "menu.removeButton"
        | "menu.removeButtons"
        | "menu.reorderButtons"
        | "menu.arrangeButtons" => &[Buttons],
        "menu.addText" | "menu.placeText" | "menu.removeText" | "menu.threadText"
        | "menu.unthreadText" => &[Texts],
        "menu.addImage" | "menu.addShape" | "menu.placeLayers" | "menu.removeGraphic"
        | "menu.moveGraphic" => &[Graphics],
        "menu.addGuide" | "menu.moveGuide" | "menu.removeGuide" | "menu.clearGuides" => &[Guides],
        "menu.replace"
        | "menu.applyPsd"
        | "menu.setBackground"
        | "menu.setPopupBackground"
        | "menu.fillChapterIndex"
        | "menu.fillChapterIndexPages"
        | "menu.addPage"
        | "menu.movePsdLayers"
        | "menu.deletePsdLayers"
        | "menu.scalePsdLayers"
        | "menu.convertPsdLayersToButtons"
        | "menu.convertPsdLayersToReplacementLayers"
        | "menu.replacePsdLayer"
        | "menu.placePsdButton"
        | "menu.convertToButton"
        | "menu.convertToObject"
        | "menu.pasteObjects"
        | "library.place"
        | "library.setBackground" => MENU,
        // A slideshow's slides and audio.
        "slideshow.addSlide"
        | "slideshow.addSlides"
        | "slideshow.removeSlide"
        | "slideshow.removeSlides"
        | "slideshow.moveSlides" => &[Slides],
        "slideshow.setAudio" | "slideshow.addAudioClip" | "slideshow.removeAudioClip" => {
            &[SlideAudio]
        }
        // A playlist's and a chapter playlist's items.
        "playlist.addItem" | "playlist.moveItem" | "playlist.removeItem" => &[Items],
        "chapterplaylist.addChapter"
        | "chapterplaylist.removeEntry"
        | "chapterplaylist.moveEntry" => &[Entries],
        // A timeline's chapters, clips and tracks, and the subtitles.
        "timeline.addChapter"
        | "timeline.removeChapter"
        | "timeline.moveChapter"
        | "timeline.importSourceChapters"
        | "timeline.importFilmCraftMarkers" => &[Chapters],
        "timeline.trimAudio"
        | "timeline.moveAudio"
        | "timeline.addAudioClip"
        | "timeline.removeAudioClip" => &[AudioClips],
        "timeline.addAudioTrack" | "timeline.removeAudioTrack" => &[AudioTracks, AudioClips],
        "timeline.addSubtitleTrack"
        | "timeline.duplicateSubtitleTrack"
        | "timeline.removeSubtitleTrack"
        | "timeline.importSourceSubtitles"
        | "timeline.addBluraySubtitle" => &[SubtitleTracks],
        "timeline.appendVideo"
        | "timeline.removeVideo"
        | "timeline.trimVideo"
        | "timeline.moveVideo"
        | "timeline.clearClips"
        | "timeline.rippleDeleteClips"
        | "timeline.moveClips"
        | "timeline.trimClips" => TIMELINE,
        "subtitle.addCue"
        | "subtitle.setCue"
        | "subtitle.placeCues"
        | "subtitle.removeCue"
        | "subtitle.importToTrack"
        | "subtitle.importImageScript"
        | "subtitle.fixGaps" => &[Cues],
        // What makes a new item of the project (by its id), and what sets something of one: no list's numbers.
        "asset.import"
        | "asset.locateTranscoded"
        | "asset.setBlurayTranscode"
        | "asset.setIgnoreAlpha"
        | "asset.setPixelAspect"
        | "asset.setRendering"
        | "asset.setTranscode"
        | "button.createSubpicture"
        | "button.pasteSubpicture"
        | "button.setAutoActivate"
        | "button.setHighlightGroup"
        | "button.setKind"
        | "button.setLabel"
        | "button.setLabelFormat"
        | "button.setLabelOffset"
        | "button.setLink"
        | "button.setName"
        | "button.setNameOptions"
        | "button.setOverride"
        | "button.setRect"
        | "button.setRects"
        | "button.setRoutes"
        | "button.setStreams"
        | "button.setSubpicture"
        | "button.setTextSubpicture"
        | "button.setThumbnailArea"
        | "button.setThumbnailOffset"
        | "button.setTransition"
        | "chapterplaylist.create"
        | "chapterplaylist.setEndAction"
        | "chapterplaylist.setOrder"
        | "chapterplaylist.setOverride"
        | "chapterplaylist.setParentalLevel"
        | "chapterplaylist.setUserOps"
        | "colorset.apply"
        | "colorset.delete"
        | "colorset.import"
        | "colorset.save"
        | "disc.matchSourceFrameRate"
        | "disc.setAspect"
        | "disc.setAudio"
        | "disc.setAudioLanguage"
        | "disc.setBlurayCodec"
        | "disc.setBlurayRejectAudioTail"
        | "disc.setBlurayRequireFlacLpcm"
        | "disc.setBluraySourceVideoOnly"
        | "disc.setBlurayVideo"
        | "disc.setCapacity"
        | "disc.setDescription"
        | "disc.setLabel"
        | "disc.setLayerBreak"
        | "disc.setMenuOptions"
        | "disc.setName"
        | "disc.setParentalLevel"
        | "disc.setRegions"
        | "disc.setRomContent"
        | "disc.setSubtitle"
        | "disc.setUserOps"
        | "flowchart.arrange"
        | "flowchart.link"
        | "flowchart.moveNode"
        | "library.newMenu"
        | "menu.alignButtons"
        | "menu.applyMotion"
        | "menu.applyStyle"
        | "menu.create"
        | "menu.distributeButtons"
        | "menu.import"
        | "menu.importBluray"
        | "menu.orient"
        | "menu.replaceColorSet"
        | "menu.setAngle"
        | "menu.setAnimateButtons"
        | "menu.setAspect"
        | "menu.setAudio"
        | "menu.setAutoRoute"
        | "menu.setButtonOffset"
        | "menu.setColorSet"
        | "menu.setColors"
        | "menu.setDefaultButton"
        | "menu.setDuration"
        | "menu.setEffects"
        | "menu.setEndAction"
        | "menu.setGraphic"
        | "menu.setLabelFont"
        | "menu.setLayer"
        | "menu.setLoopPoint"
        | "menu.setLoops"
        | "menu.setOverride"
        | "menu.setPopup"
        | "menu.setPsdLayerHidden"
        | "menu.setPsdLayerLocked"
        | "menu.setRichHighlights"
        | "menu.setShadow"
        | "menu.setText"
        | "menu.setUserOps"
        | "menucolorset.delete"
        | "menucolorset.save"
        | "nav.setFirstPlay"
        | "nav.setFirstPlayOverride"
        | "nav.setMainTimeline"
        | "nav.setTitleRemote"
        | "playlist.create"
        | "playlist.setEndAction"
        | "project.createFolder"
        | "project.duplicate"
        | "project.moveToFolder"
        | "project.rename"
        | "project.renameFolder"
        | "project.setDescription"
        | "slideshow.create"
        | "slideshow.import"
        | "slideshow.pasteAttributes"
        | "slideshow.setAudioOptions"
        | "slideshow.setDefaultDuration"
        | "slideshow.setEndAction"
        | "slideshow.setManualAdvance"
        | "slideshow.setMenuRemote"
        | "slideshow.setOverride"
        | "slideshow.setParentalLevel"
        | "slideshow.setRandomPanZoom"
        | "slideshow.setSlideDuration"
        | "slideshow.setSlideEffect"
        | "slideshow.setSlideScale"
        | "slideshow.setSlideSubtitle"
        | "slideshow.setSlideText"
        | "slideshow.setSlideTransition"
        | "slideshow.setSubtitleColors"
        | "slideshow.setTransition"
        | "slideshow.setUserOps"
        | "timeline.create"
        | "timeline.import"
        | "timeline.importBluray"
        | "timeline.renameChapter"
        | "timeline.setAspect"
        | "timeline.setAudioStream"
        | "timeline.setChapterEndAction"
        | "timeline.setChapterOverride"
        | "timeline.setEndAction"
        | "timeline.setMenuRemote"
        | "timeline.setOverride"
        | "timeline.setParentalAlternative"
        | "timeline.setParentalChapter"
        | "timeline.setParentalLevel"
        | "timeline.setPopupMenu"
        | "timeline.setPosterFrame"
        | "timeline.setStillScale"
        | "timeline.setSubtitleColors"
        | "timeline.setSubtitleGroup"
        | "timeline.setTrackLanguage"
        | "timeline.setUserOps" => &[],
        // (Not known, or what may change any list: a file put in another's place, an item taken away with what
        // uses it, the disc made another kind or standard, a chapter index of new menus, Undo and Redo. As any
        // command not listed.)
        _ => return None,
    })
}

/// M6.1695: what the command `id` with `params` may number again ([`renumbering`]), of the items its parameters name
/// (any, where one does not say whose).
pub(crate) fn renumbered(id: &str, params: &Value) -> Renumbers {
    let Some(kinds) = renumbering(id) else {
        return Renumbers::All;
    };
    Renumbers::Lists(
        kinds
            .iter()
            .map(|kind| List {
                kind: *kind,
                of: kind
                    .owner()
                    .and_then(|owner| params.get(owner))
                    .and_then(Value::as_u64),
            })
            .collect(),
    )
}

/// M6.1695: what a time typed in the Subtitle Clip sheet of timeline `timeline` names by their numbers: its subtitles, and
/// its subtitle tracks.
pub(crate) fn typed_cues(timeline: u64) -> Vec<List> {
    vec![
        List {
            kind: Kind::Cues,
            of: None,
        },
        List {
            kind: Kind::SubtitleTracks,
            of: Some(timeline),
        },
    ]
}

/// The owners of the lists, as the parameters name them around a number.
#[derive(Clone, Copy, Default)]
struct Owners {
    menu: Option<u64>,
    timeline: Option<u64>,
    slideshow: Option<u64>,
    playlist: Option<u64>,
    chapter_playlist: Option<u64>,
}

impl Owners {
    /// Those of `map`, in these.
    fn within(mut self, map: &Map<String, Value>) -> Self {
        let id = |key: &str| map.get(key).and_then(Value::as_u64);
        for (key, slot) in [
            ("menu", &mut self.menu),
            ("timeline", &mut self.timeline),
            ("slideshow", &mut self.slideshow),
            ("playlist", &mut self.playlist),
            ("chapterPlaylist", &mut self.chapter_playlist),
        ] {
            if let Some(found) = id(key) {
                *slot = Some(found);
            }
        }
        self
    }

    /// The list of `kind` they name.
    fn of(self, kind: Kind) -> List {
        let of = match kind.owner() {
            Some("menu") => self.menu,
            Some("timeline") => self.timeline,
            Some("slideshow") => self.slideshow,
            Some("playlist") => self.playlist,
            Some("chapterPlaylist") => self.chapter_playlist,
            _ => None,
        };
        List { kind, of }
    }
}

/// M6.1695: the lists the command `id` with `params` names items of by their numbers (each once): its own parameters'
/// and those of the links in them (a chapter of a timeline, a button of a menu, an item of a chapter playlist).
pub(crate) fn named(id: &str, params: &Value) -> Vec<List> {
    let mut lists = Vec::new();
    walk(id, params, Owners::default(), &mut lists);
    lists
}

/// [`named`] in `value`, whose owners are `owners` around it.
fn walk(id: &str, value: &Value, owners: Owners, lists: &mut Vec<List>) {
    match value {
        Value::Array(items) => {
            for item in items {
                walk(id, item, owners, lists);
            }
        }
        Value::Object(map) => {
            let owners = owners.within(map);
            for (key, value) in map {
                if numbers(value) {
                    if let Some(kind) = kind_of(id, key, map) {
                        let list = owners.of(kind);
                        if !lists.contains(&list) {
                            lists.push(list);
                        }
                    }
                } else {
                    walk(id, value, owners, lists);
                }
            }
        }
        _ => {}
    }
}

/// Whether `value` is a number of an item, or numbers.
fn numbers(value: &Value) -> bool {
    value.is_u64()
        || value
            .as_array()
            .is_some_and(|items| !items.is_empty() && items.iter().all(Value::is_u64))
}

/// The kind of list the number of `key` of the command `id` names (in `map`, whose `"kind"` says it for some): `None`
/// for a number that is no item's.
fn kind_of(id: &str, key: &str, map: &Map<String, Value>) -> Option<Kind> {
    use Kind::{AudioClips, AudioTracks, Buttons, Chapters, Cues, Entries, Guides, Items};
    use Kind::{Graphics, SlideAudio, Slides, SubtitleTracks, Texts, VideoClips};
    let said = map.get("kind").and_then(Value::as_str);
    Some(match key {
        "button" | "buttons" => Buttons,
        "text" | "texts" => Texts,
        "graphic" | "graphics" => Graphics,
        "slide" | "slides" => Slides,
        "chapter" | "chapters" => Chapters,
        "cue" | "cues" => Cues,
        "item" => Items,
        "entry" => Entries,
        "order" if id == "menu.reorderButtons" => Buttons,
        "up" | "down" | "left" | "right" if id == "button.setRoutes" => Buttons,
        "before" if id.starts_with("slideshow.") => Slides,
        "index" => match id {
            "menu.removeText" | "menu.threadText" | "menu.unthreadText" | "menu.setText" => Texts,
            "menu.removeGraphic" | "menu.setGraphic" => Graphics,
            "menu.moveGuide" | "menu.removeGuide" => Guides,
            "slideshow.removeAudioClip" => SlideAudio,
            "menu.setLayer" => match said? {
                "button" => Buttons,
                "text" => Texts,
                "graphic" => Graphics,
                _ => return None,
            },
            _ => return None,
        },
        "from" | "to" | "at" => match id {
            "menu.moveGraphic" => Graphics,
            "menu.threadText" => Texts,
            "playlist.addItem" | "playlist.moveItem" => Items,
            "chapterplaylist.addChapter" | "chapterplaylist.moveEntry" => Entries,
            _ => return None,
        },
        "track" => match id {
            "timeline.trimAudio"
            | "timeline.moveAudio"
            | "timeline.setAudioStream"
            | "timeline.addAudioClip"
            | "timeline.removeAudioClip"
            | "timeline.removeAudioTrack" => AudioTracks,
            "timeline.duplicateSubtitleTrack"
            | "timeline.setSubtitleGroup"
            | "timeline.removeSubtitleTrack" => SubtitleTracks,
            _ if id.starts_with("subtitle.") => SubtitleTracks,
            _ => match said? {
                "audio" => AudioTracks,
                "subtitle" => SubtitleTracks,
                _ => return None,
            },
        },
        "clip" | "clips" => match id {
            "timeline.removeVideo"
            | "timeline.trimVideo"
            | "timeline.moveVideo"
            | "timeline.setStillScale" => VideoClips,
            "timeline.trimAudio" | "timeline.moveAudio" | "timeline.removeAudioClip" => AudioClips,
            _ => match said? {
                "video" => VideoClips,
                "audio" => AudioClips,
                _ => return None,
            },
        },
        _ => return None,
    })
}

impl DiscCraftApp {
    /// M6.1695: whether an edit asked for now that names items of `named` by their numbers waits for an edit put off that
    /// may number them again (not one of the Subtitle Clip sheet's times when `follows`: those follow the clips they were
    /// typed for, M6.1693).
    pub(crate) fn numbers_wait(&self, named: &[List], follows: bool) -> bool {
        self.put_off
            .iter()
            .filter(|edit| !(follows && edit.follows_cues()))
            .any(|edit| edit.renumbers().meets(named))
    }

    /// M6.1695: the command `id` with `params` and its `copies` (for the others chosen with it) waits for an edit put off
    /// that may number again what it names ([`Self::numbers_wait`]).
    pub(crate) fn command_numbers_wait(&self, id: &str, params: &Value, copies: &[Value]) -> bool {
        let mut lists = named(id, params);
        for copy in copies {
            lists.extend(named(id, copy));
        }
        self.numbers_wait(&lists, false)
    }

    /// M6.1695: the status bar of an edit not made as it waits for those put off to number its items ([`Self::numbers_wait`]),
    /// as its error.
    pub(crate) fn refused_behind_put_off(&mut self) -> String {
        self.status = tlf!(
            "Waiting for {name}: do it again once the edits before it are made.",
            name = crate::put_off::reading_name(self.waited_paths())
        );
        self.status.clone()
    }
}

/// M6.1705: the buttons, texts and graphics of a menu as they were before an edit put off was made, with those chosen
/// (when the menu is) and the button whose text is being typed ([`DiscCraftApp::hold_numbers`]).
pub(crate) struct HeldNumbers {
    menu: disccraft_project::MenuId,
    buttons: Vec<disccraft_project::Button>,
    texts: Vec<disccraft_project::MenuText>,
    graphics: Vec<disccraft_project::MenuGraphic>,
    chosen: Option<[Vec<usize>; 3]>,
    typed: Option<usize>,
}

/// M6.1705: the numbers `chosen` of items of `before`, in `after`: each item at its number when it is still there, else
/// the first like it not taken (moved), else at its number when the list has as many items as before (the edit changed
/// the item itself); those that went are left out (`same`: whether two items are one).
fn followed<T>(
    chosen: &[usize],
    before: &[T],
    after: &[T],
    same: impl Fn(&T, &T) -> bool,
) -> Vec<usize> {
    let mut now: Vec<usize> = Vec::new();
    for &number in chosen {
        let Some(was) = before.get(number) else {
            continue;
        };
        let found = if after.get(number).is_some_and(|item| same(was, item)) {
            Some(number)
        } else if let Some(moved) = after
            .iter()
            .enumerate()
            .position(|(at, item)| same(was, item) && !now.contains(&at))
        {
            Some(moved)
        } else if after.len() == before.len() {
            Some(number)
        } else {
            None
        };
        if let Some(found) = found
            && !now.contains(&found)
        {
            now.push(found);
        }
    }
    now
}

/// M6.1705: whether two buttons are one (their routes count the buttons, so they change with the numbers: M6.1586).
fn same_button(was: &disccraft_project::Button, now: &disccraft_project::Button) -> bool {
    let mut was = was.clone();
    was.routes = now.routes;
    was == *now
}

impl DiscCraftApp {
    /// M6.1705: what the window holds by number of a menu, before an edit put off is made, for [`Self::follow_numbers`]:
    /// of the menu of the button whose text is being typed, else of the menu chosen.
    pub(crate) fn hold_numbers(&self) -> Option<HeldNumbers> {
        let typed = match &self.pending_text {
            Some(crate::app::PendingText::ButtonText { menu, button, .. }) => {
                Some((*menu, *button))
            }
            _ => None,
        };
        let chosen = match self.selection {
            crate::app::Selection::Menu(menu) => Some(menu),
            _ => None,
        };
        let menu = typed.map(|(menu, _)| menu).or(chosen)?;
        let found = self.session.project.menu(menu)?;
        Some(HeldNumbers {
            menu,
            buttons: found.buttons.clone(),
            texts: found.texts.clone(),
            graphics: found.graphics.clone(),
            chosen: (chosen == Some(menu)).then(|| {
                [
                    self.selected_buttons.clone(),
                    self.selected_texts.clone(),
                    self.selected_graphics.clone(),
                ]
            }),
            typed: typed.map(|(_, button)| button),
        })
    }

    /// M6.1705: what the window holds by number of a menu follows the items after an edit put off took items of the menu
    /// away, added or moved them ([`followed`]): the buttons, texts and graphics chosen (not when the edit chose
    /// something itself), and the button whose text is being typed in the Properties panel (its field keeps the keyboard,
    /// as after an Undo: M6.1586); a drag on the menu ends. They were chosen as the window showed the menu before the edit
    /// was made: a button chosen while the deletion of the button before it waited (behind an edit waiting for a file to be
    /// read) kept its number when the deletion was made, so that the button after it was chosen then, the arrow keys moved
    /// that one, and the text typed for the button went into it.
    pub(crate) fn follow_numbers(&mut self, held: HeldNumbers) {
        let Some(menu) = self.session.project.menu(held.menu) else {
            return;
        };
        let moved = [
            menu.buttons != held.buttons,
            menu.texts != held.texts,
            menu.graphics != held.graphics,
        ];
        let shown = self.selection == crate::app::Selection::Menu(held.menu);
        let [buttons, texts, graphics] = match held.chosen.as_ref().filter(|_| shown) {
            Some([buttons, texts, graphics]) => [
                (moved[0] && self.selected_buttons == *buttons)
                    .then(|| followed(buttons, &held.buttons, &menu.buttons, same_button)),
                (moved[1] && self.selected_texts == *texts)
                    .then(|| followed(texts, &held.texts, &menu.texts, PartialEq::eq)),
                (moved[2] && self.selected_graphics == *graphics)
                    .then(|| followed(graphics, &held.graphics, &menu.graphics, PartialEq::eq)),
            ],
            None => [None, None, None],
        };
        let typed = held.typed.filter(|_| moved[0]).map(|button| {
            followed(&[button], &held.buttons, &menu.buttons, same_button)
                .first()
                .copied()
        });
        if let Some(buttons) = buttons {
            self.selected_buttons = buttons;
        }
        if let Some(texts) = texts {
            self.selected_texts = texts;
        }
        if let Some(graphics) = graphics {
            self.selected_graphics = graphics;
        }
        if let Some(typed) = typed {
            self.follow_typed(held.menu, typed);
        }
        if !shown {
            return;
        }
        if moved[0] {
            self.canvas_drag = None;
            self.drag_rects.clear();
            self.marquee = None;
        }
        if moved[1] {
            self.text_drag = None;
        }
        if moved[2] {
            self.graphic_drag = None;
        }
        if moved.contains(&true) {
            self.choice_drag = None;
        }
    }

    /// M6.1705: the text being typed for a button of `menu` goes with the button to its number `now` ([`followed`]), or
    /// goes with it when it is gone (`None`).
    fn follow_typed(&mut self, menu: disccraft_project::MenuId, now: Option<usize>) {
        let Some(crate::app::PendingText::ButtonText {
            menu: of,
            button,
            text,
        }) = &mut self.pending_text
        else {
            return;
        };
        if *of != menu {
            return;
        }
        let Some(now) = now else {
            self.pending_text = None;
            return;
        };
        if *button == now {
            return;
        }
        *button = now;
        let text = text.clone();
        self.button_label_menu = Some(menu);
        self.button_label_button = Some(now);
        self.button_label = text;
        if self.typed_is_shown() {
            self.focus_rename = true;
        }
    }
}

/// M6.1695: what `id` with `params` and its `copies` may number again.
pub(crate) fn renumbered_by(id: &str, params: &Value, copies: &[Value]) -> Renumbers {
    copies
        .iter()
        .fold(renumbered(id, params), |renumbers, copy| {
            renumbers.and(renumbered(id, copy))
        })
}

#[cfg(test)]
mod tests {
    #![allow(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::panic,
        clippy::indexing_slicing
    )]

    use super::{Kind, List, Renumbers, kind_of, named, renumbered, renumbering};
    use serde_json::{Map, Value, json};

    /// Every edit's command (an undoable project edit) is told what it numbers again: a new one not told is taken to
    /// number every list (as Undo and Redo, which are none of them).
    #[test]
    fn every_edit_is_told_what_it_numbers_again() {
        let untold: Vec<&str> = disccraft_engine::commands()
            .iter()
            .filter(|spec| spec.journal && renumbering(spec.id).is_none())
            .map(|spec| spec.id)
            .filter(|id| !ANY_LIST.contains(id))
            .collect();
        assert!(untold.is_empty(), "not told: {untold:?}");
        for id in ANY_LIST {
            assert_eq!(renumbered(id, &json!({})), Renumbers::All, "{id}");
        }
    }

    /// The edits taken to number any list again (as they may).
    const ANY_LIST: &[&str] = &[
        "asset.setComposition",
        "asset.setPath",
        "disc.setKind",
        "disc.setStandard",
        "library.chapterIndex",
        "project.remove",
        "project.removeFolder",
        "edit.undo",
        "edit.redo",
    ];

    /// The numbers of a list's items in the parameters of every edit (an `index`, or a number of a clip, track, subtitle,
    /// chapter, a route, a place in a list, as its parameters say) are known for what they name: a new parameter that names
    /// an item by its number is not missed.
    #[test]
    fn every_number_of_an_item_an_edit_takes_is_known() {
        let keyed = regex_free_keys;
        let mut missed = Vec::new();
        for spec in disccraft_engine::commands()
            .iter()
            .filter(|spec| spec.journal)
        {
            let asked = spec.params.split('→').next().unwrap_or_default();
            for key in keyed(asked) {
                let known = [
                    "button", "text", "graphic", "audio", "subtitle", "video", "chapter",
                ]
                .iter()
                .any(|said| {
                    let mut map = Map::new();
                    let _ = map.insert("kind".to_owned(), Value::from(*said));
                    kind_of(spec.id, &key, &map).is_some()
                });
                if !known && !NOT_ITEMS.contains(&(spec.id, key.as_str())) {
                    missed.push(format!("{} {key}", spec.id));
                }
            }
        }
        assert!(missed.is_empty(), "not known: {missed:?}");
    }

    /// Numbers of the parameters that are no item's: the characters of a text, the left edge of what is pasted.
    const NOT_ITEMS: &[(&str, &str)] = &[
        ("menu.setText", "from"),
        ("menu.setText", "to"),
        ("menu.pasteObjects", "left"),
    ];

    /// The keys of `params` (a command's description of them) that take an item's number: typed `index` (or `[index`), or
    /// `n` or `number` for the keys that name items so.
    fn regex_free_keys(params: &str) -> Vec<String> {
        const NUMBERED: &[&str] = &[
            "index", "from", "to", "at", "clip", "track", "cue", "chapter", "up", "down", "left",
            "right",
        ];
        let mut keys = Vec::new();
        let mut rest = params;
        while let Some(start) = rest.find('"') {
            let after = &rest[start + 1..];
            let Some(end) = after.find('"') else {
                break;
            };
            let key = &after[..end];
            let tail = after[end + 1..].trim_start_matches('?');
            rest = &after[end + 1..];
            let Some(typed) = tail.strip_prefix(':') else {
                continue;
            };
            let typed = typed.trim_start().trim_start_matches('[');
            let word: String = typed
                .chars()
                .take_while(char::is_ascii_alphabetic)
                .collect();
            let names =
                word == "index" || ((word == "n" || word == "number") && NUMBERED.contains(&key));
            if names && !keys.iter().any(|known: &String| known == key) {
                keys.push(key.to_owned());
            }
        }
        keys
    }

    /// What the parameters name: an edit's own lists, of whose they are, and those of its links.
    #[test]
    fn what_an_edit_names_by_numbers_is_read_from_its_parameters() {
        let list = |kind, of| List { kind, of };
        let cases = [
            (
                "button.setLabel",
                json!({ "menu": 4, "button": 2, "label": "Go" }),
                vec![list(Kind::Buttons, Some(4))],
            ),
            (
                "button.setLink",
                json!({ "menu": 4, "button": 0, "target": { "timeline": 7, "chapter": 3 } }),
                vec![list(Kind::Buttons, Some(4)), list(Kind::Chapters, Some(7))],
            ),
            (
                "nav.setFirstPlay",
                json!({ "target": { "chapterPlaylist": 9, "entry": 1 } }),
                vec![list(Kind::Entries, Some(9))],
            ),
            (
                "nav.setFirstPlay",
                json!({ "target": { "menu": 5 } }),
                vec![],
            ),
            (
                "button.setRects",
                json!({ "menu": 4, "rects": [{ "button": 1, "rect": { "x": 0, "y": 0, "w": 9, "h": 9 } }] }),
                vec![list(Kind::Buttons, Some(4))],
            ),
            (
                "menu.setLayer",
                json!({ "menu": 4, "kind": "text", "index": 1 }),
                vec![list(Kind::Texts, Some(4))],
            ),
            (
                "menu.moveGraphic",
                json!({ "menu": 4, "from": 1, "to": 0 }),
                vec![list(Kind::Graphics, Some(4))],
            ),
            (
                "subtitle.placeCues",
                json!({ "timeline": 3, "tracks": [{ "asset": 8, "track": 1, "cues": [{ "cue": 0, "start": 0, "end": 9 }] }] }),
                vec![list(Kind::SubtitleTracks, Some(3)), list(Kind::Cues, None)],
            ),
            (
                "timeline.clearClips",
                json!({ "timeline": 3, "clips": [{ "kind": "audio", "track": 0, "clip": 2 }, { "kind": "chapter", "chapter": 1 }] }),
                vec![
                    list(Kind::AudioClips, Some(3)),
                    list(Kind::AudioTracks, Some(3)),
                    list(Kind::Chapters, Some(3)),
                ],
            ),
            (
                "chapterplaylist.addChapter",
                json!({ "chapterPlaylist": 2, "chapter": 4, "at": 0 }),
                vec![list(Kind::Entries, Some(2)), list(Kind::Chapters, None)],
            ),
            (
                "timeline.trimVideo",
                json!({ "timeline": 3, "clip": 1, "edge": "in", "time": 900 }),
                vec![list(Kind::VideoClips, Some(3))],
            ),
            ("disc.setName", json!({ "name": "Disc" }), vec![]),
            ("timeline.create", json!({ "asset": 4 }), vec![]),
            (
                "timeline.addAudioTrack",
                json!({ "timeline": 3, "asset": 4, "stream": 1 }),
                vec![],
            ),
            (
                "button.setStreams",
                json!({ "menu": 4, "button": 1, "audio": 2, "subtitle": 3 }),
                vec![list(Kind::Buttons, Some(4))],
            ),
        ];
        for (id, params, wanted) in cases {
            let mut found = named(id, &params);
            let mut wanted = wanted;
            let key = |list: &List| format!("{list:?}");
            found.sort_by_key(key);
            wanted.sort_by_key(key);
            assert_eq!(found, wanted, "{id} {params}");
        }
    }

    /// What an edit may number again meets what another names: of the same kind of list, and whose (or any).
    #[test]
    fn what_is_numbered_again_meets_what_is_named_of_the_same_list() {
        let deleted = renumbered("menu.removeButtons", &json!({ "menu": 4, "buttons": [0] }));
        let label = |menu: u64| {
            named(
                "button.setLabel",
                &json!({ "menu": menu, "button": 1, "label": "Go" }),
            )
        };
        let chapter = renumbered(
            "timeline.addChapter",
            &json!({ "timeline": 3, "time": 900 }),
        );
        let cue = named(
            "subtitle.setCue",
            &json!({ "asset": 8, "cue": 0, "start": 0 }),
        );
        let linked = named(
            "button.setLink",
            &json!({ "menu": 5, "button": 0, "target": { "timeline": 3, "chapter": 2 } }),
        );
        let met = (
            deleted.meets(&label(4)),
            deleted.meets(&label(5)),
            chapter.meets(&label(4)),
            chapter.meets(&cue),
            chapter.meets(&linked),
            renumbered("subtitle.placeCues", &json!({})).meets(&cue),
            renumbered("edit.undo", &json!({})).meets(&cue),
            renumbered("edit.undo", &json!({})).meets(&[]),
            renumbered("disc.setName", &json!({ "name": "Disc" })).meets(&label(4)),
        );
        assert_eq!(
            met,
            (true, false, false, false, true, true, true, false, false)
        );
    }
}
