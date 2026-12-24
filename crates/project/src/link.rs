use crate::ids::{MenuId, TimelineId};
use crate::model::SubtitleDefault;
use serde::{Deserialize, Serialize};

/// A navigation target used by first play, end actions, buttons, and links.
#[derive(Clone, Debug, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(try_from = "LinkRepr", into = "LinkRepr")]
pub enum Link {
    /// No target has been assigned.
    #[default]
    NotSet,
    /// Stop playback.
    Stop,
    /// Return to the last menu.
    LastMenu,
    /// Go back to the title at the point the menu was called from it (M6.528; Encore's Resume). Only a menu's
    /// buttons and end action can resume: a menu shown from a title with the remote's Menu key returns to it.
    Resume,
    /// A chapter in a timeline.
    Timeline {
        /// Target timeline id.
        id: TimelineId,
        /// Chapter index, defaulting to zero.
        chapter: u32,
    },
    /// A menu, optionally with a selected button.
    Menu {
        /// Target menu id.
        id: MenuId,
        /// Optional button index.
        button: Option<u32>,
    },
    /// A playlist.
    Playlist {
        /// Playlist id.
        id: u64,
    },
    /// A chapter playlist, from its start or from one of its entries (M6.1266: Encore links to an entry, which plays from
    /// there to the end of the list; docs/encore-behavior.md 9.50).
    ChapterPlaylist {
        /// Chapter playlist id.
        id: u64,
        /// The entry it plays from (zero-based, an index into the list's entries, so it tells repeated chapters apart);
        /// `None` is the whole list. It follows its entry when the list changes.
        entry: Option<u32>,
    },
    /// A slideshow.
    Slideshow {
        /// Slideshow id.
        id: u64,
    },
}

impl Link {
    /// Whether no target is set (what a link field leaves out when saved).
    #[must_use]
    pub fn is_not_set(&self) -> bool {
        *self == Self::NotSet
    }

    /// Whether it plays a title (a timeline, a slideshow, a playlist or a chapter playlist): only then does the
    /// override beside it (Encore's Override, where to go when that title is over) count.
    #[must_use]
    pub fn plays_title(&self) -> bool {
        matches!(
            self,
            Self::Timeline { .. }
                | Self::Slideshow { .. }
                | Self::Playlist { .. }
                | Self::ChapterPlaylist { .. }
        )
    }

    /// Whether the disc's Title button can go there, as in Encore (M6.1265, docs/encore-behavior.md 9.49): a menu or
    /// one of its buttons, a timeline from its start, a slideshow, a playlist, a whole chapter playlist, Stop, or
    /// nothing. Encore refuses a later chapter of a timeline, an entry of a chapter playlist (M6.1266, 9.50), Return to
    /// Last Menu and Resume.
    #[must_use]
    pub fn suits_title_button(&self) -> bool {
        !matches!(
            self,
            Self::LastMenu
                | Self::Resume
                | Self::Timeline { chapter: 1.., .. }
                | Self::ChapterPlaylist { entry: Some(_), .. }
        )
    }

    /// Whether the disc's Main Timeline names it as it is (M6.1310): a timeline from its start or a whole chapter
    /// playlist ([`crate::Project::set_main_timeline`] takes the others' timeline or list).
    #[must_use]
    pub fn suits_main_timeline(&self) -> bool {
        matches!(
            self,
            Self::Timeline { chapter: 0, .. } | Self::ChapterPlaylist { entry: None, .. }
        )
    }

    /// A link to chapter playlist `id` as a whole (M6.1266).
    #[must_use]
    pub fn chapter_playlist(id: u64) -> Self {
        Self::ChapterPlaylist { id, entry: None }
    }
}

/// The audio track and the subtitle a link selects before it jumps (Encore's Specify Link "Audio" / "Subtitle"): an end
/// action's and an override's (M6.1256), a button's override's, the disc's override's, the Title button's, a Menu
/// Remote's and a playlist's items' (M6.1262). A button's own link's are its own fields (`Button::audio` / `subtitle`,
/// M6.118), the disc's first play's are the disc's Set Audio / Set Subtitle. Plain numbers, as in Encore's lists: they are not tied to the
/// tracks of the target, and removing a track changes none of them (docs/encore-behavior.md 9.41).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LinkStreams {
    /// The audio track (1 to 8); `None` leaves the player's choice.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub audio: Option<u8>,
    /// The subtitle: no change, off, or track 1 to 32.
    #[serde(default, skip_serializing_if = "SubtitleDefault::is_no_change")]
    pub subtitle: SubtitleDefault,
}

