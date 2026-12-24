//! M6.1468: the estimate reads a file through for all that read all of it at the same time (M6.1462: a Blu-ray's
//! transport streams; a DVD's program streams too): the media reader opens it and its MPEG-2 GOPs are read while
//! DiscCraft's own index of it is made, and one file after another.

use std::error::Error;
use std::time::{Duration, Instant};

use disccraft_project::Project;

#[test]
fn a_file_is_opened_and_its_gops_read_while_it_is_indexed() -> Result<(), Box<dyn Error>> {
    let dir = disccraft_test_support::TempDir::new("read-together")?;
    let mark = "read-together-film";
    let file = dir.join(format!("{mark}.mpg"));
    std::fs::write(
        &file,
        crate::asked_once::packed(&crate::asked_once::video(60)?)?,
    )?;
    let mut project = Project::default();
    let video = project.add_asset(&file)?;
    let _ = project.add_timeline(video, None)?;
    // Its index and its GOPs are read as slowly as a long file's, until this test says.
    disccraft_transcode::ts_index::slow_indexes_for_tests(
        mark,
        disccraft_test_support::LONGEST_WAIT,
    );
    disccraft_transcode::slow_group_reads_for_tests(mark, disccraft_test_support::LONGEST_WAIT);
    let estimate = std::thread::spawn(move || disccraft_dvd::estimate(&project).is_ok());
    let started = Instant::now();
    let mut together = false;
    while started.elapsed() < Duration::from_secs(60) {
        // (Asked without reading the file through.)
        if disccraft_transcode::probe_ready(&file)
            && disccraft_transcode::reading_groups(&file)
            && !disccraft_transcode::ts_index::is_made(&file)
        {
            together = true;
            break;
        }
        std::thread::sleep(Duration::from_millis(5));
    }
    disccraft_transcode::ts_index::slow_indexes_for_tests(mark, Duration::ZERO);
    disccraft_transcode::slow_group_reads_for_tests(mark, Duration::ZERO);
    let estimated = estimate.join().map_err(|_| "the estimate panicked")?;
    assert!(
        together,
        "the file was not opened and its GOPs read while it was indexed"
    );
    assert!(estimated);
    assert!(disccraft_transcode::ts_index::is_made(&file));
    Ok(())
}
