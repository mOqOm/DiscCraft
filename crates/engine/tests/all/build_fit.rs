//! M6.1616: `build.start` of a disc that comes out too large, and with `fit` (M6.1703: moved here from the crate's own
//! tests, to hold a `disccraft_dvd::UncountedFileSystem`, which only a test outside the crates' sources may).

#![allow(clippy::unwrap_used, clippy::expect_used)]

use disccraft_engine::Session;
use serde_json::{Value, json};

/// Ten seconds of noise over a moving picture with a tone, in an MP4 made with ffmpeg into the fixtures; `None` without
/// ffmpeg.
fn noisy_fixture() -> Option<std::path::PathBuf> {
    let video = disccraft_test_support::fixtures().join("fit_noise_engine.mp4");
    if video.is_file() {
        return Some(video);
    }
    let ffmpeg = disccraft_test_support::ffmpeg()?;
    disccraft_test_support::make_fixture(&video, |part| {
        std::process::Command::new(ffmpeg)
            .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
            .arg("testsrc2=size=720x480:rate=30000/1001,noise=alls=40:allf=t")
            .args(["-f", "lavfi", "-i", "sine=frequency=440:sample_rate=48000"])
            .args([
                "-t", "10", "-c:v", "libx264", "-crf", "16", "-pix_fmt", "yuv420p",
            ])
            .args(["-c:a", "aac", "-shortest"])
            .arg(part)
            .status()
            .is_ok_and(|status| status.success())
    })
    .ok()?;
    Some(video)
}

/// The problem codes of a `build.start` answer.
fn problem_codes(result: &Value) -> Vec<String> {
    let problems = result.get("problems").and_then(Value::as_array);
    let codes = problems.into_iter().flatten();
    let codes = codes.filter_map(|problem| problem.get("code")?.as_str());
    codes.map(str::to_owned).collect()
}

/// M6.1616: a build of a disc that came out too large says how lower rates make it fit (`fit`); with `fit`, the build
/// makes it again at them and it fits (`rebuilt`, `fittedBytes`), `disc.usage` says what they take off, and
/// `disc.forgetFit` takes them back. M6.1703: the DVD of 9 MB fits now from its first build (8.94 MB: the rate is the
/// highest at which its estimate fits); with its file system and navigation files counted for nothing
/// (`disccraft_dvd::UncountedFileSystem`, as `disccraft-build`'s tests of the fit have them), it comes out too large, as
/// before.
#[test]
fn a_build_with_fit_is_made_again_to_fit() {
    let Some(video) = noisy_fixture() else {
        eprintln!("ffmpeg not found; skipping");
        return;
    };
    let _uncounted = disccraft_dvd::UncountedFileSystem::for_tests();
    let dir = disccraft_test_support::TempDir::new("engine-fit").unwrap();
    let mut session = Session::new();
    let asset = session.project.add_asset(&video).unwrap();
    session.project.add_timeline(asset, None).unwrap();
    let capacity = 9_000_000_u64;
    let capacity_json = json!({ "custom": { "bytes": capacity } });
    session
        .execute("disc.setCapacity", &json!({ "capacity": capacity_json }))
        .unwrap();
    let (path, cache) = (dir.join("disc.iso"), dir.join("cache"));
    let build = json!({ "output": "iso", "path": path, "cache": cache });
    let plain = session.execute("build.start", &build).unwrap();
    assert!(
        problem_codes(&plain).contains(&"discTooLarge".to_owned()),
        "{plain}"
    );
    let taken_off = plain.pointer("/fit/takenOffBytes").and_then(Value::as_u64);
    assert!(taken_off.is_some_and(|bytes| bytes > 0), "{plain}");
    let before = plain.pointer("/fit/bitrateBefore").and_then(Value::as_u64);
    let after = plain.pointer("/fit/bitrateAfter").and_then(Value::as_u64);
    assert!(after < before, "{plain}");
    assert_eq!(
        (plain["fittedBytes"].as_u64(), plain["rebuilt"].as_u64()),
        (Some(0), Some(0))
    );

    let mut fitting = build.clone();
    fitting["fit"] = Value::Bool(true);
    let fitted = session.execute("build.start", &fitting).unwrap();
    assert!(
        !problem_codes(&fitted).contains(&"discTooLarge".to_owned()),
        "{fitted}"
    );
    assert!(std::fs::metadata(&path).unwrap().len() <= capacity);
    assert!(fitted["fit"].is_null(), "{fitted}");
    assert!(
        fitted["rebuilt"].as_u64().is_some_and(|times| times >= 1),
        "{fitted}"
    );
    let fitted_bytes = fitted["fittedBytes"].as_u64().unwrap_or(0);
    assert!(fitted_bytes > 0, "{fitted}");
    let usage = session.execute("disc.usage", &json!({})).unwrap();
    assert_eq!(usage["fittedBytes"].as_u64(), Some(fitted_bytes), "{usage}");

    let forgot = session.execute("disc.forgetFit", &json!({})).unwrap();
    assert_eq!(forgot["forgot"], Value::Bool(true));
    let usage = session.execute("disc.usage", &json!({})).unwrap();
    assert_eq!(usage["fittedBytes"].as_u64(), Some(0), "{usage}");
    let forgot = session.execute("disc.forgetFit", &json!({})).unwrap();
    assert_eq!(forgot["forgot"], Value::Bool(false));
}
