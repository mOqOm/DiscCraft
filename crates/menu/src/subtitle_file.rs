//! Subtitle files: SRT, WebVTT and timecoded text scripts (one cue per line: start, end, text), in UTF-8, UTF-16
//! (with a byte-order mark), Shift_JIS (common for Japanese SRT files) or another older encoding ([`decode_text`]).
//!
//! The formats follow their public descriptions: SRT (numbered blocks, `HH:MM:SS,mmm --> HH:MM:SS,mmm`), WebVTT
//! (W3C WebVTT: a `WEBVTT` header, optional cue identifiers, `[HH:]MM:SS.mmm --> ...`, `NOTE` / `STYLE` /
//! `REGION` blocks), and a plain script with two timecodes and the text on each line.
//!
//! The other caption files (M6.566: ASS / SSA, Scenarist SCC, MacCaption MCC, EBU STL, TTML / DFXP and SAMI) are read
//! with craft-libs' `craft-captions`, through its public API; their text is decoded the way an SRT's is first (a
//! Japanese ASS file is often Shift_JIS), except EBU STL, a binary file with its own character table.
//!
//! Picture subtitles (Encore's image script and FAB image script) follow the Adobe Encore DVD 2.0 User Guide
//! (2005), "Structure of image scripts", "Structure of FAB image scripts" and "Importing image-based subtitle
//! scripts" (the colour mapping); no other reader of these scripts was looked at (AGENTS.md rule 3).

use std::collections::{BTreeMap, HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::SystemTime;

use disccraft_project::{DiscSettings, Tick, format_time, parse_time};

use crate::MenuError;
use crate::subtitle::{
    Cue, MAX_CUES, MAX_SRT_BYTES, override_look, parse_srt, parse_srt_time_ticks, process_block,
    strip_tags_text, with_line_feeds, without_overrides,
};

/// The caption files read with craft-captions, by extension (M6.566).
pub const CAPTION_EXTENSIONS: [(&str, craft_captions::Format); 9] = [
    ("ass", craft_captions::Format::Ass),
    ("ssa", craft_captions::Format::Ass),
    ("scc", craft_captions::Format::Scc),
    ("mcc", craft_captions::Format::Mcc),
    ("stl", craft_captions::Format::Stl),
    ("ttml", craft_captions::Format::Ttml),
    ("dfxp", craft_captions::Format::Dfxp),
    ("smi", craft_captions::Format::Sami),
    ("sami", craft_captions::Format::Sami),
];

/// DiscCraft's ticks in a second (FilmCraft's time base).
const TICKS_PER_SECOND: i64 = 254_016_000_000;

/// The subtitle file formats DiscCraft reads.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SubtitleFormat {
    /// SubRip (`.srt`).
    Srt,
    /// WebVTT (`.vtt`).
    WebVtt,
    /// One cue per line: start and end timecodes, then the text (`.txt`).
    TextScript,
    /// A caption file read with craft-captions ([`CAPTION_EXTENSIONS`]).
    Captions(craft_captions::Format),
}

impl SubtitleFormat {
    /// The format of a file, from its contents first (a `WEBVTT` header, `-->` timing lines) and its extension
    /// second.
    pub fn detect(path: &Path, text: &str) -> Self {
        let body = text.trim_start_matches('\u{feff}').trim_start();
        if body.starts_with("WEBVTT") {
            return Self::WebVtt;
        }
        let extension = path
            .extension()
            .and_then(|ext| ext.to_str())
            .map(str::to_ascii_lowercase);
        let captions = CAPTION_EXTENSIONS
            .iter()
            .find(|(known, _)| extension.as_deref() == Some(*known))
            .map(|(_, format)| *format);
        match extension.as_deref() {
            Some("vtt") => Self::WebVtt,
            Some("srt") => Self::Srt,
            _ if captions.is_some() => captions.map_or(Self::TextScript, Self::Captions),
            _ if text.contains("-->") => Self::Srt,
            _ => Self::TextScript,
        }
    }
}

/// A subtitle asset's cues: the ones edited in the project (Encore's subtitles added and trimmed in the Monitor) when
/// it has them, else its file's ([`read_subtitles`]).
///
/// # Errors
///
/// When the file is read and cannot be ([`read_subtitles`]).
pub fn asset_cues(
    asset: &disccraft_project::Asset,
    settings: &DiscSettings,
) -> Result<Vec<Cue>, MenuError> {
    match &asset.cues {
        Some(cues) => Ok(cues
            .iter()
            .map(|cue| Cue {
                start: cue.start,
                end: cue.end,
                text: cue.text.clone(),
                look: cue.look,
                image: cue.image.clone(),
            })
            .collect()),
        None => read_subtitles(Path::new(&asset.path), settings),
    }
}

/// The subtitles of a timeline's `track`, whose asset is `asset`, at their times on the timeline (M6.820: the file's
/// times, moved with the timeline's clips), each with its number among the asset's ([`asset_cues`]). Those in a part
/// that was cut out of the timeline are left out.
///
/// # Errors
///
/// As [`asset_cues`].
pub fn track_cues(
    track: &disccraft_project::SubtitleTrack,
    asset: &disccraft_project::Asset,
    settings: &DiscSettings,
) -> Result<Vec<(usize, Cue)>, MenuError> {
    Ok(asset_cues(asset, settings)?
        .into_iter()
        .enumerate()
        .filter_map(|(number, mut cue)| {
            (cue.start, cue.end) = track.on_timeline(cue.start, cue.end)?;
            Some((number, cue))
        })
        .collect())
}

/// The most subtitle files whose cues [`read_subtitles`] keeps; past that, all are forgotten.
const KEPT_FILES: usize = 1_000;

/// The cues read of each subtitle file, by its path, size and modification time, with the settings they were read
/// with (M6.1376).
type Kept = HashMap<(PathBuf, u64, Option<SystemTime>), (DiscSettings, Arc<Vec<Cue>>)>;

static KEPT: LazyLock<Mutex<Kept>> = LazyLock::new(Mutex::default);

thread_local! {
    /// How many times this thread has read a subtitle file ([`subtitle_file_reads`]).
    static FILE_READS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) };
}

/// How many times this thread has read a subtitle file through [`read_subtitles`] (for tests, M6.1376: a file read
/// again that stays as it is is not).
#[must_use]
pub fn subtitle_file_reads() -> u64 {
    FILE_READS.get()
}

/// Reads a subtitle file into cues sorted by start time. Timecodes in a text script use the project's frame rate.
///
/// M6.1376: what is read of a file is kept while it stays as it is (its size and modification time) and the settings
/// are the same. The window, the project check and the estimate ask a timeline's subtitles over and over, and read the
/// file each time: after an edit of a project of 200 timelines, each with a subtitle track, the Project panel read
/// 200 files to give their lengths.
pub fn read_subtitles(path: &Path, settings: &DiscSettings) -> Result<Vec<Cue>, MenuError> {
    let display = path.display();
    let metadata =
        std::fs::metadata(path).map_err(|e| MenuError::Subtitles(format!("{display}: {e}")))?;
    let key = (
        std::path::absolute(path).unwrap_or_else(|_| path.to_path_buf()),
        metadata.len(),
        metadata.modified().ok(),
    );
    let known = KEPT.lock().ok().and_then(|kept| {
        let (read_with, cues) = kept.get(&key)?;
        (read_with == settings).then(|| Arc::clone(cues))
    });
    if let Some(cues) = known {
        return Ok(cues.as_ref().clone());
    }
    let cues = read_subtitles_now(path, settings, metadata.len())?;
    if let Ok(mut kept) = KEPT.lock() {
        if kept.len() >= KEPT_FILES {
            kept.clear();
        }
        let _ = kept.insert(key, (settings.clone(), Arc::new(cues.clone())));
    }
    Ok(cues)
}

/// [`read_subtitles`] from the file, which is `length` bytes long.
fn read_subtitles_now(
    path: &Path,
    settings: &DiscSettings,
    length: u64,
) -> Result<Vec<Cue>, MenuError> {
    FILE_READS.set(FILE_READS.get().saturating_add(1));
    let display = path.display();
    // M6.1522: a disc's own subtitle pictures (as the build tells them, by the name) are no text: they were read as one,
    // and stopped at "expected a start and an end timecode".
    let extension = path.extension().and_then(|extension| extension.to_str());
    if let Some(kind) =
        extension.and_then(|extension| match extension.to_ascii_lowercase().as_str() {
            "idx" => Some("a DVD's VobSub"),
            "sup" => Some("a Blu-ray's PGS"),
            _ => None,
        })
    {
        return Err(MenuError::Subtitles(format!(
            "{display}: a disc's subtitle pictures ({kind}), not text"
        )));
    }
    let limit = u64::try_from(MAX_SRT_BYTES).unwrap_or(u64::MAX);
    if length > limit {
        return Err(MenuError::Subtitles(format!(
            "{display}: subtitle file is too large"
        )));
    }
    let bytes = std::fs::read(path).map_err(|e| MenuError::Subtitles(format!("{display}: {e}")))?;
    let text = decode_text(&bytes);
    let cues = match SubtitleFormat::detect(path, &text) {
        SubtitleFormat::Srt => parse_srt(&text),
        SubtitleFormat::WebVtt => parse_vtt(&text),
        SubtitleFormat::TextScript => parse_text_script(&text, settings),
        // EBU STL is binary, with its own character table; the others are text, decoded as above.
        SubtitleFormat::Captions(craft_captions::Format::Stl) => {
            caption_cues(&bytes, craft_captions::Format::Stl)
        }
        SubtitleFormat::Captions(format) => {
            let cues = caption_cues(text.as_bytes(), format);
            match format {
                craft_captions::Format::Ass => cues.map(|mut cues| {
                    place_ass_cues(&mut cues, &text);
                    cues
                }),
                _ => cues,
            }
        }
    };
    cues.map_err(|e| MenuError::Subtitles(format!("{display}: {e}")))
}

