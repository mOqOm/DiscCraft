//! ビルド結果のプレビューでのタイトルの再生（ROADMAP M6.177）。Encore のプレビューと同じく、VM がタイトルにいる
//! 間は、そのタイトルの素材（タイムラインの映像と、VM が選んでいるオーディオトラック）をそのチャプターの頭から
//! 映像と音つきで再生し、VM が表示にしている字幕を重ねる。終わったら VM のタイトルの終わり（エンドアクション）へ
//! 進む。
//!
//! M6.253: a chapter playlist's title plays its entries (chapters of its master timeline) one after another, and
//! a slideshow's title shows its slides for their durations with the show's audio clips. As an entry or a slide
//! ends, the VM is told the next chapter (`preview.chapter`), so the remote's chapter keys go on from what is on
//! screen. A slide moves with its pan and zoom as the build moves it (M6.285, the build's own motion), Scale and
//! Crop fills the frame, the transitions run across the cuts as the build mixes them (M6.286), and with the
//! subtitle stream on a slide's Create Subtitle shows (M6.287).

use crate::DiscCraftApp;
use crate::i18n::{tl, tlf};
use crate::monitor::{PreviewState, RemoteKey};
use crate::playback::{
    Ended, LEFT_BEHIND, READY_AHEAD, ReadyClip, Stretch, ready_clip, sound_follows,
};
use crate::project_preview::MotionPlay;
use disccraft_project::TransitionKind;

use disccraft_engine::{Player, PlayerAudio, PlayerStatus};
use disccraft_project::{AssetId, Project, Tick, Timeline, TimelineId};
use std::path::PathBuf;
use std::time::Instant;

#[cfg(test)]
thread_local! {
    /// M6.1568: the pictures of timelines the Project Preview showed on this thread, one for each clip (or the black up to
    /// one): where it ends on the timeline, and the time of its last picture shown; for a test to tell whether it fell
    /// behind (a clip not shown up to its last picture), and to say what was shown.
    pub(crate) static SHOWN: std::cell::RefCell<Vec<(Option<f64>, f64)>> =
        const { std::cell::RefCell::new(Vec::new()) };
    /// M6.1621: how many times a title the preview played has ended by itself on this thread (the VM told, its end action
    /// runs): for a test to tell what closed a Blu-ray's pop-up menu (a new play of the title begins with it closed).
    pub(crate) static ENDED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
    /// M6.1635: nothing is made ready ahead in the preview on this thread (a test's): what comes after a title starts when the
    /// title has ended, as on a computer that did not get to it in time.
    pub(crate) static NOTHING_READY: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// M6.1726: how many times the preview asked on this thread for the disc's video of a clip
    /// ([`disccraft_build::disc_video`]).
    pub(crate) static DISC_VIDEOS_ASKED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// プレビューで再生しているタイトル。
pub(crate) struct PreviewPlayback {
    /// 再生を始めた VM の場所（タイトル、チャプター）。
    at: (u8, u16),
    /// 再生を始めたときに VM が選んでいたオーディオと字幕（変われば今の位置から再生し直す）。
    streams: (Option<u8>, Option<u8>),
    /// 再生しているタイムライン（再生できないタイトルなら `None`）。
    timeline: Option<TimelineId>,
    /// 鳴っている音。落とすと止まる。M6.1528: 次のクリップやタイトルに渡す。
    out: Option<crate::audio_out::AudioOut>,
    /// 映像と音のデコード（終わったか、再生できないなら `None`）。
    player: Option<Player>,
    /// 最後に映したフレームとその位置（秒）。
    frame: Option<(egui::TextureHandle, f64)>,
    /// 16:9 か。
    wide: bool,
    /// 重ねる字幕トラック（タイムラインの字幕トラックの番号、0 から）。
    subtitle: Option<usize>,
    /// A chapter playlist's entries from the one playing on: the stretch of the master timeline each plays
    /// (start and end, seconds). Empty for a timeline's own title, which plays to its end.
    segments: Vec<(f64, f64)>,
    /// The entry number (from 1) of each of `segments`, in the order they play.
    entries: Vec<u16>,
    /// A slideshow's slides, when the title is one.
    slides: Option<SlidePlay>,
    /// How the slide on screen is shown now: its pan and zoom ([`disccraft_build::SlideMotion::at`]) and
    /// whether it fills the frame (Scale and Crop) rather than fitting in it.
    view: SlideView,
    /// The neighbouring slide while a transition runs at a cut.
    blend: Option<SlideBlend>,
    /// The video clip of the timeline that is playing (M6.271): what is added to a time in its file to get the
    /// time on the timeline, and where on the timeline the clip ends (`None`: at its file's end).
    clip: (f64, Option<f64>),
    /// M13.19: the chapter (from 1) of the timeline whose parental alternative plays in its place, its own video
    /// and sound from its start; then the title goes on at the next chapter.
    alternative: Option<(u16, TimelineId)>,
    /// M6.572: whether the picture is the disc's (the build's encode of the clip, or a file that goes on as it is) or
    /// the footage a build will still encode.
    pub(crate) disc_picture: DiscPicture,
    /// M6.574: whether the picture is shown a field at a time, and which field of a frame comes first (`true` the
    /// top one); `None` when whole frames are shown.
    pub(crate) fields: Option<bool>,
    /// M6.1528: how long what plays is on its clock, seconds (0 when that is not known), and what comes after it.
    length: f64,
    follows: Follows,
    /// Whether what comes next was looked at to be made ready ([`READY_AHEAD`]), and it.
    next: Option<NextUp>,
    /// The project's revision that `next` was made ready for.
    revision: u64,
    /// M6.1726: how many times `next` was made ready again once what it was made from was known ([`NextUp::provisional`]);
    /// M6.1733: up to [`MOST_MADE_AGAIN`].
    made_again: u8,
    /// M6.1621: whether it was paused (its `player` let go, the picture kept): when it is not any more, it plays on from there.
    paused: bool,
    /// Whether it was made ready before it played.
    #[cfg(test)]
    pub(crate) was_ready: bool,
}

/// Where a title goes on by itself when the stretch of it that plays is over (M6.1528).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum Follows {
    /// At this time of the same timeline: the clip there, or the gap.
    Clip(f64),
    /// At the next entry of its chapter playlist: so many are left, with that one.
    Entry(usize),
    /// Where the end action of the chapter before this one leads.
    Chapter(u16),
    /// Where the title's end action leads.
    #[default]
    End,
}

/// M6.1528: what comes after what plays, made ready: nothing, or one of these.
#[derive(Default)]
pub(crate) struct NextUp {
    /// A stretch of a timeline, and the order of its Random or Shuffle playlist.
    clip: Option<ReadyClip>,
    order: Option<Vec<u16>>,
    /// The sound of a slideshow.
    show: Option<(Player, PlayerAudio)>,
    /// A rendered motion menu.
    pub(crate) menu: Option<Box<MotionPlay>>,
    /// M6.1726: it was made with an answer that was not waited for ([`disccraft_build::NoWait`]): of a file still being
    /// read on a thread of its own, which the rates of the disc's titles depend on, and so which conversion plays.
    provisional: bool,
    /// M6.1733: when it is [`Self::provisional`], the files of the project that were still looked at on threads of their own
    /// then ([`disccraft_build::file_still_looked_at`]): it is made ready again once they are known.
    waits_on: Vec<PathBuf>,
    /// M6.1726: the disc's video of the clip of a title it plays, as found when it was made ready: what starts it at the join
    /// takes it as it is ([`DiscVideoFound`]).
    found: Option<DiscVideoFound>,
}

impl NextUp {
    /// M6.1733: whether what it was made from, when it was [`Self::provisional`], is known now: the files of the project that
    /// were looked at then are not any more (or, when none of them were, nothing is: one of another file).
    fn known_now(&self) -> bool {
        if self.waits_on.is_empty() {
            return !disccraft_build::any_still_looked_at();
        }
        !self
            .waits_on
            .iter()
            .any(|path| disccraft_build::file_still_looked_at(path))
    }

    /// A motion menu.
    pub(crate) fn of_menu(menu: MotionPlay) -> Self {
        Self {
            menu: Some(Box::new(menu)),
            ..Self::default()
        }
    }

    /// M6.1684: says whether the sound of the motion menu in it was given to follow on the output of what plays before it.
    pub(crate) fn given(&mut self, given: bool) {
        if let Some(menu) = self.menu.as_mut() {
            menu.given_as(given);
        }
    }

    /// The player that was made ready, and how long it plays.
    pub(crate) fn player(&self) -> Option<(&Player, f64)> {
        let clip = self.clip.as_ref();
        clip.map(|clip| (&clip.player, clip.stretch.seconds()))
            .or_else(|| self.show.as_ref().map(|(player, _)| (player, 0.0)))
            .or_else(|| self.menu.as_ref()?.ready())
    }
}

/// M6.1528: what a title or a menu of the preview comes after.
pub(crate) struct Before {
    pub(crate) ended: Ended,
    pub(crate) next: NextUp,
    /// Since when a pass went by: what comes next has started, or plays nothing.
    seen: Option<Instant>,
}

/// M6.1628: how long at most the output of what played is kept after that, for the end of its sound to be heard, when nothing comes
/// after it: far longer than an output says it takes to play what it takes (a second at most), for one that stopped taking.
pub(crate) const HEARD_OUT_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// M6.1733: how many times what comes next is made ready again for a stretch, once what it was made from is known
/// ([`NextUp::provisional`]): enough for a file read again (changed meanwhile), not for an answer that is not waited for again and
/// again.
const MOST_MADE_AGAIN: u8 = 3;

/// M6.1733: the media files of `project` still looked at on threads of their own ([`disccraft_build::file_still_looked_at`]), each
/// once (none when nothing is: the system is not asked about the files then).
fn looked_at_in(project: &Project) -> Vec<PathBuf> {
    if !disccraft_build::any_still_looked_at() {
        return Vec::new();
    }
    let _look = disccraft_engine::OneLook::new();
    let mut seen = std::collections::HashSet::new();
    project
        .assets
        .values()
        .map(|asset| asset.media_file().into_owned())
        .filter(|path| seen.insert(path.clone()) && disccraft_build::file_still_looked_at(path))
        .collect()
}

impl Before {
    pub(crate) fn new(ended: Ended, next: NextUp) -> Self {
        Self {
            ended,
            next,
            seen: None,
        }
    }

    /// Whether nothing comes after it, a pass having gone by (M6.1528), and its sound is heard to its end (M6.1628: its output was
    /// let go of then, and what that had not taken and played of it by then was not heard: the end of a title's sound, on a
    /// busy computer).
    fn is_over(&mut self) -> bool {
        let Some(seen) = self.seen else {
            self.seen = Some(Instant::now());
            return false;
        };
        let next = &self.next;
        let made_ready = next.clip.is_some() || next.show.is_some() || next.menu.is_some();
        let left = self
            .ended
            .out
            .as_ref()
            .is_some_and(crate::audio_out::AudioOut::sound_left);
        made_ready || !left || seen.elapsed() >= HEARD_OUT_WAIT
    }

    /// After a playback that was broken off: only its output is left, silent.
    pub(crate) fn broken_off(out: Option<crate::audio_out::AudioOut>) -> Option<Self> {
        let out = Some(out?.kept());
        let ended = Ended {
            player: None,
            out,
            length: 0.0,
            ready: None,
            left: false,
        };
        Some(Self::new(ended, NextUp::default()))
    }
}

/// What a title plays from a place on (M6.1528: worked out before it is started, also ahead).
enum TitlePlay {
    Timeline(Box<TimelinePlay>),
    /// A parental alternative (M13.19), in this timeline's title.
    Alternative(TimelineId, AssetId),
    Slides(u64),
    Nothing,
}

/// M6.1726: the disc's video of a clip as the preview found it ([`disccraft_build::disc_video`]): of which clip (its timeline,
/// and its place there), with which cache, at which edit of which document (the session's). What starts a clip that was made
/// ready to come next takes the one found then: it was asked for again at the join, on the window's thread (13 to 33 ms for a
/// title of 1,000 clips of one file, release builds, once [`disccraft_dvd::with_clip_sounds`] looked at a file once; 0.04 to
/// 0.1 s on a busy computer). A conversion made in between (a few seconds) is played from the clip after.
#[derive(Clone, Debug, PartialEq)]
struct DiscVideoFound {
    of: (TimelineId, usize, Option<PathBuf>, (u64, u64)),
    video: Option<(PathBuf, disccraft_build::DiscVideoStart)>,
}

/// A stretch of the timeline of a title, or of a chapter playlist.
struct TimelinePlay {
    id: TimelineId,
    stretch: Stretch,
    /// The audio and subtitle streams, with those that the player's languages choose.
    streams: (Option<u8>, Option<u8>),
    segments: Vec<(f64, f64)>,
    entries: Vec<u16>,
    /// The order of a Random or Shuffle playlist.
    order: Option<Vec<u16>>,
    follows: Follows,
    disc_picture: DiscPicture,
    wide: bool,
    subtitle: Option<usize>,
    /// M6.1726: the disc's video of its clip, when it was asked for.
    found: Option<DiscVideoFound>,
}

impl PreviewPlayback {
    /// What it leaves for what comes after it, `left` when its last pictures are still to come.
    fn ended(self, left: bool) -> Before {
        let (player, out, length) = match self.slides.and_then(|slides| slides.sound) {
            Some(sound) => (Some(sound.player), sound.out, sound.length),
            None => (self.player, self.out, self.length),
        };
        let ended = Ended {
            player,
            out,
            length,
            ready: None,
            left,
        };
        Before::new(ended, self.next.unwrap_or_default())
    }

    /// What plays its sound: the output, the player and its length.
    fn sound(&self) -> (Option<&crate::audio_out::AudioOut>, Option<&Player>, f64) {
        match self.slides.as_ref().map(|slides| slides.sound.as_ref()) {
            Some(Some(sound)) => (sound.out.as_ref(), Some(&sound.player), sound.length),
            Some(None) => (None, None, 0.0),
            None => (self.out.as_ref(), self.player.as_ref(), self.length),
        }
    }
}

#[cfg(test)]
impl DiscCraftApp {
    /// M6.1576: where the preview's playback is, in words, for a test that waits too long for it: where it plays and what
    /// comes after it, its picture, its player and the one made ready ([`Player::told`]), what it came after, and the
    /// status bar.
    pub(crate) fn preview_told(&self) -> String {
        let told = |player: Option<&Player>| player.map_or_else(|| "none".to_owned(), Player::told);
        let before = self.preview_before.as_ref().map(|before| {
            let ended = &before.ended;
            format!(
                "length {:.3}, left {}, player {}",
                ended.length,
                ended.left,
                told(ended.player.as_ref())
            )
        });
        let Some(playback) = self.preview_playback.as_ref() else {
            return format!(
                "no playback; motion menu {}, before {before:?}, status {:?}",
                self.preview_motion.is_some(),
                self.status
            );
        };
        let next = playback.next.as_ref().map(|next| match next.player() {
            Some((player, length)) => format!("{length:.3} s, {}", player.told()),
            None => "nothing".to_owned(),
        });
        format!(
            "at {:?}, follows {:?}, clip {:?}, length {:.3}, picture {:?}, player {}, next {next:?}, slides {}, before \
             {before:?}, status {:?}",
            playback.at,
            playback.follows,
            playback.clip,
            playback.length,
            playback.frame.as_ref().map(|(_, seconds)| *seconds),
            told(playback.player.as_ref()),
            playback.slides.is_some(),
            self.status
        )
    }
}

#[cfg(test)]
impl PreviewPlayback {
    /// M6.1635: whether it is a slideshow whose sound plays.
    pub(crate) fn plays_show_sound(&self) -> bool {
        self.slides
            .as_ref()
            .is_some_and(|slides| slides.sound.is_some())
    }

    /// Whether what comes next is ready: nothing (`None`) before it was looked at.
    pub(crate) fn has_ready(&self) -> Option<bool> {
        self.next.as_ref().map(|next| next.player().is_some())
    }

    /// Where on the timeline the clip that plays ends, and the time of the picture shown.
    pub(crate) fn end_and_place(&self) -> (Option<f64>, Option<f64>) {
        (self.clip.1, self.frame.as_ref().map(|frame| frame.1))
    }
}

impl PreviewPlayback {
    /// M6.1585: of a clip without a length of its own, how long it plays, once its file is open: its sound ends there (and what
    /// comes after it goes on from there).
    fn learn_length(&mut self) {
        if self.clip.1.is_none()
            && self.length <= 0.0
            && let Some(length) = self.player.as_ref().and_then(Player::length)
        {
            self.length = length;
            if let Some(out) = &self.out {
                out.ends(length);
            }
        }
    }
}

#[cfg(test)]
impl DiscCraftApp {
    /// M6.1585: where the clock of the slideshow that plays stopped, while the preview is paused (seconds of the show): where
    /// its sound goes on from.
    pub(crate) fn preview_show_paused_at(&self) -> Option<f64> {
        let play = self.preview_playback.as_ref()?.slides.as_ref()?;
        play.began.is_none().then_some(play.offset)
    }
}

/// What a timeline title's picture in the Project Preview is (M6.572).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum DiscPicture {
    /// Nothing to say (a slideshow, a parental alternative, nothing playing).
    #[default]
    Unknown,
    /// The disc's own picture: the build's encode of the clip (in the Build panel's cache), or a file that goes on
    /// the disc as it is.
    Disc,
    /// The footage the build will encode, not encoded yet: the disc's picture will be the encode of it.
    Source,
    /// M6.1367: the footage of the clip of asset `.1` of timeline `.0`, of which it is not known yet whether it goes on the
    /// disc as it is (H.264 whose pictures are all read for that on a thread of their own, seconds after it is imported):
    /// [`Self::Disc`] or [`Self::Source`] once it is.
    Checking(TimelineId, AssetId),
}

impl DiscPicture {
    /// The line that says so (for the preview's information and the status bar), when there is one.
    pub(crate) fn note(self) -> Option<&'static str> {
        match self {
            DiscPicture::Unknown => None,
            DiscPicture::Disc => Some(tl!("The disc's picture")),
            DiscPicture::Source => Some(tl!("Source footage (the build transcodes it)")),
            DiscPicture::Checking(..) => Some(tl!("Finding out whether the build transcodes it…")),
        }
    }
}

/// A slideshow being shown in the preview.
struct SlidePlay {
    /// Each slide: its asset, when it starts and ends (seconds of the show), and whether it stays up until the
    /// viewer moves on (manual advance).
    slides: Vec<(AssetId, f64, f64, bool)>,
    /// M6.1430: how long the show goes on in black after the last slide, to the end of its sound (seconds), and whether it is
    /// there.
    black: f64,
    in_black: bool,
    /// Each slide's pan and zoom (its own, or a random one the show asks for) and whether it fills the frame.
    looks: Vec<(Option<disccraft_build::SlideMotion>, bool, Option<f32>)>,
    /// The transition at the cut before each slide (its own, or the show's) and its length, seconds.
    cuts: Vec<(TransitionKind, f64)>,
    /// M6.1286: the options of each of those transitions.
    cut_options: Vec<disccraft_project::TransitionOptions>,
    /// M6.1286: the size of the frame the build draws the slides on (pixels), which the options are in.
    canvas: (f32, f32),
    /// The slideshow, and the slide on screen.
    show: u64,
    index: usize,
    /// The position when the clock was started (seconds of the show), and the clock (`None` while paused).
    offset: f64,
    began: Option<Instant>,
    /// The show's audio clips and their lengths (seconds), where known.
    clips: Vec<(PathBuf, Option<f64>)>,
    /// The clips start over when the last has ended.
    loop_audio: bool,
    /// The sound that plays (dropping it stops it).
    sound: Option<ShowSound>,
    /// No sound is left to play (or none can be played).
    silent: bool,
}

impl SlidePlay {
    /// Where the show ends: its last slide, and the black after it.
    fn end(&self) -> f64 {
        self.slides.last().map_or(0.0, |(_, _, end, _)| *end) + self.black
    }
}

/// The sound of a slideshow in the preview, from a place to the show's end. M6.1528: its clips one after the other in one
/// playback, as the Monitor's (each was opened when the one before had ended).
struct ShowSound {
    player: Player,
    out: Option<crate::audio_out::AudioOut>,
    /// How long it is, seconds.
    length: f64,
}

/// What a title of the disc plays.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum TitleKind {
    /// A timeline.
    Timeline(TimelineId),
    /// A slideshow (its id).
    Slideshow(u64),
    /// A chapter playlist (its id).
    ChapterPlaylist(u64),
}

/// What title `title` (from 1) plays: the titles are the timelines, then the slideshows, then the chapter
/// playlists, each in id order (as a build numbers them).
pub(crate) fn title_kind(project: &Project, title: u8) -> Option<TitleKind> {
    if let Some(id) = title_timeline(project, title) {
        return Some(TitleKind::Timeline(id));
    }
    let index = usize::from(title)
        .checked_sub(1)?
        .checked_sub(project.timelines.len())?;
    let slideshows = slideshow_ids(project);
    if let Some(id) = slideshows.get(index) {
        return Some(TitleKind::Slideshow(*id));
    }
    project
        .chapter_playlists
        .keys()
        .nth(index.checked_sub(slideshows.len())?)
        .map(|id| TitleKind::ChapterPlaylist(*id))
}

