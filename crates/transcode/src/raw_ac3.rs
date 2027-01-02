//! What a raw Dolby Digital file (`.ac3`, the sound a DVD carries as it is) says of itself: its length and the layouts
//! its frames have. For the monitor, the waveform and a conversion it is read as the other sound files are
//! (`crate::sound_file`); M6.853: before, it was decoded once to a stereo WAV that was opened in its place, so a 5.1
//! one became stereo on a disc where it is not used as it is. The disc gets the file itself where it can.
//!
//! A raw Dolby Digital Plus file (E-AC-3, `.eac3` / `.ec3`, M6.565) goes the same way: craft-audio's decoder reads
//! its independent substream 0 (A/52 Annex E); the frames of dependent substreams (the channels beyond 5.1) and of
//! further programs are left out. A disc never gets it as it is: a DVD cannot carry it, so it is converted to Dolby
//! Digital like the other sound files.

use std::io::{BufReader, Read, Seek, SeekFrom};
use std::path::Path;

use craft_audio::Speaker;
use craft_audio::ac3::{Header, parse_header};

use crate::TICKS_PER_SECOND;
use crate::speakers::Speakers;

/// How many frames over the file are looked at to tell that they are all alike.
const LOOKS: u64 = 256;
/// The bytes of a frame its header is in.
const HEAD: usize = 8;

/// Whether `path` is named as a raw AC-3 or E-AC-3 file.
pub(crate) fn is_raw_ac3(path: &Path) -> bool {
    path.extension()
        .and_then(|extension| extension.to_str())
        .is_some_and(|extension| {
            ["ac3", "eac3", "ec3"]
                .iter()
                .any(|known| extension.eq_ignore_ascii_case(known))
        })
}

/// What the frames of a raw AC-3 or E-AC-3 file say.
pub(crate) struct Told {
    /// Its length in samples, and how many there are a second.
    pub(crate) samples: u64,
    pub(crate) rate: u32,
    /// The samples from which on its channels are for these speakers: from 0, and wherever that changes (a broadcast
    /// has films in 5.1 with stereo between them).
    pub(crate) layouts: Vec<(u64, Speakers)>,
    /// M6.1776: the samples from which on its frames are at this sampling frequency: from 0, and wherever that changes (a
    /// recording whose Dolby Digital goes to 44.1 kHz on the way and back). `samples` counts the frames at every rate.
    pub(crate) rates: Vec<(u64, u32)>,
}

impl Told {
    /// How long it is heard, in seconds: each run of frames at its own rate (M6.1776).
    fn seconds(&self) -> f64 {
        match RateRuns::new(&self.rates, self.samples) {
            Some(runs) => runs.seconds(),
            None => self.samples as f64 / f64::from(self.rate),
        }
    }
}

/// M6.1776: sound whose sampling frequency changes on the way (a recording's Dolby Digital that goes to 44.1 kHz and back)
/// as it is heard: each run of its samples at its own rate, one after the other. craft-audio's decoder gives the samples of
/// all of its frames one after the other, and says the rate of the first frame it decodes for each block (measured: of a
/// file of 48 kHz, then 44.1 kHz, then 48 kHz, every block from its start said 48 kHz), so the runs are found from the frames'
/// own headers (A/52 5.4.1.1 `fscod`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct RateRuns {
    /// Where each run starts: its first decoded sample, its rate, and when it is heard (ticks from the first).
    runs: Vec<(u64, u32, i128)>,
    /// How long all of it is heard (ticks).
    ticks: i128,
}

impl RateRuns {
    /// The runs of `rates` (the decoded sample from which on each rate is, from 0 on, [`Told::rates`]) of `samples` decoded
    /// samples in all; `None` for sound of one rate, and where a rate is 0 or the runs do not start at 0.
    pub(crate) fn new(rates: &[(u64, u32)], samples: u64) -> Option<Self> {
        if rates.len() < 2
            || rates.first().is_none_or(|(from, _)| *from != 0)
            || rates.iter().any(|(_, rate)| *rate == 0)
        {
            return None;
        }
        let mut runs = Vec::with_capacity(rates.len());
        let mut at = 0_i128;
        for (index, (from, rate)) in rates.iter().enumerate() {
            let end = rates
                .get(index + 1)
                .map_or(samples, |(next, _)| *next)
                .min(samples);
            runs.push((*from, *rate, at));
            at = at.saturating_add(ticks_of(end.saturating_sub(*from), *rate));
        }
        Some(Self { runs, ticks: at })
    }

