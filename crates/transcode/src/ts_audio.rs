//! The sound of a transport stream the media reader cannot open (M6.366): an AVCHD `.m2ts` / `.mts` whose
//! interlaced H.264 the reader refuses as a whole, so its sound could not be heard in the monitor, drawn as a
//! waveform or converted. Its first audio stream is taken out once with the stream's own index
//! (`crate::ts_index`) into a file the reader opens: AC-3, E-AC-3, AAC (ADTS) and MPEG audio as they are, Blu-ray
//! LPCM as a WAV (its four-byte headers read with `disccraft_m2tsmux`). The units before the video's first picture
//! are left out, so the sound starts with the picture. M6.783: and that of a program stream of recordings joined end to
//! end, a DVD's LPCM too.

use std::collections::hash_map::DefaultHasher;
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use crate::placed_sound::PlacedSound;
use craft_media::ReadSeekSource;
use craft_media::mpegts::{Codec, File, Kind, Stream};

/// The most bytes of sound taken out of one file (about 2 hours of 8-channel 24-bit 48 kHz LPCM).
const MAX_BYTES: u64 = 8 << 30;

/// One extraction at a time, so two callers do not write the same file.
static EXTRACTING: Mutex<()> = Mutex::new(());

/// A sound stream taken out of a transport stream.
struct Extracted {
    /// The file it is in, one frame after the other.
    path: PathBuf,
    /// When they are heard.
    runs: Vec<crate::placed_sound::Run>,
    /// How many frames it has.
    frames: u64,
}

impl Extracted {
    /// Its sound counted from the time `first` (90 kHz).
    fn placed(self, first: i64) -> Option<PlacedSound> {
        let media = crate::source::Source::open_audio(&self.path).ok()?.media();
        PlacedSound::new(media, &self.runs, self.frames, first)
    }
}

/// Whether the sound of this stream can be taken out.
fn is_taken_out(stream: &Stream) -> bool {
    match stream.codec {
        Codec::Ac3 | Codec::Eac3 | Codec::AacAdts | Codec::MpegAudio | Codec::LpcmBluray => true,
        Codec::LpcmDvd => dvd_lpcm(stream).is_some(),
        _ => false,
    }
}

/// M6.783: whether every sound stream of `file` can be.
pub(crate) fn are_all_taken_out(file: &File) -> bool {
    file.streams
        .iter()
        .filter(|stream| stream.kind() == Kind::Audio)
        .all(is_taken_out)
}

/// M6.783: the format of a DVD's LPCM (a program stream's), of 16 bits: those of more are stored in groups of samples,
/// and are left to the media reader.
fn dvd_lpcm(stream: &Stream) -> Option<disccraft_m2tsmux::BdLpcmFormat> {
    let format = stream
        .lpcm
        .filter(|format| format.bits == 16 && matches!(format.channels, 1 | 2))?;
    let channels = u8::try_from(format.channels).ok()?;
    Some(disccraft_m2tsmux::BdLpcmFormat {
        channels,
        stored: channels,
        rate: format.sample_rate,
        sample_bytes: 2,
        bits: 16,
        mask: 0,
        wav_order: (0..usize::from(channels)).collect(),
    })
}

/// The sound of the transport stream `path`, counted from its video's start: taken out, the first time it is asked
/// for, into a file the media reader opens, and kept (in the probe cache's folder, else the temporary one) by the
/// file's path, size and time. `None` for a file that is not a transport stream with a sound this can take out.
pub(crate) fn placed(path: &Path) -> Option<PlacedSound> {
    let (source, file) = crate::ts_index::open(path)?;
    let stream = file.streams.iter().position(is_taken_out)?;
    let sound = extract(path, &source, &file, (stream, 0))?;
    let first = crate::leading::video_start_90k(&file)
        .or_else(|| sound.runs.first().map(|run| run.at))
        .unwrap_or(0);
    sound.placed(first)
}

