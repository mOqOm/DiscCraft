//! M6.1095: pictures are read by threads that do nothing else.
//!
//! Most readers of pictures share their work out (rayon). A thread of a pool that waits for its part of such work takes up
//! any other work of the pool meanwhile, and that may ask for the very picture that the thread is reading: it then waits for
//! a read that only itself can end. Two jobs that wanted one HEIC, a moment apart, never came to their end. So whatever is
//! read while others wait for it (a document of [`crate::doc_cache`], a media source being opened) is read here, and its
//! layers are put together here.
//!
//! M6.1216: and each read has a pool of its own while it lasts (a lane), whose threads do its parts and nothing else. In
//! one pool for every read, a thread that waited for a part of its read took up the next read. PhotoCraft's reader of
//! PSDs reads one at a time, and one that waits for its turn shares nothing out meanwhile: a thread that had a part of the
//! read with the turn took up another read, which waited for the turn, and the read with the turn never ended (one run in
//! about 40 of this crate's tests stopped so).
//!
//! M6.1236: PhotoCraft's reader and writer are called here and nowhere else in DiscCraft ([`import_document`],
//! [`save_document`]), so that neither runs on a thread of a pool that does other work too (storytold/photocraft#24782,
//! whose fix #24783 is not in the PhotoCraft DiscCraft uses). The writer (which seemed not to wait for a turn, M6.1216)
//! and the tests' reads were called on the caller's thread.

use std::cell::Cell;
use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex, PoisonError};
use std::thread::{Builder, scope};

use photocraft_doc::Document;
use rayon::{ThreadPool, ThreadPoolBuilder};

use crate::PhotoError;

/// The most reads at once, each on a lane of its own.
const MOST_LANES: usize = 4;

thread_local! {
    /// This thread is a lane's: it does a read or a part of one.
    static IN_LANE: Cell<bool> = const { Cell::new(false) };
}

/// The lanes made, the free ones among them, and who waits for one.
struct Lanes {
    free: Vec<Arc<ThreadPool>>,
    made: usize,
}

static LANES: (Mutex<Lanes>, Condvar) = (
    Mutex::new(Lanes {
        free: Vec::new(),
        made: 0,
    }),
    Condvar::new(),
);

/// A lane, its threads as many as the processor runs, taken for one read; free again when dropped.
struct Lane(Option<Arc<ThreadPool>>);