    /// The highest of its rates: the one it is read at, as no run loses its treble there.
    pub(crate) fn highest(&self) -> u32 {
        self.runs
            .iter()
            .map(|(_, rate, _)| *rate)
            .max()
            .unwrap_or(1)
    }

    /// How long it is heard (ticks).
    pub(crate) fn ticks(&self) -> i128 {
        self.ticks
    }

    fn seconds(&self) -> f64 {
        self.ticks as f64 / TICKS_PER_SECOND as f64
    }

    /// How many runs there are.
    pub(crate) fn len(&self) -> usize {
        self.runs.len()
    }

    /// Run `run`: its first decoded sample, and its rate.
    pub(crate) fn run(&self, run: usize) -> Option<(u64, u32)> {
        self.runs.get(run).map(|(from, rate, _)| (*from, *rate))
    }

    /// The first frame of run `run` when all is read at `rate` (the nearest; past the last run, where it all ends).
    pub(crate) fn first_at(&self, run: usize, rate: u32) -> i64 {
        let at = self.runs.get(run).map_or(self.ticks, |(_, _, at)| *at);
        frames_of(at, rate)
    }

    /// The decoded sample that the frame `frame` is at when all is read at `rate`.
    pub(crate) fn decoded_at(&self, frame: i64, rate: u32) -> u64 {
        let run = (0..self.runs.len())
            .rev()
            .find(|run| self.first_at(*run, rate) <= frame)
            .unwrap_or(0);
        let Some((from, own)) = self.run(run) else {
            return 0;
        };
        let into = i128::from(frame.saturating_sub(self.first_at(run, rate)).max(0));
        let into = into.saturating_mul(i128::from(own)) / i128::from(rate.max(1));
        from.saturating_add(u64::try_from(into).unwrap_or(u64::MAX))
    }

    /// When the decoded sample `sample` is heard (ticks from the first).
    pub(crate) fn ticks_at(&self, sample: u64) -> i128 {
        let Some((from, rate, at)) = self.runs.iter().rev().find(|(from, _, _)| *from <= sample)
        else {
            return 0;
        };
        at.saturating_add(ticks_of(sample - from, *rate))
    }
}

/// How long `samples` samples at `rate` are heard (ticks).
fn ticks_of(samples: u64, rate: u32) -> i128 {
    i128::from(samples).saturating_mul(i128::from(TICKS_PER_SECOND)) / i128::from(rate.max(1))
}

/// The frame nearest the time `ticks` at `rate`.
fn frames_of(ticks: i128, rate: u32) -> i64 {
    let scaled = ticks
        .saturating_mul(i128::from(rate))
        .saturating_add(i128::from(TICKS_PER_SECOND / 2));
    i64::try_from(scaled.div_euclid(i128::from(TICKS_PER_SECOND))).unwrap_or(i64::MAX)
}

/// The length in seconds of a raw AC-3 or E-AC-3 file; `None` when it does not start with a syncframe. M6.1776: of one
/// whose sampling frequency changes, each run of frames at its own rate (the frames at another rate than the first one's
/// were left out: 12 seconds at 48, 44.1 and 48 kHz were 8).
pub(crate) fn seconds(path: &Path) -> Option<f64> {
    Some(told(path)?.seconds())
}

/// What the raw AC-3 or E-AC-3 file `path` says of itself; `None` when it does not start with a syncframe. Where frames
/// over the whole of an AC-3 file are alike, its first one and its size tell it; else (an E-AC-3 stream's may change size
/// and interleave dependent substreams, a recording's may change their channels and their rate, M6.853) the headers of
/// all are walked.
pub(crate) fn told(path: &Path) -> Option<Told> {
    let file = crate::read_trouble::open_file(path).ok()?;
    let bytes = file.metadata().ok()?.len();
    told_in(file, bytes)
}