/// M6.774: every sound stream of `path` that [`placed`] can take out, in the stream's order, counted from the time
/// `first` (90 kHz).
pub(crate) fn all_placed(path: &Path, first: i64) -> Vec<PlacedSound> {
    let Some((source, file)) = crate::ts_index::open(path) else {
        return Vec::new();
    };
    file.streams
        .iter()
        .enumerate()
        .filter(|(_, stream)| is_taken_out(stream))
        .enumerate()
        .filter_map(|(number, (stream, _))| {
            extract(path, &source, &file, (stream, number))?.placed(first)
        })
        .collect()
}

/// [`placed`]'s file of stream `stream` of the index `file`, the sound number `number` of it.
fn extract(
    path: &Path,
    source: &ReadSeekSource<fs::File>,
    file: &File,
    (stream, number): (usize, usize),
) -> Option<Extracted> {
    let audio = file.streams.get(stream)?;
    let extension = match audio.codec {
        Codec::Ac3 => "ac3",
        Codec::Eac3 => "eac3",
        Codec::AacAdts => "aac",
        Codec::MpegAudio => "mpa",
        _ => "wav",
    };
    let name = format!("ts-audio-{:016x}.{extension}", sound_hash(path, number)?);
    let out = cache_dir()?.join(name);
    // The sound from the video's start on.
    let video_start = crate::leading::video_start_90k(file);
    let stated: Vec<Option<i64>> = audio.units.iter().map(|unit| unit.pts).collect();
    let times = filled_in(&stated);
    let first = video_start.map_or(0, |start| {
        times
            .iter()
            .position(|time| time.is_some_and(|time| time >= start))
            .unwrap_or(times.len())
    });
    let kept = times.get(first..).unwrap_or_default();
    let extracted = |path: PathBuf| Extracted {
        path,
        runs: crate::placed_sound::runs(kept, usual_length(&stated)),
        frames: u64::try_from(kept.len()).unwrap_or(u64::MAX),
    };
    let _held = EXTRACTING
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if out.is_file() {
        return Some(extracted(out));
    }
    let partial = out.with_extension(format!("{extension}.part"));
    let written = (|| -> Option<()> {
        let mut writer = std::io::BufWriter::new(fs::File::create(&partial).ok()?);
        let mut total = 0u64;
        let mut wav: Option<WavOut> = None;
        for unit in first..audio.units.len() {
            let bytes = file.read_unit(source, stream, unit).ok()?;
            total = total.saturating_add(u64::try_from(bytes.len()).ok()?);
            if total > MAX_BYTES {
                return None;
            }
            let lpcm = match audio.codec {
                Codec::LpcmBluray => {
                    let format = disccraft_m2tsmux::read_bd_lpcm_header(&bytes)?;
                    Some((format, bytes.get(4..)?))
                }
                Codec::LpcmDvd => Some((dvd_lpcm(audio)?, &bytes[..])),
                _ => None,
            };
            if let Some((format, samples)) = lpcm {
                let out = wav.get_or_insert_with(|| WavOut::new(format.clone()));
                if out.format != format {
                    return None;
                }
                out.push(samples);
            } else {
                writer.write_all(&bytes).ok()?;
            }
        }
        if let Some(wav) = wav {
            writer.write_all(&wav.finish()?).ok()?;
        }
        writer.flush().ok()
    })();
    if written.is_none() || fs::rename(&partial, &out).is_err() {
        let _ = fs::remove_file(&partial);
        return None;
    }
    Some(extracted(out))
}

/// How long the sound frames of a stream are (90 kHz), as most of the times they are stated at (`stated`) tell; 0 when
/// none do.
pub(crate) fn usual_length(stated: &[Option<i64>]) -> i64 {
    let mut lengths = Vec::new();
    let mut last: Option<(usize, i64)> = None;
    for (at, time) in stated.iter().enumerate() {
        let Some(time) = *time else {
            continue;
        };
        if let Some((before, earlier)) = last {
            let frames = i64::try_from(at.saturating_sub(before)).unwrap_or(i64::MAX);
            lengths.push(time.saturating_sub(earlier) / frames.max(1));
        }
        last = Some((at, time));
    }
    let middle = lengths.len() / 2;
    if lengths.is_empty() {
        return 0;
    }
    (*lengths.select_nth_unstable(middle).1).max(0)
}