impl LinkStreams {
    /// Whether it selects nothing (what a project file leaves out).
    #[must_use]
    pub fn is_no_change(&self) -> bool {
        self.audio.is_none() && self.subtitle.is_no_change()
    }
}

#[derive(Deserialize, Serialize)]
#[serde(untagged)]
enum LinkRepr {
    Name(String),
    Obj(LinkObj),
}

#[derive(Default, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct LinkObj {
    #[serde(skip_serializing_if = "Option::is_none")]
    timeline: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    chapter: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    menu: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    button: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    playlist: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    chapter_playlist: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    entry: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    slideshow: Option<u64>,
}

impl TryFrom<LinkRepr> for Link {
    type Error = String;

    fn try_from(repr: LinkRepr) -> Result<Self, Self::Error> {
        match repr {
            LinkRepr::Name(name) => match name.as_str() {
                "notSet" => Ok(Link::NotSet),
                "stop" => Ok(Link::Stop),
                "lastMenu" => Ok(Link::LastMenu),
                "resume" => Ok(Link::Resume),
                _ => Err(format!("unknown link name `{name}`")),
            },
            LinkRepr::Obj(obj) => {
                let target_count = usize::from(obj.timeline.is_some())
                    + usize::from(obj.menu.is_some())
                    + usize::from(obj.playlist.is_some())
                    + usize::from(obj.chapter_playlist.is_some())
                    + usize::from(obj.slideshow.is_some());
                if target_count != 1 {
                    return Err("exactly one link target key must be present".to_string());
                }
                if obj.chapter.is_some() && obj.timeline.is_none() {
                    return Err("chapter requires timeline".to_string());
                }
                if obj.button.is_some() && obj.menu.is_none() {
                    return Err("button requires menu".to_string());
                }
                if obj.entry.is_some() && obj.chapter_playlist.is_none() {
                    return Err("entry requires chapterPlaylist".to_string());
                }

                if let Some(id) = obj.timeline {
                    return Ok(Link::Timeline {
                        id: TimelineId(id),
                        chapter: obj.chapter.unwrap_or(0),
                    });
                }
                if let Some(id) = obj.menu {
                    return Ok(Link::Menu {
                        id: MenuId(id),
                        button: obj.button,
                    });
                }
                if let Some(id) = obj.playlist {
                    return Ok(Link::Playlist { id });
                }
                if let Some(id) = obj.chapter_playlist {
                    return Ok(Link::ChapterPlaylist {
                        id,
                        entry: obj.entry,
                    });
                }
                if let Some(id) = obj.slideshow {
                    return Ok(Link::Slideshow { id });
                }

                Err("exactly one link target key must be present".to_string())
            }
        }
    }
}