/// The cues of a caption file in `format` read with craft-captions, sorted by start time: their text with the
/// formatting tags taken out as an SRT's is, and cues with no text or no length left out.
fn caption_cues(bytes: &[u8], format: craft_captions::Format) -> Result<Vec<Cue>, MenuError> {
    let document = craft_captions::parse(bytes, format)
        .map_err(|error| MenuError::Subtitles(error.to_string()))?;
    let mut cues = Vec::new();
    for cue in document.cues {
        let (start, end) = (ticks(cue.start), ticks(cue.end));
        let text = strip_tags_text(&cue.text);
        if end <= start || text.is_empty() {
            continue;
        }
        cues.push(Cue {
            start,
            end,
            text,
            look: disccraft_project::CueLook::default(),
            image: None,
        });
        if cues.len() > MAX_CUES {
            return Err(MenuError::Subtitles("too many subtitle cues".to_string()));
        }
    }
    cues.sort_by_key(|cue| cue.start);
    Ok(cues)
}

/// M6.834: gives `cues`, read from the ASS / SSA script `text`, the places that the script's styles and the events'
/// own tags give them. Each is the event that begins with it (to a hundredth of a second, as the script's times are)
/// and has its text.
fn place_ass_cues(cues: &mut [Cue], text: &str) {
    let places = disccraft_project::AssPlaces::of_script(text);
    // Without the tags, line breaks and spaces, which the two readings may leave otherwise.
    let bare = |text: &str| -> String {
        let mut out = String::new();
        let mut rest = text;
        while let Some((before, tags)) = rest.split_once('{') {
            let Some((_, behind)) = tags.split_once('}') else {
                break;
            };
            out.push_str(before);
            rest = behind;
        }
        out.push_str(rest);
        for space in ["\\N", "\\n", "\\h"] {
            out = out.replace(space, "\n");
        }
        let mut out = strip_tags_text(&out);
        out.retain(|c| !c.is_whitespace());
        out
    };
    let mut events: BTreeMap<(i64, String), VecDeque<u8>> = BTreeMap::new();
    let mut inside = false;
    // How many fields an event has, the last its text, and which are its start and its style.
    let (mut fields, mut start, mut style) = (10usize, 1usize, 3usize);
    for line in text.lines().map(str::trim) {
        if line.starts_with('[') {
            inside = line.eq_ignore_ascii_case("[Events]");
            continue;
        }
        let Some((key, value)) = line.split_once(':').filter(|_| inside) else {
            continue;
        };
        if key.trim().eq_ignore_ascii_case("Format") {
            let names: Vec<&str> = value.split(',').map(str::trim).collect();
            let field = |name: &str| names.iter().position(|one| one.eq_ignore_ascii_case(name));
            if let (Some(starts), Some(styled)) = (field("Start"), field("Style")) {
                (fields, start, style) = (names.len(), starts, styled);
            }
        } else if key.trim().eq_ignore_ascii_case("Dialogue") {
            let values: Vec<&str> = value.splitn(fields, ',').collect();
            if let (Some(at), Some(style), Some(text)) =
                (values.get(start), values.get(style), values.last())
                && let Some(at) = hundredths(at)
            {
                events
                    .entry((at, bare(text)))
                    .or_default()
                    .push_back(places.alignment(style, text));
            }
        }
    }
    for cue in cues {
        let at = cue.start.0.saturating_add(TICKS_PER_SECOND / 200) / (TICKS_PER_SECOND / 100);
        let event = events.get_mut(&(at, bare(&cue.text)));
        if let Some(alignment) = event.and_then(VecDeque::pop_front) {
            cue.look = override_look(&[&format!("{{\\an{alignment}}}")]);
        }
    }
}

/// An ASS time (`H:MM:SS.cc`) in hundredths of a second.
fn hundredths(text: &str) -> Option<i64> {
    let mut parts = text.trim().splitn(3, ':');
    let hours = parts.next()?.trim().parse::<u16>().ok()?;
    let minutes = parts.next()?.parse::<u16>().ok()?;
    let seconds = parts.next()?.parse::<f64>().ok()?;
    if !(0.0..=3600.0).contains(&seconds) {
        return None;
    }
    let whole = i64::from(hours) * 3600 + i64::from(minutes) * 60;
    // `as` on at most 360000.
    Some(whole * 100 + (seconds * 100.0).round() as i64)
}

/// A craft-captions time as DiscCraft's (the two count the same ticks a second today; the product keeps a time
/// exact if they ever differ).
fn ticks(time: craft_captions::Tick) -> Tick {
    let value = i128::from(time.0) * i128::from(TICKS_PER_SECOND)
        / i128::from(craft_captions::TICKS_PER_SECOND).max(1);
    Tick(i64::try_from(value).unwrap_or(if value < 0 { i64::MIN } else { i64::MAX }))
}

/// Decodes subtitle bytes: UTF-8 or UTF-16 with a byte-order mark, UTF-8 (also with a few damaged characters),
/// otherwise the older encoding they look to be in: Shift_JIS ([`reads_as_shift_jis`]), else what chardetng takes
/// them for (Windows-1252 for Western European languages, Windows-1251 for Russian, GBK, Big5, EUC-KR, EUC-JP and so
/// on). M6.808: everything else was read as Shift_JIS, which turns an accented letter and the letter behind it into
/// a Chinese character.
pub fn decode_text(bytes: &[u8]) -> String {
    if let Some((encoding, _)) = encoding_rs::Encoding::for_bom(bytes) {
        let (text, _) = encoding.decode_with_bom_removal(bytes);
        return text.into_owned();
    }
    let text = String::from_utf8_lossy(bytes);
    let (mut damaged, mut whole) = (0usize, 0usize);
    for c in text.chars().filter(|c| !c.is_ascii()) {
        match c {
            char::REPLACEMENT_CHARACTER => damaged = damaged.saturating_add(1),
            _ => whole = whole.saturating_add(1),
        }
    }
    if damaged == 0 || whole > damaged.saturating_mul(10) {
        return text.into_owned();
    }
    let encoding = if reads_as_shift_jis(bytes) {
        encoding_rs::SHIFT_JIS
    } else {
        let mut detector = chardetng::EncodingDetector::new(chardetng::Iso2022JpDetection::Deny);
        detector.feed(bytes, true);
        detector.guess(None, chardetng::Utf8Detection::Deny)
    };
    let (text, _) = encoding.decode_without_bom_handling(bytes);
    text.into_owned()
}

/// Whether bytes are Japanese in Shift_JIS: at least a third of the characters outside ASCII are kana (which begin
/// with the byte 82 or 83) or kanji of everyday use (88 to 9F) whose second byte is no ASCII one either. The other
/// encodings have quotation marks, dashes and rare letters there, with ASCII letters behind them. A guess from
/// statistics needs more text than a file of a few short subtitles has.
fn reads_as_shift_jis(bytes: &[u8]) -> bool {
    let (mut japanese, mut others) = (0usize, 0usize);
    let mut rest = bytes;
    while let Some((&lead, behind)) = rest.split_first() {
        let trail = behind.first().copied().unwrap_or(0);
        let pair = matches!(lead, 0x81..=0x9F | 0xE0..=0xFC) && trail >= 0x40;
        if matches!(lead, 0x82 | 0x83 | 0x88..=0x9F) && trail >= 0x80 {
            japanese = japanese.saturating_add(1);
        } else if !lead.is_ascii() {
            others = others.saturating_add(1);
        }
        rest = if pair {
            behind.get(1..).unwrap_or_default()
        } else {
            behind
        };
    }
    japanese > 0 && japanese.saturating_mul(2) >= others
}