/// The times of a sound stream's units (90 kHz) with those it does not state filled in (M6.774): a PES packet of
/// several sound frames says when the first one is heard only, the others follow evenly up to the next packet's. What
/// comes before the first time stays without one.
fn filled_in(stated: &[Option<i64>]) -> Vec<Option<i64>> {
    let known: Vec<(usize, i64)> = stated
        .iter()
        .enumerate()
        .filter_map(|(at, time)| Some((at, (*time)?)))
        .collect();
    let mut times = stated.to_vec();
    // How long a unit is, from the last two packets that follow each other (a second at most: more is a clock set anew).
    let mut length = 0_i64;
    for (number, &(at, time)) in known.iter().enumerate() {
        let next = known.get(number.saturating_add(1)).copied();
        let end = next.map_or(stated.len(), |(end, _)| end);
        if let Some((end, later)) = next {
            let units = i64::try_from(end.saturating_sub(at))
                .unwrap_or(i64::MAX)
                .max(1);
            let each = later.saturating_sub(time) / units;
            if (1..=90_000).contains(&each) {
                length = each;
            }
        }
        for (after, slot) in (1_i64..).zip(times.iter_mut().take(end).skip(at.saturating_add(1))) {
            *slot = Some(time.saturating_add(length.saturating_mul(after)));
        }
    }
    times
}

/// Where taken-out sound is kept: the probe cache's folder, else a folder of the temporary one (what has not been
/// changed for a month goes from it, M6.630).
fn cache_dir() -> Option<PathBuf> {
    let dir = crate::media_cache::probe_cache_dir().unwrap_or_else(|| {
        let dir = std::env::temp_dir().join("disccraft-ts-audio");
        crate::temp_cache::tidy(&dir);
        dir
    });
    fs::create_dir_all(&dir).ok()?;
    Some(dir)
}

/// A name for the sound number `number` of the file `path` as it is now (its path, size and time).
fn sound_hash(path: &Path, number: usize) -> Option<u64> {
    let metadata = fs::metadata(path).ok()?;
    let mut hasher = DefaultHasher::new();
    // How it is taken out: 2 since M6.774 (what was kept before could start a packet too early).
    (2_u8, number).hash(&mut hasher);
    std::path::absolute(path).ok()?.hash(&mut hasher);
    metadata.len().hash(&mut hasher);
    metadata.modified().ok().hash(&mut hasher);
    Some(hasher.finish())
}

/// Blu-ray LPCM samples (big-endian, the stream's channel order, an even count stored), or a DVD's of 16 bits, as a
/// WAV's (little-endian, the WAV's order, the channels the sound has).
struct WavOut {
    format: disccraft_m2tsmux::BdLpcmFormat,
    data: Vec<u8>,
}

impl WavOut {
    fn new(format: disccraft_m2tsmux::BdLpcmFormat) -> Self {
        Self {
            format,
            data: Vec::new(),
        }
    }

    fn push(&mut self, samples: &[u8]) {
        let size = usize::from(self.format.sample_bytes);
        let channels = usize::from(self.format.channels);
        let frame = usize::from(self.format.stored) * size;
        if frame == 0 {
            return;
        }
        for stored in samples.chunks_exact(frame) {
            let mut out = vec![0u8; channels * size];
            for (channel, wav) in self.format.wav_order.iter().enumerate() {
                let (Some(sample), Some(slot)) = (
                    stored.get(channel * size..(channel + 1) * size),
                    out.get_mut(wav * size..(wav + 1) * size),
                ) else {
                    continue;
                };
                // Big-endian to little-endian.
                for (to, from) in slot.iter_mut().zip(sample.iter().rev()) {
                    *to = *from;
                }
            }
            self.data.extend_from_slice(&out);
        }
    }

