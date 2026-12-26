//! M6.1054: who goes through a media file now. Everything that asks for a file is given the one opened reader of it
//! (`crate::media_cache`), and that has one decoder, which stands in one place. A file that was played while it was converted
//! (Transcode Now, then Play) had it go back and forth, each time from the key picture before: one or two pictures a second
//! were shown, and the conversion waited for them. So a conversion and what plays in the window, and two conversions, have
//! readers of their own. One that is not used any more goes to the next that asks, while the file is still gone through:
//! opening a transport stream of hours takes seconds.

use std::path::Path;
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::TranscodeError;
use crate::media_cache::FileKey;
use crate::source::Source;

/// What a reader is for.
#[derive(Clone, Copy, PartialEq, Eq)]
enum For {
    Conversion,
    Window,
    /// M6.1501: the window, for what is made ready while something else of the file may play.
    WindowNext,
}

/// A file that is gone through now.
struct File {
    key: FileKey,
    /// Whether a conversion has the shared reader.
    converted: bool,
    /// How many of the window's have the shared reader: these use it together, as one shows where another will play.
    shown: usize,
    /// How many conversions there are, with the shared reader or without.
    conversions: usize,
    /// Readers that were somebody's own and that nobody uses now.
    spare: Vec<Source>,
}

static FILES: Mutex<Vec<File>> = Mutex::new(Vec::new());

fn files() -> MutexGuard<'static, Vec<File>> {
    FILES.lock().unwrap_or_else(PoisonError::into_inner)
}

/// Held by what goes through a file, while it does.
pub(crate) struct Reading {
    /// `None` for a file that could not be looked at.
    key: Option<FileKey>,
    reads: For,
    shares: bool,
    /// The reader it has for itself.
    own: Option<Source>,
}

/// `path` for a conversion, which goes through it from some place on.
pub(crate) fn to_convert(path: &Path) -> Result<(Source, Reading), TranscodeError> {
    open(path, For::Conversion)
}

/// `path` for what shows or plays it in the window.
pub(crate) fn to_show(path: &Path) -> Result<(Source, Reading), TranscodeError> {
    open(path, For::Window)
}

/// M6.1501: `path` for what plays in the window next, from another place, made ready while something plays now: with the shared
/// reader when nothing goes through the file, else with one of its own.
pub(crate) fn to_show_next(path: &Path) -> Result<(Source, Reading), TranscodeError> {
    open(path, For::WindowNext)
}

fn open(path: &Path, reads: For) -> Result<(Source, Reading), TranscodeError> {
    let mut reading = Reading::begin(FileKey::of(crate::session::resolved(path)?.as_ref()), reads);
    if reading.shares {
        return Ok((Source::open(path)?, reading));
    }
    let source = match reading.own.take() {
        Some(spare) => spare,
        None => Source::open_own(path)?,
    };
    reading.own = Some(source.clone());
    Ok((source, reading))
}

impl Reading {
    /// Notes that the file is gone through once more: with the shared reader, or with a spare one or one still to be opened.
    fn begin(key: Option<FileKey>, reads: For) -> Self {
        let mut reading = Self {
            key,
            reads,
            shares: true,
            own: None,
        };
        let Some(key) = &reading.key else {
            return reading;
        };
        let mut files = files();
        let at = files.iter().position(|file| file.key == *key);
        let at = at.unwrap_or_else(|| {
            files.push(File {
                key: key.clone(),
                converted: false,
                shown: 0,
                conversions: 0,
                spare: Vec::new(),
            });
            files.len() - 1
        });
        let Some(file) = files.get_mut(at) else {
            return reading;
        };
        // (Two that show one file from places apart would take turns with the decoder, as with a conversion.)
        reading.shares = !file.converted && (reads == For::Window || file.shown == 0);
        match reads {
            For::Conversion => {
                file.conversions += 1;
                file.converted |= reading.shares;
            }
            For::Window | For::WindowNext => file.shown += usize::from(reading.shares),
        }
        if !reading.shares {
            reading.own = file.spare.pop();
        }
        reading
    }
}

