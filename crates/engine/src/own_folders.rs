//! M6.1457: the folders DiscCraft keeps its own files in, its settings and its media cache, as the application and the
//! command line both find them: the command line keeps what it learns of media files where the application does, in
//! the folder chosen in Preferences ▸ Media when one is. The settings are only read here, never written.

use std::path::{Path, PathBuf};

/// The name of DiscCraft's settings as craft-settings keeps them (its `config.toml`), the application's and the
/// command line's.
pub const SETTINGS_APP_ID: &str = "disccraft";
/// The version of the shape of those settings.
pub const SETTINGS_SCHEMA: u32 = 1;
/// The folder of the settings in the user's config folder ([`config_dir`]).
pub const SETTINGS_FOLDER: &str = "disccraft";
/// The media cache's folder in the settings' folder, when none is chosen.
pub const MEDIA_CACHE_FOLDER: &str = "media-cache";
/// The settings file of the versions before M9.62, which the application still reads when there is no `config.toml`.
pub const LEGACY_SETTINGS: &str = "workspace.json";

/// The user's config folder: `%APPDATA%` on Windows, [`xdg_config_dir`] elsewhere.
#[must_use]
pub fn config_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        std::env::var_os("APPDATA").map(PathBuf::from)
    }

    #[cfg(not(windows))]
    {
        xdg_config_dir(
            std::env::var_os("XDG_CONFIG_HOME"),
            std::env::var_os("HOME"),
        )
    }
}

/// The config folder of the XDG Base Directory Specification: `$XDG_CONFIG_HOME`, and `.config` in the home folder when
/// that is not set, empty or not a whole path (M6.971: an empty one put the settings into whatever folder DiscCraft was
/// started in).
#[must_use]
pub fn xdg_config_dir(
    config_home: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
) -> Option<PathBuf> {
    chosen_dir(config_home.map(PathBuf::from))
        .or_else(|| chosen_dir(home.map(PathBuf::from)).map(|home| home.join(".config")))
}

/// M6.1685: whether the user's config folder ([`config_dir`]) is the one the system gives the user, not one a launcher
/// pointed elsewhere for a run (the manual's captures, the GUI checks and the release comparisons point `APPDATA`, or
/// `XDG_CONFIG_HOME`, at a folder of their own, and leave the temporary folder as it is). `false` whenever it cannot be
/// told.
#[must_use]
pub fn config_dir_is_usual() -> bool {
    #[cfg(windows)]
    {
        is_usual_appdata(
            std::env::var_os("APPDATA").as_deref(),
            std::env::var_os("USERPROFILE").as_deref(),
        )
    }

    #[cfg(not(windows))]
    {
        is_usual_xdg_config(
            std::env::var_os("XDG_CONFIG_HOME"),
            std::env::var_os("HOME"),
        )
    }
}

/// M6.1685: whether `appdata` is Windows' own `%APPDATA%` for the user whose home folder is `profile` (`%USERPROFILE%`):
/// `AppData\Roaming` in it, written the same way. Another spelling of it (its case, a short name) is taken for another
/// folder.
#[must_use]
pub fn is_usual_appdata(
    appdata: Option<&std::ffi::OsStr>,
    profile: Option<&std::ffi::OsStr>,
) -> bool {
    let (Some(appdata), Some(profile)) = (
        appdata.and_then(std::ffi::OsStr::to_str),
        profile.and_then(std::ffi::OsStr::to_str),
    ) else {
        return false;
    };
    let profile = profile.strip_suffix('\\').unwrap_or(profile);
    !profile.is_empty() && appdata == format!("{profile}\\AppData\\Roaming")
}

/// M6.1685: whether the config folder [`xdg_config_dir`] gives for `config_home` (`$XDG_CONFIG_HOME`) and `home`
/// (`$HOME`) is the specification's own, `.config` in the home folder (`$XDG_CONFIG_HOME` not set to a whole path).
#[must_use]
pub fn is_usual_xdg_config(
    config_home: Option<std::ffi::OsString>,
    home: Option<std::ffi::OsString>,
) -> bool {
    chosen_dir(config_home.map(PathBuf::from)).is_none()
        && chosen_dir(home.map(PathBuf::from)).is_some()
}