/// Parses WebVTT: the header, `NOTE`, `STYLE` and `REGION` blocks are skipped; hours may be left out. Of the settings
/// after the end time, those of a cue's place are read (M6.834). The text loses its tags ([`vtt_line`]).
pub fn parse_vtt(text: &str) -> Result<Vec<Cue>, MenuError> {
    if text.len() > MAX_SRT_BYTES {
        return Err(MenuError::Subtitles("vtt input is too large".to_string()));
    }
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    let body = &*with_line_feeds(body);
    let mut cues = Vec::new();
    let mut block: Vec<&str> = Vec::new();
    let mut block_no = 1usize;
    let flush = |block: &mut Vec<&str>, cues: &mut Vec<Cue>, block_no: &mut usize| {
        let skip = block.first().is_none_or(|first| {
            ["WEBVTT", "NOTE", "STYLE", "REGION"]
                .iter()
                .any(|keyword| first.starts_with(keyword))
        });
        let result = if skip {
            Ok(())
        } else {
            process_block(block, *block_no, cues, vtt_line)
        };
        *block_no = block_no.saturating_add(1);
        block.clear();
        result
    };
    for raw_line in body.split('\n') {
        let line = raw_line.trim_end_matches('\r');
        if line.trim().is_empty() {
            if !block.is_empty() {
                flush(&mut block, &mut cues, &mut block_no)?;
            }
            continue;
        }
        block.push(line);
    }
    if !block.is_empty() {
        flush(&mut block, &mut cues, &mut block_no)?;
    }
    crate::subtitle::keep_shown(&mut cues);
    cues.sort_by_key(|cue| cue.start);
    Ok(cues)
}

/// A line of a WebVTT cue as plain text (W3C WebVTT, "WebVTT cue text"): without its tags (`<i>`, `<v Speaker>`,
/// `<c.class>`, `<lang en>`, a time in `<...>`), ruby text (`<rt>`) in parentheses behind what it stands over, and
/// the characters its references (`&amp;`) stand for.
fn vtt_line(line: &str) -> String {
    let line = without_overrides(line);
    let mut out = String::with_capacity(line.len());
    let mut rest = &*line;
    // M6.995: no tag ends behind this point. Looked for once, not from each of a damaged file's `<` to the line's end.
    let tags_end = line
        .rfind('>')
        .map_or(0, |at| line.len().saturating_sub(at));
    while let Some(at) = rest.find(['<', '&']) {
        let (before, after) = rest.split_at_checked(at).unwrap_or((rest, ""));
        out.push_str(before);
        let tag = after
            .strip_prefix('<')
            .filter(|tag| tags_end > 0 && tag.len() >= tags_end)
            // `a < b` is wrong in WebVTT, but it is no tag.
            .filter(|tag| tag.starts_with(|c: char| c.is_ascii_alphanumeric() || "/.".contains(c)))
            .and_then(|tag| tag.split_once('>'));
        if let Some((tag, behind)) = tag {
            match tag.split(['.', ' ', '\t']).next().unwrap_or_default() {
                "rt" => out.push('('),
                "/rt" => out.push(')'),
                _ => {}
            }
            rest = behind;
        } else if let Some((character, behind)) = character_reference(after) {
            out.push(character);
            rest = behind;
        } else {
            let mut characters = after.chars();
            out.extend(characters.next());
            rest = characters.as_str();
        }
    }
    out.push_str(rest);
    out
}

/// The longest character reference looked for, without its `&` and `;`: a number with zeros before it.
const LONGEST_REFERENCE: usize = 32;

/// The character the reference at the start of `text` stands for, and the text behind it: those WebVTT names, and
/// any by its number (`&#233;`, `&#xe9;`).
fn character_reference(text: &str) -> Option<(char, &str)> {
    let reference = text.strip_prefix('&')?;
    // M6.995: not from each `&` to the end of the line.
    let end = reference
        .bytes()
        .take(LONGEST_REFERENCE + 1)
        .position(|byte| byte == b';')?;
    let (name, behind) = reference.split_at_checked(end)?;
    let behind = behind.get(1..)?;
    let character = match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => '\u{a0}',
        "lrm" => '\u{200e}',
        "rlm" => '\u{200f}',
        _ => {
            let number = name.strip_prefix('#')?;
            let code = match number.strip_prefix(['x', 'X']) {
                Some(hex) => u32::from_str_radix(hex, 16),
                None => number.parse(),
            };
            char::from_u32(code.ok()?).filter(|c| !c.is_control())?
        }
    };
    Some((character, behind))
}

/// Parses a text script: each cue line holds a start and an end timecode (`HH:MM:SS:FF`, `HH;MM;SS;FF` at the
/// project's frame rate, or `HH:MM:SS.mmm`) and then the text. A line that does not start with a timecode continues
/// the text of the cue above it on a new line. Empty lines and lines starting with `#` are skipped.
///
/// Encore's own export is read as it is written: a cue number before the two timecodes is skipped, and a lone
/// carriage return inside a cue is a line break (its lines end with CR LF). M6.746: a line such a break begins is
/// always the cue's text, even one that starts with `#` or reads as a cue of its own; and the lines of a cue whose
/// first line is empty, or that is refused (no length), stay with it instead of going to the cue before.
///
/// M6.1584: the lines before the first cue that do not start with a timecode are left out, as Encore leaves them out
/// when Skip is chosen for each (docs/encore-behavior.md 9.139; [`text_script_left_out`] says which). They refused the
/// script ("line 1: expected a start and an end timecode").
pub fn parse_text_script(text: &str, settings: &DiscSettings) -> Result<Vec<Cue>, MenuError> {
    read_text_script(text, settings).map(|(cues, _)| cues)
}

/// A line of a text script that [`parse_text_script`] leaves out (M6.1584): one before the first cue that does not start
/// with a timecode (Encore's "Invalid line found in subtitle script"), or a cue's first line whose cue has no text at all
/// (Encore's "No text found in script line"). Encore asks Skip, Skip All or Cancel for each (docs/encore-behavior.md
/// 9.139).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LeftOutLine {
    /// Its number from 1, as an editor counts lines.
    pub number: usize,
    /// The line, without the spaces around it.
    pub line: String,
    /// A cue's line whose cue has no text (else a line that is no cue).
    pub no_text: bool,
}

/// The lines of a text script that [`parse_text_script`] leaves out ([`LeftOutLine`]): how many of each kind, and the first
/// of each. M6.1594: not each of them, which a large file of lines that are no subtitles had kept (about 40 bytes and an
/// allocation for each, a line of 2 bytes), the import dialog holding them and counting them in each pass.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LeftOut {
    /// How many lines before the first cue are no cue.
    pub strays: usize,
    /// The first of them.
    pub first_stray: Option<LeftOutLine>,
    /// How many cues have no text.
    pub textless: usize,
    /// The first line of the first of them.
    pub first_textless: Option<LeftOutLine>,
}

impl LeftOut {
    /// Whether no line is left out.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.strays == 0 && self.textless == 0
    }

    /// Counts line `number`, `line`, among those left out (`no_text`: a cue's with no text), kept when it is the first of
    /// its kind.
    fn add(&mut self, number: usize, line: &str, no_text: bool) {
        let (count, first) = if no_text {
            (&mut self.textless, &mut self.first_textless)
        } else {
            (&mut self.strays, &mut self.first_stray)
        };
        *count = count.saturating_add(1);
        if first.is_none() {
            *first = Some(LeftOutLine {
                number,
                line: line.to_owned(),
                no_text,
            });
        }
    }
}

/// The lines of a text script that [`parse_text_script`] leaves out ([`LeftOut`]).
///
/// # Errors
///
/// As [`parse_text_script`].
pub fn text_script_left_out(text: &str, settings: &DiscSettings) -> Result<LeftOut, MenuError> {
    read_text_script(text, settings).map(|(_, left_out)| left_out)
}

/// The lines [`text_script_left_out`] says of the subtitle file `path` when it is a text script ([`SubtitleFormat`];
/// none for the other formats).
///
/// # Errors
///
/// When the file cannot be read, is too large, or the script cannot be ([`parse_text_script`]).
pub fn file_lines_left_out(path: &Path, settings: &DiscSettings) -> Result<LeftOut, MenuError> {
    let display = path.display();
    let metadata =
        std::fs::metadata(path).map_err(|e| MenuError::Subtitles(format!("{display}: {e}")))?;
    let limit = u64::try_from(MAX_SRT_BYTES).unwrap_or(u64::MAX);
    if metadata.len() > limit {
        return Err(MenuError::Subtitles(format!(
            "{display}: subtitle file is too large"
        )));
    }
    let bytes = std::fs::read(path).map_err(|e| MenuError::Subtitles(format!("{display}: {e}")))?;
    let text = decode_text(&bytes);
    match SubtitleFormat::detect(path, &text) {
        SubtitleFormat::TextScript => text_script_left_out(&text, settings),
        _ => Ok(LeftOut::default()),
    }
}