impl Lane {
    /// A free lane, made while fewer than [`MOST_LANES`] are; waits while every lane is taken. `None` when no lane's
    /// threads can be started.
    fn take() -> Option<Self> {
        let (lanes, freed) = &LANES;
        let mut state = lanes.lock().unwrap_or_else(PoisonError::into_inner);
        loop {
            if let Some(pool) = state.free.pop() {
                return Some(Self(Some(pool)));
            }
            if state.made < MOST_LANES {
                let lane = state.made;
                state.made = lane.saturating_add(1);
                drop(state);
                let made = ThreadPoolBuilder::new()
                    .thread_name(move |index| format!("disccraft-photo-{lane}-{index}"))
                    .start_handler(|_| IN_LANE.set(true))
                    .build();
                if let Ok(pool) = made {
                    return Some(Self(Some(Arc::new(pool))));
                }
                state = lanes.lock().unwrap_or_else(PoisonError::into_inner);
                state.made = state.made.saturating_sub(1);
                if state.made == 0 {
                    return None;
                }
            }
            state = freed.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
    }

    /// What `read` gives, read on this lane.
    fn read<T: Send>(&self, read: impl FnOnce() -> T + Send) -> T {
        match &self.0 {
            Some(pool) => pool.install(read),
            None => read(),
        }
    }
}

impl Drop for Lane {
    fn drop(&mut self) {
        if let Some(pool) = self.0.take() {
            let (lanes, freed) = &LANES;
            lanes
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .free
                .push(pool);
            freed.notify_one();
        }
    }
}

/// What `read` gives, read on a lane of its own (on this thread when none can be had).
fn on_a_lane<T: Send>(read: impl FnOnce() -> T + Send) -> T {
    match Lane::take() {
        Some(lane) => lane.read(read),
        None => read(),
    }
}

/// What `read` gives. Its work is shared out among threads of its own, and the calling thread takes up nothing else until
/// it is done. (`read` itself waits for no other read; it may wait for its turn, as PhotoCraft's reader does.)
pub(crate) fn apart<T: Send>(read: impl FnOnce() -> T + Send) -> T {
    // A read, or a part of one, on its lane; or a thread of no pool, which only waits.
    if IN_LANE.get() {
        return read();
    }
    if rayon::current_thread_index().is_none() {
        return on_a_lane(read);
    }
    // (A pool's thread takes up its pool's work also while it waits for another pool, but not while it waits for a thread.)
    let mut read = Some(read);
    let mut made = None;
    let waited = scope(|scope| {
        Builder::new()
            .name("disccraft-photo".to_owned())
            .spawn_scoped(scope, || made = read.take().map(on_a_lane))
            .map(|thread| thread.join())
    });
    if let Ok(Err(panic)) = waited {
        resume_unwind(panic);
    }
    match (made, read) {
        (Some(made), _) => made,
        // There is no thread to be had.
        (None, Some(read)) => read(),
        (None, None) => resume_unwind(Box::new("a picture was not read")),
    }
}

/// M6.1236: the document PhotoCraft's reader makes of `bytes`, the file at `path` (it tells the kind by the file's name),
/// read on a lane ([`apart`]). Every read of PhotoCraft's in DiscCraft is one of these: its reader reads one PSD at a time,
/// and one asked for on a thread of a pool that does other work too (`par_iter`, `rayon::join`, the global pool's too) may
/// wait for its turn for ever.
///
/// # Errors
///
/// When PhotoCraft cannot read the document, or its reader stops (a damaged file).
pub fn import_document(path: &Path, bytes: &[u8]) -> Result<Document, PhotoError> {
    crate::guarded(path, || {
        apart(|| {
            photocraft_io::import(crate::file_name(path), bytes)
                .map(|imported| imported.document)
                .map_err(|error| error.to_string())
        })
        .map_err(|message| PhotoError::Io {
            path: path.display().to_string(),
            message,
        })
    })
}

/// M6.1236: `doc` written by PhotoCraft's writer as `format` (`"psd"`, or a file name whose extension is the kind) to the
/// file at `path`, on a lane as its reads are ([`import_document`]).
///
/// # Errors
///
/// When PhotoCraft cannot write the document, its writer stops, or the file cannot be written.
pub fn save_document(doc: &Document, format: &str, path: &Path) -> Result<(), PhotoError> {
    let display = path.display().to_string();
    let written = catch_unwind(AssertUnwindSafe(|| {
        apart(|| {
            photocraft_io::export(doc, format, &photocraft_io::ExportOptions::default())
                .map(|exported| exported.bytes)
                .map_err(|error| error.to_string())
        })
    }))
    .map_err(|_| PhotoError::Invalid(format!("internal error while writing {display}")))?;
    let bytes = written.map_err(|message| PhotoError::Io {
        path: display.clone(),
        message,
    })?;
    std::fs::write(path, bytes).map_err(|error| PhotoError::Io {
        path: display,
        message: error.to_string(),
    })
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::panic)]

    use std::cell::Cell;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::sync::{Arc, Condvar, Mutex, mpsc};
    use std::thread::JoinHandle;
    use std::time::{Duration, Instant};

    use rayon::prelude::*;

    thread_local! {
        static READS: Cell<bool> = const { Cell::new(false) };
    }

    /// How many other jobs the thread of a pool that does `read` takes up meanwhile.
    fn taken_up(read: impl Fn() + Send + Sync) -> usize {
        let pool = rayon::ThreadPoolBuilder::new().num_threads(2);
        let pool = Arc::new(pool.build().unwrap());
        let (ended, taken) = (AtomicBool::new(false), AtomicUsize::new(0));
        std::thread::scope(|scope| {
            for _ in 0..3 {
                let _ = scope.spawn(|| {
                    while !ended.load(Ordering::SeqCst) {
                        pool.install(|| {
                            let _ = taken.fetch_add(usize::from(READS.get()), Ordering::SeqCst);
                        });
                        std::thread::sleep(Duration::from_micros(300));
                    }
                });
            }
            pool.install(|| {
                READS.set(true);
                read();
                READS.set(false);
            });
            ended.store(true, Ordering::SeqCst);
        });
        taken.into_inner()
    }

    /// Work in two parts, of which the second takes longer.
    fn shared_out() {
        for _ in 0..20 {
            let part = |length| move || std::thread::sleep(Duration::from_millis(length));
            let _ = rayon::join(part(1), part(4));
        }
    }

    /// One read at a time, as PhotoCraft's reader of PSDs lets: a read waits for its turn without sharing anything out.
    struct OneAtATime(Mutex<bool>, Condvar);

    impl OneAtATime {
        fn read(&self, work: impl FnOnce()) {
            let mut taken = self.0.lock().unwrap();
            while *taken {
                taken = self
                    .1
                    .wait_timeout(taken, Duration::from_millis(50))
                    .unwrap()
                    .0;
            }
            *taken = true;
            drop(taken);
            work();
            *self.0.lock().unwrap() = false;
            self.1.notify_all();
        }
    }

    /// Work shared out in two parts, which share theirs out again, `depth` times.
    fn shared_out_deep(depth: u32) {
        if depth == 0 {
            std::thread::sleep(Duration::from_micros(500));
            return;
        }
        let part = || shared_out_deep(depth - 1);
        let _ = rayon::join(part, part);
    }

    /// M6.1216: reads that wait for their turn, and share their work out once they have it, all come to their end. The
    /// threads of one pool took up the next read while they waited for a part of theirs: one that had a part of the read
    /// with the turn then waited for the turn, and that read never ended (PhotoCraft's reader of PSDs: one run of this
    /// crate's tests in about 40 stopped so).
    #[test]
    fn reads_that_wait_for_their_turn_all_end() {
        const CALLERS: u64 = 64;
        let turn = Arc::new(OneAtATime(Mutex::new(false), Condvar::new()));
        let (done, ended) = mpsc::channel();
        for index in 0..CALLERS {
            let (turn, done) = (Arc::clone(&turn), done.clone());
            let _ = std::thread::spawn(move || {
                std::thread::sleep(Duration::from_millis(index % 16));
                super::apart(|| turn.read(|| (0..4).for_each(|_| shared_out_deep(4))));
                let _ = done.send(());
            });
        }
        for _ in 0..CALLERS {
            assert!(
                ended
                    .recv_timeout(disccraft_test_support::LONGEST_WAIT)
                    .is_ok(),
                "the reads stopped"
            );
        }
    }

    #[test]
    fn a_thread_that_reads_takes_up_nothing_else() {
        // (Whether the other thread of the pool takes a part, which makes this one wait, is up to the processors: on a
        // busy machine it did not, now and then: M6.1216, about one run in eight with three runs at once.)
        assert!(
            (0..10).any(|_| taken_up(shared_out) > 0),
            "a thread that waits for its part"
        );
        assert_eq!(taken_up(|| super::apart(shared_out)), 0);

        // The pictures of a menu and those of a title, whose readers share their work out.
        let data = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data");
        let dir = disccraft_test_support::TempDir::new("photo-apart").unwrap();
        for name in ["four_colours.heic", "four_colours.avif"] {
            // (A document is read once.)
            let copies: Vec<PathBuf> = (0..10)
                .map(|number| {
                    let path = dir.path().join(format!("{number}-{name}"));
                    std::fs::copy(data.join(name), &path).unwrap();
                    path
                })
                .collect();
            let menu = taken_up(|| {
                for path in &copies {
                    assert!(crate::load_shared(path).is_ok());
                }
            });
            let title = taken_up(|| {
                for path in &copies {
                    assert!(crate::own_still(path).unwrap().read(path).is_ok());
                }
            });
            assert_eq!((menu, title), (0, 0), "{name}");
        }
    }

    /// M6.1106: nor while the layers of a document that is there are put together: the picture of one with a colour profile
    /// is made while others wait for it, as any photo of a title is.
    #[test]
    fn a_thread_that_puts_layers_together_takes_up_nothing_else() {
        const SIZE: (u32, u32) = (3_000, 2_000);
        let dir = disccraft_test_support::TempDir::new("photo-layers-apart").unwrap();
        let path = dir.path().join("layers.psd");
        let layer = |shade| crate::PsdLayer::Raster {
            name: format!("Layer {shade}"),
            visible: true,
            rgba: vec![shade; 3_000 * 2_000 * 4],
        };
        crate::write_layered_psd(&path, SIZE.0, SIZE.1, &[layer(90), layer(120)]).unwrap();
        let _ = crate::load_shared(&path).unwrap();
        let taken = taken_up(|| {
            for _ in 0..5 {
                let picture = crate::load_image(&path).unwrap();
                assert_eq!((picture.width, picture.height), SIZE);
            }
        });
        assert_eq!(taken, 0);
    }

    /// M6.1236: PhotoCraft's reader and writer, asked for at once on a pool of four that also puts pictures together (as a
    /// build makes its menus' pictures), by threads of no pool that give reads to the pool (as the slides of a show are
    /// opened on the picture pool), from `par_iter` on the pool, and on a thread of no pool, all come to their end.
    /// PhotoCraft's reader of PSDs reads one at a time (storytold/photocraft#24782): a read called on a thread of such a
    /// pool may wait for its turn for ever. Called so (PhotoCraft on the asking thread), this test stopped in about half of
    /// its runs. A read that stops fails the test [`disccraft_test_support::LONGEST_WAIT`] after the asking ends,
    /// instead of stopping it.
    #[test]
    fn photocraft_asked_from_a_busy_pool_and_threads_all_ends() {
        const DOCUMENTS: usize = 6;
        const SIZE: (u32, u32) = (1_024, 768);
        const ASKED_FOR: Duration = Duration::from_secs(3);
        const WATCHED: Duration = disccraft_test_support::LONGEST_WAIT;
        let dir = disccraft_test_support::TempDir::new("photo-pool-reads").unwrap();
        // PSDs of two layers of many shades, written by DiscCraft's own writer (PhotoCraft's).
        let documents: Vec<(PathBuf, Vec<u8>)> = (0..DOCUMENTS)
            .map(|number| {
                let path = dir.path().join(format!("{number}.psd"));
                let layer = |seed: usize| crate::PsdLayer::Raster {
                    name: format!("Layer {seed}"),
                    visible: true,
                    rgba: (0..SIZE.0 as usize * SIZE.1 as usize * 4)
                        .map(|at| (at.wrapping_mul(7).wrapping_add(seed * 13) % 251) as u8)
                        .collect(),
                };
                crate::write_layered_psd(&path, SIZE.0, SIZE.1, &[layer(number), layer(9)])
                    .unwrap();
                let bytes = std::fs::read(&path).unwrap();
                (path, bytes)
            })
            .collect();
        let read: Arc<Vec<photocraft_doc::Document>> = Arc::new(
            documents
                .iter()
                .map(|(path, bytes)| super::import_document(path, bytes).unwrap())
                .collect(),
        );
        let documents = Arc::new(documents);
        let until = Instant::now() + ASKED_FOR;
        let out = dir.path().to_path_buf();
        // Reads one; the first one of each round is written again too (into a file of the asker's own).
        let ask = move |documents: &[(PathBuf, Vec<u8>)], asker: &str, number: usize| {
            if Instant::now() >= until {
                return;
            }
            let (path, bytes) = &documents[number % DOCUMENTS];
            let doc = super::import_document(path, bytes).unwrap();
            assert_eq!(crate::rect_width_u32(doc.bounds()), Some(SIZE.0));
            if number == 0 {
                super::save_document(&doc, "psd", &out.join(format!("{asker}.psd"))).unwrap();
            }
        };
        let pool = Arc::new(
            rayon::ThreadPoolBuilder::new()
                .num_threads(4)
                .build()
                .unwrap(),
        );
        let mut threads: Vec<JoinHandle<()>> = Vec::new();
        for asker in ["one", "two", "three", "four"] {
            let (documents, ask, pool) = (Arc::clone(&documents), ask.clone(), Arc::clone(&pool));
            threads.push(std::thread::spawn(move || {
                let mut number = 0;
                while Instant::now() < until {
                    pool.install(|| ask(&documents, asker, number));
                    number = (number + 1) % DOCUMENTS;
                }
            }));
        }
        // (All three put the same picture together at the same time: with each its own, fewer runs stopped without the
        // lanes.)
        for _ in 0..3 {
            let (read, pool) = (Arc::clone(&read), Arc::clone(&pool));
            threads.push(std::thread::spawn(move || {
                let mut number = 0;
                while Instant::now() < until {
                    pool.install(|| {
                        let _ = photocraft_compose::flatten(&read[number]);
                    });
                    number = (number + 1) % DOCUMENTS;
                }
            }));
        }
        {
            let (documents, ask, pool) = (Arc::clone(&documents), ask.clone(), Arc::clone(&pool));
            threads.push(std::thread::spawn(move || {
                while Instant::now() < until {
                    pool.install(|| {
                        (0..DOCUMENTS)
                            .into_par_iter()
                            .for_each(|number| ask(&documents, "pool", number));
                    });
                }
            }));
        }
        {
            let (documents, ask) = (Arc::clone(&documents), ask.clone());
            threads.push(std::thread::spawn(move || {
                while Instant::now() < until {
                    (0..DOCUMENTS).for_each(|number| ask(&documents, "alone", number));
                }
            }));
        }
        let watched = until + WATCHED;
        while !threads.iter().all(JoinHandle::is_finished) {
            if Instant::now() > watched {
                panic!("PhotoCraft's reads stopped");
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        for thread in threads {
            thread.join().unwrap();
        }
    }

    /// M6.1236: only this module calls PhotoCraft's reader and writer: no other crate of the workspace depends on it, and
    /// no other file of this crate names it.
    #[test]
    fn photocraft_is_called_from_here_only() {
        let crate_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
        let workspace = crate_dir.join("../..");
        let mut manifests = vec![workspace.join("xtask/Cargo.toml")];
        for members in ["crates", "apps"] {
            for member in std::fs::read_dir(workspace.join(members)).unwrap() {
                manifests.push(member.unwrap().path().join("Cargo.toml"));
            }
        }
        let mut depends = Vec::new();
        for manifest in manifests {
            let text = std::fs::read_to_string(&manifest).unwrap_or_default();
            if text.contains("photocraft-io") {
                let member = manifest.parent().unwrap().file_name().unwrap();
                depends.push(member.to_string_lossy().into_owned());
            }
        }
        assert_eq!(depends, ["photo"]);

        fn naming(dir: &Path, found: &mut Vec<PathBuf>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    naming(&path, found);
                } else if path.extension().is_some_and(|extension| extension == "rs")
                    && std::fs::read_to_string(&path)
                        .unwrap()
                        .contains("photocraft_io")
                {
                    found.push(path);
                }
            }
        }
        let mut found = Vec::new();
        naming(&crate_dir.join("src"), &mut found);
        naming(&crate_dir.join("tests"), &mut found);
        assert_eq!(found, [crate_dir.join("src").join("apart.rs")]);
    }
}
