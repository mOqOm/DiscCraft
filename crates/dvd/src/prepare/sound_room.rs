//! M6.1246: the timelines of a DVD whose sound leaves the video converted beside it too little of what the disc carries.
//! The bit rate budget of the build refuses them ([`max_bitrate_for_audio_bitrate`]) before anything is converted; Project
//! Check says so first, with what each audio track takes (two 5.1 PCM tracks beside converted video said only "too many
//! audio tracks for the DVD mux rate", in English, as a disc whose size cannot be estimated).

use disccraft_project::{DiscKind, Project, TimelineId};
use std::path::Path;

use super::{
    DvdError, MAX_LPCM_AUDIO_BITRATE, OneLook, ProjectLook, Scan, budget_probe,
    max_bitrate_for_audio_bitrate, scan_timeline, track_sound, with_clip_sounds,
};

/// The words of the budget's refusal of such sound (the build's, which the estimate of the disc's size meets too).
pub(super) const REFUSAL: &str = "too many audio tracks for the DVD mux rate";

/// A timeline of a DVD whose sound leaves the video that is converted beside it too little.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TooMuchSound {
    /// The timeline.
    pub timeline: TimelineId,
    /// What its sound takes while it plays, bits a second: what the build's budget counts.
    pub sound: u32,
    /// What each of its audio tracks takes, bits a second, by the track's number (from 1); none when it plays its video's
    /// own sound.
    pub tracks: Vec<(usize, u32)>,
}

impl TooMuchSound {
    /// The least sound, bits a second, beside which a DVD has no room for video that is converted (five stereo PCM
    /// tracks): what [`max_bitrate_for_audio_bitrate`] refuses.
    pub const LIMIT: u32 = MAX_LPCM_AUDIO_BITRATE;

    /// What is wrong with it, to follow the timeline ("timeline 3 …").
    #[must_use]
    pub fn problem(&self) -> String {
        // (The window's own words are made of this text's numbers: `ui-egui`'s check window.)
        let tracks: Vec<String> = self
            .tracks
            .iter()
            .map(|(number, rate)| format!("audio track {number}: {rate}"))
            .collect();
        let tracks = if tracks.is_empty() {
            "its video's own".to_owned()
        } else {
            tracks.join(", ")
        };
        format!(
            "has sound of {} bits per second ({tracks}), and a DVD has room for less than {} beside video that is \
             converted: use Dolby Digital in place of PCM, or fewer audio tracks, or PCM of fewer channels",
            self.sound,
            Self::LIMIT
        )
    }
}

/// The timelines of a DVD whose sound the build refuses beside the video it converts: what its bit rate budget counts of
/// each (the clips' own sounds, the videos of parental chapters), and only where some video is converted. A timeline whose
/// files cannot be read is left out (its own problem is told).
#[must_use]
pub fn too_much_sound(project: &Project) -> Vec<TooMuchSound> {
    too_much_sound_with(project, &budget_probe)
}

/// [`too_much_sound`] with the media durations from `probe`.
fn too_much_sound_with(
    project: &Project,
    probe: &dyn Fn(&Path) -> Result<f64, DvdError>,
) -> Vec<TooMuchSound> {
    if project.settings.kind != DiscKind::Dvd {
        return Vec::new();
    }
    let _look = OneLook::new();
    // (With the clips' own sounds, which the build joins.)
    let built = &with_clip_sounds(project);
    let _same = ProjectLook::new(built);
    let found = built.timelines.values().filter_map(|timeline| {
        let mut scan = Scan::default();
        scan_timeline(built, timeline, probe, &mut scan).ok()?;
        let refused = scan.transcode_count > 0
            && max_bitrate_for_audio_bitrate(scan.largest_audio_bitrate, DiscKind::Dvd).is_err();
        if !refused {
            return None;
        }
        // The user's own tracks (a title of several clips without any plays their sounds).
        let own = project.timelines.get(&timeline.id).unwrap_or(timeline);
        let tracks = own.audio.iter().enumerate().filter_map(|(index, track)| {
            // (At its own rate, however long it plays.)
            let sound = track_sound(project, track, f64::INFINITY).ok()?;
            Some((index + 1, sound.playing))
        });
        Some(TooMuchSound {
            timeline: timeline.id,
            sound: scan.largest_audio_bitrate,
            tracks: tracks.collect(),
        })
    });
    found.collect()
}

/// Whether `err` is the build's refusal of sound that leaves converted video too little room on a DVD, which
/// [`too_much_sound`] tells by timeline.
#[must_use]
pub fn is_too_much_sound(err: &DvdError) -> bool {
    matches!(err, DvdError::Invalid(message) if message.starts_with(REFUSAL))
}