/// The most entries a Random playlist plays in the preview before its title ends (the disc plays on until stopped).
const RANDOM_PLAYS: usize = 99;

/// The order the entries `numbers` of a Random or Shuffle playlist play in the preview, from entry `first`:
/// Shuffle plays every entry once (the rest in a random order), Random a random entry each time (up to
/// [`RANDOM_PLAYS`]). `seed` makes the order.
fn play_order(
    order: disccraft_project::PlaybackOrder,
    numbers: &[u16],
    first: u16,
    seed: u64,
) -> Vec<u16> {
    let mut state = seed | 1;
    let mut next = |below: usize| -> usize {
        // xorshift64: enough to vary the order between previews.
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        usize::try_from(state % u64::try_from(below.max(1)).unwrap_or(1)).unwrap_or(0)
    };
    let mut played = vec![first];
    match order {
        disccraft_project::PlaybackOrder::Random => {
            while played.len() < RANDOM_PLAYS && !numbers.is_empty() {
                if let Some(number) = numbers.get(next(numbers.len())) {
                    played.push(*number);
                }
            }
        }
        _ => {
            let mut rest: Vec<u16> = numbers
                .iter()
                .copied()
                .filter(|number| *number != first)
                .collect();
            // Fisher-Yates.
            for index in (1..rest.len()).rev() {
                rest.swap(index, next(index + 1));
            }
            played.extend(rest);
        }
    }
    played
}

/// A seed for [`play_order`] from the clock.
fn order_seed() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(1, |since| {
            u64::try_from(since.as_nanos() % u128::from(u64::MAX)).unwrap_or(1)
        })
}

/// The stretch of `timeline` each entry of a chapter playlist plays (`chapters`: chapter numbers from 0): from
/// the chapter's point to the next chapter's (the last chapter: to the end, as infinity). Entries that name no
/// chapter are left out.
pub(crate) fn playlist_segments(timeline: &Timeline, chapters: &[u32]) -> Vec<(f64, f64)> {
    let point = |index: usize| {
        timeline
            .chapters
            .get(index)
            .map(|chapter| crate::timeline_view::ticks_to_seconds(chapter.time.0).max(0.0))
    };
    chapters
        .iter()
        .filter_map(|chapter| {
            let index = usize::try_from(*chapter).ok()?;
            let start = point(index)?;
            let end = index
                .checked_add(1)
                .and_then(point)
                .unwrap_or(f64::INFINITY);
            Some((start, end))
        })
        .collect()
}

/// When each slide of durations `seconds` starts and ends in the show.
pub(crate) fn slide_times(seconds: &[f64]) -> Vec<(f64, f64)> {
    let mut at = 0.0;
    seconds
        .iter()
        .map(|seconds| {
            let start = at;
            at += seconds.max(0.0);
            (start, at)
        })
        .collect()
}

/// The slide on screen at `position`: the last that has started (the first before the show, the last after).
pub(crate) fn slide_at(times: &[(f64, f64)], position: f64) -> usize {
    times
        .iter()
        .rposition(|(start, _)| *start <= position)
        .unwrap_or(0)
}

/// Where a slideshow stands: the slide shown, the time of the show, and whether it waits on a slide.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ShowPlace {
    /// The slide shown (0 the first).
    pub(crate) index: usize,
    /// The time of the show, in seconds.
    pub(crate) position: f64,
    /// The clock was held back to the end of the slide the VM is on (it stays up until Next).
    pub(crate) held_back: bool,
    /// The slide shown stays up past its end (Manual Advance) and has reached it: the show waits, silent, as the
    /// disc's still cell does once its pictures and sound have played. Next then goes on from where the sound
    /// stopped, not from a part already heard.
    pub(crate) waiting: bool,
}

/// Where a show whose slides span `times` (and stay up, `held`) stands at `position` seconds, with the VM on
/// slide `on` (0 the first): a held slide holds the clock at its end.
pub(crate) fn show_place(
    times: &[(f64, f64)],
    held: &[bool],
    on: usize,
    position: f64,
) -> ShowPlace {
    let is_held = |index: usize| held.get(index).copied().unwrap_or(false);
    let mut place = ShowPlace {
        index: slide_at(times, position),
        position,
        held_back: false,
        waiting: false,
    };
    if place.index > on
        && is_held(on)
        && let Some((_, end)) = times.get(on)
    {
        place = ShowPlace {
            index: on,
            position: *end,
            held_back: true,
            waiting: false,
        };
    }
    place.waiting = is_held(place.index)
        && times
            .get(place.index)
            .is_some_and(|(_, end)| place.position >= *end);
    place
}

/// モニターに映すプレビューの映像: フレーム、16:9 か、重ねる字幕。
pub(crate) struct PreviewPicture {
    pub(crate) texture: egui::TextureHandle,
    pub(crate) wide: bool,
    /// The picture is fitted into the frame in its own shape (a slide), not spread over it.
    pub(crate) fitted: bool,
    /// A slide's pan and zoom and fill at this moment.
    pub(crate) view: SlideView,
    /// The neighbouring slide while a transition runs.
    pub(crate) blend: Option<SlideBlend>,
    /// The subtitle on screen and the colour group it is drawn in.
    pub(crate) subtitle: Option<crate::subtitles::ShownSubtitle>,
}

/// How a slide is shown at one moment of the preview: its pan and zoom (scale, and the centre of the view in
/// frame widths and heights from the frame's centre), whether it fills the frame (Scale and Crop), and the shape of
/// its pixels when they are not square (width over height: Interpret Footage, or a DVD-sized still's SD pixels).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) struct SlideView {
    pub(crate) motion: Option<(f32, f32, f32)>,
    pub(crate) crop: bool,
    pub(crate) pixel: Option<f32>,
}

/// A transition between the slide on screen and its neighbour at one moment: which, how far through (0 to 1), the
/// neighbour's picture and how it is shown, and whether the slide on screen is the one coming in.
#[derive(Clone)]
pub(crate) struct SlideBlend {
    pub(crate) kind: TransitionKind,
    pub(crate) alpha: f32,
    pub(crate) texture: egui::TextureHandle,
    pub(crate) view: SlideView,
    pub(crate) current_is_to: bool,
    /// M6.1286: its options, and the size of the frame the build draws it on (pixels), which they are in.
    pub(crate) options: disccraft_project::TransitionOptions,
    pub(crate) canvas: (f32, f32),
}

/// Where a transition is at one moment of the show, as the build makes it.
#[derive(Clone, Copy, Debug, PartialEq)]
struct CutAt {
    kind: TransitionKind,
    /// How far through (0 to 1).
    alpha: f32,
    /// The neighbouring slide.
    other: usize,
    /// Whether the slide on screen is the one coming in.
    current_is_to: bool,
}

/// A show's slides and the transitions between them, as the build times them.
#[derive(Clone, Copy)]
struct Cuts<'a> {
    /// Each slide's start and end (seconds of the show).
    times: &'a [(f64, f64)],
    /// The transition before each slide and its length.
    cuts: &'a [(TransitionKind, f64)],
    /// Whether each slide stays up until Next.
    held: &'a [bool],
}

/// The kind of the transition at the cut before slide `slide` and how long it takes before and after the cut, as the
/// build makes it: centred on the cut, never more than half of either slide nor 10 seconds in all; after a slide that
/// stays up (M6.802), whole after the cut, so that the slide waits on its own picture and Next starts it.
fn cut_spans(show: Cuts<'_>, slide: usize) -> Option<(TransitionKind, f64, f64)> {
    let Cuts { times, cuts, held } = show;
    let length = |slide: usize| {
        times
            .get(slide)
            .map_or(0.0, |(start, end)| (end - start).max(0.0))
    };
    let previous = slide.checked_sub(1)?;
    let (kind, seconds) = cuts.get(slide).copied()?;
    let (before, after) = if held.get(previous).copied().unwrap_or(false) {
        (0.0, seconds.min(10.0).min(length(slide) / 2.0))
    } else {
        let half = (seconds.min(10.0) / 2.0)
            .min(length(previous) / 2.0)
            .min(length(slide) / 2.0);
        (half, half)
    };
    (kind != TransitionKind::None && after > 0.0).then_some((kind, before, after))
}

/// How far through its pan and zoom slide `slide` is at `position` (seconds of the show), as the build moves it
/// (M6.801): 0 where the transition into it begins, 1 where the one out of it ends (M6.802: its own end when it stays
/// up, for it has stopped there).
fn moment_at(show: Cuts<'_>, slide: usize, position: f64) -> f32 {
    let Some((start, end)) = show.times.get(slide).copied() else {
        return 0.0;
    };
    let before = cut_spans(show, slide).map_or(0.0, |(_, before, _)| before);
    let after = if show.held.get(slide).copied().unwrap_or(false) {
        0.0
    } else {
        cut_spans(show, slide.saturating_add(1)).map_or(0.0, |(.., after)| after)
    };
    let (first, last) = (start - before, end + after);
    if last <= first {
        return 0.0;
    }
    // `as` is exact enough for a share of a slide's time.
    ((position - first) / (last - first)).clamp(0.0, 1.0) as f32
}

/// The transition at `position` (seconds of the show) on slide `index`, as the build makes it ([`cut_spans`]).
fn transition_at(show: Cuts<'_>, index: usize, position: f64) -> Option<CutAt> {
    let (start, end) = show.times.get(index).copied()?;
    // `as` is exact enough for a share of a transition.
    if let Some((kind, before, after)) = cut_spans(show, index)
        && position < start + after
    {
        return Some(CutAt {
            kind,
            alpha: ((position - (start - before)) / (before + after)).clamp(0.0, 1.0) as f32,
            other: index.checked_sub(1)?,
            current_is_to: true,
        });
    }
    let next = index.checked_add(1)?;
    let (kind, before, after) = cut_spans(show, next)?;
    (before > 0.0 && position >= end - before).then(|| CutAt {
        kind,
        alpha: ((position - (end - before)) / (before + after)).clamp(0.0, 1.0) as f32,
        other: next,
        current_is_to: false,
    })
}

/// Draws a slideshow's picture for one moment: the slide (see [`draw_slide`]), or while a transition runs the two
/// slides as the build mixes them (a cross dissolve, a dip to black, or M6.1283 one of Encore's other transitions:
/// [`draw_transition`]).
pub(crate) fn draw_slides(
    painter: &egui::Painter,
    frame: egui::Rect,
    (texture, view): (&egui::TextureHandle, SlideView),
    blend: Option<&SlideBlend>,
) {
    let whole = (crate::theme::NO_TINT, frame);
    let Some(blend) = blend else {
        draw_slide(painter, frame, texture, view, whole);
        return;
    };
    let (from, to) = if blend.current_is_to {
        ((&blend.texture, blend.view), (texture, view))
    } else {
        ((texture, view), (&blend.texture, blend.view))
    };
    let alpha = blend.alpha.clamp(0.0, 1.0);
    // `as` saturates; the shades are bytes.
    let byte = |amount: f32| (amount.clamp(0.0, 1.0) * 255.0).round() as u8;
    match blend.kind {
        TransitionKind::None => draw_slide(painter, frame, to.0, to.1, whole),
        TransitionKind::CrossDissolve => {
            draw_slide(painter, frame, from.0, from.1, whole);
            let tint = crate::theme::white_alpha(byte(alpha));
            draw_slide(painter, frame, to.0, to.1, (tint, frame));
        }
        TransitionKind::DipToBlack => {
            if alpha < 0.5 {
                let shade = crate::theme::gray(byte(1.0 - alpha * 2.0));
                draw_slide(painter, frame, from.0, from.1, (shade, frame));
            } else {
                let shade = crate::theme::gray(byte(alpha * 2.0 - 1.0));
                draw_slide(painter, frame, to.0, to.1, (shade, frame));
            }
        }
        _ => draw_transition(painter, frame, (from, to), blend, alpha),
    }
}

/// A slide's picture and how it is shown.
type Shown<'a> = (&'a egui::TextureHandle, SlideView);

/// The cells across and down a frame turned in perspective is drawn in (each one flat).
const PERSPECTIVE_CELLS: u32 = 16;

/// M6.1283: draws Encore's other transitions from the parts the build draws them with
/// ([`disccraft_build::slide_transitions`], M6.1286 in the pixels of the frame the build draws on, `blend.canvas`, with
/// its options): the slides' frames placed (moved, squeezed, or turned in perspective) over black, or the slide
/// underneath with shapes of the slides over it (and Page Turn's page), then the border's band. Each frame's black (its
/// picture's matte) comes with it, as on the disc. M6.1291: Anti-Aliasing's soft edges as the build blends them, the
/// mesh's colours fading across each edge (the placed frames' cells cut where the blend bends, the shapes' edges with
/// bands that blend in the other slide, the border's band in strips).
fn draw_transition(
    painter: &egui::Painter,
    frame: egui::Rect,
    (from, to): (Shown<'_>, Shown<'_>),
    blend: &SlideBlend,
    alpha: f32,
) {
    use disccraft_build::slide_transitions::{self as parts, Side};
    let (width, height) = blend.canvas;
    if !(width > 0.0 && height > 0.0 && frame.width() > 0.0 && frame.height() > 0.0) {
        return;
    }
    let size = (width, height);
    let screen = Screen {
        frame,
        scale: egui::vec2(frame.width() / width, frame.height() / height),
    };
    let look = parts::Look {
        kind: disccraft_build::slide_transition(blend.kind),
        options: disccraft_build::slide_transition_options(&blend.options),
        // The frame's pixels as wide as the screen shows them (Iris Round's circle is round there).
        pixel: screen.scale.x / screen.scale.y,
        // M6.1292: a border's band in Encore's pixels for the frame; the preview shows whole frames.
        raster: parts::raster(false),
    };
    let slide = |side: Side| match side {
        Side::From => from,
        Side::To => to,
    };
    let painter = painter.with_clip_rect(frame.intersect(painter.clip_rect()));
    if let Some(layers) = parts::placed(look, alpha, size) {
        for layer in &layers {
            let cover = parts::cover(&look, layer, size);
            draw_placed(&painter, screen, slide(layer.side), layer, cover.as_ref());
        }
        draw_border(&painter, screen, look, (alpha, size));
        return;
    }
    let (texture, view) = slide(parts::base(look));
    draw_slide(
        &painter,
        frame,
        texture,
        view,
        (crate::theme::NO_TINT, frame),
    );
    let shapes = parts::shapes(look, alpha, size);
    // In their order (a page over what it turns from), each run of one slide's shapes in one mesh: their frames' black
    // first, then the slide's picture where it lies on its frame.
    let mut at = 0;
    while let Some(first) = shapes.get(at) {
        let run = shapes
            .get(at..)
            .unwrap_or_default()
            .iter()
            .take_while(|shape| shape.side == first.side)
            .count()
            .max(1);
        let group = shapes.get(at..at.saturating_add(run)).unwrap_or_default();
        draw_shapes(&painter, screen, slide(first.side), group);
        at = at.saturating_add(run);
    }
    // M6.1291: the soft edges over them, each slide's in one mesh.
    let feathers = parts::feathers(look, alpha, size);
    for side in [Side::From, Side::To] {
        let points: Vec<&[[f32; 3]]> = feathers
            .iter()
            .filter(|feather| feather.side == side)
            .map(|feather| feather.points.as_slice())
            .collect();
        if !points.is_empty() {
            draw_feathers(&painter, (screen, size), slide(side), &points);
        }
    }
    draw_border(&painter, screen, look, (alpha, size));
}

/// M6.1286: where the frame the build draws on (pixels) is on the screen.
#[derive(Clone, Copy)]
struct Screen {
    /// The frame on the screen.
    frame: egui::Rect,
    /// Points of the screen per pixel, across and down.
    scale: egui::Vec2,
}

impl Screen {
    /// Where the frame's point `[x, y]` (pixels) is on the screen.
    fn at(self, [x, y]: [f32; 2]) -> egui::Pos2 {
        self.frame.min + egui::vec2(x * self.scale.x, y * self.scale.y)
    }

    /// The part `rect` of the screen in the frame's pixels.
    fn pixels_of(self, rect: egui::Rect) -> egui::Rect {
        let pixel = |pos: egui::Pos2| {
            let along = pos - self.frame.min;
            egui::pos2(along.x / self.scale.x, along.y / self.scale.y)
        };
        egui::Rect::from_min_max(pixel(rect.min), pixel(rect.max))
    }
}

/// Draws `shapes`, all of one slide (`shown`), over what is there: their frame's black, then the picture on it.
fn draw_shapes(
    painter: &egui::Painter,
    screen: Screen,
    (texture, view): Shown<'_>,
    shapes: &[disccraft_build::slide_transitions::Shape],
) {
    let place = |shape: &disccraft_build::slide_transitions::Shape, point: [f32; 2]| {
        screen.at(shape.fold.map_or(point, |fold| fold.mirror(point)))
    };
    let mut black = egui::Mesh::default();
    for shape in shapes {
        fan(
            &mut black,
            shape.points.iter().map(|point| {
                (
                    place(shape, *point),
                    egui::epaint::WHITE_UV,
                    crate::theme::PICTURE_BLACK,
                )
            }),
        );
    }
    painter.add(egui::Shape::mesh(black));
    let Some(shown) = slide_rect(screen.frame, texture.size_vec2(), view) else {
        return;
    };
    // Where the picture lies on its frame, in the frame's pixels.
    let lies = screen.pixels_of(shown);
    if lies.width() <= 0.0 || lies.height() <= 0.0 {
        return;
    }
    let uv = |[x, y]: [f32; 2]| {
        egui::pos2(
            (x - lies.min.x) / lies.width(),
            (y - lies.min.y) / lies.height(),
        )
    };
    let mut picture = egui::Mesh::with_texture(texture.id());
    for shape in shapes {
        let cut = disccraft_build::slide_transitions::clip_to(
            &shape.points,
            (lies.min.x, lies.min.y, lies.max.x, lies.max.y),
        );
        fan(
            &mut picture,
            cut.iter()
                .map(|point| (place(shape, *point), uv(*point), crate::theme::NO_TINT)),
        );
    }
    painter.add(egui::Shape::mesh(picture));
}

/// M6.1291: draws soft edges' bands of one slide (`shown`), each point `[x, y, share]` of the frame's pixels with how
/// much of the slide shows there: its picture where the picture lies on its frame, the frame's black elsewhere (the
/// two cut apart, so that neither fades over the other).
fn draw_feathers(
    painter: &egui::Painter,
    (screen, (width, height)): (Screen, (f32, f32)),
    (texture, view): Shown<'_>,
    bands: &[&[[f32; 3]]],
) {
    use disccraft_build::slide_transitions::clip_to;
    // Where the picture lies on its frame, in the frame's pixels; none for an empty picture.
    let lies = slide_rect(screen.frame, texture.size_vec2(), view)
        .map(|shown| (shown, screen.pixels_of(shown)))
        .filter(|(_, lies)| lies.width() > 0.0 && lies.height() > 0.0);
    // The frame's black: the strips of it round the picture, or all of it.
    let mattes = match lies {
        Some((_, lies)) => vec![
            (0.0, 0.0, width, lies.min.y),
            (0.0, lies.max.y, width, height),
            (0.0, lies.min.y, lies.min.x, lies.max.y),
            (lies.max.x, lies.min.y, width, lies.max.y),
        ],
        None => vec![(0.0, 0.0, width, height)],
    };
    let mut black = egui::Mesh::default();
    let mut picture = egui::Mesh::with_texture(texture.id());
    for band in bands {
        for matte in &mattes {
            fan(
                &mut black,
                clip_to(band, *matte).iter().map(|[x, y, share]| {
                    (
                        screen.at([*x, *y]),
                        egui::epaint::WHITE_UV,
                        faded(crate::theme::PICTURE_BLACK, *share),
                    )
                }),
            );
        }
        if let Some((shown, lies)) = lies {
            let uv = |pos: egui::Pos2| {
                egui::pos2(
                    (pos.x - shown.min.x) / shown.width(),
                    (pos.y - shown.min.y) / shown.height(),
                )
            };
            let cut = clip_to(band, (lies.min.x, lies.min.y, lies.max.x, lies.max.y));
            fan(
                &mut picture,
                cut.iter().map(|[x, y, share]| {
                    let pos = screen.at([*x, *y]);
                    (pos, uv(pos), faded(crate::theme::NO_TINT, *share))
                }),
            );
        }
    }
    painter.add(egui::Shape::mesh(black));
    painter.add(egui::Shape::mesh(picture));
}

/// `color` (premultiplied) `share` (0 to 1) as opaque as it is.
fn faded(color: egui::Color32, share: f32) -> egui::Color32 {
    // `as` saturates; a share of a byte (0 for what is not a number).
    color.gamma_multiply_u8((share.clamp(0.0, 1.0) * 255.0).round() as u8)
}

/// M6.1286: the band of a transition's border, in its colour, over the slides.
fn draw_border(
    painter: &egui::Painter,
    screen: Screen,
    look: disccraft_build::slide_transitions::Look,
    (alpha, size): (f32, (f32, f32)),
) {
    use disccraft_build::slide_transitions as parts;
    let Some((_, [r, g, b])) = parts::border_width(&look) else {
        return;
    };
    let color = crate::theme::rgb(r, g, b);
    let mut band = egui::Mesh::default();
    // M6.1291: each point with how much of the colour covers what is there (less across soft edges).
    for points in parts::border_bands(look, alpha, size) {
        fan(
            &mut band,
            points.iter().map(|[x, y, share]| {
                (
                    screen.at([*x, *y]),
                    egui::epaint::WHITE_UV,
                    faded(color, *share),
                )
            }),
        );
    }
    painter.add(egui::Shape::mesh(band));
}

