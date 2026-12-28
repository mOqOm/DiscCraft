//! ROM content (Encore's "DVD-ROM content" / "BD-ROM content" of the Build panel): a folder of files a computer
//! sees on the disc beside the video. The project names the folder (`DiscSettings::rom_content`); its files are
//! read when the disc is built or its size is estimated.

use std::path::{Path, PathBuf};

/// The most files and folders a ROM content folder may hold.
pub const MAX_ROM_ENTRIES: usize = 60_000;
/// The deepest a file may be below the folder (an ISO 9660 hierarchy has eight levels, the root being the first).
pub const MAX_ROM_DEPTH: usize = 7;
const SECTOR: u64 = 2048;

/// One file of the ROM content.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RomFile {
    /// Its path on the disc: the names from the content folder down, with `/` between them.
    pub path: String,
    /// The file on this computer.
    pub source: PathBuf,
    /// Its size in bytes.
    pub size: u64,
}

/// What a ROM content folder holds.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct RomContent {
    /// Its files, by path.
    pub files: Vec<RomFile>,
    /// Every folder in it, by path (as a file's), those without files too (M6.791: they were left out of the disc).
    pub folders: Vec<String>,
}

/// The files and folders of the ROM content folder `folder`, by path.
///
/// # Errors
///
/// A message when the folder cannot be read, holds too many entries or goes too deep, or a name is not Unicode.
pub fn rom_content(folder: &Path) -> Result<RomContent, String> {
    if !folder.is_dir() {
        return Err(format!(
            "the ROM content folder {} does not exist",
            folder.display()
        ));
    }
    let mut content = RomContent::default();
    let mut entries = 0_usize;
    walk(folder, &mut Vec::new(), &mut content, &mut entries)?;
    content.files.sort_by(|a, b| a.path.cmp(&b.path));
    content.folders.sort();
    Ok(content)
}

fn walk(
    dir: &Path,
    names: &mut Vec<String>,
    content: &mut RomContent,
    entries: &mut usize,
) -> Result<(), String> {
    let listing = std::fs::read_dir(dir).map_err(|error| format!("{}: {error}", dir.display()))?;
    for entry in listing {
        let entry = entry.map_err(|error| format!("{}: {error}", dir.display()))?;
        let path = entry.path();
        *entries = entries.saturating_add(1);
        if *entries > MAX_ROM_ENTRIES {
            return Err(format!(
                "the ROM content folder holds more than {MAX_ROM_ENTRIES} files and folders"
            ));
        }
        let name = entry.file_name().into_string().map_err(|_| {
            format!(
                "ROM content: the name of {} cannot be written",
                path.display()
            )
        })?;
        let metadata =
            std::fs::metadata(&path).map_err(|error| format!("{}: {error}", path.display()))?;
        if metadata.is_dir() {
            if names.len() >= MAX_ROM_DEPTH {
                return Err(format!(
                    "ROM content: {} is more than {MAX_ROM_DEPTH} folders deep",
                    path.display()
                ));
            }
            names.push(name);
            content.folders.push(names.join("/"));
            walk(&path, names, content, entries)?;
            let _ = names.pop();
        } else {
            let mut parts = names.clone();
            parts.push(name);
            content.files.push(RomFile {
                path: parts.join("/"),
                source: path,
                size: metadata.len(),
            });
        }
    }
    Ok(())
}

/// The bytes `content` takes on a disc of `kind`: each file's sectors (one for an empty file) and its file entry, each
/// folder's file entry and file identifiers, and what each name adds to the folder it is in. On a DVD a folder has its
/// ISO 9660 directory too (ECMA-119 beside UDF 1.02); on a Blu-ray disc the entries and identifiers are in the metadata
/// file and again in its mirror (UDF 2.50). M6.1622: the folders were not counted, nor a Blu-ray file's second entry:
/// an image with a content folder of 3,030 empty folders came out 18.9 MB larger than the estimate on a DVD and 25.0 MB
/// on a Blu-ray disc, one of 1,000 one-byte files 2.1 MB larger on a Blu-ray disc.
#[must_use]
pub fn rom_disc_bytes(content: &RomContent, kind: crate::DiscKind) -> u64 {
    let (file_entry, folder) = match kind {
        crate::DiscKind::Dvd => (1, 3),
        crate::DiscKind::BluRay => (2, 4),
    };
    let files = content.files.iter().fold(0_u64, |total, file| {
        let sectors = file.size.div_ceil(SECTOR).max(1).saturating_add(file_entry);
        total.saturating_add(sectors.saturating_mul(SECTOR))
    });
    let folders = u64::try_from(content.folders.len())
        .unwrap_or(u64::MAX)
        .saturating_mul(folder)
        .saturating_mul(SECTOR);
    let names = content
        .files
        .iter()
        .map(|file| file.path.as_str())
        .chain(content.folders.iter().map(String::as_str))
        .fold(0_u64, |total, path| total.saturating_add(name_bytes(path)));
    files
        .saturating_add(folders)
        .saturating_add(names.div_ceil(SECTOR).saturating_mul(SECTOR))
}

