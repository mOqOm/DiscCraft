//! The Blu-ray (HDMV) navigation of a built `BDMV` folder, run for the preview: the index table, the movie
//! objects, each playlist's chapters and the interactive graphics (menus and pop-up menus) of its clip, and a
//! small HDMV interpreter over them.
//!
//! The interpreter runs the commands the Blu-ray build writes (BD-ROM Part 3, the HDMV navigation commands): the
//! branches (GoTo, JumpObject, CallObject, JumpTitle, PlayPL, PlayPL at a mark, Resume), the compares, the GPR Set
//! commands (Move, Add, Sub, Mul) and the SetSystem commands SetStream and SetButtonPage. Others are an error. A movie
//! object that plays a playlist waits there; when the playlist ends ([`BdVm::finish`]) the object goes on from the
//! next command. A menu is the interactive composition of the playing playlist's clip: the arrows move between the
//! buttons by their neighbours, Enter runs the button's commands. A button's SetButtonPage turns the menu to that
//! page (and button) at once (M10.25), and a button that is selected when a menu or page comes up and has
//! auto-action runs its commands then (a menu's pages in one composition start with such a button that picks the
//! page). A pop-up composition is shown with the pop-up key over the playing title.

use std::collections::BTreeMap;
use std::path::Path;

use disccraft_bdmv::index::read_index;
use disccraft_bdmv::mobj::{MovieObject, read_movie_objects};
use disccraft_bdmv::outline::read_outline;
use disccraft_pgs::PaletteEntry;
use disccraft_pgs::ig::{IgObject, IgPage};

use crate::files::DiscFiles;
use crate::{Key, VmError};

/// How much of a clip the loader reads for its interactive graphics: a menu clip is short, and a title's pop-up
/// menu is multiplexed at its start.
const IG_SCAN_BYTES: usize = 16 * 1024 * 1024;
/// The most bytes of a navigation file (index, movie objects, a playlist).
const MAX_NAVIGATION_BYTES: u64 = 16 * 1024 * 1024;
/// How many commands one key press may run before the navigation counts as looping.
const MAX_STEPS: usize = 100_000;
/// How many auto-action buttons may run one after another as menus and pages come up before the navigation counts
/// as looping.
const MAX_AUTO: usize = 1_000;
/// The GPRs an HDMV player has.
const GPR_COUNT: u32 = 4096;
/// No button.
const NO_BUTTON: u16 = 0xFFFF;
/// index.bdmv's First Playback or Top Menu without a movie object (M6.1648: Encore's First Play Stop and Title
/// Button Not Set, docs/encore-behavior.md 9.98 and 9.149).
const NO_OBJECT: u16 = 0xFFFF;
/// UO mask table fields ([`BdPlaylist::uo_mask`]): the Top Menu key, the arrows and Enter in their order, a button's number,
/// and the pop-up menu shown.
const UO_MENU_CALL: u32 = 0;
const UO_MOVE_UP: u32 = 14;
const UO_MOVE_DOWN: u32 = 15;
const UO_MOVE_LEFT: u32 = 16;
const UO_MOVE_RIGHT: u32 = 17;
const UO_ACTIVATE: u32 = 19;
const UO_SELECT_AND_ACTIVATE: u32 = 20;
const UO_POPUP_ON: u32 = 24;
/// The register operand's PSR flag.
const PSR_FLAG: u32 = 0x8000_0000;

/// A built Blu-ray disc's navigation.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BdDisc {
    /// The movie object run when the disc starts (0xFFFF: none, the disc stays stopped).
    pub first_playback: u16,
    /// The movie object of the Top Menu key (0xFFFF: none, the key does nothing).
    pub top_menu: u16,
    /// Each title's movie object (title 1 first).
    pub titles: Vec<u16>,
    /// The movie objects.
    pub objects: Vec<MovieObject>,
    /// The playlists by number.
    pub playlists: BTreeMap<u32, BdPlaylist>,
}

/// One playlist of the disc.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BdPlaylist {
    /// How many marks (chapters) it has.
    pub marks: u32,
    /// The languages (ISO 639-2) of its audio streams, in their order (stream 1 first).
    pub audio_languages: Vec<[u8; 3]>,
    /// The languages of its PG (subtitle) streams.
    pub pg_languages: Vec<[u8; 3]>,
    /// The interactive graphics of its (first) clip: a menu, or a pop-up menu over a title.
    pub menu: Option<BdMenu>,
    /// M6.1657: the user operations it prohibits while it plays: its own UO mask table (field 0 in the most significant
    /// bit), and that of its play item when it has just one.
    pub uo_mask: u64,
}

/// A playlist's interactive graphics.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct BdMenu {
    /// Shown with the pop-up key over the playing playlist, rather than always.
    pub popup: bool,
    /// The pages.
    pub pages: Vec<IgPage>,
    /// The buttons' pictures (M6.430), decoded to palette indices.
    pub objects: Vec<IgObject>,
    /// The palettes the pages use (M6.430).
    pub palettes: Vec<(u8, Vec<PaletteEntry>)>,
    /// The size of the picture the buttons are placed on (M6.430), e.g. 1920 x 1080.
    pub size: (u16, u16),
}

/// Where the disc is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum BdLocation {
    /// Nothing plays.
    #[default]
    Stopped,
    /// A playlist plays from `mark` (0-based).
    Playing {
        /// The playlist number.
        playlist: u32,
        /// The mark it plays from.
        mark: u32,
    },
}

/// The menu on screen: the playing playlist's interactive graphics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BdMenuView {
    /// The page index.
    pub page: u8,
    /// The selected button's id.
    pub button: u16,
    /// For a pop-up menu, whether it is shown.
    pub open: bool,
}

/// What the disc keeps between key presses.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct BdState {
    /// Where it is.
    pub location: BdLocation,
    /// The movie object waiting for the playing playlist to end, and the command to go on from.
    pub resume: Option<(u16, usize)>,
    /// The title the Top Menu key suspended (M6.528: its movie object has the resume intention): the object and
    /// command it waits at, and the playlist and mark it played. Branch_Resume goes back to it.
    pub suspended: Option<(u16, usize, u32, u32)>,
    /// M6.1659: the menu that was on screen then (its page and button), when it was one and not a title: Branch_Resume
    /// brings it back with that button selected.
    pub suspended_menu: Option<BdMenuView>,
    /// M6.1680: the movie object a Branch_CallObject suspended, and the command after the call, which Branch_Resume goes
    /// on from (DiscCraft's title that ends into its menu: its start). One suspension at a time: a call, the Top Menu
    /// key and a jump to a title each put away the one before (as libbluray does in VLC 3.0.24).
    pub called: Option<(u16, usize)>,
    /// The menu on screen.
    pub menu: Option<BdMenuView>,
    /// The general purpose registers that are not 0.
    pub gpr: BTreeMap<u32, u32>,
    /// PSR1: the primary audio stream (1-based).
    pub audio: u16,
    /// PSR2: the PG stream (1-based) and whether it is shown.
    pub subtitle: (bool, u16),
    /// PSR10 / PSR11: the button and page Set_ButtonPage asked the next menu for.
    pub button_page: (Option<u16>, Option<u16>),
    /// Whether the audio and the PG stream have been chosen (by the disc's SetStream, or by the player's
    /// language when a playlist first played, M6.369): until then a playlist's streams are chosen by the
    /// player's languages.
    pub chosen: (bool, bool),
    /// The player's audio and subtitle languages (PSR16 / PSR17: ISO 639-2), when it has them.
    pub languages: (Option<[u8; 3]>, Option<[u8; 3]>),
    /// M6.543: the player's parental setting (PSR13: an age in years), when it has one; without one it reads 255
    /// (no limit).
    pub parental_age: Option<u8>,
    /// M6.1447: whether the navigation has read the player's languages (PSR16 to PSR18: of the audio, the subtitles
    /// and the menus), which read 0 here: what it chose by them may be another player's choice.
    pub asked_languages: bool,
}

/// Load the navigation of a built disc: `dir` is the `BDMV` folder or the folder that holds it.
///
/// # Errors
///
/// A missing or unreadable `index.bdmv` or `MovieObject.bdmv`, or a playlist or clip that cannot be read.
pub fn load_bdmv(dir: &Path) -> Result<BdDisc, VmError> {
    load_bdmv_from(&DiscFiles::folder(dir))
}

