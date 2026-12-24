use crate::io::ProjectError;
use crate::model::{DiscSettings, VideoStandard};
use filmcraft_time::{FrameRate, Tick, format_timecode_frames, parse_timecode};

/// Parse user-typed timecode into exact ticks: in the TV standard's frames, drop-frame when it has a `;` anywhere (a
/// subtitle script's `00:00:02;02` too, M9.122). (M6.1415: a timeline's times are read as [`parse_time_at`] has it.)
pub fn parse_time(input: &str, settings: &DiscSettings) -> Result<Tick, ProjectError> {
    let rate = settings.frame_rate().sane();
    label_ticks(input, rate, input.contains(';'))
}

/// M6.1403: [`parse_time`] counting the frames of `rate`: a timeline's own, an HD title's on a Blu-ray (Encore's
/// timeline counts its encoding's frames: 23.976 non-drop for 1080p23.976). M6.1415, as Encore's timeline reads what is
/// typed (docs/encore-behavior.md 9.108): at 29.97 a time with a `:` anywhere is counted without dropping frames, and one
/// with only `;` or only digits drop-frame; at any other rate the separators are not looked at (59.94 drops none). Digits
/// alone are the frames, the seconds, the minutes and the hours from the right (`100000` is ten minutes). Frames past
/// the rate's go on into the seconds.
pub fn parse_time_at(input: &str, rate: FrameRate) -> Result<Tick, ProjectError> {
    let rate = rate.sane();
    let input = input.trim();
    let drop_frame = counts_drop_frame(rate) && !input.contains(':');
    let separator = if drop_frame { ";" } else { ":" };
    let label =
        digits_label(input, separator).unwrap_or_else(|| input.replace([':', ';'], separator));
    label_ticks(&label, rate, drop_frame)
}

/// The ticks of timecode `input` at `rate`, counted drop-frame or not.
fn label_ticks(input: &str, rate: FrameRate, drop_frame: bool) -> Result<Tick, ProjectError> {
    let frames = match parse_timecode(input, rate, drop_frame, 0) {
        Ok(frames) => frames,
        Err(error) => skipped_label(input, drop_frame)
            .and_then(|label| parse_timecode(&label, rate, drop_frame, 0).ok())
            .ok_or_else(|| ProjectError::Timecode(error.to_string()))?,
    };
    if frames < 0 {
        return Err(ProjectError::Timecode("timecode is negative".to_string()));
    }
    Ok(rate.tick_of(frames))
}

/// M6.1415: whether timecodes at `rate` drop frames: at 29.97 only, as Encore writes and reads them (`;`). 59.94 counts its
/// 60 labels a second without dropping any, with `:` (docs/encore-behavior.md 9.108), as 23.976, 24 and 25 do.
#[must_use]
pub fn counts_drop_frame(rate: FrameRate) -> bool {
    let rate = rate.sane();
    i128::from(rate.num) * 1001 == i128::from(rate.den) * 30_000
}

/// M6.1415: the label typed as digits alone, with `separator` between its parts: the last two digits are the frames, the
/// two before them the seconds, then the minutes, and the rest the hours (`414` is 00:00:04:14). `None` for anything else.
fn digits_label(input: &str, separator: &str) -> Option<String> {
    if input.is_empty() || !input.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    let padded = format!("{input:0>8}");
    let (hours, rest) = padded.split_at_checked(padded.len().checked_sub(6)?)?;
    let (minutes, rest) = rest.split_at_checked(2)?;
    let (seconds, frames) = rest.split_at_checked(2)?;
    Some([hours, minutes, seconds, frames].join(separator))
}

/// M9.122: a drop-frame label that drop-frame counting skips (frames 00 and 01 of a minute that is not a tenth,
/// `00;05;00;00`), which FilmCraft's parser refuses since d459bb3f, read as the first frame of that minute (`;02`):
/// a typed time or a subtitle script's line still lands where it was meant. `None` for any other label.
fn skipped_label(input: &str, drop_frame: bool) -> Option<String> {
    let (head, frames) = input.trim().rsplit_once(';')?;
    let frames = frames.trim();
    (drop_frame && matches!(frames, "0" | "00" | "1" | "01")).then(|| format!("{head};02"))
}