/// Adds the convex polygon `points` (each a place on the screen and on the texture, and its colour) to `mesh`, fanned
/// from its first.
fn fan(
    mesh: &mut egui::Mesh,
    points: impl Iterator<Item = (egui::Pos2, egui::Pos2, egui::Color32)>,
) {
    let Ok(first) = u32::try_from(mesh.vertices.len()) else {
        return;
    };
    for (pos, uv, color) in points {
        mesh.vertices.push(egui::epaint::Vertex { pos, uv, color });
    }
    let count = u32::try_from(mesh.vertices.len())
        .unwrap_or(first)
        .saturating_sub(first);
    for corner in 1..count.saturating_sub(1) {
        mesh.add_triangle(first, first + corner, first + corner + 1);
    }
}

/// Draws a slide's frame where a transition places it ([`disccraft_build::slide_transitions::Placed`]): its black
/// where its picture does not lie, and its picture, in cells when it is turned in perspective. M6.1291: with `cover`,
/// its soft edges (Anti-Aliasing) as the build blends them: the cells cut where the blend starts and ends (beyond the
/// frame's edge too), each corner as opaque as the frame covers it there.
fn draw_placed(
    painter: &egui::Painter,
    screen: Screen,
    (texture, view): Shown<'_>,
    layer: &disccraft_build::slide_transitions::Placed,
    cover: Option<&disccraft_build::slide_transitions::Cover>,
) {
    let frame = screen.frame;
    let opacity = layer.opacity.clamp(0.0, 1.0);
    if opacity <= 0.0 || frame.width() <= 0.0 || frame.height() <= 0.0 {
        return;
    }
    let cells = if layer.is_flat() {
        1
    } else {
        PERSPECTIVE_CELLS
    };
    // Where the picture lies on its frame (0 to 1), cut to the frame; none for an empty picture.
    let shown = slide_rect(frame, texture.size_vec2(), view);
    let part = shown.and_then(|shown| {
        let share = |x: f32, y: f32| {
            (
                (x - frame.min.x) / frame.width(),
                (y - frame.min.y) / frame.height(),
            )
        };
        let (u0, v0) = share(shown.min.x, shown.min.y);
        let (u1, v1) = share(shown.max.x, shown.max.y);
        let part = [u0.max(0.0), v0.max(0.0), u1.min(1.0), v1.min(1.0)];
        (part[2] > part[0] && part[3] > part[1]).then_some((shown, part))
    });
    // The lines across and down the frame its cells end at: the cells', the picture's sides, and where a soft edge's
    // blend bends.
    let [mut across, mut down] =
        cover.map_or_else(|| [Vec::new(), Vec::new()], |cover| cover.bends());
    // `as` is exact for a few cells.
    let step = |at: u32| at as f32 / cells as f32;
    across.extend((0..=cells).map(step));
    down.extend((0..=cells).map(step));
    if let Some((_, [u0, v0, u1, v1])) = part {
        across.extend([u0, u1]);
        down.extend([v0, v1]);
    }
    let lines = |mut values: Vec<f32>| {
        values.retain(|value| value.is_finite());
        values.sort_by(f32::total_cmp);
        values.dedup_by(|a, b| (*a - *b).abs() < 1e-5);
        values
    };
    let (across, down) = (lines(across), lines(down));
    // Where the frame's point `(u, v)` is on the screen, and how much of the frame shows there.
    let corner = |u: f32, v: f32| {
        let point = layer.at((u, v))?;
        let share = opacity * cover.map_or(1.0, |cover| cover.at(point));
        Some((screen.at(point), share))
    };
    let mut black = egui::Mesh::default();
    let mut picture = egui::Mesh::with_texture(texture.id());
    for (top, bottom) in down.iter().zip(down.iter().skip(1)) {
        for (left, right) in across.iter().zip(across.iter().skip(1)) {
            let spots = [
                (*left, *top),
                (*right, *top),
                (*right, *bottom),
                (*left, *bottom),
            ];
            let mut placed = Vec::with_capacity(spots.len());
            for (u, v) in spots {
                // The frame seen edge on: nothing to draw.
                let Some(at) = corner(u, v) else {
                    return;
                };
                placed.push((u, v, at));
            }
            // Whether the cell shows the picture or the frame's black: beyond the frame's edge, as the edge shows.
            let middle = |a: f32, b: f32| ((a + b) / 2.0).clamp(0.0, 1.0);
            let (u, v) = (middle(*left, *right), middle(*top, *bottom));
            match part {
                Some((shown, [u0, v0, u1, v1]))
                    if (u0..=u1).contains(&u) && (v0..=v1).contains(&v) =>
                {
                    let uv = |u: f32, v: f32| {
                        let place = egui::pos2(
                            frame.min.x + u.clamp(u0, u1) * frame.width(),
                            frame.min.y + v.clamp(v0, v1) * frame.height(),
                        );
                        egui::pos2(
                            (place.x - shown.min.x) / shown.width(),
                            (place.y - shown.min.y) / shown.height(),
                        )
                    };
                    fan(
                        &mut picture,
                        placed.iter().map(|(u, v, (pos, share))| {
                            (*pos, uv(*u, *v), faded(crate::theme::NO_TINT, *share))
                        }),
                    );
                }
                _ => fan(
                    &mut black,
                    placed.iter().map(|(_, _, (pos, share))| {
                        (
                            *pos,
                            egui::epaint::WHITE_UV,
                            faded(crate::theme::PICTURE_BLACK, *share),
                        )
                    }),
                ),
            }
        }
    }
    painter.add(egui::Shape::mesh(black));
    painter.add(egui::Shape::mesh(picture));
}

/// Where a slide's picture of `size` is drawn for `frame` (see [`draw_slide`]); `None` for an empty picture.
fn slide_rect(frame: egui::Rect, size: egui::Vec2, view: SlideView) -> Option<egui::Rect> {
    if size.x <= 0.0 || size.y <= 0.0 {
        return None;
    }
    // Its pixels as wide as they are shown on the disc.
    let pixel = view
        .pixel
        .filter(|pixel| pixel.is_finite() && *pixel > 0.0)
        .unwrap_or(1.0);
    let size = egui::vec2(size.x * pixel, size.y);
    let (across, down) = (frame.width() / size.x, frame.height() / size.y);
    let fit = if view.crop {
        across.max(down)
    } else {
        across.min(down)
    };
    let mut shown = egui::Rect::from_center_size(frame.center(), size * fit);
    if let Some((scale, x, y)) = view.motion.filter(|(scale, _, _)| *scale > 0.0) {
        let centre = frame.center() + egui::vec2(x * frame.width(), y * frame.height());
        let moved = |point: egui::Pos2| frame.center() + (point - centre) * scale;
        shown = egui::Rect::from_min_max(moved(shown.min), moved(shown.max));
    }
    Some(shown)
}

/// Draws a slide's picture into `frame` as the disc shows it: fitted in the frame with its own shape (or filling
/// it, Scale and Crop), then moved by its pan and zoom (the frame shows `1 / scale` of it around the view's
/// centre), cut to the frame.
pub(crate) fn draw_slide(
    painter: &egui::Painter,
    frame: egui::Rect,
    texture: &egui::TextureHandle,
    view: SlideView,
    (tint, clip): (egui::Color32, egui::Rect),
) {
    let Some(shown) = slide_rect(frame, texture.size_vec2(), view) else {
        return;
    };
    painter
        .with_clip_rect(frame.intersect(clip).intersect(painter.clip_rect()))
        .image(
            texture.id(),
            shown,
            egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)),
            tint,
        );
}

/// スライドショーの id（題番号の順: ビルドと同じく id の順）。
/// The longest edge of a slide's picture in the preview, pixels.
const SLIDE_EDGE: u32 = 720;

pub(crate) fn slideshow_ids(project: &Project) -> Vec<u64> {
    project.slideshows.keys().copied().collect()
}

/// DVD のタイトル `title`（1 から）が再生するタイムライン。ビルドと同じく、題番号はタイムライン、スライドショー、
/// チャプター再生リストの順なので、タイムラインの数より後ろはタイムラインではない。
/// An SD title's frame in square pixels: 480 (NTSC) or 576 (PAL) lines at its display aspect, 16:9 or 4:3.
pub(crate) fn sd_size(wide: bool, standard: disccraft_project::VideoStandard) -> (u32, u32) {
    let height = match standard {
        disccraft_project::VideoStandard::Ntsc => 480,
        disccraft_project::VideoStandard::Pal => 576,
    };
    let width = if wide {
        height * 16 / 9
    } else {
        height * 4 / 3
    };
    (width, height)
}

/// The disc's HD frame (width, height, rate numerator, denominator) when it is a Blu-ray with HD titles.
pub(crate) fn disc_hd(settings: &disccraft_project::DiscSettings) -> Option<(u32, u32, u32, u32)> {
    (settings.kind == disccraft_project::DiscKind::BluRay)
        .then(|| settings.bd_video.hd())
        .flatten()
}

/// The HD frame of `timeline`'s title on a Blu-ray: its format's (`disccraft_build::title_bd_video`: M6.1321, also an HD one
/// on an SD Blu-ray). M6.1414: `None` for an SD title of an HD one, and that of a format of its own there, not the disc's.
pub(crate) fn title_hd(project: &Project, timeline: &Timeline) -> Option<(u32, u32, u32, u32)> {
    (project.settings.kind == disccraft_project::DiscKind::BluRay)
        .then(|| crate::title_formats::title_bd_video(project, timeline).hd())
        .flatten()
}

/// M6.1414: the TV standard of `timeline`'s SD title: the disc's, or on a Blu-ray its own video's.
pub(crate) fn title_standard(
    project: &Project,
    timeline: &Timeline,
) -> disccraft_project::VideoStandard {
    let disc = project.settings.standard;
    if project.settings.kind != disccraft_project::DiscKind::BluRay {
        return disc;
    }
    crate::title_formats::title_bd_video(project, timeline)
        .sd_standard(disc)
        .unwrap_or(disc)
}

/// M6.574: whether the fields of the disc's frames are two moments of `asset`'s video, and which comes first (`true`
/// the top one): a disc whose titles are interlaced (a DVD, an SD Blu-ray, a 1080i / 1440i one) made from interlaced
/// video at its own frame rate, or (M6.785) from progressive video of about twice as many frames. The Project Preview
/// then shows the fields one after the other.
/// M6.1321: in `timeline`'s title's format, which an SD Blu-ray may keep HD.
fn disc_fields(
    project: &Project,
    timeline: &Timeline,
    asset: disccraft_project::AssetId,
) -> Option<bool> {
    let settings = &project.settings;
    let interlaced = match settings.kind {
        disccraft_project::DiscKind::Dvd => true,
        disccraft_project::DiscKind::BluRay => {
            let video = crate::title_formats::title_bd_video(project, timeline);
            video.is_sd() || video.interlaced()
        }
    };
    if !interlaced {
        return None;
    }
    let rate = title_hd(project, timeline).map_or_else(
        || crate::timeline_view::frame_rate(title_standard(project, timeline)),
        |(_, _, num, den)| (num, den),
    );
    disccraft_engine::kept_fields(project, timeline, asset, rate)
}

/// Where a title of `timeline`, `total` seconds long, that plays its chapter `chapter` leaves it, when that is before its end
/// (M6.1528), and what follows: a chapter playlist (its `segments` and `entries`, from the one playing on) at the end of the
/// chapters that follow one another on the timeline, a timeline at the start of the first chapter after one that has an end
/// action.
fn goes_elsewhere(
    timeline: &Timeline,
    (segments, entries): (&[(f64, f64)], &[u16]),
    chapter: u16,
    total: f64,
) -> (Option<f64>, Follows) {
    let end_of = |end: f64| if end.is_finite() { end } else { total };
    if let Some((_, first)) = segments.first() {
        let mut end = end_of(*first);
        let mut run = 1;
        while let Some((start, next)) = segments.get(run)
            && (start - end).abs() < 0.02
        {
            end = end_of(*next);
            run += 1;
        }
        let left = entries.len().saturating_sub(run);
        let follows = if left > 0 {
            Follows::Entry(left)
        } else {
            Follows::End
        };
        return (Some(end), follows);
    }
    let after = usize::from(chapter).max(1);
    let ended = timeline
        .chapters
        .iter()
        .enumerate()
        .skip(after)
        .find(|(index, _)| {
            let before = index
                .checked_sub(1)
                .and_then(|at| timeline.chapters.get(at));
            before.is_some_and(|before| !before.end_action.is_not_set())
        });
    let ended = ended.and_then(|(index, _)| u16::try_from(index.saturating_add(1)).ok());
    ended.map_or((None, Follows::End), |chapter| {
        (
            Some(chapter_start(timeline, chapter)),
            Follows::Chapter(chapter),
        )
    })
}

/// The sound of a slideshow, its `parts`, for an output of `rate`.
fn show_audio(parts: Vec<disccraft_engine::PlayerAudioPart>, rate: u32) -> Option<PlayerAudio> {
    let path = parts.first()?.path.clone();
    Some(PlayerAudio {
        path,
        rate,
        from: None,
        until: None,
        parts,
        stream: 0,
    })
}

/// The player, kept back, of the sound `audio` of a slideshow from `from` to `end` seconds of it.
fn show_player(audio: PlayerAudio, (from, end): (f64, f64), fps: f64) -> Player {
    Player::start_ready(
        (None, Some(audio)),
        (from, Some(end), false),
        (fps, None),
        None,
        1.0,
    )
}

/// Where the player starts in the file it plays, and what to add to a time in that file to get the timeline's: from
/// `file_from` in the clip's file (`offset` from its times to the timeline's), or, when the file is the clip's encode
/// that starts at the clip's in point `in_point` (an HD Blu-ray's, M6.573), that far back.
fn picture_times(file_from: f64, offset: f64, in_point: Option<f64>) -> (f64, f64) {
    match in_point {
        Some(in_point) => ((file_from - in_point).max(0.0), offset + in_point),
        None => (file_from, offset),
    }
}

pub(crate) fn title_timeline(project: &Project, title: u8) -> Option<TimelineId> {
    let index = usize::from(title).checked_sub(1)?;
    // M6.1310: the main timeline's title is 1.
    project.dvd_timeline_order().get(index).copied()
}

/// M13.19: the parental alternative that plays in place of chapter `chapter` (from 1) of `timeline` in its version
/// `variant` ([`Timeline::parental_variants`], the one the player plays: the preview state's), when that version
/// replaces the chapter.
pub(crate) fn parental_alternative(
    timeline: &Timeline,
    variant: Option<usize>,
    chapter: u16,
) -> Option<AssetId> {
    let variants = timeline.parental_variants();
    let version = variants.get(variant?)?;
    let index = usize::from(chapter).checked_sub(1)?;
    timeline
        .parental_chapters
        .iter()
        .zip(&version.replaced)
        .find(|(parental, replaced)| **replaced && parental.chapter == index)
        .map(|(parental, _)| parental.alternative)
}

/// チャプター `chapter`（1 から）の頭（秒）。ないチャプターは頭から。
pub(crate) fn chapter_start(timeline: &Timeline, chapter: u16) -> f64 {
    usize::from(chapter)
        .checked_sub(1)
        .and_then(|index| timeline.chapters.get(index))
        .map_or(0.0, |chapter| {
            crate::timeline_view::ticks_to_seconds(chapter.time.0).max(0.0)
        })
}

/// VM が選んでいるオーディオストリーム（1 から）の素材。ディスクの音声はタイムラインのオーディオトラックの順
/// （トラックがなければ映像のファイルの音）なので、その番号のトラック、なければ 1 つ目、トラックがなければ映像。
pub(crate) fn audio_source(
    project: &Project,
    timeline: &Timeline,
    stream: Option<u8>,
) -> Option<PathBuf> {
    let track = stream
        .and_then(|stream| usize::from(stream).checked_sub(1))
        .and_then(|index| timeline.audio.get(index))
        .or_else(|| timeline.audio.first());
    let asset = track.map_or(timeline.video, |track| track.asset);
    project
        .assets
        .get(&asset)
        .map(|asset| asset.media_file().into_owned())
}

/// Where the sound of [`audio_source`] starts on the timeline, in frames of the disc's standard rate (an audio
/// clip moved along its track; 0 for the video file's own sound).
pub(crate) fn audio_start(timeline: &Timeline, stream: Option<u8>) -> u32 {
    stream
        .and_then(|stream| usize::from(stream).checked_sub(1))
        .and_then(|index| timeline.audio.get(index))
        .or_else(|| timeline.audio.first())
        .map_or(0, |track| track.start)
}

/// The part of its file the sound of [`audio_source`] plays, in frames of the disc's standard rate: what its in
/// point leaves out, and where its out point is (`None`: the file's end). An untrimmed clip, and the video
/// file's own sound, are `(0, None)`.
pub(crate) fn audio_trim(timeline: &Timeline, stream: Option<u8>) -> (u32, Option<u32>) {
    stream
        .and_then(|stream| usize::from(stream).checked_sub(1))
        .and_then(|index| timeline.audio.get(index))
        .or_else(|| timeline.audio.first())
        .map_or((0, None), |track| (track.trim_start, track.trim_end))
}

/// The audio stream (from 1) a player that prefers `language` takes of `timeline`: its first track in that
/// language. `None` without a language, a track in it, or more than one track to choose from.
pub(crate) fn preferred_track(timeline: &Timeline, language: &str) -> Option<u8> {
    if language.is_empty() || timeline.audio.len() < 2 {
        return None;
    }
    timeline
        .audio
        .iter()
        .position(|track| track.language.eq_ignore_ascii_case(language))
        .and_then(|index| u8::try_from(index.saturating_add(1)).ok())
}

/// The subtitle stream (from 1) a player whose subtitle language is `language` shows on `timeline`: its first
/// subtitle track in that language; `None` when there is none or no language is set.
pub(crate) fn preferred_subtitle(timeline: &Timeline, language: &str) -> Option<u8> {
    if language.is_empty() {
        return None;
    }
    timeline
        .subtitles
        .iter()
        .position(|track| track.language.eq_ignore_ascii_case(language))
        .and_then(|index| u8::try_from(index.saturating_add(1)).ok())
}

/// VM が表示にしている字幕ストリーム（1 から）のタイムラインの字幕トラック（0 から）。
pub(crate) fn subtitle_track(timeline: &Timeline, stream: Option<u8>) -> Option<usize> {
    let index = usize::from(stream?).checked_sub(1)?;
    (index < timeline.subtitles.len()).then_some(index)
}

impl DiscCraftApp {
    /// The timeline of the title playing in the preview (`None` for a slideshow, a menu, nothing).
    pub(crate) fn preview_playback_timeline(&self) -> Option<TimelineId> {
        self.preview_playback.as_ref()?.timeline
    }

    /// M6.1367: whether the video of `asset`, a clip of timeline `id`, goes on the disc as it is, when that is known now: `None`
    /// while what is worked out of its file on a thread of its own is not (the window does not wait for it: an MPEG-2 video's
    /// GOPs, whether H.264 goes on a Blu-ray as it is).
    fn goes_as_is_now(&self, id: TimelineId, asset: AssetId) -> Option<bool> {
        let project = match self.session.previewed() {
            Some(disc) if self.session.project.timeline(id).is_none() => disc,
            _ => &self.session.project,
        };
        let path = project.assets.get(&asset).map(|found| found.media_file());
        if path.is_some_and(|path| disccraft_build::reading_groups(&path)) {
            return None;
        }
        let before = disccraft_build::not_waited();
        let as_is = disccraft_build::asset_goes_as_is(project, asset);
        (disccraft_build::not_waited() == before).then_some(as_is)
    }

    /// M6.1367: what a title's picture is, said once it is known ([`DiscPicture::Checking`]).
    fn follow_disc_picture(&mut self) {
        let Some(checking) = self
            .preview_playback
            .as_ref()
            .map(|playback| playback.disc_picture)
        else {
            return;
        };
        let DiscPicture::Checking(id, asset) = checking else {
            return;
        };
        let Some(as_is) = self.goes_as_is_now(id, asset) else {
            return;
        };
        let known = if as_is {
            DiscPicture::Disc
        } else {
            DiscPicture::Source
        };
        if let Some(playback) = self.preview_playback.as_mut() {
            playback.disc_picture = known;
        }
        if checking.note().is_some_and(|note| self.status == note)
            && let Some(note) = known.note()
        {
            self.status = note.to_owned();
        }
    }

