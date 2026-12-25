//! M6.1214: the VOBs of a title that are written where a disc image has them, and are never in the disc folder: the
//! image of a DVD was the folder's copy, written twice, with the disc twice on the drive until it was.

use std::io::{Seek, Write};

use disccraft_psmux::mux::{VobsLayout, mux_vobs_with};
use disccraft_psmux::sink::{SectorSink, SeekSink};

use crate::DvdError;
use crate::source::LoadedTitle;
use crate::vts::{PlannedVobs, mux_extra, mux_input, muxed};

/// A title's VOBS that is not in the disc folder that was built ([`crate::build_video_ts_for_image`]): it is multiplexed
/// again where a disc image has it, as it was planned. All that the disc says of it is in the folder (its IFO).
pub struct VobsForImage {
    vts: u8,
    files: Vec<(String, u64)>,
    layout: VobsLayout,
    /// The cells a player may leave it from (M6.1379), as it was planned with.
    left_cells: Vec<usize>,
    /// What it is multiplexed from: its sound let go of until it is (M6.1051 for a Blu-ray's).
    loaded: LoadedTitle,
}

impl VobsForImage {
    /// Title set `vts`'s VOBS, as `planned`, multiplexed from `loaded`.
    pub(crate) fn new(vts: u8, planned: PlannedVobs, mut loaded: LoadedTitle) -> Self {
        loaded.let_go();
        let files = (1..)
            .zip(planned.file_bytes)
            .map(|(number, bytes)| (format!("VTS_{vts:02}_{number}.VOB"), bytes))
            .collect();
        Self {
            vts,
            files,
            layout: planned.layout,
            left_cells: planned.left_cells,
            loaded,
        }
    }

    /// Its title set.
    #[must_use]
    pub fn title_set(&self) -> u8 {
        self.vts
    }

    /// Its files as the folder would have them (`VTS_xx_1.VOB` on), with their bytes, in order: each but the last a whole
    /// number of sectors, one after the other in the image.
    #[must_use]
    pub fn files(&self) -> &[(String, u64)] {
        &self.files
    }

    /// The start time (VOBU_S_PTM, 90 kHz) its navigation pack at `sector` (from the VOBS's first) gives, when a VOBU
    /// starts there.
    #[must_use]
    pub fn vobu_start_ptm(&self, sector: u32) -> Option<u32> {
        let vobus = &self.layout.vobus;
        let found = vobus.binary_search_by_key(&sector, |vobu| vobu.start_sector);
        found
            .ok()
            .and_then(|at| vobus.get(at))
            .map(|vobu| vobu.s_ptm)
    }

    /// Writes it to `out`, from where `out` starts (its position 0), as it was planned: the sectors one after another, and
    /// each VOBU's navigation pack written over once the VOBUs after it are known.
    ///
    /// # Errors
    ///
    /// When its streams cannot be read any more or are not the ones it was planned with, it cannot be written, or the
    /// build is stopped.
    pub fn write<W: Write + Seek + ?Sized>(mut self, out: &mut W) -> Result<(), DvdError> {
        self.loaded.wake()?;
        let input = mux_input(&self.loaded);
        let mut sink = SeekSink::new(out);
        let extra = mux_extra(&self.left_cells, &self.loaded.program_cells);
        let layout = muxed(mux_vobs_with(&input, &extra, &mut sink))?;
        sink.finish()
            .map_err(|error| DvdError::Mux(error.to_string()))?;
        if layout == self.layout {
            Ok(())
        } else {
            let name = self.files.first().map_or("VOB", |(name, _)| name.as_str());
            Err(DvdError::Invalid(format!(
                "{name}: its video or its sound changed while the disc was made"
            )))
        }
    }
}
