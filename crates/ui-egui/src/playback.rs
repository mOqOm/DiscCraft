//! タイムラインの再生（タイムライン ▸ 再生、Space）。engine の [`Player`] が映像を実時間でデコードし、
//! 画面は描くたびにいちばん新しいフレームをモニターに映して再生ヘッドを進める。音（M6.175）はタイムラインの
//! 1 つ目のオーディオトラック（なければ映像のファイルの音）を、OS の既定の出力デバイスで鳴らす
//! （[`crate::audio_out`]）。速さ（M6.427）はモニターの速さのメニューと J / K / L で変え、2 倍までは音の高さを保って鳴らす。

use crate::monitor_show::OnMonitor;
use std::collections::BTreeMap;

use crate::DiscCraftApp;
use crate::i18n::{tl, tlf};

use disccraft_engine::{Player, PlayerAudio, PlayerFrame, PlayerStatus};
use disccraft_project::{AssetId, AudioTrack, TimelineId};

/// 再生ヘッドを利用者が動かしたとみなすずれ（秒）。M6.1437: これより動いていたら、Encore と同じくそこから再生を続ける。
/// M6.1740: the user's moves of the playhead (a clip moved, a click on the ruler, a step of a frame and so on) say so
/// themselves ([`DiscCraftApp::note_playhead_put`]), however near they put it.
const MOVED_BY_USER: f64 = 0.25;

/// M6.1677: how long (seconds) a playhead dragged with the button held stays put before a playback goes on from there, as
/// in Encore CS6 (docs/encore-behavior.md 9.155: it went on while the button was held still).
const HELD_STILL: f64 = 0.2;

/// The speeds the Monitor plays a timeline at (M6.427), slowest first: the speed menu, and the steps of J and L.
pub(crate) const PLAYBACK_SPEEDS: [f64; 6] = [0.5, 1.0, 1.5, 2.0, 4.0, 8.0];

/// `speed` as the menu shows it: `0.5×`, `2×`.
pub(crate) fn speed_label(speed: f64) -> String {
    format!("{speed}×")
}

/// The speed one step faster (`up`) or slower than `speed` in [`PLAYBACK_SPEEDS`], or `speed` at the end.
pub(crate) fn speed_step(speed: f64, up: bool) -> f64 {
    let next = if up {
        PLAYBACK_SPEEDS.iter().find(|step| **step > speed + 1e-9)
    } else {
        PLAYBACK_SPEEDS
            .iter()
            .rev()
            .find(|step| **step < speed - 1e-9)
    };
    next.copied().unwrap_or(speed)
}

/// 再生中のタイムライン。
pub(crate) struct Playback {
    /// 再生しているタイムライン（M6.1424: かスライドショー）。
    shown: OnMonitor,
    /// 映像のアセット（モニターのフレームのキャッシュのキー）。
    asset: u64,
    /// 鳴っている音（出力デバイスがないときは `None`）。落とすと止まる。M6.1515: 次のクリップに渡す。
    out: Option<crate::audio_out::AudioOut>,
    /// オーディオトラックの音か（映像のファイルの音なら、音がなくても知らせない）。
    track_audio: bool,
    /// 音を再生できないことをもう知らせたか。
    audio_error_shown: bool,
    /// 絵をデコードできず音だけ再生していることをもう知らせたか。
    no_picture_shown: bool,
    /// デコードしているスレッド。
    player: Player,
    /// Where it started (seconds).
    from: f64,
    /// 最後に再生ヘッドを置いた位置（秒）。
    last: f64,
    /// 再生しているクリップの、タイムライン上の位置からファイル上の位置を引いた値（秒）。フレームの時刻に
    /// 足すとタイムライン上の時刻になる。
    offset: f64,
    /// 再生しているクリップがタイムライン上で終わる位置（秒）。次のクリップがあれば、そこから続ける。
    clip_end: f64,
    /// M6.1585: the clip has no length of its own (its file's length was not known when it started): it ends where its file's
    /// playback does, once its file is open (infinite before that), and nothing is made ready to come after it.
    lengthless: bool,
    /// The project's revision when [`Self::played`] was last looked at.
    revision: u64,
    /// What is played, by which an edit that changes it is told (M6.1437).
    played: Played,
    /// M6.1495: whether a picture of it has shown.
    shown_one: bool,
    /// M6.1495: whether the clip after this one was looked at to be made ready, and it, when it was.
    next: Option<Option<ReadyClip>>,
    /// Whether it was made ready before it played.
    #[cfg(test)]
    was_ready: bool,
    /// The clip before it was left with its last pictures still to come.
    #[cfg(test)]
    pub(crate) was_left: bool,
}

/// How long before its end (seconds, as they pass) the clip after the one that plays is made ready (M6.1495): longer than a
/// file takes to open and to decode its first picture on a busy computer (up to 1.7 s where it was measured).
pub(crate) const READY_AHEAD: f64 = 4.0;

/// M6.1643: how many clips (and gaps) of the timeline the Monitor makes ready ahead of the one that plays, at most: the next, and
/// those after it that start within [`READY_AHEAD`] too ([`ReadyClip::then`]). M6.1654: those after the next only as the output
/// needs them ([`DiscCraftApp::make_next_ready`]).
pub(crate) const MOST_READY: usize = 4;

/// M6.1654: the least time the Monitor allows for a clip to be made ready after the next one (its file opened and its first
/// picture decoded), in seconds, before the output takes its sound: more where one made ready took longer
/// ([`DiscCraftApp::ready_takes`]). It also covers a window that comes to look a little late (a picture or two).
pub(crate) const PREPARE_LEAST: f64 = 0.25;

impl Playback {
    /// M6.1635: has its sound end `seconds` after its first picture, as time passes ([`crate::audio_out::AudioOut::ends`]).
    pub(crate) fn sound_ends(&self, seconds: f64) {
        if let Some(out) = &self.out {
            out.ends(seconds);
        }
    }
}

/// M6.1495: the clip after the one that plays, its file opened and its first picture and sound decoded ahead.
pub(crate) struct ReadyClip {
    pub(crate) stretch: Stretch,
    /// The rate its sound is decoded at.
    rate: Option<u32>,
    pub(crate) player: Player,
    /// M6.1643: its sound was given to follow on the output of the one before it ([`sound_follows`]).
    given: bool,
    /// M6.1643: on the Monitor, the clip (or the gap) after it, when that starts within [`READY_AHEAD`] too: made ready with its
    /// sound given to follow this one's (`None` before it was looked at; `Some(None)`: nothing is made ready after it). The one
    /// after a clip shorter than the output's buffer and the time the output takes to play it (twice 8,192 frames: 0.34 s) was
    /// made ready once that clip showed, which was after the output had played most of its sound: the next sound came late
    /// (with 8,192 frames, where it was measured: 2,577 frames after a gap of 10 pictures, and 13,235 frames of silence after a
    /// clip of 8; on a busy computer, also after longer ones). M6.1654: only once the output is to take the sound after this
    /// one before that could be made ready ([`DiscCraftApp::make_next_ready`]).
    then: Option<Option<Box<ReadyClip>>>,
    /// M6.1654: when it was made ready, until its first picture was seen to be there ([`DiscCraftApp::ready_takes`]).
    made: Option<std::time::Instant>,
}

/// M6.1515: what plays on over a join: the clip that ended.
pub(crate) struct Ended {
    /// (None after a playback that was broken off: M6.1528.)
    pub(crate) player: Option<Player>,
    /// The output of its sound, still open.
    pub(crate) out: Option<crate::audio_out::AudioOut>,
    /// How long it was on its clock, seconds.
    pub(crate) length: f64,
    /// The clip after it, when that was made ready.
    pub(crate) ready: Option<ReadyClip>,
    /// Its last pictures were still to come (M6.1521).
    pub(crate) left: bool,
}

impl Ended {
    /// Has `next`, whose sound's output is open now, play on from the end of this one: at once, when nothing came before it.
    pub(crate) fn go_on(before: Option<Self>, next: &Player) {
        let (length, left) = before
            .as_ref()
            .map_or((0.0, false), |before| (before.length, before.left));
        let Some(player) = before.and_then(|before| before.player) else {
            next.go();
            return;
        };
        next.go_on(&player, length);
        if left {
            player.leave();
        }
    }

    /// The output of its sound for the playback after it. M6.1521: unless `kept_on` (that is ready, or M6.1635: its sound is to
    /// follow what is left of this one's, [`crate::audio_out::AudioDevice::play_after`]), the sound of this one is not heard any
    /// more while that one is made.
    pub(crate) fn output(
        before: &mut Option<Self>,
        kept_on: bool,
    ) -> Option<crate::audio_out::AudioOut> {
        let out = before.as_mut()?.out.take()?;
        Some(if kept_on { out } else { out.kept() })
    }
}

/// M6.1635: the output of the Monitor's playback that ended at the end of its timeline or slideshow, kept for the end of its sound
/// to be heard, as the preview's is (M6.1628): it was let go of as the playback ended, and what the output had not taken and
/// played of the sound by then was not heard (its last buffer, or more on a busy computer).
pub(crate) struct HeardOut {
    ended: Ended,
    since: std::time::Instant,
    on: OnMonitor,
}

/// Has the sound of `next`, made ready, follow what `out` plays, which is `length` seconds long; `next` itself is `next_length`
/// long. Nothing without a length (a clip whose length is not known yet has none). M6.1643: whether it was given.
pub(crate) fn sound_follows(
    out: Option<&crate::audio_out::AudioOut>,
    length: f64,
    (next, next_length): (&Player, f64),
) -> bool {
    let Some((out, sound)) = out.filter(|_| length > 0.0).zip(next.audio()) else {
        return false;
    };
    out.then(sound, length);
    // (The window may come to it after its end.)
    out.ends(next_length);
    true
}

/// M6.1643: how the sound of a playback comes on the output of the one before it ([`DiscCraftApp::begin_playback`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum SoundOn {
    /// From now on ([`crate::audio_out::AudioDevice::play_on`]; on an output of its own when there is none).
    Now,
    /// M6.1635: once what is left of the sound before it is heard ([`crate::audio_out::AudioDevice::play_after`]).
    After,
    /// It was made ready, and given to follow on the output ([`sound_follows`]), and so may be those made ready after it: the
    /// output goes on as it is. (A play of it would let go of those after it; and the output may have played it already.)
    Given,
}

/// M6.1495: what is played of a timeline from a place on, up to the end of the clip (or of the gap) there: all that a
/// playback started there depends on.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Stretch {
    /// The clip's video asset.
    pub(crate) video: AssetId,
    /// Its file (none in a gap that a clip without a file ends, or none at all).
    pub(crate) path: Option<std::path::PathBuf>,
    /// Black: a gap, or sound without pictures.
    pub(crate) gap: bool,
    /// The number of a still clip.
    pub(crate) still: Option<usize>,
    /// Its last picture is held after its file's pictures (M6.1393).
    pub(crate) held: bool,
    /// Where it starts on the timeline, and in the file, seconds.
    pub(crate) from: f64,
    pub(crate) local: f64,
    /// What a time of the file is on the timeline, less that time.
    pub(crate) offset: f64,
    pub(crate) clip_end: f64,
    /// Whether the clip has a length of its own.
    pub(crate) ends: bool,
    /// The sound: a track's, or the file's own.
    pub(crate) sound: Option<PlayerAudio>,
    /// Whether the sound is a track's.
    pub(crate) track: bool,
    /// Whether the sound is DTS, which is not decoded.
    pub(crate) is_dts: bool,
    pub(crate) fps: f64,
    /// M6.1528: shown a field at a time (the Preview), the top one of a frame first or not.
    pub(crate) fields: Option<bool>,
    pub(crate) size: (u32, u32),
    pub(crate) speed: f64,
}

/// How long after a clip's end its last pictures are waited for, in seconds, when the next clip is ready (M6.1521).
pub(crate) const LEFT_BEHIND: f64 = 0.3;

impl Stretch {
    /// Whether the speed and the kind of its sound let it be heard.
    fn is_heard(&self) -> bool {
        self.speed <= disccraft_engine::MAX_HEARD_SPEED && !self.is_dts
    }

    /// How long it plays, as time passes (0 when that is not known).
    pub(crate) fn seconds(&self) -> f64 {
        let seconds = (self.clip_end - self.from) / self.speed;
        if seconds.is_finite() { seconds } else { 0.0 }
    }

    /// The player of it from now on, with its sound `audio`; `still`: the picture of a still clip (M6.1585: made on the
    /// player's thread).
    pub(crate) fn player(
        &self,
        still: Option<disccraft_engine::StillClip>,
        audio: Option<PlayerAudio>,
    ) -> Player {
        let (fps, speed, size) = (self.fps, self.speed, Some(self.size));
        let until = self.clip_end - self.offset;
        match (self.path.clone(), still) {
            (_, Some(still)) => Player::start_still_clip(
                (still, audio),
                (self.from, self.clip_end),
                fps,
                speed,
                false,
            ),
            // M6.1393: a movie whose last picture is held after its pictures plays on to its clip's end, as on the disc.
            (Some(path), None) if self.held => Player::start_held(
                (path, audio),
                (self.local, until),
                (fps, self.fields),
                (size, speed),
            ),
            (Some(path), None) if !self.gap => {
                // M6.1466: up to the clip's out point (its file played on to its end, the next clip that much late).
                let from = (self.local, self.ends.then_some(until));
                match self.fields {
                    Some(_) => Player::start_fields((path, audio), from, fps, size, self.fields),
                    None => Player::start_at_speed((path, audio), from, fps, size, speed),
                }
            }
            _ => Player::start_black(audio, (self.from, self.clip_end), fps, size, speed),
        }
    }

    /// Its sound for an output of `rate`.
    pub(crate) fn sound_at(&self, rate: Option<u32>) -> Option<PlayerAudio> {
        let sound = self.sound.clone().filter(|_| self.is_heard())?;
        Some(PlayerAudio {
            rate: rate?,
            ..sound
        })
    }
}

#[cfg(test)]
thread_local! {
    /// M6.1649: how many clips [`ready_clip`] made ready on this thread.
    pub(crate) static MADE_READY: std::cell::Cell<usize> = const { std::cell::Cell::new(0) };
}

/// `stretch` made ready (M6.1495) for an output of `rate` (`None`: not known, nothing sounds now). M6.1585: a still clip's
/// with `still`, which makes its picture, on its player's thread.
pub(crate) fn ready_clip(
    stretch: Stretch,
    rate: Option<u32>,
    still: Option<disccraft_engine::StillClip>,
) -> Option<ReadyClip> {
    #[cfg(test)]
    MADE_READY.with(|made| made.set(made.get() + 1));
    if stretch.still.is_some() && still.is_none() {
        return None;
    }
    // (M6.1515: a gap is ready at once, and its sound with it.)
    let path = stretch.path.clone().filter(|_| !stretch.gap);
    let rate = rate.or_else(|| {
        let device = (stretch.sound.is_some() && stretch.is_heard())
            .then(crate::audio_out::AudioDevice::open_default)?;
        Some(device.ok()?.rate())
    });
    let audio = stretch.sound_at(rate);
    let rate = audio.as_ref().map(|audio| audio.rate);
    let ends = stretch.held || stretch.ends || stretch.gap;
    let until = ends.then_some(stretch.clip_end - stretch.offset);
    let from = if stretch.gap {
        stretch.from
    } else {
        stretch.local
    };
    let player = match still {
        Some(still) => Player::start_still_clip(
            (still, audio),
            (stretch.from, stretch.clip_end),
            stretch.fps,
            stretch.speed,
            true,
        ),
        None => Player::start_ready(
            (path, audio),
            (from, until, stretch.held && !stretch.gap),
            (stretch.fps, stretch.fields),
            Some(stretch.size),
            stretch.speed,
        ),
    };
    Some(ReadyClip {
        stretch,
        rate,
        player,
        given: false,
        then: None,
        made: Some(std::time::Instant::now()),
    })
}

impl ReadyClip {
    /// Whether it is what plays now that `stretch` is wanted, with a sound of `rate`.
    pub(crate) fn is(&self, stretch: &Stretch, rate: Option<u32>) -> bool {
        self.stretch == *stretch && self.rate == rate
    }

    /// M6.1643: the last one made ready after it ([`Self::then`]; itself when there is none), and how many come after it up to
    /// that one.
    fn last_mut(&mut self) -> (&mut Self, usize) {
        match self.then {
            Some(Some(ref mut then)) => {
                let (last, after) = then.last_mut();
                (last, after + 1)
            }
            _ => (self, 0),
        }
    }

    /// M6.1649: gives its sound, and those of the ones made ready after it, to follow what `out` plays, which is `length` seconds
    /// long, one after the other ([`sound_follows`]), up to one that is not given (that has no sound).
    fn give_after(&mut self, out: Option<&crate::audio_out::AudioOut>, length: f64) {
        let seconds = self.stretch.seconds();
        self.given = sound_follows(out, length, (&self.player, seconds));
        if self.given
            && let Some(Some(then)) = &mut self.then
        {
            then.give_after(out, seconds);
        }
    }
}

/// M6.1437: what a playback plays of the project. An edit that takes a clip, a slide or a sound away or adds one (or the
/// undo of one) stops it, and any other goes on with what is there now, as Encore's Monitor does
/// (docs/encore-behavior.md 9.105). M6.1677: but a slideshow's sound: one added or taken away plays on with what is there
/// now, as in Encore (9.155; it stopped).
#[derive(Clone, PartialEq)]
pub(crate) struct Played {
    /// The clips', slides' and (of a timeline) sounds' assets, in the order of their numbers.
    pieces: Vec<AssetId>,
    /// The files they are played from.
    files: Vec<std::path::PathBuf>,
    /// How they are laid out.
    layout: PlayedLayout,
}

#[derive(Clone, PartialEq)]
enum PlayedLayout {
    /// A timeline's: only its video clips and audio tracks.
    Timeline(Option<Box<PlayedTimeline>>),
    /// A slideshow's: its drawing, its sounds in order, and whether they go round.
    Show(
        Option<std::sync::Arc<disccraft_engine::ViewedShow>>,
        Vec<AssetId>,
        bool,
    ),
}

#[derive(Clone, PartialEq)]
struct PlayedTimeline {
    clips: Vec<AssetId>,
    trims: Vec<disccraft_project::ClipTrim>,
    gaps: Vec<u32>,
    /// M6.1605: the black kept after the last clip.
    end_gap: u32,
    scales: Vec<disccraft_project::SlideScale>,
    audio: Vec<AudioTrack>,
}

/// M6.1437: a playback that goes on from the playhead once the mouse button is let go: the playhead was moved, or what it
/// plays was changed, and a drag does either many times over. M6.1677: or once the playhead has stayed put a moment with
/// the button held ([`HELD_STILL`]).
pub(crate) struct PlayOn {
    on: OnMonitor,
    played: Played,
    /// M6.1677: with the button held, where the playhead is and since when (egui's time) it has stayed there.
    held: Option<(f64, f64)>,
}

impl DiscCraftApp {
    /// 再生中か。
    pub(crate) fn is_playing(&self) -> bool {
        self.playback.is_some() || self.play_on.is_some()
    }

    /// M6.1677: whether timeline `id` plays on the Monitor (or is to play on once the button is let go).
    pub(crate) fn plays_timeline(&self, id: TimelineId) -> bool {
        let on = self
            .playback
            .as_ref()
            .map(|playback| playback.shown)
            .or_else(|| self.play_on.as_ref().map(|play_on| play_on.on));
        on == Some(OnMonitor::Timeline(id))
    }

    /// M6.1740: the user put the playhead of `on` somewhere while it plays (in the Timeline Viewer, on the Monitor, with
    /// the keys, a subtitle step, a chapter opened, a slide clicked or moved): the playback goes on from there at the next
    /// pass, however near that is to where it plays, as Encore CS6's goes on (docs/encore-behavior.md 9.105 and 9.155).
    /// (It went on from where it played when the playhead was put within [`MOVED_BY_USER`] of it: a subtitle clip moved
    /// to start 0.2 s before the playhead did not take the playback along, nor a frame stepped.)
    pub(crate) fn note_playhead_put(&mut self, on: OnMonitor) {
        if self.is_playing() {
            self.playhead_put = Some(on);
        }
    }