    /// 描くたびに呼ぶ: VM の場所に合わせてタイトルの再生を始め / 止め、新しいフレームを取り、終わったらタイトルを
    /// 終える。
    pub(crate) fn poll_preview_playback(&mut self, ctx: &egui::Context) {
        let wanted = if self.preview.open {
            self.preview.title
        } else {
            None
        };
        let Some(at) = wanted else {
            if let Some(playback) = self.preview_playback.take() {
                // (Broken off by the viewer: a menu may play on the output.)
                self.preview_before = Before::broken_off(playback.ended(false).ended.out);
            }
            // (A motion menu takes it as it is drawn, in this pass.)
            let open = self.preview.open;
            if !open {
                // (M6.1528: a menu's sound went on to its end when the preview was closed.)
                self.preview_motion = None;
            }
            let _ = self
                .preview_before
                .take_if(|before| !open || before.is_over());
            if self.preview_before.is_some() {
                ctx.request_repaint();
            }
            return;
        };
        let streams = (self.preview.audio, self.preview.subtitle);
        let changed = self
            .preview_playback
            .as_ref()
            .is_none_or(|playback| playback.at != at || playback.streams != streams);
        if changed {
            // オーディオか字幕だけが変わったら、今の位置から再生し直す（同じタイトルとチャプターのまま）。
            let same_place = self
                .preview_playback
                .as_ref()
                .is_some_and(|playback| playback.at == at);
            if same_place && self.preview_resume.is_none() {
                self.preview_resume = self.preview_position();
            }
            // 前の再生を止めてから始める（出力デバイスを 2 つ開かない）。M6.1528: 音の出力は開いたまま使う（メニューのものも）。
            if let Some(playback) = self.preview_playback.take() {
                self.preview_before = Before::broken_off(playback.ended(false).ended.out);
            }
            if let Some(menu) = self.preview_motion.take() {
                self.preview_before = Before::broken_off(menu.into_out());
            }
            let resume = self.preview_resume.take();
            let before = self.preview_before.take();
            self.preview_playback = Some(self.start_preview_title(at, resume, before));
        }
        self.follow_disc_picture();

        if self
            .preview_playback
            .as_ref()
            .is_some_and(|playback| playback.slides.is_some())
        {
            self.poll_preview_slides(ctx);
            return;
        }
        let paused = self.preview_paused;
        let half_frame = 0.5 / self.preview_fps().max(1.0);
        // A timeline's title that has played into its next chapter: the VM is told, so the chapter shown and
        // what Next and Previous go to follow the picture (M6.272).
        let passed = self.preview_playback.as_ref().and_then(|playback| {
            let timeline = self.session.project.timeline(playback.timeline?)?;
            let position = playback.frame.as_ref()?.1;
            if !playback.segments.is_empty() || playback.slides.is_some() {
                return None;
            }
            // (M6.1528: not the one after a chapter with an end action, before the picture is there.)
            let chapters = match playback.follows {
                Follows::Chapter(chapter) => chapter.saturating_sub(1),
                _ => u16::try_from(timeline.chapters.len()).unwrap_or(u16::MAX),
            };
            let now = (playback.at.1..=chapters)
                .rev()
                .find(|chapter| chapter_start(timeline, *chapter) <= position + half_frame)?;
            (now > playback.at.1).then_some((playback.at.0, now))
        });
        // A chapter the player's version replaces with its parental alternative (M13.19): the playback starts
        // again there, with the alternative.
        let into_alternative = passed.is_some_and(|(_, chapter)| {
            self.preview_playback
                .as_ref()
                .and_then(|playback| self.session.project.timeline(playback.timeline?))
                .and_then(|timeline| parental_alternative(timeline, self.preview.variant, chapter))
                .is_some()
        });
        if let Some((title, chapter)) = passed
            && !paused
        {
            // M6.1310: played into it: the chapters left behind have ended, and their end actions run.
            if let Some(state) = self.run_query(
                "preview.chapter",
                serde_json::json!({ "chapter": chapter, "played": true }),
            ) {
                self.preview = crate::monitor::parse_preview_state(&state);
                // M6.1363: a chapter whose end action plays it again starts again (the picture went on past its end).
                if self
                    .preview_playback
                    .as_ref()
                    .is_some_and(|playback| self.preview.title == Some(playback.at))
                {
                    self.preview_playback = None;
                    ctx.request_repaint();
                    return;
                }
            }
            if self.preview.title == Some((title, chapter))
                && !into_alternative
                && let Some(playback) = self.preview_playback.as_mut()
            {
                playback.at = (title, chapter);
            }
        }
        let Some(playback) = self.preview_playback.as_mut() else {
            return;
        };
        // 一時停止: 映像は最後のフレームのまま、音も止める（再生で、その位置から再生し直す）。
        if paused {
            // Dropped: told to stop, without waiting for a worker still opening its file (M6.669).
            drop(playback.player.take());
            playback.out = None;
            playback.next = None;
            playback.paused = true;
            return;
        }
        // M6.1621: no longer paused, but not by Play (which plays it again from there): a key of the remote, which goes on
        // playing (the pop-up menu's, the arrows and Enter in it, a chapter key or number that leaves the title where it is).
        // It plays on from there as with Play: it stood still, the bar showing it playing (Play could not be pressed).
        if playback.paused {
            self.preview_resume = self.preview_position();
            self.preview_playback = None;
            ctx.request_repaint();
            return;
        }
        // M6.1528: the output is gone: the sound comes back on the device there is now, from here.
        if playback.out.as_ref().is_some_and(|out| out.is_lost())
            && playback.alternative.is_none()
            && playback.frame.is_some()
            && self.sound_is_back()
        {
            self.preview_resume = self.preview_position();
            self.preview_playback = None;
            ctx.request_repaint();
            return;
        }
        let Some(playback) = self.preview_playback.as_mut() else {
            return;
        };
        playback.learn_length();
        let Some(player) = playback.player.as_ref() else {
            return;
        };
        let (frame, status) = player.poll();
        // M6.1576: a picture that could not be made: the one before it stays up, and the title goes on; said once.
        if let Some(message) = player.take_unmade() {
            self.status = tlf!(
                "Cannot play: {message}",
                message = crate::undecoded::error_words(&message)
            );
        }
        if let Some(frame) = frame
            && let (Ok(width), Ok(height)) =
                (usize::try_from(frame.width), usize::try_from(frame.height))
            && width.checked_mul(height).and_then(|n| n.checked_mul(3)) == Some(frame.rgb.len())
        {
            let image = egui::ColorImage::from_rgb([width, height], &frame.rgb);
            let texture = ctx.load_texture("preview_frame", image, egui::TextureOptions::LINEAR);
            crate::app::count_shown_frame();
            // The time on the timeline: the clip's file plays from the clip's in point.
            let seconds = frame.seconds + playback.clip.0;
            playback.frame = Some((texture, seconds));
            #[cfg(test)]
            SHOWN.with(|shown| {
                let mut shown = shown.borrow_mut();
                let now = (playback.clip.1, seconds);
                match shown.last_mut() {
                    Some(last) if last.0 == now.0 => *last = now,
                    _ => shown.push(now),
                }
            });
        }
        // A parental alternative that has played to its end (M13.19): the title goes on at the next chapter (the
        // VM is told, and the playback starts there), or after the last chapter ends.
        if let Some((chapter, id)) = playback.alternative
            && status == PlayerStatus::Ended
        {
            let chapters = self.session.project.timeline(id).map_or(0, |timeline| {
                u16::try_from(timeline.chapters.len()).unwrap_or(u16::MAX)
            });
            self.preview_playback = None;
            if chapter < chapters {
                self.preview_chapter(chapter.saturating_add(1));
            } else {
                #[cfg(test)]
                ENDED.with(|ended| ended.set(ended.get().saturating_add(1)));
                self.send_remote(RemoteKey::Finish);
            }
            ctx.request_repaint();
            return;
        }
        // A chapter playlist: the entry that was playing has reached its end, and the next is the chapter that follows on the
        // timeline: the playback runs on, and the VM goes to that entry.
        let runs_on = match (&playback.segments[..], &playback.frame) {
            ([(_, end), (start, _), ..], Some((_, seconds))) => {
                *seconds + half_frame >= *end && (start - end).abs() <= 2.0 * half_frame
            }
            _ => false,
        };
        if runs_on {
            let _ = playback.segments.remove(0);
            let left = playback.segments.len();
            self.preview_entry(left);
            let title = self.preview.title;
            if let Some((playback, title)) = self.preview_playback.as_mut().zip(title)
                && Some(title.1) == playback.entries.first().copied()
                && title.0 == playback.at.0
            {
                playback.at = title;
            }
            ctx.request_repaint();
            return;
        }
        // M6.1521: one whose last pictures are still to come well after its end is left, when what comes next is ready.
        let left = status == PlayerStatus::Playing
            && playback.length > 0.0
            && playback
                .next
                .as_ref()
                .is_some_and(|next| next.player().is_some())
            && player.over_for(playback.length) > LEFT_BEHIND;
        // What played has reached its end: the clip's out point, its playlist entry's end, its file's.
        if left || status == PlayerStatus::Ended {
            let position = playback.frame.as_ref().map(|(_, seconds)| *seconds);
            let (id, (offset, clip_end)) = (playback.timeline, playback.clip);
            // (Where its file's playback ended, on the timeline; else the end of the last picture shown.)
            let file_end = player.file_end().map(|end| end + offset);
            let file_end = file_end.or_else(|| position.map(|at| at + 2.0 * half_frame));
            let mut follows = playback.follows;
            // (A clip without a length of its own: its file's end is known now.) M6.1585: where its player ended (past the last
            // picture shown when the last pictures could not be made), and once the window knows how long the clip is, which
            // the playback from there needs: it played the clip again from its last picture that was made, and while its
            // length was not known, from its start, for good.
            if clip_end.is_none()
                && let (Some(id), Some(end)) = (id, file_end)
                && end < self.timeline_seconds(id) - half_frame
                && self
                    .timeline_clips(id)
                    .iter()
                    .all(|clip| clip.duration > 0.0)
            {
                follows = Follows::Clip(end);
            }
            // M6.1521: the sound goes on on the output that is open; M6.1528: with what was made ready.
            let ended = self.preview_playback.take();
            let entries = match (&ended, follows) {
                (Some(ended), Follows::Entry(left)) => {
                    let gone = ended.entries.len().saturating_sub(left);
                    ended.entries.get(gone).copied()
                }
                _ => None,
            };
            self.preview_before = ended.map(|playback| playback.ended(left));
            match follows {
                Follows::Clip(next) => self.preview_resume = Some(next),
                Follows::Entry(left) => {
                    self.preview_entry(left);
                    if let Some(entry) = entries {
                        self.preview_chapter(entry);
                    }
                }
                // M6.1310: played into it: the chapter before has ended, and its end action runs.
                Follows::Chapter(chapter) => {
                    if let Some(state) = self.run_query(
                        "preview.chapter",
                        serde_json::json!({ "chapter": chapter, "played": true }),
                    ) {
                        self.preview = crate::monitor::parse_preview_state(&state);
                    }
                }
                // タイトルの終わり: VM がエンドアクションへ進む（同じタイトルに戻れば、また頭から再生する）。
                Follows::End => {
                    #[cfg(test)]
                    ENDED.with(|ended| ended.set(ended.get().saturating_add(1)));
                    self.send_remote(RemoteKey::Finish);
                }
            }
            self.preview_goes_on(ctx);
            ctx.request_repaint();
            return;
        }
        match status {
            PlayerStatus::Playing => {
                self.make_preview_next_ready(ctx);
                self.make_menu_plays_ready(ctx);
                ctx.request_repaint();
            }
            PlayerStatus::Ended => {}
            PlayerStatus::Failed(message) => {
                self.status = tlf!(
                    "Cannot play: {message}",
                    message = crate::undecoded::error_words(&message)
                );
                playback.player = None;
            }
        }
    }

    /// Starts what comes after what has just ended in the same pass: what is ready plays from the end of that on. (Once: a
    /// stretch of no length does not hold the window up.)
    pub(crate) fn preview_goes_on(&mut self, ctx: &egui::Context) {
        if !self.preview_joining {
            self.preview_joining = true;
            self.poll_preview_playback(ctx);
            self.preview_joining = false;
        }
    }

    /// The entry of the chapter playlist that plays goes on to the next: `left` of them are left, with that one, and the VM is
    /// told when the playback runs on into it.
    fn preview_entry(&mut self, left: usize) {
        if let Some((_, order)) = self.preview_order.as_mut() {
            let gone = order.len().saturating_sub(left);
            let _ = order.drain(..gone);
        }
        let Some(playback) = self.preview_playback.as_mut() else {
            return;
        };
        let gone = playback.entries.len().saturating_sub(left);
        let _ = playback.entries.drain(..gone);
        let next = playback.entries.first().copied();
        self.preview_chapter(next.unwrap_or_default());
    }

    /// M6.1528: what was made ready is not what comes next any more: a key of the remote may have changed that. It is made
    /// ready again.
    pub(crate) fn forget_preview_next(&mut self) {
        if let Some(play) = self.preview_motion.as_mut() {
            play.forget_next();
        }
        let Some(playback) = self.preview_playback.as_mut() else {
            return;
        };
        if playback.next.take().is_some()
            && let (Some(out), ..) = playback.sound()
        {
            out.alone();
        }
    }

    /// M6.1528: whether a sound output that was lost can be opened again: looked at once a second, and at most every ten
    /// seconds, for one that is lost again and again.
    pub(crate) fn sound_is_back(&mut self) -> bool {
        let (tried, back) = self.sound_returns;
        let ago = |at: Option<Instant>| at.map_or(f64::INFINITY, |at| at.elapsed().as_secs_f64());
        if ago(tried) < 1.0 || ago(back) < 10.0 {
            return false;
        }
        let now = Some(Instant::now());
        let found = crate::audio_out::AudioDevice::open_default().is_ok();
        self.sound_returns = (now, if found { now } else { back });
        found
    }

    /// M6.1528: makes what comes after the stretch that plays ready, once that comes within [`READY_AHEAD`] of its end, as the
    /// Monitor does the next clip (M6.1495): where the title goes on by itself. What the viewer chooses is not known before.
    fn make_preview_next_ready(&mut self, ctx: &egui::Context) {
        #[cfg(test)]
        if NOTHING_READY.with(std::cell::Cell::get) {
            return;
        }
        let revision = self.session.revision;
        // (Edited: what comes next may be another.)
        if self
            .preview_playback
            .as_ref()
            .is_some_and(|playback| playback.next.is_some() && playback.revision != revision)
        {
            self.forget_preview_next();
        }
        // M6.1726: what was made ready while what it is made from was not known (a Matroska file read through on a thread of
        // its own: the rates of the titles, and so which conversion plays, depend on it) is made ready again once it is (it
        // showed the footage of a converted clip, as not converted yet, until the title was begun again). M6.1733: once the
        // files of the project that were looked at then are known ([`NextUp::known_now`]), whatever else the program looks
        // at; up to [`MOST_MADE_AGAIN`] times for each stretch: made again with an answer still not waited for (of a file
        // that is read again, changed meanwhile), it is made ready again once that is known (an answer not waited for that
        // nothing is read for is not looked for again and again). It waited for every file looked at (a test's alongside, or
        // another project's), and one made again so stayed as it was made.
        if self.preview_playback.as_ref().is_some_and(|playback| {
            playback.made_again < MOST_MADE_AGAIN
                && playback
                    .next
                    .as_ref()
                    .is_some_and(|next| next.provisional && next.known_now())
        }) {
            self.forget_preview_next();
            if let Some(playback) = self.preview_playback.as_mut() {
                playback.made_again = playback.made_again.saturating_add(1);
            }
        }
        let Some(playback) = self.preview_playback.as_ref() else {
            return;
        };
        let (_, player, length) = playback.sound();
        if playback.next.is_some() || playback.alternative.is_some() {
            return;
        }
        if playback.slides.is_none() {
            let (Some(end), Some(player)) = (playback.clip.1, player) else {
                return;
            };
            let shown = playback.frame.as_ref().map(|(_, seconds)| *seconds);
            let late = player.over_for(0.0) > LEFT_BEHIND;
            if shown.map_or(!late, |shown| shown < end - READY_AHEAD) {
                return;
            }
        }
        let rate = player.and_then(Player::audio).map(|feed| feed.rate());
        self.make_preview_next_now(ctx, rate, length);
    }

    /// M6.1528: makes what comes after the stretch that plays (`length` seconds on its clock) ready now, for an output of
    /// `rate`.
    fn make_preview_next_now(&mut self, ctx: &egui::Context, rate: Option<u32>, length: f64) {
        let revision = self.session.revision;
        let asked = disccraft_build::not_waited();
        let mut next = self.preview_next(ctx, rate);
        next.provisional = disccraft_build::not_waited() != asked;
        if next.provisional {
            next.waits_on = looked_at_in(&self.session.project);
        }
        if let Some(playback) = self.preview_playback.as_mut() {
            let given = next
                .player()
                .is_some_and(|ready| sound_follows(playback.sound().0, length, ready));
            next.given(given);
            playback.next = Some(next);
            playback.revision = revision;
        }
    }

    /// M6.1684: where the plays of menus made ready after the title that plays begin ([`Self::make_menu_plays_ready`]): the
    /// step of the navigation to what comes after it (`"end"`, or the chapter it plays into), how long it plays on by the
    /// clock, seconds, and the rate of its sound. Not for a title that goes on in its timeline or playlist, a slideshow, or one
    /// whose end or picture is not there yet.
    pub(crate) fn title_steps_on(&self) -> Option<(serde_json::Value, f64, Option<u32>)> {
        let playback = self.preview_playback.as_ref()?;
        if playback.slides.is_some() || playback.alternative.is_some() {
            return None;
        }
        let step = match playback.follows {
            Follows::End => serde_json::json!("end"),
            Follows::Chapter(chapter) => serde_json::json!(chapter),
            Follows::Clip(_) | Follows::Entry(_) => return None,
        };
        let end = playback.clip.1?;
        let shown = playback.frame.as_ref().map(|(_, seconds)| *seconds)?;
        let rate = playback.player.as_ref().and_then(Player::audio);
        Some((step, (end - shown).max(0.0), rate.map(|feed| feed.rate())))
    }

    /// M6.1684: the first play of a menu made ready after the title that plays, and the output of the title's sound.
    pub(crate) fn title_menu_next(
        &mut self,
    ) -> Option<(&mut MotionPlay, Option<&crate::audio_out::AudioOut>)> {
        let playback = self.preview_playback.as_mut()?;
        if playback.slides.is_some() {
            return None;
        }
        let menu = playback.next.as_mut()?.menu.as_deref_mut()?;
        Some((menu, playback.out.as_ref()))
    }

    /// What comes after the stretch of a title that plays, made ready for an output of `rate`.
    fn preview_next(&mut self, ctx: &egui::Context, rate: Option<u32>) -> NextUp {
        let Some(playback) = self.preview_playback.as_ref() else {
            return NextUp::default();
        };
        let (title, chapter) = playback.at;
        let streams = (playback.streams.0, playback.streams.1, self.preview.variant);
        // (M6.1726: with the disc's video of its clip as it was found.)
        let clip = |app: &Self, play| match play {
            TitlePlay::Timeline(play) => {
                let play = *play;
                let still = app.preview_still(play.id, &play.stretch);
                (ready_clip(play.stretch, rate, still), play.found)
            }
            _ => (None, None),
        };
        let goes_on = match playback.follows {
            Follows::Clip(next) => {
                let kept = Some(playback.entries.clone());
                let play = self.title_play((title, chapter), Some(next), streams, kept);
                let (clip, found) = clip(self, play);
                return NextUp {
                    clip,
                    found,
                    ..NextUp::default()
                };
            }
            Follows::Entry(left) => {
                let gone = playback.entries.len().saturating_sub(left);
                let order = playback.entries.get(gone..).unwrap_or_default().to_vec();
                let Some(entry) = order.first().copied() else {
                    return NextUp::default();
                };
                let play = self.title_play((title, entry), None, streams, Some(order));
                let (clip, found) = clip(self, play);
                return NextUp {
                    clip,
                    found,
                    ..NextUp::default()
                };
            }
            Follows::Chapter(chapter) => serde_json::json!(chapter),
            Follows::End => serde_json::json!("end"),
        };
        let state = self.run_query_quiet("preview.state", serde_json::json!({ "next": goes_on }));
        let Some(state) = state else {
            return NextUp::default();
        };
        let state: PreviewState = crate::monitor::parse_preview_state(&state);
        self.preview_next_of(ctx, &state, rate)
    }

    /// What plays in `state` of the preview, where the disc goes on by itself, made ready for an output of `rate`.
    pub(crate) fn preview_next_of(
        &mut self,
        ctx: &egui::Context,
        state: &PreviewState,
        rate: Option<u32>,
    ) -> NextUp {
        if let Some(menu) = &state.menu {
            let found = self
                .menu_for_pgcn(menu.pgcn)
                .and_then(|id| self.session.project.menu(id).cloned())
                .filter(disccraft_project::Menu::is_motion);
            let menu = found.map(|found| {
                let mut play = self.next_motion_play(menu.pgcn, &found);
                play.ready_from(state.menu_play.map_or(0.0, |told| told.from), rate);
                // (M6.1684: whether the navigation tells of its plays: what comes after it is asked of it.)
                play.told_as(state.menu_play.map(|told| told.number));
                play
            });
            return menu.map_or_else(NextUp::default, NextUp::of_menu);
        }
        let Some(at) = state.title else {
            return NextUp::default();
        };
        let streams = (state.audio, state.subtitle, state.variant);
        match self.title_play(at, None, streams, None) {
            TitlePlay::Timeline(play) => {
                let play = *play;
                let still = self.preview_still(play.id, &play.stretch);
                NextUp {
                    clip: ready_clip(play.stretch, rate, still),
                    order: play.order,
                    found: play.found,
                    ..NextUp::default()
                }
            }
            TitlePlay::Slides(show) => NextUp {
                show: self.ready_show(ctx, (show, at.1), rate),
                ..NextUp::default()
            },
            TitlePlay::Alternative(..) | TitlePlay::Nothing => NextUp::default(),
        }
    }

