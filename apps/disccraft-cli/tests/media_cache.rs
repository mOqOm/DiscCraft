//! M6.1457: the command line keeps what it learns of media files in the application's media cache, the folder beside
//! its settings or the one chosen in its Preferences ▸ Media, and makes the same disc with it, without it, the first
//! time and the next. `--no-media-cache` and DISCCRAFT_NO_MEDIA_CACHE=1 leave it alone, and so do the commands that only
//! read; a folder that cannot be made is done without, without a word. Each test gives the program a config folder of
//! its own (APPDATA on Windows, XDG_CONFIG_HOME elsewhere): none writes the user's.

#![allow(clippy::unwrap_used)]

use disccraft_mpeg2venc::encoder::{Encoder, EncoderConfig, Format};
use disccraft_mpeg2venc::{Frame420, Standard};
use disccraft_test_support::TempDir;
use disccraft_test_support::m2ts::{Pes, m2ts};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

/// Twelve flat NTSC pictures of MPEG-2 video in two groups.
fn stream() -> Vec<u8> {
    let frame = Frame420 {
        width: 720,
        height: 480,
        y: vec![90; 720 * 480],
        cb: vec![120; 360 * 240],
        cr: vec![140; 360 * 240],
    };
    let mut encoder = Encoder::new(EncoderConfig {
        standard: Standard::Ntsc,
        gop_size: 6,
        bitrate: 4_000_000,
        max_bitrate: 8_000_000,
        wide: false,
        format: Format::Sd,
        pulldown: false,
    })
    .unwrap();
    let mut stream: Vec<u8> = (0..12)
        .flat_map(|_| encoder.encode_frame(&frame).unwrap())
        .collect();
    stream.extend(encoder.finish());
    stream
}

/// The program, with `config` as the user's config folder, and with `env` besides.
fn cli(config: &Path, args: &[&str], env: &[(&str, &str)]) -> Output {
    let mut command = Command::new(env!("CARGO_BIN_EXE_disccraft-cli"));
    command
        .args(args)
        .env("APPDATA", config)
        .env("XDG_CONFIG_HOME", config)
        .env_remove("DISCCRAFT_NO_MEDIA_CACHE");
    for (name, value) in env {
        command.env(name, value);
    }
    command.output().unwrap()
}

/// [`cli`] that has to succeed; what it said on its error stream.
fn ok(config: &Path, args: &[&str], env: &[(&str, &str)]) -> String {
    let output = cli(config, args, env);
    let said = String::from_utf8_lossy(&output.stderr).into_owned();
    assert!(output.status.success(), "{args:?}: {said}");
    said
}

/// The files under `dir`, by their path in it, with what is in them.
fn files(dir: &Path) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut found = BTreeMap::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        for entry in std::fs::read_dir(&folder).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else {
                let name = path.strip_prefix(dir).unwrap().to_path_buf();
                let _ = found.insert(name, std::fs::read(&path).unwrap());
            }
        }
    }
    found
}

/// A DVD project of a video in an elementary stream and the same in a transport stream, each in a timeline of its own,
/// made without the media cache (nothing of the files is in it before the builds).
fn project(dir: &Path, config: &Path) -> String {
    let stream = stream();
    let elementary = dir.join("clip.m2v");
    std::fs::write(&elementary, &stream).unwrap();
    let transport = dir.join("clip.m2ts");
    let pes = Pes {
        pid: 0x1011,
        stream_id: 0xE0,
        extension: None,
        pts: Some(90_000),
        payload: stream,
    };
    std::fs::write(&transport, m2ts(&[(0x1011, 0x02)], &[pes])).unwrap();
    let project = dir.join("disc.dcproj").to_string_lossy().into_owned();
    for (command, params) in [
        (
            "file.new",
            serde_json::json!({ "kind": "dvd", "standard": "ntsc" }),
        ),
        ("asset.import", serde_json::json!({ "path": elementary })),
        ("timeline.create", serde_json::json!({ "asset": 1 })),
        ("asset.import", serde_json::json!({ "path": transport })),
        ("timeline.create", serde_json::json!({ "asset": 3 })),
    ] {
        let params = params.to_string();
        let _ = ok(
            config,
            &["exec", &project, command, &params, "--no-media-cache"],
            &[],
        );
    }
    project
}

/// Builds `project` into the folder `name` of `dir` (with its own folder of transcodes), and gives what is in it.
fn built(
    dir: &Path,
    config: &Path,
    (project, name): (&str, &str),
    (flags, env): (&[&str], &[(&str, &str)]),
) -> (BTreeMap<PathBuf, Vec<u8>>, String) {
    let out = dir.join(name);
    let cache = dir.join(format!("{name}.transcodes"));
    let (out_arg, cache_arg) = (out.to_string_lossy(), cache.to_string_lossy());
    let mut args = vec!["build", project, "--out", &out_arg, "--cache", &cache_arg];
    args.extend(flags);
    let said = ok(config, &args, env);
    (files(&out), said)
}