/// [`load_bdmv`] from `files`: the `BDMV` folder's, or those of the folder or disc image that holds it (M6.631).
///
/// # Errors
///
/// As [`load_bdmv`].
pub fn load_bdmv_from(files: &DiscFiles) -> Result<BdDisc, VmError> {
    let bdmv = if files.has("index.bdmv") {
        files.clone()
    } else {
        files.sub("BDMV")
    };
    let index = read_index(&bdmv.read("index.bdmv", MAX_NAVIGATION_BYTES)?)
        .map_err(|error| VmError::Invalid(format!("index.bdmv: {}", error.0)))?;
    let objects = read_movie_objects(&bdmv.read("MovieObject.bdmv", MAX_NAVIGATION_BYTES)?)
        .map_err(|error| VmError::Invalid(format!("MovieObject.bdmv: {}", error.0)))?;
    let mut playlists = BTreeMap::new();
    for name in bdmv.names("PLAYLIST") {
        let file = Path::new(&name);
        let Some(number) = file
            .file_stem()
            .and_then(|stem| stem.to_str())
            .and_then(|stem| stem.parse::<u32>().ok())
            .filter(|_| {
                file.extension()
                    .is_some_and(|ext| ext.eq_ignore_ascii_case("mpls"))
            })
        else {
            continue;
        };
        let path = format!("PLAYLIST/{name}");
        // Any authoring tool's playlist (M6.430): the outline steps over sub-paths, angles and link points.
        let playlist = read_outline(&bdmv.read(&path, MAX_NAVIGATION_BYTES)?)
            .map_err(|error| VmError::Invalid(format!("{}: {}", bdmv.describe(&path), error.0)))?;
        let marks = u32::try_from(playlist.marks.len()).unwrap_or(u32::MAX);
        // The interactive graphics: in the first play item's clip, or (another tool's menus) in a sub-path's clip of
        // its own (sub-path type 3).
        let clip_of = |clip: &str| format!("STREAM/{clip}.m2ts");
        let mut menu = None;
        let sources = playlist
            .sub_paths
            .iter()
            .filter(|sub_path| sub_path.kind == 3 && !sub_path.clip.is_empty())
            .map(|sub_path| sub_path.clip.clone())
            .chain(playlist.items.first().map(|item| item.clip.clone()));
        for clip in sources {
            let file = clip_of(&clip);
            if bdmv.has(&file)
                && let Some(found) = clip_menu(&bdmv, &file)?
            {
                menu = Some(found);
                break;
            }
        }
        let languages = |streams: &[disccraft_bdmv::outline::OutlineStream]| -> Vec<[u8; 3]> {
            streams.iter().map(|stream| stream.language).collect()
        };
        let (audio_languages, pg_languages) = playlist
            .items
            .first()
            .map(|item| (languages(&item.audio), languages(&item.subtitles)))
            .unwrap_or_default();
        let uo_mask = match playlist.items.as_slice() {
            [item] => playlist.uo_mask | item.uo_mask,
            _ => playlist.uo_mask,
        };
        let _ = playlists.insert(
            number,
            BdPlaylist {
                marks,
                audio_languages,
                pg_languages,
                menu,
                uo_mask,
            },
        );
    }
    Ok(BdDisc {
        first_playback: index.first_playback,
        top_menu: index.top_menu,
        titles: index
            .titles
            .iter()
            .map(|title| title.movie_object)
            .collect(),
        objects,
        playlists,
    })
}

#[cfg(test)]
thread_local! {
    /// M6.1553: how many times this thread has read a clip for its interactive graphics ([`clip_menu_from`]).
    pub(crate) static IG_READS: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// The first interactive composition of a clip's IG stream, read from its start.
/// The interactive graphics of the clip at `path`: its first composition, with the objects and palettes of the
/// stream. The IG streams of a clip are on PIDs 0x1400 to 0x141F (DiscCraft writes the first).
pub(crate) fn clip_menu(files: &DiscFiles, name: &str) -> Result<Option<BdMenu>, VmError> {
    clip_menu_from(files, name, 0)
}

/// [`clip_menu`] for a player that reads the clip from byte `from` (of a source packet) on.
pub(crate) fn clip_menu_from(
    files: &DiscFiles,
    name: &str,
    from: u64,
) -> Result<Option<BdMenu>, VmError> {
    #[cfg(test)]
    IG_READS.set(IG_READS.get().saturating_add(1));
    let head = files.read_at(name, from, IG_SCAN_BYTES)?;
    let path = files.describe(name);
    for pid in disccraft_m2tsmux::IG_PID..disccraft_m2tsmux::IG_PID + 0x20 {
        let payloads = disccraft_m2tsmux::pes_payloads(&head, pid)
            .map_err(|error| VmError::Invalid(format!("{path}: {}", error.0)))?;
        if payloads.is_empty() {
            continue;
        }
        let stream = payloads.concat();
        let compositions = disccraft_pgs::read::interactive_compositions(&stream)
            .map_err(|error| VmError::Invalid(format!("{path}: {}", error.0)))?;
        if let Some(composition) = compositions.into_iter().next() {
            return Ok(Some(BdMenu {
                popup: composition.popup,
                size: (composition.width, composition.height),
                pages: composition.pages,
                objects: disccraft_pgs::read::objects(&stream),
                palettes: disccraft_pgs::read::palettes(&stream),
            }));
        }
    }
    Ok(None)
}

/// One decoded HDMV command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Command {
    Nop,
    GoTo(u32),
    JumpObject(u32),
    /// Branch_CallObject (M6.1680).
    CallObject(u32),
    JumpTitle(u32),
    /// PlayPL (at a mark): the playlist and the mark, each a number or a register (M6.430: a disc from another
    /// authoring tool plays at the mark a menu button left in a GPR).
    PlayPl(Operand, Operand),
    Compare(Compare, Operand, Operand),
    Set(SetOp, u32, Operand),
    SetStream(u32),
    SetButtonPage(u32, u32),
    /// Branch_Resume (M6.528).
    Resume,
    /// Set_PopupOff (M6.528).
    PopupOff,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Compare {
    Eq,
    Ne,
    Ge,
    Gt,
    Le,
    Lt,
    BitAnd,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum SetOp {
    Move,
    Swap,
    Add,
    Sub,
    Mul,
    Div,
    Mod,
    Rnd,
    And,
    Or,
    Xor,
    BitSet,
    BitClear,
    ShiftLeft,
    ShiftRight,
}

/// An operand: an immediate value, or a register (GPR, or PSR with its flag).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Operand {
    Immediate(u32),
    Register(u32),
}

fn decode(command: &disccraft_bdmv::mobj::NavCommand) -> Result<Command, VmError> {
    let op = command.opcode();
    let (dst, src) = (command.dst(), command.src());
    let group = (op >> 27) & 0b11;
    let subgroup = (op >> 24) & 0b111;
    let immediate_dst = op & (1 << 23) != 0;
    let immediate_src = op & (1 << 22) != 0;
    let operand = |value: u32, immediate: bool| {
        if immediate {
            Operand::Immediate(value)
        } else {
            Operand::Register(value)
        }
    };
    let unsupported = || VmError::Unsupported(format!("HDMV command {op:08x} {dst:08x} {src:08x}"));
    match (group, subgroup) {
        (0, 0) => match (op >> 16) & 0xF {
            0 => Ok(Command::Nop),
            1 => Ok(Command::GoTo(dst)),
            _ => Err(unsupported()),
        },
        (0, 1) => match (op >> 16) & 0xF {
            0 => Ok(Command::JumpObject(dst)),
            1 => Ok(Command::JumpTitle(dst)),
            2 => Ok(Command::CallObject(dst)),
            4 => Ok(Command::Resume),
            _ => Err(unsupported()),
        },
        (0, 2) => match (op >> 16) & 0xF {
            0 => Ok(Command::PlayPl(
                operand(dst, immediate_dst),
                Operand::Immediate(0),
            )),
            2 => Ok(Command::PlayPl(
                operand(dst, immediate_dst),
                operand(src, immediate_src),
            )),
            _ => Err(unsupported()),
        },
        (1, _) => {
            let compare = match (op >> 8) & 0xF {
                1 => Compare::BitAnd,
                2 => Compare::Eq,
                3 => Compare::Ne,
                4 => Compare::Ge,
                5 => Compare::Gt,
                6 => Compare::Le,
                7 => Compare::Lt,
                _ => return Err(unsupported()),
            };
            Ok(Command::Compare(
                compare,
                operand(dst, immediate_dst),
                operand(src, immediate_src),
            ))
        }
        (2, 0) => {
            // The Set operations of the HDMV navigation commands (M6.430: discs of other authoring tools mask
            // and test their registers).
            let set = match op & 0x1F {
                1 => SetOp::Move,
                2 => SetOp::Swap,
                3 => SetOp::Add,
                4 => SetOp::Sub,
                5 => SetOp::Mul,
                6 => SetOp::Div,
                7 => SetOp::Mod,
                8 => SetOp::Rnd,
                9 => SetOp::And,
                10 => SetOp::Or,
                11 => SetOp::Xor,
                12 => SetOp::BitSet,
                13 => SetOp::BitClear,
                14 => SetOp::ShiftLeft,
                15 => SetOp::ShiftRight,
                _ => return Err(unsupported()),
            };
            if immediate_dst {
                return Err(unsupported());
            }
            Ok(Command::Set(set, dst, operand(src, immediate_src)))
        }
        (2, 1) => match op & 0x1F {
            1 => Ok(Command::SetStream(dst)),
            3 => Ok(Command::SetButtonPage(dst, src)),
            7 => Ok(Command::PopupOff),
            _ => Err(unsupported()),
        },
        _ => Err(unsupported()),
    }
}

/// The HDMV interpreter over a [`BdDisc`].
#[derive(Debug)]
pub struct BdVm<'a> {
    disc: &'a BdDisc,
    state: BdState,
    /// A menu or a page has just come up: its selected button runs when it has auto-action ([`BdVm::settle`]).
    shown: bool,
}