    /// M6.1585: what makes the picture of the still clip of timeline `id` that `stretch` plays, if it is one (of the disc
    /// previewed, when the timeline is its own), on its player's thread.
    fn preview_still(
        &self,
        id: TimelineId,
        stretch: &crate::playback::Stretch,
    ) -> Option<disccraft_engine::StillClip> {
        let project = match self.session.previewed() {
            Some(disc) if self.session.project.timeline(id).is_none() => disc,
            _ => &self.session.project,
        };
        stretch
            .still
            .and_then(|index| disccraft_engine::still_clip(project, id, index))
    }

    /// The sound of slideshow `show` from its slide `slide` (from 1) on, made ready; its picture is asked for too.
    fn ready_show(
        &mut self,
        ctx: &egui::Context,
        (show, slide): (u64, u16),
        rate: Option<u32>,
    ) -> Option<(Player, PlayerAudio)> {
        let first = usize::from(slide).saturating_sub(1);
        let ticks = self.slide_ticks(show);
        let seconds: Vec<f64> = ticks
            .into_iter()
            .map(crate::timeline_view::ticks_to_seconds)
            .collect();
        let times = slide_times(&seconds);
        let first = first.min(times.len().checked_sub(1)?);
        let from = times.get(first)?.0;
        let found = self.session.project.slideshow(show)?;
        let (looped, asset) = (found.loop_audio, found.slides.get(first)?.asset);
        let _ = self.slide_picture(ctx, asset);
        let black = crate::timeline_view::ticks_to_seconds(self.show_black_ticks(show));
        let end = times.last()?.1 + black;
        let clips = self.show_clips(show);
        let parts = disccraft_engine::show_sound_parts(&clips, looped, from, end);
        if parts.is_empty() {
            return None;
        }
        let rate = rate.or_else(|| {
            let device = crate::audio_out::AudioDevice::open_default().ok()?;
            Some(device.rate())
        })?;
        let audio = show_audio(parts, rate)?;
        let player = show_player(audio.clone(), (from, end), self.preview_fps());
        Some((player, audio))
    }

    /// タイトル `at` の再生を始める（`resume` があればその秒から、なければチャプターの頭から）。タイムラインで
    /// なければ、再生しない印だけを返す（毎フレーム試さない）。M6.1528: `before` は、その前に再生していたものと、先に用意したもの。
    fn start_preview_title(
        &mut self,
        (title, chapter): (u8, u16),
        resume: Option<f64>,
        mut before: Option<Before>,
    ) -> PreviewPlayback {
        let mut playback = PreviewPlayback {
            at: (title, chapter),
            streams: (self.preview.audio, self.preview.subtitle),
            timeline: None,
            out: None,
            player: None,
            frame: None,
            wide: false,
            subtitle: None,
            segments: Vec::new(),
            entries: Vec::new(),
            slides: None,
            view: SlideView::default(),
            blend: None,
            clip: (0.0, None),
            alternative: None,
            disc_picture: DiscPicture::Unknown,
            fields: None,
            length: 0.0,
            follows: Follows::End,
            next: None,
            revision: self.session.revision,
            made_again: 0,
            paused: false,
            #[cfg(test)]
            was_ready: false,
        };
        let left_off = self.left_off_on_the_status_bar();
        // The order a Random or Shuffle playlist was made ready in, or that it plays in already.
        let kept = before
            .as_mut()
            .and_then(|before| before.next.order.take())
            .or_else(|| {
                let (kept, order) = self.preview_order.as_ref()?;
                (*kept == title).then(|| order.clone())
            });
        let streams = (
            self.preview.audio,
            self.preview.subtitle,
            self.preview.variant,
        );
        // M6.1726: the disc's video of the clip as it was found when what plays now was made ready.
        let found = before.as_mut().and_then(|before| before.next.found.take());
        let play = match self.title_play_with((title, chapter), resume, (streams, kept), found) {
            TitlePlay::Timeline(play) => *play,
            // M13.19: the player's version of the title plays this chapter's parental alternative.
            TitlePlay::Alternative(id, asset) => {
                drop(before);
                return self.start_preview_alternative(playback, (id, asset), resume);
            }
            TitlePlay::Slides(show) => {
                return self.start_preview_slides(playback, show, chapter, (resume, before));
            }
            TitlePlay::Nothing => return playback,
        };
        let TimelinePlay {
            id,
            stretch,
            streams,
            ..
        } = play;
        self.preview_order = play.order.map(|order| (title, order));
        // A player with languages of its own takes the first tracks in them.
        let chosen = [
            ("audio", self.preview.audio, streams.0),
            ("subtitle", self.preview.subtitle, streams.1),
        ];
        for (name, now, track) in chosen {
            if let Some(track) = track.filter(|track| now != Some(*track))
                && let Some(state) = self.run_query(
                    "preview.streams",
                    serde_json::json!({ name: track, "player": true }),
                )
            {
                self.preview = crate::monitor::parse_preview_state(&state);
                playback.streams = (self.preview.audio, self.preview.subtitle);
            }
        }
        playback.timeline = Some(id);
        playback.segments = play.segments;
        playback.entries = play.entries;
        playback.follows = play.follows;
        playback.disc_picture = play.disc_picture;
        playback.wide = play.wide;
        playback.subtitle = play.subtitle;
        playback.fields = stretch.fields;
        playback.length = stretch.seconds();
        playback.clip = (
            stretch.offset,
            stretch.clip_end.is_finite().then_some(stretch.clip_end),
        );
        // M6.1040: DTS is not decoded.
        if stretch.is_dts {
            self.status = crate::undecoded::not_heard_words();
        }
        let device = match crate::audio_out::AudioDevice::open_default() {
            Ok(device) => Some(device),
            Err(message) => {
                self.status = tlf!("Playing without sound: {message}", message = message);
                None
            }
        };
        let audio = stretch.sound_at(device.as_ref().map(crate::audio_out::AudioDevice::rate));
        let rate = audio.as_ref().map(|audio| audio.rate);
        let ready = before.as_mut().and_then(|before| before.next.clip.take());
        let ready = ready.filter(|ready| ready.is(&stretch, rate));
        #[cfg(test)]
        {
            playback.was_ready = ready.is_some();
        }
        let mut before = before.map(|before| before.ended);
        // M6.1632: after a playback that ended (not one broken off: its output is silent already), what is left of its sound is
        // heard before that of this one, which was not made ready. It was cut off where the output was: on a busy computer, the
        // last 96 frames of a clip whose length was not known when it started, when its sound went on past its pictures.
        let after = ready.is_none()
            && before
                .as_ref()
                .is_some_and(|before| before.player.is_some());
        let out = Ended::output(&mut before, ready.is_some() || after);
        let player = match ready {
            Some(ready) => ready.player,
            None => {
                let project = match self.session.previewed() {
                    Some(disc) if self.session.project.timeline(id).is_none() => disc,
                    _ => &self.session.project,
                };
                let still = stretch
                    .still
                    .and_then(|index| disccraft_engine::still_clip(project, id, index));
                stretch.player(still, audio)
            }
        };
        // (What is left off the disc stays on the status bar; the note is on the item box too.)
        if let Some(note) = playback.disc_picture.note() {
            self.status = left_off.unwrap_or_else(|| note.to_owned());
        }
        let played = |device: crate::audio_out::AudioDevice, feed| {
            if after {
                device.play_after(feed, out)
            } else {
                device.play_on(feed, out)
            }
        };
        playback.out = match (device, player.audio()) {
            (Some(device), Some(feed)) => match played(device, feed) {
                Ok(out) => Some(out),
                Err(message) => {
                    self.status = tlf!("Playing without sound: {message}", message = message);
                    None
                }
            },
            _ => None,
        };
        if let Some(out) = &playback.out {
            out.ends(playback.length);
        }
        Ended::go_on(before, &player);
        playback.player = Some(player);
        playback
    }

    /// What title `title` plays from its chapter `chapter` on, or from `resume` seconds, with the audio and subtitle streams and
    /// the parental version `streams`. `kept`: the entries of a chapter playlist still to play, the first one first.
    fn title_play(
        &mut self,
        at: (u8, u16),
        resume: Option<f64>,
        streams: (Option<u8>, Option<u8>, Option<usize>),
        kept: Option<Vec<u16>>,
    ) -> TitlePlay {
        self.title_play_with(at, resume, (streams, kept), None)
    }

    /// [`Self::title_play`], with the disc's video of a clip `found` before (M6.1726): taken as it is when it is of the clip
    /// that plays, with the same cache, at the same edit.
    fn title_play_with(
        &mut self,
        (title, chapter): (u8, u16),
        resume: Option<f64>,
        (streams, kept): ((Option<u8>, Option<u8>, Option<usize>), Option<Vec<u16>>),
        found: Option<DiscVideoFound>,
    ) -> TitlePlay {
        let (id, segments, entries, order) = match title_kind(self.previewed(), title) {
            Some(TitleKind::Timeline(id)) => {
                if let Some(asset) = self
                    .session
                    .project
                    .timeline(id)
                    .and_then(|timeline| parental_alternative(timeline, streams.2, chapter))
                {
                    return TitlePlay::Alternative(id, asset);
                }
                (id, Vec::new(), Vec::new(), None)
            }
            Some(TitleKind::ChapterPlaylist(list)) => {
                let project = &self.session.project;
                let Some(list) = project.chapter_playlists.get(&list) else {
                    return TitlePlay::Nothing;
                };
                let Some(timeline) = project.timeline(list.timeline) else {
                    return TitlePlay::Nothing;
                };
                // Each entry's number and the stretch it plays (entries that name no chapter are left out).
                let all: Vec<(u16, (f64, f64))> = list
                    .chapters
                    .iter()
                    .enumerate()
                    .filter_map(|(index, chapter)| {
                        let number = u16::try_from(index.checked_add(1)?).ok()?;
                        Some((number, *playlist_segments(timeline, &[*chapter]).first()?))
                    })
                    .collect();
                let numbers: Vec<u16> = all.iter().map(|(number, _)| *number).collect();
                // From the entry the VM is on: in the listed order, or (Random / Shuffle) in an order made when
                // the title starts and kept while it plays, so a jump between entries goes on with it.
                let sequential = list.order == disccraft_project::PlaybackOrder::Sequential;
                let entries: Vec<u16> = if sequential {
                    let from_here = |number: &u16| *number >= chapter;
                    numbers.iter().copied().filter(from_here).collect()
                } else {
                    kept.filter(|order| order.first() == Some(&chapter))
                        .unwrap_or_else(|| play_order(list.order, &numbers, chapter, order_seed()))
                };
                let segments: Vec<(f64, f64)> = entries
                    .iter()
                    .filter_map(|number| {
                        all.iter()
                            .find(|(entry, _)| entry == number)
                            .map(|(_, stretch)| *stretch)
                    })
                    .collect();
                if segments.is_empty() {
                    return TitlePlay::Nothing;
                }
                let order = (!sequential).then(|| entries.clone());
                (list.timeline, segments, entries, order)
            }
            Some(TitleKind::Slideshow(show)) => return TitlePlay::Slides(show),
            None => return TitlePlay::Nothing,
        };
        // The timeline's video clips (several, trimmed or moved: each plays its stretch of its own file).
        let clips = self.timeline_clips(id);
        let total = self.timeline_seconds(id);
        // M6.1168: a button's transition is a title of the disc alone (it stayed black, and the button led nowhere).
        let project = match self.session.previewed() {
            Some(disc) if self.session.project.timeline(id).is_none() => disc,
            _ => &self.session.project,
        };
        let Some(timeline) = project.timeline(id) else {
            return TitlePlay::Nothing;
        };
        // A player with a language of its own takes the first track in it, when the disc chose none, and shows the first
        // subtitles in its subtitle language, when none are shown.
        let own = self.session.project.timeline(id);
        let prefs = &self.preview_prefs;
        let audio = streams
            .0
            .or_else(|| preferred_track(own?, &prefs.audio_language));
        let subtitle = streams
            .1
            .or_else(|| preferred_subtitle(own?, &prefs.subtitle_language));
        // A chapter playlist's entry starts at its chapter of the master timeline.
        let from = resume.unwrap_or_else(|| {
            segments
                .first()
                .map_or_else(|| chapter_start(timeline, chapter), |(start, _)| *start)
        });
        // M6.1335: a sound-only timeline plays black, with its sound, to its end (as a gap before a clip there); M6.1344: so
        // does the black after the video, when the sound goes on past it.
        // M6.1358: one with nothing on it is the disc's moment of black (`disccraft_dvd::with_silent_tracks`).
        let silence = disccraft_build::SILENCE_SECONDS;
        let nothing = timeline.plays_nothing();
        let sound_only = timeline.is_sound_only() || nothing;
        let black_until = if nothing {
            (from < silence).then_some(silence)
        } else {
            self.black_until(id, &clips, from)
        };
        // The clip that plays at that time, and the position in its file (in a gap: the clip after it).
        let clip = if sound_only || black_until.is_some() {
            let end = black_until.unwrap_or(0.0);
            Some((
                crate::playback::ClipSpan {
                    asset: disccraft_project::NO_VIDEO,
                    start: end,
                    duration: 0.0,
                    source: 0.0,
                },
                0.0,
            ))
        } else {
            crate::playback::clip_at(&clips, from)
        };
        let project = match self.session.previewed() {
            Some(disc) if self.session.project.timeline(id).is_none() => disc,
            _ => &self.session.project,
        };
        let Some(timeline) = project.timeline(id) else {
            return TitlePlay::Nothing;
        };
        let video = project
            .assets
            .get(&clip.map_or(timeline.video, |(clip, _)| clip.asset))
            .map(|asset| asset.media_file().into_owned());
        let black = sound_only || black_until.is_some();
        if video.is_none() && !black {
            return TitlePlay::Nothing;
        }
        // M6.572: the clip as the disc will carry it, when a build has made it (in the Build panel's transcode
        // cache): the preview then shows the disc's picture, not the footage it is encoded from. An SD encode is the
        // whole file at the clip's file times (the same frame at the same time: frame rate and 3:2 pulldown are the
        // disc's, flagged in the stream); an HD Blu-ray's is an H.264 stream of the clip's stretch alone, from its in
        // point (M6.573: read with its index from the cache).
        let clip_index = clip
            .and_then(|(span, _)| {
                clips
                    .iter()
                    .position(|other| other.start == span.start && other.asset == span.asset)
            })
            .unwrap_or(0);
        let clip_asset = clip.map_or(timeline.video, |(span, _)| span.asset);
        // (M6.1726: as it was found, when it is of this clip, with this cache, at this edit.)
        let cache = self
            .cache_options()
            .map(|options| disccraft_build::cache_dir(&options));
        let of = (
            id,
            clip_index,
            cache,
            (self.session.document(), self.session.revision),
        );
        let disc = match found.filter(|found| found.of == of) {
            Some(found) => found.video,
            None => of.2.as_ref().and_then(|cache| {
                #[cfg(test)]
                DISC_VIDEOS_ASKED.with(|asked| asked.set(asked.get().saturating_add(1)));
                disccraft_build::disc_video(project, cache, id, clip_index)
            }),
        };
        let found = Some(DiscVideoFound {
            of,
            video: disc.clone(),
        });
        let (video, in_point, disc_picture) = match disc {
            Some((path, disccraft_build::DiscVideoStart::File)) => {
                (Some(path), None, DiscPicture::Disc)
            }
            Some((path, disccraft_build::DiscVideoStart::InPoint)) => {
                let in_point = clip.map_or(0.0, |(span, _)| span.source);
                (Some(path), Some(in_point), DiscPicture::Disc)
            }
            // (M6.1367: not waited for when it is not known yet.)
            None => {
                let picture = match self.goes_as_is_now(id, clip_asset) {
                    Some(true) => DiscPicture::Disc,
                    Some(false) => DiscPicture::Source,
                    None => DiscPicture::Checking(id, clip_asset),
                };
                (video, None, picture)
            }
        };
        // M6.1323: a gap plays black up to the clip after it, as on the disc (and in the Monitor); it was skipped.
        let in_gap = black || crate::playback::in_gap(&clips, from);
        // M6.1336: a still clip shows its picture up to its end, timed as a gap is, with no sound of its own.
        let still = clip
            .filter(|_| !in_gap)
            .and_then(|(span, _)| self.still_clip_at(id, &clips, &span))
            .map(|(index, _)| index)
            .filter(|index| disccraft_engine::still_clip(project, id, *index).is_some());
        let timed = in_gap || still.is_some();
        // Where the player starts in the file, and how a time in the file becomes a time on the timeline.
        let (file_from, offset, clip_end) = match clip {
            Some((clip, _)) if still.is_some() => (from, 0.0, Some(clip.start + clip.duration)),
            Some((clip, _)) if in_gap => (from, 0.0, Some(clip.start)),
            Some((clip, local)) => (
                local,
                clip.start - clip.source,
                (clip.duration > 0.0).then_some(clip.start + clip.duration),
            ),
            None => (from, 0.0, None),
        };
        let (local, picture_offset) = if timed {
            (from, 0.0)
        } else {
            picture_times(file_from, offset, in_point)
        };
        // M6.1528: where the title goes on elsewhere, and what follows there or at the clip's end.
        let elsewhere = goes_elsewhere(timeline, (&segments, &entries), chapter, total);
        let frame = 1.0 / self.preview_fps().max(1.0);
        let (clip_end, follows) = match (clip_end, elsewhere) {
            (Some(end), (at, _)) if end < at.unwrap_or(total) - frame => {
                (Some(end), Follows::Clip(end))
            }
            (end, (Some(at), follows)) => (Some(end.map_or(at, |end| end.min(at))), follows),
            (end, (None, follows)) => (end, follows),
        };
        // Past the clip's start when the time asked for was in a gap in front of it.
        let from = file_from + offset;
        let has_track = !timeline.audio.is_empty();
        // (A gap is silent but for an audio track.)
        let audio_path = audio_source(project, timeline, audio).filter(|_| has_track || !timed);
        // An audio clip moved along its track starts later: the sound is that far behind the picture.
        let (rate_num, rate_den) = crate::timeline_view::frame_rate(project.settings.standard);
        let frame_seconds = f64::from(rate_den) / f64::from(rate_num.max(1));
        let audio_start = f64::from(audio_start(timeline, audio)) * frame_seconds;
        // A trimmed clip plays a part of its file.
        let (trim_start, trim_end) = audio_trim(timeline, audio);
        let trim_start = f64::from(trim_start) * frame_seconds;
        let trim_end = trim_end.map(|end| f64::from(end) * frame_seconds);
        // A Blu-ray HD title shows at the disc's HD size and rate (always 16:9), not as the 720 x 480 SD frame (M6.1321:
        // also one an SD Blu-ray keeps HD).
        let hd = title_hd(project, timeline);
        let wide = hd.is_some() || timeline.wide(&project.settings);
        let (num, den) = hd.map_or_else(
            || crate::timeline_view::frame_rate(title_standard(project, timeline)),
            |(_, _, num, den)| (num, den),
        );
        // A track of several clips plays as parts, from where the playback starts.
        let chosen = audio
            .and_then(|stream| usize::from(stream).checked_sub(1))
            .and_then(|index| timeline.audio.get(index))
            .or_else(|| timeline.audio.first());
        let parts = chosen
            .map(|track| disccraft_engine::audio_track_parts(project, track, frame_seconds, from))
            .unwrap_or_default();
        let held = !timed
            && clip_end.is_some()
            && disccraft_engine::held_seconds(project, clip_asset).is_some();
        let own_end = clip_end.map(|end| end - offset).filter(|_| !held);
        let sound = audio_path.map(|path| PlayerAudio {
            // The track's sound stream of its file (M6.418).
            stream: chosen.map_or(0, |track| track.stream as usize),
            parts,
            path,
            // (The output's: `Stretch::sound_at`.)
            rate: 0,
            // An audio track runs along the whole timeline; the video file's own sound is at the picture's
            // place in the clip's file (not in its encode's, which starts at the clip's in point: M6.573).
            from: if has_track {
                Some(from - audio_start + trim_start)
            } else {
                in_point.map(|_| file_from)
            },
            // (M6.1380: up to the end of a video's sound that goes on after its pictures.)
            // (M6.1466: the video file's own sound up to the clip's out point.)
            until: chosen.filter(|_| has_track).map_or_else(
                || own_end.or(trim_end),
                |track| disccraft_engine::audio_track_until(project, track, frame_seconds),
            ),
        });
        // The picture as the disc shows it, in square pixels: the HD frame, or the SD frame at its display aspect
        // (16:9 or 4:3), so the screen does not stretch it.
        let size = hd.map_or_else(
            || sd_size(wide, title_standard(project, timeline)),
            |(width, height, _, _)| (width, height),
        );
        let stretch = Stretch {
            video: clip_asset,
            path: video,
            gap: in_gap,
            still,
            held,
            from,
            local,
            offset: picture_offset,
            clip_end: clip_end.unwrap_or(f64::INFINITY),
            ends: clip_end.is_some(),
            sound,
            track: has_track,
            // M6.1040: DTS is not decoded.
            is_dts: chosen.is_some_and(|track| disccraft_engine::is_dts_track(project, track)),
            fps: f64::from(num) / f64::from(den.max(1)),
            // M6.574: an interlaced disc's fields one after the other, as a TV shows them, when the build keeps the
            // clip's fields apart (its footage is interlaced at the disc's rate); otherwise its frames.
            fields: disc_fields(project, timeline, clip_asset).filter(|_| !timed),
            // Preferences ▸ Preview ▸ Preview playback quality (M6.341).
            size: self.preview_prefs.quality().size(size),
            speed: 1.0,
        };
        let subtitle_shown = subtitle_track(timeline, subtitle);
        TitlePlay::Timeline(Box::new(TimelinePlay {
            id,
            stretch,
            streams: (audio, subtitle),
            segments,
            entries,
            order,
            follows,
            disc_picture,
            wide,
            subtitle: subtitle_shown,
            found,
        }))
    }