/// [`told`] of `bytes` bytes of such frames that `file` reads (M6.991: within another file).
pub(crate) fn told_in(mut file: impl Read + Seek, bytes: u64) -> Option<Told> {
    let first = header_at(&mut file, 0)?;
    if !first.is_eac3() {
        let size = first.frame_bytes as u64;
        let frames = bytes / size;
        let last = frames.saturating_sub(1);
        let alike = (1..=LOOKS).all(|look| {
            let frame = (u128::from(last) * u128::from(look) / u128::from(LOOKS)) as u64;
            header_at(&mut file, frame.saturating_mul(size)).is_some_and(|header| {
                header.frame_bytes == first.frame_bytes
                    && header.sample_rate == first.sample_rate
                    && (header.acmod, header.lfeon) == (first.acmod, first.lfeon)
            })
        });
        if alike {
            return Some(Told {
                samples: frames.saturating_mul(first.samples() as u64),
                rate: first.sample_rate,
                layouts: vec![(0, speakers(&first))],
                rates: vec![(0, first.sample_rate)],
            });
        }
    }
    file.seek(SeekFrom::Start(0)).ok()?;
    walked(BufReader::with_capacity(1 << 16, file), first.sample_rate)
}

/// The header of the frame at `at`.
fn header_at(file: &mut (impl Read + Seek), at: u64) -> Option<Header> {
    let mut head = [0u8; HEAD];
    file.seek(SeekFrom::Start(at)).ok()?;
    file.read_exact(&mut head).ok()?;
    parse_header(&head).ok().filter(|header| {
        header.frame_bytes >= HEAD && header.sample_rate > 0 && header.samples() > 0
    })
}

/// [`told`] from the headers of all frames of the file `reader` reads, whose first is at `rate`.
///
/// M6.1780: a damaged place in Dolby Digital (AC-3) is as long as the silent frames a disc has in its place
/// (`crate::ac3_mend`): as many frames of the size of those before and after it as it takes to hold it, rounded up, where
/// they are alike (before, the damaged bytes were passed over, and the file was taken for shorter than its sound plays on a disc:
/// a title of it ended early). The first frame after a damaged place is one only if its CRCs check or the next syncword
/// follows it, as there; a file whose start or end is damaged is as long as before.
fn walked(mut reader: BufReader<impl Read + Seek>, rate: u32) -> Option<Told> {
    let mut told = Told {
        samples: 0,
        rate,
        layouts: Vec::new(),
        rates: Vec::new(),
    };
    let mut head = [0u8; HEAD];
    let mut held = 0usize;
    // M6.1780: the damaged bytes passed over since the last frame, the size and speakers of that frame, and a frame read
    // ahead.
    let mut damaged = 0_u64;
    let mut last: Option<(usize, Speakers)> = None;
    let mut ahead = Vec::new();
    // Each step passes a byte at least, so the walk ends with the file.
    while head
        .get_mut(held..)
        .is_some_and(|rest| reader.read_exact(rest).is_ok())
    {
        held = 0;
        let header = parse_header(&head)
            .ok()
            .filter(|header| header.frame_bytes >= HEAD)
            .filter(|header| {
                damaged == 0 || header.is_eac3() || follows(&mut reader, &head, header, &mut ahead)
            });
        let Some(header) = header else {
            // Damage: on to the next frame.
            head.rotate_left(1);
            held = HEAD - 1;
            damaged = damaged.saturating_add(1);
            continue;
        };
        // (M6.1776: and the frames at another rate, which were left out.)
        if header.is_primary() && header.sample_rate > 0 {
            let speakers = speakers(&header);
            let size = header.frame_bytes;
            if !header.is_eac3()
                && damaged > 0
                && last
                    .as_ref()
                    .is_some_and(|(before, those)| *before == size && *those == speakers)
            {
                let frames = damaged.div_ceil((size as u64).max(1));
                told.samples = told
                    .samples
                    .saturating_add(frames.saturating_mul(header.samples() as u64));
            }
            if told
                .layouts
                .last()
                .is_none_or(|(_, before)| *before != speakers)
            {
                told.layouts.push((told.samples, speakers.clone()));
            }
            if told
                .rates
                .last()
                .is_none_or(|(_, before)| *before != header.sample_rate)
            {
                told.rates.push((told.samples, header.sample_rate));
            }
            told.samples = told.samples.saturating_add(header.samples() as u64);
            last = Some((size, speakers));
        }
        damaged = 0;
        let rest = i64::try_from(header.frame_bytes - HEAD).ok()?;
        if reader.seek_relative(rest).is_err() {
            break;
        }
    }
    Some(told)
}

