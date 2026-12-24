//! Which DiscCraft this is (M6.1170): what the window, the command line, the control channel, the MCP servers, the logs
//! and the crash records say, so that a report of a problem tells one release from another. (All of them are 0.1.0 to
//! Cargo.) `apps/disccraft/build.rs` takes this file in for the properties of `disccraft.exe`, so it uses nothing else of
//! the crate.

/// The release this build was made for, without its `v` (0.1.0-alpha.29): `DISCCRAFT_RELEASE`, the tag that the release
/// workflow sets when it builds the published programs. `None` for a build from the source.
#[must_use]
pub fn release() -> Option<&'static str> {
    release_of(option_env!("DISCCRAFT_RELEASE"))
}

/// The version releases are compared with: the release, or the package's number.
#[must_use]
pub fn number() -> &'static str {
    release().unwrap_or(env!("CARGO_PKG_VERSION"))
}

/// The version as reports have it: the release, or that this is a build from the source. (In English: the window's own
/// text is in the language chosen.)
#[must_use]
pub fn text() -> &'static str {
    release().unwrap_or(concat!(env!("CARGO_PKG_VERSION"), " (development build)"))
}

/// The commit this build was made from, its first twelve digits (M6.1360): `DISCCRAFT_COMMIT`, which the release workflow
/// sets. `None` for a build from the source.
#[must_use]
pub fn commit() -> Option<&'static str> {
    commit_of(option_env!("DISCCRAFT_COMMIT"))
}

fn commit_of(commit: Option<&str>) -> Option<&str> {
    let commit = commit?.trim();
    let hex = commit.chars().all(|c| c.is_ascii_hexdigit());
    (hex && !commit.is_empty()).then(|| commit.get(..12).unwrap_or(commit))
}

/// The version in the release tag `tag`. (The workflow sets an empty one when it builds without a release.)
fn release_of(tag: Option<&str>) -> Option<&str> {
    let tag = tag?.trim();
    let version = tag.strip_prefix(['v', 'V']).unwrap_or(tag);
    (!version.is_empty()).then_some(version)
}

#[cfg(test)]
mod tests {
    use super::{commit_of, number, release, release_of, text};

    #[test]
    fn a_tag_is_the_release_it_names() {
        for (tag, version) in [
            (None, None),
            (Some(""), None),
            (Some(" \n"), None),
            (Some("v"), None),
            (Some("v0.1.0-alpha.29"), Some("0.1.0-alpha.29")),
            (Some(" V1.0.0\n"), Some("1.0.0")),
            (Some("0.2.0-beta.1"), Some("0.2.0-beta.1")),
        ] {
            assert_eq!(release_of(tag), version, "{tag:?}");
        }
    }

    #[test]
    fn a_commit_is_twelve_digits() {
        for (commit, said) in [
            (None, None),
            (Some(""), None),
            (Some("main"), None),
            (
                Some("f2e25c7712ab34cd56ef7890f2e25c7712ab34cd\n"),
                Some("f2e25c7712ab"),
            ),
            (Some("f2e25c77"), Some("f2e25c77")),
        ] {
            assert_eq!(commit_of(commit), said, "{commit:?}");
        }
    }

    /// A build without a tag says so; one with it says nothing but the release.
    #[test]
    fn a_build_from_the_source_says_so() {
        match release() {
            Some(release) => assert_eq!((number(), text()), (release, release)),
            None => {
                assert_eq!(number(), env!("CARGO_PKG_VERSION"));
                assert_eq!(text(), format!("{} (development build)", number()));
            }
        }
    }
}
