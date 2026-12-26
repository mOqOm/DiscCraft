//! `build` says before it starts when a drive it writes to has too little room (M6.1066), as the window asks; and
//! (M6.1532) when the folder it builds in holds a disc of the other kind, which it leaves as it is.

use disccraft_build::room::{build_writes, short_of_room};
use disccraft_build::{BuildOptions, OutputKind, other_discs, project_cache_dir};
use disccraft_engine::Session;
use disccraft_platform::disk_room;
use disccraft_project::{BD_ROOT_NAMES, DiscKind};
use std::path::{Path, PathBuf};

/// The line for standard error when the build of the session's project will not fit where it writes: to `path`, and what
/// it converts to `cache`, or to the project's own. The estimate may be above what the disc takes, so the build goes on.
/// `free` tells a folder's room.
pub(crate) fn warning(
    session: &Session,
    (output, path): (&str, &Path),
    cache: Option<&Path>,
    free: impl Fn(&Path) -> Option<u64>,
) -> Option<String> {
    let kind = session.project.settings.kind;
    let options = BuildOptions {
        output: match output {
            "iso" => OutputKind::Iso,
            "ddp" => OutputKind::Ddp,
            _ => OutputKind::Folder,
        },
        path: path.to_path_buf(),
        cache: cache.map(Path::to_path_buf),
        audio_language: None,
        project_cache: session
            .path
            .as_deref()
            .map(|file| project_cache_dir(file, kind)),
    };
    let writes = build_writes(&session.project, &options);
    let short = short_of_room(&writes, disk_room::same_drive, free)?;
    // In MiB, as the build's summary; what there is, rounded down.
    Some(format!(
        "warning: the build needs about {} MiB, and there are {} MiB free where it writes ({}); it would stop when the drive is full",
        short.needed.div_ceil(1 << 20),
        short.free >> 20,
        short.folder.display()
    ))
}

/// The line for standard error when the folder a disc of `kind` is built in (`output` "folder", at `path`) holds the
/// other kind's disc made before: the build leaves it as it is (it may be the only copy), so a player or `check-disc`
/// may take that one.
pub(crate) fn other_disc_warning(kind: DiscKind, (output, path): (&str, &Path)) -> Option<String> {
    let options = BuildOptions {
        output: if output == "folder" {
            OutputKind::Folder
        } else {
            OutputKind::Iso
        },
        path: path.to_path_buf(),
        cache: None,
        audio_language: None,
        project_cache: None,
    };
    other_disc_line(path, &other_discs(kind, &options))
}

/// The line for standard error of the other kind's disc made before in the folder `path` a disc is built in, `found`
/// (its folders, [`other_discs`]: a Blu-ray's `BDMV` and `CERTIFICATE`, or a DVD's `VIDEO_TS` and `AUDIO_TS`). `None`
/// without any.
pub(crate) fn other_disc_line(path: &Path, found: &[PathBuf]) -> Option<String> {
    let first = found.first()?.file_name()?;
    let blu_ray = BD_ROOT_NAMES
        .iter()
        .any(|name| first.eq_ignore_ascii_case(name));
    let (other, built) = if blu_ray {
        ("Blu-ray", "DVD")
    } else {
        ("DVD", "Blu-ray")
    };
    let names: Vec<String> = (found.iter())
        .filter_map(|folder| folder.file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .collect();
    Some(format!(
        "warning: {} holds a {other} made before ({}) beside the {built} built there: it is left as it is, and a player or check-disc may take that one; build into another folder, or delete it yourself",
        path.display(),
        names.join(", ")
    ))
}

#[cfg(test)]
mod tests {
    use super::{other_disc_warning, warning};
    use disccraft_engine::Session;

    /// M6.1066: a build larger than the room there is says so, with both sizes and the place; one that fits says nothing.
    #[test]
    fn a_build_without_room_says_so() -> Result<(), Box<dyn std::error::Error>> {
        let dir = disccraft_test_support::TempDir::new("cli-room")?;
        let rom = dir.join("rom");
        std::fs::create_dir_all(&rom)?;
        std::fs::write(rom.join("notes.bin"), vec![1_u8; 5 << 20])?;
        let mut session = Session::new();
        session.project.settings.rom_content = Some(rom.to_string_lossy().into_owned());
        let out = dir.join("disc");
        let said = |free: Option<u64>| warning(&session, ("folder", &out), None, |_| free);
        let text = said(Some(3 << 20)).ok_or("no warning")?;
        assert!(
            text.starts_with("warning: the build needs about 6 MiB, and there are 3 MiB free"),
            "{text}"
        );
        assert!(text.contains(&out.display().to_string()), "{text}");
        assert_eq!(said(Some(1 << 30)), None);
        assert_eq!(said(None), None, "a drive that does not tell");
        Ok(())
    }

    /// M6.1532: a folder built in that holds the other kind's disc says so before the build, with its folders; one that
    /// holds the same kind's, or nothing, and an image say nothing.
    #[test]
    fn the_other_kinds_disc_in_the_folder_is_told() -> Result<(), Box<dyn std::error::Error>> {
        use disccraft_project::DiscKind;
        let dir = disccraft_test_support::TempDir::new("cli-other-disc")?;
        let out = dir.join("disc");
        std::fs::create_dir_all(out.join("VIDEO_TS"))?;
        std::fs::create_dir_all(out.join("AUDIO_TS"))?;
        // (M6.1541: folders with no file in them are no disc.)
        assert_eq!(other_disc_warning(DiscKind::BluRay, ("folder", &out)), None);
        std::fs::write(out.join("VIDEO_TS").join("VIDEO_TS.IFO"), b"DVDVIDEO-VMG")?;
        let text = other_disc_warning(DiscKind::BluRay, ("folder", &out)).ok_or("no warning")?;
        assert!(
            text.starts_with(&format!(
                "warning: {} holds a DVD made before (VIDEO_TS, AUDIO_TS) beside the Blu-ray built there",
                out.display()
            )),
            "{text}"
        );
        assert_eq!(other_disc_warning(DiscKind::Dvd, ("folder", &out)), None);
        assert_eq!(other_disc_warning(DiscKind::BluRay, ("iso", &out)), None);
        std::fs::create_dir_all(out.join("BDMV"))?;
        std::fs::write(out.join("BDMV").join("index.bdmv"), b"INDX0200")?;
        let text = other_disc_warning(DiscKind::Dvd, ("folder", &out)).ok_or("no warning")?;
        assert!(
            text.contains("holds a Blu-ray made before (BDMV) beside the DVD"),
            "{text}"
        );
        assert_eq!(
            other_disc_warning(DiscKind::Dvd, ("folder", &dir.join("none"))),
            None
        );
        Ok(())
    }
}