/// A chosen folder that can be used: a full path (a relative one would move with the working directory).
#[must_use]
pub fn chosen_dir(dir: Option<PathBuf>) -> Option<PathBuf> {
    dir.filter(|dir| dir.is_absolute())
}

/// The folder of DiscCraft's settings: [`SETTINGS_FOLDER`] in the user's config folder.
#[must_use]
pub fn settings_dir() -> Option<PathBuf> {
    config_dir().map(|dir| dir.join(SETTINGS_FOLDER))
}

/// The media cache's folder when none is chosen: [`MEDIA_CACHE_FOLDER`] in the settings' folder `settings`.
#[must_use]
pub fn default_media_cache_dir(settings: &Path) -> PathBuf {
    settings.join(MEDIA_CACHE_FOLDER)
}

/// The folder the application keeps its media cache in, as the settings in the folder `settings` say: the one chosen in
/// Preferences ▸ Media (a full path), else [`default_media_cache_dir`]. The settings are read, not written: a settings
/// file of the versions before M9.62 is not made into a `config.toml` here, as the application makes it.
#[must_use]
pub fn media_cache_dir_in(settings: &Path) -> PathBuf {
    let (read, _report) = craft_settings::SettingsStore::<CacheSettings>::read(&options(settings));
    chosen_dir(read.media_cache_dir).unwrap_or_else(|| default_media_cache_dir(settings))
}

/// [`media_cache_dir_in`] the user's settings folder ([`settings_dir`]); `None` when the system has none.
#[must_use]
pub fn media_cache_folder() -> Option<PathBuf> {
    settings_dir().map(|settings| media_cache_dir_in(&settings))
}

/// What is read of the settings: the media cache's folder alone (the others are left as they are, unread).
#[derive(serde::Serialize, serde::Deserialize, Default, Clone, Debug, PartialEq)]
#[serde(rename_all = "camelCase")]
struct CacheSettings {
    /// Preferences ▸ Media: the folder of the media cache. `None`: beside the settings.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    media_cache_dir: Option<PathBuf>,
}

impl craft_settings::Settings for CacheSettings {
    const APP_ID: &'static str = SETTINGS_APP_ID;
    const SCHEMA_VERSION: u32 = SETTINGS_SCHEMA;
}

/// The settings in `dir`, as the application opens them: `config.toml`, else the settings file of the versions before.
fn options(dir: &Path) -> craft_settings::OpenOptions<CacheSettings> {
    craft_settings::OpenOptions::new(craft_settings::Location::Dir(dir.to_path_buf())).legacy(vec![
        craft_settings::LegacyFile {
            paths: vec![dir.join(LEGACY_SETTINGS)],
            parse: parse_legacy,
        },
    ])
}