/// [`parse_text_script`]'s cues, and the lines it leaves out ([`text_script_left_out`]).
fn read_text_script(text: &str, settings: &DiscSettings) -> Result<(Vec<Cue>, LeftOut), MenuError> {
    if text.len() > MAX_SRT_BYTES {
        return Err(MenuError::Subtitles(
            "script input is too large".to_string(),
        ));
    }
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut read = ScriptRead::default();
    // The cue being read, with the number and the words of its first line, kept once its lines are read if it has text
    // and a length.
    let mut open: Option<(Cue, usize, &str)> = None;
    for (number, raw_line, inside) in script_lines(body) {
        let line = raw_line.trim();
        if line.is_empty() || (!inside && line.starts_with('#')) {
            continue;
        }
        if !inside {
            let (first, rest) = next_token(without_cue_number(line, settings));
            let (second, rest) = next_token(rest);
            if let (Some(start), Some(end)) =
                (script_time(first, settings), script_time(second, settings))
            {
                read.keep(open.take())?;
                let cue = Cue {
                    start,
                    end,
                    text: rest.trim().to_string(),
                    look: disccraft_project::CueLook::default(),
                    image: None,
                };
                open = Some((cue, number, line));
                continue;
            }
        }
        match open.as_mut() {
            Some((cue, ..)) => {
                if !cue.text.is_empty() {
                    cue.text.push('\n');
                }
                cue.text.push_str(line);
            }
            None => read.left_out.add(number, line, false),
        }
    }
    read.keep(open)?;
    read.cues.sort_by_key(|cue| cue.start);
    Ok((read.cues, read.left_out))
}

/// What [`read_text_script`] has read: the cues kept, and the lines left out.
#[derive(Default)]
struct ScriptRead {
    cues: Vec<Cue>,
    left_out: LeftOut,
}

impl ScriptRead {
    /// Keeps a text script's cue when it has text and a length; one with no text is left out, by its first line.
    ///
    /// # Errors
    ///
    /// When there are too many cues.
    fn keep(&mut self, cue: Option<(Cue, usize, &str)>) -> Result<(), MenuError> {
        let Some((cue, number, line)) = cue else {
            return Ok(());
        };
        if cue.text.is_empty() {
            self.left_out.add(number, line, true);
        } else if cue.end > cue.start {
            self.cues.push(cue);
            if self.cues.len() > MAX_CUES {
                return Err(MenuError::Subtitles("too many cues".to_string()));
            }
        }
        Ok(())
    }
}

/// The lines of a script, each with its number from 1 as an editor counts them: CR LF, LF and a lone CR each end
/// a line. The flag is set on a line a lone CR began in a file that has line feeds (Encore's line break inside a
/// text script's cue); a file with carriage returns only has a line on each.
fn script_lines(body: &str) -> impl Iterator<Item = (usize, &str, bool)> {
    let feeds = body.contains('\n');
    body.split('\n')
        .flat_map(move |record| {
            let record = record.strip_suffix('\r').unwrap_or(record);
            record
                .split('\r')
                .enumerate()
                .map(move |(piece, line)| (line, feeds && piece > 0))
        })
        .enumerate()
        .map(|(index, (line, inside))| (index.saturating_add(1), line, inside))
}

/// The first whitespace-separated token of `text` and what follows it.
fn next_token(text: &str) -> (&str, &str) {
    let text = text.trim_start();
    let end = text.find(char::is_whitespace).unwrap_or(text.len());
    text.split_at(end)
}

/// `line` without the cue number Encore writes before the two timecodes; other lines are returned as they are, so
/// that text which merely starts with a number stays text.
fn without_cue_number<'a>(line: &'a str, settings: &DiscSettings) -> &'a str {
    let (number, rest) = next_token(line);
    let (start, after) = next_token(rest);
    let (end, _) = next_token(after);
    let numbered = !number.is_empty()
        && number.chars().all(|c| c.is_ascii_digit())
        && script_time(start, settings).is_some()
        && script_time(end, settings).is_some();
    if numbered { rest } else { line }
}

/// One timecode of a text script: frames at the project's rate, or milliseconds.
fn script_time(token: &str, settings: &DiscSettings) -> Option<Tick> {
    if token.contains(['.', ',']) {
        return parse_srt_time_ticks(token);
    }
    // Only tokens that look like timecodes; text that happens to start with digits is not one.
    if token.chars().filter(|c| *c == ':' || *c == ';').count() != 3 {
        return None;
    }
    parse_time(token, settings).ok()
}

/// One subtitle of an image script or a FAB image script: when it is shown, its picture, and where it stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ImageScriptCue {
    /// First tick at which it is shown.
    pub start: Tick,
    /// First tick at which it is no longer shown.
    pub end: Tick,
    /// The picture file.
    pub picture: std::path::PathBuf,
    /// Left, top, right and bottom in the frame's pixels.
    pub area: [u16; 4],
}

/// Where a picture stands when an image script has no `Display_Area`: from the frame's top left corner, as far as
/// the frame goes.
const WHOLE_FRAME: [u16; 4] = [0, 0, u16::MAX, u16::MAX];

/// Reads an image script or a FAB image script file (`fab`), as Encore's Timeline ▸ Import Subtitles ▸ Image
/// Script / FAB Image Script. A FAB script's pictures are in `folder` (the script's own folder when `None`).
///
/// # Errors
///
/// When the file cannot be read, is too large, or does not follow the format.
pub fn read_image_script(
    path: &Path,
    fab: bool,
    folder: Option<&Path>,
    settings: &DiscSettings,
) -> Result<Vec<ImageScriptCue>, MenuError> {
    let display = path.display();
    let metadata =
        std::fs::metadata(path).map_err(|e| MenuError::Subtitles(format!("{display}: {e}")))?;
    if metadata.len() > u64::try_from(MAX_SRT_BYTES).unwrap_or(u64::MAX) {
        return Err(MenuError::Subtitles(format!(
            "{display}: script is too large"
        )));
    }
    let bytes = std::fs::read(path).map_err(|e| MenuError::Subtitles(format!("{display}: {e}")))?;
    let text = decode_text(&bytes);
    let base = path.parent().unwrap_or_else(|| Path::new(""));
    let cues = if fab {
        parse_fab_script(&text, settings, folder.unwrap_or(base))
    } else {
        parse_image_script(&text, settings, base)
    };
    cues.map_err(|e| MenuError::Subtitles(format!("{display}: {e}")))
}

/// Parses an image script (Adobe Encore DVD 2.0 User Guide, "Structure of image scripts"): a `Display_Area (left
/// top right bottom)` line (where every picture stands, in the frame's pixels), a `Directory <folder>` line (where
/// the pictures are), then one subtitle a line: `number start end file`, separated by spaces or tabs. Timecodes
/// are read as in a text script (no leading zeros needed).
///
/// A folder that is not absolute is taken from `base` (the script's folder), and so are the pictures when there
/// is no Directory line. Other header lines before the first subtitle (such as `Contrast (...)`) and lines that
/// start with `#` are skipped.
///
/// # Errors
///
/// When the input is too large, the display area is not four numbers that make a box, a line after the first
/// subtitle is not a subtitle, or there are too many.
pub fn parse_image_script(
    text: &str,
    settings: &DiscSettings,
    base: &Path,
) -> Result<Vec<ImageScriptCue>, MenuError> {
    if text.len() > MAX_SRT_BYTES {
        return Err(MenuError::Subtitles(
            "script input is too large".to_string(),
        ));
    }
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut area = WHOLE_FRAME;
    let mut directory = base.to_path_buf();
    let mut cues = Vec::new();
    for (number, raw_line, _) in script_lines(body) {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let (keyword, rest) = next_token(line);
        if keyword.eq_ignore_ascii_case("Display_Area") {
            area = parse_area(rest).ok_or_else(|| {
                MenuError::Subtitles(format!(
                    "line {number}: Display_Area must be four numbers (left top right bottom) that make a box"
                ))
            })?;
            continue;
        }
        if keyword.eq_ignore_ascii_case("Directory") {
            directory = base.join(unquoted(rest.trim()));
            continue;
        }
        let (start, after_start) = next_token(rest);
        let (end, file) = next_token(after_start);
        let numbered = !keyword.is_empty() && keyword.chars().all(|c| c.is_ascii_digit());
        match (
            numbered,
            script_time(start, settings),
            script_time(end, settings),
        ) {
            (true, Some(start), Some(end)) if !file.trim().is_empty() => {
                if end > start {
                    cues.push(ImageScriptCue {
                        start,
                        end,
                        picture: directory.join(unquoted(file.trim())),
                        area,
                    });
                }
            }
            // A header line this reader does not use.
            _ if cues.is_empty() => {}
            _ => {
                return Err(MenuError::Subtitles(format!(
                    "line {number}: expected a number, a start and an end timecode, and a picture file"
                )));
            }
        }
        if cues.len() > MAX_CUES {
            return Err(MenuError::Subtitles("too many cues".to_string()));
        }
    }
    cues.sort_by_key(|cue| cue.start);
    Ok(cues)
}