/// M6.1780: whether the AC-3 syncframe whose first bytes are `head` (`header` says what they are), after a damaged place, is
/// one: its CRCs check, or the next syncword follows it (`crate::ac3_mend`). `reader` is where it was.
fn follows(
    reader: &mut BufReader<impl Read + Seek>,
    head: &[u8; HEAD],
    header: &Header,
    ahead: &mut Vec<u8>,
) -> bool {
    let rest = header.frame_bytes.saturating_sub(HEAD);
    ahead.clear();
    ahead.extend_from_slice(head);
    let got = reader
        .by_ref()
        .take((rest + crate::bd_ac3::SYNC.len()) as u64)
        .read_to_end(ahead)
        .unwrap_or(0);
    let back = i64::try_from(got).unwrap_or(i64::MAX);
    if reader.seek_relative(-back).is_err() {
        return false;
    }
    let whole = matches!(
        crate::bd_ac3::starts_with(ahead),
        crate::bd_ac3::Syncframe::Whole(len) if len == header.frame_bytes
    );
    whole || ahead.get(header.frame_bytes..) == Some(&crate::bd_ac3::SYNC[..])
}

/// The speakers of a frame's channels as they are decoded, in WAV's order (A/52 Table 5.8: front channels / surrounds;
/// 1+1 is two programmes, one a side).
pub(crate) fn speakers(header: &Header) -> Speakers {
    use Speaker::{BackCenter, FrontCenter, FrontLeft, FrontRight, Lfe, SideLeft, SideRight};
    let (front, surround): (&[Speaker], &[Speaker]) = match header.acmod {
        1 => (&[FrontCenter], &[]),
        3 => (&[FrontLeft, FrontRight, FrontCenter], &[]),
        4 => (&[FrontLeft, FrontRight], &[BackCenter]),
        5 => (&[FrontLeft, FrontRight, FrontCenter], &[BackCenter]),
        6 => (&[FrontLeft, FrontRight], &[SideLeft, SideRight]),
        7 => (
            &[FrontLeft, FrontRight, FrontCenter],
            &[SideLeft, SideRight],
        ),
        _ => (&[FrontLeft, FrontRight], &[]),
    };
    front
        .iter()
        .chain(header.lfeon.then_some(&Lfe))
        .chain(surround)
        .copied()
        .map(Some)
        .collect()
}