#[cfg(test)]
mod tests {
    use super::{TooMuchSound, is_too_much_sound, too_much_sound_with};
    use crate::prepare::max_bitrate_for_audio_bitrate;
    use disccraft_project::{
        AudioTrack, ClipTrim, DiscKind, Project, TranscodeAudio, VideoStandard,
    };
    use std::path::{Path, PathBuf};

    /// A RIFF WAVE file of a tenth of a second of silence: integer PCM of `channels`, `rate` Hz and `bits` bits.
    fn wav(dir: &Path, channels: u16, rate: u32, bits: u16) -> PathBuf {
        let block = channels * bits / 8;
        let bytes = rate / 10 * u32::from(block);
        let mut out = [b"RIFF", &[0xFF; 4][..], b"WAVEfmt ", &[16, 0, 0, 0, 1, 0]].concat();
        out.extend(channels.to_le_bytes());
        out.extend(rate.to_le_bytes());
        out.extend((rate * u32::from(block)).to_le_bytes());
        out.extend([block, bits].map(u16::to_le_bytes).as_flattened());
        out.extend([b"data", &bytes.to_le_bytes()[..]].concat());
        out.resize(out.len() + bytes as usize, 0);
        let path = dir.join(format!("{channels}-{rate}-{bits}.wav"));
        std::fs::write(&path, out).unwrap();
        path
    }

    /// A DVD project whose one timeline plays `video` (one that is converted, unless it is a DVD's MPEG-2) with the
    /// files of `tracks` as its audio tracks.
    fn project_of(video: &Path, tracks: &[&PathBuf]) -> Project {
        let mut project = Project::default();
        project.settings.kind = DiscKind::Dvd;
        let video = project.add_asset(video).unwrap();
        let title = project.add_timeline(video, None).unwrap();
        for path in tracks {
            let sound = project.add_asset(path).unwrap();
            let track = AudioTrack::of(sound);
            project.timelines.get_mut(&title).unwrap().audio.push(track);
        }
        project
    }

    /// What is found of `project`, whose videos are a minute long: the sound and the tracks' rates of each timeline.
    fn found(project: &Project) -> Vec<(u32, Vec<(usize, u32)>)> {
        let found = found_of(project).into_iter();
        found.map(|found| (found.sound, found.tracks)).collect()
    }

    fn found_of(project: &Project) -> Vec<TooMuchSound> {
        too_much_sound_with(project, &|_| Ok(60.0))
    }

    /// The limit is where the budget starts refusing, and the refusal is known by its words.
    #[test]
    fn the_limit_is_the_budgets() {
        let limit = TooMuchSound::LIMIT;
        assert!(max_bitrate_for_audio_bitrate(limit - 1, DiscKind::Dvd).is_ok());
        let refused = max_bitrate_for_audio_bitrate(limit, DiscKind::Dvd).unwrap_err();
        assert!(is_too_much_sound(&refused), "{refused}");
        for more in [limit + 1, 9_216_000, 9_800_001, u32::MAX] {
            let refused = max_bitrate_for_audio_bitrate(more, DiscKind::Dvd).unwrap_err();
            assert!(is_too_much_sound(&refused), "{more}: {refused}");
        }
        let other = crate::DvdError::Invalid("the disc capacity overflow".to_owned());
        assert!(!is_too_much_sound(&other));
    }

    /// Two 5.1 PCM tracks beside converted video (the random disc's) are found, with each track's rate; one is not, nor
    /// two of stereo. Six stereo ones are, and five (the limit itself), but not four with one of Dolby Digital's 5.1.
    #[test]
    fn pcm_tracks_beside_converted_video_are_found_up_to_the_limit() {
        let dir = disccraft_test_support::TempDir::new("too-much-sound").unwrap();
        // (Not a DVD's MPEG-2: converted. Its length is not read for the sound's rate.)
        let video = dir.join("movie.mp4");
        std::fs::write(&video, b"").unwrap();
        let five_one = wav(&dir, 6, 48_000, 16);
        let stereo = wav(&dir, 2, 48_000, 16);
        let one = project_of(&video, &[&five_one]);
        assert_eq!(found(&one), []);
        let two = project_of(&video, &[&five_one, &five_one]);
        let rates = vec![(1, 4_608_000), (2, 4_608_000)];
        assert_eq!(found(&two), [(9_216_000, rates.clone())]);
        let message = found_of(&two)[0].problem();
        assert_eq!(
            message,
            "has sound of 9216000 bits per second (audio track 1: 4608000, audio track 2: 4608000), and a DVD has room \
             for less than 7680000 beside video that is converted: use Dolby Digital in place of PCM, or fewer audio \
             tracks, or PCM of fewer channels"
        );
        let four = project_of(&video, &[&stereo; 4]);
        assert_eq!(found(&four), []);
        let five = project_of(&video, &[&stereo; 5]);
        assert_eq!(found(&five).first().map(|found| found.0), Some(7_680_000));
        assert_eq!(found(&five)[0].1.len(), 5);
        let two_stereo = project_of(&video, &[&stereo; 2]);
        assert_eq!(found(&two_stereo), []);
        // As the random disc had it: the clip trimmed, and after black (its video is converted with the clips beside it).
        let mut cut = two.clone();
        for timeline in cut.timelines.values_mut() {
            timeline.video_gaps = vec![163];
            timeline.video_trims = vec![ClipTrim {
                start: 153,
                end: None,
            }];
        }
        assert_eq!(found(&cut), [(9_216_000, rates)]);
        // A Blu-ray carries it.
        let mut blu_ray = two.clone();
        blu_ray.settings.kind = DiscKind::BluRay;
        assert_eq!(found(&blu_ray), []);
    }