    /// M13.19: plays the parental alternative `asset` of the chapter `playback` is at, in timeline `id`'s title, as
    /// the disc's version for the player's level plays it: the alternative's own video and sound, from its start (or
    /// `resume`, seconds into it), at the title's picture shape. The title's subtitles are not shown over it (the
    /// build gives the alternative none).
    fn start_preview_alternative(
        &mut self,
        mut playback: PreviewPlayback,
        (id, asset): (TimelineId, AssetId),
        resume: Option<f64>,
    ) -> PreviewPlayback {
        playback.alternative = Some((playback.at.1, id));
        let project = &self.session.project;
        let (Some(timeline), Some(video)) = (
            project.timeline(id),
            project
                .assets
                .get(&asset)
                .map(|asset| asset.media_file().into_owned()),
        ) else {
            return playback;
        };
        playback.wide = timeline.wide(&project.settings);
        let hd = title_hd(project, timeline);
        if hd.is_some() {
            playback.wide = true;
        }
        let (num, den) = hd.map_or_else(
            || crate::timeline_view::frame_rate(title_standard(project, timeline)),
            |(_, _, num, den)| (num, den),
        );
        let fps = f64::from(num) / f64::from(den.max(1));
        let size = hd.map_or_else(
            || sd_size(playback.wide, title_standard(project, timeline)),
            |(width, height, _, _)| (width, height),
        );
        let size = self.preview_prefs.quality().size(size);
        let device = match crate::audio_out::AudioDevice::open_default() {
            Ok(device) => Some(device),
            Err(message) => {
                self.status = tlf!("Playing without sound: {message}", message = message);
                None
            }
        };
        // Its own sound, at the picture's place in its file.
        let player_audio = device.as_ref().map(|device| PlayerAudio {
            stream: 0,
            parts: Vec::new(),
            path: video.clone(),
            rate: device.rate(),
            from: None,
            until: None,
        });
        let player = Player::start_sized(
            video,
            player_audio,
            resume.unwrap_or(0.0).max(0.0),
            fps,
            Some(size),
        );
        playback.out = match (device, player.audio()) {
            (Some(device), Some(feed)) => match device.play(feed) {
                Ok(out) => Some(out),
                Err(message) => {
                    self.status = tlf!("Playing without sound: {message}", message = message);
                    None
                }
            },
            _ => None,
        };
        playback.player = Some(player);
        playback
    }

    /// プレビューで再生しているタイトルの今の位置（秒。映したフレームの時刻）。
    pub(crate) fn preview_position(&self) -> Option<f64> {
        self.preview_playback
            .as_ref()
            .and_then(|playback| playback.frame.as_ref())
            .map(|(_, seconds)| *seconds)
    }

    /// モニターに映すプレビューの映像（タイトルを再生していて、フレームがあるとき）。
    pub(crate) fn preview_picture(&mut self) -> Option<PreviewPicture> {
        let playback = self.preview_playback.as_ref()?;
        let (texture, seconds) = playback.frame.clone()?;
        let wide = playback.wide;
        let fitted = playback.slides.is_some();
        let view = playback.view;
        let blend = playback.blend.clone();
        let subtitle = match (playback.timeline, playback.subtitle) {
            (Some(id), Some(track)) => self.track_subtitle(id, track, seconds),
            // A slideshow's subtitle (Create Subtitle on the slide): its name and description, in the show's colour
            // group, stroke and place, while the preview shows subtitles.
            _ => self.slide_subtitle(),
        };
        // The title a preview plays goes to the video output too (Preferences ▸ Audio/Video Output).
        self.video_out_frame = Some((
            texture.clone(),
            if wide { 16.0 / 9.0 } else { 4.0 / 3.0 },
            fitted,
        ));
        Some(PreviewPicture {
            texture,
            wide,
            fitted,
            view,
            blend,
            subtitle,
        })
    }

    /// The subtitle of the slide on screen, when the preview shows subtitles and the slide makes one (Encore's
    /// Create Subtitle): as the build draws it.
    fn slide_subtitle(&self) -> Option<crate::subtitles::ShownSubtitle> {
        self.preview.subtitle?;
        let play = self.preview_playback.as_ref()?.slides.as_ref()?;
        if play.in_black {
            return None;
        }
        self.slide_subtitle_of(play.show, play.index)
    }

    /// The subtitle that slide `index` of slideshow `show` makes, if it does ([`Self::slide_subtitle`]; M6.1424: the
    /// Monitor's too).
    pub(crate) fn slide_subtitle_of(
        &self,
        show: u64,
        index: usize,
    ) -> Option<crate::subtitles::ShownSubtitle> {
        let project = &self.session.project;
        let show = project.slideshow(show)?;
        let slide = show.slides.get(index)?;
        let text = project.slide_subtitle_text(slide);
        if text.is_empty() {
            return None;
        }
        Some(crate::subtitles::ShownSubtitle {
            cues: vec![disccraft_menu::subtitle::Cue {
                start: Tick(0),
                end: Tick(1),
                text,
                look: disccraft_project::CueLook {
                    group: None,
                    stroke: Some(slide.subtitle_stroke),
                    align: Some(slide.subtitle_align),
                    justify: None,
                    frame: None,
                },
                image: None,
            }],
            at: Tick(0),
            colors: project.subtitle_colors_or_default(show.subtitle_colors),
            group: slide.subtitle_group,
            editable: false,
            picture: None,
            // A slideshow is made in the disc's format.
            frame: None,
        })
    }

    /// Tells the VM the title is at `chapter` now (an entry or a slide ended and the next began).
    fn preview_chapter(&mut self, chapter: u16) {
        if let Some(state) = self.run_query(
            "preview.chapter",
            serde_json::json!({ "chapter": chapter, "player": true }),
        ) {
            self.preview = crate::monitor::parse_preview_state(&state);
        }
    }

    /// Starts showing slideshow `show` from slide `chapter` (from 1), or from `resume` seconds of the show.
    fn start_preview_slides(
        &mut self,
        mut playback: PreviewPlayback,
        show: u64,
        chapter: u16,
        (resume, before): (Option<f64>, Option<Before>),
    ) -> PreviewPlayback {
        let Some(found) = self.session.project.slideshow(show).cloned() else {
            return playback;
        };
        if found.slides.is_empty() {
            return playback;
        }
        let clips = self.show_clips(show);
        // The slides' own durations, or (Fit Slideshow to Audio Duration) the sound's length shared out.
        let seconds: Vec<f64> = self
            .slide_ticks(show)
            .into_iter()
            .map(crate::timeline_view::ticks_to_seconds)
            .collect();
        let held = found.held_slides(self.session.project.most_chapters());
        let slides: Vec<(AssetId, f64, f64, bool)> = found
            .slides
            .iter()
            .zip(slide_times(&seconds))
            .enumerate()
            .map(|(index, (slide, (start, end)))| {
                (
                    slide.asset,
                    start,
                    end,
                    held.get(index).copied().unwrap_or(false),
                )
            })
            .collect();
        let first = usize::from(chapter)
            .saturating_sub(1)
            .min(slides.len().saturating_sub(1));
        let from = resume
            .or_else(|| slides.get(first).map(|(_, start, _, _)| *start))
            .unwrap_or(0.0);
        let settings = &self.session.project.settings;
        playback.wide = settings.widescreen || disc_hd(settings).is_some();
        // As the build moves and places each slide.
        let looks = (0..found.slides.len())
            .map(|index| {
                let crop = found.slides.get(index).is_some_and(|slide| {
                    slide.scale == disccraft_project::SlideScale::ScaleAndCrop
                });
                let pixel = found
                    .slides
                    .get(index)
                    .and_then(|slide| self.slide_pixel(slide.asset));
                (
                    found.slide_effect(index).map(disccraft_build::slide_motion),
                    crop,
                    pixel,
                )
            })
            .collect();
        // The transition at each cut, as the build makes it: the one out of the slide before (M6.1283, as Encore's),
        // with its options (M6.1286: the slide's own with its own transition, else the show's).
        let (cuts, cut_options) = (0..found.slides.len())
            .map(|index| {
                let before = index
                    .checked_sub(1)
                    .and_then(|before| found.slides.get(before));
                let (kind, length, options) = before
                    .and_then(|slide| Some((slide.transition_out?, slide.transition_options)))
                    .map_or(
                        (
                            found.transition,
                            found.transition_duration,
                            found.transition_options,
                        ),
                        |(own, options)| (own.kind, own.duration, options),
                    );
                (
                    (
                        kind,
                        crate::timeline_view::ticks_to_seconds(length.0).max(0.0),
                    ),
                    options,
                )
            })
            .unzip();
        let (width, height) = disccraft_project::frame_size(&self.session.project.settings);
        playback.slides = Some(SlidePlay {
            slides,
            black: crate::timeline_view::ticks_to_seconds(self.show_black_ticks(show)),
            in_black: false,
            looks,
            cuts,
            cut_options,
            canvas: (f32::from(width), f32::from(height)),
            show,
            index: first,
            offset: from,
            began: Some(Instant::now()),
            silent: clips.is_empty(),
            clips,
            loop_audio: found.loop_audio,
            sound: None,
        });
        if let Some(play) = playback.slides.as_mut() {
            self.start_show_sound(play, from, before);
        }
        playback
    }

    /// The audio clips of slideshow `show`, with their lengths where they are known already.
    fn show_clips(&mut self, show: u64) -> Vec<(PathBuf, Option<f64>)> {
        let sounds = self.session.project.slideshow(show);
        let clips: Vec<(AssetId, PathBuf)> = sounds
            .map(disccraft_project::Slideshow::audio_list)
            .unwrap_or_default()
            .into_iter()
            .filter_map(|id| {
                let asset = self.session.project.assets.get(&id)?;
                Some((id, asset.media_file().into_owned()))
            })
            .collect();
        clips
            .into_iter()
            .map(|(id, path)| {
                let seconds = self.asset_seconds(id).filter(|seconds| *seconds > 0.0);
                (path, seconds)
            })
            .collect()
    }

    /// The shape of slide asset `asset`'s pixels as the build draws them (width over height), when not square: the
    /// one chosen for it, else the picture's own (a DVD-sized still has SD pixels).
    pub(crate) fn slide_pixel(&mut self, asset: AssetId) -> Option<f32> {
        let found =
            self.run_query_quiet("asset.pixelAspect", serde_json::json!({ "asset": asset.0 }))?;
        let pair = |value: &serde_json::Value| {
            let width = value.get(0)?.as_u64()?;
            let height = value.get(1)?.as_u64()?;
            // `as` is exact enough for a pixel's shape.
            (width > 0 && height > 0 && width != height).then(|| width as f32 / height as f32)
        };
        let chosen = found.get("chosen").filter(|value| !value.is_null());
        match chosen {
            Some(value) => pair(value),
            None => found.get("file").and_then(pair),
        }
    }

    /// Has the sound of the slideshow `play` play from `from` seconds of the show on: what was made ready `before` when it is
    /// that.
    fn start_show_sound(&mut self, play: &mut SlidePlay, from: f64, before: Option<Before>) {
        let end = play.end();
        let parts = disccraft_engine::show_sound_parts(&play.clips, play.loop_audio, from, end);
        play.silent = parts.is_empty();
        if play.silent {
            return;
        }
        play.silent = true;
        let device = match crate::audio_out::AudioDevice::open_default() {
            Ok(device) => device,
            Err(message) => {
                self.status = tlf!("Playing without sound: {message}", message = message);
                return;
            }
        };
        let Some(audio) = show_audio(parts, device.rate()) else {
            return;
        };
        let (mut ended, show) = before.map_or((None, None), |before| {
            (Some(before.ended), before.next.show)
        });
        let ready = show.filter(|(_, ready)| *ready == audio);
        // M6.1635: after a title that ended, what is left of its sound is heard before that of the slideshow, which was not made
        // ready (as after a clip, M6.1632). It was cut off where the output was.
        let after = ready.is_none() && ended.as_ref().is_some_and(|ended| ended.player.is_some());
        let out = Ended::output(&mut ended, ready.is_some() || after);
        let player = ready.map_or_else(
            || show_player(audio, (from, end), self.preview_fps()),
            |(player, _)| player,
        );
        let out = player
            .audio()
            .and_then(|feed| match device.play_on_as(feed, out, after) {
                Ok(out) => Some(out),
                Err(message) => {
                    self.status = tlf!("Playing without sound: {message}", message = message);
                    None
                }
            });
        if let Some(out) = &out {
            out.ends(end - from);
        }
        Ended::go_on(ended, &player);
        play.silent = out.is_none();
        play.sound = Some(ShowSound {
            player,
            out,
            length: end - from,
        });
    }

    /// The picture of slide asset `asset` for the preview: larger than the project's thumbnails, made once.
    fn slide_picture(
        &mut self,
        ctx: &egui::Context,
        asset: AssetId,
    ) -> Option<egui::TextureHandle> {
        if let Some(known) = self.preview_slides.get(&asset.0) {
            return known.clone();
        }
        let value = self.run_query_quiet(
            "asset.thumbnail",
            serde_json::json!({ "asset": asset.0, "edge": SLIDE_EDGE, "wait": false }),
        );
        if crate::project_panel::is_pending(value.as_ref()) {
            self.media_pending = true;
            return None;
        }
        let texture = value.as_ref().and_then(|value| {
            crate::project_panel::decode_rgb_texture(
                ctx,
                &format!("preview_slide_{}", asset.0),
                value,
            )
        });
        let _ = self.preview_slides.insert(asset.0, texture.clone());
        texture
    }

    /// Called as the window is drawn while a slideshow's title is shown: the slide for the time, its sound, the
    /// next slide's chapter to the VM, and the title's end.
    fn poll_preview_slides(&mut self, ctx: &egui::Context) {
        let Some(mut playback) = self.preview_playback.take() else {
            return;
        };
        let Some(mut play) = playback.slides.take() else {
            self.preview_playback = Some(playback);
            return;
        };
        // Paused: the clock stops where it is and the sound with it.
        if self.preview_paused {
            if let Some(began) = play.began.take() {
                play.offset += began.elapsed().as_secs_f64();
            }
            play.sound = None;
            playback.next = None;
            playback.slides = Some(play);
            self.preview_playback = Some(playback);
            return;
        }
        let began = *play.began.get_or_insert_with(Instant::now);
        let times: Vec<(f64, f64)> = play
            .slides
            .iter()
            .map(|(_, start, end, _)| (*start, *end))
            .collect();
        let held: Vec<bool> = play.slides.iter().map(|(.., held)| *held).collect();
        // The slide the VM is on; one that stays up holds the clock at its end.
        let on = usize::from(playback.at.1).saturating_sub(1);
        let place = show_place(
            &times,
            &held,
            on,
            play.offset + began.elapsed().as_secs_f64(),
        );
        let (index, position) = (place.index, place.position);
        if place.held_back {
            play.offset = position;
            play.began = Some(Instant::now());
        }
        // Waiting on a slide for Next: silent, as on the disc (the sound starts again from here with Next).
        if place.waiting {
            play.sound = None;
        }
        let last = play.slides.len().saturating_sub(1);
        let past = play
            .slides
            .get(last)
            .filter(|(.., held)| index >= last && !held)
            .map(|(_, _, end, _)| position - end)
            .filter(|past| *past >= 0.0);
        let finished = past.is_some_and(|past| past >= play.black);
        play.index = index;
        let show = Cuts {
            times: &times,
            cuts: &play.cuts,
            held: &held,
        };
        play.in_black = past.is_some() && !finished;
        if play.in_black {
            // M6.1430: black after the last slide while its sound goes on.
            let black = ctx.load_texture(
                "preview_show_black",
                egui::ColorImage::filled([16, 9], crate::theme::PICTURE_BLACK),
                egui::TextureOptions::NEAREST,
            );
            playback.frame = Some((black, position));
            playback.view = SlideView {
                crop: true,
                ..SlideView::default()
            };
            playback.blend = None;
        } else if let Some((asset, ..)) = play.slides.get(index).copied() {
            let texture = self
                .slide_picture(ctx, asset)
                .or_else(|| playback.frame.as_ref().map(|(texture, _)| texture.clone()));
            playback.frame = texture.map(|texture| (texture, position));
            // Its pan and zoom at this point of the slide, as the build moves it.
            let (motion, crop, pixel) = play
                .looks
                .get(index)
                .copied()
                .unwrap_or((None, false, None));
            playback.view = SlideView {
                motion: motion.map(|motion| motion.at(moment_at(show, index, position))),
                crop,
                pixel,
            };
            // A transition at the cut before or after it: the neighbour as the build shows it there.
            playback.blend = transition_at(show, index, position).and_then(|cut| {
                let (asset, ..) = play.slides.get(cut.other).copied()?;
                let texture = self.slide_picture(ctx, asset)?;
                let (motion, crop, pixel) = play
                    .looks
                    .get(cut.other)
                    .copied()
                    .unwrap_or((None, false, None));
                // The cut is before the slide coming in.
                let coming = if cut.current_is_to { index } else { cut.other };
                Some(SlideBlend {
                    kind: cut.kind,
                    alpha: cut.alpha,
                    texture,
                    view: SlideView {
                        motion: motion
                            .map(|motion| motion.at(moment_at(show, cut.other, position))),
                        crop,
                        pixel,
                    },
                    current_is_to: cut.current_is_to,
                    options: play.cut_options.get(coming).copied().unwrap_or_default(),
                    canvas: play.canvas,
                })
            });
        }
        // M6.1046: the next slide's picture is made while this one is up (on a thread of its own).
        if let Some((asset, ..)) = play.slides.get(index.saturating_add(1)).copied() {
            let _ = self.slide_picture(ctx, asset);
        }
        // M6.1528: the output is gone: the sound comes back on the device there is now.
        let lost = play.sound.as_ref().and_then(|sound| sound.out.as_ref());
        if lost.is_some_and(|out| out.is_lost()) && self.sound_is_back() {
            (play.sound, playback.next) = (None, None);
        }
        // The sound from here on, when none plays (after a pause, or a slide that waited).
        if !play.silent && !finished && !place.waiting && play.sound.is_none() {
            self.start_show_sound(&mut play, position, None);
        }
        // (A show whose last slide waits for the viewer has no end of its own.)
        let ends = play.slides.last().is_some_and(|(.., held)| !held);
        let soon = ends && !finished && position >= play.end() - READY_AHEAD;
        let at = playback.at;
        // M6.1048: a long show's last slides are all in its last chapter.
        let chapter = index
            .saturating_add(1)
            .min(self.session.project.most_chapters());
        let chapter = u16::try_from(chapter).unwrap_or(u16::MAX);
        playback.slides = Some(play);
        self.preview_playback = Some(playback);
        if finished {
            let ended = self.preview_playback.take();
            self.preview_before = ended.map(|playback| playback.ended(false));
            self.send_remote(RemoteKey::Finish);
            self.preview_goes_on(ctx);
        } else if chapter > at.1 {
            // The next slide came up by itself: the VM follows, and the show runs on.
            self.preview_chapter(chapter);
            if self.preview.title == Some((at.0, chapter))
                && let Some(playback) = self.preview_playback.as_mut()
            {
                playback.at = (at.0, chapter);
            }
        }
        if soon {
            self.make_preview_next_ready(ctx);
        }
        ctx.request_repaint_after(std::time::Duration::from_millis(33));
    }

    /// テレビ方式のフレームレート（フレーム / 秒）。
    pub(crate) fn preview_fps(&self) -> f64 {
        let (num, den) = crate::timeline_view::frame_rate(self.session.project.settings.standard);
        f64::from(num) / f64::from(den.max(1))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        ShowPlace, TitleKind, audio_source, chapter_start, parental_alternative, playlist_segments,
        preferred_track, show_place, slide_at, slide_times, subtitle_track, title_kind,
        title_timeline,
    };
    use disccraft_project::{
        Asset, AssetId, AssetKind, AudioTrack, Chapter, Project, SubtitleTrack, Tick, Timeline,
        TimelineId,
    };
    use std::path::PathBuf;

    /// The clip of a show that sounds first from `from` seconds on, and from where in it: its number in `lengths`.
    fn sound_at(lengths: &[Option<f64>], from: f64, looped: bool) -> Option<(usize, f64)> {
        let clip = |(number, length): (usize, &Option<f64>)| (number.to_string().into(), *length);
        let clips: Vec<(PathBuf, Option<f64>)> = lengths.iter().enumerate().map(clip).collect();
        let parts = disccraft_engine::show_sound_parts(&clips, looped, from, 100.0);
        let part = parts.first()?;
        let number = clips.iter().position(|(path, _)| *path == part.path)?;
        Some((number, part.from))
    }