impl Drop for Reading {
    fn drop(&mut self) {
        let Some(key) = &self.key else {
            return;
        };
        // (Closed once nobody waits for the list.)
        let mut closed: Vec<Source> = self.own.take().into_iter().collect();
        let mut files = files();
        let Some(at) = files.iter().position(|file| file.key == *key) else {
            return;
        };
        if let Some(file) = files.get_mut(at) {
            match self.reads {
                For::Conversion => {
                    file.conversions = file.conversions.saturating_sub(1);
                    file.converted &= !self.shares;
                }
                For::Window | For::WindowNext => {
                    file.shown = file.shown.saturating_sub(usize::from(self.shares));
                }
            }
            file.spare.append(&mut closed);
            // Between two conversions of a file that the window shows, one is kept for the next.
            let kept = match (file.conversions, file.shown) {
                (0, 0) => 0,
                (0, _) => 1,
                _ => file.spare.len(),
            };
            closed = file.spare.split_off(kept.min(file.spare.len()));
            if file.conversions == 0 && file.shown == 0 {
                let _ = files.swap_remove(at);
            }
        }
        drop(files);
        drop(closed);
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use super::*;

    /// A video of two pictures.
    fn video() -> Vec<u8> {
        use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
        let mut encoder = Encoder::new(EncoderConfig {
            standard: disccraft_mpeg2venc::Standard::Ntsc,
            gop_size: 15,
            bitrate: 6_000_000,
            max_bitrate: 9_000_000,
            wide: false,
            format: Format::Sd,
            pulldown: false,
        })
        .unwrap();
        let frame = disccraft_mpeg2venc::Frame420 {
            width: 720,
            height: 480,
            y: vec![80; 720 * 480],
            cb: vec![128; 360 * 240],
            cr: vec![128; 360 * 240],
        };
        let mut stream = encoder.encode_frame(&frame).unwrap();
        stream.extend(encoder.encode_frame(&frame).unwrap());
        stream.extend(encoder.finish());
        stream
    }

    /// Whether two sources read with the same reader.
    fn same(one: &Source, other: &Source) -> bool {
        std::sync::Arc::ptr_eq(&one.media(), &other.media())
    }

    /// Opens as many other films as the media cache keeps opened, as the tests beside this one may do at any time: the
    /// readers they get go to the cache's front, and the shared reader of every file before them goes from it (M6.1225).
    fn open_others(dir: &Path) {
        let video = video();
        for number in 0..=crate::media_cache::MAX_OPEN {
            let other = dir.join(format!("other-{number}.m2v"));
            std::fs::write(&other, &video).unwrap();
            // (As many as hold pictures are kept: M6.1486.)
            let other = Source::open(&other).unwrap();
            let _ = other.video_frame(filmcraft_time::Tick(0)).unwrap();
        }
    }

    /// A conversion and what plays in the window, and two conversions, have readers of their own; the window's share
    /// one, and a conversion that begins while nothing shows the file takes the shared one. M6.1225: which reader is
    /// the shared one is the media cache's: other files opened meanwhile (in the tests beside this one, which a busy
    /// computer slows down) can take it out of the cache, and the next to ask is given a new one. So a reading's own
    /// reader is compared, and whether it shares is asked of the reading, not of the reader the window was given first.
    #[test]
    fn a_conversion_and_the_window_do_not_share_a_decoder() {
        let dir = disccraft_test_support::TempDir::new("readers").unwrap();
        let film = dir.path().join("film.m2v");
        std::fs::write(&film, video()).unwrap();
        let shares = |reading: &Reading| reading.shares && reading.own.is_none();

        let (shown, loader) = to_show(&film).unwrap();
        let (played, player) = to_show(&film).unwrap();
        assert!(
            shares(&loader) && shares(&player),
            "the window's go together"
        );
        let (first, one) = to_convert(&film).unwrap();
        let (second, other) = to_convert(&film).unwrap();
        assert!(!shares(&one) && !shares(&other));
        assert!(!same(&first, &shown) && !same(&second, &shown) && !same(&first, &second));
        assert!(!same(&first, &played) && !same(&second, &played));
        drop(one);
        let (third, one) = to_convert(&film).unwrap();
        assert!(same(&third, &first), "the spare one is taken");
        drop((one, other, loader, player));
        let key = FileKey::of(&film).unwrap();
        assert!(files().iter().all(|file| file.key != key));

        // The conversion begins while nothing shows the file, after the shared reader went from the cache.
        open_others(dir.path());
        let (first, one) = to_convert(&film).unwrap();
        assert!(shares(&one), "the shared one");
        let (played, player) = to_show(&film).unwrap();
        assert!(!shares(&player) && !same(&played, &first));
        drop((one, player));
        open_others(dir.path());
        let (_, player) = to_show(&film).unwrap();
        assert!(shares(&player));
    }

    /// M6.1501: what is made ready while something of the same file plays in the window has a decoder of its own (they took the
    /// one in turns, from places apart), kept for the next but one: clips of one file one after the other open it once more, not
    /// each time. Of a file that nothing goes through it has the shared one.
    #[test]
    fn what_plays_next_does_not_share_the_decoder_of_what_plays_now() {
        let dir = disccraft_test_support::TempDir::new("readers-next").unwrap();
        let film = dir.path().join("film.m2v");
        std::fs::write(&film, video()).unwrap();
        let shares = |reading: &Reading| reading.shares && reading.own.is_none();

        let (_, one) = to_show_next(&film).unwrap();
        assert!(shares(&one), "nothing else goes through the file");
        let (second, two) = to_show_next(&film).unwrap();
        assert!(!shares(&two));
        // The first clip ends and the second plays: the third has the shared one again, the fourth the second's.
        drop(one);
        let (_, three) = to_show_next(&film).unwrap();
        assert!(shares(&three));
        drop(two);
        let (fourth, four) = to_show_next(&film).unwrap();
        assert!(!shares(&four) && same(&fourth, &second));
        drop((three, four));
        let key = FileKey::of(&film).unwrap();
        assert!(files().iter().all(|file| file.key != key), "none is kept");
    }

    /// M6.1490: files that were all opened to be asked what they are, and whose pictures are then read one after the other (a
    /// timeline of many clips played), are let go of but for the last 8: M6.1486 let go of others only when it opened a file,
    /// and up to 64 kept a decoder and its pictures (100 to 200 MB each for HD).
    #[test]
    fn files_open_already_are_let_go_of_as_their_pictures_are_read() {
        let dir = disccraft_test_support::TempDir::new("readers-shown").unwrap();
        let video = video();
        let films: Vec<_> = (0..20)
            .map(|number| dir.join(format!("film-{number}.m2v")))
            .collect();
        for film in &films {
            std::fs::write(film, &video).unwrap();
            let _ = Source::open(film).unwrap();
        }
        for film in &films {
            let source = Source::open(film).unwrap();
            let _ = source.video_frame(filmcraft_time::Tick(0)).unwrap();
        }
        let open = films
            .iter()
            .filter(|film| crate::media_cache::media_open(film))
            .count();
        // (The one read last was let in before its pictures were.)
        assert!(open <= crate::media_cache::MAX_OPEN + 1, "{open} open");
    }

    #[test]
    fn a_file_that_cannot_be_read_is_not_kept_count_of() {
        let dir = disccraft_test_support::TempDir::new("readers-none").unwrap();
        let text = dir.path().join("notes.txt");
        std::fs::write(&text, "not a film").unwrap();
        assert!(to_convert(&text).is_err());
        assert!(to_show(&dir.path().join("none.mp4")).is_err());
        let key = FileKey::of(&text).unwrap();
        assert!(files().iter().all(|file| file.key != key));
    }
}