    /// M6.1740: where the Monitor's playback began (seconds), for the tests: from where it plays on.
    #[cfg(test)]
    pub(crate) fn playback_from(&self) -> Option<f64> {
        self.playback.as_ref().map(|playback| playback.from)
    }

    /// What `on` plays now.
    fn played(&mut self, on: OnMonitor) -> Played {
        let (mut pieces, heard, layout) = match on {
            OnMonitor::Timeline(id) => {
                let found = self.session.project.timeline(id).map(|timeline| {
                    let clips: Vec<AssetId> = std::iter::once(timeline.video)
                        .chain(timeline.more_video.iter().copied())
                        .filter(|asset| *asset != disccraft_project::NO_VIDEO)
                        .collect();
                    // (Not the language, which nobody hears.)
                    let audio: Vec<AudioTrack> = timeline
                        .audio
                        .iter()
                        .map(|track| AudioTrack {
                            language: String::new(),
                            ..track.clone()
                        })
                        .collect();
                    PlayedTimeline {
                        clips,
                        trims: timeline.video_trims.clone(),
                        gaps: timeline.video_gaps.clone(),
                        end_gap: timeline.end_gap,
                        scales: timeline.still_scales.clone(),
                        audio,
                    }
                });
                let pieces = found.as_ref().map_or_else(Vec::new, |found| {
                    let sounds = found.audio.iter().flat_map(|track| {
                        std::iter::once(track.asset)
                            .filter(|_| !track.is_empty())
                            .chain(track.more.iter().map(|clip| clip.asset))
                    });
                    found.clips.iter().copied().chain(sounds).collect()
                });
                (
                    pieces,
                    Vec::new(),
                    PlayedLayout::Timeline(found.map(Box::new)),
                )
            }
            OnMonitor::Show(id) => {
                let drawn = self.viewed_show(id).map(|(show, _)| show);
                let show = self.session.project.slideshow(id);
                let sounds = show.map_or_else(Vec::new, disccraft_project::Slideshow::audio_list);
                let slides = show.map_or(&[][..], |show| &show.slides[..]);
                let pieces = slides.iter().map(|slide| slide.asset).collect::<Vec<_>>();
                let looped = show.is_some_and(|show| show.loop_audio);
                (
                    pieces,
                    sounds.clone(),
                    PlayedLayout::Show(drawn, sounds, looped),
                )
            }
        };
        pieces.sort_unstable();
        let files = pieces
            .iter()
            .chain(&heard)
            .filter_map(|asset| self.session.project.assets.get(asset))
            .map(|asset| asset.media_file().into_owned())
            .collect();
        Played {
            pieces,
            files,
            layout,
        }
    }

    /// M6.1437: plays on from the playhead of `on`: where it was moved to, or with what an edit has made. At its end there
    /// is nothing more to play.
    fn play_from_here(&mut self, ctx: &egui::Context, on: OnMonitor) {
        self.stop_playback();
        let here = self.monitor_playhead(ctx, on);
        let half = 0.5 / self.shown_fps(on);
        if here + half < self.monitor_seconds(on) {
            self.start_on_monitor(ctx, on, here);
        }
    }

    /// The frames a second of what the Monitor shows (at least one).
    fn shown_fps(&self, on: OnMonitor) -> f64 {
        match on {
            OnMonitor::Timeline(_) => self.playback_fps(),
            OnMonitor::Show(_) => {
                let (num, den) = self.monitor_rate(on);
                f64::from(num) / f64::from(den.max(1))
            }
        }
        .max(1.0)
    }

    /// Whether `on` has nothing to play: no clips, slides or sounds.
    fn nothing_to_play(&self, on: OnMonitor) -> bool {
        let project = &self.session.project;
        match on {
            OnMonitor::Timeline(id) => project
                .timeline(id)
                .is_some_and(disccraft_project::Timeline::plays_nothing),
            OnMonitor::Show(id) => project
                .slideshow(id)
                .is_some_and(|show| show.slides.is_empty() && show.audio_list().is_empty()),
        }
    }

    /// 再生 / 停止を切り替える。タイムラインビューアのタイムラインを、再生ヘッドの位置から（終わりにいれば
    /// 頭から）再生する。
    pub(crate) fn toggle_playback(&mut self, ctx: &egui::Context) {
        if self.is_playing() {
            self.stop_playback();
            return;
        }
        let Some(on) = self.on_monitor() else {
            self.status = tl!("Select a timeline first").to_string();
            return;
        };
        let duration = self.monitor_seconds(on);
        let fps = self.shown_fps(on);
        // M6.1437: an empty timeline or slideshow plays one frame of black and stops on it, as in Encore.
        if self.nothing_to_play(on) {
            self.show_monitor();
            self.set_monitor_playhead(ctx, on, 1.0 / fps);
            return;
        }
        let mut from = self.monitor_playhead(ctx, on);
        // At its last frame (or past it): from the start. M6.1427: half a frame early counts too. A playback ends on its
        // last frame's time, one frame before the end, and for many lengths that came out a little under the subtraction
        // (12 seconds of NTSC, 15 frames), so Play played the last frame again and stopped.
        if duration > 0.0 && from >= duration - 1.5 / fps {
            from = 0.0;
        }
        self.start_on_monitor(ctx, on, from);
    }

    /// Plays what the Monitor shows from `from` seconds.
    fn start_on_monitor(&mut self, ctx: &egui::Context, on: OnMonitor, from: f64) {
        match on {
            OnMonitor::Timeline(id) => self.start_playback_at(ctx, id, from),
            OnMonitor::Show(id) => self.start_show_at(ctx, id, from),
        }
    }

    /// Plays the timeline in the viewer at `speed` (M6.427): when it plays, again from where it is at the new
    /// speed; otherwise the speed is kept for the next playback.
    pub(crate) fn set_playback_speed(&mut self, ctx: &egui::Context, speed: f64) {
        if (speed - self.playback_speed).abs() < 1e-9 {
            return;
        }
        self.playback_speed = speed;
        if let Some(playing) = self.playback.take() {
            let on = playing.shown;
            // The old player stops before the new one starts (one sound at a time).
            drop(playing);
            let here = self.monitor_playhead(ctx, on);
            self.start_on_monitor(ctx, on, here);
        }
    }

    /// L (M6.427): stopped, plays at real time; playing, one step faster.
    pub(crate) fn play_faster(&mut self, ctx: &egui::Context) {
        if self.is_playing() {
            self.set_playback_speed(ctx, speed_step(self.playback_speed, true));
        } else {
            self.playback_speed = 1.0;
            self.toggle_playback(ctx);
        }
    }

    /// J (M6.427): one step slower; stopped, plays a step slower than real time.
    pub(crate) fn play_slower(&mut self, ctx: &egui::Context) {
        if self.is_playing() {
            self.set_playback_speed(ctx, speed_step(self.playback_speed, false));
        } else {
            self.playback_speed = speed_step(1.0, false);
            self.toggle_playback(ctx);
        }
    }

    /// K (M6.427): stops the playback.
    pub(crate) fn stop_playback(&mut self) {
        self.playback = None;
        self.play_on = None;
        // (M6.1635: what is left of the sound of one that ended is not heard any more either.)
        self.monitor_heard = None;
    }

    /// Edit ▸ Ripple Delete: the video clip chosen in the timeline in the viewer goes, and the clips after it move up
    /// (Encore: Ripple Delete on the selected clip). M6.1357: a timeline's only clip goes too and leaves the video track
    /// empty, as in Encore. M6.1230: a chosen subtitle clip goes, and the clips after it on its track move up. M6.1516:
    /// a sound clip chosen alone goes as several do (its track closes up); with nothing chosen, nothing, as Encore CS6
    /// greys the row out (docs/encore-behavior.md 9.130). Before, the video clip under the playhead went then, and a
    /// sound clip chosen alone left it and took that video clip.
    pub(crate) fn ripple_delete_chosen(&mut self) {
        // M6.1352: several clips chosen together: each track closes up on its own (Encore).
        if let Some((id, picks)) = self.several_chosen() {
            self.ripple_delete_clips(id, &picks);
            return;
        }
        if let Some(chosen) = self.chosen_subtitle_clip() {
            self.ripple_delete_subtitle_clip(chosen);
            return;
        }
        match self.clip_chosen_alone() {
            Some((id, crate::timeline_view::ClipPick::Video(clip))) => {
                self.clip_selection = None;
                let _ = self.run_command(
                    "timeline.removeVideo",
                    serde_json::json!({"timeline": id.0, "clip": clip, "ripple": true}),
                );
            }
            Some((id, pick)) => self.ripple_delete_clips(id, &[pick]),
            None => {}
        }
    }

    /// Timeline ▸ Set Poster Frame: the poster frame of the chapter the playhead is in, at the playhead.
    pub(crate) fn set_poster_frame_at_playhead(&mut self, ctx: &egui::Context) {
        let Some(id) = self.viewer_timeline() else {
            return;
        };
        // M6.1323: a gap has no frame (Encore greys the item there).
        if self.playhead_in_gap == Some(id) {
            return;
        }
        let here = crate::timeline_view::playhead_seconds(ctx, id);
        let Some(timeline) = self.session.project.timeline(id) else {
            return;
        };
        let ticks = crate::timeline_view::seconds_to_ticks(here);
        let chapter = timeline
            .chapters
            .iter()
            .rposition(|chapter| chapter.time.0 <= ticks)
            .unwrap_or(0);
        let _ = self.run_command(
            "timeline.setPosterFrame",
            serde_json::json!({"timeline": id.0, "chapter": chapter, "time": ticks}),
        );
    }

    /// Timeline ▸ Save Frame as File…: the frame at the playhead of the timeline in the viewer as a PNG file,
    /// at the picture's own size in square pixels.
    pub(crate) fn save_frame_as_file(&mut self, ctx: &egui::Context) {
        let Some(id) = self.viewer_timeline() else {
            return;
        };
        if self.playhead_in_gap == Some(id) {
            return;
        }
        let here = crate::timeline_view::playhead_seconds(ctx, id);
        let clips = self.timeline_clips(id);
        let Some((clip, local)) = clip_at(&clips, here) else {
            return;
        };
        let name = self
            .session
            .project
            .timeline(id)
            .map_or_else(|| "frame".to_owned(), |timeline| timeline.name.clone());
        crate::file_dialogs::ask(
            craft_dialogs::FileDialog::save()
                .filter("PNG", &["png"])
                // M6.1510: a name a file can have (a timeline named `a/b`, `CON`).
                .file_name(format!(
                    "{}.png",
                    disccraft_project::file_stem_for(&name, "frame")
                )),
            crate::file_dialogs::Then::SaveFrame {
                asset: clip.asset,
                seconds: local,
            },
        );
    }

    /// Writes `asset`'s frame at `seconds` to the PNG file chosen for Save Frame as File….
    pub(crate) fn save_frame_to(&mut self, asset: AssetId, seconds: f64, path: &std::path::Path) {
        let saved = self.run_query(
            "asset.saveFrame",
            serde_json::json!({
                "asset": asset.0,
                "seconds": seconds,
                "path": path.to_string_lossy(),
            }),
        );
        if saved.is_some() {
            self.status = tlf!("Saved the frame: {path}", path = path.display());
        }
    }

    /// What is played of timeline `id` from `from` (seconds) on: `from` にあるビデオクリップの、その終わりまで。M6.1323: クリップの間の空きは、Encore のモニターと
    /// 同じく（ディスクと同じく）黒で、その長さだけ再生する（オーディオトラックの音は続く）。それまでは空きを
    /// 飛ばして次のクリップへ進み、トラックの音が空きの分だけ遅れた。
    fn stretch_at(&mut self, id: TimelineId, from: f64) -> Option<Stretch> {
        let fps = self.playback_fps();
        let clips = self.timeline_clips(id);
        // M6.1335: a sound-only timeline plays black, with its sound, to its end (as a gap before a clip there); M6.1344: so
        // does the black after the video, when the sound goes on past it.
        let sound_only = self.black_until(id, &clips, from).map(|end| ClipSpan {
            asset: disccraft_project::NO_VIDEO,
            start: end,
            duration: 0.0,
            source: 0.0,
        });
        let found = match sound_only {
            Some(end) => Some((end, 0.0)),
            None => clip_at(&clips, from),
        };
        let (clip, local) = found?;
        // In a gap: black up to the clip after it.
        let gap = sound_only.is_some() || in_gap(&clips, from);
        let video = clip.asset;
        // M6.1336: a still clip shows its picture up to its end, and has no sound of its own.
        let still = if gap {
            None
        } else {
            self.still_clip_at(id, &clips, &clip)
                .map(|(index, _)| index)
        };
        // M6.1585: a clip without a length of its own (its file's length not known yet) plays its file to its end, which is
        // known once that is open ([`Playback::lengthless`]). (Its end was its start: its playhead stayed there, the clip was
        // made ready to come after itself, and it played again from its start for as long as its length was not known.)
        let (offset, clip_end) = if gap {
            (0.0, clip.start)
        } else if clip.duration > 0.0 {
            (clip.start - clip.source, clip.start + clip.duration)
        } else {
            (clip.start - clip.source, f64::INFINITY)
        };
        // 聞くのは、見出しのスピーカーで選んだオーディオトラック（Encore と同じく、初めは最後に足したトラック）。
        let heard = self.heard_audio(id).unwrap_or(0);
        let heard_track = self
            .session
            .project
            .timeline(id)
            .and_then(|timeline| timeline.audio.get(heard).cloned());
        // Where the track's sound starts on the timeline (an audio clip moved along its track), seconds.
        let track_start = heard_track
            .as_ref()
            .map_or(0.0, |track| f64::from(track.start) / fps);
        // The part of its file the clip plays (its in and out points trimmed), seconds.
        // (M6.1380: up to the end of a video's sound that goes on after its pictures.)
        let (trim_start, trim_end) = heard_track.as_ref().map_or((0.0, None), |track| {
            (
                f64::from(track.trim_start) / fps,
                disccraft_engine::audio_track_until(&self.session.project, track, 1.0 / fps),
            )
        });
        // A track of several clips plays as parts, from where the playback starts.
        let parts = heard_track
            .as_ref()
            .map(|track| {
                disccraft_engine::audio_track_parts(
                    &self.session.project,
                    track,
                    1.0 / fps.max(1.0),
                    from,
                )
            })
            .unwrap_or_default();
        // The track's sound stream of its file (M6.418).
        let stream = heard_track
            .as_ref()
            .map_or(0, |track| track.stream as usize);
        let is_dts = heard_track
            .as_ref()
            .is_some_and(|track| self.is_dts_track(track));
        let track = heard_track.map(|track| track.asset);
        let path = self
            .session
            .project
            .assets
            .get(&video)
            .map(|asset| asset.media_file().into_owned());
        if path.is_none() && !gap {
            return None;
        }
        // 音: 1 つ目のオーディオトラック、なければ映像のファイルの音（空きは無音）。
        let audio_path = match track {
            Some(asset) => self
                .session
                .project
                .assets
                .get(&asset)
                .map(|asset| asset.media_file().into_owned()),
            None if gap => None,
            None => path.clone(),
        };
        let sound = audio_path.map(|audio| PlayerAudio {
            stream,
            parts,
            path: audio,
            // (The output's: `Stretch::sound_at`.)
            rate: 0,
            // オーディオトラックはタイムライン全体に沿って流れる。映像のファイルの音はクリップと同じ位置。
            from: track.is_some().then_some(from - track_start + trim_start),
            until: trim_end,
        });
        Some(Stretch {
            video,
            path,
            gap,
            still,
            held: !gap && disccraft_engine::held_seconds(&self.session.project, video).is_some(),
            from,
            local,
            offset,
            clip_end,
            ends: clip.duration > 0.0,
            sound,
            track: track.is_some(),
            is_dts,
            fps,
            fields: None,
            // The frames at the disc's frame size, as its still frames, or smaller (Preferences ▸ General ▸ Playback
            // quality, M6.341).
            size: self.playback_quality.size(self.monitor_frame_size(id)),
            // Faster than the sound is played (M6.427): silent.
            speed: self.playback_speed,
        })
    }

    /// タイムライン `id` を `from`（秒）から再生する。再生するのは `from` にあるビデオクリップで、終わりに来て
    /// 次のクリップがあれば `poll_playback` がそこから続ける。
    fn start_playback_at(&mut self, ctx: &egui::Context, id: TimelineId, from: f64) {
        // (M6.1654: how long a clip takes to be made ready is measured again; M6.1674: and how long the window goes without
        // looking.)
        self.monitor_ready_took = 0.0;
        (self.monitor_looked, self.monitor_look_gap) = (None, 0.0);
        self.start_after(ctx, id, from, None);
    }

    /// [`Self::start_playback_at`] at the end of the clip `before`: with what was made ready (M6.1495) when that is what plays
    /// there now, and its sound on the same output (M6.1515).
    fn start_after(
        &mut self,
        ctx: &egui::Context,
        id: TimelineId,
        from: f64,
        mut before: Option<Ended>,
    ) {
        let Some(mut stretch) = self.stretch_at(id, from) else {
            return;
        };
        let still = self.still_of(id, &mut stretch);

        // Encore と同じくモニターで見せる（ビルド結果のプレビュー中なら閉じる）。
        self.show_monitor();
        crate::timeline_view::set_playhead_seconds(ctx, id, from);

        // 音は出力デバイスの周波数で。
        // M6.1040: DTS is not decoded.
        if stretch.is_dts && stretch.speed <= disccraft_engine::MAX_HEARD_SPEED {
            self.status = crate::undecoded::not_heard_words();
        }
        let device = if stretch.is_heard() {
            self.sound_device()
        } else {
            None
        };
        let rate = device.as_ref().map(crate::audio_out::AudioDevice::rate);
        let player_audio = stretch.sound_at(rate);
        let rate = player_audio.as_ref().map(|audio| audio.rate);
        let ready = before.as_mut().and_then(|before| before.ready.take());
        let ready = ready.filter(|ready| ready.is(&stretch, rate));
        // M6.1635: after a clip that ended, what is left of its sound is heard before that of this one, which was not made ready
        // (as in the preview, M6.1632). It was cut off where the output was.
        let after = ready.is_none()
            && before
                .as_ref()
                .is_some_and(|before| before.player.is_some());
        let out = Ended::output(&mut before, ready.is_some() || after);
        // M6.1643: the sound of one made ready was given to follow on that output, and so were those of the ones made ready
        // after it: it goes on as it is. On another one (the device was lost, or another chosen), those are made ready again.
        let on = out
            .as_ref()
            .zip(device.as_ref())
            .is_some_and(|(out, device)| out.is_on(device));
        let given = on && ready.as_ref().is_some_and(|ready| ready.given);
        let sound = match (given, after) {
            (true, _) => SoundOn::Given,
            (false, true) => SoundOn::After,
            (false, false) => SoundOn::Now,
        };
        #[cfg(test)]
        let was = (
            ready.is_some(),
            before.as_ref().is_some_and(|before| before.left),
        );
        // M6.1649: and those, when none of their sounds was given (this one's was not: there was no output, or no sound to
        // follow), which are given to follow this one's now. They were let go of and made ready again at every such join: on a
        // computer without a sound output, 110 clips were made ready for a timeline of 30 short ones (29 before M6.1643), and
        // 70 for 20 of 4K (19), whose 8 seconds then took 29 to 33 to play (measured with a test program of a debug build).
        let (player, then) = match ready {
            Some(ready) => {
                let kept = given || !ready.given;
                (ready.player, ready.then.flatten().filter(|_| kept))
            }
            None => (stretch.player(still, player_audio), None),
        };
        self.begin_playback(OnMonitor::Timeline(id), (player, device, out, sound), from);
        if let Some(playback) = self.playback.as_mut() {
            playback.asset = stretch.video.0;
            playback.track_audio = stretch.track;
            playback.offset = stretch.offset;
            playback.clip_end = stretch.clip_end;
            playback.lengthless = stretch.clip_end.is_infinite();
            #[cfg(test)]
            {
                (playback.was_ready, playback.was_left) = was;
            }
            match then {
                // M6.1643: what was made ready after it comes after it; its sound was given to follow this one's, and with it
                // this one's length (the sound given last is that one's now).
                Some(then) if given => playback.next = Some(Some(*then)),
                // M6.1649: none of it was given: it is now, as `make_next_ready` gives it.
                Some(mut then) => {
                    playback.sound_ends(stretch.seconds());
                    then.give_after(playback.out.as_ref(), stretch.seconds());
                    playback.next = Some(Some(*then));
                }
                None => playback.sound_ends(stretch.seconds()),
            }
            // (One made ready waits for this; its sound's output is open now, as of any other by its first picture.)
            Ended::go_on(before, &playback.player);
        }
        ctx.request_repaint();
    }

