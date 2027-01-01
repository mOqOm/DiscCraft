//! M6.1775: the video of a DVD-Video's VOBs as a player's decoder takes it, with `--streams`: each sequence header's
//! picture size, aspect ratio and frame rate (and whether it is MPEG-1 or MPEG-2) against the video attributes its IFO
//! gives its VOBS, and where they change from one sequence header to the next. Each VOBS goes by its own domain's
//! attributes: `VIDEO_TS.VOB` by the VMGM's (`VIDEO_TS.IFO` 0x100), a title set's menus `VTS_xx_0.VOB` by the VTSM's
//! (`VTS_xx_0.IFO` 0x100) and its titles `VTS_xx_1.VOB` on by the VTS's (0x200), so menus of another shape or size than
//! the titles are as they should be. Every byte of the VOBs is read.
//!
//! How bad each is goes as the Blu-ray's check of its streams does: what a DVD's decoder is not made to take, or what
//! makes a player show the pictures in another shape or at another rate than it set itself up for, is an error (a size
//! that is none of a DVD's, as the Blu-ray's level limits are; another coding, aspect ratio or frame rate than the
//! attributes say); another of a DVD's sizes than the attributes say is a warning (the decoder takes it, and a player
//! shows it by its own size), as is a sequence header that changes from the one before it (the Blu-ray's check warns of
//! one that changes without an end of sequence between them).
//!
//! From the public recommendations alone: ITU-T H.262 6.2.2.1 and 6.2.2.3 (the sequence header and extension, Tables
//! 6-3 and 6-4), H.222.0 2.5.3 (the packs and PES packets of a program stream); the video attributes' fields as
//! `disccraft_ifo::VideoAttr` reads them (dvd.sourceforge.net/dvdinfo/ifo.html).

use disccraft_ifo::{Resolution, Standard, VideoAttr};

use super::streams::StreamFacts;
use super::{Out, Severity};
use crate::files::DiscFiles;

/// A pack.
const SECTOR: usize = 2048;
/// The packs read at a time.
const PACKS: usize = 512;
/// The most kinds of sequence headers a VOBS's facts list.
const MOST_FORMS: usize = 8;
/// The most title sets, and VOB files of a title set's titles.
const MAX_TITLE_SETS: u8 = 99;
const MAX_VOB_PARTS: u8 = 9;

/// What a sequence header (with its extension) says of the pictures after it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Form {
    /// It has a sequence extension (H.262); none: MPEG-1 (ISO/IEC 11172-2).
    mpeg2: bool,
    size: (u32, u32),
    /// `aspect_ratio_information`, `frame_rate_code`, and of MPEG-2 `frame_rate_extension_n` and `_d`.
    aspect: u32,
    rate: u32,
    rate_extension: (u32, u32),
}

impl Form {
    /// From the bytes after a sequence header's start code (at least 7).
    fn of_header(bytes: &[u8]) -> Option<Self> {
        let &[a, b, c, d, ..] = bytes else {
            return None;
        };
        Some(Self {
            mpeg2: false,
            size: (
                u32::from(a) << 4 | u32::from(b) >> 4,
                u32::from(b & 0x0F) << 8 | u32::from(c),
            ),
            aspect: u32::from(d >> 4),
            rate: u32::from(d & 0x0F),
            rate_extension: (0, 0),
        })
    }

    /// With the sequence extension whose bytes after the start code are `bytes` (at least 6; H.262 6.2.2.3).
    fn extended(self, bytes: &[u8]) -> Option<Self> {
        let &[_, b, c, _, _, f, ..] = bytes else {
            return None;
        };
        let (wide, tall) = (
            u32::from(b & 0x01) << 1 | u32::from(c >> 7),
            u32::from(c >> 5 & 0x03),
        );
        Some(Self {
            mpeg2: true,
            size: (wide << 12 | self.size.0, tall << 12 | self.size.1),
            rate_extension: (u32::from(f >> 5 & 0x03), u32::from(f & 0x1F)),
            ..self
        })
    }