/// The media cache's folder in a settings file of the versions before M9.62 (JSON).
fn parse_legacy(
    inputs: &[craft_settings::migrate::LegacyInput<'_>],
) -> Result<(CacheSettings, Vec<craft_settings::SectionError>), String> {
    match inputs.first() {
        Some(Ok(Some(bytes))) => serde_json::from_slice::<CacheSettings>(bytes)
            .map(|read| (read, Vec::new()))
            .map_err(|error| error.to_string()),
        Some(Err(error)) => Err(error.to_string()),
        Some(Ok(None)) | None => Err(format!("no {LEGACY_SETTINGS}")),
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use super::*;
    use disccraft_test_support::TempDir;

    /// The names and contents of the files in `dir` and its folders, to see that nothing was written.
    fn contents(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
        let mut found = Vec::new();
        let mut folders = vec![dir.to_path_buf()];
        while let Some(folder) = folders.pop() {
            let Ok(entries) = std::fs::read_dir(&folder) else {
                continue;
            };
            for entry in entries.flatten() {
                let path = entry.path();
                if path.is_dir() {
                    folders.push(path.clone());
                }
                let bytes = std::fs::read(&path).unwrap_or_default();
                found.push((path, bytes));
            }
        }
        found.sort();
        found
    }

    /// The folder chosen in the settings is the media cache's; without one (or a relative one, or no settings at all), the
    /// one beside the settings. Nothing in the settings' folder is written by reading it, nor made when it is not there.
    #[test]
    fn the_media_cache_is_where_the_settings_say() {
        let dir = TempDir::new("own-folders").unwrap();
        let settings = dir.join("settings");
        assert_eq!(media_cache_dir_in(&settings), settings.join("media-cache"));
        assert!(!settings.exists(), "the settings' folder was made");

        let chosen = dir.join("chosen cache");
        for (choice, wanted) in [
            (Some(chosen.clone()), chosen.clone()),
            (
                Some(PathBuf::from("relative")),
                settings.join("media-cache"),
            ),
            (None, settings.join("media-cache")),
        ] {
            let (mut store, _) =
                craft_settings::SettingsStore::<CacheSettings>::open_with(options(&settings));
            store.set(CacheSettings {
                media_cache_dir: choice.clone(),
            });
            store.flush().unwrap();
            let before = contents(&settings);
            assert!(!before.is_empty());
            assert_eq!(media_cache_dir_in(&settings), wanted, "{choice:?}");
            assert_eq!(
                contents(&settings),
                before,
                "{choice:?}: the settings were written"
            );
        }
    }

    /// A settings file of the versions before M9.62 alone is read as the application reads it, and not made into a
    /// `config.toml`.
    #[test]
    fn the_settings_of_the_versions_before_are_read_and_left_as_they_are() {
        let dir = TempDir::new("own-folders-legacy").unwrap();
        let chosen = dir.join("old cache");
        let legacy = serde_json::json!({ "workspace": "standard", "mediaCacheDir": chosen });
        std::fs::write(dir.join(LEGACY_SETTINGS), legacy.to_string()).unwrap();
        let before = contents(dir.path());
        assert_eq!(media_cache_dir_in(dir.path()), chosen);
        assert_eq!(contents(dir.path()), before);
    }

    /// M6.1685: the config folder is the user's usual one when it is Windows' own `%APPDATA%` for the user's home folder,
    /// written as Windows writes it, or the XDG specification's own `.config` of the home folder; a folder a launcher
    /// pointed elsewhere, or one that cannot be told, is not (a start clears away the folders of the versions before
    /// only with the usual one).
    #[test]
    fn the_usual_config_folder_is_the_one_the_system_gives() {
        let usual = |appdata: &str, profile: &str| {
            is_usual_appdata(
                Some(std::ffi::OsStr::new(appdata)),
                Some(std::ffi::OsStr::new(profile)),
            )
        };
        assert!(usual(r"C:\Users\a\AppData\Roaming", r"C:\Users\a"));
        assert!(usual(r"C:\Users\a\AppData\Roaming", r"C:\Users\a\"));
        for (appdata, profile) in [
            (r"C:\work\captures\appdata", r"C:\Users\a"),
            (r"c:\users\a\appdata\roaming", r"C:\Users\a"),
            (r"C:\Users\a\AppData\Roaming\", r"C:\Users\a"),
            (r"C:/Users/a/AppData/Roaming", r"C:\Users\a"),
            (r"C:\Users\SOMEBO~1\AppData\Roaming", r"C:\Users\Somebody"),
            (r"\\?\C:\Users\a\AppData\Roaming", r"C:\Users\a"),
            (r"C:\Users\b\AppData\Roaming", r"C:\Users\a"),
            (r"\AppData\Roaming", ""),
            ("", r"C:\Users\a"),
        ] {
            assert!(!usual(appdata, profile), "{appdata} for {profile}");
        }
        assert!(!is_usual_appdata(
            None,
            Some(std::ffi::OsStr::new(r"C:\Users\a"))
        ));
        assert!(!is_usual_appdata(
            Some(std::ffi::OsStr::new(r"C:\Users\a\AppData\Roaming")),
            None
        ));
        let xdg = |config: Option<&str>, home: Option<&str>| {
            is_usual_xdg_config(config.map(Into::into), home.map(Into::into))
        };
        // (Whole paths of the system the test runs on.)
        let (home, elsewhere, home_config) = if cfg!(windows) {
            (
                r"C:\home\a",
                r"C:\work\profile\config",
                r"C:\home\a\.config",
            )
        } else {
            ("/home/a", "/work/profile/config", "/home/a/.config")
        };
        assert!(xdg(None, Some(home)));
        assert!(xdg(Some(""), Some(home)));
        assert!(xdg(Some("relative"), Some(home)));
        assert!(!xdg(Some(elsewhere), Some(home)));
        assert!(!xdg(Some(home_config), Some(home)));
        assert!(!xdg(None, None));
        assert!(!xdg(None, Some("relative")));
    }
}