    /// M6.1336: what makes the picture of the still clip of timeline `id` that `stretch` plays, if it is one (M6.1585: on the
    /// player's thread); it has no sound of its own then.
    fn still_of(
        &self,
        id: TimelineId,
        stretch: &mut Stretch,
    ) -> Option<disccraft_engine::StillClip> {
        let still = stretch
            .still
            .and_then(|index| disccraft_engine::still_clip(&self.session.project, id, index));
        if still.is_some() && !stretch.track {
            stretch.sound = None;
        }
        still
    }

    /// M6.1495: makes the clip after the one that plays ready, once that one shows and comes within [`READY_AHEAD`] of its
    /// end: its file is opened and its first picture decoded on the player's own thread. Without it the Monitor stood on a
    /// clip's last picture while the next file was opened: 0.1 to 0.2 seconds on a busy computer, up to 1.7.
    ///
    /// M6.1585: also a still clip, whose picture is made on its player's thread (the window's made it at the join, and the sound
    /// waited for it: 0.01 to 0.03 seconds for a photo of 2 to 24 megapixels). M6.1501: also from another place of the file that
    /// plays now (a recording with
    /// its commercials cut out), with a decoder of its own; M6.1515: and where that goes on, or leaves a picture or two out.
    /// Reading on there is as fast, but the next clip then starts when its first picture is there, and one that is ready starts
    /// where this one ends.
    ///
    /// M6.1643: and the clips after it that start within [`READY_AHEAD`] too, [`MOST_READY`] at most ([`ReadyClip::then`]): what
    /// came after a short clip or gap was made ready only once that showed.
    ///
    /// M6.1654: the ones after the next only as the output needs them: one after the last made ready, whose sound was given to
    /// follow, once the output is to take the sound after that one ([`crate::audio_out::AudioOut::takes_ahead`] before its
    /// picture) in less time than making a clip ready takes ([`Self::ready_takes`]). With the device's own buffer, a small one
    /// (480 frames), or no output, the output takes the sound no more than a callback ahead, and only the next one is made
    /// ready, as before M6.1643; with a big one, no more than are needed. Up to four were made ready on any computer, within
    /// READY_AHEAD: on a timeline of short clips, with the device's own buffer too, the Monitor took more memory, threads and
    /// time than before (on a debug build, 1080p clips of 0.4 seconds: +1,325 to 1,434 MB, from +1,012 to 1,096; 2160p ones:
    /// +3,316 to 5,167 MB, from +1,552 to 1,906, and fewer pictures came up).
    fn make_next_ready(&mut self) {
        let fps = self.playback_fps();
        self.looks_now();
        let prepare = self.ready_takes();
        let Some(playback) = self.playback.as_ref() else {
            return;
        };
        let OnMonitor::Timeline(id) = playback.shown else {
            return;
        };
        // (M6.1585: not after a clip without a length of its own, which may play on from its start then.)
        if playback.lengthless {
            return;
        }
        let ahead = READY_AHEAD * self.playback_speed.max(1.0);
        // (M6.1521: also one whose sound goes on without its first picture.)
        let runs = playback.shown_one || playback.player.over_for(0.0) > LEFT_BEHIND;
        if !runs {
            return;
        }
        let rate = playback.player.audio().map(|feed| feed.rate());
        let speed = self.playback_speed;
        // M6.1643: and what comes after one made ready that ends within READY_AHEAD too, up to MOST_READY of them.
        for _ in 0..MOST_READY {
            let length = self.clock_seconds();
            let Some(playback) = self.playback.as_mut() else {
                return;
            };
            // Where the last one made ready ends (or the one that plays, when none is), how long it is, and whether its sound is
            // on the output (what follows it is given there then).
            let (next, length, heard) = match &mut playback.next {
                None => (playback.clip_end, length, true),
                Some(None) => return,
                Some(Some(ready)) => {
                    let (last, after) = ready.last_mut();
                    if last.then.is_some() || after + 1 >= MOST_READY {
                        return;
                    }
                    // M6.1654: once the output is to take the sound after it (as time passes) in less time than making one
                    // ready takes; looked at again with the next picture.
                    if !last.given {
                        return;
                    }
                    let lead = playback
                        .out
                        .as_ref()
                        .map_or(0.0, crate::audio_out::AudioOut::takes_ahead);
                    let left = (last.stretch.clip_end - playback.last) / speed;
                    if lead <= 0.0 || left - lead > prepare {
                        return;
                    }
                    (last.stretch.clip_end, last.stretch.seconds(), last.given)
                }
            };
            if playback.last < next - ahead {
                return;
            }
            let stretch = (next < self.timeline_seconds(id) - 0.5 / fps)
                .then(|| self.stretch_at(id, next))
                .flatten();
            let mut ready = stretch.and_then(|mut stretch| {
                let still = self.still_of(id, &mut stretch);
                ready_clip(stretch, rate, still)
            });
            let Some(playback) = self.playback.as_mut() else {
                return;
            };
            if let Some(ready) = ready.as_mut().filter(|_| heard) {
                let next = (&ready.player, ready.stretch.seconds());
                ready.given = sound_follows(playback.out.as_ref(), length, next);
            }
            match &mut playback.next {
                Some(Some(first)) => first.last_mut().0.then = Some(ready.map(Box::new)),
                _ => playback.next = Some(ready),
            }
        }
    }

    /// M6.1674: the Monitor looks at what to make ready next now ([`Self::make_next_ready`]): how long it went without looking.
    /// M6.1682: the longest gap is kept for [`READY_AHEAD`] seconds after it (unless a longer one comes), then the one of the
    /// look after that. It was kept for as long as the Monitor played: a window held up once (seconds, on a busy computer) had
    /// as many clips made ready ahead as M6.1643, up to [`MOST_READY`], for the rest of the playback.
    fn looks_now(&mut self) {
        let now = std::time::Instant::now();
        if let Some(before) = self.monitor_looked.replace(now) {
            let gap = now.saturating_duration_since(before).as_secs_f64();
            let since = |at: std::time::Instant| now.saturating_duration_since(at).as_secs_f64();
            let kept = self
                .monitor_look_gap_at
                .is_some_and(|at| since(at) < READY_AHEAD);
            if gap >= self.monitor_look_gap || !kept {
                (self.monitor_look_gap, self.monitor_look_gap_at) = (gap, Some(now));
            }
        }
    }

    /// M6.1654: how long making a clip ready takes now, in seconds: the longest that one made ready since the Monitor was started
    /// took to have its first picture ([`Player::is_ready`]), and that one still to come has taken so far; [`PREPARE_LEAST`] at
    /// least. M6.1674: and the longest the window went without looking at it since the Monitor was started (M6.1682: lately,
    /// [`Self::looks_now`]): the window makes one ready only when it looks, and one it looks at that long after it was due is
    /// made ready that much later.
    fn ready_takes(&mut self) -> f64 {
        let mut took = self.monitor_ready_took;
        let mut waits = 0.0_f64;
        let mut ready = self
            .playback
            .as_mut()
            .and_then(|playback| playback.next.as_mut())
            .and_then(Option::as_mut);
        while let Some(clip) = ready {
            if let Some(made) = clip.made {
                let since = made.elapsed().as_secs_f64();
                if clip.player.is_ready() {
                    clip.made = None;
                    took = took.max(since);
                } else {
                    waits = waits.max(since);
                }
            }
            ready = clip
                .then
                .as_mut()
                .and_then(Option::as_mut)
                .map(|then| &mut **then);
        }
        self.monitor_ready_took = took;
        PREPARE_LEAST.max(took.max(waits) + self.monitor_look_gap)
    }

    /// Whether the clip that plays was over [`LEFT_BEHIND`] ago while its pictures are still to come, and another follows that is
    /// ready (M6.1521). Also one that has not shown any yet: waited for, the timeline took half as long again on a computer kept
    /// busy (measured).
    fn is_left_behind(&self) -> bool {
        let length = self.clock_seconds();
        self.playback.as_ref().is_some_and(|playback| {
            let next = playback.next.as_ref().is_some_and(Option::is_some);
            next && length > 0.0 && playback.player.over_for(length) > LEFT_BEHIND
        })
    }

    /// How long what plays is from its first picture to its end, as time passes (M6.1515; M6.1585: 0 while that is not known).
    fn clock_seconds(&self) -> f64 {
        self.playback.as_ref().map_or(0.0, |playback| {
            let seconds = (playback.clip_end - playback.from) / self.playback_speed;
            if seconds.is_finite() { seconds } else { 0.0 }
        })
    }

    /// Brings the Monitor forward to play there, and ends the preview of a built disc.
    pub(crate) fn show_monitor(&mut self) {
        if self.preview.open {
            self.close_preview();
        }
        self.show_panel(crate::workspace::Panel::Monitor);
    }

    /// `player` plays `shown` from `from` seconds, its sound (when it has some) on `device`.
    pub(crate) fn begin_playback(
        &mut self,
        shown: OnMonitor,
        (player, device, out, sound): (
            Player,
            Option<crate::audio_out::AudioDevice>,
            Option<crate::audio_out::AudioOut>,
            SoundOn,
        ),
        from: f64,
    ) {
        // (M6.1635: one sound at a time.)
        self.monitor_heard = None;
        let out = match (device, player.audio()) {
            (Some(_), Some(_)) if sound == SoundOn::Given => out,
            (Some(device), Some(feed)) => {
                match device.play_on_as(feed, out, sound == SoundOn::After) {
                    Ok(out) => Some(out),
                    Err(message) => {
                        self.status = tlf!("Playing without sound: {message}", message = message);
                        None
                    }
                }
            }
            _ => None,
        };
        // (A slideshow's own: its times are the show's.)
        let asset = match shown {
            OnMonitor::Show(id) => id,
            OnMonitor::Timeline(_) => 0,
        };
        self.play_on = None;
        let played = self.played(shown);
        self.playback = Some(Playback {
            revision: self.session.revision,
            played,
            shown,
            asset,
            out,
            track_audio: true,
            audio_error_shown: false,
            no_picture_shown: false,
            player,
            from,
            last: from,
            offset: 0.0,
            clip_end: f64::INFINITY,
            lengthless: false,
            shown_one: false,
            #[cfg(test)]
            was_ready: false,
            #[cfg(test)]
            was_left: false,
            next: None,
        });
    }

    /// M6.1635: lets go of the output kept for the end of the sound of a playback that ended at the end of its timeline or
    /// slideshow ([`HeardOut`]) once that is heard, [`crate::preview_playback::HEARD_OUT_WAIT`] at most, and at once when another
    /// one is in the Monitor, or plays, or the preview plays.
    fn let_heard_out_go(&mut self, ctx: &egui::Context) {
        let Some(heard) = &self.monitor_heard else {
            return;
        };
        let left = heard
            .ended
            .out
            .as_ref()
            .is_some_and(crate::audio_out::AudioOut::sound_left);
        let elsewhere = self.on_monitor() != Some(heard.on)
            || self.playback.is_some()
            || self.preview_playback.is_some()
            || self.preview_motion.is_some();
        if !left || elsewhere || heard.since.elapsed() >= crate::preview_playback::HEARD_OUT_WAIT {
            self.monitor_heard = None;
        } else {
            ctx.request_repaint();
        }
    }

    /// M6.1635: keeps the output of `ended`, which ended at the end of what is on the Monitor (`on`), until the end of its sound
    /// is heard ([`HeardOut`]).
    fn keep_heard_out(&mut self, ctx: &egui::Context, ended: Option<Ended>, on: OnMonitor) {
        if let Some(ended) = ended {
            self.monitor_heard = Some(HeardOut {
                ended,
                since: std::time::Instant::now(),
                on,
            });
            ctx.request_repaint();
        }
    }

    /// 描くたびに呼ぶ: 新しいフレームをモニターに映して再生ヘッドを進め、終わりや失敗で止める。
    pub(crate) fn poll_playback(&mut self, ctx: &egui::Context) {
        // (M6.1740: put since the last pass; with a playback waiting to go on, it goes on from the playhead anyway.)
        let put = self.playhead_put.take();
        self.let_heard_out_go(ctx);
        if let Some((show, slide)) = self.slide_to_show.take() {
            self.stop_playback();
            self.show_slide_after_removal(ctx, show, slide);
        }
        if let Some(PlayOn { on, played, held }) = self.play_on.take() {
            if self.on_monitor() != Some(on) || self.played(on).pieces != played.pieces {
                return;
            }
            // M6.1677: with the button held, once the playhead has stayed put a moment (a drag of it held still), as in
            // Encore (it waited for the button to be let go).
            let (here, now) = (
                self.monitor_playhead(ctx, on),
                ctx.input(|input| input.time),
            );
            let still = match held {
                Some((at, since)) if (at - here).abs() < 1e-9 => (at, since),
                _ => (here, now),
            };
            if ctx.input(|input| input.pointer.any_down()) && now - still.1 < HELD_STILL {
                self.play_on = Some(PlayOn {
                    on,
                    played,
                    held: Some(still),
                });
                ctx.request_repaint_after(std::time::Duration::from_secs_f64(HELD_STILL));
            } else {
                self.play_from_here(ctx, on);
            }
            return;
        }
        let Some(playback) = self.playback.as_ref() else {
            return;
        };
        let on = playback.shown;
        let here = self.monitor_playhead(ctx, on);
        // ほかのタイムラインに移ったら止める。
        if self.on_monitor() != Some(on) {
            self.playback = None;
            return;
        }
        // M6.1437: as in Encore, a playhead moved while it plays plays on from there (it stopped), and so does an edit that
        // leaves the clips and slides there are; one that adds or removes some stops it (it played on what was there when it
        // began).
        // M6.1740: and one that the user put somewhere, however near (`note_playhead_put`); not where the playback put it
        // last (as Preview from Here does as it starts it), which is where it plays.
        let moved = (here - playback.last).abs();
        let mut again = moved > MOVED_BY_USER || (put == Some(on) && moved > 0.0);
        if playback.revision != self.session.revision {
            let now = self.played(on);
            let Some(playback) = self.playback.as_mut() else {
                return;
            };
            playback.revision = self.session.revision;
            if now.pieces != playback.played.pieces {
                self.playback = None;
                return;
            }
            again |= now != playback.played;
        }
        if again {
            let Some(playback) = self.playback.take() else {
                return;
            };
            self.play_on = Some(PlayOn {
                on,
                played: playback.played,
                held: None,
            });
            // (Once more: at once with no button held.)
            self.poll_playback(ctx);
            return;
        }
        // M6.1528: the sound output is gone: the sound comes back on the device there is now, from the playhead on (it was gone
        // up to the end of the clip).
        let lost = |playback: &Playback| playback.out.as_ref().is_some_and(|out| out.is_lost());
        if self.playback.as_ref().is_some_and(lost) && self.sound_is_back() {
            self.play_from_here(ctx, on);
            return;
        }
        // M6.1585: a clip without a length of its own ends where its file's playback does, known once its file is open: its
        // sound ends there.
        let speed = self.playback_speed;
        if let Some(playback) = self.playback.as_mut()
            && playback.lengthless
            && playback.clip_end.is_infinite()
            && let Some(end) = playback.player.file_end()
        {
            playback.clip_end = end + playback.offset;
            if let Some(out) = &playback.out {
                out.ends((playback.clip_end - playback.from) / speed);
            }
        }
        let Some(playback) = self.playback.as_ref() else {
            return;
        };

        let (frame, status) = playback.player.poll();
        let no_picture = playback.player.no_picture();
        let unmade = playback.player.take_unmade();
        let announce = !playback.no_picture_shown;
        // オーディオトラックの音をデコードできなければ、一度だけ知らせる（映像はそのまま再生する）。
        let audio_error = if playback.track_audio && !playback.audio_error_shown {
            playback.player.audio().and_then(|feed| feed.error())
        } else {
            None
        };
        if let Some(message) = audio_error {
            self.status = tlf!("Cannot play the sound: {message}", message = message);
            if let Some(playback) = self.playback.as_mut() {
                playback.audio_error_shown = true;
            }
        }
        // 絵をデコードできない映像は、音だけを再生する（黒いフレームで再生ヘッドは進む）。一度だけ知らせる。
        if let Some(message) = &no_picture
            && announce
        {
            self.status = tlf!(
                "Playing the sound only (the picture cannot be decoded): {message}",
                message = message
            );
            if let Some(playback) = self.playback.as_mut() {
                playback.no_picture_shown = true;
            }
        }
        // M6.1576: a picture of the clip that could not be made: the one before it stays up, and the playback goes on (it
        // stopped there); said once.
        if let Some(message) = unmade {
            self.status = tlf!(
                "Cannot play: {message}",
                message = crate::undecoded::error_words(&message)
            );
        }
        if let Some(frame) = frame {
            self.monitor_note = no_picture;
            self.show_played_frame(ctx, on, &frame);
        }
        // M6.1521: a clip whose last pictures are still to be decoded well after its end is left, and the next one goes on.
        let left = status == PlayerStatus::Playing && self.is_left_behind();
        let status = if left { PlayerStatus::Ended } else { status };
        match status {
            PlayerStatus::Playing => {
                self.make_next_ready();
                ctx.request_repaint();
            }
            PlayerStatus::Ended => {
                // 次のクリップがあれば、つなぎ目から続ける。
                let length = self.clock_seconds();
                let ended = self.playback.take();
                let next = ended.as_ref().map(|playback| playback.clip_end);
                // M6.1585: on from a clip without a length of its own once the window knows how long the clips are, which the
                // playback from there needs.
                let lengthless = ended.as_ref().is_some_and(|playback| playback.lengthless);
                let ended = ended.map(|playback| Ended {
                    player: Some(playback.player),
                    out: playback.out,
                    length,
                    ready: playback.next.flatten(),
                    left,
                });
                let OnMonitor::Timeline(id) = on else {
                    // (M6.1635: a slideshow's too.)
                    self.keep_heard_out(ctx, ended, on);
                    return;
                };
                let total = self.timeline_seconds(id);
                let known = !lengthless
                    || self
                        .timeline_clips(id)
                        .iter()
                        .all(|clip| clip.duration > 0.0);
                if let Some(next) = next
                    && known
                    && next < total - 0.5 / self.playback_fps()
                {
                    crate::timeline_view::set_playhead_seconds(ctx, id, next);
                    self.start_after(ctx, id, next, ended);
                } else {
                    self.keep_heard_out(ctx, ended, on);
                }
            }
            PlayerStatus::Failed(message) => {
                self.status = tlf!(
                    "Cannot play: {message}",
                    message = crate::undecoded::error_words(&message)
                );
                self.playback = None;
            }
        }
    }