    /// `MPEG-2, 720x576, aspect ratio code 3 (16:9), frame rate code 3 (25)`.
    fn told(self) -> String {
        let (wide, tall) = self.size;
        let aspect = if self.mpeg2 {
            format!(
                ", aspect ratio code {}{}",
                self.aspect,
                aspect_name(self.aspect)
            )
        } else {
            String::new()
        };
        let extension = match self.rate_extension {
            (0, 0) => String::new(),
            (n, d) => format!(" with the extension {n}/{d}"),
        };
        format!(
            "{}, {wide}x{tall}{aspect}, frame rate code {}{}{extension}",
            if self.mpeg2 { "MPEG-2" } else { "MPEG-1" },
            self.rate,
            rate_name(self.rate)
        )
    }
}

/// ` (16:9)` of an MPEG-2 aspect ratio code (Table 6-3).
fn aspect_name(code: u32) -> &'static str {
    match code {
        1 => " (square pixels)",
        2 => " (4:3)",
        3 => " (16:9)",
        4 => " (2.21:1)",
        _ => "",
    }
}

/// ` (25)` of a frame rate code (Table 6-4).
fn rate_name(code: u32) -> &'static str {
    match code {
        1 => " (23.976)",
        2 => " (24)",
        3 => " (25)",
        4 => " (29.97)",
        5 => " (30)",
        6 => " (50)",
        7 => " (59.94)",
        8 => " (60)",
        _ => "",
    }
}

/// The frame rate code of a disc of `standard`'s video.
fn rate_of(standard: Standard) -> u32 {
    match standard {
        Standard::Ntsc => 4,
        Standard::Pal => 3,
    }
}

/// The sizes of a disc of `standard`'s video.
fn sizes_of(standard: Standard) -> [(u32, u32); 4] {
    match standard {
        Standard::Ntsc => [(720, 480), (704, 480), (352, 480), (352, 240)],
        Standard::Pal => [(720, 576), (704, 576), (352, 576), (352, 288)],
    }
}

/// `MPEG-2, 720x576 (PAL), 16:9`: what video attributes say.
fn attributes_told(attributes: VideoAttr) -> String {
    let sizes = sizes_of(attributes.standard);
    let index = match attributes.resolution {
        Resolution::Full => 0,
        Resolution::Cropped => 1,
        Resolution::Half => 2,
        Resolution::Quarter => 3,
    };
    let (wide, tall) = sizes.get(index).copied().unwrap_or_default();
    format!(
        "{}, {wide}x{tall} ({}), {}",
        if attributes.mpeg1 { "MPEG-1" } else { "MPEG-2" },
        match attributes.standard {
            Standard::Ntsc => "NTSC",
            Standard::Pal => "PAL",
        },
        if attributes.wide { "16:9" } else { "4:3" }
    )
}

/// Where in a VOBS a sequence header is: its file (of the VOBS's), the pack (from the file's start), and the number of
/// the picture after it (from the VOBS's first, 1 on).
#[derive(Debug, Clone, Copy)]
struct Place {
    file: usize,
    sector: u64,
    picture: u64,
}

/// One kind of problem of a VOBS, told once with how often it is.
struct Told {
    severity: Severity,
    key: &'static str,
    place: Place,
    message: String,
    times: usize,
}

/// A VOBS, and what its IFO says of its video.
struct Vobs {
    /// Its files, in order.
    files: Vec<String>,
    /// What it is, and where its attributes are.
    what: &'static str,
    said_in: String,
    attributes: Option<VideoAttr>,
}

/// The sequence headers of a VOBS's video, as they come.
struct Video<'a> {
    vobs: &'a Vobs,
    /// The bytes of the elementary stream not looked at yet.
    held: Vec<u8>,
    pictures: u64,
    headers: u64,
    /// A sequence header whose extension may still come.
    pending: Option<(Form, Place)>,
    /// The last one's, and where it came first after the one before.
    current: Option<(Form, Place)>,
    /// Each kind, with its pictures (at most [`MOST_FORMS`]; the pictures of others, and of none).
    forms: Vec<(Form, u64)>,
    other_pictures: u64,
    told: Vec<Told>,
}

impl<'a> Video<'a> {
    fn new(vobs: &'a Vobs) -> Self {
        Self {
            vobs,
            held: Vec::new(),
            pictures: 0,
            headers: 0,
            pending: None,
            current: None,
            forms: Vec::new(),
            other_pictures: 0,
            told: Vec::new(),
        }
    }