    /// The whole WAV: a PCM header (an extensible one naming the speakers past two channels), then the samples.
    fn finish(self) -> Option<Vec<u8>> {
        let format = &self.format;
        let size = u16::from(format.sample_bytes);
        let channels = u16::from(format.channels);
        let block = channels.checked_mul(size)?;
        let rate = format.rate;
        let byte_rate = rate.checked_mul(u32::from(block))?;
        let bits = size * 8;
        let extensible = channels > 2;
        let fmt_len: u32 = if extensible { 40 } else { 16 };
        let data_len = u32::try_from(self.data.len()).ok()?;
        let mut out = Vec::with_capacity(self.data.len() + 68);
        out.extend_from_slice(b"RIFF");
        out.extend_from_slice(&(4 + 8 + fmt_len + 8 + data_len).to_le_bytes());
        out.extend_from_slice(b"WAVEfmt ");
        out.extend_from_slice(&fmt_len.to_le_bytes());
        out.extend_from_slice(&(if extensible { 0xFFFE_u16 } else { 1 }).to_le_bytes());
        out.extend_from_slice(&channels.to_le_bytes());
        out.extend_from_slice(&rate.to_le_bytes());
        out.extend_from_slice(&byte_rate.to_le_bytes());
        out.extend_from_slice(&block.to_le_bytes());
        out.extend_from_slice(&bits.to_le_bytes());
        if extensible {
            out.extend_from_slice(&22u16.to_le_bytes());
            out.extend_from_slice(&u16::from(format.bits).to_le_bytes());
            out.extend_from_slice(&format.mask.to_le_bytes());
            // KSDATAFORMAT_SUBTYPE_PCM.
            out.extend_from_slice(&[
                0x01, 0x00, 0x00, 0x00, 0x00, 0x00, 0x10, 0x00, 0x80, 0x00, 0x00, 0xAA, 0x00, 0x38,
                0x9B, 0x71,
            ]);
        }
        out.extend_from_slice(b"data");
        out.extend_from_slice(&data_len.to_le_bytes());
        out.extend_from_slice(&self.data);
        Some(out)
    }
}

#[cfg(test)]
mod tests {
    use super::{WavOut, filled_in};

    /// Packets of three sound frames (32 ms each), one whose time is missing, the clock set anew after it, and frames
    /// before the first time.
    #[test]
    fn times_a_packet_does_not_state_are_filled_in() {
        let stated = [
            None,
            Some(1000),
            None,
            None,
            Some(9640),
            None,
            None,
            Some(500),
            None,
        ];
        let expected = [None].into_iter().chain(
            [1000, 3880, 6760, 9640, 12_520, 15_400, 500, 3380]
                .into_iter()
                .map(Some),
        );
        assert_eq!(filled_in(&stated), expected.collect::<Vec<_>>());
        assert_eq!(filled_in(&[None, None]), [None, None]);
        assert!(filled_in(&[]).is_empty());
    }

    /// Stereo 16-bit LPCM: each sample's bytes turned around, the frames as they were.
    #[test]
    fn lpcm_samples_become_a_wav() -> Result<(), Box<dyn std::error::Error>> {
        let format =
            disccraft_m2tsmux::read_bd_lpcm_header(&[0, 8, 0x31, 0x40]).ok_or("no header")?;
        let mut wav = WavOut::new(format);
        wav.push(&[0x12, 0x34, 0x56, 0x78, 0xAB, 0xCD, 0xEF, 0x01]);
        let bytes = wav.finish().ok_or("no wav")?;
        assert_eq!(bytes.get(..4), Some(&b"RIFF"[..]));
        assert_eq!(bytes.get(22..24), Some(&[2u8, 0][..]));
        assert_eq!(bytes.get(24..28), Some(&48_000u32.to_le_bytes()[..]));
        assert_eq!(
            bytes.get(44..),
            Some(&[0x34, 0x12, 0x78, 0x56, 0xCD, 0xAB, 0x01, 0xEF][..])
        );
        Ok(())
    }
}
