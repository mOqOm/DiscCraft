//! Files of sound alone in a container made for video (M6.1044): what video sites give for "sound only" (`.webm`, `.mp4`),
//! voice recorders and telephones (`.3gp`, `.mov`), screen recorders with the picture left out (`.mkv`), radio recorded
//! by a television set (`.ts`), and (M6.1397) by a DVD recorder or a capture card (`.mpg`). Neither their names nor their
//! first bytes say that they have no picture: their lists of tracks do (a program stream's first packets).

use std::path::Path;
use std::sync::Arc;

use craft_media::isobmff;
use craft_media::matroska::{Demuxer, OpenOptions, TrackKind};
use filmcraft_media::reader::SharedReader;

/// Whether the file at `path` is in a container made for video (Matroska, WebM, MP4, QuickTime, 3GP, AVI, FLV, an
/// MPEG transport stream, M6.1397 an MPEG program stream) and has sound and no video: no disc title can be made of it, and its sound is as good as any sound
/// file's. `false` for every other file (a sound file's own formats too), and for one that cannot be read. Only its
/// headers are read. (A cover picture is not a video: these containers hold it beside their tracks.)
///
/// M6.1660: kept while the file stays as it is ([`crate::Answers::of_read`]): an import and each timeline made of the file
/// asked it of its headers again, on the window's thread (some 20 readings of a transport stream).
#[must_use]
pub fn holds_sound_alone(path: &Path) -> bool {
    static KNOWN: crate::Answers<(), bool> = crate::Answers::new();
    KNOWN
        .of_read(path, (), || sound_alone_now(path))
        .unwrap_or(false)
}

/// [`holds_sound_alone`] from the file; `None` when its first bytes cannot be read.
fn sound_alone_now(path: &Path) -> Option<bool> {
    let mut head = [0u8; 12];
    let is_read = crate::read_trouble::open_file(path)
        .and_then(|mut file| std::io::Read::read_exact(&mut file, &mut head))
        .is_ok();
    if !is_read {
        return None;
    }
    let found = if head.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        matroska(path)
    } else if matches!(
        head.get(4..8),
        Some(b"ftyp" | b"moov" | b"mdat" | b"wide" | b"free" | b"skip")
    ) {
        mp4(path)
    } else if head.starts_with(b"RIFF") && head.ends_with(b"AVI ") {
        avi(path)
    } else if head.starts_with(crate::flv::SIGNATURE) {
        crate::flv::has(path).map(|(sound, video)| Tracks { sound, video })
    } else if crate::ps_streams::is_program_stream(&head) {
        program_stream(path)
    } else {
        transport(path)
    };
    Some(found.is_some_and(|tracks| tracks.sound && !tracks.video))
}

/// What a file has.
struct Tracks {
    sound: bool,
    video: bool,
}

impl Tracks {
    /// Of tracks of these kinds: `Some(true)` is sound, `Some(false)` video, `None` something else.
    fn of(kinds: impl Iterator<Item = Option<bool>>) -> Self {
        let mut tracks = Self {
            sound: false,
            video: false,
        };
        for is_sound in kinds.flatten() {
            tracks.sound |= is_sound;
            tracks.video |= !is_sound;
        }
        tracks
    }
}

/// What of a program stream is read first for whether it has video: enough for the first packets of each of its streams
/// (a video's come in its first pack or two); with no video there, as much as of a transport stream.
const PS_FIRST: u64 = 64 * 1024;

/// M6.1397: what the program stream at `path` has, from its first packets ([`ps_tracks`]): of its first 64 KiB, and when
/// no video is there, of its first 4 MiB. (One of sound alone was taken as a video, and with no picture to read, the check
/// said that it could not be read.)
fn program_stream(path: &Path) -> Option<Tracks> {
    let read = |length: u64| {
        let file = crate::read_trouble::open_file(path).ok()?;
        let mut head = Vec::new();
        let _ =
            std::io::Read::read_to_end(&mut std::io::Read::take(file, length), &mut head).ok()?;
        Some(head)
    };
    let first = read(PS_FIRST)?;
    let tracks = ps_tracks(&first);
    if tracks.video || u64::try_from(first.len()).unwrap_or(u64::MAX) < PS_FIRST {
        return Some(tracks);
    }
    Some(ps_tracks(&read(crate::ts_streams::HEAD_BYTES)?))
}