/// The disc is the same to the byte without the media cache, the first time with it and the next; it is beside the
/// settings, holds what was learnt (and an index of the transport stream), and nothing else is written there, the
/// settings least of all. `--no-media-cache`, DISCCRAFT_NO_MEDIA_CACHE=1, `inspect` and `check-disc` make no folder.
#[test]
fn a_build_keeps_what_it_learns_where_the_application_does() {
    let dir = TempDir::new("cli-media-cache").unwrap();
    let config = dir.join("config");
    std::fs::create_dir_all(&config).unwrap();
    let project = project(dir.path(), &config);
    let settings = config.join("disccraft");
    assert!(!settings.exists(), "made by the project's commands");

    let none = built(
        dir.path(),
        &config,
        (&project, "none"),
        (&["--no-media-cache"], &[]),
    );
    let off = ("DISCCRAFT_NO_MEDIA_CACHE", "1");
    let unset = built(dir.path(), &config, (&project, "unset"), (&[], &[off]));
    assert!(!settings.exists(), "made without the media cache");
    let inspected = ok(&config, &["inspect", &project], &[]);
    let checked = ok(
        &config,
        &["check-disc", &dir.join("none").to_string_lossy()],
        &[],
    );
    assert!(
        !settings.exists(),
        "made by inspect or check-disc: {inspected} {checked}"
    );

    let first = built(dir.path(), &config, (&project, "first"), (&[], &[]));
    let cache = settings.join("media-cache");
    let kept = files(&cache);
    let facts = kept
        .get(Path::new("media-facts.tsv"))
        .cloned()
        .unwrap_or_default();
    assert!(!facts.is_empty(), "{:?}", kept.keys());
    assert!(
        kept.keys().any(|name| name.starts_with("ts-index")),
        "no index of the transport stream: {:?}",
        kept.keys()
    );
    assert!(
        !kept
            .keys()
            .any(|name| name.to_string_lossy().ends_with(".part")),
        "{:?}",
        kept.keys()
    );
    assert_eq!(
        files(&settings)
            .keys()
            .filter(|name| !name.starts_with("media-cache"))
            .count(),
        0,
        "the settings' folder holds more than the media cache"
    );
    let second = built(dir.path(), &config, (&project, "second"), (&[], &[]));

    assert!(!none.0.is_empty());
    for (name, other) in [("unset", &unset), ("first", &first), ("second", &second)] {
        assert_eq!(
            other.0.keys().collect::<Vec<_>>(),
            none.0.keys().collect::<Vec<_>>(),
            "{name}"
        );
        for (file, bytes) in &none.0 {
            assert!(
                other.0.get(file) == Some(bytes),
                "{name}: {}",
                file.display()
            );
        }
        assert_eq!(other.1, none.1, "{name}: what it said");
    }
}

/// The folder chosen in the application's Preferences ▸ Media is the command line's too (craft-settings' `config.toml`
/// with the application's names, as the application writes it), and the settings are not written.
#[test]
fn the_folder_chosen_in_the_application_is_used() {
    #[derive(serde::Serialize, serde::Deserialize, Default, Clone, Debug, PartialEq)]
    #[serde(rename_all = "camelCase")]
    struct Chosen {
        #[serde(default, skip_serializing_if = "Option::is_none")]
        media_cache_dir: Option<PathBuf>,
    }
    impl craft_settings::Settings for Chosen {
        const APP_ID: &'static str = disccraft_engine::own_folders::SETTINGS_APP_ID;
        const SCHEMA_VERSION: u32 = disccraft_engine::own_folders::SETTINGS_SCHEMA;
    }

    let dir = TempDir::new("cli-media-cache-chosen").unwrap();
    let config = dir.join("config");
    let settings = config.join("disccraft");
    let chosen = dir.join("chosen cache");
    let place = craft_settings::Location::Dir(settings.clone());
    let (mut store, _) =
        craft_settings::SettingsStore::<Chosen>::open_with(craft_settings::OpenOptions::new(place));
    store.set(Chosen {
        media_cache_dir: Some(chosen.clone()),
    });
    store.flush().unwrap();
    let written = files(&settings);
    let project = project(dir.path(), &config);
    let _ = built(dir.path(), &config, (&project, "disc"), (&[], &[]));
    assert!(chosen.join("media-facts.tsv").is_file());
    assert_eq!(files(&settings), written, "the settings were written");
}

/// A media cache whose folder cannot be made (a file where the settings' folder is) is done without: the build goes on as
/// without one, says nothing more, and makes the same disc.
#[test]
fn a_folder_that_cannot_be_made_is_done_without() {
    let dir = TempDir::new("cli-media-cache-blocked").unwrap();
    let config = dir.join("config");
    std::fs::create_dir_all(&config).unwrap();
    std::fs::write(config.join("disccraft"), b"not a folder").unwrap();
    let project = project(dir.path(), &config);
    let without = built(
        dir.path(),
        &config,
        (&project, "without"),
        (&["--no-media-cache"], &[]),
    );
    let blocked = built(dir.path(), &config, (&project, "blocked"), (&[], &[]));
    assert!(!without.0.is_empty());
    assert_eq!(blocked, without);
    assert!(config.join("disccraft").is_file());
}