/// Parses a FAB image script (Adobe Encore DVD 2.0 User Guide, "Structure of FAB image scripts"): one subtitle a
/// line, `file start end left top right bottom`, separated by spaces or tabs, the place in the frame's pixels.
/// The pictures are in `folder`. Lines that start with `#` and header lines with a parenthesis before the first
/// subtitle are skipped.
///
/// # Errors
///
/// When the input is too large, a line is not a subtitle, its place is not a box, or there are too many.
pub fn parse_fab_script(
    text: &str,
    settings: &DiscSettings,
    folder: &Path,
) -> Result<Vec<ImageScriptCue>, MenuError> {
    if text.len() > MAX_SRT_BYTES {
        return Err(MenuError::Subtitles(
            "script input is too large".to_string(),
        ));
    }
    let body = text.strip_prefix('\u{feff}').unwrap_or(text);
    let mut cues = Vec::new();
    for (number, raw_line, _) in script_lines(body) {
        let line = raw_line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let tokens: Vec<&str> = line.split_whitespace().collect();
        // The file name may hold spaces: the last six fields are the times and the place.
        let parsed = tokens
            .len()
            .checked_sub(6)
            .filter(|at| *at > 0)
            .and_then(|at| {
                let fields = tokens.get(at..)?;
                let start = script_time(fields.first()?, settings)?;
                let end = script_time(fields.get(1)?, settings)?;
                let area = parse_area(&fields.get(2..)?.join(" "))?;
                Some((tokens.get(..at)?.join(" "), start, end, area))
            });
        match parsed {
            Some((file, start, end, area)) => {
                if end > start {
                    cues.push(ImageScriptCue {
                        start,
                        end,
                        picture: folder.join(unquoted(&file)),
                        area,
                    });
                }
            }
            None if cues.is_empty() && line.contains('(') => {}
            None => {
                return Err(MenuError::Subtitles(format!(
                    "line {number}: expected a picture file, a start and an end timecode, and left top right bottom"
                )));
            }
        }
        if cues.len() > MAX_CUES {
            return Err(MenuError::Subtitles("too many cues".to_string()));
        }
    }
    cues.sort_by_key(|cue| cue.start);
    Ok(cues)
}

/// Four numbers (left top right bottom), in parentheses or not, that make a box of some size.
fn parse_area(text: &str) -> Option<[u16; 4]> {
    let numbers: Vec<u16> = text
        .split(|c: char| c.is_whitespace() || c == '(' || c == ')' || c == ',')
        .filter(|token| !token.is_empty())
        .map(|token| token.parse().ok())
        .collect::<Option<_>>()?;
    match numbers.as_slice() {
        [left, top, right, bottom] if left < right && top < bottom => {
            Some([*left, *top, *right, *bottom])
        }
        _ => None,
    }
}

/// A path without the quotes around it.
fn unquoted(text: &str) -> &str {
    text.strip_prefix('"')
        .and_then(|inner| inner.strip_suffix('"'))
        .unwrap_or(text)
}

/// Writes cues as SRT (subtitle export). Picture subtitles have no text and are left out. M6.746: an empty line
/// ends a cue in SRT, so a cue's empty lines are left out (as reading an SRT leaves them out), and a cue with no
/// text is not written; they split the cue in two, and the file did not read back. M6.834: a cue's own place goes in
/// front of its text (`{\an8}`: at the top).
pub fn write_srt(cues: &[Cue]) -> String {
    let mut out = String::new();
    let mut number = 0usize;
    for cue in cues.iter().filter(|cue| cue.image.is_none()) {
        let lines: Vec<&str> = cue
            .text
            .lines()
            .filter(|line| !line.trim().is_empty())
            .collect();
        if lines.is_empty() {
            continue;
        }
        number = number.saturating_add(1);
        out.push_str(&format!(
            "{number}\r\n{} --> {}\r\n{}{}\r\n\r\n",
            srt_time(cue.start),
            srt_time(cue.end),
            crate::subtitle::place_tag(&cue.look),
            lines.join("\r\n")
        ));
    }
    out
}

/// Writes cues as the text script Encore CS6 exports (Timeline ▸ Export Subtitles ▸ Text Script), so that the file
/// goes back into Encore: UTF-16 LE with a byte-order mark, one cue a line as `number start end text` with
/// timecodes at the project's frame rate, CR LF between cues and a lone CR for a line break inside one. Picture
/// subtitles have no text and are left out.
pub fn write_text_script(cues: &[Cue], settings: &DiscSettings) -> Vec<u8> {
    let mut text = String::new();
    for (index, cue) in cues.iter().filter(|cue| cue.image.is_none()).enumerate() {
        text.push_str(&format!(
            "{} {} {} {}\r\n",
            index.saturating_add(1),
            format_time(cue.start, settings),
            format_time(cue.end, settings),
            cue.text.replace("\r\n", "\r").replace('\n', "\r")
        ));
    }
    let mut out = vec![0xFF, 0xFE];
    for unit in text.encode_utf16() {
        out.extend_from_slice(&unit.to_le_bytes());
    }
    out
}

fn srt_time(tick: Tick) -> String {
    let ms = u64::try_from(tick.0.max(0)).unwrap_or(0) / crate::subtitle::TICKS_PER_MS;
    format!(
        "{:02}:{:02}:{:02},{:03}",
        ms / 3_600_000,
        ms / 60_000 % 60,
        ms / 1000 % 60,
        ms % 1000
    )
}

#[cfg(test)]
mod tests {
    use super::{
        LeftOut, LeftOutLine, SubtitleFormat, decode_text, parse_fab_script, parse_image_script,
        parse_text_script, parse_vtt, read_subtitles, text_script_left_out, vtt_line, write_srt,
        write_text_script,
    };
    use crate::subtitle::{Cue, parse_srt};
    use disccraft_project::{DiscSettings, Tick, VideoStandard, parse_time};
    use std::error::Error;
    use std::path::Path;

    const MS: i64 = 254_016_000;

    /// The image script of the Encore DVD 2.0 User Guide's example: the display area and the folder from the
    /// header, one picture a line; timecodes without leading zeros; a relative folder from the script's.
    #[test]
    fn image_script_reads_the_guides_example() -> Result<(), Box<dyn Error>> {
        let settings = DiscSettings::default();
        let text = "Display_Area (000 000 720 480)\r\n\
                    Directory C:\\Subtitles\\Image Files\\Caption Inc Images\\\r\n\
                    1 00;00;02;02 00;00;03;15 CATTALESS001.TIF\r\n\
                    2 0;0;5;18\t00;00;09;20\tCATTALESS002.TIF\r\n";
        let cues = parse_image_script(text, &settings, Path::new("scripts"))?;
        assert_eq!(cues.len(), 2);
        let first = cues.first().ok_or("cue")?;
        assert_eq!(first.area, [0, 0, 720, 480]);
        assert_eq!(first.start, parse_time("00;00;02;02", &settings)?);
        assert_eq!(first.end, parse_time("00;00;03;15", &settings)?);
        if cfg!(windows) {
            assert_eq!(
                first.picture,
                Path::new("C:\\Subtitles\\Image Files\\Caption Inc Images\\CATTALESS001.TIF")
            );
        }
        let second = cues.get(1).ok_or("cue")?;
        assert_eq!(second.start, parse_time("00;00;05;18", &settings)?);
        // No Directory line: the pictures are beside the script; other header lines are skipped.
        let cues = parse_image_script(
            "Contrast (15 15 15 0)\n1 00;00;01;00 00;00;02;00 \"sub 1.png\"\n",
            &settings,
            Path::new("scripts"),
        )?;
        assert_eq!(
            cues.first().map(|cue| (cue.picture.clone(), cue.area)),
            Some((Path::new("scripts").join("sub 1.png"), super::WHOLE_FRAME))
        );
        // A display area that is not a box, and a broken line after the first subtitle, are refused.
        assert!(
            parse_image_script("Display_Area (10 0 10 480)\n", &settings, Path::new("")).is_err()
        );
        let broken = "1 00;00;01;00 00;00;02;00 a.png\nbroken\n";
        assert!(parse_image_script(broken, &settings, Path::new("")).is_err());
        Ok(())
    }