/// Whether what was made of the sound of `path` before M6.853 had a Dolby Digital sound of three channels or more folded
/// to stereo because it was decoded from a raw file: a raw one, and one that was taken out of a stream into a file
/// (`crate::ts_audio`). It is made again. The answer is remembered.
#[must_use]
pub fn surrounds_were_folded(path: &Path) -> bool {
    const FACT: &str = "folded surrounds";
    let is_raw = is_raw_ac3(path);
    if !is_raw && !crate::ts_probe::looks_like_ts(path) && !crate::ts_probe::looks_like_ps(path) {
        return false;
    }
    if let Some(known) = crate::media_cache::fact(FACT, path) {
        return known == "1";
    }
    // Opened, its sound is taken out where it is read that way.
    let Ok(source) = crate::source::Source::open_audio_or_extracted(path) else {
        return false;
    };
    let surrounds = |file: &Path| {
        told(file).is_some_and(|told| told.layouts.iter().any(|(_, speakers)| speakers.len() > 2))
    };
    let answer = if is_raw {
        surrounds(path)
    } else {
        crate::ts_audio::dolby_digital_of(path, source.audio_streams())
            .iter()
            .any(|file| surrounds(file))
    };
    crate::media_cache::remember(FACT, path, if answer { "1" } else { "0" });
    answer
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

    use super::{is_raw_ac3, seconds, told};
    use craft_audio::ChannelLayout;
    use std::path::Path;

    #[test]
    fn a_file_that_is_no_ac3_is_refused() {
        let dir = disccraft_test_support::TempDir::new("rawac3").unwrap();
        let junk = dir.join("junk.ac3");
        std::fs::write(&junk, b"this is not dolby digital at all").unwrap();
        assert!(is_raw_ac3(&junk) && !is_raw_ac3(Path::new("a.wav")));
        assert!(is_raw_ac3(Path::new("a.EAC3")) && is_raw_ac3(Path::new("a.ec3")));
        assert!(seconds(&junk).is_none());
        assert!(crate::AudioReader::open(&junk).is_err());
    }

    /// A silent sound of `seconds` as Dolby Digital: stereo at 192 kbps, 5.1 at 448.
    fn coded(dir: &Path, channels: u16, seconds: u32) -> Vec<u8> {
        let wav = dir.join("made.wav");
        let data = 48_000 * seconds * u32::from(channels) * 2;
        let mut bytes = b"RIFF".to_vec();
        bytes.extend_from_slice(&(36 + data).to_le_bytes());
        bytes.extend_from_slice(b"WAVEfmt ");
        bytes.extend_from_slice(&16_u32.to_le_bytes());
        bytes.extend_from_slice(&1_u16.to_le_bytes());
        bytes.extend_from_slice(&channels.to_le_bytes());
        bytes.extend_from_slice(&48_000_u32.to_le_bytes());
        bytes.extend_from_slice(&(96_000 * u32::from(channels)).to_le_bytes());
        bytes.extend_from_slice(&(channels * 2).to_le_bytes());
        bytes.extend_from_slice(&16_u16.to_le_bytes());
        bytes.extend_from_slice(b"data");
        bytes.extend_from_slice(&data.to_le_bytes());
        bytes.resize(bytes.len() + data as usize, 0);
        std::fs::write(&wav, bytes).unwrap();
        let out = dir.join("made.ac3");
        disccraft_ac3enc::encode_wav(&wav, &out).unwrap();
        std::fs::read(out).unwrap()
    }

    /// The length and the layouts of files of one kind of frame, and of one that changes from stereo to 5.1 and to
    /// another rate in the middle: its frames are counted, not its size divided by the first one's.
    #[test]
    fn a_files_frames_say_how_long_it_is_and_what_its_channels_are() {
        let dir = disccraft_test_support::TempDir::new("rawac3-told").unwrap();
        let stereo = coded(dir.path(), 2, 4);
        let five_one = coded(dir.path(), 6, 4);
        let path = dir.join("told.ac3");
        let speakers =
            |layout: ChannelLayout| -> Vec<_> { layout.speakers().into_iter().map(Some).collect() };
        let (two, six) = (
            speakers(ChannelLayout::STEREO),
            speakers(ChannelLayout::SURROUND_5_1_SIDE),
        );
        std::fs::write(&path, &five_one).unwrap();
        let alone = told(&path).unwrap();
        assert_eq!(alone.layouts, [(0, six.clone())]);
        assert_eq!(alone.samples, (five_one.len() / 1792 * 1536) as u64);
        std::fs::write(&path, [&stereo[..], &five_one, &stereo].concat()).unwrap();
        let changing = told(&path).unwrap();
        let part = (stereo.len() / 768 * 1536) as u64;
        assert_eq!(
            changing.layouts,
            [(0, two.clone()), (part, six), (part * 2, two)]
        );
        assert_eq!(changing.samples, part * 3);
        assert!((seconds(&path).unwrap() - part as f64 * 3.0 / 48_000.0).abs() < 1e-9);
    }

    /// M6.1780: a file whose frames are damaged in the middle (bytes made wrong, bytes lost) is as long as the frames a disc
    /// has of it, the silent ones in the damaged places too (`crate::ac3_mend`); before, the damaged bytes were passed over,
    /// and a title of it ended early.
    #[test]
    fn a_damaged_files_length_counts_the_silent_frames_in_its_place() {
        let dir = disccraft_test_support::TempDir::new("rawac3-damaged").unwrap();
        let stereo = coded(dir.path(), 2, 8);
        let frames = (stereo.len() / 768) as u64;
        let mut state = 3_u32;
        let mut garbage = |count: usize| -> Vec<u8> {
            (0..count)
                .map(|_| {
                    state = state.wrapping_mul(1_103_515_245).wrapping_add(12_345);
                    match (state >> 16) as u8 {
                        0x0B => 0,
                        other => other,
                    }
                })
                .collect()
        };
        let mut wrong = stereo.clone();
        wrong.splice(50 * 768 + 384..60 * 768 + 384, garbage(10 * 768));
        let mut lost = stereo.clone();
        lost.drain(100 * 768 + 100..100 * 768 + 1100);
        let mut both = wrong.clone();
        both.drain(200 * 768 + 100..200 * 768 + 1100);
        both.splice(150 * 768..150 * 768 + 20, garbage(20));
        let path = dir.join("damaged.ac3");
        for (bytes, expected) in [(&wrong, frames), (&lost, frames - 1), (&both, frames - 1)] {
            std::fs::write(&path, bytes).unwrap();
            let walked =
                crate::ac3_mend::walk_all(std::fs::File::open(&path).unwrap(), &mut |_| {})
                    .unwrap();
            assert_eq!(walked.frames, expected);
            assert_eq!(told(&path).unwrap().samples, expected * 1536);
        }
    }
}
