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
//! 2. The sibling of the crate that was compiled, from `CARGO_MANIFEST_DIR` *baked in at build time* by
//!    [`option_env!`], with the variable of the same name as a fallback. Cargo sets that variable for the
//!    compilation and for the test processes it spawns, but not for a binary invoked by hand, so reading it at
//!    runtime alone made the second rule apply only under `cargo test` while this text claimed the build had
//!    baked it in. The discrepancy was measured rather than argued: `./target/debug/fib-quote-sam --triage
//!    rs-fibmalloc/...` from the workspace root answered `repository not found`, which sent a reader to set an
//!    environment variable for a tool whose binary is already sitting inside the tree it audits.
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
    // Baked in by `option_env!` so the value survives a hand-invoked binary, which cargo never hands a
    // `CARGO_MANIFEST_DIR` at run time. The runtime variable is consulted second, because a binary copied out of
    // its build tree should still answer for the checkout it is being run beside over the one it was compiled
    // in, and because a relocated `target/` makes the baked path stale in exactly the case the variable exists
    // to cover.
    let manifest = std::env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .or_else(|| option_env!("CARGO_MANIFEST_DIR").map(PathBuf::from));
    if let Some(v) = manifest {
        let sibling = v.join("..").join(REPO_DIR);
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

/// Cargo's own marker for a target directory. Every directory cargo creates to hold artefacts has one at its
/// root, so it identifies that directory without the resolver needing to know how far below it the running
/// executable sits.
const TARGET_MARKER: &str = "CACHEDIR.TAG";

/// Whether `p` is the tree these tools read.
pub fn is_repo(p: &Path) -> bool {
    p.join("fibmalloc-core").join("src").is_dir() && p.join("docs-sam").is_dir()
}

/// Where a build put its artefacts.
///
/// `CARGO_TARGET_DIR` wins, because pointing the target directory elsewhere is normal on this board. Failing
/// that, the location is read off the running executable: an integration test or a binary always lives somewhere
/// below `<target>/`, so the artefact directory is an ancestor of it. That is exact, where a guess relative to
/// the repository root would look in the wrong tree now that the workspace root and the repository are different
/// directories.
///
/// The ancestor is found by walking up to the directory holding [`TARGET_MARKER`], not by counting steps, because
/// the depth is not fixed. Three steps is right for `<target>/<profile>/deps/<name>-<hash>`, but a harness built
/// to `<target>/<profile>/build/<pkg>/<hash>/out/<name>-<hash>` is one deeper, and a fixed count then returns
/// `<target>/<profile>/build/<pkg>` without complaint. A gate reading the rlib through that reports `no rlib
/// found. Build one first` against a tree that has been built, which is the least useful failure there is: a
/// correct message about a false premise. Both layouts exist here, because the two build drivers place harness
/// executables differently.
///
/// The root-relative `target` is kept as a last resort for a tool run outside a cargo build, such as a binary
/// invoked by hand from a checkout.
pub fn target_dir() -> Option<PathBuf> {
    if let Some(v) = std::env::var_os("CARGO_TARGET_DIR") {
        let p = PathBuf::from(v);
        return Some(if p.is_absolute() { p } else { root()?.join(p) });
    }
    if let Some(d) = std::env::current_exe()
        .ok()
        .and_then(|exe| target_dir_for(&exe))
    {
        return Some(d);
    }
    root().map(|r| r.join("target"))
}

/// The marked target directory containing `exe`, found by walking up from the directory holding it. Separate
/// from [`target_dir`] so the walk can be tested against a layout that does not match the running harness.
pub fn target_dir_for(exe: &Path) -> Option<PathBuf> {
    let mut dir = exe.parent().map(PathBuf::from);
    while let Some(d) = dir {
        if d.join(TARGET_MARKER).is_file() {
            return Some(d);
        }
        dir = d.parent().map(PathBuf::from);
    }
    None
}

/// Collapse a `..` in a path built from an environment variable, so a reported root reads as a location rather
/// than as an expression. Only cosmetic: every use is a filesystem path that resolves either way.
fn normalise(p: &Path) -> PathBuf {
    match std::fs::canonicalize(p) {
        Ok(c) => c,
        Err(_) => p.to_path_buf(),
    }
}
