//! M6.1556: what the video of a menu whose picture stands still under its sound is coded in is remembered between runs of
//! the program, in the media cache's facts: a run after the first counts the menu without coding its picture again (each
//! run of the command line coded all of them again, half a minute for a project of 100 on a busy PC), and takes what is
//! remembered as it is. A wrong answer only changes what the menu is counted at: the build codes the menu as large as it
//! is, and the disc is the same. One that is damaged or hostile is coded again. Each run is this program started again,
//! the media cache in a folder of the test's.

use std::path::Path;
use std::process::Command;

use disccraft_project::{AudioTrack, Link, MenuBackground, Project};
use disccraft_test_support::TempDir;

/// What tells this program, started again, to run once: `<what it does>|<the test's folder>`.
const RUN: &str = "DISCCRAFT_TEST_STILL_MENU_RUN";
/// The test, by its name in the program.
const NAME: &str = "a_still_menus_size_is_remembered_between_runs";
/// How the answers are kept in the facts file.
const ANSWER: &str = "answer stillmenu\t";

/// A picture whose every pixel is another, of a DVD's menu, at `path`.
fn picture(path: &Path) {
    let file = std::io::BufWriter::new(std::fs::File::create(path).unwrap());
    let mut encoder = png::Encoder::new(file, 720, 480);
    encoder.set_color(png::ColorType::Rgb);
    encoder.set_depth(png::BitDepth::Eight);
    let mut seed = 0x0615_5600_u32;
    let pixels: Vec<u8> = (0..720 * 480 * 3)
        .map(|_| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        })
        .collect();
    encoder
        .write_header()
        .unwrap()
        .write_image_data(&pixels)
        .unwrap();
}

/// `seconds` of 48 kHz 16-bit stereo silence at `path`.
fn silence(path: &Path, seconds: u32) {
    let data = 48_000 * 4 * seconds;
    let mut wav = [b"RIFF", &(36 + data).to_le_bytes()[..], b"WAVEfmt "].concat();
    wav.extend(16_u32.to_le_bytes());
    wav.extend([1_u16, 2].map(u16::to_le_bytes).as_flattened());
    wav.extend(
        [48_000_u32, 48_000 * 4]
            .map(u32::to_le_bytes)
            .as_flattened(),
    );
    wav.extend([4_u16, 16].map(u16::to_le_bytes).as_flattened());
    wav.extend([b"data", &data.to_le_bytes()[..]].concat());
    wav.resize(wav.len() + data as usize, 0);
    std::fs::write(path, wav).unwrap();
}

/// A DVD that starts with a menu: the picture under 12 seconds of sound, beside a title of the sound alone.
fn project(dir: &Path) -> Project {
    let mut project = Project::default();
    let picture = project.add_asset(&dir.join("picture.png")).unwrap();
    let sound = project.add_asset(&dir.join("sound.wav")).unwrap();
    let title = project.add_empty_timeline(None).unwrap();
    let found = project.timeline_mut(title).unwrap();
    found.audio.push(AudioTrack::of(sound));
    let menu = project.add_menu(None).unwrap();
    let found = project.menu_mut(menu).unwrap();
    found.background = MenuBackground::image(picture);
    found.audio = Some(sound);
    project.settings.first_play = Link::Menu {
        id: menu,
        button: None,
    };
    project
}

/// One run of the program: says what the estimate counts the menus at, and with `build` a hash of the disc's files.
fn run_once(what: &str, dir: &Path) {
    disccraft_transcode::enable_probe_cache(&dir.join("cache"));
    let project = project(dir);
    let menus = disccraft_dvd::estimate(&project).unwrap().menu_bytes;
    let mut said = format!("menus {menus}");
    if what == "build" {
        let out = dir.join("disc");
        let _ = std::fs::remove_dir_all(&out);
        let _ = disccraft_dvd::build_video_ts(&project, &out).unwrap();
        let mut files: Vec<_> = std::fs::read_dir(out.join("VIDEO_TS"))
            .unwrap()
            .map(|entry| entry.unwrap().path())
            .collect();
        files.sort();
        let hash = files.iter().fold(0xcbf2_9ce4_8422_2325_u64, |hash, file| {
            let bytes = std::fs::read(file).unwrap();
            bytes.iter().fold(hash, |hash, byte| {
                (hash ^ u64::from(*byte)).wrapping_mul(0x0000_0100_0000_01b3)
            })
        });
        said.push_str(&format!(" disc {hash:016x} of {} files", files.len()));
        std::fs::remove_dir_all(&out).unwrap();
    }
    println!("still menu run: {said}");
}