    /// Takes the payload of a video PES packet in the pack at `file`, `sector`.
    fn take(&mut self, payload: &[u8], file: usize, sector: u64) {
        self.held.extend_from_slice(payload);
        let held = std::mem::take(&mut self.held);
        let mut at = 0;
        let mut keep = held.len().saturating_sub(2);
        while let Some(found) = next_start(&held, at) {
            let Some(&code) = held.get(found + 3) else {
                keep = found;
                break;
            };
            let need = match code {
                0xB3 => 8,
                0xB5 => 6,
                _ => 0,
            };
            let Some(rest) = held.get(found + 4..).filter(|rest| rest.len() >= need) else {
                keep = found;
                break;
            };
            let place = Place {
                file,
                sector,
                picture: self.pictures + 1,
            };
            self.unit(code, rest, place);
            at = found + 4;
            keep = keep.max(at);
        }
        self.held = held;
        let _ = self.held.drain(..keep.min(self.held.len()));
    }

    /// The unit whose start code is `code` and whose bytes after it are `rest`.
    fn unit(&mut self, code: u8, rest: &[u8], place: Place) {
        match code {
            0xB3 => {
                self.settle();
                self.pending = Form::of_header(rest).map(|form| (form, place));
            }
            0xB5 => {
                // (A sequence extension, 1; the others, as a display extension, change nothing here.)
                if rest.first().is_some_and(|byte| byte >> 4 == 1)
                    && let Some((form, at)) = self.pending
                    && !form.mpeg2
                {
                    self.pending = form.extended(rest).map(|form| (form, at));
                }
            }
            0xB2 => {}
            0x00 => {
                self.settle();
                self.pictures += 1;
                let current = self.current.map(|(form, _)| form);
                match self
                    .forms
                    .iter_mut()
                    .find(|(form, _)| Some(*form) == current)
                {
                    Some((_, pictures)) => *pictures += 1,
                    None => self.other_pictures += 1,
                }
            }
            _ => self.settle(),
        }
    }

    /// The sequence header that waited for its extension, when one came.
    fn settle(&mut self) {
        let Some((form, place)) = self.pending.take() else {
            return;
        };
        self.headers += 1;
        let before = self.current.map(|(form, _)| form);
        if before == Some(form) {
            return;
        }
        if let Some((old, then)) = self.current {
            self.tell(Severity::Warning, "changes", place, || {
                format!(
                    "the sequence header says {} from here on, and the one before it (from picture {}) {}",
                    form.told(),
                    then.picture,
                    old.told()
                )
            });
        }
        self.current = Some((form, place));
        if self.forms.len() < MOST_FORMS && !self.forms.iter().any(|(own, _)| *own == form) {
            self.forms.push((form, 0));
        }
        self.against_attributes(form, place);
    }

    /// What of `form` is not as the VOBS's attributes say, where it comes after another.
    fn against_attributes(&mut self, form: Form, place: Place) {
        let Some(attributes) = self.vobs.attributes else {
            return;
        };
        let said = format!("{} says {}", self.vobs.said_in, attributes_told(attributes));
        let standard = match attributes.standard {
            Standard::Ntsc => "an NTSC",
            Standard::Pal => "a PAL",
        };
        if form.mpeg2 == attributes.mpeg1 {
            self.tell(Severity::Error, "coding", place, || {
                format!("{}; {said}", form.told())
            });
        }
        let sizes = sizes_of(attributes.standard);
        let own = u16::try_from(form.size.0)
            .ok()
            .zip(u16::try_from(form.size.1).ok())
            .and_then(|(wide, tall)| Resolution::of_picture(wide, tall, attributes.standard));
        if own.is_none() {
            self.tell(Severity::Error, "size", place, || {
                let listed: Vec<String> = sizes.iter().map(|(w, h)| format!("{w}x{h}")).collect();
                format!(
                    "{}: not one of the picture sizes of {standard} DVD's video ({}); {said}",
                    form.told(),
                    listed.join(", ")
                )
            });
        } else if own != Some(attributes.resolution) {
            self.tell(Severity::Warning, "resolution", place, || {
                format!("{}; {said}", form.told())
            });
        }
        if form.mpeg2 && !matches!(form.aspect, 2 | 3) {
            self.tell(Severity::Error, "aspect", place, || {
                format!(
                    "{}: not one of a DVD's aspect ratios (2: 4:3, 3: 16:9); {said}",
                    form.told()
                )
            });
        } else if form.mpeg2 && (form.aspect == 3) != attributes.wide {
            self.tell(Severity::Error, "aspect", place, || {
                format!("{}; {said}", form.told())
            });
        }
        let rate = rate_of(attributes.standard);
        if form.rate != rate || form.rate_extension != (0, 0) {
            self.tell(Severity::Error, "rate", place, || {
                format!(
                    "{}: {standard} DVD's is {rate}{}; {said}",
                    form.told(),
                    rate_name(rate)
                )
            });
        }
    }