    /// The FAB image script of the Encore DVD 2.0 User Guide's example: each picture with its own place, in the
    /// folder asked for; a file name with spaces; PAL timecodes with colons.
    #[test]
    fn fab_script_reads_the_guides_example() -> Result<(), Box<dyn Error>> {
        let settings = DiscSettings::default();
        let text = "RACE001.TIF 00;00;02;02 00;00;03;15 000 000 720 480\n\
                    RACE002.TIF\t00;00;05;18\t00;00;09;20\t10 400 710 470\n";
        let cues = parse_fab_script(text, &settings, Path::new("pics"))?;
        assert_eq!(cues.len(), 2);
        assert_eq!(
            cues.iter().map(|cue| cue.area).collect::<Vec<_>>(),
            vec![[0, 0, 720, 480], [10, 400, 710, 470]]
        );
        assert_eq!(
            cues.get(1).map(|cue| cue.picture.clone()),
            Some(Path::new("pics").join("RACE002.TIF"))
        );
        assert_eq!(
            cues.get(1).map(|cue| cue.end),
            Some(parse_time("00;00;09;20", &settings)?)
        );
        let pal = DiscSettings {
            standard: VideoStandard::Pal,
            ..DiscSettings::default()
        };
        let line = "my sub 1.png 00:00:01:00 00:00:02:12 0 0 720 576\n";
        let cues = parse_fab_script(line, &pal, Path::new(""))?;
        assert_eq!(
            cues.first().map(|cue| (cue.picture.clone(), cue.end)),
            Some((Path::new("my sub 1.png").to_path_buf(), Tick(2480 * MS)))
        );
        // Too few fields, or a place that is not a box.
        for bad in [
            "a.png 00;00;01;00 00;00;02;00 0 0 720\n",
            "a.png 00;00;01;00 00;00;02;00 0 0 0 480\n",
        ] {
            assert!(
                parse_fab_script(bad, &settings, Path::new("")).is_err(),
                "{bad}"
            );
        }
        Ok(())
    }

    #[test]
    fn webvtt_skips_header_notes_and_settings() -> Result<(), Box<dyn Error>> {
        let text = "WEBVTT - demo\n\nNOTE written by hand\n\nSTYLE\n::cue { color: red }\n\nintro\n00:01.000 --> 00:03.500 align:start\nこんにちは\n\n00:00:04.000 --> 00:00:05.000\n<i>second</i>\n";
        let cues = parse_vtt(text)?;
        assert_eq!(cues.len(), 2);
        assert_eq!(
            cues.first().map(|cue| (cue.start, cue.end)),
            Some((Tick(1000 * MS), Tick(3500 * MS)))
        );
        assert_eq!(
            cues.first().map(|cue| cue.text.as_str()),
            Some("こんにちは")
        );
        assert_eq!(cues.get(1).map(|cue| cue.text.as_str()), Some("second"));
        Ok(())
    }

    #[test]
    fn text_script_uses_frames_and_continues_lines() -> Result<(), Box<dyn Error>> {
        let settings = DiscSettings {
            standard: VideoStandard::Pal,
            ..DiscSettings::default()
        };
        let text = "# comment\n00:00:01:00 00:00:02:12 First line\nsecond line\n00:00:03:00\t00:00:04:00\tNext\n";
        let cues = parse_text_script(text, &settings)?;
        assert_eq!(cues.len(), 2);
        let first = cues.first().ok_or("cue")?;
        assert_eq!(first.text, "First line\nsecond line");
        assert_eq!(first.start, Tick(1000 * MS));
        // 2 seconds and 12 frames at 25 fps.
        assert_eq!(first.end, Tick(2480 * MS));
        // M6.1584: a line before the first cue that is none is left out, as Encore's Skip (it was refused).
        assert!(parse_text_script("not a cue\n", &settings)?.is_empty());
        Ok(())
    }

    /// M6.1584, Encore CS6 2026-12-27 (docs/encore-behavior.md 9.139): the lines Encore asks Skip, Skip All or Cancel of
    /// are what is left out: a line before the first cue with no timecodes ("Invalid line found in subtitle script"),
    /// and a cue's line whose cue has no text ("No text found in script line"); the cues are what Encore imports after
    /// Skip. The lines after a cue are its text, and empty lines are skipped without a word, as in Encore. Before, the
    /// first line refused the script.
    #[test]
    fn the_lines_encore_asks_of_are_left_out() -> Result<(), Box<dyn Error>> {
        let settings = DiscSettings::default();
        let left = |number: usize, line: &str, no_text: bool| LeftOutLine {
            number,
            line: line.to_owned(),
            no_text,
        };
        // M6.1594: how many of each kind, and the first of each.
        let strays = |count: usize, first: LeftOutLine| LeftOut {
            strays: count,
            first_stray: Some(first),
            ..LeftOut::default()
        };
        let texts =
            |cues: &[Cue]| -> Vec<String> { cues.iter().map(|cue| cue.text.clone()).collect() };
        let mixed = "garbage first\n00:00:01:00 00:00:02:00 Hello\ncontinued text\n00:00:03:00 00:00:04:00 World\nxx\n";
        assert_eq!(
            texts(&parse_text_script(mixed, &settings)?),
            ["Hello\ncontinued text", "World\nxx"]
        );
        assert_eq!(
            text_script_left_out(mixed, &settings)?,
            strays(1, left(1, "garbage first", false))
        );
        let no_text =
            "00:00:01:00 00:00:02:00 A\n\n00:00:03:00 00:00:04:00\n00:00:05:00 00:00:06:00 C\n";
        assert_eq!(texts(&parse_text_script(no_text, &settings)?), ["A", "C"]);
        assert_eq!(
            text_script_left_out(no_text, &settings)?,
            LeftOut {
                textless: 1,
                first_textless: Some(left(3, "00:00:03:00 00:00:04:00", true)),
                ..LeftOut::default()
            }
        );
        let none = "this is not a subtitle script\nhello world\n";
        assert!(parse_text_script(none, &settings)?.is_empty());
        assert_eq!(
            text_script_left_out(none, &settings)?,
            strays(2, left(1, "this is not a subtitle script", false))
        );
        assert!(text_script_left_out("", &settings)?.is_empty());
        // A line after a cue's line with no text is its text in DiscCraft (M6.746). Encore asks No text found of the cue
        // and then Invalid line of the text: not followed, as a disc built of such a script would change (backlog).
        let below = "00:00:03:00 00:00:04:00\nBody\n00:00:05:00 00:00:06:00 C\n";
        assert_eq!(texts(&parse_text_script(below, &settings)?), ["Body", "C"]);
        assert!(text_script_left_out(below, &settings)?.is_empty());
        Ok(())
    }

    /// M6.1594: a script as large as one is read, of lines that are no subtitles (a text file that is none), is counted
    /// and its first line kept: every line was kept (some 40 bytes and an allocation for each line of 2 bytes), and the
    /// import dialog held them all. So are subtitles with no text, which the most subtitles of a script do not count.
    #[test]
    fn a_large_file_of_lines_left_out_keeps_their_count_and_the_first() -> Result<(), Box<dyn Error>>
    {
        let settings = DiscSettings::default();
        let lines = crate::subtitle::MAX_SRT_BYTES / 2 - 1;
        let script = "x\n".repeat(lines);
        assert!(parse_text_script(&script, &settings)?.is_empty());
        let left_out = text_script_left_out(&script, &settings)?;
        let first = LeftOutLine {
            number: 1,
            line: "x".to_owned(),
            no_text: false,
        };
        assert_eq!(
            (left_out.strays, left_out.first_stray, left_out.textless),
            (lines, Some(first), 0)
        );
        let cue = "00:00:01:00 00:00:02:00\n";
        let cues = crate::subtitle::MAX_SRT_BYTES / cue.len() - 1;
        let script = format!("{}00:00:03:00 00:00:04:00 Last\n", cue.repeat(cues));
        assert_eq!(parse_text_script(&script, &settings)?.len(), 1);
        let left_out = text_script_left_out(&script, &settings)?;
        assert_eq!((left_out.strays, left_out.textless), (0, cues));
        assert_eq!(left_out.first_textless.map(|first| first.number), Some(1));
        Ok(())
    }

    /// The export is what Encore CS6 writes, byte for byte (measured 2026-11-15), and reads back the same.
    #[test]
    fn text_script_is_written_as_encore_writes_it() -> Result<(), Box<dyn Error>> {
        let settings = DiscSettings::default();
        let cues = parse_text_script(
            "00;00;02;00 00;00;04;00 A\nCCCAA\n00;00;06;00 00;00;08;00 BBB\n",
            &settings,
        )?;
        let bytes = write_text_script(&cues, &settings);
        let expected =
            "\u{feff}1 00;00;02;00 00;00;04;00 A\rCCCAA\r\n2 00;00;06;00 00;00;08;00 BBB\r\n";
        let units: Vec<u8> = expected.encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(bytes, units);
        let back = parse_text_script(&decode_text(&bytes), &settings)?;
        assert_eq!(back.len(), 2);
        assert_eq!(back.first().ok_or("cue")?.text, "A\nCCCAA");
        Ok(())
    }

    #[test]
    fn text_script_reads_what_encore_exports() -> Result<(), Box<dyn Error>> {
        // A number, two drop-frame timecodes and the text; CR LF between cues and a lone CR inside one.
        let settings = DiscSettings::default();
        let text =
            "\u{feff}1 00;00;02;00 00;00;04;00 A\rCCCAA\r\n2 00;00;06;00 00;00;08;00 BBB\r\n";
        let cues = parse_text_script(text, &settings)?;
        assert_eq!(cues.len(), 2);
        let first = cues.first().ok_or("cue")?;
        assert_eq!(first.text, "A\nCCCAA");
        assert_eq!(first.start, parse_time("00;00;02;00", &settings)?);
        assert_eq!(first.end, parse_time("00;00;04;00", &settings)?);
        let second = cues.get(1).ok_or("cue")?;
        assert_eq!(second.text, "BBB");
        // A line of text that starts with a number is still text.
        let cues = parse_text_script("00;00;01;00 00;00;02;00 One\n2 more lines\n", &settings)?;
        assert_eq!(cues.first().ok_or("cue")?.text, "One\n2 more lines");
        Ok(())
    }

