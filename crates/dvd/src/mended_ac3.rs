//! M6.1780: the raw Dolby Digital (AC-3) files that go on a disc as they are, with their damaged places made silent.
//!
//! A raw `.ac3` with bytes in it that are no syncframe (a recording made where the reception was bad, a file read back
//! from a damaged disk) stopped the build ("AC-3 sync word not found"; at a cut end, "truncated AC-3 frame"). Its whole
//! frames go on the disc as they are, and silent frames of their form take the place of what is damaged
//! ([`disccraft_transcode::mend_ac3`]): the file is written so once into the build's cache, and that copy goes where the
//! file went (whole, trimmed, moved along its track, joined with the clips beside it). A file without damage goes as it is,
//! as before. (One that does not start with a syncframe is not read, as before: docs/backlog.md.)

use std::fs;
use std::path::{Path, PathBuf};

use crate::DvdError;

/// What the copies are named after the file's key (the version of how they are made).
const MENDED: &str = "mended-1";

/// Whether the Dolby Digital of the raw AC-3 file `path` has damaged places that are made silent on a disc, or an end cut
/// off in the middle of a frame (as the reading of all its frames found: [`disccraft_transcode::ac3_damage`]).
pub(crate) fn is_damaged(path: &Path) -> bool {
    disccraft_transcode::ac3_damage(path).is_some_and(|damage| damage.is_mended())
}

/// How many frames the raw AC-3 file `path` has on a disc where it has damaged places ([`is_damaged`]): those of its copy
/// with them silent ([`mended`]), the silent ones too (the frames its length holds are fewer where bytes were lost). `None`
/// for another file.
pub(crate) fn frames(path: &Path) -> Option<u64> {
    disccraft_transcode::ac3_damage(path)
        .filter(disccraft_transcode::Ac3Damage::is_mended)
        .and_then(|damage| damage.frames())
}

/// The raw AC-3 file `path` as it goes on the disc: itself, or where its Dolby Digital has damaged places ([`is_damaged`]),
/// a copy of it in `cache_dir` with silent frames there (made once).
///
/// # Errors
///
/// When the copy cannot be made.
pub(crate) fn mended(path: &Path, cache_dir: &Path) -> Result<PathBuf, DvdError> {
    if !is_damaged(path) {
        return Ok(path.to_path_buf());
    }
    fs::create_dir_all(cache_dir).map_err(|err| crate::io_error(cache_dir, err))?;
    let key = crate::prepare::audio_cache_key(path)?;
    let out = crate::cache::file(cache_dir, &format!("{key}.{MENDED}.ac3"));
    // (Made once, however many titles want it at the same time.)
    let lock = crate::cache::making(&out);
    let _alone = crate::cache::alone(&lock);
    if out.is_file() {
        return Ok(out);
    }
    let tag = crate::prepare::part_tag();
    let partial = crate::cache::file(cache_dir, &format!("{key}.{MENDED}.{tag}.part"));
    if let Err(err) = disccraft_transcode::mend_ac3(path, &partial) {
        fs::remove_file(&partial).unwrap_or(());
        return Err(DvdError::Unsupported(format!("{}: {err}", path.display())));
    }
    disccraft_project::finish_file(&partial, &out).map_err(|err| crate::io_error(&out, err))?;
    Ok(out)
}