    /// 再生したフレームをモニターのフレームにし、再生ヘッドをその位置に置く。
    fn show_played_frame(&mut self, ctx: &egui::Context, on: OnMonitor, frame: &PlayerFrame) {
        let fps = self.shown_fps(on);
        let Some(playback) = self.playback.as_mut() else {
            return;
        };
        let (Ok(width), Ok(height)) = (usize::try_from(frame.width), usize::try_from(frame.height))
        else {
            return;
        };
        if width.checked_mul(height).and_then(|n| n.checked_mul(3)) != Some(frame.rgb.len()) {
            return;
        }
        let image = egui::ColorImage::from_rgb([width, height], &frame.rgb);
        let texture = ctx.load_texture("monitor_frame", image, egui::TextureOptions::LINEAR);
        // モニターはフレーム番号をキャッシュのキーにする（`monitor.rs` の `timeline_frame` と同じ数え方）。
        // `as` saturates; the number is only a key.
        // クリップのファイル上の時刻を、タイムライン上の時刻に直す（クリップの終わりは越えない）。
        let seconds = (frame.seconds + playback.offset).min(playback.clip_end);
        let key = (seconds * fps).round() as i64;
        self.monitor_frame = Some((playback.asset, key, texture));
        // M6.1443: a still picture asked for before it played is not wanted any more (it came up for a moment when the
        // playback stopped).
        self.monitor_loader.forget();
        self.monitor_wanted = None;
        playback.last = seconds;
        playback.shown_one = true;
        self.set_monitor_playhead(ctx, on, seconds);
        if let OnMonitor::Show(id) = on {
            self.follow_show(id, seconds);
        }
    }

    /// テレビ方式のフレームレート（フレーム / 秒）。
    fn playback_fps(&self) -> f64 {
        let (num, den) = crate::timeline_view::frame_rate(self.session.project.settings.standard);
        f64::from(num) / f64::from(den.max(1))
    }
}

/// M6.1749: how near a timeline's start and its end Add Chapter Point adds none, in seconds: Encore CS6 greys it before
/// 12 frames of NTSC (0.4004 s) and 10 of PAL (0.4 s) and on the last 11 and 10 (docs/encore-behavior.md 9.162).
const CHAPTER_MARGIN: f64 = 0.4;

/// M6.1749: whether a chapter point at `seconds` of a timeline of `fps` frames a second is [`CHAPTER_MARGIN`] or more after
/// its start, and (given its `end`) more than that before its end, on the frames nearest them.
fn chapter_clear_of_ends(seconds: f64, end: Option<f64>, fps: f64) -> bool {
    let fps = if fps.is_finite() { fps.max(1.0) } else { 1.0 };
    let (frame, margin) = ((seconds * fps).round(), CHAPTER_MARGIN * fps);
    frame >= margin - 1e-6 && end.is_none_or(|end| (end * fps).round() - frame > margin + 1e-6)
}

/// One video clip of a timeline, in seconds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct ClipSpan {
    /// The clip's video asset.
    pub(crate) asset: AssetId,
    /// Where the clip starts on the timeline.
    pub(crate) start: f64,
    /// How long it plays.
    pub(crate) duration: f64,
    /// Where in its file it starts playing (its trimmed in point).
    pub(crate) source: f64,
}

/// `seconds`, or the start of a clip less than a microsecond after it (M6.1501): the end of a clip, counted as its start and
/// its length, came a rounding before the start of the next, and that was a gap: black played there for no time, and the
/// clip after it was opened only then.
fn as_a_start(spans: &[ClipSpan], seconds: f64) -> f64 {
    let starts = spans.iter().map(|clip| clip.start);
    let mut near = starts.filter(|start| *start > seconds && *start - seconds < 1e-6);
    near.next().unwrap_or(seconds)
}

/// The clip of `spans` that plays at `seconds` (the last clip at or past the end), with the position in its file.
/// In a gap between clips (Encore: a clip moved along the track) it is the clip after the gap, at its start:
/// playback goes on from there.
pub(crate) fn clip_at(spans: &[ClipSpan], seconds: f64) -> Option<(ClipSpan, f64)> {
    let seconds = as_a_start(spans, seconds);
    if in_gap(spans, seconds) {
        let next = spans.iter().find(|clip| clip.start > seconds)?;
        return Some((*next, next.source));
    }
    let clip = spans
        .iter()
        .rev()
        .find(|clip| seconds >= clip.start)
        .or_else(|| spans.first())?;
    let inside = (seconds - clip.start).clamp(0.0, clip.duration.max(0.0));
    Some((*clip, clip.source + inside))
}

/// M6.1743: whether `seconds` is at the end of the video clips `spans` or past it (from half a frame at `fps` before it),
/// where the Monitor shows black, as Encore CS6's (docs/encore-behavior.md 9.161). Not while a clip's length is unknown.
pub(crate) fn past_the_video(spans: &[ClipSpan], seconds: f64, fps: f64) -> bool {
    if spans.is_empty() || spans.iter().any(|clip| clip.duration <= 0.0) {
        return false;
    }
    let end = spans
        .iter()
        .map(|clip| clip.start + clip.duration)
        .fold(f64::NEG_INFINITY, f64::max);
    seconds >= end - 0.5 / fps.max(1.0)
}

/// Whether `seconds` falls in a gap: in front of a clip and not inside the clip before it. A gap plays black.
pub(crate) fn in_gap(spans: &[ClipSpan], seconds: f64) -> bool {
    let seconds = as_a_start(spans, seconds);
    let inside = spans
        .iter()
        .any(|clip| seconds >= clip.start && seconds < clip.start + clip.duration);
    !inside && spans.iter().any(|clip| clip.start > seconds)
}

/// The video clips of each timeline the engine measured ([`DiscCraftApp::timeline_clips`]), by the clips and trims they
/// were measured for, while the project stays as it was (M6.1370: one timeline was kept, and the Project panel, which
/// lists the length of every timeline, measured each one again on every pass: 200 timelines of 10 clips took a second).
/// M6.1376: an edit that leaves the assets and the disc's settings as they were keeps the clips of the timelines it
/// did not change (each edit, undo or chapter had all 200 timelines measured again, half a second).
#[derive(Default)]
pub(crate) struct ClipCache {
    /// The project (its document and revision) the clips were measured in.
    at: Option<(u64, u64)>,
    /// What else the clips' lengths depend on, as it was then.
    looks: Option<ClipLooks>,
    /// By timeline: the key of its clips, trims and gaps, and its clips.
    timelines: BTreeMap<TimelineId, (Vec<u64>, Vec<ClipSpan>)>,
}

/// M6.1376: what the lengths of a timeline's clips depend on besides the timeline: the assets that can be clips (not
/// their names and descriptions) and the disc's settings (its frame rate).
#[derive(PartialEq)]
struct ClipLooks {
    assets: Vec<disccraft_project::Asset>,
    settings: disccraft_project::DiscSettings,
}

impl ClipLooks {
    fn of(project: &disccraft_project::Project) -> Self {
        use disccraft_project::AssetKind;
        let clips = project.assets.values();
        let clips =
            clips.filter(|asset| !matches!(asset.kind, AssetKind::Audio | AssetKind::Subtitle));
        Self {
            assets: clips
                .map(|asset| disccraft_project::Asset {
                    name: String::new(),
                    description: String::new(),
                    ..asset.clone()
                })
                .collect(),
            settings: project.settings.clone(),
        }
    }
}

impl ClipCache {
    /// The clips of timeline `id` measured for `key`, if they were, in the project `at` or in one before it that
    /// `looks` the same.
    fn get(
        &mut self,
        at: (u64, u64),
        looks: impl FnOnce() -> ClipLooks,
        id: TimelineId,
        key: &[u64],
    ) -> Option<Vec<ClipSpan>> {
        if self.at != Some(at) {
            let now = looks();
            let same = self.at.is_some_and(|(document, _)| document == at.0)
                && self.looks.as_ref() == Some(&now);
            if !same {
                self.timelines.clear();
            }
            self.at = Some(at);
            self.looks = Some(now);
        }
        let (kept, spans) = self.timelines.get(&id)?;
        (kept.as_slice() == key).then(|| spans.clone())
    }

    fn keep(&mut self, at: (u64, u64), id: TimelineId, key: Vec<u64>, spans: Vec<ClipSpan>) {
        if self.at == Some(at) {
            let _ = self.timelines.insert(id, (key, spans));
        }
    }

    /// Forgets every timeline's clips (another project, or a file read again).
    pub(crate) fn clear(&mut self) {
        self.timelines.clear();
        self.at = None;
        self.looks = None;
    }
}

impl DiscCraftApp {
    /// The video clips of timeline `id` (Encore: the clips butted together on the video track, each trimmed).
    /// A timeline of one whole clip is its video, measured by the asset's own length; others are measured by the
    /// engine once and kept until the clips or their trims change. The transition of a button, a timeline of the disc in
    /// the preview alone, has one (M6.1168).
    pub(crate) fn timeline_clips(&mut self, id: TimelineId) -> Vec<ClipSpan> {
        let timeline = self.session.project.timeline(id);
        let Some(timeline) = timeline.or_else(|| self.session.previewed()?.timeline(id)) else {
            return Vec::new();
        };
        let video = timeline.video;
        if timeline.more_video.is_empty()
            && timeline.video_trims.is_empty()
            && !timeline.has_video_gaps()
        {
            let duration = self.asset_seconds(video).unwrap_or(0.0);
            return vec![ClipSpan {
                asset: video,
                start: 0.0,
                duration,
                source: 0.0,
            }];
        }
        let mut key: Vec<u64> = timeline.videos().iter().map(|asset| asset.0).collect();
        key.push(u64::MAX);
        for trim in &timeline.video_trims {
            key.push(u64::from(trim.start));
            key.push(trim.end.map_or(0, |end| u64::from(end).saturating_add(1)));
        }
        key.push(u64::MAX);
        key.extend(timeline.video_gaps.iter().map(|gap| u64::from(*gap)));
        let now = (self.session.document(), self.session.revision);
        let project = &self.session.project;
        if let Some(spans) = self
            .clip_cache
            .get(now, || ClipLooks::of(project), id, &key)
        {
            return spans;
        }
        let seconds = |value: Option<&serde_json::Value>| {
            value
                .and_then(serde_json::Value::as_i64)
                .map(crate::timeline_view::ticks_to_seconds)
        };
        let spans: Vec<ClipSpan> = self
            .run_query("timeline.clips", serde_json::json!({ "timeline": id.0 }))
            .and_then(|value| {
                value
                    .get("clips")
                    .and_then(|clips| clips.as_array().cloned())
            })
            .unwrap_or_default()
            .iter()
            .filter_map(|clip| {
                Some(ClipSpan {
                    asset: AssetId(clip.get("asset")?.as_u64()?),
                    start: seconds(clip.get("start"))?,
                    duration: seconds(clip.get("duration"))?,
                    source: seconds(clip.get("sourceStart")).unwrap_or(0.0),
                })
            })
            .collect();
        self.clip_cache.keep(now, id, key, spans.clone());
        spans
    }

    /// How long timeline `id` plays: its clips added up (M6.1335: a sound-only one, its sound; M6.1344: to the end of its
    /// sound when that goes on past the clips, as in Encore CS6; M6.1348: and of its subtitles, and 12 frames past a
    /// chapter an edit left past those, as the disc's title: [`Self::title_end_seconds`]).
    pub(crate) fn timeline_seconds(&mut self, id: TimelineId) -> f64 {
        let video = self
            .timeline_clips(id)
            .last()
            .map_or(0.0, |clip| clip.start + clip.duration);
        self.title_end_seconds(id, video)
    }

    /// M6.1348: where the title of timeline `id`, whose video ends at `video` seconds, ends on the disc
    /// (`crate::timeline_view::title_seconds`, as `disccraft_dvd::title_end_frame`): the end of its video, its sound and its
    /// subtitles (M6.1354: also those that are a disc's own pictures), and 12 frames past a chapter at or after those.
    pub(crate) fn title_end_seconds(&mut self, id: TimelineId, video: f64) -> f64 {
        let chapters: Vec<f64> = self
            .session
            .project
            .timeline(id)
            .map(|timeline| {
                timeline
                    .chapters
                    .iter()
                    .skip(1)
                    .map(|chapter| crate::timeline_view::ticks_to_seconds(chapter.time.0))
                    .collect()
            })
            .unwrap_or_default();
        self.end_seconds(id, video, chapters)
    }

    /// M6.1348: where what timeline `id` plays ends, its video ending at `video` seconds: the end of its video, its sound
    /// and its subtitles, without the black after a chapter left past them (where nothing new is put).
    pub(crate) fn content_end_seconds(&mut self, id: TimelineId, video: f64) -> f64 {
        self.end_seconds(id, video, Vec::new())
    }

    /// The end of timeline `id` (its video ending at `video`) by `crate::timeline_view::title_seconds`, counting the
    /// chapters at `chapters` (seconds). M6.1605: its video goes on in the black it keeps after its last clip, as on the
    /// disc (`disccraft_dvd::title_end_frame`).
    fn end_seconds(&mut self, id: TimelineId, video: f64, chapters: Vec<f64>) -> f64 {
        let fps = self.playback_fps().max(1.0);
        let project = &self.session.project;
        let kept = project.timeline(id).map_or(0, |timeline| timeline.end_gap);
        let kept = project.settings.frame_rate().tick_of(i64::from(kept));
        let video = video + crate::timeline_view::ticks_to_seconds(kept.0);
        let sound = self.sound_end_seconds(id);
        let tracks = self
            .session
            .project
            .timeline(id)
            .map_or(0, |timeline| timeline.subtitles.len());
        let subtitles: Vec<f64> = (0..tracks)
            .flat_map(|track| {
                // M6.1354: a disc's own pictures (a VobSub, a `.sup`) by their times in the file, as the build.
                if self.picture_track_path(id, track).is_some() {
                    return self
                        .picture_subtitles_seconds(id, track)
                        .into_iter()
                        .collect::<Vec<_>>();
                }
                self.track_cues(id, track)
                    .iter()
                    .map(|cue| cue.end)
                    .collect::<Vec<_>>()
            })
            .collect();
        crate::timeline_view::title_seconds((video, sound), subtitles, chapters, fps)
    }

    /// M6.1348: whether a chapter point can go at `seconds` of timeline `id`: up to the end of its video, its sound and
    /// its subtitles, not in the black that a chapter an edit left past them goes on with (Encore CS6 greys Add Chapter
    /// Point there; the engine refuses it). M6.1590: nor on a timeline of 99 chapters ([`Self::chapters_full`]).
    /// M6.1743: on a frame before that end, not on the end itself, where → and Page Down take the playhead (Encore CS6
    /// greys Add Chapter there too, docs/encore-behavior.md 9.161). M6.1749: from [`CHAPTER_MARGIN`] after the start, and
    /// more than that before the end, as Encore CS6 greys it in a DVD's and a Blu-ray Disc's timeline
    /// (docs/encore-behavior.md 9.162: in the first 12 frames and the last 11 of NTSC, the first 10 and the last 10 of
    /// PAL); before, from the first frame up to the last.
    pub(crate) fn chapter_fits(&mut self, id: TimelineId, seconds: f64) -> bool {
        if self.chapters_full(id) {
            return false;
        }
        // (In its frames, M6.1406.)
        let (num, den) = crate::timeline_view::timecode_rate(&self.session.project, id);
        let fps = f64::from(num) / f64::from(den.max(1));
        if !chapter_clear_of_ends(seconds, None, fps) {
            return false;
        }
        // (While it cannot be read, the engine decides.)
        let end = self.chapter_end_seconds(id);
        end.is_none_or(|end| chapter_clear_of_ends(seconds, Some(end), fps))
    }

    /// M6.1757: where timeline `id` ends for the 0.4 seconds a chapter point keeps from it ([`Self::chapter_fits`],
    /// [`Self::chapter_moves_to`]): the end of its video, its sound and its subtitles. `None` while the length of a clip
    /// cannot be read, and on a timeline of no video that of a sound clip, or where it has neither sound nor subtitles.
    /// (A timeline of no video, of sound or subtitles alone, was let have one up to its end: its clip of no video was
    /// taken for one whose length could not be read; Encore CS6 keeps the 0.4 seconds there too, docs/encore-behavior.md
    /// 9.162.)
    fn chapter_end_seconds(&mut self, id: TimelineId) -> Option<f64> {
        let found = self.session.project.timeline(id)?;
        let video = if found.is_empty() {
            let sounds: Vec<AssetId> = (found.audio.iter())
                .flat_map(|track| track.clips().into_iter().map(|(_, clip)| clip.asset))
                .collect();
            if sounds.is_empty() && found.subtitles.is_empty() {
                return None;
            }
            if sounds
                .into_iter()
                .any(|sound| self.asset_sound_seconds(sound).is_none())
            {
                return None;
            }
            0.0
        } else {
            let clips = self.timeline_clips(id);
            if clips.iter().any(|clip| clip.duration <= 0.0) {
                return None;
            }
            clips.last().map_or(0.0, |clip| clip.start + clip.duration)
        };
        Some(self.content_end_seconds(id, video))
    }

    /// M6.1598: whether Add Chapter Point adds a chapter point at `seconds` of timeline `id`: where one fits
    /// ([`Self::chapter_fits`]) and not on a chapter point (within half a frame of one; the first is at the start). Encore
    /// CS6 greys Timeline ▸ Add Chapter Point and the Add Chapter buttons of the Monitor and the Timeline panel there, and
    /// its * adds none (docs/encore-behavior.md 9.141). Before, they were grey only at the start, and elsewhere on a point
    /// they told "invalid project: chapter time already exists".
    pub(crate) fn chapter_adds_at(&mut self, id: TimelineId, seconds: f64) -> bool {
        let half = 0.5 / self.playback_fps().max(1.0);
        let on_point = self.session.project.timeline(id).is_some_and(|timeline| {
            (timeline.chapters.iter())
                .any(|chapter| (chapter.time.seconds() - seconds).abs() < half)
        });
        !on_point && self.chapter_fits(id, seconds)
    }

    /// M6.1757: whether chapter point `index` of timeline `id` goes to `seconds` when its marker is dragged there or its
    /// In is typed, as in Encore CS6 (docs/encore-behavior.md 9.163): more than [`CHAPTER_MARGIN`] after the start (M6.1777,
    /// 9.164: it went to just that, the 10th frame of PAL, where one is added), more than that before the end
    /// ([`Self::chapter_fits`]'s), and that or more from every other chapter point, on the frames of its timecode;
    /// elsewhere it stays. (Where it goes is the engine's: on a GOP's head, M6.1652.) Before, it went anywhere from the
    /// second frame to the end.
    pub(crate) fn chapter_moves_to(&mut self, id: TimelineId, index: usize, seconds: f64) -> bool {
        if !seconds.is_finite() {
            return false;
        }
        let (num, den) = crate::timeline_view::timecode_rate(&self.session.project, id);
        let fps = f64::from(num) / f64::from(den.max(1));
        let fps = if fps.is_finite() { fps.max(1.0) } else { 1.0 };
        let (frame, margin) = ((seconds * fps).round(), CHAPTER_MARGIN * fps);
        // M6.1777: more than 0.4 seconds after the start, as before the end: Encore CS6 moves none to the 10th frame of
        // PAL (docs/encore-behavior.md 9.164), where it adds one; 12 of NTSC and 10 of 23.976 are more.
        if frame <= margin + 1e-6 {
            return false;
        }
        let near_another = self.session.project.timeline(id).is_some_and(|timeline| {
            (timeline.chapters.iter().enumerate())
                .filter(|(other, _)| *other != index)
                .any(|(_, chapter)| {
                    ((chapter.time.seconds() * fps).round() - frame).abs() < margin - 1e-6
                })
        });
        if near_another {
            return false;
        }
        // (While it cannot be read, the engine decides.)
        let end = self.chapter_end_seconds(id);
        end.is_none_or(|end| chapter_clear_of_ends(seconds, Some(end), fps))
    }

    /// Notes whether Add Chapter Point adds a chapter point at the playhead of timeline `id` (`adds`), for the row of the
    /// Timeline menu: from the Timeline Viewer and (M6.1598) the Monitor showing it, as they draw.
    pub(crate) fn note_chapter_at_playhead(&mut self, id: TimelineId, adds: bool) {
        if adds {
            if self.no_chapter_at_playhead == Some(id) {
                self.no_chapter_at_playhead = None;
            }
        } else {
            self.no_chapter_at_playhead = Some(id);
        }
    }

