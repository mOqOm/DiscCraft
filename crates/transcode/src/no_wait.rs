//! M6.1367: the window's thread does not wait for what is worked out of a media file on a thread of its own: whether H.264
//! goes on a Blu-ray as it is (`disccraft_dvd`'s `kept_hrd`: all of its pictures read, seconds to a minute for a long
//! recording). Its pass holds a [`NoWait`]; what it asks then is answered as it would be without that answer (as the file's
//! headers say), the answer is worked out meanwhile on a thread of its own, and the window draws again once it is
//! ([`not_waited`] tells it that an answer was not waited for). A build, the command line and the tools wait, as before.
//!
//! M6.1399: an MPEG-2 video's GOPs (M6.668, read on a thread of their own when the file is imported or the project opened)
//! are not taken as anything until they are read: an edit that puts a chapter or a cut on them cannot be made without them.
//! The window's edits hold a [`PutOff`]: one that asks for them while they are read is not made now ([`unread`] names the
//! files), and is made once they are.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};

thread_local! {
    /// Whether this thread waits for an answer worked out on another thread (`false` while a [`NoWait`] says so).
    static WAITS: Cell<bool> = const { Cell::new(true) };
    /// How many answers this thread did not wait for.
    static NOT_WAITED: Cell<u64> = const { Cell::new(0) };
    /// M6.1399: whether this thread's edit is put off while what it needs is read ([`PutOff`]).
    static PUTS_OFF: Cell<bool> = const { Cell::new(false) };
    /// M6.1399: the files whose GOPs this thread's edits found still being read, in the order they were asked for.
    static UNREAD: RefCell<Vec<PathBuf>> = const { RefCell::new(Vec::new()) };
    /// M6.1399: how many times this thread was not told GOPs because they were being read.
    static ASKED_UNREAD: Cell<u64> = const { Cell::new(0) };
}

/// The most files [`unread`] names (an edit asks for a few).
const MOST_UNREAD: usize = 64;

/// M6.1367: while it lives, this thread does not wait (`on`) for what is worked out of a media file on a thread of its own:
/// it is answered as if it were not there to know, and [`not_waited`] counts it. The window's pass and the commands it runs
/// hold one; one that waits again (`on` false) is held where an answer must be the right one (the project check the user
/// asks for, the tools' commands).
#[must_use = "the thread waits again once this is dropped"]
#[derive(Debug)]
pub struct NoWait {
    before: bool,
}

impl NoWait {
    /// This thread does not wait (`on`) or does (`!on`) until this is dropped.
    pub fn begin(on: bool) -> Self {
        Self {
            before: WAITS.with(|waits| waits.replace(!on)),
        }
    }
}

impl Drop for NoWait {
    fn drop(&mut self) {
        WAITS.with(|waits| waits.set(self.before));
    }
}

/// Whether this thread waits for an answer worked out on another thread (no [`NoWait`] says otherwise).
#[must_use]
pub fn waits_for_answers() -> bool {
    WAITS.with(Cell::get)
}

/// How many answers this thread has not waited for ([`NoWait`]): an asker that sees it change knows that what it was told
/// is not the answer yet, and asks again later.
#[must_use]
pub fn not_waited() -> u64 {
    NOT_WAITED.with(Cell::get)
}

/// Counts an answer this thread did not wait for ([`not_waited`]).
pub fn note_not_waited() {
    NOT_WAITED.with(|count| count.set(count.get().wrapping_add(1)));
}

/// M6.1399: while it lives (`on`), an edit this thread makes is put off while an MPEG-2 video's GOPs it needs are read on a
/// thread of their own (seconds for a long file just imported): asking for them does not wait, and answers that they are not
/// known ([`unread`] names the file). Not while the thread waits for answers ([`NoWait`] off: the tools' commands).
#[must_use = "the edits wait again once this is dropped"]
#[derive(Debug)]
pub struct PutOff {
    before: bool,
}