    fn tell(
        &mut self,
        severity: Severity,
        key: &'static str,
        place: Place,
        message: impl FnOnce() -> String,
    ) {
        if let Some(known) = self.told.iter_mut().find(|known| known.key == key) {
            known.times += 1;
            return;
        }
        self.told.push(Told {
            severity,
            key,
            place,
            message: message(),
            times: 1,
        });
    }

    /// What was found, into `out`, and what the video is.
    fn report(mut self, out: &mut Out) -> StreamFacts {
        self.settle();
        let shown = |file: usize| {
            format!(
                "VIDEO_TS/{}",
                self.vobs.files.get(file).map_or("", String::as_str)
            )
        };
        for told in &self.told {
            let more = if told.times > 1 {
                format!(" ({} like it in all)", told.times)
            } else {
                String::new()
            };
            out.push(
                told.severity,
                "headers",
                &shown(told.place.file),
                &format!(
                    "picture {} (sector {})",
                    told.place.picture, told.place.sector
                ),
                format!("{}{more}", told.message),
            );
        }
        let files = match (self.vobs.files.first(), self.vobs.files.last()) {
            (Some(first), Some(last)) if first != last => format!("VIDEO_TS/{first} to {last}"),
            _ => shown(0),
        };
        let mut lines = vec![
            format!(
                "{}: {}",
                self.vobs.what,
                self.vobs.attributes.map_or_else(
                    || format!("{} cannot be read", self.vobs.said_in),
                    |attributes| format!(
                        "{} says {}",
                        self.vobs.said_in,
                        attributes_told(attributes)
                    )
                )
            ),
            format!(
                "{} pictures; sequence headers: {}",
                self.pictures, self.headers
            ),
        ];
        lines.extend(
            (self.forms.iter())
                .map(|(form, pictures)| format!("{}: {pictures} pictures", form.told())),
        );
        if self.other_pictures > 0 {
            lines.push(format!(
                "{} pictures before a sequence header or of other kinds",
                self.other_pictures
            ));
        }
        StreamFacts { file: files, lines }
    }
}

/// Where the next start code (0, 0, 1) of `data` at or after `from` begins.
fn next_start(data: &[u8], from: usize) -> Option<usize> {
    let mut at = from.checked_add(2)?;
    while let Some(&byte) = data.get(at) {
        match byte {
            0 => at += 1,
            1 => {
                if at >= 2 && data.get(at - 2) == Some(&0) && data.get(at - 1) == Some(&0) {
                    return Some(at - 2);
                }
                at += 3;
            }
            _ => at += 3,
        }
    }
    None
}

/// Gives the payload of each video PES packet (stream 0xE0) of the pack `pack` to `each` (H.222.0 2.5.3.3, 2.4.3.6).
fn video_of_pack(pack: &[u8], each: &mut dyn FnMut(&[u8])) {
    if pack.get(..4) != Some(&[0, 0, 1, 0xBA]) {
        return;
    }
    let mut at = match (pack.get(4), pack.get(13)) {
        (Some(byte), Some(stuffing)) if byte >> 6 == 1 => 14 + usize::from(stuffing & 0x07),
        (Some(byte), _) if byte >> 4 == 2 => 12,
        _ => return,
    };
    while let Some(&[0, 0, 1, id, high, low]) =
        pack.get(at..).and_then(|rest| rest.first_chunk::<6>())
    {
        let start = at + 6;
        let end = start + usize::from(u16::from_be_bytes([high, low]));
        let Some(body) = pack.get(start..end) else {
            return;
        };
        if id == 0xE0
            && let Some(&[flags, _, length]) = body.first_chunk::<3>()
            && flags >> 6 == 2
            && let Some(payload) = body.get(3 + usize::from(length)..)
        {
            each(payload);
        }
        at = end;
    }
}