    /// M6.1590: whether timeline `id` has its 99 chapter points: Encore CS6 greys Add Chapter Point (in the Timeline
    /// menu, the timeline's right-click menu and the Monitor) and its * does nothing, on a DVD and on a Blu-ray Disc alike
    /// (docs/encore-behavior.md 9.140). Before, a DVD's 100th was refused with the words of Check Project in the status
    /// bar, and a Blu-ray Disc's was added.
    pub(crate) fn chapters_full(&self, id: TimelineId) -> bool {
        self.session
            .project
            .timeline(id)
            .is_some_and(|timeline| timeline.chapters.len() >= MOST_CHAPTERS)
    }
}

/// The most chapter points a timeline takes from Add Chapter Point (Encore CS6's; a DVD title's most).
const MOST_CHAPTERS: usize = 99;

impl DiscCraftApp {
    /// M6.1344: where the black after the video of timeline `id` (of `clips`) ends when `seconds` is in it: the end of its
    /// sound, which goes on past the video (as on the disc, and in Encore CS6's Monitor; M6.1348: or of its subtitles, or
    /// 12 frames past a chapter left past those: [`Self::title_end_seconds`]). On a sound-only timeline, all of it is
    /// black. `None` elsewhere, and while the length of a clip cannot be read.
    pub(crate) fn black_until(
        &mut self,
        id: TimelineId,
        clips: &[ClipSpan],
        seconds: f64,
    ) -> Option<f64> {
        let sound_only = self
            .session
            .project
            .timeline(id)
            .is_some_and(disccraft_project::Timeline::is_sound_only);
        if !sound_only && (clips.is_empty() || clips.iter().any(|clip| clip.duration <= 0.0)) {
            return None;
        }
        let video = clips.last().map_or(0.0, |clip| clip.start + clip.duration);
        let half = 0.5 / self.playback_fps().max(1.0);
        let end = self.title_end_seconds(id, video);
        (seconds >= video && seconds <= end && end > video + half).then_some(end)
    }

    /// M6.1335 / M6.1344: when the sound of timeline `id` ends: the end of its longest audio track, in the frames
    /// Encore counts for its sound (as the build's black and Encore's DVD: `disccraft_build::sound_frames_at`; M6.1661:
    /// they were its whole frames). `None` without an audio track. A file whose length is not known yet counts as none.
    pub(crate) fn sound_end_seconds(&mut self, id: TimelineId) -> Option<f64> {
        let tracks = self
            .session
            .project
            .timeline(id)
            .filter(|timeline| !timeline.audio.is_empty())?
            .audio
            .clone();
        let fps = self.playback_fps().max(1.0);
        let mut end = 0.0_f64;
        for track in &tracks {
            for (_, clip) in track.clips() {
                let file = self.asset_sound_seconds(clip.asset);
                let trim_start = f64::from(clip.trim_start) / fps;
                let out = match (clip.trim_end.map(|end| f64::from(end) / fps), file) {
                    (Some(out), Some(file)) => out.min(file),
                    (Some(out), None) => out,
                    (None, Some(file)) => file,
                    (None, None) => continue,
                };
                // (M6.1619: and the black it keeps after its sound.)
                let kept = f64::from(clip.end_gap) / fps;
                end = end.max(f64::from(clip.start) / fps + (out - trim_start).max(0.0) + kept);
            }
        }
        let (num, den) = crate::timeline_view::frame_rate(self.session.project.settings.standard);
        let frames = f64::from(disccraft_build::sound_frames_at(end, num, den));
        Some(frames / fps)
    }

    /// M6.1743: where the audio clips of timeline `id` start and end, in seconds, for Page Up and Page Down: an end with
    /// the black the clip keeps after its sound, in the frames Encore counts for its sound (as [`Self::sound_end_seconds`]:
    /// 20 s of sound ends at 19;29 of NTSC, where Encore CS6 stops). A file whose length is not known yet has its start
    /// alone.
    pub(crate) fn sound_clip_edges(&mut self, id: TimelineId) -> Vec<f64> {
        let Some(tracks) = self
            .session
            .project
            .timeline(id)
            .map(|timeline| timeline.audio.clone())
        else {
            return Vec::new();
        };
        let (num, den) = crate::timeline_view::frame_rate(self.session.project.settings.standard);
        let frame = f64::from(den.max(1)) / f64::from(num.max(1));
        let mut edges = Vec::new();
        for track in &tracks {
            for (_, clip) in track.clips() {
                let start = f64::from(clip.start) * frame;
                edges.push(start);
                let file = self.asset_sound_seconds(clip.asset);
                if let (Some(length), _) =
                    crate::timeline_view::audio_clip_extent(file, &clip, (num, den))
                {
                    let frames = disccraft_build::sound_frames_at(start + length, num, den);
                    edges.push(f64::from(frames) * frame);
                }
            }
        }
        edges
    }
}

#[cfg(test)]
mod clip_tests {
    use super::{ClipSpan, clip_at};
    use disccraft_project::AssetId;

    /// The playhead maps to the clip under it and the place in that clip's file (its trim counted in).
    #[test]
    fn the_playhead_finds_its_clip() {
        let spans = [
            ClipSpan {
                asset: AssetId(1),
                start: 0.0,
                duration: 10.0,
                source: 0.0,
            },
            ClipSpan {
                asset: AssetId(2),
                start: 10.0,
                duration: 5.0,
                source: 2.0,
            },
        ];
        let at = |seconds| clip_at(&spans, seconds).map(|(clip, local)| (clip.asset.0, local));
        assert_eq!(at(0.0), Some((1, 0.0)));
        assert_eq!(at(9.5), Some((1, 9.5)));
        // The second clip starts two seconds into its file.
        assert_eq!(at(10.0), Some((2, 2.0)));
        assert_eq!(at(12.5), Some((2, 4.5)));
        // Past the end: the last clip's last moment.
        assert_eq!(at(99.0), Some((2, 7.0)));
        assert_eq!(clip_at(&[], 1.0), None);
    }

    /// A gap between clips: nothing plays there (black), and playback takes up the clip after it.
    #[test]
    fn a_gap_is_no_clip() {
        let span = |asset, start, duration| ClipSpan {
            asset: AssetId(asset),
            start,
            duration,
            source: 0.0,
        };
        let spans = [span(1, 2.0, 3.0), span(2, 8.0, 4.0)];
        assert!(super::in_gap(&spans, 0.5));
        assert!(!super::in_gap(&spans, 2.0));
        assert!(!super::in_gap(&spans, 4.9));
        assert!(super::in_gap(&spans, 5.0));
        assert!(!super::in_gap(&spans, 8.0));
        assert!(!super::in_gap(&spans, 99.0));
        let at = |seconds| clip_at(&spans, seconds).map(|(clip, local)| (clip.asset.0, local));
        assert_eq!(at(0.5), Some((1, 0.0)));
        assert_eq!(at(6.0), Some((2, 0.0)));
        assert_eq!(at(9.0), Some((2, 1.0)));
        // M6.1501: clips of 15 pictures of 29.97 a second, the second from picture 45 to 60 (as the engine measures them).
        let picture = 1001.0 / 30_000.0;
        let spans = [
            span(1, 30.0 * picture, 15.0 * picture),
            span(2, 45.0 * picture, 15.0 * picture),
        ];
        let end = 1.501_499_999_999_999_8;
        assert!(end < spans[1].start && end > 44.9 * picture);
        assert!(!super::in_gap(&spans, end));
        let at = clip_at(&spans, end).map(|(clip, local)| (clip.asset.0, local));
        assert_eq!(at, Some((2, 0.0)));
    }
}

/// The audio track heard in the monitor, as in Encore CS6: the last track (a track just added is the one heard)
/// until another track's speaker is clicked; a choice made for a different number of tracks no longer counts.
/// M6.1040: a track that is not decoded (DTS, `is_silent`) is heard only when no other is there, or it is chosen.
pub(crate) fn heard_track(
    choice: Option<(usize, usize)>,
    count: usize,
    is_silent: impl Fn(usize) -> bool,
) -> Option<usize> {
    let last = count.checked_sub(1)?;
    Some(match choice {
        Some((tracks, track)) if tracks == count && track < count => track,
        _ if last == 0 => last,
        _ => (0..count)
            .rev()
            .find(|track| !is_silent(*track))
            .unwrap_or(last),
    })
}

impl DiscCraftApp {
    /// The audio track of `timeline` that plays in the monitor (`None` without audio tracks).
    pub(crate) fn heard_audio(&self, timeline: TimelineId) -> Option<usize> {
        let tracks = self.session.project.timeline(timeline);
        let tracks = tracks.map_or(&[][..], |timeline| &timeline.audio);
        heard_track(
            self.heard_audio.get(&timeline).copied(),
            tracks.len(),
            |track| {
                tracks
                    .get(track)
                    .is_some_and(|track| self.is_dts_track(track))
            },
        )
    }

    /// Whether `track` is DTS ([`disccraft_engine::is_dts_track`]); asked for every picture of the window, so it is kept.
    fn is_dts_track(&self, track: &AudioTrack) -> bool {
        let files = track.assets().filter_map(|asset| {
            let asset = self.session.project.assets.get(&asset)?;
            Some(asset.media_file().into_owned())
        });
        let key = (files.collect::<Vec<_>>(), track.stream);
        if let Some(known) = self.dts_tracks.borrow().get(&key) {
            return *known;
        }
        let is_dts = disccraft_engine::is_dts_track(&self.session.project, track);
        let _ = self.dts_tracks.borrow_mut().insert(key, is_dts);
        is_dts
    }

    /// The speaker on an audio track's header: that track is the one heard.
    pub(crate) fn set_heard_audio(&mut self, timeline: TimelineId, track: usize) {
        let count = self
            .session
            .project
            .timeline(timeline)
            .map_or(0, |timeline| timeline.audio.len());
        let _ = self.heard_audio.insert(timeline, (count, track));
    }
}

#[cfg(test)]
mod heard_tests {
    use super::heard_track;

    /// Encore CS6: a new audio track becomes the one heard; a click on another track's header moves it.
    #[test]
    fn the_newest_audio_track_is_heard_until_another_is_chosen() {
        let heard = |choice, count| heard_track(choice, count, |_| false);
        assert_eq!(heard(None, 0), None);
        assert_eq!(heard(None, 1), Some(0));
        assert_eq!(heard(None, 2), Some(1));
        // Track 1 chosen among two tracks.
        assert_eq!(heard(Some((2, 0)), 2), Some(0));
        // A third track was added since: it is heard.
        assert_eq!(heard(Some((2, 0)), 3), Some(2));
        // The chosen track is gone.
        assert_eq!(heard(Some((2, 1)), 1), Some(0));
    }

    /// M6.1040: the DTS of a film is not decoded: the sound beside it is heard, unless the DTS is chosen.
    #[test]
    fn dts_is_not_chosen_where_there_is_other_sound() {
        assert_eq!(heard_track(None, 3, |track| track == 2), Some(1));
        assert_eq!(heard_track(None, 2, |_| true), Some(1));
        assert_eq!(heard_track(Some((2, 1)), 2, |track| track == 1), Some(1));
    }
}

#[cfg(test)]
mod speed_tests {
    use super::{PLAYBACK_SPEEDS, speed_label, speed_step};

    /// M6.427: J and L step through the speeds and stop at the ends; the menu shows them as `0.5×`, `2×`.
    #[test]
    fn j_and_l_step_through_the_speeds() {
        assert_eq!(speed_step(1.0, true), 1.5);
        assert_eq!(speed_step(2.0, true), 4.0);
        assert_eq!(speed_step(8.0, true), 8.0);
        assert_eq!(speed_step(1.0, false), 0.5);
        assert_eq!(speed_step(0.5, false), 0.5);
        // A speed between the steps goes to the next one either way.
        assert_eq!(speed_step(3.0, true), 4.0);
        assert_eq!(speed_step(3.0, false), 2.0);
        let labels: Vec<String> = PLAYBACK_SPEEDS
            .iter()
            .map(|speed| speed_label(*speed))
            .collect();
        assert_eq!(labels, ["0.5×", "1×", "1.5×", "2×", "4×", "8×"]);
    }
}

#[cfg(test)]
#[allow(clippy::indexing_slicing)]
mod clip_cache_tests {
    use disccraft_project::TimelineId;
    use serde_json::json;

    /// M6.1370: the clips of every timeline are kept while the project stays as it is. One timeline's were kept, and
    /// the Project panel, which lists every timeline's length, had the engine measure each one again (reading their
    /// files) on every pass of the window: a project of 200 timelines of 10 clips took a second a pass.
    #[test]
    fn each_timelines_clips_are_measured_once() {
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            eprintln!("ffmpeg not found; skipping");
            return;
        };
        let dir = disccraft_test_support::TempDir::new("clip-cache").unwrap();
        let video = dir.join("clip.m2v");
        let made = std::process::Command::new(&ffmpeg)
            .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"])
            .args(["testsrc2=size=720x480:rate=30000/1001:duration=1"])
            .args(["-c:v", "mpeg2video", "-g", "15", "-f", "mpeg2video"])
            .arg(&video)
            .status();
        assert!(made.unwrap().success());
        let mut window = crate::ui_test::Window::new();
        let asset = window.run("asset.import", json!({ "path": video }))["asset"].clone();
        let mut timelines = Vec::new();
        for _ in 0..2 {
            let made = window.run("timeline.create", json!({ "asset": asset }));
            let id = TimelineId(made["timeline"].as_u64().unwrap());
            let _ = window.run(
                "timeline.appendVideo",
                json!({ "timeline": id.0, "asset": asset }),
            );
            timelines.push(id);
        }
        let measured: Vec<_> = timelines
            .iter()
            .map(|id| window.app.timeline_clips(*id))
            .collect();
        assert!(
            measured.iter().all(|clips| clips.len() == 2),
            "{measured:?}"
        );
        // With the file gone, a timeline measured again has no clips: both are still had, after one another.
        std::fs::rename(&video, dir.join("away.m2v")).unwrap();
        for _ in 0..2 {
            for (id, clips) in timelines.iter().zip(&measured) {
                assert_eq!(&window.app.timeline_clips(*id), clips);
            }
        }
        // M6.1376: an edit of one timeline's clips has that one measured again, and not the other.
        if let Some(edited) = window.app.session.project.timeline_mut(timelines[0]) {
            edited.video_gaps = vec![0, 15];
        }
        window.app.session.changed();
        assert!(window.app.timeline_clips(timelines[0]).is_empty());
        assert_eq!(window.app.timeline_clips(timelines[1]), measured[1]);
        // Nor an edit of what is not a clip's length (the name of a timeline, of an asset).
        for (kind, id) in [
            ("timeline", timelines[1].0),
            ("asset", asset.as_u64().unwrap()),
        ] {
            let renamed = window.app.session.execute(
                "project.rename",
                &json!({ "kind": kind, "id": id, "name": "Renamed" }),
            );
            assert!(renamed.is_ok(), "{renamed:?}");
            assert_eq!(window.app.timeline_clips(timelines[1]), measured[1]);
        }
        // Once an asset changes otherwise, every timeline is measured again.
        if let Some(clip) = window.app.session.project.assets.values_mut().next() {
            clip.pixel_aspect = Some((1, 1));
        }
        window.app.session.changed();
        assert!(window.app.timeline_clips(timelines[1]).is_empty());
    }
}

#[cfg(test)]
#[allow(clippy::indexing_slicing)]
mod gap_tests {
    use crate::app::Selection;
    use disccraft_project::TimelineId;
    use serde_json::json;