/// M6.1397: what the packets of a program stream's first bytes `head` are of (ISO/IEC 13818-1 2.5.3, ISO/IEC 11172-1
/// 2.4.3): stream ids 0xE0 to 0xEF video, 0xC0 to 0xDF MPEG sound, and in private stream 1 (a DVD's) the sub-streams 0x80
/// to 0x8F (Dolby Digital, DTS) and 0xA0 to 0xAF (LPCM) sound, its subpictures (0x20 to 0x3F) neither. A system header
/// that counts video streams (its `video_bound`, 2.5.3.6) says that there is video, whether or not its packets are there.
fn ps_tracks(head: &[u8]) -> Tracks {
    let mut tracks = Tracks {
        sound: false,
        video: false,
    };
    for (id, packet) in crate::ps_streams::packets(head) {
        match id {
            // (After its start code and length: the rate bound, the audio bound, then the video bound's 5 bits.)
            0xBB => tracks.video |= packet.get(10).is_some_and(|bound| bound & 0x1F != 0),
            0xC0..=0xDF => tracks.sound = true,
            0xE0..=0xEF => tracks.video = true,
            crate::ps_streams::PRIVATE => {
                let sub_stream =
                    crate::ts_streams::pes_payload(packet).and_then(|payload| payload.first());
                tracks.sound |=
                    sub_stream.is_some_and(|number| matches!(number, 0x80..=0x8F | 0xA0..=0xAF));
            }
            _ => {}
        }
    }
    tracks
}

fn transport(path: &Path) -> Option<Tracks> {
    let head = crate::ts_streams::head_of(path)?;
    let (_, streams) = crate::ts_streams::programme_map(&head)?;
    let mut tracks = Tracks::of(streams.iter().map(|(kind, _, descriptors)| {
        if is_sound_stream(*kind, descriptors) {
            Some(true)
        } else {
            is_video(*kind).then_some(false)
        }
    }));
    // (DTS there is told by its first bytes too.)
    if !tracks.sound && !tracks.video && streams.iter().any(|stream| stream.0 == PRIVATE) {
        tracks.sound = crate::undecoded::has_private_sound(path);
    }
    Some(tracks)
}

/// Whether a stream of type `kind` is sound, as far as its programme's table says (its `descriptors` are there too).
pub(crate) fn is_sound_stream(kind: u8, descriptors: &[u8]) -> bool {
    is_sound(kind) || (kind == PRIVATE && says_sound(descriptors))
}

/// The stream type of private data in PES packets: DVB's Dolby Digital, teletext, subtitles, ….
const PRIVATE: u8 = 0x06;

/// M6.1115: whether the `descriptors` of a stream of private data say that it is sound: DVB's of Dolby Digital, Dolby
/// Digital Plus, DTS and AAC (ETSI EN 300 468, table 12), or the registration of one of them (ISO/IEC 13818-1, 2.6.8: in
/// ATSC A/52 annex A, and ETSI TS 102 114 annex G).
fn says_sound(mut descriptors: &[u8]) -> bool {
    while let [tag, length, rest @ ..] = descriptors {
        let length = usize::from(*length);
        let name = rest.get(..length).and_then(|body| body.get(..4));
        let is_sound = match tag {
            0x6A | 0x7A | 0x7B | 0x7C => true,
            0x05 => matches!(
                name,
                Some(b"AC-3" | b"EAC3" | b"DTS1" | b"DTS2" | b"DTS3" | b"DTSH")
            ),
            _ => false,
        };
        if is_sound {
            return true;
        }
        descriptors = rest.get(length..).unwrap_or_default();
    }
    false
}

fn matroska(path: &Path) -> Option<Tracks> {
    let source = crate::read_trouble::open_file(path).ok()?;
    let options = OpenOptions {
        index: false,
        verify_crc: false,
        index_limit: None,
    };
    let demuxer = Demuxer::with_options(source, options).ok()?;
    Some(Tracks::of(demuxer.tracks().iter().map(
        |track| match track.kind {
            TrackKind::Audio => Some(true),
            TrackKind::Video => Some(false),
            _ => None,
        },
    )))
}

fn mp4(path: &Path) -> Option<Tracks> {
    let source = crate::read_trouble::open_file(path).ok()?;
    let file = isobmff::open(&source).ok()?;
    Some(Tracks::of(file.tracks.iter().map(
        |track| match track.kind {
            isobmff::TrackKind::Audio => Some(true),
            isobmff::TrackKind::Video => Some(false),
            _ => None,
        },
    )))
}

fn avi(path: &Path) -> Option<Tracks> {
    let reader: SharedReader = Arc::new(crate::read_trouble::file_reader(path).ok()?);
    let avi = crate::avi::read_avi(&reader)?;
    // (`iavs`: DV, its sound and its picture in one stream.)
    Some(Tracks::of(avi.streams.iter().map(
        |stream| match &stream.kind {
            b"auds" => Some(true),
            b"vids" | b"iavs" => Some(false),
            _ => None,
        },
    )))
}