/// What running commands came to.
enum Ran {
    /// A playlist plays (the commands wait for it).
    Playing,
    /// The commands ran out: a movie object's (`true`; playback stops, also when a button went to the object,
    /// M6.848) or a button's own (its menu stays).
    Ended(bool),
}

impl<'a> BdVm<'a> {
    /// Start the disc: its first playback object.
    ///
    /// # Errors
    ///
    /// Navigation that cannot run (see [`BdVm::press`]).
    pub fn start(disc: &'a BdDisc) -> Result<Self, VmError> {
        Self::start_with_languages(disc, (None, None))
    }

    /// [`BdVm::start`] on a player with audio and subtitle languages of its own (ISO 639-2, PSR16 / PSR17,
    /// M6.369): a playlist plays the first stream in them while the disc has chosen none.
    ///
    /// # Errors
    ///
    /// As [`BdVm::start`].
    pub fn start_with_languages(
        disc: &'a BdDisc,
        languages: (Option<[u8; 3]>, Option<[u8; 3]>),
    ) -> Result<Self, VmError> {
        Self::start_with_player(disc, languages, None)
    }

    /// [`BdVm::start_with_languages`] on a player with a parental setting (PSR13: an age in years, M6.543): a title
    /// that asks for an older age plays what the disc puts in its place, or stops.
    ///
    /// # Errors
    ///
    /// As [`BdVm::start`].
    pub fn start_with_player(
        disc: &'a BdDisc,
        languages: (Option<[u8; 3]>, Option<[u8; 3]>),
        parental_age: Option<u8>,
    ) -> Result<Self, VmError> {
        let mut vm = Self {
            disc,
            state: BdState {
                languages,
                parental_age,
                ..BdState::default()
            },
            shown: false,
        };
        if disc.first_playback != NO_OBJECT {
            vm.run_object(disc.first_playback, 0)?;
        }
        vm.settle()?;
        Ok(vm)
    }

    /// Go on from `state` (a preview between key presses).
    pub fn restore(disc: &'a BdDisc, state: BdState) -> Self {
        Self {
            disc,
            state,
            shown: false,
        }
    }

    /// A menu or page that has just come up runs its selected button when that has auto-action (as a player does
    /// when the button is selected), and so on for the menus and pages that brings up.
    fn settle(&mut self) -> Result<(), VmError> {
        for _ in 0..MAX_AUTO {
            if !std::mem::take(&mut self.shown) {
                return Ok(());
            }
            let Some((menu, view)) = self.menu() else {
                return Ok(());
            };
            let auto = menu
                .pages
                .get(usize::from(view.page))
                .and_then(|page| page.buttons.iter().find(|button| button.id == view.button))
                .is_some_and(|button| button.auto_action);
            if auto {
                self.activate(view.page, view.button)?;
            }
        }
        Err(VmError::Invalid("the navigation loops".to_string()))
    }

    /// Where the disc is and what it keeps.
    pub fn state(&self) -> &BdState {
        &self.state
    }

    /// The menu on screen and its buttons: the playing playlist's interactive graphics when they are shown (an
    /// always-on menu, or an open pop-up).
    pub fn menu(&self) -> Option<(&'a BdMenu, BdMenuView)> {
        let view = self.state.menu?;
        let menu = self.playing_menu()?;
        (!menu.popup || view.open).then_some((menu, view))
    }

    /// Whether the playing playlist has a pop-up menu.
    pub fn has_popup(&self) -> bool {
        self.playing_menu().is_some_and(|menu| menu.popup)
    }