    /// M6.1323: the Monitor plays a gap between two clips black for as long as it is, as Encore's does (and the disc), and
    /// then the clip after it; it skipped the gap, and an audio track went on that much behind the picture.
    #[test]
    fn the_monitor_plays_a_gap_black_then_the_next_clip() {
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            eprintln!("ffmpeg not found; skipping");
            return;
        };
        let dir = disccraft_test_support::TempDir::new("monitor-gap").unwrap();
        let video = dir.join("clip.m2v");
        let made = std::process::Command::new(&ffmpeg)
            .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"])
            .args(["testsrc2=size=720x480:rate=30000/1001:duration=1"])
            .args(["-c:v", "mpeg2video", "-g", "15", "-f", "mpeg2video"])
            .arg(&video)
            .status();
        assert!(made.unwrap().success());
        let mut window = crate::ui_test::Window::new();
        let asset = window.run("asset.import", json!({ "path": video }))["asset"].clone();
        let made = window.run("timeline.create", json!({ "asset": asset }));
        let id = TimelineId(made["timeline"].as_u64().unwrap());
        let _ = window.run(
            "timeline.appendVideo",
            json!({ "timeline": id.0, "asset": asset }),
        );
        let _ = window.run(
            "timeline.moveVideo",
            json!({ "timeline": id.0, "clip": 1, "timecode": "00:00:01;15" }),
        );
        window.app.select(Selection::Timeline(id));
        let _ = window.pass(Vec::new());
        let clips = window.app.timeline_clips(id);
        assert_eq!(clips.len(), 2, "{clips:?}");
        let gap = (clips[0].start + clips[0].duration, clips[1].start);
        assert!(gap.1 - gap.0 > 0.4, "{clips:?}");
        let ctx = window.ctx.clone();
        // From the middle of the gap: black up to the next clip.
        window.app.start_playback_at(&ctx, id, gap.0 + 0.1);
        let playback = window.app.playback.as_ref().unwrap();
        assert_eq!(playback.offset, 0.0);
        assert!((playback.clip_end - gap.1).abs() < 1e-9);
        let started = std::time::Instant::now();
        let mut black = 0;
        let fps = 30_000.0 / 1_001.0;
        // `as`: a few seconds.
        let frames = (gap.0 * fps).round() as i64..(gap.1 * fps).round() as i64;
        // Until it gets there (M6.1357, M6.1369: at most `LONGEST_WAIT`, only against a hang; it was ten seconds, which a
        // busy computer could take). M6.1472: a frame of the gap is counted when a poll of it shows one, also the poll that
        // goes on to the next clip (the last frame comes with the end); a busy computer can hold this thread up past the
        // whole gap, and that frame was all it showed.
        while started.elapsed() < disccraft_test_support::LONGEST_WAIT {
            let in_gap = window
                .app
                .playback
                .as_ref()
                .is_some_and(|playback| playback.clip_end <= gap.1 + 1e-9);
            if !in_gap {
                break;
            }
            window.app.poll_playback(&ctx);
            if let Some((_, key, texture)) = &window.app.monitor_frame
                && texture.name() == "monitor_frame"
                && frames.contains(key)
            {
                black += 1;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        // It took the gap's time, and the clip after it plays from its start.
        assert!(started.elapsed().as_secs_f64() >= gap.1 - gap.0 - 0.1 - 0.05);
        assert!(black > 0);
        let playback = window.app.playback.as_ref().unwrap();
        assert!((playback.clip_end - (clips[1].start + clips[1].duration)).abs() < 1e-9);
        assert!((playback.offset - (clips[1].start - clips[1].source)).abs() < 1e-9);
        window.app.stop_playback();
    }

    /// M6.1495: the clip after the one that plays is made ready before the join and plays on from there, also after a gap;
    /// not one that was changed since. M6.1501: so is one from another place of the file that plays. M6.1515: and one that goes on
    /// where that ends, and the gap. Each plays to its last frame, and a playback stopped lets go of what it had ready.
    /// (Before, each file was opened when the clip before it had ended.)
    #[test]
    fn the_next_clip_is_made_ready_before_the_join() {
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            eprintln!("ffmpeg not found; skipping");
            return;
        };
        let dir = disccraft_test_support::TempDir::new("monitor-ready").unwrap();
        let video = |name: &str| {
            let path = dir.join(name);
            let made = std::process::Command::new(&ffmpeg)
                .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"])
                .args(["testsrc2=size=720x480:rate=30000/1001:duration=1"])
                .args(["-c:v", "mpeg2video", "-g", "15", "-f", "mpeg2video"])
                .arg(&path)
                .status();
            assert!(made.unwrap().success());
            path
        };
        let mut window = crate::ui_test::Window::new();
        let import = |window: &mut crate::ui_test::Window, name: &str| {
            window.run("asset.import", json!({ "path": video(name) }))["asset"].clone()
        };
        let (one, two) = (
            import(&mut window, "one.m2v"),
            import(&mut window, "two.m2v"),
        );
        let made = window.run("timeline.create", json!({ "asset": one }));
        let id = TimelineId(made["timeline"].as_u64().unwrap());
        // one, two, two, a gap, one.
        for asset in [&two, &two, &one] {
            let _ = window.run(
                "timeline.appendVideo",
                json!({ "timeline": id.0, "asset": asset }),
            );
        }
        let _ = window.run(
            "timeline.moveVideo",
            json!({ "timeline": id.0, "clip": 3, "timecode": "00:00:03;15" }),
        );
        window.app.select(Selection::Timeline(id));
        let _ = window.settle_media();
        let ctx = window.ctx.clone();
        let fps = 30_000.0 / 1_001.0;
        // `as`: a few seconds.
        let frame = |seconds: f64| (seconds * fps).round() as i64;
        let play = |window: &mut crate::ui_test::Window| {
            window.app.start_playback_at(&ctx, id, 0.0);
            let mut stretches: Vec<(i64, bool, i64)> = Vec::new();
            let mut left = false;
            let started = std::time::Instant::now();
            while let Some(playback) = window.app.playback.as_ref() {
                let (end, was_ready) = (frame(playback.clip_end), playback.was_ready);
                left |= playback.was_left;
                window.app.poll_playback(&ctx);
                let key = window.app.monitor_frame.as_ref().map_or(0, |shown| shown.1);
                match stretches.last_mut() {
                    Some(last) if last.0 == end => last.2 = key,
                    _ => stretches.push((end, was_ready, key)),
                }
                assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
                std::thread::sleep(std::time::Duration::from_millis(3));
            }
            // (The pictures given to egui go with a pass: they would pile up when it is played again.)
            let _ = window.pass(Vec::new());
            (stretches, left)
        };
        let wanted = [
            (30, false, 29),
            (60, true, 59),
            (90, true, 89),
            (105, true, 104),
            (135, true, 134),
        ];
        // (A busy computer can hold this thread up past a whole clip, which then ends before the next is made ready.)
        let as_wanted = |window: &mut crate::ui_test::Window, wanted: &[(i64, bool, i64)]| {
            crate::ui_test::unless_behind(|| {
                let (stretches, left) = play(window);
                let late = stretches.iter().skip(1).any(|(_, was_ready, _)| !was_ready);
                if stretches == wanted {
                    return Ok(());
                }
                Err((format!("{stretches:?}, not {wanted:?}"), left || late))
            });
        };
        as_wanted(&mut window, &wanted);

        // M6.1501: the second clip ends at picture 15 of its file and the third starts there, then three pictures later.
        let tick = window.app.session.project.settings.frame_rate();
        let trim = |window: &mut crate::ui_test::Window, clip: usize, edge: &str, at: i64| {
            let _ = window.run(
                "timeline.trimVideo",
                json!({ "timeline": id.0, "clip": clip, "edge": edge, "time": tick.tick_of(at).0 }),
            );
            // (The third clip right after the second again.)
            let _ = window.run(
                "timeline.moveVideo",
                json!({ "timeline": id.0, "clip": 2, "time": tick.tick_of(45).0 }),
            );
            let _ = window.settle_media();
        };
        trim(&mut window, 1, "out", 45);
        trim(&mut window, 2, "in", 60);
        let on = [
            (30, false, 29),
            (45, true, 44),
            (60, true, 59),
            (105, true, 104),
            (135, true, 134),
        ];
        as_wanted(&mut window, &on);
        trim(&mut window, 2, "in", 48);
        let past = [
            (30, false, 29),
            (45, true, 44),
            (57, true, 56),
            (105, true, 104),
            (135, true, 134),
        ];
        as_wanted(&mut window, &past);

        // What is ready is not played when something else plays there by then: here the quality.
        let until_ready = |window: &mut crate::ui_test::Window| {
            let started = std::time::Instant::now();
            loop {
                window.app.start_playback_at(&ctx, id, 0.0);
                while let Some(playback) = window.app.playback.as_mut()
                    && frame(playback.clip_end) == 30
                {
                    if let Some(Some(ready)) = playback.next.take() {
                        let ended = window.app.playback.take().unwrap();
                        return super::Ended {
                            player: Some(ended.player),
                            out: None,
                            length: 0.0,
                            ready: Some(ready),
                            left: false,
                        };
                    }
                    window.app.poll_playback(&ctx);
                    assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
                    std::thread::sleep(std::time::Duration::from_millis(3));
                }
            }
        };
        let mut ready = until_ready(&mut window);
        let clip = ready.ready.as_mut().unwrap();
        let next = clip.stretch.from;
        clip.stretch.size = (64, 48);
        window.app.start_after(&ctx, id, next, Some(ready));
        assert!(!window.app.playback.as_ref().unwrap().was_ready);
        let ready = until_ready(&mut window);
        window.app.start_after(&ctx, id, next, Some(ready));
        assert!(window.app.playback.as_ref().unwrap().was_ready);
        window.app.stop_playback();
    }