/// What the name at the end of `path` adds to the folder it is in, at most: twice a UDF file identifier of about 40
/// bytes and the name, two bytes a character outside Latin-1 (on a DVD the second is its ISO 9660 directory record and
/// path table entry, on a Blu-ray disc the identifier's mirror).
fn name_bytes(path: &str) -> u64 {
    let name = path.rsplit('/').next().unwrap_or(path);
    let chars = u64::try_from(name.chars().count()).unwrap_or(u64::MAX);
    chars.saturating_mul(4).saturating_add(80)
}

/// The names in the root of a DVD that ROM content may not use.
const DVD_ROOT_NAMES: [&str; 2] = ["VIDEO_TS", "AUDIO_TS"];

/// The names in the root of a Blu-ray disc that ROM content may not use.
pub const BD_ROOT_NAMES: [&str; 2] = ["BDMV", "CERTIFICATE"];

impl crate::Project {
    /// The files and folders of the project's ROM content as they go in the disc's root, beside its own folders.
    ///
    /// # Errors
    ///
    /// As [`rom_content`], and when the top of the folder holds a file under a name the disc uses itself (`VIDEO_TS`,
    /// `BDMV`).
    pub fn disc_rom_content(&self) -> Result<RomContent, String> {
        let reserved: &[&str] = match self.settings.kind {
            crate::DiscKind::Dvd => &DVD_ROOT_NAMES,
            crate::DiscKind::BluRay => &BD_ROOT_NAMES,
        };
        let own = |path: &str| {
            let top = path.split('/').next().unwrap_or_default();
            reserved.iter().any(|name| name.eq_ignore_ascii_case(top))
        };
        let mut content = self.rom_content()?;
        if let Some(file) = content.files.iter().find(|file| own(&file.path)) {
            let top = file.path.split('/').next().unwrap_or_default();
            return Err(format!(
                "ROM content: \"{top}\" is the disc's own folder; take it out of the ROM content folder"
            ));
        }
        // One of the disc's names without files in it adds nothing (an empty AUDIO_TS): it is no reason to refuse.
        content.folders.retain(|folder| !own(folder));
        Ok(content)
    }

    /// The files and folders of the project's ROM content (none when it has none).
    ///
    /// # Errors
    ///
    /// As [`rom_content`].
    pub fn rom_content(&self) -> Result<RomContent, String> {
        match self.settings.rom_content.as_deref() {
            Some(folder) if !folder.is_empty() => rom_content(Path::new(folder)),
            _ => Ok(RomContent::default()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{RomContent, rom_content, rom_disc_bytes};

    #[test]
    fn the_folder_is_listed_by_path() -> Result<(), Box<dyn std::error::Error>> {
        let dir = std::env::temp_dir().join(format!("disccraft-romwalk-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("docs/img"))?;
        std::fs::create_dir_all(dir.join("empty/inside"))?;
        std::fs::write(dir.join("readme.txt"), b"hello")?;
        std::fs::write(dir.join("docs/manual.pdf"), vec![0_u8; 5000])?;
        std::fs::write(dir.join("docs/img/a.png"), b"")?;
        let RomContent { files, folders } = rom_content(&dir)?;
        let listed: Vec<(&str, u64)> = files.iter().map(|f| (f.path.as_str(), f.size)).collect();
        assert_eq!(
            listed,
            [
                ("docs/img/a.png", 0),
                ("docs/manual.pdf", 5000),
                ("readme.txt", 5)
            ]
        );
        // M6.791: the folders without files are there too.
        assert_eq!(folders, ["docs", "docs/img", "empty", "empty/inside"]);
        // One sector for the empty file, three for the manual, one for the text, and an entry each (two on a Blu-ray
        // disc), three sectors a folder on a DVD and four on a Blu-ray disc (M6.1622), and a sector for the 7 names
        // (80 bytes each and 4 a character: 732 bytes).
        let content = RomContent { files, folders };
        assert_eq!(
            rom_disc_bytes(&content, crate::DiscKind::Dvd),
            (1 + 3 + 1 + 3 + 4 * 3 + 1) * 2048
        );
        assert_eq!(
            rom_disc_bytes(&content, crate::DiscKind::BluRay),
            (1 + 3 + 1 + 3 * 2 + 4 * 4 + 1) * 2048
        );
        assert_eq!(
            rom_disc_bytes(&RomContent::default(), crate::DiscKind::BluRay),
            0
        );

        // Eight folders deep is too deep; a folder that is not there is an error.
        std::fs::create_dir_all(dir.join("1/2/3/4/5/6/7/8"))?;
        std::fs::write(dir.join("1/2/3/4/5/6/7/8/x"), b"x")?;
        assert!(rom_content(&dir).is_err());
        assert!(rom_content(&dir.join("missing")).is_err());

        let mut project = crate::Project::default();
        assert_eq!(project.rom_content()?, RomContent::default());
        project.settings.rom_content = Some(dir.join("docs").to_string_lossy().into_owned());
        assert_eq!(project.rom_content()?.files.len(), 2);
        // Kept in the project file only when set.
        let text = serde_json::to_string(&project.settings)?;
        assert!(text.contains("\"romContent\""), "{text}");
        let plain = serde_json::to_string(&crate::Project::default().settings)?;
        assert!(!plain.contains("romContent"), "{plain}");
        let _ = std::fs::remove_dir_all(&dir);
        Ok(())
    }
}