    fn playing_menu(&self) -> Option<&'a BdMenu> {
        let BdLocation::Playing { playlist, .. } = self.state.location else {
            return None;
        };
        self.disc.playlists.get(&playlist)?.menu.as_ref()
    }

    /// A menu key: the arrows move to the selected button's neighbour (an auto-action button then runs), Enter
    /// runs the selected button's commands. Without a menu on screen nothing happens.
    ///
    /// # Errors
    ///
    /// Commands outside the supported subset, a missing object, title or playlist, or navigation that loops.
    pub fn press(&mut self, key: Key) -> Result<(), VmError> {
        self.press_key(key)?;
        self.settle()
    }

    /// M6.1662: what the selected button of the menu on screen does, whatever the playing playlist prohibits: for a reader
    /// of the disc, as the import of its menu, which asks where each button goes. [`BdVm::press`] is the viewer's, and
    /// since M6.1657 Enter does nothing where the playlist prohibits it: of a disc whose menu prohibits selecting buttons,
    /// the import found no button that played anything and refused the menu. Without a menu on screen nothing happens.
    ///
    /// # Errors
    ///
    /// As [`BdVm::press`].
    pub fn activate_selected(&mut self) -> Result<(), VmError> {
        let Some((_, view)) = self.menu() else {
            return Ok(());
        };
        self.activate(view.page, view.button)?;
        self.settle()
    }

    /// Whether the playing playlist prohibits the user operation of `field` of the UO mask table (M6.1657).
    fn prohibits(&self, field: u32) -> bool {
        self.uo_mask() & (1_u64 << 63_u32.saturating_sub(field)) != 0
    }

    /// M6.1659: the UO mask table of what plays ([`BdPlaylist::uo_mask`]); 0 while the disc is stopped. M6.1744: with the
    /// Top Menu key where the movie object that plays it masks the menu call.
    pub fn uo_mask(&self) -> u64 {
        let BdLocation::Playing { playlist, .. } = self.state.location else {
            return 0;
        };
        let masks_the_menu_call = self
            .state
            .resume
            .and_then(|(object, _)| self.disc.objects.get(usize::from(object)))
            .is_some_and(|object| object.menu_call_mask);
        let of_the_object = u64::from(masks_the_menu_call) << (63 - UO_MENU_CALL);
        let of_the_playlist = self.disc.playlists.get(&playlist);
        of_the_playlist.map_or(0, |playlist| playlist.uo_mask) | of_the_object
    }

    /// Whether the playing playlist prohibits a button's number on the remote (M6.1657).
    pub fn numbers_prohibited(&self) -> bool {
        self.prohibits(UO_SELECT_AND_ACTIVATE)
    }

    fn press_key(&mut self, key: Key) -> Result<(), VmError> {
        let Some((menu, view)) = self.menu() else {
            return Ok(());
        };
        let field = match key {
            Key::Enter => UO_ACTIVATE,
            Key::Up => UO_MOVE_UP,
            Key::Down => UO_MOVE_DOWN,
            Key::Left => UO_MOVE_LEFT,
            Key::Right => UO_MOVE_RIGHT,
        };
        if self.prohibits(field) {
            return Ok(());
        }
        let page = menu
            .pages
            .get(usize::from(view.page))
            .ok_or_else(|| VmError::Invalid("menu page does not exist".to_string()))?;
        let button = page
            .buttons
            .iter()
            .find(|button| button.id == view.button)
            .ok_or_else(|| VmError::Invalid("selected button does not exist".to_string()))?;
        let target = match key {
            Key::Enter => return self.activate(view.page, view.button),
            Key::Up => button.upper,
            Key::Down => button.lower,
            Key::Left => button.left,
            Key::Right => button.right,
        };
        let Some(next) = page.buttons.iter().find(|button| button.id == target) else {
            return Ok(());
        };
        if let Some(view) = self.state.menu.as_mut() {
            view.button = next.id;
        }
        if next.auto_action {
            return self.activate(view.page, next.id);
        }
        Ok(())
    }

    /// Run button `id`'s commands on `page`. When they end without a branch, the menu stays.
    fn activate(&mut self, page: u8, id: u16) -> Result<(), VmError> {
        let Some((menu, _)) = self.menu() else {
            return Ok(());
        };
        let commands = menu
            .pages
            .get(usize::from(page))
            .and_then(|page| page.buttons.iter().find(|button| button.id == id))
            .map(|button| {
                button
                    .commands
                    .iter()
                    .map(|bytes| disccraft_bdmv::mobj::NavCommand(*bytes))
                    .collect::<Vec<_>>()
            })
            .unwrap_or_default();
        let popup = menu.popup;
        let before = self.state.location;
        if let Ran::Ended(in_object) = self.run(&commands, None)? {
            if in_object {
                self.stop();
            }
            return Ok(());
        }
        // A pop-up closes when its button takes the disc elsewhere.
        if popup
            && self.state.location != before
            && let Some(view) = self.state.menu.as_mut()
        {
            view.open = false;
        }
        Ok(())
    }

    /// The playing playlist ends: the movie object that played it goes on.
    ///
    /// # Errors
    ///
    /// As [`BdVm::press`].
    pub fn finish(&mut self) -> Result<(), VmError> {
        match self.state.resume.take() {
            Some((object, line)) => self.run_object(object, line)?,
            None => self.stop(),
        }
        self.settle()
    }

    /// The Top Menu key: the disc's top menu object. A disc without one (0xFFFF) goes on as it was.
    ///
    /// # Errors
    ///
    /// As [`BdVm::press`].
    pub fn top_menu(&mut self) -> Result<(), VmError> {
        if self.disc.top_menu == NO_OBJECT || self.prohibits(UO_MENU_CALL) {
            return Ok(());
        }
        // M6.528: a title whose movie object has the resume intention is suspended, for Branch_Resume.
        self.state.suspended = match (self.state.location, self.state.resume) {
            (BdLocation::Playing { playlist, mark }, Some((object, line)))
                if self
                    .disc
                    .objects
                    .get(usize::from(object))
                    .is_some_and(|found| found.resume_intention) =>
            {
                Some((object, line, playlist, mark))
            }
            _ => None,
        };
        self.state.suspended_menu = self
            .menu()
            .filter(|(menu, _)| !menu.popup)
            .map(|(_, view)| view);
        self.state.called = None;
        self.run_object(self.disc.top_menu, 0)?;
        self.settle()
    }

    /// The pop-up menu key: shows or hides the playing playlist's pop-up menu. Without one, or when the playlist prohibits
    /// showing it (M6.1657), nothing happens.
    pub fn popup_key(&mut self) {
        if !self.has_popup() {
            return;
        }
        let kept_closed = self.prohibits(UO_POPUP_ON);
        if let Some(view) = self.state.menu.as_mut() {
            if kept_closed && !view.open {
                return;
            }
            view.open = !view.open;
        }
    }

    /// The chapter keys and number: play the playing playlist from `mark` (0-based; past the last mark nothing
    /// happens).
    ///
    /// # Errors
    ///
    /// When nothing plays.
    pub fn jump_mark(&mut self, mark: u32) -> Result<(), VmError> {
        let BdLocation::Playing { playlist, .. } = self.state.location else {
            return Err(VmError::Invalid("nothing plays".to_string()));
        };
        let marks = self
            .disc
            .playlists
            .get(&playlist)
            .map_or(0, |playlist| playlist.marks);
        if mark < marks.max(1) {
            self.state.location = BdLocation::Playing { playlist, mark };
        }
        Ok(())
    }

    fn stop(&mut self) {
        self.state.location = BdLocation::Stopped;
        self.state.menu = None;
        self.state.resume = None;
        self.state.suspended = None;
        self.state.suspended_menu = None;
        self.state.called = None;
    }

    /// Run movie object `object` from command `line`.
    fn run_object(&mut self, object: u16, line: usize) -> Result<(), VmError> {
        let commands = self
            .disc
            .objects
            .get(usize::from(object))
            .ok_or_else(|| VmError::Invalid(format!("movie object {object} does not exist")))?
            .commands
            .clone();
        match self.run_from(&commands, Some(object), line)? {
            Ran::Playing => Ok(()),
            Ran::Ended(_) => {
                self.stop();
                Ok(())
            }
        }
    }

    fn run(
        &mut self,
        commands: &[disccraft_bdmv::mobj::NavCommand],
        object: Option<u16>,
    ) -> Result<Ran, VmError> {
        self.run_from(commands, object, 0)
    }

    /// Run `commands` (movie object `object`'s, or a button's when `None`) from `line`.
    fn run_from(
        &mut self,
        commands: &[disccraft_bdmv::mobj::NavCommand],
        object: Option<u16>,
        line: usize,
    ) -> Result<Ran, VmError> {
        let mut commands = commands.to_vec();
        let mut object = object;
        let mut pc = line;
        for _ in 0..MAX_STEPS {
            let Some(command) = commands.get(pc) else {
                return Ok(Ran::Ended(object.is_some()));
            };
            pc = pc.saturating_add(1);
            match decode(command)? {
                Command::Nop => {}
                Command::GoTo(target) => {
                    pc = usize::try_from(target).unwrap_or(usize::MAX);
                }
                Command::JumpObject(target) => {
                    let target = u16::try_from(target)
                        .map_err(|_| VmError::Invalid("movie object out of range".to_string()))?;
                    commands = self.object_commands(target)?;
                    object = Some(target);
                    pc = 0;
                }
                Command::CallObject(target) => {
                    // M6.1680: the object that calls is put away, to go on after the call when Branch_Resume comes back
                    // (a button's own commands are not an object's: no disc of DiscCraft's calls from one).
                    let caller = object.ok_or_else(|| {
                        VmError::Unsupported("CallObject in a button's commands".to_string())
                    })?;
                    let target = u16::try_from(target)
                        .map_err(|_| VmError::Invalid("movie object out of range".to_string()))?;
                    commands = self.object_commands(target)?;
                    self.state.called = Some((caller, pc));
                    self.state.suspended = None;
                    self.state.suspended_menu = None;
                    object = Some(target);
                    pc = 0;
                }
                Command::JumpTitle(title) => {
                    // Title 0 is the Top Menu and 0xFFFF the First Playback (as PSR 4 numbers them).
                    let target = match title {
                        0 => Some(self.disc.top_menu),
                        0xFFFF => Some(self.disc.first_playback),
                        _ => usize::try_from(title)
                            .ok()
                            .and_then(|title| title.checked_sub(1))
                            .and_then(|index| self.disc.titles.get(index))
                            .copied(),
                    }
                    .ok_or_else(|| VmError::Invalid(format!("title {title} does not exist")))?;
                    // M6.1659: a jump to a title forgets what was suspended (VLC says "no suspended object" to a
                    // Branch_Resume after it); a jump to a movie object does not.
                    self.state.suspended = None;
                    self.state.suspended_menu = None;
                    self.state.called = None;
                    commands = self.object_commands(target)?;
                    object = Some(target);
                    pc = 0;
                }
                Command::PlayPl(playlist, mark) => {
                    let (playlist, mark) = (self.value(playlist), self.value(mark));
                    self.play(playlist, mark)?;
                    // A movie object waits for the playlist; a button's play leaves the waiting object as it was.
                    if let Some(object) = object {
                        self.state.resume = Some((object, pc));
                    }
                    return Ok(Ran::Playing);
                }
                Command::Compare(compare, left, right) => {
                    let (left, right) = (self.value(left), self.value(right));
                    let holds = match compare {
                        Compare::Eq => left == right,
                        Compare::Ne => left != right,
                        Compare::Ge => left >= right,
                        Compare::Gt => left > right,
                        Compare::Le => left <= right,
                        Compare::Lt => left < right,
                        Compare::BitAnd => left & right != 0,
                    };
                    // A compare that does not hold skips the next command.
                    if !holds {
                        pc = pc.saturating_add(1);
                    }
                }
                Command::Set(set, register, source) => {
                    let value = self.value(source);
                    let current = self.value(Operand::Register(register));
                    let result = match set {
                        SetOp::Move => value,
                        SetOp::Swap => {
                            // The source register takes the destination's value.
                            if let Operand::Register(other) = source {
                                self.set_register(other, current)?;
                            }
                            value
                        }
                        SetOp::Add => current.wrapping_add(value),
                        SetOp::Sub => current.saturating_sub(value),
                        SetOp::Mul => current.wrapping_mul(value),
                        SetOp::Div => current.checked_div(value).unwrap_or(current),
                        SetOp::Mod => current.checked_rem(value).unwrap_or(current),
                        // A number from 1 to `value`: the preview always takes the first.
                        SetOp::Rnd => 1,
                        SetOp::And => current & value,
                        SetOp::Or => current | value,
                        SetOp::Xor => current ^ value,
                        SetOp::BitSet => current | 1u32.checked_shl(value).unwrap_or(0),
                        SetOp::BitClear => current & !1u32.checked_shl(value).unwrap_or(0),
                        SetOp::ShiftLeft => current.checked_shl(value).unwrap_or(0),
                        SetOp::ShiftRight => current.checked_shr(value).unwrap_or(0),
                    };
                    self.set_register(register, result)?;
                }
                Command::SetStream(streams) => {
                    if streams & 0x8000_0000 != 0 {
                        self.state.audio = u16::try_from((streams >> 16) & 0x0FFF).unwrap_or(0);
                        self.state.chosen.0 = true;
                    }
                    if streams & 0x8000 != 0 {
                        self.state.chosen.1 = true;
                        self.state.subtitle = (
                            streams & 0x4000 != 0,
                            u16::try_from(streams & 0x0FFF).unwrap_or(0),
                        );
                    }
                }
                Command::Resume => {
                    // Back to the suspended title where it was; with none, nothing happens.
                    if let Some((title_object, title_line, playlist, mark)) =
                        self.state.suspended.take()
                    {
                        if let Some(view) = self.state.suspended_menu.take() {
                            self.state.button_page =
                                (Some(view.button), Some(u16::from(view.page)));
                        }
                        self.play(playlist, mark)?;
                        self.state.resume = Some((title_object, title_line));
                        return Ok(Ran::Playing);
                    }
                    // M6.1680: back to the object that called, after the call.
                    if let Some((caller, line)) = self.state.called.take() {
                        commands = self.object_commands(caller)?;
                        object = Some(caller);
                        pc = line;
                    }
                }
                Command::PopupOff => {
                    if let Some(view) = self.state.menu.as_mut() {
                        view.open = false;
                    }
                }
                Command::SetButtonPage(button, page) => {
                    let button = (button & 0x8000_0000 != 0)
                        .then(|| u16::try_from(button & 0xFFFF).unwrap_or(NO_BUTTON));
                    let page = (page & 0x8000_0000 != 0)
                        .then(|| u16::try_from(page & 0xFFFF).unwrap_or(0));
                    // A button's: the menu on screen turns to that page and button at once (M10.25). A movie
                    // object's: for the menu its next playlist brings up.
                    if object.is_none() && self.menu().is_some() {
                        self.turn_page(button, page);
                    } else {
                        if button.is_some() {
                            self.state.button_page.0 = button;
                        }
                        if page.is_some() {
                            self.state.button_page.1 = page;
                        }
                    }
                }
            }
        }
        Err(VmError::Invalid("the navigation loops".to_string()))
    }

    /// The menu on screen turns to `page` (when it has it; else stays on its page) with `button` selected (when the
    /// page has it; else the page's default, or the one selected when it names none, else its first).
    fn turn_page(&mut self, button: Option<u16>, page: Option<u16>) {
        let Some((menu, view)) = self.menu() else {
            return;
        };
        let index = page
            .filter(|page| usize::from(*page) < menu.pages.len())
            .and_then(|page| u8::try_from(page).ok())
            .unwrap_or(view.page);
        let Some(shown) = menu.pages.get(usize::from(index)) else {
            return;
        };
        let has = |id: u16| shown.buttons.iter().any(|found| found.id == id);
        let selected = button
            .filter(|id| has(*id))
            .or(Some(shown.default_selected).filter(|id| has(*id)))
            .or(Some(view.button).filter(|id| shown.default_selected == NO_BUTTON && has(*id)))
            .or_else(|| shown.buttons.first().map(|found| found.id));
        if let Some(selected) = selected
            && let Some(view) = self.state.menu.as_mut()
        {
            let changed = view.page != index || view.button != selected;
            view.page = index;
            view.button = selected;
            // Another page or button comes up selected: its auto-action runs.
            self.shown |= changed;
        }
    }

    fn object_commands(
        &self,
        object: u16,
    ) -> Result<Vec<disccraft_bdmv::mobj::NavCommand>, VmError> {
        self.disc
            .objects
            .get(usize::from(object))
            .map(|found| found.commands.clone())
            .ok_or_else(|| VmError::Invalid(format!("movie object {object} does not exist")))
    }

    /// Play `playlist` from `mark`: its menu comes up with the button (and page) Set_ButtonPage asked for, or the
    /// page's default button, or, when the page names none, the one that was selected (M6.1547: PSR 10, which stays as the
    /// menu's playlist plays again), or its first.
    fn play(&mut self, playlist: u32, mark: u32) -> Result<(), VmError> {
        let found = self
            .disc
            .playlists
            .get(&playlist)
            .ok_or_else(|| VmError::Invalid(format!("playlist {playlist} does not exist")))?;
        self.state.location = BdLocation::Playing { playlist, mark };
        // A player with a language of its own picks the first stream in it, while the disc has not chosen
        // (M6.369; as the stream selection of a player whose PSR1 / PSR2 is not set yet).
        let (audio_language, pg_language) = self.state.languages;
        let first_in = |languages: &[[u8; 3]], wanted: Option<[u8; 3]>| {
            let wanted = wanted?;
            languages
                .iter()
                .position(|language| *language == wanted)
                .and_then(|index| u16::try_from(index + 1).ok())
        };
        if !self.state.chosen.0
            && let Some(stream) = first_in(&found.audio_languages, audio_language)
        {
            self.state.audio = stream;
            self.state.chosen.0 = true;
        }
        if !self.state.chosen.1
            && let Some(stream) = first_in(&found.pg_languages, pg_language)
        {
            self.state.subtitle = (true, stream);
            self.state.chosen.1 = true;
        }
        let (button, page) = std::mem::take(&mut self.state.button_page);
        let selected = self.state.menu.map(|view| view.button);
        self.state.menu = found.menu.as_ref().and_then(|menu| {
            let index = page
                .filter(|page| usize::from(*page) < menu.pages.len())
                .unwrap_or(0);
            let shown = menu.pages.get(usize::from(index))?;
            let has = |id: u16| shown.buttons.iter().any(|button| button.id == id);
            let button = button
                .filter(|id| has(*id))
                .or(Some(shown.default_selected).filter(|id| has(*id)))
                .or(selected.filter(|id| shown.default_selected == NO_BUTTON && has(*id)))
                .or_else(|| shown.buttons.first().map(|button| button.id))?;
            Some(BdMenuView {
                page: u8::try_from(index).unwrap_or(0),
                button,
                open: false,
            })
        });
        // A menu comes up: its selected button's auto-action runs (settle).
        self.shown = self.state.menu.is_some();
        Ok(())
    }

    fn value(&mut self, operand: Operand) -> u32 {
        match operand {
            Operand::Immediate(value) => value,
            Operand::Register(register) if register & PSR_FLAG != 0 => match register & 0x7F {
                1 => u32::from(self.state.audio),
                2 => {
                    u32::from(self.state.subtitle.1)
                        | if self.state.subtitle.0 {
                            0x8000_0000
                        } else {
                            0
                        }
                }
                10 => u32::from(self.state.menu.map_or(NO_BUTTON, |view| view.button)),
                // M6.543: the player's parental setting, 255 for none.
                13 => u32::from(self.state.parental_age.unwrap_or(u8::MAX)),
                11 => u32::from(self.state.menu.map_or(0, |view| view.page)),
                16..=18 => {
                    self.state.asked_languages = true;
                    0
                }
                _ => 0,
            },
            Operand::Register(register) => self.state.gpr.get(&register).copied().unwrap_or(0),
        }
    }

    fn set_register(&mut self, register: u32, value: u32) -> Result<(), VmError> {
        if register & PSR_FLAG != 0 || register >= GPR_COUNT {
            return Err(VmError::Unsupported(format!("set register {register:#x}")));
        }
        if value == 0 {
            let _ = self.state.gpr.remove(&register);
        } else {
            let _ = self.state.gpr.insert(register, value);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::{BdDisc, BdLocation, BdMenu, BdPlaylist, BdVm};
    use crate::Key;
    use disccraft_bdmv::mobj::{MovieObject, NavCommand};
    use disccraft_pgs::ig::{IgButton, IgPage};
    use std::collections::BTreeMap;

    fn object(commands: Vec<NavCommand>) -> MovieObject {
        MovieObject {
            resume_intention: false,
            menu_call_mask: false,
            title_search_mask: false,
            commands,
        }
    }

    fn button(id: u16, down: u16, commands: Vec<NavCommand>) -> IgButton {
        IgButton {
            id,
            numeric_value: id + 1,
            auto_action: false,
            x: 0,
            y: 0,
            upper: down,
            lower: down,
            left: id,
            right: id,
            normal_object: 0,
            selected_object: 0,
            activated_object: 0,
            commands: commands.iter().map(|command| command.0).collect(),
        }
    }

    /// A disc like the build writes: first playback and top menu go to the menu object (2 + titles), which picks
    /// a button and plays the menu playlist (2); the title (playlist 1, two marks) goes back to the menu when it
    /// ends; a chapter object plays it from its second mark. The title has a pop-up of one button.
    fn disc() -> BdDisc {
        let menu_object = 3;
        let chapter_object = 4;
        let menu = BdMenu {
            popup: false,
            pages: vec![IgPage {
                id: 0,
                default_selected: 0,
                palette_id: 0,
                buttons: vec![
                    button(0, 1, vec![NavCommand::jump_title(1)]),
                    button(1, 0, vec![NavCommand::jump_object(chapter_object)]),
                ],
            }],
            objects: Vec::new(),
            palettes: Vec::new(),
            size: (1920, 1080),
        };
        let popup = BdMenu {
            popup: true,
            pages: vec![IgPage {
                id: 0,
                default_selected: 0,
                palette_id: 0,
                buttons: vec![button(0, 0, vec![NavCommand::jump_object(menu_object)])],
            }],
            objects: Vec::new(),
            palettes: Vec::new(),
            size: (1920, 1080),
        };
        let mut playlists = BTreeMap::new();
        let _ = playlists.insert(
            1,
            BdPlaylist {
                marks: 2,
                audio_languages: vec![*b"jpn", *b"eng"],
                pg_languages: vec![*b"eng"],
                menu: Some(popup),
                uo_mask: 0,
            },
        );
        let _ = playlists.insert(
            2,
            BdPlaylist {
                marks: 1,
                audio_languages: Vec::new(),
                pg_languages: Vec::new(),
                menu: Some(menu),
                uo_mask: 0,
            },
        );
        BdDisc {
            first_playback: 0,
            top_menu: 1,
            titles: vec![2],
            objects: vec![
                object(vec![NavCommand::jump_object(menu_object)]),
                object(vec![NavCommand::jump_object(menu_object)]),
                // Title 1: play, then back to the menu.
                object(vec![
                    NavCommand::play_pl(1),
                    NavCommand::jump_object(menu_object),
                ]),
                // The menu: the second button when GPR 2 says so, else the first; then play the menu.
                object(vec![
                    NavCommand::if_eq(2, 2),
                    NavCommand::set_button_page(1, 0),
                    NavCommand::set_reg(2, 0),
                    NavCommand::play_pl(2),
                ]),
                // Chapter 2 of title 1, then back to the menu with its second button.
                object(vec![
                    NavCommand::play_pl_mark(1, 1),
                    NavCommand::set_reg(2, 2),
                    NavCommand::jump_object(menu_object),
                ]),
            ],
            playlists,
        }
    }

    /// A menu of two pages in one composition, as the build writes a menu's pages (M10.26): its page 0 has one
    /// auto-action button that turns to the page (and button) GPR 4 names (page × 256 + button + 1, or page × 256
    /// for the page's default button). Page 1's button turns to page 2; page 2's first button turns back to page
    /// 1, its second plays the title. The menu object makes GPR 4 one of those values (page 1 when it is not), plays
    /// the menu, then puts the page and button on screen back into GPR 4 and plays it again.
    fn paged_disc() -> BdDisc {
        use disccraft_bdmv::mobj::PSR_OPERAND;
        let dispatcher = IgButton {
            auto_action: true,
            ..button(
                0,
                0,
                vec![
                    NavCommand::if_eq(4, 0x0201),
                    NavCommand::set_button_page(1, 2),
                    NavCommand::if_eq(4, 0x0101),
                    NavCommand::set_button_page(0, 1),
                    NavCommand::if_eq(4, 0x0100),
                    NavCommand::set_page(1),
                    NavCommand::if_eq(4, 0x0200),
                    NavCommand::set_page(2),
                ],
            )
        };
        let page = |id: u8, buttons: Vec<IgButton>| IgPage {
            id,
            default_selected: 0,
            palette_id: id,
            buttons,
        };
        let menu = BdMenu {
            popup: false,
            pages: vec![
                page(0, vec![dispatcher]),
                page(
                    1,
                    vec![button(
                        0,
                        0,
                        vec![
                            NavCommand::set_reg(4, 0x0201),
                            NavCommand::set_button_page(1, 2),
                        ],
                    )],
                ),
                page(
                    2,
                    vec![
                        button(0, 1, vec![NavCommand::set_page(1)]),
                        button(1, 0, vec![NavCommand::jump_title(1)]),
                    ],
                ),
            ],
            objects: Vec::new(),
            palettes: Vec::new(),
            size: (1920, 1080),
        };
        let mut playlists = BTreeMap::new();
        let _ = playlists.insert(
            1,
            BdPlaylist {
                marks: 1,
                ..BdPlaylist::default()
            },
        );
        let _ = playlists.insert(
            2,
            BdPlaylist {
                marks: 1,
                menu: Some(menu),
                ..BdPlaylist::default()
            },
        );
        BdDisc {
            first_playback: 0,
            top_menu: 1,
            titles: vec![2],
            objects: vec![
                object(vec![NavCommand::jump_object(3)]),
                object(vec![
                    NavCommand::set_reg(4, 0x0200),
                    NavCommand::jump_object(3),
                ]),
                object(vec![NavCommand::play_pl(1), NavCommand::jump_object(3)]),
                // The menu: GPR 4 one of the dispatcher's values (else page 1), play, then the page and button on
                // screen back into GPR 4, and again.
                object(vec![
                    NavCommand::if_eq(4, 0x0201),
                    NavCommand::goto_line(9),
                    NavCommand::if_eq(4, 0x0101),
                    NavCommand::goto_line(9),
                    NavCommand::if_eq(4, 0x0100),
                    NavCommand::goto_line(9),
                    NavCommand::if_eq(4, 0x0200),
                    NavCommand::goto_line(9),
                    NavCommand::set_reg(4, 0x0100),
                    NavCommand::play_pl(2),
                    NavCommand::move_reg(4, PSR_OPERAND | 11),
                    NavCommand::mul_reg(4, 256),
                    NavCommand::add_reg_reg(4, PSR_OPERAND | 10),
                    NavCommand::add_reg(4, 1),
                    NavCommand::goto_line(0),
                ]),
            ],
            playlists,
        }
    }

    /// M10.25: a menu's page 0 runs its auto-action button as it comes up, which turns to the page GPR 4 names; a
    /// button's Set_ButtonPage turns the menu on screen to another page at once (the playlist plays on); PSR 11
    /// is the page on screen and Set_Mul multiplies.
    /// M6.1657: the keys a playlist's UO mask table prohibits do nothing: the Top Menu key, the pop-up menu's, the arrows,
    /// Enter and the numbers. A pop-up already open still closes.
    #[test]
    fn the_keys_a_playlist_prohibits_do_nothing() -> Result<(), crate::VmError> {
        let prohibiting = |playlist: u32, fields: &[u32]| {
            let mut disc = disc();
            if let Some(found) = disc.playlists.get_mut(&playlist) {
                found.uo_mask = fields
                    .iter()
                    .fold(0, |mask, field| mask | 1 << (63 - field));
            }
            disc
        };
        let title = BdLocation::Playing {
            playlist: 1,
            mark: 0,
        };
        let free = prohibiting(1, &[]);
        let mut vm = BdVm::start(&free)?;
        vm.play(1, 0)?;
        vm.popup_key();
        assert!(vm.menu().is_some());
        let open = vm.state().clone();
        vm.top_menu()?;
        assert_ne!(vm.state().location, title);

        // The Top Menu key and the pop-up menu's.
        let disc = prohibiting(1, &[0, 24]);
        let mut vm = BdVm::start(&disc)?;
        vm.play(1, 0)?;
        vm.top_menu()?;
        assert_eq!(vm.state().location, title);
        vm.popup_key();
        assert!(vm.menu().is_none() && !vm.numbers_prohibited());
        let mut vm = BdVm::restore(&disc, open.clone());
        vm.popup_key();
        assert!(vm.menu().is_none());

        // The buttons.
        let disc = prohibiting(1, &[14, 15, 16, 17, 18, 19, 20]);
        let mut vm = BdVm::restore(&disc, open.clone());
        assert!(vm.numbers_prohibited());
        for key in [Key::Up, Key::Down, Key::Left, Key::Right, Key::Enter] {
            vm.press(key)?;
            assert_eq!(*vm.state(), open, "{key:?}");
        }
        Ok(())
    }

    #[test]
    fn a_buttons_set_button_page_turns_the_page_on_screen() -> Result<(), crate::VmError> {
        let disc = paged_disc();
        let mut vm = BdVm::start(&disc)?;
        let view = |vm: &BdVm<'_>| vm.state().menu.map(|view| (view.page, view.button));
        // GPR 4 is 0: the dispatcher turns to page 1.
        assert_eq!(view(&vm), Some((1, 0)));
        assert_eq!(
            vm.state().location,
            BdLocation::Playing {
                playlist: 2,
                mark: 0
            }
        );
        // Page 1's button: page 2, its second button, the same play of the menu.
        vm.press(Key::Enter)?;
        assert_eq!(view(&vm), Some((2, 1)));
        assert_eq!(
            vm.state().location,
            BdLocation::Playing {
                playlist: 2,
                mark: 0
            }
        );
        assert_eq!(vm.state().gpr.get(&4), Some(&0x0201));
        // Back to page 1 (its default button).
        vm.press(Key::Up)?;
        vm.press(Key::Enter)?;
        assert_eq!(view(&vm), Some((1, 0)));
        // The menu plays to its end: page 1, button 0 go into GPR 4 (1 × 256 + 0 + 1), and the next play comes
        // back to them.
        vm.finish()?;
        assert_eq!(vm.state().gpr.get(&4), Some(&0x0101));
        assert_eq!(view(&vm), Some((1, 0)));
        // The top menu asks for page 2 (its default button).
        vm.top_menu()?;
        assert_eq!(view(&vm), Some((2, 0)));
        Ok(())
    }

    /// M6.369: a player with languages of its own plays a playlist's first audio and subtitle streams in them
    /// while the disc has chosen none; without, the streams stay as they are; what the disc chose stays.
    #[test]
    fn a_players_languages_choose_the_streams() -> Result<(), crate::VmError> {
        let disc = disc();
        let mut vm = BdVm::start_with_languages(&disc, (Some(*b"eng"), Some(*b"eng")))?;
        vm.play(1, 0)?;
        assert_eq!((vm.state().audio, vm.state().subtitle), (2, (true, 1)));
        // Chosen once: a later playlist keeps them.
        vm.play(2, 0)?;
        vm.play(1, 0)?;
        assert_eq!(vm.state().audio, 2);
        let mut plain = BdVm::start(&disc)?;
        plain.play(1, 0)?;
        assert_eq!((plain.state().audio, plain.state().subtitle.0), (0, false));
        // A language the playlist does not have leaves the streams alone.
        let mut french = BdVm::start_with_languages(&disc, (Some(*b"fra"), None))?;
        french.play(1, 0)?;
        assert_eq!(french.state().audio, 0);
        Ok(())
    }

    /// M6.1447: a disc that reads the player's audio language before its menu (to choose its sound by it) says so in
    /// its state; one that does not, does not.
    #[test]
    fn reading_the_players_languages_is_kept() -> Result<(), crate::VmError> {
        use disccraft_bdmv::mobj::PSR_OPERAND;
        let mut disc = disc();
        let plain = BdVm::start(&disc)?;
        assert!(plain.menu().is_some() && !plain.state().asked_languages);
        if let Some(first) = disc.objects.get_mut(0) {
            first
                .commands
                .insert(0, NavCommand::move_reg(5, PSR_OPERAND | 16));
        }
        let asking = BdVm::start(&disc)?;
        assert!(asking.menu().is_some() && asking.state().asked_languages);
        Ok(())
    }

    /// M6.528: the Top Menu key suspends a title whose movie object has the resume intention, and the menu's
    /// Branch_Resume goes back to it where it was (its object then goes on when it ends); without the intention
    /// there is nothing to go back to and the menu stays. A pop-up's Set_PopupOff closes it over the playing title.
    #[test]
    fn resume_goes_back_to_the_suspended_title() -> Result<(), Box<dyn std::error::Error>> {
        let mut disc = disc();
        if let Some(title) = disc.objects.get_mut(2) {
            title.resume_intention = true;
        }
        let set_commands =
            |menu: &mut Option<super::BdMenu>, index: usize, commands: Vec<NavCommand>| {
                if let Some(button) = menu
                    .as_mut()
                    .and_then(|menu| menu.pages.first_mut())
                    .and_then(|page| page.buttons.get_mut(index))
                {
                    button.commands = commands.iter().map(|command| command.0).collect();
                }
            };
        if let Some(playlist) = disc.playlists.get_mut(&2) {
            set_commands(&mut playlist.menu, 1, vec![NavCommand::resume()]);
        }
        if let Some(playlist) = disc.playlists.get_mut(&1) {
            set_commands(&mut playlist.menu, 0, vec![NavCommand::popup_off()]);
        }
        let menu = BdLocation::Playing {
            playlist: 2,
            mark: 0,
        };
        let chapter_two = BdLocation::Playing {
            playlist: 1,
            mark: 1,
        };

        let mut vm = BdVm::start(&disc)?;
        vm.press(Key::Enter)?;
        vm.jump_mark(1)?;
        assert_eq!(vm.state().location, chapter_two);
        vm.top_menu()?;
        assert_eq!(vm.state().location, menu);
        vm.press(Key::Down)?;
        vm.press(Key::Enter)?;
        assert_eq!(vm.state().location, chapter_two);
        // The title's object goes on when it ends: back to the menu.
        vm.finish()?;
        assert_eq!(vm.state().location, menu);
        // Resume again: nothing is suspended now, the menu stays.
        vm.press(Key::Down)?;
        vm.press(Key::Enter)?;
        assert_eq!(vm.state().location, menu);

        // The pop-up's PopupOff closes it; the title plays on.
        vm.press(Key::Up)?;
        vm.press(Key::Enter)?;
        vm.popup_key();
        assert!(
            vm.menu()
                .is_some_and(|(menu, view)| menu.popup && view.open)
        );
        vm.press(Key::Enter)?;
        assert!(vm.menu().is_none());
        assert_eq!(
            vm.state().location,
            BdLocation::Playing {
                playlist: 1,
                mark: 0
            }
        );

        // Without the resume intention the Top Menu key ends the title: Resume has nowhere to go.
        let mut plain = disc.clone();
        if let Some(title) = plain.objects.get_mut(2) {
            title.resume_intention = false;
        }
        let mut vm = BdVm::start(&plain)?;
        vm.press(Key::Enter)?;
        vm.top_menu()?;
        vm.press(Key::Down)?;
        vm.press(Key::Enter)?;
        assert_eq!(vm.state().location, menu);
        Ok(())
    }

    /// M6.1680: a title that calls its menu as it ends (Branch_CallObject, then its own start twice, as DiscCraft's
    /// Blu-ray does) plays from its start again on the menu's Resume, as often as it comes back. A later call puts the
    /// earlier one away (a chapter's object that calls goes back to its title's start), a jump to a title forgets it,
    /// the Top Menu key's suspension goes on where it was, and a called menu that ends by itself stops the disc.
    #[test]
    fn resume_in_a_called_menu_goes_on_after_the_call() -> Result<(), Box<dyn std::error::Error>> {
        let mut disc = disc();
        let menu_object = 3;
        let again = |title| [NavCommand::jump_title(title), NavCommand::jump_title(title)];
        if let Some(title) = disc.objects.get_mut(2) {
            title.resume_intention = true;
            title.commands = vec![NavCommand::play_pl(1), NavCommand::call_object(menu_object)];
            title.commands.extend(again(1));
        }
        if let Some(chapter) = disc.objects.get_mut(4) {
            chapter.commands = vec![
                NavCommand::play_pl_mark(1, 1),
                NavCommand::set_reg(2, 2),
                NavCommand::call_object(menu_object),
            ];
            chapter.commands.extend(again(1));
        }
        // A third button, Resume, below the second.
        if let Some(page) = disc
            .playlists
            .get_mut(&2)
            .and_then(|playlist| playlist.menu.as_mut())
            .and_then(|menu| menu.pages.first_mut())
        {
            if let Some(second) = page.buttons.get_mut(1) {
                second.lower = 2;
            }
            page.buttons.push(button(2, 0, vec![NavCommand::resume()]));
        }
        let menu = BdLocation::Playing {
            playlist: 2,
            mark: 0,
        };
        let at = |mark| BdLocation::Playing { playlist: 1, mark };
        let resume = |vm: &mut BdVm<'_>| -> Result<(), crate::VmError> {
            while vm.menu().is_some_and(|(_, view)| view.button != 2) {
                vm.press(Key::Down)?;
            }
            vm.press(Key::Enter)
        };

        let mut vm = BdVm::start(&disc)?;
        vm.press(Key::Enter)?;
        for _ in 0..3 {
            vm.jump_mark(1)?;
            vm.finish()?;
            assert_eq!(vm.state().location, menu);
            assert_eq!(vm.state().called, Some((2, 2)));
            resume(&mut vm)?;
            assert_eq!(vm.state().location, at(0));
            assert_eq!(vm.state().called, None);
        }

        // A jump to a movie object keeps the call; the chapter's own call puts it away.
        vm.finish()?;
        vm.press(Key::Down)?;
        vm.press(Key::Enter)?;
        assert_eq!(vm.state().location, at(1));
        assert_eq!(vm.state().called, Some((2, 2)));
        vm.finish()?;
        assert_eq!(vm.state().location, menu);
        assert_eq!(vm.state().called, Some((4, 3)));
        resume(&mut vm)?;
        assert_eq!(vm.state().location, at(0));

        // A jump to a title forgets it: the Top Menu key's suspension goes on where the title was.
        vm.finish()?;
        while vm.menu().is_some_and(|(_, view)| view.button != 0) {
            vm.press(Key::Down)?;
        }
        vm.press(Key::Enter)?;
        assert_eq!(vm.state().called, None);
        vm.jump_mark(1)?;
        vm.top_menu()?;
        assert_eq!(vm.state().location, menu);
        resume(&mut vm)?;
        assert_eq!(vm.state().location, at(1));

        // A called menu whose object ends by itself: the disc stops, and the title does not play again.
        let mut ending = disc.clone();
        if let Some(object) = ending.objects.get_mut(3) {
            object.commands = vec![NavCommand::play_pl(2)];
        }
        let mut vm = BdVm::start(&ending)?;
        vm.press(Key::Enter)?;
        vm.finish()?;
        assert_eq!(vm.state().called, Some((2, 2)));
        vm.finish()?;
        assert_eq!(vm.state().location, BdLocation::Stopped);
        assert_eq!(vm.state().called, None);
        Ok(())
    }

    #[test]
    fn the_menu_its_buttons_the_titles_and_the_popup() -> Result<(), Box<dyn std::error::Error>> {
        let disc = disc();
        let mut vm = BdVm::start(&disc)?;
        let menu = BdLocation::Playing {
            playlist: 2,
            mark: 0,
        };
        assert_eq!(vm.state().location, menu);
        assert_eq!(vm.menu().map(|(_, view)| view.button), Some(0));

        // Down, Enter: the second button plays the title from its second mark.
        vm.press(Key::Down)?;
        assert_eq!(vm.menu().map(|(_, view)| view.button), Some(1));
        vm.press(Key::Enter)?;
        assert_eq!(
            vm.state().location,
            BdLocation::Playing {
                playlist: 1,
                mark: 1
            }
        );
        // The title's pop-up is not shown until the key.
        assert!(vm.has_popup());
        assert!(vm.menu().is_none());
        vm.popup_key();
        assert!(
            vm.menu()
                .is_some_and(|(menu, view)| menu.popup && view.open)
        );
        vm.popup_key();
        assert!(vm.menu().is_none());

        // The title ends: its chapter object sets GPR 2 and goes back to the menu, on its second button.
        vm.finish()?;
        assert_eq!(vm.state().location, menu);
        assert_eq!(vm.menu().map(|(_, view)| view.button), Some(1));
        assert!(vm.state().gpr.is_empty());

        // The first button plays title 1 from the start; the pop-up's button goes to the menu.
        vm.press(Key::Up)?;
        vm.press(Key::Enter)?;
        assert_eq!(
            vm.state().location,
            BdLocation::Playing {
                playlist: 1,
                mark: 0
            }
        );
        vm.jump_mark(1)?;
        assert_eq!(
            vm.state().location,
            BdLocation::Playing {
                playlist: 1,
                mark: 1
            }
        );
        vm.jump_mark(5)?;
        assert_eq!(
            vm.state().location,
            BdLocation::Playing {
                playlist: 1,
                mark: 1
            }
        );
        vm.popup_key();
        vm.press(Key::Enter)?;
        assert_eq!(vm.state().location, menu);

        // Top menu from anywhere; the state carries over a restore.
        vm.press(Key::Enter)?;
        let state = vm.state().clone();
        let mut again = BdVm::restore(&disc, state);
        again.top_menu()?;
        assert_eq!(again.state().location, menu);
        Ok(())
    }

    #[test]
    fn loops_and_unknown_commands_are_errors_not_hangs() {
        let mut disc = disc();
        disc.objects = vec![object(vec![NavCommand::goto_line(0)])];
        assert!(BdVm::start(&disc).is_err());
        disc.objects = vec![object(vec![NavCommand::new(0x7FFF_FFFF, 0, 0)])];
        assert!(BdVm::start(&disc).is_err());
        disc.objects = vec![object(vec![NavCommand::jump_title(9)])];
        assert!(BdVm::start(&disc).is_err());
        // An object that ends stops the disc.
        disc.objects = vec![object(vec![NavCommand::nop()])];
        assert!(BdVm::start(&disc).is_ok_and(|vm| vm.state().location == BdLocation::Stopped));
    }

    /// M6.1744: the Top Menu key does nothing while the movie object that plays masks the menu call. Before, that mask was
    /// not looked at.
    #[test]
    fn a_movie_object_that_masks_the_menu_call_keeps_playing()
    -> Result<(), Box<dyn std::error::Error>> {
        for masked in [false, true] {
            let mut disc = disc();
            for object in &mut disc.objects {
                object.menu_call_mask = masked;
            }
            let mut vm = BdVm::start(&disc)?;
            vm.press(Key::Enter)?;
            let title = vm.state().location;
            assert_eq!(vm.uo_mask() >> 63, u64::from(masked));
            vm.top_menu()?;
            assert_eq!(vm.state().location == title, masked);
        }
        Ok(())
    }

    /// M6.1648: index.bdmv's 0xFFFF (Encore's First Play Stop and Title Button Not Set, docs/encore-behavior.md
    /// 9.98 and 9.149): no First Playback leaves the disc stopped, no Top Menu leaves the Top Menu key doing nothing
    /// (the title goes on and is not suspended); a title can still start.
    #[test]
    fn no_first_playback_or_top_menu_is_no_error() -> Result<(), crate::VmError> {
        let mut disc = disc();
        disc.top_menu = 0xFFFF;
        let mut vm = BdVm::start(&disc)?;
        vm.play(1, 1)?;
        let playing = vm.state().clone();
        vm.top_menu()?;
        assert_eq!(vm.state(), &playing);
        assert_eq!(vm.state().suspended, None);
        disc.first_playback = 0xFFFF;
        let vm = BdVm::start(&disc)?;
        assert_eq!(vm.state().location, BdLocation::Stopped);
        Ok(())
    }
}