    fn timeline(id: u64, video: u64) -> Timeline {
        Timeline {
            parental_level: None,
            parental_alternative: disccraft_project::Link::NotSet,
            parental_chapters: Vec::new(),
            id: TimelineId(id),
            name: format!("T{id}"),
            video: AssetId(video),
            more_video: Vec::new(),
            video_gaps: Vec::new(),
            end_gap: 0,
            still_scales: Vec::new(),
            subtitle_colors: None,
            subtitle_color_set_name: None,
            video_trims: Vec::new(),
            audio: Vec::new(),
            subtitles: Vec::new(),
            chapters: vec![chapter(0)],
            end_action: disccraft_project::Link::NotSet,
            end_action_streams: Default::default(),
            menu_remote: disccraft_project::Link::NotSet,
            menu_remote_streams: Default::default(),
            popup_menu: disccraft_project::Link::NotSet,
            override_link: None,
            override_streams: Default::default(),
            description: String::new(),
            prohibited_ops: Vec::new(),
            widescreen: None,
        }
    }

    /// M13.19: the version the player plays replaces the chapters whose level is above its range: with chapter 2
    /// for level 5 (alternative 8) and chapter 3 for level 3 (alternative 9), the versions are levels 5–8 (none
    /// replaced), 3–4 (chapter 2) and 1–2 (chapters 2 and 3).
    #[test]
    fn a_version_plays_the_alternatives_of_the_chapters_it_replaces() {
        let mut timeline = timeline(1, 1);
        timeline.chapters = vec![chapter(0), chapter(10), chapter(20)];
        timeline.parental_chapters = vec![
            disccraft_project::ParentalChapter {
                chapter: 1,
                level: 5,
                alternative: AssetId(8),
            },
            disccraft_project::ParentalChapter {
                chapter: 2,
                level: 3,
                alternative: AssetId(9),
            },
        ];
        let played = |variant: Option<usize>| -> Vec<Option<AssetId>> {
            (1..=3)
                .map(|chapter| parental_alternative(&timeline, variant, chapter))
                .collect()
        };
        assert_eq!(played(None), [None, None, None]);
        assert_eq!(played(Some(0)), [None, None, None]);
        assert_eq!(played(Some(1)), [None, Some(AssetId(8)), None]);
        assert_eq!(played(Some(2)), [None, Some(AssetId(8)), Some(AssetId(9))]);
        assert_eq!(played(Some(3)), [None, None, None]);
        assert_eq!(parental_alternative(&timeline, Some(1), 0), None);
    }

    fn asset(id: u64, path: &str) -> Asset {
        Asset {
            id: AssetId(id),
            name: path.to_owned(),
            path: path.to_owned(),
            kind: AssetKind::Video,
            offline: false,
            cues: None,
            composition: None,
            description: String::new(),
            transcode_kbps: None,
            pixel_aspect: None,
            located_dvd: None,
            located_bluray: None,
            ignore_alpha: false,
            transcode_mode: Default::default(),
            transcode_audio: Default::default(),
            transcode_preset: None,
            bluray_transcode: None,
            transcode_film: false,
            bluray_video: None,
            bluray_codec: None,
            transcode_quality: disccraft_project::BEST_QUALITY,
            transcode_gop_m: None,
            transcode_gop_n: None,
            transcode_audio_kbps: None,
            transcode_min_kbps: None,
            transcode_field_order: None,
            bluray_min_kbps: None,
            bluray_gop_m: None,
            bluray_gop_n: None,
            bluray_audio_kbps: None,
            bluray_field_order: None,
            max_render_quality: false,
            frame_blend: false,
            menu_file: false,
            sound_past_pictures: false,
            sound_unknown: false,
            joins_moved_sound: false,
            moved_unknown: false,
        }
    }

    fn chapter(ticks: i64) -> Chapter {
        Chapter {
            time: Tick(ticks),
            name: String::new(),
            poster: None,
            ..Default::default()
        }
    }

    /// M6.253: the titles after the timelines are the slideshows, then the chapter playlists.
    #[test]
    fn a_title_is_a_timeline_a_slideshow_or_a_chapter_playlist()
    -> Result<(), Box<dyn std::error::Error>> {
        let mut project = Project::default();
        let video = project.add_asset(std::path::Path::new("movie.m2v"))?;
        let timeline = project.add_timeline(video, None)?;
        let show = project.add_slideshow(None)?;
        let list = project.add_chapter_playlist(timeline, None)?;
        assert_eq!(title_kind(&project, 1), Some(TitleKind::Timeline(timeline)));
        assert_eq!(title_kind(&project, 2), Some(TitleKind::Slideshow(show)));
        assert_eq!(
            title_kind(&project, 3),
            Some(TitleKind::ChapterPlaylist(list))
        );
        assert_eq!(title_kind(&project, 4), None);
        assert_eq!(title_kind(&project, 0), None);
        Ok(())
    }

    /// A chapter playlist's entries are stretches of its master timeline: each chapter to the next one's point,
    /// the last chapter to the end.
    #[test]
    fn a_chapter_playlist_plays_its_chapters_stretches() {
        let second = 254_016_000_000_i64;
        let mut master = timeline(1, 1);
        master.chapters = vec![chapter(0), chapter(10 * second), chapter(25 * second)];
        // Chapters 3, 1, 2, and one the timeline does not have.
        let segments = playlist_segments(&master, &[2, 0, 1, 7]);
        assert_eq!(
            segments,
            vec![(25.0, f64::INFINITY), (0.0, 10.0), (10.0, 25.0)]
        );
        assert!(playlist_segments(&master, &[]).is_empty());
    }

    /// The slide for a time of the show, and the audio clip for it.
    #[test]
    fn a_slideshow_shows_the_slide_and_plays_the_clip_for_the_time() {
        let times = slide_times(&[5.0, 3.0, 4.0]);
        assert_eq!(times, vec![(0.0, 5.0), (5.0, 8.0), (8.0, 12.0)]);
        assert_eq!(slide_at(&times, 0.0), 0);
        assert_eq!(slide_at(&times, 4.99), 0);
        assert_eq!(slide_at(&times, 5.0), 1);
        assert_eq!(slide_at(&times, 11.0), 2);
        assert_eq!(slide_at(&times, 99.0), 2);
        assert_eq!(slide_at(&times, -1.0), 0);
        assert_eq!(slide_at(&[], 1.0), 0);

        // Two clips of 4 and 6 seconds.
        let clips = [Some(4.0), Some(6.0)];
        assert_eq!(sound_at(&clips, 0.0, false), Some((0, 0.0)));
        assert_eq!(sound_at(&clips, 5.5, false), Some((1, 1.5)));
        assert_eq!(sound_at(&clips, 10.0, false), None);
        // Looping: they start over.
        assert_eq!(sound_at(&clips, 10.0, true), Some((0, 0.0)));
        assert_eq!(sound_at(&clips, 25.0, true), Some((1, 1.0)));
        // A clip of unknown length is taken to last.
        assert_eq!(sound_at(&[Some(4.0), None], 30.0, true), Some((1, 26.0)));
        assert_eq!(sound_at(&[], 1.0, true), None);
    }

    /// M6.312: a slide that stays up (Manual Advance) holds the show at its end and waits there silent, as the
    /// disc's still cell does; Next goes on from there, so the sound picks up where it stopped instead of playing
    /// the slide's part again.
    #[test]
    fn a_held_slide_waits_silent_and_next_goes_on_from_its_end() {
        let times = slide_times(&[5.0, 3.0, 4.0]);
        let held = [false, true, false];
        // Slide 2 plays as any other.
        let place = show_place(&times, &held, 1, 6.0);
        assert_eq!(
            (place.index, place.held_back, place.waiting),
            (1, false, false)
        );
        // Its end reached (the clock ran on): held back to it, waiting.
        let place = show_place(&times, &held, 1, 9.5);
        assert_eq!(
            place,
            ShowPlace {
                index: 1,
                position: 8.0,
                held_back: true,
                waiting: true
            }
        );
        // Next: the VM is on slide 3, which starts at that end, and the sound goes on from there.
        let place = show_place(&times, &held, 2, 8.0);
        assert_eq!((place.index, place.waiting), (2, false));
        assert_eq!(
            sound_at(&[Some(4.0), Some(6.0)], place.position, false),
            Some((1, 4.0))
        );
        // A slide that does not stay up runs on into the next.
        let place = show_place(&times, &[false; 3], 0, 5.5);
        assert_eq!(
            (place.index, place.held_back, place.waiting),
            (1, false, false)
        );
        // The last slide, held: it waits past its end.
        let place = show_place(&times, &[false, false, true], 2, 30.0);
        assert_eq!((place.index, place.waiting), (2, true));
        assert!(!show_place(&times, &[false, false, true], 2, 11.0).waiting);
        // No slides at all.
        assert!(!show_place(&[], &[], 0, 1.0).waiting);
    }

    #[test]
    fn a_bluray_hd_disc_previews_at_its_hd_size() {
        use disccraft_project::{BdVideo, DiscKind, DiscSettings};
        let mut settings = DiscSettings::default();
        assert_eq!(super::disc_hd(&settings), None);
        settings.bd_video = BdVideo::Hd1080p23;
        // A DVD has no HD titles, whatever the Blu-ray setting says.
        assert_eq!(super::disc_hd(&settings), None);
        settings.kind = DiscKind::BluRay;
        assert_eq!(super::disc_hd(&settings), Some((1920, 1080, 24_000, 1001)));
        settings.bd_video = BdVideo::Sd;
        assert_eq!(super::disc_hd(&settings), None);
        // An SD title at its display aspect, in square pixels.
        use disccraft_project::VideoStandard;
        assert_eq!(super::sd_size(true, VideoStandard::Ntsc), (853, 480));
        assert_eq!(super::sd_size(false, VideoStandard::Ntsc), (640, 480));
        assert_eq!(super::sd_size(true, VideoStandard::Pal), (1024, 576));
        assert_eq!(super::sd_size(false, VideoStandard::Pal), (768, 576));
    }

    #[test]
    fn titles_are_the_timelines_in_order() {
        let mut project = Project::default();
        for id in [3, 7] {
            let _ = project.timelines.insert(TimelineId(id), timeline(id, 1));
        }
        assert_eq!(title_timeline(&project, 1), Some(TimelineId(3)));
        assert_eq!(title_timeline(&project, 2), Some(TimelineId(7)));
        // After the timelines come slideshows and chapter playlists: not played here.
        assert_eq!(title_timeline(&project, 3), None);
        assert_eq!(title_timeline(&project, 0), None);
    }

    #[test]
    fn a_chapter_plays_from_its_point() {
        let mut movie = timeline(1, 1);
        movie.chapters.push(chapter(254_016_000_000 * 5 / 2));
        assert_eq!(chapter_start(&movie, 1), 0.0);
        assert!((chapter_start(&movie, 2) - 2.5).abs() < 1e-9);
        // A chapter the timeline does not have: from the start.
        assert_eq!(chapter_start(&movie, 9), 0.0);
        assert_eq!(chapter_start(&movie, 0), 0.0);
    }

    #[test]
    fn the_sound_is_the_track_the_disc_chose() {
        let mut project = Project::default();
        for (id, path) in [(1, "movie.mp4"), (2, "ja.wav"), (3, "en.ac3")] {
            let _ = project.assets.insert(AssetId(id), asset(id, path));
        }
        let mut movie = timeline(4, 1);
        // No audio tracks: the video file's own sound.
        assert_eq!(
            audio_source(&project, &movie, Some(1)),
            Some(PathBuf::from("movie.mp4"))
        );
        movie.audio = vec![
            AudioTrack {
                more: Vec::new(),
                asset: AssetId(2),
                stream: 0,
                language: "ja".to_owned(),
                start: 0,
                trim_start: 0,
                trim_end: None,
                end_gap: 0,
            },
            AudioTrack {
                more: Vec::new(),
                asset: AssetId(3),
                stream: 0,
                language: "en".to_owned(),
                start: 0,
                trim_start: 0,
                trim_end: None,
                end_gap: 0,
            },
        ];
        // M6.257: a player that prefers a language takes the first track in it; without one (or a track in
        // it), the disc's first.
        assert_eq!(preferred_track(&movie, "en"), Some(2));
        assert_eq!(preferred_track(&movie, "EN"), Some(2));
        assert_eq!(preferred_track(&movie, "ja"), Some(1));
        assert_eq!(preferred_track(&movie, "fr"), None);
        assert_eq!(preferred_track(&movie, ""), None);
        // M6.293: a player's subtitle language shows its first subtitle track in it.
        movie.subtitles = ["en", "ja"]
            .iter()
            .map(|language| disccraft_project::SubtitleTrack {
                stream: 0,
                asset: AssetId(9),
                language: (*language).to_owned(),
                group: 0,
                spans: Vec::new(),
            })
            .collect();
        assert_eq!(super::preferred_subtitle(&movie, "JA"), Some(2));
        assert_eq!(super::preferred_subtitle(&movie, "en"), Some(1));
        assert_eq!(super::preferred_subtitle(&movie, "fr"), None);
        assert_eq!(super::preferred_subtitle(&movie, ""), None);
        assert_eq!(
            audio_source(&project, &movie, Some(2)),
            Some(PathBuf::from("en.ac3"))
        );
        // A moved clip's start goes with the track that is heard.
        if let Some(track) = movie.audio.get_mut(1) {
            track.start = 45;
        }
        assert_eq!(super::audio_start(&movie, Some(2)), 45);
        assert_eq!(super::audio_start(&movie, Some(1)), 0);
        assert_eq!(super::audio_start(&movie, None), 0);
        // None chosen, or one the timeline does not have: the first track.
        assert_eq!(
            audio_source(&project, &movie, None),
            Some(PathBuf::from("ja.wav"))
        );
        assert_eq!(
            audio_source(&project, &movie, Some(8)),
            Some(PathBuf::from("ja.wav"))
        );
    }

    #[test]
    fn the_subtitle_is_the_stream_shown() {
        let mut movie = timeline(1, 1);
        movie.subtitles = vec![
            SubtitleTrack {
                stream: 0,
                asset: AssetId(5),
                language: "ja".to_owned(),
                group: 0,
                spans: Vec::new(),
            },
            SubtitleTrack {
                stream: 0,
                asset: AssetId(6),
                language: "en".to_owned(),
                group: 0,
                spans: Vec::new(),
            },
        ];
        assert_eq!(subtitle_track(&movie, Some(2)), Some(1));
        assert_eq!(subtitle_track(&movie, None), None);
        assert_eq!(subtitle_track(&movie, Some(3)), None);
    }
}

#[cfg(test)]
mod slide_view_tests {
    use super::{SlideView, slide_rect};
    use disccraft_project::{SlideEffect, SlidePan, SlideZoom};

    fn close(a: egui::Rect, b: [f32; 4]) -> bool {
        [a.min.x, a.min.y, a.max.x, a.max.y]
            .iter()
            .zip(b)
            .all(|(got, want)| (got - want).abs() < 0.5)
    }

    /// The preview places a slide as the build moves it: fitted (or filling the frame), then grown about the
    /// view's centre; a pan to the right starts with the picture's right edge on the frame's and ends with its
    /// left edge on the frame's left.
    #[test]
    fn slides_are_placed_as_the_build_moves_them() {
        let frame = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(400.0, 300.0));
        let wide = egui::vec2(800.0, 400.0);
        let still = SlideView::default();
        assert!(close(
            slide_rect(frame, wide, still).unwrap_or(frame),
            [0.0, 50.0, 400.0, 250.0]
        ));
        let crop = SlideView {
            crop: true,
            ..still
        };
        assert!(close(
            slide_rect(frame, wide, crop).unwrap_or(frame),
            [-100.0, 0.0, 500.0, 300.0]
        ));
        let pan = disccraft_build::slide_motion(SlideEffect {
            pan: SlidePan::Right,
            zoom: SlideZoom::None,
        });
        let full = egui::vec2(400.0, 300.0);
        let at = |t: f32| {
            slide_rect(
                frame,
                full,
                SlideView {
                    motion: Some(pan.at(t)),
                    crop: false,
                    pixel: None,
                },
            )
            .unwrap_or(frame)
        };
        assert!((at(0.0).max.x - 400.0).abs() < 0.5, "{:?}", at(0.0));
        assert!((at(1.0).min.x - 0.0).abs() < 0.5, "{:?}", at(1.0));
        // Grown all the way through, centred up and down.
        assert!((at(0.5).height() - 300.0 * 1.15).abs() < 0.5);
        assert!((at(0.5).center().y - 150.0).abs() < 0.5);
        assert!(slide_rect(frame, egui::Vec2::ZERO, still).is_none());
        // M6.321: a 720 x 480 still of SD pixels (8:9) fills a 4:3 frame, as on the disc; of square ones it is
        // letterboxed.
        let sd = egui::vec2(720.0, 480.0);
        let shaped = SlideView {
            pixel: Some(8.0 / 9.0),
            ..still
        };
        assert!(close(
            slide_rect(frame, sd, shaped).unwrap_or(frame),
            [0.0, 0.0, 400.0, 300.0]
        ));
        let square = slide_rect(frame, sd, still).unwrap_or(frame);
        assert!((square.height() - 400.0 / 1.5).abs() < 0.5, "{square:?}");
    }
}

#[cfg(test)]
mod transition_tests {
    use super::{Cuts, moment_at, transition_at};
    use disccraft_project::TransitionKind;

    /// As the build: a 2-second cross dissolve between 6-second slides runs from 5 to 7 seconds, half on each
    /// side of the cut; it is cut to half the shorter slide; a hard cut and the ends of the show have none.
    #[test]
    fn transitions_run_across_the_cut() {
        let times = [(0.0, 6.0), (6.0, 12.0), (12.0, 13.0)];
        let cuts = [
            (TransitionKind::None, 0.0),
            (TransitionKind::CrossDissolve, 2.0),
            (TransitionKind::Wipe, 4.0),
        ];
        let show = Cuts {
            times: &times,
            cuts: &cuts,
            held: &[false; 3],
        };
        assert_eq!(transition_at(show, 0, 4.9), None);
        let going = transition_at(show, 0, 5.5).unwrap_or_else(|| panic!("no cut"));
        assert_eq!((going.other, going.current_is_to), (1, false));
        assert!((going.alpha - 0.25).abs() < 1e-4);
        let coming = transition_at(show, 1, 6.5).unwrap_or_else(|| panic!("no cut"));
        assert_eq!((coming.other, coming.current_is_to), (0, true));
        assert!((coming.alpha - 0.75).abs() < 1e-4);
        assert_eq!(transition_at(show, 1, 7.0), None);
        // The 4-second wipe into a 1-second slide is cut to half a second each side.
        assert_eq!(transition_at(show, 1, 11.4), None);
        let wipe = transition_at(show, 1, 11.75).unwrap_or_else(|| panic!("no cut"));
        assert_eq!(wipe.kind, TransitionKind::Wipe);
        assert!((wipe.alpha - 0.25).abs() < 1e-4);
        let none = [(TransitionKind::None, 0.0), (TransitionKind::None, 2.0)];
        let hard = Cuts {
            times: &times[..2],
            cuts: &none,
            held: &[],
        };
        assert_eq!(transition_at(hard, 0, 5.9), None);
        // M6.801: each slide moves from where it is first seen to where it is last seen: the first from 0 to 7 (the
        // dissolve's second half), the second from 5 to 12.5.
        let close = |slide: usize, position: f64, expected: f32| {
            let moment = moment_at(show, slide, position);
            assert!(
                (moment - expected).abs() < 1e-6,
                "{slide} {position}: {moment}"
            );
        };
        close(0, 0.0, 0.0);
        close(0, 3.5, 0.5);
        close(0, 7.0, 1.0);
        close(1, 5.0, 0.0);
        close(1, 6.0, 1.0 / 7.5);
        close(1, 12.5, 1.0);
        close(2, 13.0, 1.0);
        assert_eq!(moment_at(show, 9, 1.0), 0.0);
    }

    /// M6.802: a slide that stays up waits on its own picture, its pan and zoom done, and the whole transition comes
    /// after the cut, at most half of the slide coming in.
    #[test]
    fn a_slide_that_stays_up_is_left_by_the_whole_transition() {
        let times = [(0.0, 6.0), (6.0, 12.0), (12.0, 13.0)];
        let cuts = [
            (TransitionKind::None, 0.0),
            (TransitionKind::CrossDissolve, 2.0),
            (TransitionKind::Wipe, 4.0),
        ];
        let show = Cuts {
            times: &times,
            cuts: &cuts,
            held: &[true, true, false],
        };
        for position in [5.0, 5.9, 6.0] {
            assert_eq!(transition_at(show, 0, position), None, "{position}");
        }
        assert_eq!(moment_at(show, 0, 6.0), 1.0);
        let coming = transition_at(show, 1, 6.5).unwrap_or_else(|| panic!("no cut"));
        assert_eq!((coming.other, coming.current_is_to), (0, true));
        assert!((coming.alpha - 0.25).abs() < 1e-4);
        assert_eq!(moment_at(show, 0, 7.0), 1.0);
        assert_eq!(transition_at(show, 1, 8.0), None);
        // The wipe takes half of the one-second slide it goes to.
        let wipe = transition_at(show, 2, 12.25).unwrap_or_else(|| panic!("no cut"));
        assert!((wipe.alpha - 0.5).abs() < 1e-4);
        assert_eq!(transition_at(show, 2, 12.5), None);
    }
}