/// The video attributes at byte `at` of the IFO of `stem` (`VIDEO_TS`, `VTS_01_0`), or of its BUP, and which it was.
fn attributes(
    files: &DiscFiles,
    stem: &str,
    at: usize,
    field: &str,
) -> (Option<VideoAttr>, String) {
    for extension in ["IFO", "BUP"] {
        let name = format!("{stem}.{extension}");
        let Ok(data) = files.read_at(&name, 0, at + 2) else {
            continue;
        };
        let identified = data.starts_with(b"DVDVIDEO-VMG") || data.starts_with(b"DVDVIDEO-VTS");
        if identified
            && let Some(&[first, second]) = data.get(at..).and_then(|rest| rest.first_chunk::<2>())
            && let Ok(attributes) = VideoAttr::from_bytes([first, second])
        {
            return (Some(attributes), format!("{name}'s {field}"));
        }
    }
    (None, format!("{stem}.IFO's {field}"))
}

/// The disc's VOBS, each with what its IFO says of its video.
fn all_vobs(files: &DiscFiles) -> Vec<Vobs> {
    let mut all = Vec::new();
    if files.has("VIDEO_TS.VOB") {
        let (attributes, said_in) = attributes(files, "VIDEO_TS", 0x100, "VMGM_V_ATR");
        all.push(Vobs {
            files: vec!["VIDEO_TS.VOB".to_string()],
            what: "the disc's menus (VMGM)",
            said_in,
            attributes,
        });
    }
    for number in 1..=MAX_TITLE_SETS {
        let stem = format!("VTS_{number:02}_0");
        if !files.has(&format!("{stem}.IFO")) && !files.has(&format!("{stem}.BUP")) {
            continue;
        }
        let menus = format!("{stem}.VOB");
        if files.has(&menus) {
            let (attributes, said_in) = attributes(files, &stem, 0x100, "VTSM_V_ATR");
            all.push(Vobs {
                files: vec![menus],
                what: "a title set's menus (VTSM)",
                said_in,
                attributes,
            });
        }
        let titles: Vec<String> = (1..=MAX_VOB_PARTS)
            .map(|part| format!("VTS_{number:02}_{part}.VOB"))
            .take_while(|name| files.has(name))
            .collect();
        if !titles.is_empty() {
            let (attributes, said_in) = attributes(files, &stem, 0x200, "VTS_V_ATR");
            all.push(Vobs {
                files: titles,
                what: "a title set's titles (VTS)",
                said_in,
                attributes,
            });
        }
    }
    all
}

/// Reads the video of `vobs`; what cannot be read is a problem.
fn read(files: &DiscFiles, vobs: &Vobs, out: &mut Out) -> StreamFacts {
    let mut video = Video::new(vobs);
    'files: for (number, name) in vobs.files.iter().enumerate() {
        let size = files.size(name).unwrap_or(0);
        let mut from = 0_u64;
        while from < size {
            let data = match files.read_at(name, from, PACKS * SECTOR) {
                Ok(data) if !data.is_empty() => data,
                Ok(_) => break,
                Err(error) => {
                    out.error(
                        "unreadable",
                        &format!("VIDEO_TS/{name}"),
                        "",
                        format!("cannot be read: {error}"),
                    );
                    break 'files;
                }
            };
            let first = from / SECTOR as u64;
            for (index, pack) in data.chunks(SECTOR).enumerate() {
                let sector = first + index as u64;
                video_of_pack(pack, &mut |payload| video.take(payload, number, sector));
            }
            from += data.len() as u64;
        }
    }
    video.report(out)
}

/// Checks the video of every VOBS of `files` (a `VIDEO_TS` folder's).
pub(super) fn check(files: &DiscFiles, out: &mut Out) {
    for vobs in all_vobs(files) {
        let facts = read(files, &vobs, out);
        out.count("VOBS", 1);
        out.streams.push(facts);
    }
}

#[cfg(test)]
mod tests;
