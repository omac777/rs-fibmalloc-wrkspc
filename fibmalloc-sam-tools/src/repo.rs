//! Locating the tree the tools read, and the artefacts a build left behind.
//!
//! # Why this is shared
//!
//! Every engine had its own copy of the same walk-up-from-the-working-directory search, and the workspace split
//! broke all of them at once. That is the argument for one module: the question "where is the repository" has one
//! answer, and four implementations of it are four chances for the gates to disagree about which tree they
//! audited. A citation gate and a mutation gate reporting on different checkouts is precisely the failure the
//! retired shell harnesses had.
//!
//! # Why the working directory is no longer enough
//!
//! The tools used to live inside the tree they audit, at `fibmalloc-core/src/tools/`, so walking up from the
//! process's working directory reached the repository in one or two steps. They are now a sibling crate, and a
//! test or binary built from here runs with this crate's directory as its working directory. No number of
//! `parent()` steps from a sibling reaches a sibling: the repository is beside the tools, not above them.
//!
//! So the search is, in order:
//!
//! 1. `FIBMALLOC_REPO`, if it names a real repository. An explicit override always wins, and a caller that set it
//!    to a nonexistent path gets a failure rather than a silent fallback to a different tree.
//! 2. The sibling of the crate that was compiled, from `CARGO_MANIFEST_DIR`. Cargo bakes this in at build time,
//!    so it names the checkout the gate was built from even when the process runs elsewhere, which is what makes
//!    `cargo test` from the workspace root work without environment setup.
//! 3. Walking up from the working directory, which still serves a plain checkout of the library on its own, with
//!    no tooling crate beside it.

use std::path::{Path, PathBuf};

/// The repository: the `rs-fibmalloc` checkout holding `fibmalloc-core/` and `docs-sam/`.
///
/// Both markers are required, not either. `fibmalloc-core` alone is matched by any checkout of the library, and
/// `docs-sam` alone by a documentation scratch tree; the pair is what identifies the tree these tools were
/// written against, and a gate that accepted a partial match would report findings about files nobody intended
/// to check.
pub fn root() -> Option<PathBuf> {
    if let Some(v) = std::env::var_os("FIBMALLOC_REPO") {
        let p = PathBuf::from(v);
        return is_repo(&p).then_some(p);
    }
    // `CARGO_MANIFEST_DIR` for anything built from the tooling crate is that crate's directory, and the library
    // is its sibling. For a build from the library alone the variable points at the library's own manifest
    // directory, whose sibling test misses the marker and falls through to the walk-up below.
    if let Some(v) = std::env::var_os("CARGO_MANIFEST_DIR") {
        let sibling = PathBuf::from(v).join("..").join(REPO_DIR);
        if is_repo(&sibling) {
            return Some(normalise(&sibling));
        }
    }
    let mut d = std::env::current_dir().ok()?;
    loop {
        if is_repo(&d) {
            return Some(d);
        }
        if !d.pop() {
            return None;
        }
    }
}

/// The directory name the repository is expected to have beside the tooling crate.
const REPO_DIR: &str = "rs-fibmalloc";

/// Whether `p` is the tree these tools read.
pub fn is_repo(p: &Path) -> bool {
    p.join("fibmalloc-core").join("src").is_dir() && p.join("docs-sam").is_dir()
}

/// Where a build put its artefacts.
///
/// `CARGO_TARGET_DIR` wins, because pointing the target directory elsewhere is normal on this board. Failing
/// that, the location is read off the running executable: an integration test or a binary lives at
/// `<target>/<profile>/deps/<name>-<hash>`, so two steps up from it is the target directory the artefact was
/// built into. That is exact, where a guess relative to the repository root would look in the wrong tree now
/// that the workspace root and the repository are different directories.
///
/// The root-relative `target` is kept as a last resort for a tool run outside a cargo build, such as a binary
/// invoked by hand from a checkout.
pub fn target_dir() -> Option<PathBuf> {
    if let Some(v) = std::env::var_os("CARGO_TARGET_DIR") {
        let p = PathBuf::from(v);
        return Some(if p.is_absolute() { p } else { root()?.join(p) });
    }
    if let Some(exe) = std::env::current_exe().ok() {
        // <target>/<profile>/deps/<exe>  ->  <target>
        if let Some(target) = exe.parent().and_then(|d| d.parent()).and_then(|d| d.parent()) {
            if target.is_dir() {
                return Some(target.to_path_buf());
            }
        }
    }
    root().map(|r| r.join("target"))
}

/// Collapse a `..` in a path built from an environment variable, so a reported root reads as a location rather
/// than as an expression. Only cosmetic: every use is a filesystem path that resolves either way.
fn normalise(p: &Path) -> PathBuf {
    match std::fs::canonicalize(p) {
        Ok(c) => c,
        Err(_) => p.to_path_buf(),
    }
}