    /// M6.746: what DiscCraft exports reads back as the same cues. An empty line inside a cue split it in the SRT
    /// (the second half had no timing line, so the file did not read back), and a text script's line after a lone
    /// CR that starts with `#` or reads as a cue went missing or became a cue of its own.
    #[test]
    fn exported_subtitles_read_back_the_same() -> Result<(), Box<dyn Error>> {
        let settings = DiscSettings::default();
        // Whole frames, so the text script's timecodes keep the times.
        let frames = |count: i64| Tick(count * 1001 * MS / 30);
        let cue = |start: i64, text: &str| super::Cue {
            start: frames(start),
            end: frames(start + 30),
            text: text.to_string(),
            look: disccraft_project::CueLook::default(),
            image: None,
        };
        let texts = [
            "first\n\nafter an empty line",
            "",
            "line\n#not a comment",
            "line\n1 00;00;01;00 00;00;02;00 not a cue",
            "2 numbers first",
            "last",
        ];
        let cues: Vec<super::Cue> = texts
            .iter()
            .enumerate()
            .map(|(index, text)| cue(i64::try_from(index).unwrap_or(0) * 60, text))
            .collect();
        let shown: Vec<(Tick, String)> = cues
            .iter()
            .filter(|cue| !cue.text.is_empty())
            .map(|cue| (cue.start, cue.text.replace("\n\n", "\n")))
            .collect();
        let srt = write_srt(&cues);
        assert!(srt.starts_with("1\r\n"), "{srt}");
        assert!(
            srt.contains("\r\n\r\n5\r\n"),
            "numbered without the empty cue: {srt}"
        );
        let back = parse_srt(&srt)?;
        let read: Vec<(Tick, String)> = back.iter().map(|c| (c.start, c.text.clone())).collect();
        assert_eq!(read, shown);
        let script = write_text_script(&cues, &settings);
        let back = parse_text_script(&decode_text(&script), &settings)?;
        let read: Vec<(Tick, String)> = back.iter().map(|c| (c.start, c.text.clone())).collect();
        assert_eq!(read, shown);
        // A cue whose first line is empty keeps the lines after it; a cue with no length takes its own lines away
        // with it instead of giving them to the cue before.
        let text = "1 00;00;01;00 00;00;02;00 One\r\n2 00;00;03;00 00;00;04;00 \rTwo\r\n\
                    3 00;00;05;00 00;00;05;00 none\rgone\r\n";
        let back = parse_text_script(text, &settings)?;
        let read: Vec<&str> = back.iter().map(|c| c.text.as_str()).collect();
        assert_eq!(read, ["One", "Two"]);
        Ok(())
    }

    /// M6.746: an error names the line an editor shows: CR LF is one line end (it counted as two).
    #[test]
    fn script_errors_name_the_line() {
        let settings = DiscSettings::default();
        fn error<T>(result: Result<T, crate::MenuError>) -> String {
            result
                .err()
                .map(|error| error.to_string())
                .unwrap_or_default()
        }
        let text = "1 00;00;01;00 00;00;02;00 a.png\r\n\r\nbroken\r\n";
        assert!(
            error(parse_image_script(text, &settings, Path::new(""))).contains("line 3:"),
            "{}",
            error(parse_image_script(text, &settings, Path::new("")))
        );
        let text = "a.png 00;00;01;00 00;00;02;00 0 0 720 480\r\nbroken\r\n";
        assert!(error(parse_fab_script(text, &settings, Path::new(""))).contains("line 2:"));
        // M6.1584: a text script's line that is no cue is left out (Encore's Skip), told by its number.
        let left_out = text_script_left_out("# note\r\n\r\nno cue\r\n", &settings);
        let numbers = left_out.map(|left_out| {
            let first = left_out.first_stray.map(|line| line.number);
            (left_out.strays, first)
        });
        assert_eq!(numbers.ok(), Some((1, Some(3))));
        // A file with carriage returns only has a line on each.
        let cues = parse_text_script(
            "00;00;01;00 00;00;02;00 A\r00;00;03;00 00;00;04;00 B\r",
            &settings,
        );
        assert_eq!(cues.map(|cues| cues.len()).unwrap_or(0), 2);
    }

    #[test]
    fn shift_jis_and_utf16_are_decoded() {
        // 「字幕」 in Shift_JIS.
        assert_eq!(decode_text(&[0x8E, 0x9A, 0x96, 0x8B]), "字幕");
        // UTF-16LE with a byte-order mark.
        assert_eq!(decode_text(&[0xFF, 0xFE, 0x57, 0x5B, 0x55, 0x5E]), "字幕");
        assert_eq!(decode_text("字幕".as_bytes()), "字幕");
    }

    /// M6.808: the older encodings of other languages were all read as Shift_JIS.
    #[test]
    fn older_encodings_are_told_apart() {
        let srt = |lines: &[&str]| {
            let mut file = String::new();
            for (index, line) in lines.iter().enumerate() {
                file.push_str(&format!(
                    "{}\r\n00:00:0{index},000 --> 00:00:0{index},900\r\n{line}\r\n\r\n",
                    index + 1
                ));
            }
            file
        };
        use encoding_rs as e;
        for (encoding, lines) in [
            (
                e::WINDOWS_1252,
                ["Où étiez-vous hier soir ?", "J'étais à la fête, voilà."],
            ),
            (
                e::WINDOWS_1252,
                ["Ich möchte nach Hause.", "Das heißt, später natürlich."],
            ),
            (
                e::WINDOWS_1252,
                ["¿Dónde está el niño?", "Mañana será otro día."],
            ),
            (
                e::WINDOWS_1251,
                ["Где ты был вчера вечером?", "Я был дома, смотрел кино."],
            ),
            (e::GBK, ["你昨天晚上去哪里了？", "我在家里看了一部电影。"]),
            (e::BIG5, ["你昨天晚上去哪裡了？", "我在家裡看了一部電影。"]),
            (
                e::EUC_KR,
                ["어젯밤에 어디 있었어요?", "집에서 영화를 봤습니다."],
            ),
            (
                e::EUC_JP,
                ["昨日の夜はどこにいたの？", "家で映画を見ていました。"],
            ),
            (
                e::SHIFT_JIS,
                ["昨日の夜はどこにいたの？", "家で映画を見ていました。"],
            ),
            (e::SHIFT_JIS, ["ハイ", "1234567890 abcdefghijklmn"]),
            (e::SHIFT_JIS, ["東京駅", "第一章"]),
            (
                e::WINDOWS_1252,
                ["“It’s fine,” he said…", "Don’t – please."],
            ),
        ] {
            let text = srt(&lines);
            let (bytes, _, lost) = encoding.encode(&text);
            assert!(!lost);
            assert_eq!(decode_text(&bytes), text, "{}", encoding.name());
        }
        // One damaged character does not make a UTF-8 file one in another encoding.
        let mut bytes = srt(&["昨日の夜はどこにいたの？", "家で映画を見ていました。"]).into_bytes();
        bytes.extend_from_slice(b"\xE3\x81");
        assert!(decode_text(&bytes).contains("家で映画を見ていました。"));
    }

    /// M6.808: WebVTT's tags and character references came out as text.
    #[test]
    fn webvtt_text_loses_its_tags() -> Result<(), Box<dyn Error>> {
        let cues = parse_vtt(
            "WEBVTT\n\n00:01.000 --> 00:02.000 line:0 align:start\n\
             <v Bob>Hi &amp; <c.red.big>bye</c></v> &lt;3\n<00:01.500><i>later</i> a < b && c\n\n\
             00:03.000 --> 00:04.000\n<ruby>漢字<rt>かんじ</rt></ruby>&nbsp;&#233;&#xe9; &unknown;\n\
             00:05.000 --> 00:06.000\n<lang en>no empty line</lang>\n",
        )?;
        let texts: Vec<&str> = cues.iter().map(|cue| cue.text.as_str()).collect();
        assert_eq!(
            texts,
            [
                "Hi & bye <3\nlater a < b && c",
                "漢字(かんじ)\u{a0}éé &unknown;",
                "no empty line"
            ]
        );
        Ok(())
    }