#[cfg(test)]
mod order_tests {
    use super::{RANDOM_PLAYS, play_order};
    use disccraft_project::PlaybackOrder;

    /// Shuffle plays every entry once from the one asked for; Random keeps picking entries of the list; the
    /// seed changes the order.
    #[test]
    fn random_and_shuffle_orders() {
        let numbers = [1, 2, 3, 4, 5];
        let shuffled = play_order(PlaybackOrder::Shuffle, &numbers, 3, 42);
        assert_eq!(shuffled.first(), Some(&3));
        let mut sorted = shuffled.clone();
        sorted.sort_unstable();
        assert_eq!(sorted, numbers.to_vec());
        let random = play_order(PlaybackOrder::Random, &numbers, 2, 7);
        assert_eq!(random.len(), RANDOM_PLAYS);
        assert_eq!(random.first(), Some(&2));
        assert!(random.iter().all(|number| numbers.contains(number)));
        let orders: std::collections::BTreeSet<Vec<u16>> = (1..20)
            .map(|seed| play_order(PlaybackOrder::Shuffle, &numbers, 1, seed))
            .collect();
        assert!(orders.len() > 1, "{orders:?}");
    }
}

#[cfg(test)]
mod picture_time_tests {
    use super::picture_times;

    #[test]
    fn an_encode_from_the_in_point_plays_the_same_moment() {
        // A clip at 10 s on the timeline from 4 s into its file, played from 6 s into the file (12 s on the timeline).
        let (file_from, offset) = (6.0, 10.0 - 4.0);
        assert_eq!(picture_times(file_from, offset, None), (6.0, 6.0));
        // Its encode starts at the in point: 2 s into the encode, which is still 12 s on the timeline.
        let (from, shift) = picture_times(file_from, offset, Some(4.0));
        assert_eq!((from, shift), (2.0, 10.0));
        assert!((from + shift - (file_from + offset)).abs() < 1e-9);
        // Never before the encode's start.
        assert_eq!(picture_times(3.0, offset, Some(4.0)).0, 0.0);
    }
}

#[cfg(test)]
mod soft_edge_tests {
    use super::{SlideBlend, SlideView, draw_slides};
    use disccraft_project::{TransitionAntiAliasing, TransitionKind, TransitionOptions};

    /// M6.1291: with Anti-Aliasing the preview fades the slides across a transition's edges as the build blends them:
    /// corners of its meshes are partly opaque (a Wipe's, a Clock Wipe's and an Iris Round's bands, a Slide's and a
    /// Zoom's frame, a border's strips). With hard edges every corner is opaque.
    #[test]
    fn soft_edges_fade_in_the_preview() {
        let ctx = egui::Context::default();
        let picture = |name: &str, level: u8| {
            ctx.load_texture(
                name,
                egui::ColorImage::filled([16, 12], crate::theme::gray(level)),
                egui::TextureOptions::LINEAR,
            )
        };
        let (from, to) = (picture("from", 60), picture("to", 200));
        let fading = |kind: TransitionKind, anti_aliasing: TransitionAntiAliasing, border: u32| {
            let blend = SlideBlend {
                kind,
                alpha: 0.4,
                texture: to.clone(),
                view: SlideView::default(),
                current_is_to: false,
                options: TransitionOptions {
                    anti_aliasing,
                    border_width: border,
                    position: [200, 100],
                    ..TransitionOptions::default()
                },
                canvas: (720.0, 480.0),
            };
            let mut output = ctx.run_ui(egui::RawInput::default(), |ui| {
                let frame =
                    egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(720.0, 480.0));
                draw_slides(
                    ui.painter(),
                    frame,
                    (&from, SlideView::default()),
                    Some(&blend),
                );
            });
            // No renderer takes the pictures here.
            output.textures_delta.clear();
            output
                .shapes
                .iter()
                .filter_map(|clipped| match &clipped.shape {
                    egui::Shape::Mesh(mesh) => Some(
                        mesh.vertices
                            .iter()
                            .filter(|vertex| (1..255).contains(&vertex.color.a()))
                            .count(),
                    ),
                    _ => None,
                })
                .sum::<usize>()
        };
        for kind in [
            TransitionKind::Wipe,
            TransitionKind::ClockWipe,
            TransitionKind::IrisRound,
            TransitionKind::Slide,
            TransitionKind::Zoom,
        ] {
            assert!(
                fading(kind, TransitionAntiAliasing::High, 0) > 0,
                "{kind:?}"
            );
            assert!(
                fading(kind, TransitionAntiAliasing::Low, 12) > 0,
                "{kind:?}"
            );
            assert_eq!(fading(kind, TransitionAntiAliasing::Off, 12), 0, "{kind:?}");
        }
    }
}

/// The Project Preview of a Blu-ray whose title (the tests' 4-second colour bars, made without ffmpeg) has a pop-up menu, and
/// plays again and again (its end action); once the pop-up is made and the title's picture shown. M6.1621: of
/// [`a_titles_popup_is_ready_before_it_is_opened`], for the tests after it. With the folder of the bars, and the hash of the
/// pop-up's page.
#[cfg(test)]
fn popup_title(name: &str) -> (disccraft_test_support::TempDir, crate::ui_test::Window, u64) {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use serde_json::json;
    let dir = disccraft_test_support::TempDir::new(name).unwrap();
    let fixture = dir.join("ntsc_bars.m2v");
    disccraft_test_support::made::bars(&fixture).unwrap();
    let mut window = crate::ui_test::Window::new();
    let _ = window.run("disc.setKind", json!({ "kind": "bluRay" }));
    let asset = window.run("asset.import", json!({ "path": fixture }))["asset"]
        .as_u64()
        .unwrap();
    let timeline = window.run(
        "timeline.create",
        json!({ "asset": asset, "name": "Feature" }),
    )["timeline"]
        .as_u64()
        .unwrap();
    let menu = window.run("menu.create", json!({ "name": "Pop-up" }))["menu"]
        .as_u64()
        .unwrap();
    let _ = window.run(
        "menu.addButton",
        json!({ "menu": menu, "label": "Chapter 1", "target": { "timeline": timeline, "chapter": 0 } }),
    );
    let _ = window.run("menu.setPopup", json!({ "menu": menu, "on": true }));
    let _ = window.run(
        "timeline.setPopupMenu",
        json!({ "timeline": timeline, "menu": menu }),
    );
    // (The title plays again and again: on a busy machine it can end before its pop-up is made.)
    let _ = window.run(
        "timeline.setEndAction",
        json!({ "timeline": timeline, "target": { "timeline": timeline, "chapter": 0 } }),
    );
    window
        .app
        .preview_from(crate::app::Selection::Timeline(TimelineId(timeline)));
    let page = window
        .app
        .session
        .project
        .menu(disccraft_project::MenuId(menu))
        .cloned()
        .unwrap();
    let hash = window.app.picture_hash(&page);
    // The title plays; its pop-up is made meanwhile, without being asked for. M6.1369: and until the title's picture is
    // shown, which the pop-up is drawn over: on a busy machine the pop-up was ready before the title's first picture.
    let started = std::time::Instant::now();
    while !window.app.popup_pages.is_ready(&window.ctx, hash) || !shows_title(&window) {
        assert!(
            started.elapsed() < disccraft_test_support::LONGEST_WAIT,
            "the pop-up was not made, or the title not shown"
        );
        let _ = window.pass(Vec::new());
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    (dir, window, hash)
}

/// Whether the preview shows its title's picture.
#[cfg(test)]
fn shows_title(window: &crate::ui_test::Window) -> bool {
    (window.app.preview_playback.as_ref()).is_some_and(|playback| playback.frame.is_some())
}

/// M6.1621: how many times a title the preview played has ended by itself on this thread ([`ENDED`]).
#[cfg(test)]
fn titles_ended() -> usize {
    ENDED.with(std::cell::Cell::get)
}

/// M6.624: a tester saw the title stop for a moment when the Blu-ray pop-up opened in the preview (the first time:
/// its page was drawn on the window's thread, 1.8 s on the tester's PSD pop-up). Once a title with a pop-up plays,
/// its page is made on a thread of its own before Pop-up Menu is pressed, and the pass that opens it draws it at
/// once. M6.1617: of the tests' colour bars, made without ffmpeg (it was skipped, without a word, when the bars the tests
/// that use ffmpeg make were not there). M6.1621: the key opens it at once; a title that ends in the pass after that plays
/// again with it closed, as on the disc ([`a_pop_up_opened_as_its_title_ends_closes_as_it_plays_again`]), and the key is
/// pressed again then (once on a busy computer, that pass was the one where the 4-second title ended, and the pop-up was
/// found closed).
#[cfg(test)]
#[test]
fn a_titles_popup_is_ready_before_it_is_opened() {
    let (_dir, mut window, hash) = popup_title("popup-ready");
    assert!(window.app.preview.popup.is_none(), "not opened yet");
    let started = std::time::Instant::now();
    loop {
        let ended = titles_ended();
        window.app.send_remote(crate::monitor::RemoteKey::Popup);
        assert!(window.app.preview.popup.is_some(), "the key opened it");
        let _ = window.pass(Vec::new());
        if window.app.preview.popup.is_some() {
            break;
        }
        assert!(
            titles_ended() > ended,
            "the pop-up closed, and its title did not end"
        );
        while !shows_title(&window) {
            assert!(
                started.elapsed() < disccraft_test_support::LONGEST_WAIT,
                "the title was not shown again"
            );
            let _ = window.pass(Vec::new());
            std::thread::sleep(std::time::Duration::from_millis(15));
        }
    }
    assert_eq!(
        window.app.menu_texture.as_ref().map(|cached| cached.hash),
        Some(!hash),
        "the pass that opened the pop-up drew it"
    );
}

/// M6.1621: what once closed the pop-up of [`a_titles_popup_is_ready_before_it_is_opened`] on a busy computer, in its own
/// time: Pop-up Menu pressed as the title reaches its end, before the pass that sees it there. The key opens it; the pass
/// after it tells the VM that the title has ended, and its end action plays it again from its start with its pop-up closed,
/// as the built disc does (a playlist begins with it closed: the engine's `a_pop_up_closes_where_a_play_of_its_title_ends`).
#[cfg(test)]
#[test]
fn a_pop_up_opened_as_its_title_ends_closes_as_it_plays_again() {
    #![allow(clippy::unwrap_used)]
    let (_dir, mut window, _) = popup_title("popup-at-the-end");
    // The title plays from a moment before its end.
    let length = f64::from(disccraft_test_support::made::BARS_FRAMES) * 1001.0 / 30_000.0;
    window.app.preview_resume = Some(length - 0.3);
    window.app.preview_playback = None;
    let started = std::time::Instant::now();
    while !shows_title(&window) {
        assert!(
            started.elapsed() < disccraft_test_support::LONGEST_WAIT,
            "the title was not shown"
        );
        let _ = window.pass(Vec::new());
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    window.app.send_remote(crate::monitor::RemoteKey::Popup);
    assert!(window.app.preview.popup.is_some(), "the key opened it");
    // Its player plays to the end, with no pass meanwhile.
    let ended = |window: &crate::ui_test::Window| {
        (window.app.preview_playback.as_ref())
            .and_then(|playback| playback.player.as_ref())
            .is_none_or(|player| player.status() == PlayerStatus::Ended)
    };
    while !ended(&window) {
        assert!(
            started.elapsed() < disccraft_test_support::LONGEST_WAIT,
            "the title did not end"
        );
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    let before = titles_ended();
    let _ = window.pass(Vec::new());
    assert_eq!(titles_ended(), before + 1, "the pass saw the title end");
    assert!(
        window.app.preview.popup.is_none(),
        "it plays again with its pop-up closed"
    );
    assert_eq!(window.app.preview.title, Some((1, 1)));
    let again = window
        .app
        .preview_playback
        .as_ref()
        .map(|playback| playback.at);
    assert_eq!(again, Some((1, 1)), "the title plays again");
}

/// M6.1621: a key of the remote pressed while the title is paused (Pop-up Menu, as its button in the window presses it) plays
/// the title on from where it was paused, as Play does. It stood still (its player let go by the pause), the bar showing it
/// playing: Pause could be pressed and Play not.
#[cfg(test)]
#[test]
fn a_key_pressed_while_the_title_is_paused_plays_it_on() {
    #![allow(clippy::unwrap_used)]
    let (_dir, mut window, _) = popup_title("popup-paused");
    let started = std::time::Instant::now();
    while !window
        .app
        .preview_position()
        .is_some_and(|at| (0.5..2.0).contains(&at))
    {
        assert!(
            started.elapsed() < disccraft_test_support::LONGEST_WAIT,
            "the title did not play"
        );
        let _ = window.pass(Vec::new());
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    window.app.preview_paused = true;
    let _ = window.pass(Vec::new());
    let paused = window.app.preview_position().unwrap();
    let let_go =
        (window.app.preview_playback.as_ref()).is_some_and(|playback| playback.player.is_none());
    assert!(let_go, "paused: its player let go, the picture kept");
    window.app.press_remote(crate::monitor::RemoteKey::Popup);
    assert!(window.app.preview.popup.is_some(), "the key opened it");
    assert!(!window.app.preview_paused, "the key plays the title on");
    let _ = window.pass(Vec::new());
    let plays =
        (window.app.preview_playback.as_ref()).is_none_or(|playback| playback.player.is_some());
    assert!(plays, "the title stood still at {paused} s");
    // From where it was paused (unless it played on to its end meanwhile, on a busy computer).
    let ended = titles_ended();
    let mut first = None;
    while titles_ended() == ended
        && !window
            .app
            .preview_position()
            .is_some_and(|at| at > paused + 0.1)
    {
        assert!(
            started.elapsed() < disccraft_test_support::LONGEST_WAIT,
            "the title did not play on from {paused} s"
        );
        let _ = window.pass(Vec::new());
        first = first.or_else(|| {
            (window.app.preview_playback.as_ref())
                .filter(|playback| playback.player.is_some())
                .and_then(|playback| playback.frame.as_ref())
                .map(|(_, at)| *at)
        });
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    if titles_ended() == ended
        && let Some(first) = first
    {
        assert!(
            first > paused - 0.05,
            "it played again from {first} s, paused at {paused} s"
        );
    }
}

/// M6.1363: a chapter whose end action plays it again plays again and again in the preview, as on the disc, until the remote
/// goes elsewhere; the picture had gone on into the next chapter.
#[cfg(test)]
#[test]
fn a_chapter_that_plays_itself_again_does_in_the_preview() {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use serde_json::json;
    for kind in ["dvd", "bluRay"] {
        let dir = disccraft_test_support::TempDir::new("preview-chapter-again").unwrap();
        let video = dir.join("film.m2v");
        crate::evening_tests::video(&video, 2);
        let mut window = crate::ui_test::Window::new();
        let _ = window.run("disc.setKind", json!({ "kind": kind }));
        let asset = window.run("asset.import", json!({ "path": video }))["asset"].clone();
        let film = window.run("timeline.create", json!({ "asset": asset }))["timeline"].clone();
        let _ = window.run(
            "nav.setFirstPlay",
            json!({ "target": { "timeline": film, "chapter": 0 } }),
        );
        let rate = window.app.session.project.settings.frame_rate();
        for frames in [12, 24] {
            let _ = window.run(
                "timeline.addChapter",
                json!({ "timeline": film, "time": rate.tick_of(frames).0 }),
            );
        }
        let _ = window.run(
            "timeline.setChapterEndAction",
            json!({ "timeline": film, "chapter": 1, "target": { "timeline": film, "chapter": 1 } }),
        );
        window.app.open_project_preview(json!({}));
        let started = std::time::Instant::now();
        let (mut last, mut again) = (0.0, 0);
        while again < 2 {
            assert!(
                started.elapsed() < disccraft_test_support::LONGEST_WAIT,
                "{kind}: {again} times"
            );
            std::thread::sleep(std::time::Duration::from_millis(5));
            let _ = window.pass(Vec::new());
            let Some(playback) = window.app.preview_playback.as_ref() else {
                continue;
            };
            assert!(playback.at.1 < 3, "{kind}: it went on after {again} times");
            if let Some((_, seconds)) = playback.frame.as_ref() {
                // (Chapter 2 starts at 0.4 seconds; a busy machine shows a later picture first.)
                if *seconds < last {
                    assert!(*seconds > 0.3, "{kind}: from {seconds}");
                    again += 1;
                }
                last = *seconds;
            }
        }
        window.app.preview_chapter(3);
        let _ = window.pass(Vec::new());
        let at = window
            .app
            .preview_playback
            .as_ref()
            .map(|playback| playback.at.1);
        assert_eq!(at, Some(3), "{kind}");
    }
}

/// M6.821: the preview shows a slide's subtitle (Create Subtitle) in the picture that the disc has.
#[cfg(test)]
#[test]
fn a_slides_subtitle_is_the_discs_picture() {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use serde_json::json;
    let dir = disccraft_test_support::TempDir::new("slide-subtitle").unwrap();
    let photo = dir.join("one.png");
    let file = std::fs::File::create(&photo).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), 2, 2);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[90; 12]).unwrap();
    writer.finish().unwrap();
    let mut window = crate::ui_test::Window::new();
    let show = window.run("slideshow.import", json!({ "paths": [photo] }))["slideshow"]
        .as_u64()
        .unwrap();
    let name =
        "A slide whose name is so long that the disc breaks it into two or three lines of text";
    let _ = window.run(
        "slideshow.setSlideText",
        json!({ "slideshow": show, "slide": 0, "name": name }),
    );
    let _ = window.run(
        "slideshow.setSlideSubtitle",
        json!({ "slideshow": show, "slide": 0, "on": true, "stroke": "thick", "align": 0, "group": 2 }),
    );
    let playback = window.app.start_preview_title((1, 1), None, None);
    assert!(playback.slides.is_some());
    window.app.preview_playback = Some(playback);
    assert!(window.app.slide_subtitle().is_none(), "subtitles are off");
    window.app.preview.subtitle = Some(1);
    let shown = window.app.slide_subtitle().unwrap();
    let colors = (&shown.colors, shown.group);
    let (picture, _) = disccraft_build::subtitle_picture(&shown.cues, shown.at, colors, (720, 480))
        .unwrap()
        .unwrap();
    let disc = disccraft_menu::subtitle::CueStyle {
        outline: disccraft_project::SlideStroke::parse("thick")
            .unwrap()
            .pixels(),
        vertical: 0,
        horizontal: disccraft_project::SubtitleJustify::Center,
        frame: None,
    };
    assert_eq!(
        picture,
        disccraft_menu::subtitle::render_cue_styled(name, 720, 480, disc).unwrap()
    );
    assert_eq!(shown.group, 1);
}

/// M6.1430: a slideshow whose sound is longer than its slides goes on in black, without the last slide's subtitle, to the end
/// of the sound, and only then does the preview go on to its end action.
#[cfg(test)]
#[test]
fn a_slideshow_goes_on_in_black_to_the_end_of_its_sound() {
    #![allow(clippy::unwrap_used, clippy::indexing_slicing)]
    use serde_json::json;
    let dir = disccraft_test_support::TempDir::new("preview-show-black").unwrap();
    let photo = dir.join("one.png");
    let file = std::fs::File::create(&photo).unwrap();
    let mut encoder = png::Encoder::new(std::io::BufWriter::new(file), 2, 2);
    encoder.set_color(png::ColorType::Rgb);
    let mut writer = encoder.write_header().unwrap();
    writer.write_image_data(&[90; 12]).unwrap();
    writer.finish().unwrap();
    let mut window = crate::ui_test::Window::new();
    window.keep_pictures();
    let show = window.run("slideshow.import", json!({ "paths": [photo] }))["slideshow"]
        .as_u64()
        .unwrap();
    let _ = window.run(
        "slideshow.setSlideSubtitle",
        json!({ "slideshow": show, "slide": 0, "on": true }),
    );
    let mut playback = window.app.start_preview_title((1, 1), None, None);
    let play = playback.slides.as_mut().unwrap();
    assert_eq!(play.black, 0.0);
    let end = play.slides[0].2;
    // (The sound's own length is worked out in `disccraft_dvd::show_black`.)
    play.black = 1000.0;
    let at = |play: &mut SlidePlay, seconds: f64| {
        play.offset = seconds;
        play.began = Some(Instant::now());
    };
    at(play, 0.0);
    window.app.preview_playback = Some(playback);
    window.app.preview.subtitle = Some(1);
    let ctx = window.ctx.clone();
    window.app.poll_preview_slides(&ctx);
    assert!(window.app.slide_subtitle().is_some());
    let play = window.app.preview_playback.as_mut().unwrap();
    at(play.slides.as_mut().unwrap(), end + 1.0);
    window.app.poll_preview_slides(&ctx);
    let shown = window.app.preview_picture().unwrap();
    assert!(shown.subtitle.is_none() && shown.blend.is_none());
    let play = window.app.preview_playback.as_mut().unwrap();
    at(play.slides.as_mut().unwrap(), end + 1001.0);
    window.app.poll_preview_slides(&ctx);
    assert!(window.app.preview_playback.is_none());
    let _ = window.pass(Vec::new());
    assert_eq!(window.middle_of(&shown.texture), [0, 0, 0]);
}

#[cfg(test)]
#[path = "title_conversion_tests.rs"]
mod title_conversion_tests;

#[cfg(test)]
#[path = "matroska_read_tests.rs"]
mod matroska_read_tests;