/// Format a frame number as a timecode, the way Encore shows it: drop-frame "HH;MM;SS;FF" at 29.97 (M6.1415: not at
/// 59.94, [`counts_drop_frame`]), otherwise non-drop "HH:MM:SS:FF".
pub fn format_frames(frame: i64, rate: FrameRate) -> String {
    let rate = rate.sane();
    format_timecode_frames(frame, rate, counts_drop_frame(rate))
}

/// Format exact ticks as a timecode string, at the nearest frame (Encore shows 6 s of NTSC as 00;00;06;00, not
/// the 179 whole frames 00;00;05;29).
pub fn format_time(t: Tick, settings: &DiscSettings) -> String {
    let rate = settings.frame_rate();
    let drop_frame = settings.standard == VideoStandard::Ntsc;
    format_timecode_frames(nearest_frame(t, rate), rate, drop_frame)
}

/// M6.1403: [`format_time`] at the frames of `rate` ([`parse_time_at`]), drop-frame at 29.97 only ([`counts_drop_frame`]).
pub fn format_time_at(t: Tick, rate: FrameRate) -> String {
    let rate = rate.sane();
    format_timecode_frames(nearest_frame(t, rate), rate, counts_drop_frame(rate))
}

/// Ticks per second of [`Tick`].
const TICKS_PER_SECOND: f64 = 254_016_000_000.0;

/// The frame nearest to `t`.
fn nearest_frame(t: Tick, rate: FrameRate) -> i64 {
    let seconds = t.0 as f64 / TICKS_PER_SECOND;
    let frame = (seconds * rate.as_f64()).round();
    if frame.is_finite() {
        // `as` saturates.
        frame as i64
    } else {
        rate.frame_at(t)
    }
}

#[cfg(test)]
mod tests {
    use super::{format_frames, format_time, parse_time};
    use crate::{DiscSettings, FrameRate, VideoStandard};
    use std::error::Error;

    #[test]
    fn parse_and_format() -> Result<(), Box<dyn Error>> {
        let ntsc = DiscSettings::default();
        let pal = DiscSettings {
            standard: VideoStandard::Pal,
            ..DiscSettings::default()
        };

        // M9.122: the labels drop-frame counting skips are its minute's first frame (;02).
        let t = parse_time("00:05:00;00", &ntsc)?;
        assert_eq!(t, FrameRate::FPS_29_97.tick_of(8992));
        assert_eq!(parse_time("00;05;00;01", &ntsc)?, t);
        assert_eq!(
            parse_time("00;10;00;00", &ntsc)?,
            FrameRate::FPS_29_97.tick_of(17982)
        );

        let t = parse_time("00:05:00;02", &ntsc)?;
        assert_eq!(t, FrameRate::FPS_29_97.tick_of(8992));
        assert_eq!(format_time(t, &ntsc), "00;05;00;02");

        let t = parse_time("00:01:00:00", &pal)?;
        assert_eq!(t, FrameRate::FPS_25.tick_of(1500));
        assert_eq!(format_time(t, &pal), "00:01:00:00");

        assert!(parse_time("-1", &ntsc).is_err());
        Ok(())
    }

    /// M6.1403: a timeline's own rate: 23.976 counts 24 frames a second, non-drop; 29.97 is drop-frame, as the TV
    /// standard's.
    #[test]
    fn times_at_a_timelines_rate() -> Result<(), Box<dyn Error>> {
        use super::{format_time_at, parse_time_at};
        let film = FrameRate::FPS_23_976;
        let t = parse_time_at("00:00:04:12", film)?;
        assert_eq!(t, film.tick_of(108));
        assert_eq!(format_time_at(t, film), "00:00:04:12");
        assert_eq!(format_time_at(film.tick_of(96), film), "00:00:04:00");
        let ntsc = DiscSettings::default();
        let t = parse_time("00;05;00;02", &ntsc)?;
        assert_eq!(parse_time_at("00;05;00;02", FrameRate::FPS_29_97)?, t);
        assert_eq!(
            format_time_at(t, FrameRate::FPS_29_97),
            format_time(t, &ntsc)
        );
        assert!(parse_time_at("-1", film).is_err());
        // A drop-frame label counts the same frames at a rate without drop-frame (a script written for 29.97).
        assert_eq!(parse_time_at("00;00;04;12", film)?, film.tick_of(108));
        Ok(())
    }