    #[test]
    fn formats_are_detected_by_content_then_extension() {
        assert_eq!(
            SubtitleFormat::detect(Path::new("a.txt"), "WEBVTT\n"),
            SubtitleFormat::WebVtt
        );
        assert_eq!(
            SubtitleFormat::detect(Path::new("a.srt"), "1\n"),
            SubtitleFormat::Srt
        );
        assert_eq!(
            SubtitleFormat::detect(Path::new("a.txt"), "1\n00:00:01,000 --> 00:00:02,000\nx\n"),
            SubtitleFormat::Srt
        );
        assert_eq!(
            SubtitleFormat::detect(Path::new("a.txt"), "00:00:01:00 00:00:02:00 x"),
            SubtitleFormat::TextScript
        );
    }

    /// M6.1533: a subtitle file that cannot be read says why with its name, and no more: the words "invalid menu"
    /// came before it, and again after the name (the window, the command line and the project check said a menu was
    /// wrong).
    #[test]
    fn a_subtitle_file_that_cannot_be_read_says_why() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("subs-unread")?;
        let path = dir.join("broken.srt");
        std::fs::write(&path, "no timing\nhere\n")?;
        let ntsc = DiscSettings::default();
        let said = |path: &Path| {
            read_subtitles(path, &ntsc)
                .err()
                .map(|error| error.to_string())
        };
        assert_eq!(
            said(&path),
            Some(format!("{}: block 1: missing timing line", path.display()))
        );
        let gone = dir.join("gone.srt");
        let words = said(&gone).unwrap_or_default();
        assert!(
            words.starts_with(&format!("{}: ", gone.display())) && !words.contains("invalid menu"),
            "{words}"
        );
        Ok(())
    }

    /// M6.1376: a subtitle file read again while it stays as it is, with the same settings, is not read again (after
    /// each edit of a project of 200 timelines with a subtitle track each, the window read all 200 files).
    #[test]
    fn a_file_asked_again_is_not_read_again() -> Result<(), Box<dyn Error>> {
        let dir = disccraft_test_support::TempDir::new("subs-again")?;
        let path = dir.join("cues.txt");
        std::fs::write(&path, "00:00:01:00 00:00:02:00 One\n")?;
        let ntsc = DiscSettings::default();
        let first = read_subtitles(&path, &ntsc)?;
        assert_eq!(first.len(), 1);
        let before = super::subtitle_file_reads();
        for _ in 0..50 {
            assert_eq!(read_subtitles(&path, &ntsc)?, first);
        }
        assert_eq!(
            super::subtitle_file_reads() - before,
            0,
            "the file was read again"
        );
        // A text script's frames are read again at another rate, and a file that changes is read again.
        let pal = DiscSettings {
            standard: VideoStandard::Pal,
            ..DiscSettings::default()
        };
        assert_eq!(read_subtitles(&path, &pal)?.len(), 1);
        assert_eq!(super::subtitle_file_reads() - before, 1);
        std::fs::write(&path, "00:00:01:00 00:00:03:00 Two words\n")?;
        let changed = read_subtitles(&path, &ntsc)?;
        assert_eq!(
            changed.first().map(|cue| cue.text.as_str()),
            Some("Two words")
        );
        assert_eq!(super::subtitle_file_reads() - before, 2);
        Ok(())
    }

    #[test]
    fn a_shift_jis_srt_file_reads_and_round_trips() -> Result<(), Box<dyn Error>> {
        let dir = std::env::temp_dir().join(format!("disccraft-subs-{}", std::process::id()));
        std::fs::create_dir_all(&dir)?;
        let path = dir.join("ja.srt");
        let mut bytes = b"1\r\n00:00:01,000 --> 00:00:02,500\r\n".to_vec();
        bytes.extend_from_slice(&[0x8E, 0x9A, 0x96, 0x8B]);
        bytes.extend_from_slice(b"\r\n\r\n");
        std::fs::write(&path, &bytes)?;
        let cues = read_subtitles(&path, &DiscSettings::default())?;
        assert_eq!(cues.first().map(|cue| cue.text.as_str()), Some("字幕"));
        // Exported SRT reads back the same.
        assert_eq!(parse_srt(&write_srt(&cues))?, cues);
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }

    /// M6.995: subtitle files with lines lost, doubled and cut off and with numbers past any time, and with a line of
    /// nothing but marks that open something: WebVTT's `<` and `&` each looked for their end through the rest of the
    /// line, minutes for a file of a megabyte.
    #[test]
    fn damaged_lines_and_long_runs_of_marks_are_read_at_once() {
        use disccraft_test_support::hostile::for_each_text_damage;
        let settings = DiscSettings::default();
        let vtt = "WEBVTT

STYLE
::cue(.y) { color: #ff0; }

00:01.000 --> 00:03.500 line:10% align:start
<c.y>A</c> &amp; <i>b</i> &#233;
";
        let srt = "1
00:00:01,000 --> 00:00:02,500
{\\an8}<font color=\"#ff0000\">A</font> <i>b</i>
";
        let script = "00:00:01:00 00:00:02:12 A &lt; <i>b</i>
";
        for_each_text_damage(vtt, 2_000, |_, bytes| {
            let _ = parse_vtt(&decode_text(bytes));
        });
        for_each_text_damage(srt, 2_000, |_, bytes| {
            let _ = parse_srt(&decode_text(bytes));
        });
        for_each_text_damage(script, 2_000, |_, bytes| {
            let _ = parse_text_script(&decode_text(bytes), &settings);
        });
        for mark in ["<", "<a", "</", "&", "&#", "{\\", "<a>", "&;"] {
            let long = mark.repeat(1_000_000 / mark.len());
            let effort = disccraft_test_support::Effort::start();
            let cues = parse_vtt(&format!("WEBVTT\n\n00:01.000 --> 00:02.000\n{long} end\n"));
            effort.assert_within(std::time::Duration::from_secs(2), mark);
            assert!(
                cues.is_ok_and(|cues| cues.len() == 1 && cues[0].text.ends_with("end")),
                "{mark:?}"
            );
        }
        // A tag and a reference far behind others that do not end are still read.
        assert_eq!(vtt_line("a < b &c <i>d</i> <e &amp;"), "a < b &c d <e &");
        assert_eq!(vtt_line("&#0000000000000065;&x;<b>"), "A&x;");
    }

    /// M6.678: subtitle files from outside are hostile (AGENTS.md rule 1): variants of each format DiscCraft reads
    /// itself (SRT, WebVTT, Encore's text, image and FAB image scripts, with their text decoding) read without a
    /// panic or a hang, and timecodes past any time are refused or kept within the time type.
    #[test]
    fn hostile_subtitle_files_never_panic() {
        let ntsc = DiscSettings::default();
        let pal = DiscSettings {
            standard: VideoStandard::Pal,
            ..DiscSettings::default()
        };
        let samples = [
            "1
00:00:01,000 --> 00:00:02,500
Hello
world

2
00:00:03,000 --> 00:00:04,000
<i>Two</i>
",
            "WEBVTT - demo

NOTE x

intro
00:01.000 --> 00:03.500 align:start
こんにちは

00:00:04.000 --> 00:00:05.000
B
",
            "# c
00:00:01:00 00:00:02:12 First line
second line
00;00;03;00	00;00;04;00	Next
",
            "Display_Area (000 000 720 480)
Directory sub
1 00;00;02;02 00;00;03;15 A.TIF
2 0;0;5;18	00;00;09;20	B.TIF
",
            "RACE001.TIF 00;00;02;02 00;00;03;15 000 000 720 480
RACE002.TIF 00:00:04:00 00:00:05:00 10 20 300 400
",
        ];
        let read_all = |text: &str| {
            for settings in [&ntsc, &pal] {
                let _ = crate::subtitle::parse_srt(text);
                let _ = parse_vtt(text);
                let _ = parse_text_script(text, settings);
                let _ = parse_image_script(text, settings, Path::new("base"));
                let _ = parse_fab_script(text, settings, Path::new("base"));
            }
        };
        let mut read = 0usize;
        for sample in samples {
            disccraft_test_support::hostile::for_each_variant(
                sample.as_bytes(),
                1500,
                |_, variant| {
                    read_all(&decode_text(variant));
                    read += 1;
                },
            );
        }
        assert!(read > 5 * 2_000, "{read} variants");
        // Numbers past any time, negative ones and very long lines.
        for text in [
            "99999999999999999999:00:00,000 --> 99999999999999999999:00:00,001
A
",
            "1
9223372036854775807:59:59,999 --> 9223372036854775807:59:59,999
A
",
            "WEBVTT

9223372036854775807:00:00.000 --> 9223372036854775807:00:01.000
A
",
            "-1:-1:-1:-1 -1:-1:-1:-1 A
",
            "4294967295:4294967295:4294967295:4294967295 4294967295;0;0;0 A
",
            "Display_Area (4294967295 4294967295 -1 -1)
1 0;0;0;0 0;0;0;1 a.png
",
            "a.png 0;0;0;0 0;0;0;1 99999999999 99999999999 -99999999999 0
",
        ] {
            read_all(text);
        }
        read_all(&"0".repeat(1 << 20));
        read_all(&format!(
            "00:00:01:00 00:00:02:00 {}
",
            "あ".repeat(100_000)
        ));
    }
}