    /// The sample rates and word lengths a DVD keeps as PCM count at their own rates: 96 kHz 24-bit stereo (4.608 Mbit/s)
    /// twice is too much, a 24-bit 48 kHz stereo (2.304) beside 5.1 at 16 bits (4.608) is not (6.912), beside two more
    /// stereo tracks at 16 bits it is. Sound that is converted (44.1 kHz) counts as Dolby Digital, unless its asset asks for
    /// PCM.
    #[test]
    fn the_rates_of_the_pcm_a_dvd_keeps_are_counted() {
        let dir = disccraft_test_support::TempDir::new("too-much-sound-rates").unwrap();
        let video = dir.join("movie.mp4");
        std::fs::write(&video, b"").unwrap();
        let high = wav(&dir, 2, 96_000, 24);
        let deep = wav(&dir, 2, 48_000, 24);
        let five_one = wav(&dir, 6, 48_000, 16);
        let stereo = wav(&dir, 2, 48_000, 16);
        let cd = wav(&dir, 6, 44_100, 16);
        let found_of = |tracks: &[&PathBuf]| found(&project_of(&video, tracks));
        assert_eq!(found_of(&[&high, &high])[0].0, 9_216_000);
        assert_eq!(found_of(&[&deep, &five_one]), []);
        assert_eq!(
            found_of(&[&deep, &five_one, &stereo, &stereo])[0].0,
            9_984_000
        );
        // 44.1 kHz 5.1 is made Dolby Digital (448 kbit/s), however many tracks of it.
        assert_eq!(found_of(&[&cd; 8]), []);
        // As PCM, two of them are 5.1 PCM.
        let mut pcm = project_of(&video, &[&cd, &cd]);
        for asset in pcm.assets.values_mut() {
            asset.transcode_audio = TranscodeAudio::Pcm;
        }
        assert_eq!(
            found(&pcm),
            [(9_216_000, vec![(1, 4_608_000), (2, 4_608_000)])]
        );
    }

    /// Whatever the converted video's bit rate (its own, or as film) the sound is too much; beside video that goes on the
    /// disc as it is, the budget refuses nothing (whether that video and its sound can be read in time together is
    /// another check, `timelineBitrateTooHigh`).
    #[test]
    fn the_video_converted_or_not_decides() {
        let dir = disccraft_test_support::TempDir::new("too-much-sound-video").unwrap();
        let video = dir.join("movie.mp4");
        std::fs::write(&video, b"").unwrap();
        let five_one = wav(&dir, 6, 48_000, 16);
        let mut project = project_of(&video, &[&five_one, &five_one]);
        project.settings.standard = VideoStandard::Ntsc;
        let movie = *project.assets.keys().next().unwrap();
        for (kbps, film) in [
            (Some(4_000), true),
            (Some(2_000), false),
            (Some(8_000), false),
            (None, false),
        ] {
            let asset = project.assets.get_mut(&movie).unwrap();
            asset.transcode_kbps = kbps;
            asset.transcode_film = film;
            assert_eq!(found(&project).len(), 1, "{kbps:?} {film}");
        }
        // A DVD's own MPEG-2 goes on the disc as it is.
        let still = dir.join("still.m2v");
        let frame =
            disccraft_mpeg2venc::rgb_to_frame420(720, 480, &vec![128; 720 * 480 * 3]).unwrap();
        let options = disccraft_mpeg2venc::StillOptions {
            standard: disccraft_mpeg2venc::Standard::Ntsc,
            max_bytes: 200_000,
            wide: false,
        };
        std::fs::write(
            &still,
            disccraft_mpeg2venc::encode_still(&frame, &options).unwrap(),
        )
        .unwrap();
        let mut as_it_is = project_of(&still, &[&five_one, &five_one]);
        assert_eq!(found(&as_it_is), []);
        // With a quality preset of its own it is converted, and the sound is too much.
        let still = as_it_is
            .assets
            .values_mut()
            .find(|asset| asset.name == "still");
        still.unwrap().transcode_kbps = Some(6_000);
        assert_eq!(found(&as_it_is).len(), 1);
    }
}