    /// M6.1415: times typed on a timeline are read as Encore's timeline reads them (docs/encore-behavior.md 9.108): at
    /// 29.97 one with a `:` anywhere without dropping frames, one with only `;` or only digits drop-frame; at 23.976 and
    /// 59.94 whatever the separators, 59.94 with 60 labels a second, none dropped. Frames past a second's go on into the
    /// seconds. (A `;` was read drop-frame at 59.94 too, digits alone and `:` mixed with `;` the other way at 29.97.)
    #[test]
    fn typed_times_are_read_as_encores() -> Result<(), Box<dyn Error>> {
        use super::{format_time_at, parse_time_at};
        let ntsc = FrameRate::FPS_29_97;
        let film = FrameRate::FPS_23_976;
        let fast = FrameRate::new(60_000, 1001);
        // (Typed, at the rate, shown.)
        let cases = [
            ("00:00:04:12", ntsc, "00;00;04;12"),
            ("00;10;00;00", ntsc, "00;10;00;00"),
            ("00:10:00:00", ntsc, "00;10;00;18"),
            ("100000", ntsc, "00;10;00;00"),
            ("00:10:00;00", ntsc, "00;10;00;18"),
            ("00;10:00:00", ntsc, "00;10;00;18"),
            ("00;01;00;00", ntsc, "00;01;00;02"),
            ("00:02:00:00", ntsc, "00;02;00;04"),
            ("00;00;04;35", ntsc, "00;00;05;05"),
            ("435", ntsc, "00;00;05;05"),
            ("00:00:04:12", film, "00:00:04:12"),
            ("00;00;04;12", film, "00:00:04:12"),
            ("414", film, "00:00:04:14"),
            ("00;10;00;00", film, "00:10:00:00"),
            ("00:10:00:00", film, "00:10:00:00"),
            ("100000", film, "00:10:00:00"),
            ("00;01;00;00", film, "00:01:00:00"),
            ("00;00;04;27", film, "00:00:05:03"),
            ("00;10;00;00", fast, "00:10:00:00"),
            ("00:10:00:00", fast, "00:10:00:00"),
            ("100000", fast, "00:10:00:00"),
            ("00;01;00;00", fast, "00:01:00:00"),
            ("00:00:00:75", fast, "00:00:01:15"),
        ];
        for (typed, rate, shown) in cases {
            let t = parse_time_at(typed, rate)?;
            assert_eq!(format_time_at(t, rate), shown, "{typed} at {rate:?}");
        }
        assert_eq!(parse_time_at("00:00:00:75", fast)?, fast.tick_of(75));
        Ok(())
    }

    #[test]
    fn frames_use_drop_frame_only_at_29_97() {
        // M6.1415: 59.94 drops none, with `:`, as in Encore (it was drop-frame with `;`).
        assert_eq!(
            format_frames(36_000, FrameRate::new(60_000, 1001)),
            "00:10:00:00"
        );
        assert_eq!(format_frames(180, FrameRate::FPS_29_97), "00;00;06;00");
        // Frames 00 and 01 of each minute (but every tenth) are skipped.
        assert_eq!(format_frames(1800, FrameRate::FPS_29_97), "00;01;00;02");
        assert_eq!(format_frames(17982, FrameRate::FPS_29_97), "00;10;00;00");
        assert_eq!(format_frames(150, FrameRate::FPS_25), "00:00:06:00");
        assert_eq!(format_frames(144, FrameRate::FPS_23_976), "00:00:06:00");
        // A damaged rate falls back to the default instead of dividing by zero.
        assert!(!format_frames(10, FrameRate::new(0, 0)).is_empty());
    }
}