impl From<Link> for LinkRepr {
    fn from(link: Link) -> Self {
        match link {
            Link::NotSet => LinkRepr::Name("notSet".to_string()),
            Link::Stop => LinkRepr::Name("stop".to_string()),
            Link::LastMenu => LinkRepr::Name("lastMenu".to_string()),
            Link::Resume => LinkRepr::Name("resume".to_string()),
            Link::Timeline { id, chapter } => LinkRepr::Obj(LinkObj {
                timeline: Some(id.0),
                chapter: (chapter != 0).then_some(chapter),
                ..Default::default()
            }),
            Link::Menu { id, button } => LinkRepr::Obj(LinkObj {
                menu: Some(id.0),
                button,
                ..Default::default()
            }),
            Link::Playlist { id } => LinkRepr::Obj(LinkObj {
                playlist: Some(id),
                ..Default::default()
            }),
            Link::ChapterPlaylist { id, entry } => LinkRepr::Obj(LinkObj {
                chapter_playlist: Some(id),
                entry,
                ..Default::default()
            }),
            Link::Slideshow { id } => LinkRepr::Obj(LinkObj {
                slideshow: Some(id),
                ..Default::default()
            }),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Link;
    use crate::ids::{MenuId, TimelineId};
    use serde_json::{from_str, to_string};

    #[test]
    fn titles_are_what_a_link_can_play() {
        let timeline = Link::Timeline {
            id: TimelineId(1),
            chapter: 0,
        };
        let titles = [
            timeline,
            Link::Slideshow { id: 2 },
            Link::Playlist { id: 3 },
            Link::chapter_playlist(4),
            Link::ChapterPlaylist {
                id: 4,
                entry: Some(2),
            },
        ];
        assert!(titles.iter().all(Link::plays_title));
        let menu = Link::Menu {
            id: MenuId(5),
            button: None,
        };
        let others = [Link::NotSet, Link::Stop, Link::LastMenu, Link::Resume, menu];
        assert!(!others.iter().any(Link::plays_title));
    }

    /// M6.1265: the Title button takes what Encore's does: a menu or its button, a whole timeline, the other titles,
    /// Stop or nothing; never a later chapter, Return to Last Menu nor Resume.
    #[test]
    fn the_title_button_takes_what_encores_does() {
        let taken = [
            Link::NotSet,
            Link::Stop,
            Link::Menu {
                id: MenuId(5),
                button: Some(2),
            },
            Link::Timeline {
                id: TimelineId(1),
                chapter: 0,
            },
            Link::Slideshow { id: 2 },
            Link::Playlist { id: 3 },
            Link::chapter_playlist(4),
        ];
        assert!(taken.iter().all(Link::suits_title_button));
        // M6.1266: nor an entry of a chapter playlist, not even its first.
        let refused = [
            Link::LastMenu,
            Link::Resume,
            Link::Timeline {
                id: TimelineId(1),
                chapter: 1,
            },
            Link::ChapterPlaylist {
                id: 4,
                entry: Some(0),
            },
        ];
        assert!(!refused.iter().any(Link::suits_title_button));
    }

    #[test]
    fn json_round_trip() {
        let cases: [(&str, Link); 12] = [
            ("\"notSet\"", Link::NotSet),
            ("\"stop\"", Link::Stop),
            ("\"lastMenu\"", Link::LastMenu),
            ("\"resume\"", Link::Resume),
            (
                "{\"timeline\":2,\"chapter\":1}",
                Link::Timeline {
                    id: TimelineId(2),
                    chapter: 1,
                },
            ),
            (
                "{\"timeline\":2}",
                Link::Timeline {
                    id: TimelineId(2),
                    chapter: 0,
                },
            ),
            (
                "{\"menu\":4,\"button\":0}",
                Link::Menu {
                    id: MenuId(4),
                    button: Some(0),
                },
            ),
            ("{\"playlist\":5}", Link::Playlist { id: 5 }),
            ("{\"chapterPlaylist\":6}", Link::chapter_playlist(6)),
            (
                "{\"chapterPlaylist\":6,\"entry\":0}",
                Link::ChapterPlaylist {
                    id: 6,
                    entry: Some(0),
                },
            ),
            (
                "{\"chapterPlaylist\":6,\"entry\":3}",
                Link::ChapterPlaylist {
                    id: 6,
                    entry: Some(3),
                },
            ),
            ("{\"slideshow\":7}", Link::Slideshow { id: 7 }),
        ];

        for (json, expected) in cases {
            let parsed = from_str::<Link>(json).unwrap_or(Link::NotSet);
            assert_eq!(parsed, expected);
            let serialized = to_string(&parsed).unwrap_or_default();
            assert_eq!(serialized, json);
        }
    }

    #[test]
    fn invalid_objects_and_names() {
        assert!(from_str::<Link>(r#"{"timeline":2,"menu":3}"#).is_err());
        assert!(from_str::<Link>("\"bogus\"").is_err());
        // M6.1266: an entry belongs to a chapter playlist.
        assert!(from_str::<Link>(r#"{"timeline":2,"entry":1}"#).is_err());
        assert!(from_str::<Link>(r#"{"entry":1}"#).is_err());
    }
}