/// Whether a transport stream's stream type is a sound's (ISO/IEC 13818-1, table 2-34; Blu-ray's and ATSC's own from
/// 0x80 on). DVB's Dolby Digital is private data (0x06), as its teletext and subtitles are: that says nothing
/// ([`says_sound`]).
fn is_sound(kind: u8) -> bool {
    matches!(
        kind,
        0x03 | 0x04 | 0x0F | 0x11 | 0x1C | 0x80..=0x87 | 0xA1 | 0xA2
    )
}

/// Whether a transport stream's stream type is a video's (the same table).
pub(crate) fn is_video(kind: u8) -> bool {
    matches!(
        kind,
        0x01 | 0x02 | 0x10 | 0x1B | 0x1E..=0x21 | 0x24 | 0x25 | 0x33 | 0x42 | 0xD1 | 0xEA
    )
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use std::process::Command;

    /// M6.1115: what is private data in a transport stream is sound where its descriptors say so.
    #[test]
    fn descriptors_say_what_private_data_is() {
        for sound in [
            &[0x6A, 1, 0][..],
            &[0x7A, 0],
            &[0x0A, 4, b'e', b'n', b'g', 0, 0x7B, 5, 0, 0, 0, 0, 0],
            &[0x7C, 2, 0x51, 0],
            b"\x05\x04AC-3",
            b"\x05\x06DTS2\0\0",
        ] {
            assert!(says_sound(sound), "{sound:?}");
        }
        // Teletext, subtitles, another registration, a descriptor longer than the bytes there are, and none.
        for other in [
            &[0x56, 5, b'e', b'n', b'g', 8, 0][..],
            &[0x59, 8, b'e', b'n', b'g', 0x10, 0, 1, 0, 1],
            b"\x05\x04KLVA",
            b"\x05\x09AC",
            &[0x0A, 200, 0x6A, 0],
            &[0x6A],
            &[],
        ] {
            assert!(!says_sound(other), "{other:?}");
        }
    }

    /// M6.1397: a program stream's first packets tell what it has: MPEG sound, and a DVD's Dolby Digital and LPCM in private
    /// stream 1, are sound, its subpictures nothing, and a system header that counts a video says that there is one before
    /// its packets come. A file of them is sound alone when it has sound and no video there, also when its video starts
    /// after the first 64 KiB.
    #[test]
    fn a_program_streams_first_packets_tell_what_it_has() {
        // An MPEG-2 pack header (no stuffing), and a PES packet with no header fields.
        let pack: &[u8] = &[0, 0, 1, 0xBA, 0x44, 0, 4, 0, 4, 1, 0x01, 0x89, 0xC3, 0xF8];
        let system = |videos: u8| vec![0, 0, 1, 0xBB, 0, 6, 0x80, 0, 1, 0x04, 0xE0 | videos, 0x7F];
        let pes = |id: u8, payload: &[u8]| {
            let mut packet = vec![0, 0, 1, id];
            let length = u16::try_from(3 + payload.len()).unwrap();
            packet.extend(length.to_be_bytes());
            packet.extend([0x81, 0, 0]);
            packet.extend(payload);
            packet
        };
        let stream = |parts: &[Vec<u8>]| {
            let mut bytes = Vec::new();
            for part in parts {
                bytes.extend(pack);
                bytes.extend(part);
            }
            bytes
        };
        let has = |bytes: &[u8]| {
            let tracks = ps_tracks(bytes);
            (tracks.sound, tracks.video)
        };
        let mpeg_sound = pes(0xC0, &[0xFF, 0xFD, 0x84, 0]);
        let dolby = pes(crate::ps_streams::PRIVATE, &[0x80, 1, 0, 1, 0x0B, 0x77]);
        let lpcm = pes(crate::ps_streams::PRIVATE, &[0xA0, 1, 0, 4, 0, 0, 0]);
        let subpicture = pes(crate::ps_streams::PRIVATE, &[0x20, 0, 0]);
        let video = pes(0xE0, &[0, 0, 1, 0xB3]);
        assert_eq!(has(&stream(&[system(0), mpeg_sound])), (true, false));
        assert_eq!(has(&stream(std::slice::from_ref(&dolby))), (true, false));
        assert_eq!(has(&stream(&[lpcm])), (true, false));
        assert_eq!(has(&stream(&[subpicture])), (false, false));
        assert_eq!(has(&stream(&[dolby.clone(), video.clone()])), (true, true));
        assert_eq!(has(&stream(&[system(1), dolby])), (true, true));
        // As files: sound alone, a video whose packets come late, and one whose system header counts it.
        let dir = disccraft_test_support::TempDir::new("sound-alone-ps").unwrap();
        let file = |name: &str, bytes: Vec<u8>| {
            let path = dir.join(name);
            std::fs::write(&path, bytes).unwrap();
            path
        };
        let sound: Vec<Vec<u8>> = std::iter::repeat_n(pes(0xC0, &[0x55; 2000]), 40).collect();
        assert!(holds_sound_alone(&file("sound.mpg", stream(&sound))));
        let mut late = sound.clone();
        late.push(video);
        assert!(!holds_sound_alone(&file("late.mpg", stream(&late))));
        let mut counted = vec![system(1)];
        counted.extend(sound);
        assert!(!holds_sound_alone(&file("counted.mpg", stream(&counted))));
    }

    /// M6.1044: a file of sound alone is told from a video in each container that holds either.
    #[test]
    fn sound_alone_is_told_from_a_video() {
        let Some(ffmpeg) = disccraft_test_support::ffmpeg() else {
            eprintln!("skipped: no ffmpeg");
            return;
        };
        let dir = disccraft_test_support::TempDir::new("sound-alone").unwrap();
        let made = |name: &str, codec: &str, video: Option<&str>| {
            let file = dir.join(name);
            let mut command = Command::new(&ffmpeg);
            command.args(["-v", "error", "-nostdin", "-y"]);
            command.args(["-f", "lavfi", "-i", "sine=440:r=48000:d=1"]);
            if let Some(video) = video {
                command.args(["-f", "lavfi", "-i", "testsrc2=s=320x240:r=25:d=1"]);
                command.args(["-map", "1:v", "-c:v", video, "-map", "0:a"]);
            }
            let made = command.args(["-c:a", codec]).arg(&file).status().unwrap();
            assert!(made.success(), "{name}");
            file
        };
        for (container, codec) in [
            ("mkv", "aac"),
            ("webm", "libopus"),
            ("mp4", "aac"),
            ("mov", "pcm_s16le"),
            ("3gp", "aac"),
            ("avi", "pcm_s16le"),
            ("ts", "mp2"),
        ] {
            let sound = made(&format!("sound.{container}"), codec, None);
            assert!(holds_sound_alone(&sound), "sound.{container}");
            // (WebM takes no MPEG video.)
            if container != "webm" {
                let video = made(&format!("video.{container}"), codec, Some("mpeg4"));
                assert!(!holds_sound_alone(&video), "video.{container}");
            }
        }
        // M6.1115: DVB's Dolby Digital, which its stream type does not tell from subtitles; and what nothing is made of.
        for codec in ["ac3", "eac3"] {
            let sound = dir.join(format!("{codec}.ts"));
            let mut command = Command::new(&ffmpeg);
            command.args(["-v", "error", "-nostdin", "-y"]);
            command.args(["-f", "lavfi", "-i", "sine=440:r=48000:d=1", "-c:a", codec]);
            let command = command.args(["-mpegts_flags", "+system_b"]).arg(&sound);
            assert!(command.status().unwrap().success(), "{codec}");
            let types = crate::ts_stream_types(&sound);
            assert_eq!(types, Some(vec![super::PRIVATE]), "{codec}");
            assert!(holds_sound_alone(&sound), "{codec}");
            let seconds = crate::probe_audio_seconds(&sound).unwrap();
            assert!((0.95..1.1).contains(&seconds), "{codec}: {seconds}");
            assert_eq!(crate::undecoded_alone(&sound), None, "{codec}");
        }
        let true_hd = dir.join("truehd.ts");
        let mut command = Command::new(&ffmpeg);
        command.args(["-v", "error", "-nostdin", "-y"]);
        command.args([
            "-f",
            "lavfi",
            "-i",
            "sine=440:r=48000:d=1",
            "-c:a",
            "truehd",
        ]);
        let command = command.args(["-strict", "-2"]).arg(&true_hd);
        assert!(command.status().unwrap().success());
        assert_eq!(crate::undecoded_alone(&true_hd), Some("Dolby TrueHD"));
        // M6.1397: an MPEG-1 program stream's MPEG sound, a DVD's Dolby Digital (private stream 1), and their sound read.
        for (container, codec) in [("mpg", "mp2"), ("vob", "ac3")] {
            let sound = made(&format!("sound.{container}"), codec, None);
            assert!(holds_sound_alone(&sound), "sound.{container}");
            let seconds = crate::probe_audio_seconds(&sound).unwrap();
            assert!((0.95..1.1).contains(&seconds), "{container}: {seconds}");
            let video = made(&format!("video.{container}"), codec, Some("mpeg2video"));
            assert!(!holds_sound_alone(&video), "video.{container}");
        }
        for (name, codec) in [("sound.wav", "pcm_s16le"), ("sound.mp2", "mp2")] {
            assert!(!holds_sound_alone(&made(name, codec, None)), "{name}");
        }
        assert!(!holds_sound_alone(&dir.join("gone.mp4")));
    }
}