impl PutOff {
    /// This thread's edits are put off (`on`) or not until this is dropped; what was named unread before is forgotten.
    pub fn begin(on: bool) -> Self {
        UNREAD.with(|unread| unread.borrow_mut().clear());
        Self {
            before: PUTS_OFF.with(|puts_off| puts_off.replace(on)),
        }
    }
}

impl Drop for PutOff {
    fn drop(&mut self) {
        PUTS_OFF.with(|puts_off| puts_off.set(self.before));
    }
}

/// M6.1399: whether this thread puts its edit off rather than wait for what is read on a thread of its own ([`PutOff`]).
#[must_use]
pub fn puts_off() -> bool {
    PUTS_OFF.with(Cell::get) && !waits_for_answers()
}

/// M6.1399: notes that this thread did not wait for `path`'s GOPs (M6.1422: or for whether it is film, `crate::is_film`)
/// ([`unread`], [`asked_unread`]).
pub fn note_unread(path: &Path) {
    ASKED_UNREAD.with(|count| count.set(count.get().wrapping_add(1)));
    UNREAD.with(|unread| {
        let mut unread = unread.borrow_mut();
        if unread.len() < MOST_UNREAD && !unread.iter().any(|known| known == path) {
            unread.push(path.to_path_buf());
        }
    });
}

/// M6.1399: the files whose GOPs this thread did not wait for since its [`PutOff`] began: an edit that asked for one is
/// made again once it is read.
#[must_use]
pub fn unread() -> Vec<PathBuf> {
    UNREAD.with(|unread| unread.borrow().clone())
}

/// M6.1399: how many times this thread was not told GOPs because they were being read ([`note_unread`]): a command that sees
/// it change was put off, though the file was named before.
#[must_use]
pub fn asked_unread() -> u64 {
    ASKED_UNREAD.with(Cell::get)
}

#[cfg(test)]
mod tests {
    use super::{
        NoWait, PutOff, asked_unread, not_waited, note_not_waited, note_unread, puts_off, unread,
        waits_for_answers,
    };
    use std::path::Path;

    /// M6.1399: a thread puts its edits off only while told to and while it does not wait for answers; what it found unread
    /// is named once, and forgotten when the next edit begins.
    #[test]
    fn a_thread_puts_off_its_edits_only_while_told_to() {
        assert!(!puts_off());
        let _pass = NoWait::begin(true);
        {
            let _edit = PutOff::begin(true);
            assert!(puts_off());
            let asked = asked_unread();
            note_unread(Path::new("a.mpg"));
            note_unread(Path::new("a.mpg"));
            note_unread(Path::new("b.mpg"));
            assert_eq!(unread(), [Path::new("a.mpg"), Path::new("b.mpg")]);
            assert_eq!(asked_unread(), asked + 3, "each ask is counted");
            {
                let _tool = NoWait::begin(false);
                assert!(!puts_off(), "a thread that waits does not put off");
            }
            let _again = PutOff::begin(true);
            assert!(unread().is_empty());
        }
        assert!(!puts_off());
        let _off = PutOff::begin(false);
        assert!(!puts_off());
    }

    /// A thread waits but while a [`NoWait`] says otherwise; one inside another holds until it ends, and the thread is as
    /// it was after both.
    #[test]
    fn a_thread_waits_but_while_told_not_to() {
        assert!(waits_for_answers());
        {
            let _pass = NoWait::begin(true);
            assert!(!waits_for_answers());
            {
                let _check = NoWait::begin(false);
                assert!(waits_for_answers());
            }
            assert!(!waits_for_answers());
            let before = not_waited();
            note_not_waited();
            assert_eq!(not_waited(), before + 1);
        }
        assert!(waits_for_answers());
        let other = std::thread::spawn(|| {
            let _pass = NoWait::begin(true);
            waits_for_answers()
        });
        assert_eq!(other.join().ok(), Some(false));
        assert!(waits_for_answers(), "another thread's does not count here");
    }
}