    /// A window with a timeline of four clips of a film, 20 pictures each, with a tone: two that go on, one that leaves two
    /// pictures out, and one after a gap of 10. `None` without ffmpeg.
    fn four_clips_of_a_film(
        dir: &disccraft_test_support::TempDir,
    ) -> Option<(crate::ui_test::Window, TimelineId)> {
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            eprintln!("ffmpeg not found; skipping");
            return None;
        };
        let film = dir.join("film.mpg");
        let made = std::process::Command::new(&ffmpeg)
            .args(["-v", "error", "-nostdin", "-y", "-f", "lavfi", "-i"])
            .args(["testsrc2=size=720x480:rate=30000/1001:duration=4"])
            .args([
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=500:sample_rate=48000:duration=4",
            ])
            .args(["-c:v", "mpeg2video", "-g", "15", "-c:a", "ac3", "-f", "vob"])
            .arg(&film)
            .status();
        assert!(made.unwrap().success());
        let mut window = crate::ui_test::Window::new();
        let film = window.run("asset.import", json!({ "path": film }))["asset"].clone();
        let made = window.run("timeline.create", json!({ "asset": film }));
        let id = TimelineId(made["timeline"].as_u64().unwrap());
        for _ in 0..3 {
            let _ = window.run(
                "timeline.appendVideo",
                json!({ "timeline": id.0, "asset": film }),
            );
        }
        // Pictures 0 to 20 of the film, 20 to 40, 42 to 62, and 70 to 90 (after a gap of 10 with a track).
        let tick = window.app.session.project.settings.frame_rate();
        for (clip, from) in [(3, 70), (2, 42), (1, 20), (0, 0)] {
            let start = window.app.timeline_clips(id)[clip].start;
            let start = (start * 30_000.0 / 1_001.0).round() as i64;
            for (edge, at) in [("out", from + 20), ("in", from)] {
                if (edge, at) != ("in", 0) {
                    let time = tick.tick_of(start + at).0;
                    let _ = window.run(
                        "timeline.trimVideo",
                        json!({ "timeline": id.0, "clip": clip, "edge": edge, "time": time }),
                    );
                }
            }
        }
        for (clip, at) in [(1, 20), (2, 40), (3, 70)] {
            let _ = window.run(
                "timeline.moveVideo",
                json!({ "timeline": id.0, "clip": clip, "time": tick.tick_of(at).0 }),
            );
        }
        window.app.select(Selection::Timeline(id));
        let _ = window.settle_media();
        Some((window, id))
    }

    /// M6.1515: the sound goes on over the joins of a timeline without a break: each clip opened an output of its own, and was
    /// silent up to its first picture. A track (a tone) and the clips' own sound, over clips that go on, that leave pictures
    /// out, and a gap; with the device's own buffer and a big one chosen.
    ///
    /// M6.1643: all of it, from the start of the sound to its end, also with a big buffer (4,096 frames too, and 8,192 of the
    /// clips' own sound), and with no more silence than in the gap: also after a gap and a clip shorter than the output's buffer
    /// and the time it takes to play it (the gap of 10 pictures, a clip of 8). Before, the start of the sound was skipped with
    /// them (4,000 and 8,100 frames); the clip after the gap was heard 2,577 frames late (up to 18,961 on a busy computer), and
    /// 13,235 frames of silence came after the short clip.
    #[test]
    fn the_sound_goes_on_over_the_joins() {
        use crate::audio_out::written;
        let dir = disccraft_test_support::TempDir::new("monitor-joined").unwrap();
        let Some((mut window, id)) = four_clips_of_a_film(&dir) else {
            return;
        };
        let tick = window.app.session.project.settings.frame_rate();
        let ctx = window.ctx.clone();
        // (The film's sound came as a track, and is cut with its clips: in the gap it is silent, for its ten pictures, of 90.
        // Without it, the clips go on one after the other: 80 pictures, or 68 with the third one 8 pictures long.)
        let cases = [
            (true, 0, false),
            (true, 4_096, false),
            (true, 8_192, false),
            (false, 0, false),
            (false, 8_192, false),
            (false, 8_192, true),
        ];
        for (track, buffer, short) in cases {
            let (silent, pictures) = match (track, short) {
                (true, _) => (vec![16_016], 90),
                (false, false) => (Vec::new(), 80),
                (false, true) => (Vec::new(), 68),
            };
            let wanted = (1, silent);
            let tracks = window
                .app
                .session
                .project
                .timeline(id)
                .map(|timeline| timeline.audio.len());
            if !track && tracks != Some(0) {
                let _ = window.run(
                    "timeline.removeAudioTrack",
                    json!({ "timeline": id.0, "track": 0 }),
                );
                let _ = window.run(
                    "timeline.moveVideo",
                    json!({ "timeline": id.0, "clip": 3, "time": tick.tick_of(60).0 }),
                );
                let _ = window.settle_media();
            }
            if short && window.app.timeline_seconds(id) > 2.5 {
                let _ = window.run(
                    "timeline.trimVideo",
                    json!({ "timeline": id.0, "clip": 2, "edge": "out", "time": tick.tick_of(48).0 }),
                );
                let _ = window.run(
                    "timeline.moveVideo",
                    json!({ "timeline": id.0, "clip": 3, "time": tick.tick_of(48).0 }),
                );
                let _ = window.settle_media();
            }
            let whole = pictures * 8_008 / 5;
            // (A busy computer may not have the next clip ready in time.)
            crate::ui_test::unless_behind(|| {
                let device = written::Written {
                    buffer,
                    ..written::Written::default()
                };
                written::open_on(Some(&device));
                window.app.start_playback_at(&ctx, id, 0.0);
                let started = std::time::Instant::now();
                // (M6.1635: and until the output kept for the end of the sound lets go: all of it is heard.)
                while window.app.playback.is_some() || window.app.monitor_heard.is_some() {
                    window.app.poll_playback(&ctx);
                    assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
                    std::thread::sleep(std::time::Duration::from_millis(3));
                }
                written::open_on(None);
                // (The pictures given to egui go with a pass: they would pile up when it is played again.)
                let _ = window.pass(Vec::new());
                let played = device.played.lock().unwrap();
                // (From the first frame heard to the last; the first of the tone is 0, and not counted.)
                let heard = played
                    .samples
                    .iter()
                    .rposition(|sample| sample.abs() >= 1e-5)
                    .map_or(0, |last| last + 1);
                let found = (played.opened, played.silences());
                if found == wanted && heard.abs_diff(whole) <= 2 {
                    return Ok(());
                }
                let found = format!(
                    "{track} {buffer} {short}: {found:?}, {heard} frames heard, not {whole}"
                );
                Err((found, played.behind))
            });
        }
    }

    /// M6.1649: each clip after the first is made ready once, also where the sound of the one before it was not given to follow
    /// the one that played: on a computer without a sound output, and after a gap without sound (the clips' own sound); the
    /// sound after the gap is given to follow on the output there is then, and goes on over the joins after it. M6.1643 let go
    /// of what was made ready after such a clip, and made it ready again at each join: 10 clips made ready for the four clips and
    /// the gap here without an output (instead of 4), and 9 with the gap after the first clip (instead of 4).
    #[test]
    fn a_clip_is_made_ready_once_where_no_sound_was_given() {
        use crate::audio_out::written;
        let dir = disccraft_test_support::TempDir::new("monitor-made-once").unwrap();
        let Some((mut window, id)) = four_clips_of_a_film(&dir) else {
            return;
        };
        let ctx = window.ctx.clone();
        let play = |window: &mut crate::ui_test::Window, device: &written::Written| {
            written::open_on(Some(device));
            super::MADE_READY.with(|made| made.set(0));
            window.app.start_playback_at(&ctx, id, 0.0);
            let started = std::time::Instant::now();
            // (M6.1635: and until the output kept for the end of the sound lets go: all of it is heard.)
            while window.app.playback.is_some() || window.app.monitor_heard.is_some() {
                window.app.poll_playback(&ctx);
                assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
                std::thread::sleep(std::time::Duration::from_millis(3));
            }
            written::open_on(None);
            let _ = window.pass(Vec::new());
            super::MADE_READY.with(std::cell::Cell::get)
        };
        // Without an output: the clips of 20 pictures at 0, 20 and 40, the gap at 60, and the clip at 70.
        let device = written::Written::default();
        device
            .state
            .gone
            .store(true, std::sync::atomic::Ordering::SeqCst);
        let made = play(&mut window, &device);
        assert!(made <= 4, "without an output: {made} made ready, not 4");
        // With the clips' own sound: the clip at 0, a gap of 10 pictures, and the clips at 30, 50 and 70, one after the other.
        let tick = window.app.session.project.settings.frame_rate();
        let _ = window.run(
            "timeline.removeAudioTrack",
            json!({ "timeline": id.0, "track": 0 }),
        );
        for (clip, at) in [(2, 50), (1, 30)] {
            let _ = window.run(
                "timeline.moveVideo",
                json!({ "timeline": id.0, "clip": clip, "time": tick.tick_of(at).0 }),
            );
        }
        let _ = window.settle_media();
        let clips: Vec<_> = window
            .app
            .timeline_clips(id)
            .iter()
            .map(|clip| (clip.start, clip.duration))
            .collect();
        assert_eq!(clips.len(), 4, "{clips:?}");
        crate::ui_test::unless_behind(|| {
            let device = written::Written::default();
            let made = play(&mut window, &device);
            let played = device.played.lock().unwrap();
            // What the second output played (the gap closed the first), from its first sound to its last.
            let second = played.starts.get(1).copied().unwrap_or(usize::MAX);
            let after = played.samples.get(second..).unwrap_or_default();
            let first = after.iter().position(|sample| sample.abs() >= 1e-5);
            let last = after.iter().rposition(|sample| sample.abs() >= 1e-5);
            let heard = first
                .zip(last)
                .map_or(&[][..], |(first, last)| &after[first..=last]);
            // (A wave goes through zero.)
            let mut silences = Vec::new();
            let mut silent = 0;
            for sample in heard {
                if sample.abs() < 1e-5 {
                    silent += 1;
                } else {
                    if silent > 4 {
                        silences.push(silent);
                    }
                    silent = 0;
                }
            }
            // (Three clips of 20 pictures.)
            let found = (made, played.opened, heard.len(), silences);
            if found.0 <= 4 && found.1 == 2 && found.2.abs_diff(96_096) <= 2 && found.3.is_empty() {
                return Ok(());
            }
            Err((
                format!(
                    "{found:?} {clips:?}, not 4 made ready and 96096 frames heard on the second output"
                ),
                played.behind,
            ))
        });
    }

    /// M6.1654: how many clips (and gaps) are made ready ahead of the one that plays.
    fn made_ahead(playback: &super::Playback) -> usize {
        let mut ready = playback.next.as_ref().and_then(Option::as_ref);
        let mut ahead = 0;
        while let Some(clip) = ready {
            ahead += 1;
            ready = clip.then.as_ref().and_then(Option::as_deref);
        }
        ahead
    }

    /// M6.1654: the Monitor makes ready only the next clip (or gap) with the device's own buffer and with 480 frames, as before
    /// M6.1643, also on a timeline of short clips (of 20 pictures and a gap of 10); with 8,192 frames, those after it only as the
    /// output needs them: one more where it is to take the sound after the next before another could be made ready (the gap,
    /// and the clips of 20 pictures), and none for clips of 2 seconds. (That the sound goes on with them:
    /// the_sound_goes_on_over_the_joins.) M6.1643 made ready up to four within READY_AHEAD with any output: here 4 with the
    /// device's own buffer, with 480 frames and with 8,192, and 2 for the clips of 2 seconds.
    ///
    /// M6.1690: a play of the short clips that is not so is played again where the computer was busy while it played. There
    /// the Monitor may make one more ready ahead by design (M6.1654, M6.1674: it allows for what making one ready took, its
    /// pictures coming late, and for an output that says it plays later), or not look in the moment it would have (it makes
    /// one ready only when it looks): 2 made ready with 480 frames where making one ready took 0.67 s, and 1 with 8,192 in
    /// the gate (0.40 s).
    #[test]
    fn the_clips_after_the_next_are_made_ready_only_as_the_output_needs_them() {
        use crate::audio_out::written;
        let dir = disccraft_test_support::TempDir::new("monitor-ready-ahead").unwrap();
        let Some((mut window, id)) = four_clips_of_a_film(&dir) else {
            return;
        };
        let ctx = window.ctx.clone();
        // M6.1690: what the Monitor saw at the looks where only the next one was made ready, and nothing looked at after it (in
        // make_next_ready's terms), for a play that made too few: how many there were, how many where its sound was not given
        // or the output took nothing ahead, the one nearest to making one more ready (where it was, by how much it was not:
        // what was left less what the output takes ahead and what making one ready takes, with the two), and the longest step
        // of the playhead between two looks.
        #[derive(Debug, Default)]
        struct Seen {
            looks: usize,
            not_given: usize,
            no_lead: usize,
            nearest: Option<(f64, f64, f64, f64)>,
            step: f64,
        }
        // How many were made ready ahead at most while it played, and the longest making one ready took at a look (with the
        // longest the window went without looking: what the Monitor allows for, M6.1674). M6.1690: asked at each look, as the
        // Monitor asks it (it was asked at the end, when what it allowed for a while may be gone), and the longest this test
        // went without letting the window look.
        let play = |window: &mut crate::ui_test::Window, id: TimelineId, buffer: u32| {
            let device = written::Written {
                buffer,
                ..written::Written::default()
            };
            written::open_on(Some(&device));
            window.app.start_playback_at(&ctx, id, 0.0);
            let started = std::time::Instant::now();
            let (mut most, mut took, mut held) = (0, 0.0_f64, 0.0_f64);
            let mut looked = std::time::Instant::now();
            let (mut seen, mut at) = (Seen::default(), None::<f64>);
            while window.app.playback.is_some() || window.app.monitor_heard.is_some() {
                held = held.max(looked.elapsed().as_secs_f64());
                looked = std::time::Instant::now();
                window.app.poll_playback(&ctx);
                let prepare = window.app.ready_takes();
                took = took.max(prepare);
                let speed = window.app.playback_speed;
                if let Some(playback) = &window.app.playback {
                    let ahead = made_ahead(playback);
                    most = most.max(ahead);
                    let last = playback.last;
                    seen.step = seen.step.max(at.map_or(0.0, |at| last - at));
                    at = Some(last);
                    // (Not where it was looked at already, when nothing is after it.)
                    if let (1, Some(Some(next))) = (ahead, &playback.next)
                        && next.then.is_none()
                    {
                        seen.looks += 1;
                        let lead = playback
                            .out
                            .as_ref()
                            .map_or(0.0, crate::audio_out::AudioOut::takes_ahead);
                        let short = (next.stretch.clip_end - last) / speed - lead - prepare;
                        if !next.given {
                            seen.not_given += 1;
                        } else if lead <= 0.0 {
                            seen.no_lead += 1;
                        } else if seen.nearest.is_none_or(|(_, before, ..)| short < before) {
                            seen.nearest = Some((last, short, lead, prepare));
                        }
                    }
                }
                assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
                std::thread::sleep(std::time::Duration::from_millis(3));
            }
            written::open_on(None);
            let _ = window.pass(Vec::new());
            (most, took, held, seen)
        };
        let wanted = |buffer: u32, short: bool, most: usize| match (buffer, short) {
            (8_192, true) => most >= 2,
            _ => most == 1,
        };
        // M6.1690: (a quiet computer: each took PREPARE_LEAST, and this test looked every 0.03 s at most.)
        let busy = |took: f64, held: f64| took > super::PREPARE_LEAST + 0.02 || held > 0.05;
        // (The buffer, the clips short, how many were made ready ahead at most, the longest one took, the longest this test
        // went without looking, and what the Monitor saw.)
        let mut found = Vec::new();
        for buffer in [0, 480, 8_192] {
            let started = std::time::Instant::now();
            loop {
                let (most, took, held, seen) = play(&mut window, id, buffer);
                if wanted(buffer, true, most)
                    || !busy(took, held)
                    || started.elapsed() > disccraft_test_support::LONGEST_WAIT
                {
                    found.push((buffer, true, most, took, held, seen));
                    break;
                }
                eprintln!(
                    "played again (busy: {took:.3} s to make one ready, {held:.3} s unlooked): {most} ahead, {buffer} frames"
                );
                eprintln!("  {seen:?}");
            }
        }
        // Clips of 60 pictures: pictures 0 to 60 of the film, 30 to 90, and 60 to 120.
        let asset = window.app.timeline_clips(id)[0].asset;
        let made = window.run("timeline.create", json!({ "asset": asset.0 }));
        let long = TimelineId(made["timeline"].as_u64().unwrap());
        for _ in 0..2 {
            let _ = window.run(
                "timeline.appendVideo",
                json!({ "timeline": long.0, "asset": asset.0 }),
            );
        }
        let tick = window.app.session.project.settings.frame_rate();
        for (clip, from) in [(2, 60), (1, 30), (0, 0)] {
            let start = window.app.timeline_clips(long)[clip].start;
            let start = (start * 30_000.0 / 1_001.0).round() as i64;
            for (edge, at) in [("out", from + 60), ("in", from)] {
                if (edge, at) != ("in", 0) && at < 120 {
                    let time = tick.tick_of(start + at).0;
                    let _ = window.run(
                        "timeline.trimVideo",
                        json!({ "timeline": long.0, "clip": clip, "edge": edge, "time": time }),
                    );
                }
            }
        }
        for (clip, at) in [(1, 60), (2, 120)] {
            let _ = window.run(
                "timeline.moveVideo",
                json!({ "timeline": long.0, "clip": clip, "time": tick.tick_of(at).0 }),
            );
        }
        window.app.select(Selection::Timeline(long));
        let _ = window.settle_media();
        let clips: Vec<_> = window
            .app
            .timeline_clips(long)
            .iter()
            .map(|clip| (clip.start, clip.duration))
            .collect();
        assert!(
            clips.len() == 3 && clips.iter().all(|clip| (1.9..2.1).contains(&clip.1)),
            "{clips:?}"
        );
        // (Again where making one ready took longer than such a clip less what the output takes ahead, or the window went that
        // long without looking: a busy computer.)
        let started = std::time::Instant::now();
        loop {
            let (most, took, held, seen) = play(&mut window, long, 8_192);
            if most == 1 || took <= 1.0 || started.elapsed() > disccraft_test_support::LONGEST_WAIT
            {
                found.push((8_192, false, most, took, held, seen));
                break;
            }
            eprintln!("played again (slow to make clips ready): {most} made ready ahead, {took} s");
        }
        assert!(
            found
                .iter()
                .all(|&(buffer, short, most, ..)| wanted(buffer, short, most)),
            "{found:?}: made ready ahead, not only the next one but for the short clips with 8192 frames"
        );
    }

    /// M6.1682: how long the window went without looking at the Monitor counts in what making a clip ready takes for
    /// READY_AHEAD seconds after it, then no more: a window held up 3 s once (on a busy computer) had it 3 s longer for the
    /// rest of the playback, and the clips after the next made ready ahead as M6.1643, up to four within READY_AHEAD.
    #[test]
    fn a_window_held_up_once_counts_only_for_a_while() {
        let mut window = crate::ui_test::Window::new();
        let app = &mut window.app;
        let now = std::time::Instant::now();
        let ago = |seconds: f64| {
            now.checked_sub(std::time::Duration::from_secs_f64(seconds))
                .unwrap()
        };
        // (Held up 3 s, 1 s and 5 s before it looks again 16 ms after it looked last.)
        let mut found = Vec::new();
        for held_ago in [1.0, 5.0] {
            (app.monitor_look_gap, app.monitor_look_gap_at) = (3.0, Some(ago(held_ago)));
            app.monitor_looked = Some(ago(0.016));
            app.looks_now();
            found.push(app.ready_takes() > 1.0);
        }
        assert_eq!(
            found,
            [true, false],
            "counted 1 s after it, and 5 s after it"
        );
    }

    /// M6.1674: a Monitor whose window was held up once (0.45 s, early in the first clip, as on a busy computer) and is held up
    /// as long again in the clip before the gap, just before the clip after the gap is due to be made ready, has that clip
    /// ready in time with 8,192 frames: the sound goes on after the gap of 10 pictures with no more silence than the gap's. The
    /// window allows for the longest it went without looking. (It made one ready only when it looked within PREPARE_LEAST of
    /// the output taking its sound, which a window held up passes over: it made the clip after the gap ready as the output took
    /// its sound, and the sound after the gap came 2,577 frames late. A busy computer may be late otherwise: played again
    /// then.) M6.1681: only the silences from the gap on count. (Any did: on a busy computer the join before the gap, of the
    /// 40th picture, was late in most plays while the gap was in time, and the test played up to 108 times, 446 s.)
    #[test]
    fn a_monitor_held_up_has_the_clip_after_the_next_ready_in_time() {
        use crate::audio_out::written;
        let dir = disccraft_test_support::TempDir::new("monitor-held-up").unwrap();
        let Some((mut window, id)) = four_clips_of_a_film(&dir) else {
            return;
        };
        let ctx = window.ctx.clone();
        crate::ui_test::unless_behind(|| {
            let device = written::Written {
                buffer: 8_192,
                ..written::Written::default()
            };
            written::open_on(Some(&device));
            window.app.start_playback_at(&ctx, id, 0.0);
            let started = std::time::Instant::now();
            // (Where on the timeline the window is held up: in the first clip, and in the third, before the gap at 2.0 s.)
            let mut held = [0.1, 1.45].into_iter().peekable();
            while window.app.playback.is_some() || window.app.monitor_heard.is_some() {
                window.app.poll_playback(&ctx);
                let at = window
                    .app
                    .playback
                    .as_ref()
                    .map_or(0.0, |playback| playback.last);
                if held.next_if(|from| at >= *from).is_some() {
                    std::thread::sleep(std::time::Duration::from_millis(450));
                }
                assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
                std::thread::sleep(std::time::Duration::from_millis(3));
            }
            written::open_on(None);
            let _ = window.pass(Vec::new());
            let played = device.played.lock().unwrap();
            // (The gap's silence: 16,016 frames after 60 pictures of sound, 96,096 frames, and no other after it. Only from
            // 50 pictures of sound on, M6.1681: a busy computer may be late at a join before, for want of time to make the
            // clip after the join ready, which the_sound_goes_on_over_the_joins looks at. The sound after the gap that comes
            // late may begin with a frame of it: 16,016 and 2,576 frames of silence without the window's longest look counted,
            // in 60 of 166 plays.)
            let silences = played.silences_after_sound();
            let from_the_gap: Vec<usize> = silences
                .iter()
                .filter(|(sound, _)| *sound >= 80_080)
                .map(|(_, silent)| *silent)
                .collect();
            if let [gap] = from_the_gap[..]
                && gap.abs_diff(16_016) <= 480
            {
                return Ok(());
            }
            Err((
                format!("silences after so much sound {silences:?}"),
                played.behind,
            ))
        });
    }

    /// M6.1576: a picture that cannot be made (of a damaged file, say) leaves the one before it up: the Monitor plays on over the
    /// clips to the end of the timeline, with the sound over the joins as without it, and the status bar says why once. (The
    /// playback stopped at it.) Pictures 5 to 16 of the film, in the first clip (so many: a busy computer may leave pictures out,
    /// which are not asked for then).
    #[test]
    fn a_picture_that_cannot_be_made_does_not_stop_the_monitor() {
        use crate::audio_out::written;
        let dir = disccraft_test_support::TempDir::new("monitor-unmade").unwrap();
        let Some((mut window, id)) = four_clips_of_a_film(&dir) else {
            return;
        };
        // (The words of the status bar in English: the passes draw in its language.)
        window.app.language = crate::i18n::Language::En;
        crate::i18n::set_current(crate::i18n::Language::En);
        let ctx = window.ctx.clone();
        let mark = dir.to_string_lossy().into_owned();
        let unmade: Vec<i64> = (5..17).collect();
        disccraft_engine::unmade_pictures_for_tests(&mark, &unmade);
        // (A busy computer may not have the next clip ready in time.)
        crate::ui_test::unless_behind(|| {
            let device = written::Written::default();
            written::open_on(Some(&device));
            window.app.status.clear();
            window.app.monitor_frame = None;
            window.app.start_playback_at(&ctx, id, 0.0);
            let started = std::time::Instant::now();
            // What the status bar said, one after the other, and the pictures shown.
            let (mut said, mut shown) = (Vec::<String>::new(), Vec::new());
            // (M6.1635: and until the output kept for the end of the sound lets go: all of it is heard.)
            while window.app.playback.is_some() || window.app.monitor_heard.is_some() {
                window.app.poll_playback(&ctx);
                let status = &window.app.status;
                if !status.is_empty() && said.last() != Some(status) {
                    said.push(status.clone());
                }
                let now = window.app.monitor_frame.as_ref().map(|shown| shown.1);
                if let Some(now) = now
                    && shown.last() != Some(&now)
                {
                    shown.push(now);
                }
                assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
                std::thread::sleep(std::time::Duration::from_millis(3));
            }
            written::open_on(None);
            let _ = window.pass(Vec::new());
            let played = device.played.lock().unwrap();
            let cannot: Vec<_> = said
                .iter()
                .filter(|status| status.starts_with("Cannot play: "))
                .collect();
            let of_one = |said: &str| {
                unmade
                    .iter()
                    .any(|at| said.contains(&format!("picture {at} ")))
            };
            let right = played.opened == 1
                && played.silences() == [16_016]
                && shown.last() == Some(&89)
                && !shown.iter().any(|at| unmade.contains(at))
                && cannot.len() == 1
                && of_one(cannot[0]);
            if right {
                return Ok(());
            }
            let found = format!(
                "{} {:?}, said {said:?}, shown {shown:?}",
                played.opened,
                played.silences()
            );
            Err((found, played.behind))
        });
        disccraft_engine::unmade_pictures_for_tests(&mark, &[]);
    }

    /// M6.1521: an output that is lost while the Monitor plays, gives way to one of another rate, is gone, or does not open any
    /// more: the pictures play on to the end, and the next clip is heard on what there is then, on one output at a time.
    #[test]
    fn a_lost_output_does_not_stop_the_playback() {
        use crate::audio_out::written;
        use std::sync::atomic::Ordering::SeqCst;
        let dir = disccraft_test_support::TempDir::new("monitor-lost-output").unwrap();
        let Some((mut window, id)) = four_clips_of_a_film(&dir) else {
            return;
        };
        let ctx = window.ctx.clone();
        // What goes wrong at picture 10 (in the first clip), what is right again at 50 (in the third), and the outputs opened
        // and the rate of the last.
        for (wrong, right, wanted) in [
            ("lost", "", (2, 48_000)),
            ("another", "", (2, 44_100)),
            ("lost, another", "", (2, 44_100)),
            ("lost, gone", "", (1, 48_000)),
            ("lost, gone", "back", (2, 48_000)),
            ("lost, shut", "", (1, 48_000)),
            ("lost, shut", "back", (2, 48_000)),
        ] {
            // M6.1568: played again when the playback says that it fell behind (a sound not there in time, or a clip left),
            // as the other playbacks here are: on a busy computer, once, nothing of the last clip was heard, after a pass of
            // 3.08 s. (This thread held up for 3 s between two looks, at picture 45, did not do so: the output came back at
            // 59, and the last clip was heard.)
            crate::ui_test::unless_behind(|| {
                let device = written::Written::default();
                written::open_on(Some(&device));
                let state = std::sync::Arc::clone(&device.state);
                window.app.status.clear();
                window.app.monitor_frame = None;
                window.app.start_playback_at(&ctx, id, 0.0);
                let started = std::time::Instant::now();
                let (mut last, mut heard) = (0, None);
                // (Where this thread made it go wrong, and right again: the picture shown then.)
                let (mut wrong_at, mut right_at) = (None, None);
                // (The longest from one look to the next, and whether a clip was left.)
                let (mut held, mut left, mut looked) = (0.0_f64, false, std::time::Instant::now());
                // (M6.1635: and until the output kept for the end of the sound lets go: all of it is heard.)
                while window.app.playback.is_some() || window.app.monitor_heard.is_some() {
                    held = held.max(looked.elapsed().as_secs_f64());
                    looked = std::time::Instant::now();
                    window.app.poll_playback(&ctx);
                    left |= window
                        .app
                        .playback
                        .as_ref()
                        .is_some_and(|playback| playback.was_left);
                    last = window.app.monitor_frame.as_ref().map_or(0, |shown| shown.1);
                    if last >= 10 && wrong_at.is_none() {
                        wrong_at = Some(last);
                        for what in wrong.split(", ") {
                            match what {
                                "lost" => drop(state.lost.fetch_add(1, SeqCst)),
                                "another" => state.rate.store(44_100, SeqCst),
                                "gone" => state.gone.store(true, SeqCst),
                                _ => state.shut.store(true, SeqCst),
                            }
                        }
                    }
                    if last >= 50 && right_at.is_none() {
                        right_at = Some(last);
                        heard = Some(device.played.lock().unwrap().samples.len());
                        if right == "back" {
                            state.gone.store(false, SeqCst);
                            state.shut.store(false, SeqCst);
                        }
                    }
                    assert!(device.played.lock().unwrap().open <= 1, "{wrong}");
                    assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
                    std::thread::sleep(std::time::Duration::from_millis(3));
                }
                written::open_on(None);
                let played = device.played.lock().unwrap();
                // The last clip is heard, but where there is no output for it.
                let after = &played.samples[heard.unwrap_or(0).min(played.samples.len())..];
                let loud = after.iter().filter(|sample| sample.abs() > 0.01).count();
                // (Four clips and a gap of 10 pictures.)
                let found = (
                    last,
                    (played.opened, played.rate),
                    played.open,
                    loud > 10_000,
                );
                let told = window.app.status.is_empty();
                let quiet = !wrong.contains("gone") && !wrong.contains("shut");
                if found == (89, wanted, 0, wanted.0 == 2) && told == quiet {
                    return Ok(());
                }
                let found = format!(
                    "{wrong} {right}: {found:?}, {loud} loud, status {:?} (fell behind {}, a clip left {left}, the longest \
                     between two looks {held:.2} s, wrong at {wrong_at:?}, right at {right_at:?})",
                    window.app.status, played.behind
                );
                Err((found, played.behind || left))
            });
        }
    }

    /// M6.1521: at a join whose next clip was not made ready (a still picture; another sound chosen meanwhile) the track's sound
    /// does not run on into the next clip, to be heard again with it.
    #[test]
    fn no_sound_is_heard_twice_at_a_join() {
        use crate::audio_out::written;
        let dir = disccraft_test_support::TempDir::new("monitor-heard-twice").unwrap();
        let Some((mut window, id)) = four_clips_of_a_film(&dir) else {
            return;
        };
        let ctx = window.ctx.clone();
        let device = written::Written::default();
        written::open_on(Some(&device));
        window.app.start_playback_at(&ctx, id, 0.0);
        let started = std::time::Instant::now();
        while let Some(playback) = window.app.playback.as_mut() {
            playback.next = Some(None);
            window.app.poll_playback(&ctx);
            assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
            // (Also with the window held up.)
            std::thread::sleep(std::time::Duration::from_millis(200));
        }
        written::open_on(None);
        let played = device.played.lock().unwrap();
        // (A wave goes through zero 1,000 times a second; four clips of 20 pictures.)
        let heard = played.samples.iter().filter(|sample| sample.abs() > 1e-4);
        let (heard, whole) = (heard.count(), 4 * 32_032);
        assert!(heard <= whole, "{heard} of {whole}");
        assert!(heard > whole / 2, "{heard} of {whole}");
    }

    /// M6.1521: the preview plays the clips of a title on one output too.
    #[test]
    fn a_previewed_title_keeps_its_output_over_the_joins() {
        use crate::audio_out::written;
        let dir = disccraft_test_support::TempDir::new("preview-joined").unwrap();
        let Some((mut window, id)) = four_clips_of_a_film(&dir) else {
            return;
        };
        crate::ui_test::unless_behind(|| {
            let device = written::Written::default();
            written::open_on(Some(&device));
            window.app.preview_from(Selection::Timeline(id));
            let started = std::time::Instant::now();
            let (mut at, mut held) = (0.0_f64, 0.0_f64);
            // Up to a place in the last clip (which ends at 3.0: a pass held up may go past that).
            let mut begun = false;
            while at < 2.6 && (!begun || window.app.preview.title.is_some()) {
                begun |= window.app.preview.title.is_some();
                assert!(started.elapsed() < disccraft_test_support::LONGEST_WAIT);
                let pass = std::time::Instant::now();
                let _ = window.pass(Vec::new());
                assert!(device.played.lock().unwrap().open <= 1);
                std::thread::sleep(std::time::Duration::from_millis(3));
                at = window.app.preview_position().unwrap_or(at);
                held = held.max(pass.elapsed().as_secs_f64());
            }
            assert_eq!(device.played.lock().unwrap().opened, 1);
            // Closed with the preview.
            let ctx = window.ctx.clone();
            window.app.close_project_preview_window(&ctx);
            let _ = window.pass(Vec::new());
            written::open_on(None);
            assert_eq!(device.played.lock().unwrap().open, 0);
            if at < 2.6 {
                // (M6.1540: or the pictures were late, and the window was not.)
                let late = device.played.lock().unwrap().behind;
                let found = format!("over at {at}, held {held:.2}, late {late}");
                return Err((found, held > 0.2 || late));
            }
            Ok(())
        });
    }

    /// M6.1335: a sound-only timeline (File ▸ Import ▸ Timeline… of a sound) plays black in the Monitor for as long as its
    /// sound, to the frame, and its Set Poster Frame is grey; it was a timeline that did not play.
    #[test]
    fn a_sound_only_timeline_plays_black_to_its_end() {
        let dir = disccraft_test_support::TempDir::new("monitor-sound-only").unwrap();
        let wav = dir.join("song.wav");
        // 0.52 seconds of mono silence at 48 kHz: 15.58 frames of NTSC, so 15 whole ones.
        let samples: u32 = 24_960;
        let mut bytes = b"RIFF".to_vec();
        bytes.extend((36 + samples * 2).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16_u32.to_le_bytes());
        bytes.extend([1, 0, 1, 0]);
        bytes.extend(48_000_u32.to_le_bytes());
        bytes.extend(96_000_u32.to_le_bytes());
        bytes.extend([2, 0, 16, 0]);
        bytes.extend(b"data");
        bytes.extend((samples * 2).to_le_bytes());
        bytes.resize(bytes.len() + (samples * 2) as usize, 0);
        std::fs::write(&wav, bytes).unwrap();
        let mut window = crate::ui_test::Window::new();
        let made = window.run("timeline.import", json!({ "paths": [wav] }));
        let id = TimelineId(made["timelines"][0].as_u64().unwrap());
        window.app.select(Selection::Timeline(id));
        window
            .app
            .show_panel(crate::workspace::Panel::TimelineViewer);
        let _ = window.settle_media();
        let fps = 30_000.0 / 1_001.0;
        let seconds = window.app.timeline_seconds(id);
        assert!((seconds - 15.0 / fps).abs() < 1e-9, "{seconds}");
        assert_eq!(window.app.playhead_in_gap, Some(id), "no frame to take");
        let ctx = window.ctx.clone();
        window.app.start_playback_at(&ctx, id, 0.0);
        let playback = window.app.playback.as_ref().unwrap();
        assert!((playback.clip_end - seconds).abs() < 1e-9);
        let started = std::time::Instant::now();
        let mut black = 0;
        // Until it gets there (M6.1357, M6.1369: at most `LONGEST_WAIT`, only against a hang; it was ten seconds, which a
        // busy computer could take). M6.1472: a frame is counted before the end is: the last one comes with it, and a busy
        // computer can hold this thread up past the whole playback.
        while started.elapsed() < disccraft_test_support::LONGEST_WAIT {
            window.app.poll_playback(&ctx);
            if let Some((_, _, texture)) = &window.app.monitor_frame
                && texture.name() == "monitor_frame"
            {
                black += 1;
            }
            if window.app.playback.is_none() {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(window.app.playback.is_none(), "it ends");
        assert!(started.elapsed().as_secs_f64() >= seconds - 0.1);
        assert!(black > 0);
    }

    /// M6.1344: a timeline whose sound goes on past its video is as long as the sound's frames (M6.1661: as Encore
    /// counts them), as in Encore CS6: the Monitor shows black after the video and Set Poster Frame is grey there, a
    /// chapter goes on any frame of it, and the playback goes on from the video's end over black to the sound's.
    /// M6.1348: a chapter left past the sound by its trim makes the timeline go on in black to 12 frames after it,
    /// where Add Chapter Point is grey.
    /// M6.1749: Add Chapter Point is grey on the first 0.4 s of a timeline and the last 0.4 s and less, as Encore CS6's in
    /// a DVD's and a Blu-ray Disc's (docs/encore-behavior.md 9.162): 12 frames of NTSC and 11 before the end, 10 of PAL
    /// and 10 before the end. (It was grey only on the first frame and the end.)
    #[test]
    fn add_chapter_point_keeps_off_the_start_and_the_end() {
        let ntsc = 30_000.0 / 1_001.0;
        let fits = |frame: f64, end: f64, fps: f64| {
            (
                super::chapter_clear_of_ends(frame / fps, None, fps),
                super::chapter_clear_of_ends(frame / fps, Some(end / fps), fps),
            )
        };
        // A timeline of 9 s of NTSC (270 frames).
        assert_eq!(fits(11.0, 270.0, ntsc), (false, false));
        assert_eq!(fits(12.0, 270.0, ntsc), (true, true));
        assert_eq!(fits(258.0, 270.0, ntsc), (true, true));
        assert_eq!(fits(259.0, 270.0, ntsc), (true, false));
        assert_eq!(fits(270.0, 270.0, ntsc), (true, false));
        // Of 8 s of PAL (200 frames).
        assert_eq!(fits(9.0, 200.0, 25.0), (false, false));
        assert_eq!(fits(10.0, 200.0, 25.0), (true, true));
        assert_eq!(fits(189.0, 200.0, 25.0), (true, true));
        assert_eq!(fits(190.0, 200.0, 25.0), (true, false));
    }

    #[test]
    fn sound_past_the_video_plays_black_after_it() {
        let dir = disccraft_test_support::TempDir::new("monitor-sound-past-video").unwrap();
        let video = dir.join("film.m2v");
        crate::evening_tests::video(&video, 1);
        let wav = dir.join("song.wav");
        // 2 seconds of mono silence at 48 kHz: 59.94 frames of NTSC, 60 as Encore counts them (M6.1661; 59 whole ones
        // before).
        let samples: u32 = 96_000;
        let mut bytes = b"RIFF".to_vec();
        bytes.extend((36 + samples * 2).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16_u32.to_le_bytes());
        bytes.extend([1, 0, 1, 0]);
        bytes.extend(48_000_u32.to_le_bytes());
        bytes.extend(96_000_u32.to_le_bytes());
        bytes.extend([2, 0, 16, 0]);
        bytes.extend(b"data");
        bytes.extend((samples * 2).to_le_bytes());
        bytes.resize(bytes.len() + (samples * 2) as usize, 0);
        std::fs::write(&wav, bytes).unwrap();
        let mut window = crate::ui_test::Window::new();
        let film = window.run("asset.import", json!({ "path": video }))["asset"].clone();
        let made = window.run("timeline.create", json!({ "asset": film }));
        let id = TimelineId(made["timeline"].as_u64().unwrap());
        let song = window.run("asset.import", json!({ "path": wav }))["asset"].clone();
        let _ = window.run(
            "timeline.addAudioTrack",
            json!({ "timeline": id.0, "asset": song }),
        );
        window.app.select(Selection::Timeline(id));
        window
            .app
            .show_panel(crate::workspace::Panel::TimelineViewer);
        let _ = window.settle_media();
        let fps = 30_000.0 / 1_001.0;
        let seconds = window.app.timeline_seconds(id);
        assert!((seconds - 60.0 / fps).abs() < 1e-9, "{seconds}");
        let ctx = window.ctx.clone();
        // On the video, a picture to take; after it, black.
        crate::timeline_view::set_playhead_seconds(&ctx, id, 0.5);
        let _ = window.settle();
        assert_eq!(window.app.playhead_in_gap, None);
        crate::timeline_view::set_playhead_seconds(&ctx, id, 45.0 / fps);
        let _ = window.settle();
        assert_eq!(window.app.playhead_in_gap, Some(id), "no frame to take");
        let clips = window.app.timeline_clips(id);
        assert_eq!(
            window.app.black_until(id, &clips, 45.0 / fps),
            Some(seconds)
        );
        // A chapter on any frame after the video, none past the sound.
        let rate = window.app.session.project.settings.frame_rate();
        let added = window.run(
            "timeline.addChapter",
            json!({ "timeline": id.0, "time": rate.tick_of(47).0 }),
        );
        assert_eq!(added["time"].as_i64(), Some(rate.tick_of(47).0));
        // From the video's end: black up to the sound's.
        window.app.start_playback_at(&ctx, id, 30.0 / fps);
        let playback = window.app.playback.as_ref().unwrap();
        assert!((playback.clip_end - seconds).abs() < 1e-9);
        window.app.stop_playback();
        // (M6.1749: 12 frames or more before the end.)
        assert!(window.app.chapter_fits(id, 48.0 / fps));
        // M6.1348: the sound trimmed to frame 40, the chapter at 47 stays past its end, as in Encore CS6; the timeline
        // goes on in black to 12 frames after it (the disc's title), where no chapter point can be added.
        let _ = window.run(
            "timeline.trimAudio",
            json!({ "timeline": id.0, "track": 0, "edge": "out", "time": rate.tick_of(40).0 }),
        );
        let _ = window.settle();
        let seconds = window.app.timeline_seconds(id);
        assert!((seconds - 59.0 / fps).abs() < 1e-9, "{seconds}");
        let clips = window.app.timeline_clips(id);
        assert_eq!(
            window.app.black_until(id, &clips, 50.0 / fps),
            Some(seconds)
        );
        assert!(window.app.chapter_fits(id, 28.0 / fps));
        // (M6.1749: not on the last 11 frames, M6.1743: nor on the end, frame 40.)
        assert!(!window.app.chapter_fits(id, 29.0 / fps));
        assert!(!window.app.chapter_fits(id, 40.0 / fps));
        assert!(!window.app.chapter_fits(id, 50.0 / fps));
        crate::timeline_view::set_playhead_seconds(&ctx, id, 50.0 / fps);
        let _ = window.settle();
        assert_eq!(window.app.no_chapter_at_playhead, Some(id));
        crate::timeline_view::set_playhead_seconds(&ctx, id, 25.0 / fps);
        let _ = window.settle();
        assert_eq!(window.app.no_chapter_at_playhead, None);
        // Without the chapter, the timeline ends with the sound.
        let _ = window.run(
            "timeline.removeChapter",
            json!({ "timeline": id.0, "chapter": 1 }),
        );
        let seconds = window.app.timeline_seconds(id);
        assert!((seconds - 40.0 / fps).abs() < 1e-9, "{seconds}");
    }

    /// M6.1427: played to its end, Play plays the timeline again from the start. It played its last frame again and
    /// stopped when that frame's time came out a little under the end less a frame (here 15 frames; a slideshow of 12
    /// seconds too).
    #[test]
    fn a_timeline_played_to_its_end_plays_again_from_the_start() {
        let dir = disccraft_test_support::TempDir::new("monitor-again").unwrap();
        let wav = dir.join("song.wav");
        // 0.52 seconds of mono silence at 48 kHz: 15 whole frames of NTSC.
        let samples: u32 = 24_960;
        let mut bytes = b"RIFF".to_vec();
        bytes.extend((36 + samples * 2).to_le_bytes());
        bytes.extend(b"WAVEfmt ");
        bytes.extend(16_u32.to_le_bytes());
        bytes.extend([1, 0, 1, 0]);
        bytes.extend(48_000_u32.to_le_bytes());
        bytes.extend(96_000_u32.to_le_bytes());
        bytes.extend([2, 0, 16, 0]);
        bytes.extend(b"data");
        bytes.extend((samples * 2).to_le_bytes());
        bytes.resize(bytes.len() + (samples * 2) as usize, 0);
        std::fs::write(&wav, bytes).unwrap();
        let mut window = crate::ui_test::Window::new();
        let made = window.run("timeline.import", json!({ "paths": [wav] }));
        let id = TimelineId(made["timelines"][0].as_u64().unwrap());
        window.app.select(Selection::Timeline(id));
        window
            .app
            .show_panel(crate::workspace::Panel::TimelineViewer);
        let _ = window.settle_media();
        let seconds = window.app.timeline_seconds(id);
        let ctx = window.ctx.clone();
        window.app.toggle_playback(&ctx);
        assert!(window.app.is_playing());
        let started = std::time::Instant::now();
        while window.app.is_playing() && started.elapsed() < disccraft_test_support::LONGEST_WAIT {
            window.app.poll_playback(&ctx);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        let end = crate::timeline_view::playhead_seconds(&ctx, id);
        assert!(end > seconds - 0.1, "{end} of {seconds}");
        window.app.toggle_playback(&ctx);
        assert!(window.app.is_playing());
        let again = crate::timeline_view::playhead_seconds(&ctx, id);
        assert!(again.abs() < 1e-9, "{end} -> {again}");
        window.app.stop_playback();
    }

    /// M6.1437: a timeline that plays, as in Encore's Monitor: moved, it plays on from there (once the button is let go, and
    /// M6.1677: once the playhead stays put a moment with the button held: it waited for the button), and so it does when a
    /// clip is trimmed; a chapter leaves it alone, and a clip added or taken away stops it. An empty one plays one frame.
    /// It stopped when it was moved and went on when it was edited.
    #[test]
    fn a_timeline_moved_or_edited_while_it_plays() {
        let dir = disccraft_test_support::TempDir::new("monitor-edited").unwrap();
        let wav = |name: &str| {
            let path = dir.join(name);
            // A minute of 8 kHz mono silence.
            let mut bytes = b"RIFF".to_vec();
            bytes.extend((36 + 960_000_u32).to_le_bytes());
            bytes.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
            bytes.extend(8_000_u32.to_le_bytes());
            bytes.extend(16_000_u32.to_le_bytes());
            bytes.extend(b"\x02\0\x10\0data");
            bytes.extend(960_000_u32.to_le_bytes());
            bytes.resize(44 + 960_000, 0);
            std::fs::write(&path, bytes).unwrap();
            path
        };
        let mut window = crate::ui_test::Window::new();
        let made = window.run("timeline.import", json!({ "paths": [wav("one.wav")] }));
        let id = TimelineId(made["timelines"][0].as_u64().unwrap());
        window.app.select(Selection::Timeline(id));
        window
            .app
            .show_panel(crate::workspace::Panel::TimelineViewer);
        let _ = window.settle_media();
        let ctx = window.ctx.clone();
        let at = |ctx: &egui::Context| crate::timeline_view::playhead_seconds(ctx, id);
        window.app.toggle_playback(&ctx);
        let _ = window.pass(Vec::new());
        // Moved with the button held: it waits, and plays from there once the playhead stays put (a pass is a quarter of a
        // second) or the button is let go.
        let button = |pressed| egui::Event::PointerButton {
            pos: egui::pos2(2.0, 2.0),
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        let _ = window.pass(vec![
            egui::Event::PointerMoved(egui::pos2(2.0, 2.0)),
            button(true),
        ]);
        crate::timeline_view::set_playhead_seconds(&ctx, id, 30.0);
        let _ = window.pass(Vec::new());
        assert!(window.app.playback.is_none() && window.app.is_playing());
        crate::timeline_view::set_playhead_seconds(&ctx, id, 31.0);
        let _ = window.pass(Vec::new());
        assert!(window.app.playback.is_none(), "moved again: it waits");
        let _ = window.pass(Vec::new());
        assert!(window.app.playback.is_some(), "held still: it plays on");
        assert!(at(&ctx) >= 31.0, "{}", at(&ctx));
        let _ = window.pass(vec![button(false)]);
        assert!(window.app.playback.is_some());
        // (In the frame 31 s is in: it shows that frame's start once it plays.)
        assert!(at(&ctx) >= 31.0 - 1001.0 / 30_000.0, "{}", at(&ctx));
        // Moved again and let go at once: it plays on from there.
        let _ = window.pass(vec![button(true)]);
        crate::timeline_view::set_playhead_seconds(&ctx, id, 30.0);
        let _ = window.pass(vec![button(false)]);
        assert!(window.app.playback.is_some());
        assert!((30.0..31.0).contains(&at(&ctx)), "{}", at(&ctx));
        // A chapter: the same playback.
        let began = window.app.playback.as_ref().unwrap().last;
        let _ = window.run(
            "timeline.addChapter",
            json!({ "timeline": id.0, "time": 10 * 254_016_000_000_i64 }),
        );
        let _ = window.pass(Vec::new());
        assert!(window.app.playback.as_ref().unwrap().last > began - 0.1);
        // Trimmed to 40 seconds: it goes on, to the new end.
        let _ = window.run(
            "timeline.trimAudio",
            json!({ "timeline": id.0, "track": 0, "edge": "out", "time": 40 * 254_016_000_000_i64 }),
        );
        let _ = window.pass(Vec::new());
        let playback = window.app.playback.as_ref().unwrap();
        let end = playback.clip_end;
        assert!(end < 45.0, "{end}");
        // Past the end: it stops there.
        crate::timeline_view::set_playhead_seconds(&ctx, id, end);
        let _ = window.pass(Vec::new());
        assert!(!window.app.is_playing());
        // Another sound, then without the sounds. (From a frame's start: it shows the frame a time is in, and a busy computer
        // can stop it before the next one, M6.1472.)
        let from = 150.0 * 1001.0 / 30_000.0;
        crate::timeline_view::set_playhead_seconds(&ctx, id, from);
        let began = std::time::Instant::now();
        window.app.toggle_playback(&ctx);
        let two = window.run("asset.import", json!({ "path": wav("two.wav") }))["asset"].clone();
        let _ = window.pass(Vec::new());
        assert!(window.app.is_playing(), "an asset is no edit of it");
        let _ = window.run(
            "timeline.addAudioTrack",
            json!({ "timeline": id.0, "asset": two }),
        );
        let _ = window.pass(Vec::new());
        assert!(!window.app.is_playing());
        // M6.1738: where it was then, as far on from where it began as the time since at the most (it was to be under 10 s,
        // whatever the time).
        let (here, since) = (at(&ctx), began.elapsed().as_secs_f64());
        assert!(
            here >= 5.0 && here < from + since + 0.1,
            "{here}, {since:.3} s after it began at {from}"
        );
        for _ in 0..2 {
            let _ = window.run(
                "timeline.removeAudioTrack",
                json!({ "timeline": id.0, "track": 0 }),
            );
        }
        let _ = window.pass(Vec::new());
        window.app.toggle_playback(&ctx);
        let _ = window.pass(Vec::new());
        assert!(!window.app.is_playing());
        assert!((at(&ctx) - 1001.0 / 30_000.0).abs() < 1e-6, "{}", at(&ctx));
    }

    /// M6.1677, as in Encore CS6's Monitor (docs/encore-behavior.md 9.155): a sound added to a slideshow that plays, or
    /// taken away, leaves it playing: it plays on from the playhead with the sounds it has then (to its end then: Encore's
    /// stopped at the end it had, with Pause still showing). It stopped. A slide added still stops it (9.105).
    #[test]
    fn a_slideshows_sound_added_or_taken_away_while_it_plays_plays_on() {
        let dir = disccraft_test_support::TempDir::new("monitor-show-sound").unwrap();
        let picture = dir.join("still.png");
        std::fs::write(
            &picture,
            disccraft_test_support::pictures::stored_png(64, 48, [90, 120, 150]),
        )
        .unwrap();
        // Half a minute of 8 kHz mono silence.
        let sound = dir.join("sound.wav");
        let mut bytes = b"RIFF".to_vec();
        bytes.extend((36 + 480_000_u32).to_le_bytes());
        bytes.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
        bytes.extend(8_000_u32.to_le_bytes());
        bytes.extend(16_000_u32.to_le_bytes());
        bytes.extend(b"\x02\0\x10\0data");
        bytes.extend(480_000_u32.to_le_bytes());
        bytes.resize(44 + 480_000, 0);
        std::fs::write(&sound, bytes).unwrap();
        let mut window = crate::ui_test::Window::new();
        let still = window.run("asset.import", json!({ "path": picture }))["asset"].clone();
        let sound = window.run("asset.import", json!({ "path": sound }))["asset"].clone();
        let _ = window.run("slideshow.create", json!({ "name": "Show" }));
        let id = *window.app.session.project.slideshows.keys().next().unwrap();
        let show = id;
        for _ in 0..2 {
            let _ = window.run(
                "slideshow.addSlide",
                json!({ "slideshow": show, "asset": still }),
            );
        }
        window.app.select(Selection::Slideshow(id));
        window
            .app
            .show_panel(crate::workspace::Panel::SlideshowViewer);
        let _ = window.settle_media();
        let ctx = window.ctx.clone();
        window.app.toggle_playback(&ctx);
        let _ = window.pass(Vec::new());
        assert!(window.app.playback.is_some());
        let _ = window.run(
            "slideshow.addAudioClip",
            json!({ "slideshow": show, "asset": sound }),
        );
        let _ = window.pass(Vec::new());
        assert!(window.app.playback.is_some(), "a sound added");
        let _ = window.run(
            "slideshow.removeAudioClip",
            json!({ "slideshow": show, "index": 0 }),
        );
        let _ = window.pass(Vec::new());
        assert!(window.app.playback.is_some(), "a sound taken away");
        let _ = window.run(
            "slideshow.addSlide",
            json!({ "slideshow": show, "asset": still }),
        );
        let _ = window.pass(Vec::new());
        assert!(!window.app.is_playing(), "a slide added");
    }
}

#[cfg(test)]
#[path = "trimmed_play_tests.rs"]
mod trimmed_play_tests;

#[cfg(test)]
#[path = "preview_joins_tests.rs"]
mod preview_joins_tests;