/// Starts this program again to run once (`what`) on the test's folder `dir`: what it said.
fn again(what: &str, dir: &Path) -> String {
    let name = module_path!()
        .split_once("::")
        .map_or_else(|| NAME.to_owned(), |(_, path)| format!("{path}::{NAME}"));
    let ran = Command::new(std::env::current_exe().unwrap())
        .args([name.as_str(), "--exact", "--nocapture"])
        .env(RUN, format!("{what}|{}", dir.display()))
        .output()
        .unwrap();
    let said = String::from_utf8_lossy(&ran.stdout);
    assert!(
        ran.status.success() && said.contains("test result: ok. 1 passed"),
        "{said}{}",
        String::from_utf8_lossy(&ran.stderr)
    );
    let line = said
        .lines()
        .find_map(|line| line.strip_prefix("still menu run: "));
    line.unwrap().to_owned()
}

/// What the menus are counted at, of what a run said.
fn menus(said: &str) -> u64 {
    let menus = said.strip_prefix("menus ").unwrap();
    menus.split(' ').next().unwrap().parse().unwrap()
}

/// The answers in the facts file of `dir`: what each is about, and the answer.
fn answers(dir: &Path) -> Vec<(String, String)> {
    let facts = std::fs::read(dir.join("cache").join("media-facts.tsv")).unwrap();
    let facts = String::from_utf8_lossy(&facts);
    let answers = facts.lines().filter_map(|line| line.strip_prefix(ANSWER));
    let answers = answers.map(|line| line.rsplit_once('\t').unwrap());
    answers
        .map(|(about, answer)| (about.to_owned(), answer.to_owned()))
        .collect()
}

/// Writes `lines` at the end of the facts file of `dir`, as another program would.
fn write_at_the_end(dir: &Path, lines: &[u8]) {
    use std::io::Write;
    let facts = dir.join("cache").join("media-facts.tsv");
    let mut file = std::fs::OpenOptions::new()
        .append(true)
        .open(facts)
        .unwrap();
    file.write_all(lines).unwrap();
}

#[test]
fn a_still_menus_size_is_remembered_between_runs() {
    if let Some(run) = std::env::var_os(RUN) {
        let run = run.to_string_lossy().into_owned();
        let (what, dir) = run.split_once('|').unwrap();
        return run_once(what, Path::new(dir));
    }
    let dir = TempDir::new("still-menus-kept").unwrap();
    picture(&dir.join("picture.png"));
    silence(&dir.join("sound.wav"), 12);

    // The first run codes the picture and remembers what it is coded in; the next counts the menu the same.
    let first = again("estimate", dir.path());
    let kept = answers(dir.path());
    assert_eq!(kept.len(), 1, "{kept:?}");
    let (about, answer) = kept.into_iter().next().unwrap();
    let numbers: Vec<u64> = answer.split(' ').map(|n| n.parse().unwrap()).collect();
    assert_eq!(numbers.len(), 5, "{answer}");
    assert_eq!(again("estimate", dir.path()), first);
    assert_eq!(answers(dir.path()).len(), 1);

    // A wrong answer that a start can have is taken as it is (the picture is not coded: it would be counted as before),
    // and the menu is counted otherwise; the build codes the menu as large as it is, and the disc is the same.
    let mut wrong = numbers.clone();
    wrong[2] = (wrong[2] / 2).max(1);
    let wrong: Vec<String> = wrong.iter().map(u64::to_string).collect();
    write_at_the_end(
        dir.path(),
        format!("{ANSWER}{about}\t{}\n", wrong.join(" ")).as_bytes(),
    );
    let built_wrong = again("build", dir.path());
    assert!(menus(&built_wrong) < menus(&first), "{built_wrong} {first}");
    write_at_the_end(
        dir.path(),
        format!("{ANSWER}{about}\t{answer}\n").as_bytes(),
    );
    let built = again("build", dir.path());
    assert_eq!(menus(&built), menus(&first));
    let disc = |said: &str| said.split_once(" disc ").unwrap().1.to_owned();
    assert_eq!(disc(&built_wrong), disc(&built), "the disc is the same");

    // Damaged or hostile answers: coded again (counted as the first run counted it), and the true one remembered.
    let mut hostile = Vec::new();
    for value in [
        "-1 2 3 4 5",
        "NaN NaN NaN NaN NaN",
        "inf inf inf inf inf",
        "1e400 1 1 1 1",
        "18446744073709551615 18446744073709551615 18446744073709551615 1 1",
        "99999999999999999999999 1 1 1 1",
        "0 0 0 0 0",
        "1 2 3",
        "1 2 3 4 5 6",
        "",
    ] {
        hostile.extend(format!("{ANSWER}{about}\t{value}\n").into_bytes());
    }
    // (And a torn line and bytes that are no text.)
    hostile.extend(format!("{ANSWER}{about}").into_bytes());
    hostile.extend([0xFF, 0xFE, 0x00, b'\t', 0x80, b'\n']);
    hostile.extend(format!("{ANSWER}{about}\t-5 -5 -5 -5 -5\n").into_bytes());
    write_at_the_end(dir.path(), &hostile);
    assert_eq!(menus(&again("estimate", dir.path())), menus(&first));
    let last = answers(dir.path()).pop().unwrap();
    assert_eq!(last, (about, answer));
}
