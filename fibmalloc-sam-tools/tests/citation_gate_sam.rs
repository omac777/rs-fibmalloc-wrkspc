//! Citation gate: does this repository still point at itself correctly?
//!
//! Replaces the retired shell gates (`check-citations-sam.sh`, `check-bare-citations-sam.sh`, and the deleted
//! `check-cited-drift-sam.sh`) with Rust test cases, so the checker is the same language as the code it audits
//! and its own logic is testable rather than shell-quoted.
//!
//! The engine lives in `../src/citation.rs` and is pulled in by path rather than through the library:
//! `fibmalloc-core` is `no_std` for everything that ships, because an allocator cannot depend on an allocator,
//! and an audit tool that reads files with `std::fs` must not change that. Including it here compiles the same
//! source the command-line tool will use, so the gate and the tool cannot disagree about what a citation is.
//!
//! # Naming convention
//!
//! Every test in this file ends in `_sam`. Tests whose names contain `gate` assert on the state of the
//! repository and are the replacements for the shell gates; the rest are ordinary unit tests of the engine's
//! parsing. Select one set or the other:
//!
//! ```text
//! cargo test -p fibmalloc-sam-tools --test citation_gate_sam -- gate
//! cargo test -p fibmalloc-sam-tools --test citation_gate_sam -- --skip gate
//! ```

// The engine is a module of `fibmalloc-sam-tools` now, so this gate and the `fib-citation-sam` binary link the
// same compilation rather than each including the source by path. That is what makes "the gate and the CLI
// cannot disagree about what a citation is" a property of the build instead of a property of two files that
// happen to point at the same path today. No `allow(dead_code)` is needed either: the engine is compiled once,
// in the library, where every `pub` item is reachable from the crate root.
use fibmalloc_sam_tools::citation;

use citation::{Citation, Coord, Repo, Role, Site, parse_clusters};
use std::path::{Path, PathBuf};

/// Delegates to the library's single implementation of the advisory rule; see `citation_guard`.
fn advisory(what: &str, body: impl FnOnce() + std::panic::UnwindSafe) {
    fibmalloc_sam_tools::citation_guard(what, body)
}

/// Build a throwaway repository skeleton with known line counts, so the detector can be proved to detect.
///
/// This exists because widening resolution to remove false positives can equally remove true positives. An
/// assertion that the real tree is clean cannot distinguish a correct audit from an audit that stopped checking,
/// and that is the failure mode which retired the previous gate. A planted defect caught here is the evidence
/// that the green gate above means something.
///
/// `tag` makes the directory unique per caller. The harness runs tests in parallel, and a shared scratch root
/// would mean one test's planted citation is visible to another's audit, so counts would depend on scheduling.
fn synth_repo_sam(tag: &str, files: &[(&str, usize)]) -> PathBuf {
    let root = std::env::temp_dir().join(format!(
        "citation-sam-{}-{}-{}",
        std::process::id(),
        tag,
        files.len()
    ));
    // Start clean, because a previous aborted run leaves the skeleton behind and a stale document in it would
    // silently change what this audit sees.
    std::fs::remove_dir_all(&root).ok();
    for (rel, nlines) in files {
        let p = root.join(rel);
        std::fs::create_dir_all(p.parent().unwrap()).expect("mkdir");
        let body: String = (1..=*nlines).map(|i| format!("line {i}\n")).collect();
        std::fs::write(&p, body).expect("write");
    }
    root
}

/// Parse one line of prose into clusters. A unit test fixture, so the same call the gate makes is what the
/// parsing tests exercise.
fn cite_sam(text: &str) -> Vec<Citation> {
    parse_clusters(
        text,
        Site {
            path: PathBuf::from("fixture.md"),
            line: 1,
            text: text.to_string(),
        },
    )
}

#[test]
fn parses_single_coordinate_sam() {
    let c = cite_sam("see `runs.rs:102` for the count");
    assert_eq!(c.len(), 1);
    assert_eq!(c[0].file, "runs.rs");
    assert_eq!(c[0].lines(), vec![102]);
    assert_eq!(c[0].coords[0].role, Role::Single);
}

#[test]
fn parses_dash_range_with_both_ends_sam() {
    let c = cite_sam("the aliasing rule (`runs.rs:642-647`).");
    assert_eq!(c[0].lines(), vec![642, 647]);
    assert_eq!(c[0].coords[0].role, Role::Start);
    assert_eq!(c[0].coords[1].role, Role::End);
    assert!(c[0].is_range());
}

/// The forms the retired drift gate parsed as a single coordinate, which is why nine clusters stayed stale
/// through a green run. Each must yield two coordinates here, or the replacement inherits the blind spot.
#[test]
fn parses_backtick_continuations_as_two_coordinates_sam() {
    for text in [
        "(`runs.rs:649`/`:652`)",
        "(`runs.rs:513`, `:516`)",
        "`runs_test.rs:245`-`:249`",
        "(runs.rs:513,:516)",
        "see `arena.rs:100`, `:200` and `:300`",
    ] {
        let c = cite_sam(text);
        let total: usize = c.iter().map(|x| x.lines().len()).sum();
        let expected = if text.contains(":300") { 3 } else { 2 };
        assert_eq!(
            total,
            expected,
            "{text:?} should yield {expected} coordinates, got {:?}",
            c.iter().map(|x| x.lines()).collect::<Vec<_>>()
        );
    }
}

#[test]
fn parses_upstream_names_as_clusters_sam() {
    let c = cite_sam("`fib_runs.hpp:308`-`:315` holds the loop");
    assert_eq!(c[0].file, "fib_runs.hpp");
    assert_eq!(c[0].lines(), vec![308, 315]);
}

#[test]
fn path_qualified_name_yields_basename_sam() {
    let c = cite_sam("see `fibmalloc-core/src/arena.rs:1234`");
    assert_eq!(c[0].file, "arena.rs");
    assert_eq!(c[0].lines(), vec![1234]);
}

/// A filename that begins with a digit is a real file here, not noise to be skipped.
///
/// `cycles-sam/README.md` fixes the convention `YYYY-MM-DD_hhmmEST-<subject>.md`, so every cycle report has a
/// digit-leading stem, and the unit map cites three of them. The old rule required a stem to start with a letter
/// or `_`. That did not silently skip those citations: `parse_clusters` retries at the next byte when a name is
/// rejected, so the scan resumed inside the filename and matched `_1759EST-workspace-tooling.md`. The gate then
/// reported six `Unresolved` findings against a file that has never existed, and no spelling of the citation could
/// resolve because the name handed to the resolver had been truncated before resolution started. The second
/// assertion is the one that fails if the first is met by accident.
#[test]
fn parses_digit_leading_file_name_without_truncating_it_sam() {
    let c = cite_sam("hit `2026-12-17_1759EST-workspace-tooling.md:420` for the flag");
    assert_eq!(c.len(), 1, "got {c:?}");
    assert_eq!(c[0].file, "2026-12-17_1759EST-workspace-tooling.md");
    assert_eq!(c[0].lines(), vec![420]);
    // The defect, stated as what must not appear: the basename is the whole name, never its tail.
    assert!(!c[0].file.starts_with('_'));

    // Path qualifier survives the same way, which is the form the unit map actually writes.
    let q = cite_sam("see `../cycles-sam/2026-12-20_2334EST-u10-resize.md:197`");
    assert_eq!(q.len(), 1, "got {q:?}");
    assert_eq!(q[0].file, "2026-12-20_2334EST-u10-resize.md");
    assert_eq!(
        q[0].qualified,
        "../cycles-sam/2026-12-20_2334EST-u10-resize.md"
    );
}

/// Dropping the stem rule must not let a version number become a file.
///
/// The rule's stated purpose was to keep things like `1.2.3:45` out of the parse, so removing it needs a
/// replacement that provably still works. It does, and it is the extension test: the token scan stops at the
/// colon, so the last dot of `1.2.3` leaves extension `3`, which is not a `TARGET_EXTS` member. Asserted on the
/// plain triplet and on the form where a real extension follows, because those exercise different byte positions
/// in the retry loop.
#[test]
fn version_numbers_are_still_not_citations_sam() {
    for text in [
        "release 1.2.3:45 is the tag",
        "semver 2.0.0:12 and 10.1:4 here",
        "ratio 16.9:10 of the frame",
    ] {
        let c = cite_sam(text);
        assert!(c.is_empty(), "{text:?} parsed as {c:?}");
    }
}

#[test]
fn bare_coordinates_without_file_are_not_clusters_sam() {
    // A lone `:NNN` has no file to inherit in a fresh parse; inventing one would fabricate a target.
    let c = cite_sam("sites `:75`, `:412` and `:1014`");
    assert!(c.is_empty(), "got {c:?}");
}

#[test]
fn anchors_exclude_citation_shapes_and_figures_sam() {
    let c = cite_sam("`pub struct Direct` lives at `runs.rs:555`");
    assert!(
        c[0].anchors.iter().any(|a| a.contains("Direct")),
        "{:?}",
        c[0].anchors
    );
    let n = cite_sam("149,568 bytes at `runs.rs:555`");
    assert!(n[0].anchors.is_empty(), "{:?}", n[0].anchors);
    // The cluster's own coordinate must not satisfy its anchor.
    let q = cite_sam("`runs.rs:555` only");
    assert!(q[0].anchors.is_empty(), "{:?}", q[0].anchors);
    // A range is a coordinate too. Previously only the single-line forms were excluded, so every backticked
    // range became an anchor demanding its own literal text appear inside the cited lines, which no file can
    // contain. 105 of 541 anchor misses were that, all of them unfalsifiable.
    for span in [
        "`arena.rs:29-35`",
        "`scripts/run-gates-sam.sh:504-509`",
        "`fibmalloc.h:243-249`",
        "`arena.rs:29 - 35`",
    ] {
        let r = cite_sam(&format!("see {span} for the layout"));
        assert_eq!(r.len(), 1, "{span}");
        assert!(r[0].is_range(), "{span} parsed as {:?}", r[0].coords);
        assert!(
            r[0].anchors.is_empty(),
            "{span} left anchors {:?}",
            r[0].anchors
        );
    }
    // Excluding ranges must not exclude everything with a hyphen and a number in it, or the anchor mechanism
    // would quietly stop checking names written near digits.
    let p = cite_sam("`run-gates-sam.sh` and `mutate-evict-sam.py` gate `arena.rs:29-35`");
    assert!(
        p[0].anchors
            .iter()
            .any(|a| a.contains("mutate-evict-sam.py")),
        "{:?}",
        p[0].anchors
    );
    let h = cite_sam("the `fibmalloc-upstream-sam` tree, see `arena.rs:29`");
    assert!(
        h[0].anchors
            .iter()
            .any(|a| a.contains("fibmalloc-upstream-sam")),
        "{:?}",
        h[0].anchors
    );
}

#[test]
fn coordinate_display_keeps_role_sam() {
    let c = Coord {
        line: 516,
        role: Role::Continuation,
        span: None,
    };
    assert_eq!(c.to_string(), ":516 (continuation)");
}

#[test]
fn repo_discovery_fails_closed_sam() {
    // A gate that cannot find the tree must say so rather than pass over zero files.
    let r = Repo::open("/nonexistent-path-sam");
    let (tally, findings) = citation::audit(&r);
    assert_eq!(tally.files_scanned, 0);
    assert!(tally.is_vacuous());
    assert!(findings.is_empty());
}

/// Gate: resolve the artefact directory from where the harness actually sits, not from a guessed depth.
///
/// The two artefact gates read `libfibmalloc_core.rlib` out of the target directory, and the resolver used to
/// climb a fixed three steps from the running executable. That is correct for the usual
/// `<target>/<profile>/deps/<exe>` but returns a directory inside `<target>/<profile>/build` when the harness
/// lives four levels down, which is what one of the two build drivers on this machine does. The symptom was a
/// gate reporting `no rlib found. Build one first` against a fully built tree.
///
/// The assertion is written against the rlib path rather than the directory string, because a resolver that
/// returns a plausible-looking wrong directory is exactly the failure being prevented.
#[test]
fn target_dir_walks_to_the_marker_at_either_depth_sam() {
    use fibmalloc_sam_tools::repo::target_dir_for;
    let root = std::env::temp_dir().join(format!("citation-sam-{}-targetdir", std::process::id()));
    std::fs::remove_dir_all(&root).ok();
    // A target directory is identified by the marker cargo writes at its root, so build that, not a name.
    std::fs::create_dir_all(&root).expect("mkdir root");
    std::fs::write(
        root.join("CACHEDIR.TAG"),
        b"Signature: 8a477f597d28d172789f06886806bc55\n",
    )
    .expect("tag");

    // The rlib the gates look for, in the place a build really puts it.
    let rlib_dir = root.join("release");
    std::fs::create_dir_all(&rlib_dir).expect("mkdir release");
    std::fs::write(rlib_dir.join("libfibmalloc_core.rlib"), b"not an rlib").expect("write rlib");

    for depth in [
        std::path::Path::new("release").join("deps").to_path_buf(),
        std::path::Path::new("release")
            .join("build")
            .join("fibmalloc-sam-tools")
            .join("360f4b1795605330")
            .join("out"),
    ] {
        let dir = root.join(&depth);
        std::fs::create_dir_all(&dir).expect("mkdir exe dir");
        let exe = dir.join("citation_gate_sam-abcdef");
        std::fs::write(&exe, b"#!/bin/sh\n").expect("write exe");
        let found = target_dir_for(&exe)
            .unwrap_or_else(|| panic!("no target directory found for {}", exe.display()));
        assert_eq!(
            found, root,
            "resolver returned {found:?} for a harness at {depth:?}"
        );
        assert!(
            found
                .join("release")
                .join("libfibmalloc_core.rlib")
                .is_file(),
            "resolved target does not contain the rlib the gates read"
        );
    }

    // Failing closed: an executable with no marked ancestor yields None, so the caller falls back to its
    // root-relative guess instead of trusting a directory that was never a target directory. The fixture is
    // detached from `root` deliberately; a marker anywhere in its ancestry would make the assertion vacuous.
    let unmarked =
        std::env::temp_dir().join(format!("citation-sam-{}-unmarked", std::process::id()));
    let detached = unmarked.join("nested").join("exe");
    std::fs::create_dir_all(detached.parent().unwrap()).expect("mkdir detached");
    std::fs::write(&detached, b"#!/bin/sh\n").expect("write detached");
    assert_eq!(
        target_dir_for(&detached),
        None,
        "an unmarked tree must not resolve to a target directory"
    );

    // Cleanup names the directories this test created rather than deriving them from a fixture path, because a
    // derived `parent().parent()` reads as one thing and resolves as another once the fixture gains a level.
    std::fs::remove_dir_all(&root).ok();
    std::fs::remove_dir_all(&unmarked).ok();
}

/// Gate: no citation in this repository points past the end of its target, names a file that does not exist,
/// or writes a range that runs backwards.
///
/// These three classes are unambiguous defects and the assertion is therefore strict. Anchor misses are
/// reported without failing: an anchor is a heuristic about prose, and a gate that cries wolf on well-formed
/// citations teaches everyone to ignore it. The count is printed so a rising trend is still visible.
#[test]
fn gate_citations_in_range_sam() {
    advisory(
        "gate_citations_in_range_sam",
        gate_citations_in_range_sam_body,
    );
}

fn gate_citations_in_range_sam_body() {
    let repo = Repo::discover().expect("repository not found: set FIBMALLOC_REPO");
    let (tally, findings) = citation::audit(&repo);
    assert!(
        !tally.is_vacuous(),
        "audit examined nothing: {}",
        tally.describe()
    );

    let hard: Vec<&citation::Finding> = findings.iter().filter(|f| f.kind.is_hard()).collect();
    let soft: Vec<&citation::Finding> = findings.iter().filter(|f| f.kind.is_soft()).collect();

    eprintln!("citation audit: {}", tally.describe());
    for f in &hard {
        eprintln!("  HARD {f}");
    }
    // Soft findings are listed only on failure of the hard assertion below, to keep this gate's output
    // readable; the counts are always in the summary line.
    if !hard.is_empty() {
        for f in soft.iter().take(20) {
            eprintln!("  soft {f}");
        }
    }
    assert!(
        hard.is_empty(),
        "{} broken citation(s) of {} coordinates in {} clusters ({} soft findings reported separately)",
        hard.len(),
        tally.coords,
        tally.clusters,
        soft.len()
    );
}

/// A fabricated coordinate must still be reported, proving the clean gate result is detection not blindness.
///
/// Every change that made this tool quieter was defensible in isolation: candidate sets for ambiguous names, the
/// maximum rather than minimum line count, the exemption marker. Together they could have produced a checker that
/// passes by finding nothing. Only a planted defect tells those two outcomes apart.
#[test]
fn detects_planted_fabricated_citation_sam() {
    // `target.rs` is 10 lines, so line 99 is impossible in every candidate that name could denote.
    let root = synth_repo_sam(
        "planted",
        &[
            ("docs-sam/planted-sam.md", 3),
            ("fibmalloc-core/src/target.rs", 10),
        ],
    );
    std::fs::write(
        root.join("docs-sam/planted-sam.md"),
        "see `target.rs:99` for a claim that is not true\nand `target.rs:5-12` for a range past EOF\n",
    )
    .expect("write doc");

    let repo = Repo::open(&root);
    let (tally, findings) = citation::audit(&repo);
    let hard: Vec<_> = findings.iter().filter(|f| f.kind.is_hard()).collect();

    assert!(
        !tally.is_vacuous(),
        "synthetic tree produced a vacuous audit: {}",
        tally.describe()
    );
    assert!(
        !hard.is_empty(),
        "planted out-of-range citations were NOT detected, so the gate is blind: {}",
        tally.describe()
    );
    assert!(
        hard.iter().all(|f| f.kind == citation::Kind::OutOfRange),
        "expected out-of-range findings, got {:?}",
        hard.iter().map(|f| f.head()).collect::<Vec<_>>()
    );
    std::fs::remove_dir_all(&root).ok();
}

/// The exemption marker must suppress exactly the line carrying it, and nothing adjacent.
///
/// Guards both directions. A marker that leaks would silence neighbouring citations, which is how a suppression
/// convention quietly turns into a way to make the finding count go away.
#[test]
fn ignore_marker_scopes_to_one_line_sam() {
    let root = synth_repo_sam(
        "marker",
        &[
            ("docs-sam/mark-sam.md", 3),
            ("fibmalloc-core/src/target.rs", 10),
        ],
    );
    std::fs::write(
        root.join("docs-sam/mark-sam.md"),
        "exempt line `target.rs:99` <!-- citation-check:ignore -->\nnormal line `target.rs:99`\n",
    )
    .expect("write doc");

    let repo = Repo::open(&root);
    let (tally, findings) = citation::audit(&repo);
    let hard: Vec<_> = findings.iter().filter(|f| f.kind.is_hard()).collect();

    assert_eq!(
        tally.ignored_lines, 1,
        "the marker should exempt exactly one line, got {}",
        tally.ignored_lines
    );
    assert_eq!(
        hard.len(),
        1,
        "only the unmarked citation should remain a finding: {:?}",
        hard.iter().map(|f| f.head()).collect::<Vec<_>>()
    );
    std::fs::remove_dir_all(&root).ok();
}

/// A run that scanned nothing has to be reported as unrun rather than as clean.
#[test]
fn rejects_vacuous_run_sam() {
    let empty = std::env::temp_dir().join(format!("citation-empty-sam-{}", std::process::id()));
    std::fs::create_dir_all(&empty).expect("mkdir");
    let repo = Repo::open(&empty);
    let (tally, _) = citation::audit(&repo);
    assert!(
        citation::vacuous_reason(&tally).is_some(),
        "an audit of an empty tree was not flagged vacuous: {}",
        tally.describe()
    );
    std::fs::remove_dir_all(&empty).ok();
}

/// Citations broken by the edits currently in the working tree, with corrected coordinates.
///
/// Scope matters here, and it is deliberately narrower than the structural gate above. Comparing the working
/// tree against HEAD is trivially zero on a clean checkout, so this is not a CI signal; it is a pre-commit
/// guard, and that is precisely where the old process hurt. Coordinate repair was hand arithmetic before this
/// engine existed, and the arithmetic was wrong often enough that commits had to be written scoping claims back
/// to what was actually measured.
///
/// Measured value: this gate caught the seven Cargo.toml citations my own dev-dependencies insertion shifted by
/// seven lines, before any of them could be committed stale, and `relocate` returned the exact new coordinates.
#[test]
fn gate_drift_against_head_sam() {
    let repo = Repo::discover().expect("repository not found: set FIBMALLOC_REPO");
    let (tally, findings) = citation::drift(&repo, "HEAD");
    assert!(
        !tally.is_vacuous(),
        "drift audit examined nothing: {}",
        tally.describe()
    );

    let drift: Vec<_> = findings
        .iter()
        .filter(|f| f.kind == citation::Kind::Drift)
        .collect();
    for f in &drift {
        eprintln!("  DRIFT {f}");
    }
    assert!(
        drift.is_empty(),
        "{} cited line(s) changed in the working tree relative to HEAD; either the citation is stale and needs \
         the coordinate above, or the edit is intentional and the citing text should be re-read rather than \
         renumbered (baseline HEAD, {} coordinates compared)",
        drift.len(),
        tally.compared
    );
}

/// How much coordinate rot sits between HEAD and an older revision, for a human to read, never a failure.
///
/// Kept `#[ignore]` on purpose. The number grows with legitimate work, so asserting on it would either force a
/// repair of every historical citation before anything else could land, or train people to skip the gate.
/// Select it explicitly when surveying:
///
/// ```text
/// cargo test -p fibmalloc-sam-tools --test citation_gate_sam -- survey_drift --ignored --nocapture
/// ```
#[test]
#[ignore = "survey: reports historical drift volume, never a pass/fail"]
fn survey_drift_sam() {
    let repo = Repo::discover().expect("repo");
    for base in ["HEAD", "HEAD~5", "HEAD~10", "HEAD~20"] {
        let (t, f) = citation::drift(&repo, base);
        let n = f.iter().filter(|x| x.kind == citation::Kind::Drift).count();
        eprintln!("drift vs {base}: drift={n} | {}", t.describe());
        for x in f
            .iter()
            .filter(|x| x.kind == citation::Kind::Drift)
            .take(10)
        {
            eprintln!("   {x}");
        }
    }
}

/// The prefilter must skip only lines that cannot contain a coordinate.
///
/// `parse` skips a line when `may_have_citation` says no, which is a performance decision. A performance
/// decision is only admissible if it cannot change the answer, and the claim is easy to get subtly wrong: an
/// early version of this filter tested for any `:` followed by any digit, which also matched `:2` inside
/// `x:2y` and, worse, would have missed a coordinate if the parser ever learned to accept a space after the
/// colon. Asserting equivalence over the real corpus is what makes the filter a refactor rather than a
/// behaviour change.
#[test]
fn gate_prefilter_is_conservative_sam() {
    let repo = Repo::discover().expect("repository not found: set FIBMALLOC_REPO");
    let mut checked = 0usize;
    let mut skipped = 0usize;
    for path in repo.scan_files() {
        let Ok(lines) = citation::read_lines(&path) else {
            continue;
        };
        for (i, line) in lines.iter().enumerate() {
            let site = Site {
                path: path.clone(),
                line: (i + 1) as u32,
                text: line.clone(),
            };
            // The reference answer: parse unconditionally.
            let all = citation::parse_clusters(line, site.clone());
            if citation::may_have_citation(line) {
                checked += 1;
                // Filtered result must equal the unfiltered result for a line it accepts.
                assert_eq!(
                    all.len(),
                    citation::parse_clusters(line, site).len(),
                    "prefilter accepted {}:{} but changed the cluster count",
                    path.display(),
                    i + 1
                );
            } else {
                skipped += 1;
                assert!(
                    all.is_empty(),
                    "prefilter DROPPED a citation at {}:{}: {all:?} in {line:?}. The filter must be a \
                     necessary condition of the parser, or the audit silently stops checking.",
                    path.display(),
                    i + 1
                );
            }
        }
    }
    assert!(
        checked > 0 && skipped > 0,
        "filter tested against nothing: {checked} kept, {skipped} skipped"
    );
    // A filter that skips almost nothing is a branch, not an optimisation. The real corpus skips most of its
    // colon-bearing lines, which is the whole reason to have it.
    let total = checked + skipped;
    assert!(
        skipped * 2 > total,
        "prefilter only skipped {skipped} of {total} lines, so it is not paying for itself"
    );
    eprintln!(
        "prefilter: {skipped} of {total} lines skipped, {checked} parsed, zero citations lost"
    );
}

/// Every distinct way the corpus spells a citation name, plus the set of distinct in-tree files a drift run
/// would fetch a baseline blob for, counted from the live tree by the same parser the engine uses.
///
/// Returns `(distinct (basename, as-written) pairs, clusters, distinct in-tree drift targets)`.
///
/// The filter chain mirrors `citation::parse` exactly - colon test, `citation-check:ignore` line,
/// `may_have_citation`, then `parse_clusters` - because the callers assert equalities against that function's
/// memo and against `drift`'s blob cache, and a recount that saw one line `parse` skipped would fail as a false
/// alarm rather than as a defect. Target selection mirrors `drift`: `drift_target` picks one path per citation
/// and the baseline is requested at most once per distinct path.
fn distinct_spellings_sam(repo: &Repo) -> (usize, usize, usize) {
    use std::collections::BTreeSet;
    let mut seen: BTreeSet<(String, String)> = BTreeSet::new();
    let mut targets: BTreeSet<std::path::PathBuf> = BTreeSet::new();
    let mut clusters = 0usize;
    for path in repo.scan_files() {
        let Ok(lines) = citation::read_lines(&path) else {
            continue;
        };
        for (i, line) in lines.iter().enumerate() {
            if !line.contains(':') || line.contains(citation::IGNORE_MARKER) {
                continue;
            }
            if !citation::may_have_citation(line) {
                continue;
            }
            for c in citation::parse_clusters(
                line,
                Site {
                    path: path.clone(),
                    line: (i + 1) as u32,
                    text: line.clone(),
                },
            ) {
                clusters += 1;
                seen.insert((c.file.clone(), c.qualified.clone()));
                // A single-citation recount cannot resolve candidates the way the engine's memo does, so ask
                // the resolver directly: this is the same `Repo::candidates` the memo wraps.
                let cands = repo.candidates(&c);
                if let citation::DriftTarget::Local(p) =
                    citation::drift_target(&c, repo.root(), &cands)
                    && p.is_file()
                {
                    targets.insert(p.to_path_buf());
                }
            }
        }
    }
    (seen.len(), clusters, targets.len())
}

/// Bound the work a run performs, so a regression is caught by a number rather than by someone noticing lag.
///
/// Wall-clock assertions are flaky on a shared board, and they also pass when a slow path is replaced by an
/// equally slow one that happens to run on a quiet machine. Counts are not: they measure the algorithm, not the
/// tenant. The specific bounds are the properties the index and memo were built to establish, so each one
/// failing names its own regression:
///
/// * `walks` bounded means index reuse. It grows when a `Repo` stops caching its per-root index.
/// * `resolutions` equal to the distinct spellings, and far below the cluster count, is the memo working. It
///   climbing toward the cluster count means candidates are being recomputed per citation, which is the profile
///   that made this tool slow.
/// * `batch_processes` of 1 against many blob fetches is the batching working.
#[test]
fn gate_resolver_work_sam() {
    let repo = Repo::discover().expect("repository not found: set FIBMALLOC_REPO");
    citation::reset_counters();
    let parsed = citation::parse(&repo);
    let after_parse = citation::counters();
    let (tally, _) = citation::audit(&repo);

    assert!(
        !tally.is_vacuous(),
        "audit examined nothing: {}",
        tally.describe()
    );
    // One walk per index root. The engine builds an index for the upstream tree plus the external trees, so
    // this is small and, more importantly, independent of how many citations exist. A change that re-walks per
    // query sends this into the thousands.
    assert!(
        after_parse.walks <= 12,
        "{} tree walks in one audit: the per-root index is not being reused (roots: upstream + external)",
        after_parse.walks
    );
    // The memo's contract, stated as an equality rather than a ceiling: one candidate resolution per distinct
    // (basename, as-written) pair, never one per cluster. `Repo::candidates` is the only thing that increments
    // this counter and it is called only on a memo miss, so equality is the property, not a lucky measurement.
    //
    // This replaced `resolutions <= 200`, which was frozen against a corpus of about 40 names and went red on
    // content growth with no defect anywhere - the same failure the bare gate had with its 44-file count. A
    // derived expectation cannot rot that way; it moves with the tree it measures.
    let (pairs, recount_clusters, drift_targets) = distinct_spellings_sam(&repo);
    assert!(
        pairs > 0,
        "recount found no citations, so the comparison below is vacuous"
    );
    assert_eq!(
        after_parse.resolutions, pairs,
        "{} candidate resolutions for {} distinct citation spellings: the memo is not answering exactly once \
         per spelling (near {} clusters means it was re-resolved per citation, which is the profile the memo \
         exists to remove)",
        after_parse.resolutions, pairs, parsed.tally.clusters
    );
    // Non-vacuity of the equality above: if the memo were dead, resolutions would approach clusters. Asserting
    // the gap keeps a green run from meaning "the recount and the engine agree that every citation resolves \
    // separately".
    assert!(
        pairs * 4 < parsed.tally.clusters,
        "{} distinct spellings against {} clusters: the corpus barely reuses a name, so the equality above \
         would pass even with no memo at all",
        pairs,
        parsed.tally.clusters
    );
    // The recount must see what the engine saw, or the shared filter chain has drifted.
    assert_eq!(
        recount_clusters, parsed.tally.clusters,
        "recount and engine disagree on cluster count; the filter chain in distinct_spellings_sam no longer \
         matches citation::parse"
    );
    assert!(
        after_parse.names_queried < parsed.tally.clusters * 3,
        "{} name queries for {} clusters suggests near-per-cluster tree work",
        after_parse.names_queried,
        parsed.tally.clusters
    );

    // Drift is the batching case: many blobs, one process.
    citation::reset_counters();
    let (dt, _) = citation::drift(&repo, "HEAD");
    let after_drift = citation::counters();
    assert!(
        !dt.is_vacuous(),
        "drift examined nothing: {}",
        dt.describe()
    );
    assert_eq!(
        after_drift.batch_processes, 1,
        "drift started {} git process(es); one batch is the point, and a fall back to `git show` per path \
         restores ~500 ms of fork cost on a 38-blob run",
        after_drift.batch_processes
    );
    assert!(
        dt.drift_compared > 0,
        "drift against HEAD compared no coordinates, which the tally must report as vacuous rather than clean"
    );
    // Bounding blob fetches by cluster count is weak; bounding by the distinct files a run could fetch is the
    // real claim. `base_cache` is keyed by path, so one path costs at most one request, and the recount above
    // names that ceiling from the live tree. An un-cached run sails past it toward the cluster count. Asserted
    // as `<=` rather than `==` because a target that exists but cannot be read is skipped by `drift` without a
    // request - a coverage loss the vacuity checks own, not a caching regression.
    assert!(
        drift_targets > 0,
        "recount found no in-tree drift targets, so the caching claim below is vacuous"
    );
    assert!(
        after_drift.blob_fetches <= drift_targets,
        "{} baseline blob requests for {} distinct in-tree targets: blobs are not cached per path, so the same \
         file is fetched once per citation",
        after_drift.blob_fetches,
        drift_targets
    );
    eprintln!(
        "work: parse {} names / {} walks / {} resolutions over {} clusters; drift {} blobs in {} process(es), \
         {} coordinates compared; recount {} spellings / {} drift targets",
        after_parse.names_queried,
        after_parse.walks,
        after_parse.resolutions,
        parsed.tally.clusters,
        after_drift.blob_fetches,
        after_drift.batch_processes,
        dt.drift_compared,
        pairs,
        drift_targets
    );
}

/// Line numbering must not depend on the line-ending convention of either side.
///
/// A drift comparison matches working-tree line N against baseline line N, and the two come from different
/// readers: the file on disk, and a git blob that may have been committed with different endings than the
/// checkout has. `core.autocrlf`, a `.gitattributes` `text` attribute, or simply editing a file on Windows
/// then building on this board can put the two out of step. If the readers disagree about where lines end, the
/// result is not a subtle inaccuracy but a wall of false drift over every citation in the file, with suggested
/// coordinates that do not exist.
///
/// Both trees are LF-only on this machine today (`git ls-files --eol` reports `i/lf w/lf` for all 68 tracked
/// text files), so this test guards a change of circumstances rather than a present defect. It is written as a
/// unit property over synthetic bytes precisely so it still tests something after the corpus stays clean.
#[test]
fn gate_line_endings_agree_across_drift_sam() {
    let cases: &[(&str, &[u8], &[&str])] = &[
        ("lf trailing newline", b"a\nb\nc\n", &["a", "b", "c"]),
        ("lf no trailing newline", b"a\nb\nc", &["a", "b", "c"]),
        ("crlf trailing", b"a\r\nb\r\n\r\n", &["a", "b", ""]),
        ("crlf no trailing", b"a\r\nb\r\nc", &["a", "b", "c"]),
        ("bare cr is content", b"a\rb\n", &["a\rb"]),
        ("lf lf is a blank line", b"a\n\nb\n", &["a", "", "b"]),
        ("cr then lf then eof", b"a\r\n", &["a"]),
        ("empty", b"", &[]),
        ("only newline", b"\n", &[""]),
        // A trailing CR with no LF after it is content on the last line, not a terminator.
        ("trailing cr no lf", b"a\nb\r", &["a", "b\r"]),
        (
            "utf8 multibyte",
            "caf\u{e9}\nnext\n".as_bytes(),
            &["caf\u{e9}", "next"],
        ),
    ];
    for (name, bytes, want) in cases {
        let got = citation::split_lines(bytes);
        assert_eq!(
            &got, want,
            "split_lines({name}) gave {got:?}, want {want:?}"
        );

        // And the streaming reader must agree with the in-memory splitter, byte for byte.
        let dir = std::env::temp_dir().join(format!(
            "citation-eol-sam-{}-{}",
            std::process::id(),
            name.replace([' ', '/'], "_")
        ));
        std::fs::create_dir_all(&dir).expect("mkdir");
        let path = dir.join("f.txt");
        std::fs::write(&path, bytes).expect("write");
        let streamed = citation::read_lines(&path).expect("read_lines");
        assert_eq!(
            streamed, got,
            "read_lines vs split_lines disagree on {name}"
        );
        let mut seen: Vec<(u32, String)> = Vec::new();
        let n = citation::for_each_line(&path, |i, l| seen.push((i, l.to_string())))
            .expect("for_each_line");
        assert_eq!(
            n as usize,
            streamed.len(),
            "for_each_line count differs on {name}"
        );
        let texts: Vec<String> = seen.iter().map(|(_, t)| t.clone()).collect();
        assert_eq!(
            texts, streamed,
            "for_each_line text differs from read_lines on {name}"
        );
        std::fs::remove_dir_all(&dir).ok();
    }

    // Invalid UTF-8 is where the three readers deliberately disagree, and the disagreement has to be pinned
    // down rather than discovered later. `split_lines` decodes lossily because a git blob arrives as bytes with
    // no guarantee, and discarding a whole baseline file over one stray byte would silently shrink drift
    // coverage. `read_lines` and `for_each_line` return `Err` because a working-tree file that is not valid
    // UTF-8 is a fact the audit must surface: it lands in `target_read_errors`, which `vacuous_reason` refuses
    // to certify, so coverage loss cannot read as a pass.
    let bad = b"a\n\xff\xfe\nb\n";
    assert_eq!(
        citation::split_lines(bad),
        vec![
            "a".to_string(),
            "\u{fffd}\u{fffd}".to_string(),
            "b".to_string()
        ],
        "a blob must still yield its line count, or drift loses a file silently"
    );
    let dir = std::env::temp_dir().join(format!("citation-eol-utf8-sam-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("mkdir");
    let path = dir.join("f.txt");
    std::fs::write(&path, bad).expect("write");
    assert!(
        citation::read_lines(&path).is_err(),
        "a working file that is not valid UTF-8 must be an error, not a lossy guess"
    );
    assert!(
        citation::for_each_line(&path, |_, _| {}).is_err(),
        "the scanner must fail the same way, so a citing file cannot be half-read"
    );
    std::fs::remove_dir_all(&dir).ok();
}

/// A drift run that compared nothing must not read as a clean run.
///
/// This is the vacuous-green shape in its most dangerous form: `drift=0` is exactly what a passing gate prints,
/// so a run where the revision was unreachable, or git was missing, or the batch stream died, is otherwise
/// indistinguishable from a faithful corpus. The mechanism is the `drift_compared` and `git_batch_errors`
/// fields on the tally; the test drives the failure deliberately rather than trusting the field to be set.
#[test]
fn gate_drift_empty_comparison_is_vacuous_sam() {
    // A repository skeleton with a citation whose target is in-tree, so the comparison is attempted.
    let root = synth_repo_sam(
        "driftvac",
        &[("docs-sam/a.md", 5), ("fibmalloc-core/src/t.rs", 20)],
    );
    // Plant a citation the scanner will resolve to an in-tree file.
    let doc = root.join("docs-sam/a.md");
    let mut text = std::fs::read_to_string(&doc).expect("read doc");
    text.push_str("see t.rs:4 for the detail\n");
    std::fs::write(&doc, text).expect("write doc");

    let repo = Repo::open(&root);
    // No git history exists for a synthetic skeleton, so every baseline fetch is either absent or a dead
    // stream. Either way the run attempted a comparison and made none, which has to be reported.
    let (tally, _) = citation::drift(&repo, "HEAD");
    assert!(
        tally.drift_attempted,
        "drift must record that a comparison was requested"
    );
    let reason = citation::vacuous_reason(&tally);
    assert!(
        tally.drift_compared == 0 && reason.is_some(),
        "a drift run that compared {} coordinates reported '{}' as clean; an empty comparison must be \
         vacuous, because drift=0 is what a passing gate prints (tally: {})",
        tally.drift_compared,
        reason.clone().unwrap_or_default(),
        tally.describe()
    );
    std::fs::remove_dir_all(&root).ok();
}

/// An unreadable cited target must reduce coverage, never invent a defect.
///
/// This is the regression the tri-state `TargetCache` exists to prevent, and it is a live one: `read_lines`
/// became strict about UTF-8 when the readers moved to `BufReader::lines`, so a target holding a stray byte now
/// returns `Err` where it previously returned lossy text. If a failed read were cached as an empty `Vec`, every
/// coordinate pointing into that file would compare against a zero-line file and report out of range. The audit
/// would then fail with hard findings caused by a transport problem, which is the worst possible outcome for a
/// gate: it is confidently wrong, and it points the reader at a document that is fine.
#[test]
fn gate_unreadable_target_reduces_coverage_sam() {
    let root = synth_repo_sam(
        "badtarget",
        &[("docs-sam/a.md", 5), ("fibmalloc-core/src/t.rs", 20)],
    );
    // Cite line 4 of a 20-line file: well in range, so the only way this citation produces a hard finding is if
    // the target's contents go missing rather than merely unreadable.
    let doc = root.join("docs-sam/a.md");
    std::fs::write(&doc, "see t.rs:4 for the detail\n").expect("write doc");
    // Replace the target with a file whose third line is not valid UTF-8.
    std::fs::write(
        root.join("fibmalloc-core/src/t.rs"),
        b"line 1\nline 2\n\xff\xfe bad\nline 4\n",
    )
    .expect("write");

    let repo = Repo::open(&root);
    let (tally, findings) = citation::audit(&repo);

    assert_eq!(
        tally.target_read_errors,
        1,
        "the unreadable target must be counted exactly once despite being cached per path (tally: {})",
        tally.describe()
    );
    let fabricated: Vec<_> = findings
        .iter()
        .filter(|f| {
            matches!(
                f.kind,
                citation::Kind::OutOfRange | citation::Kind::Unresolved
            )
        })
        .collect();
    assert!(
        fabricated.is_empty(),
        "an unreadable target produced {} hard finding(s), which blames the document for a read failure: {fabricated:?}",
        fabricated.len()
    );
    // Reporting the loss is mandatory: a run that quietly skipped the file would print a clean audit over
    // less of the tree than its counts imply.
    assert!(
        citation::vacuous_reason(&tally).is_some(),
        "a run with an unreadable cited target was certified clean: {}",
        tally.describe()
    );
    std::fs::remove_dir_all(&root).ok();
}

/// Provenance markers are the only thing that distinguishes our `README.md:66` from upstream's, so they have to
/// survive parsing. Both spellings matter: the note usually follows a closing backtick, and a bare citation may
/// carry it directly.
#[test]
fn parses_provenance_marker_after_cluster_sam() {
    let cases = [
        (
            "`README.md:66` (upstream) names exactly that commit",
            Some(citation::Provenance::Upstream),
        ),
        (
            "`arena.rs:916` (local) holds the inbox",
            Some(citation::Provenance::Local),
        ),
        // Adjacent, no code span.
        (
            "upstream README.md:66 (upstream)",
            Some(citation::Provenance::Upstream),
        ),
        // Case is not part of the convention but should not break a reader who uses it.
        (
            "`README.md:66` (UPSTREAM)",
            Some(citation::Provenance::Upstream),
        ),
        // Unmarked: the overwhelmingly common shape, and it must stay None rather than picking up some other
        // parenthesis on the line.
        ("see `runs.rs:102` for the count (size)", None),
        // Too far from the cluster to be read as its annotation.
        ("`README.md:66` is the file (upstream)", None),
        // An unrecognised word is not a claim, so it must not redirect anything.
        ("`README.md:66` (ours)", None),
    ];
    for (text, want) in cases {
        let c = cite_sam(text);
        assert_eq!(c.len(), 1, "expected one cluster in {text:?}");
        assert_eq!(
            c[0].provenance, want,
            "provenance for {text:?}: got {:?}, want {want:?}",
            c[0].provenance
        );
    }
}

/// Which file a citation's *contents* may be compared against.
///
/// The cases are the shapes the real tree produces, spelled out rather than read from disk, so a change to the
/// workspace layout cannot quietly turn this assertion into a tautology about whatever happens to resolve.
#[test]
fn drift_target_only_names_an_identified_file_sam() {
    let root = PathBuf::from("/repo");
    let ours = PathBuf::from("/repo/README.md");
    let up = PathBuf::from("/upstream/README.md");
    let mk = |prov: Option<citation::Provenance>| Citation {
        file: "README.md".into(),
        qualified: "README.md:66".into(),
        coords: vec![Coord {
            line: 66,
            role: Role::Single,
            span: None,
        }],
        site: Site {
            path: root.clone(),
            line: 1,
            text: String::new(),
        },
        anchors: Vec::new(),
        provenance: prov,
    };
    use citation::DriftTarget as Dt;

    // Two corpora hold the name and the author says which one. This is the README.md case that produced the
    // false drift finding: the citation was correct, and the tool was guessing.
    let both = vec![ours.clone(), up.clone()];
    let ours_only = vec![ours.clone()];
    let up_only = vec![up.clone()];
    assert_eq!(
        citation::drift_target(&mk(Some(citation::Provenance::Upstream)), &root, &both),
        Dt::OutsideRepo,
        "an (upstream) citation must never be diffed against our file of the same name"
    );
    // The variant's payload would otherwise be constructible but unreadable: drift consumes it to fetch the
    // baseline blob, and a test that never looked at it would not notice the path going unused.
    assert_eq!(
        citation::drift_target(&mk(Some(citation::Provenance::Local)), &root, &ours_only),
        Dt::Local(ours.as_path()),
        "a (local) note agrees with the unique in-tree file and keeps it"
    );

    // Unmarked, one in-tree candidate: the repository's own file is the only defensible reading, and this is
    // what keeps drift checking the coordinates that do have a baseline.
    assert_eq!(
        citation::drift_target(&mk(None), &root, &both),
        Dt::Local(ours.as_path())
    );
    assert_eq!(
        citation::drift_target(&mk(Some(citation::Provenance::Local)), &root, &both),
        Dt::Local(ours.as_path())
    );

    // Two files inside the repository carry the name, as topology.rs does across the library and the tools
    // crate. Naming one in a finding would be the tool inventing a file.
    let twosiblings = vec![
        ours.clone(),
        PathBuf::from("/repo/fibmalloc-core/src/topology.rs"),
    ];
    assert_eq!(
        citation::drift_target(&mk(None), &root, &twosiblings),
        Dt::Ambiguous,
        "a name that resolves to two files inside the repo identifies neither"
    );

    // Resolves only outside the working tree, as a standard-library path does: no revision of this repo
    // contains it, so there is nothing to compare, and that is not an ambiguity.
    assert_eq!(
        citation::drift_target(&mk(None), &root, &up_only),
        Dt::OutsideRepo
    );

    // Nothing resolved at all. `parse` does not put such a citation in the list, but the function is total
    // rather than trusting its caller.
    assert_eq!(citation::drift_target(&mk(None), &root, &[]), Dt::Ambiguous);
}

/// Root membership, decided lexically.
///
/// This is the helper that fixed a drift gate which reported itself as vacuous. The failure it replaces was
/// `Path::starts_with`, which compares components without resolving them, so a candidate the resolver really
/// does build - the root with a citation's own `../` joined onto it - passed the "inside the repository" test
/// while naming a file in a sibling crate. The consequences were measured, not guessed: a library citation of
/// `../fibmalloc-sam-tools/src/citation.rs:86` was classified as the library's own file, and the surviving
/// `..` reached `git cat-file` as a pathspec, which refuses it and dies. 43 dead requests made the drift tally
/// report `git_batch_errors=43` and vacuity, hiding the 524 coordinates it had stopped comparing.
///
/// The paths are spelled out rather than read from disk so the property survives any change to the workspace
/// layout, and so `starts_with` can be shown to disagree with the correct answer on the same input.
#[test]
fn relative_to_root_folds_dot_dot_instead_of_trusting_prefix_sam() {
    let root = Path::new("/repo");

    // The ordinary case: a descendant, returned unchanged.
    assert_eq!(
        citation::relative_to_root(Path::new("/repo/docs-sam/README.md"), root),
        Some(PathBuf::from("docs-sam/README.md")),
        "a plain in-tree path must survive untouched"
    );

    // The case that broke the gate. `starts_with` calls this a descendant of the root and is wrong: the file is
    // in a sibling crate, so it has no blob in this repository's history.
    let escaping = Path::new("/repo/../fibmalloc-sam-tools/src/citation.rs");
    assert!(
        escaping.starts_with(root),
        "starts_with agrees the path is inside the root, which is exactly the bug being fixed"
    );
    assert_eq!(
        citation::relative_to_root(escaping, root),
        None,
        "a path that leaves the root must not be offered to git as a pathspec"
    );

    // A `..` that stays inside is not a defect and must not be dropped: git itself resolves `docs-sam/../README.md`
    // to a real blob, and the previous code handed the unnormalised form to the batch stream, where it came back
    // as missing, silently skipping a comparison that was available.
    assert_eq!(
        citation::relative_to_root(Path::new("/repo/docs-sam/../README.md"), root),
        Some(PathBuf::from("README.md")),
        "an internal dot-dot must be folded to the canonical relative path"
    );

    // Dot is inert, and a nested fold resolves outward in order.
    assert_eq!(
        citation::relative_to_root(Path::new("/repo/./a/./b.rs"), root),
        Some(PathBuf::from("a/b.rs"))
    );
    assert_eq!(
        citation::relative_to_root(Path::new("/repo/a/b/../c.rs"), root),
        Some(PathBuf::from("a/c.rs"))
    );

    // Landing exactly on the root is not a file, so there is nothing to diff.
    assert_eq!(citation::relative_to_root(root, root), None);
    assert_eq!(
        citation::relative_to_root(Path::new("/repo/a/.."), root),
        None,
        "a path that folds back onto the root is the directory, not a candidate"
    );

    // The root's own parent, spelled directly: never a target.
    assert_eq!(
        citation::relative_to_root(Path::new("/repo/.."), root),
        None
    );

    // A name that merely shares a prefix string is not inside the root. Path-awareness is the point; a
    // string-prefix test would accept this and hand git `../repox/file.rs`.
    assert_eq!(
        citation::relative_to_root(Path::new("/repox/file.rs"), root),
        None,
        "a sibling directory whose name starts with the root's name is not a descendant"
    );

    // Not under the root at all - the upstream tree, for instance.
    assert_eq!(
        citation::relative_to_root(Path::new("/upstream/fibmalloc.hpp"), root),
        None
    );
}

/// Make `root` a committed git repository with one commit, so a drift run has a baseline to fetch.
fn git_commit_all_sam(root: &Path) {
    let git = |args: &[&str]| {
        let out = std::process::Command::new("git")
            .arg("-C")
            .arg(root)
            .args(args)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_SYSTEM", "/dev/null")
            .output()
            .expect("spawn git");
        assert!(
            out.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&out.stderr)
        );
    };
    git(&["init", "-q", "-b", "main"]);
    git(&["add", "-A"]);
    git(&[
        "-c",
        "user.name=sam",
        "-c",
        "user.email=sam@example.invalid",
        "commit",
        "-q",
        "-m",
        "baseline",
    ]);
}

/// A synthetic repository plus a sibling upstream tree, both holding `README.md` with the same line count but
/// different line 66, which is the exact shape of the real false positive.
///
/// Everything lives under one uniquely named parent directory. `find_upstream` walks ancestors looking for a
/// directory by that name, so a fixture planted directly in the temp dir could pick up an unrelated tree and
/// make a green test mean nothing.
fn synth_pair_sam(tag: &str, doc_line: &str) -> PathBuf {
    let parent = std::env::temp_dir().join(format!("citation-pair-{}-{}", std::process::id(), tag));
    std::fs::remove_dir_all(&parent).ok();
    let root = parent.join("repo");
    let fill = |path: &Path, marker: &str| {
        std::fs::create_dir_all(path.parent().unwrap()).expect("mkdir");
        let body: String = (1..=80u32)
            .map(|i| {
                if i == 66 {
                    format!("{marker} line sixty six\n")
                } else {
                    format!("{marker} line {i}\n")
                }
            })
            .collect();
        std::fs::write(path, body).expect("write");
    };
    fill(&root.join("README.md"), "ours");
    fill(&root.join("fibmalloc-core/src/t.rs"), "src");
    std::fs::create_dir_all(root.join("docs-sam")).expect("mkdir");
    // A second, unambiguous citation sits alongside the README one so that a run which compared *nothing* can
    // never satisfy the non-vacuity assertion. Without it, "no drift was reported" would be equally consistent
    // with content comparison having been switched off altogether.
    std::fs::write(
        root.join("docs-sam/a.md"),
        format!("{doc_line} and `t.rs:66` for the arena\n"),
    )
    .expect("write doc");
    fill(&parent.join("fibmalloc-upstream-sam/README.md"), "upstream");
    git_commit_all_sam(&root);
    // Change our README at line 66 after the baseline, leaving it uncommitted. Now our :66 differs from the
    // baseline and upstream's does not, so any drift reported against README.md can only have come from the
    // wrong file.
    fill(&root.join("README.md"), "OURS");
    root
}

fn drift_for_sam(root: &Path) -> (citation::Tally, Vec<citation::Finding>) {
    let repo = Repo::open(root);
    citation::drift(&repo, "HEAD")
}

/// gate: a citation marked `(upstream)` must not be compared against our file of the same name.
///
/// This is the defect the README rewrite exposed. `README.md` legitimately exists in both corpora with
/// different numbering, so diffing an upstream coordinate against our working tree reports a change that was
/// never made and suggests editing a correct citation into a wrong one.
#[test]
fn gate_upstream_marker_is_not_diffed_against_our_file_sam() {
    let root = synth_pair_sam("marked", "see `README.md:66` (upstream) for the installer");
    let (tally, findings) = drift_for_sam(&root);
    let readme: Vec<_> = findings
        .iter()
        .filter(|f| f.citation.file == "README.md" && f.kind == citation::Kind::Drift)
        .collect();
    assert!(
        readme.is_empty(),
        "an (upstream) citation was diffed against our README.md and reported {readme:?}; the citation was \
         correct and the finding is the tool having guessed"
    );
    assert!(
        !tally.is_vacuous(),
        "the marked run examined nothing, which would make the assertion above vacuous: {}",
        tally.describe()
    );
    assert_eq!(
        tally.drift_ambiguous_skips,
        0,
        "a marker is a resolution, not an ambiguity; it must not be counted as a skipped guess: {}",
        tally.describe()
    );
    std::fs::remove_dir_all(root.parent().unwrap()).ok();
}

/// The control that makes the test above mean something.
///
/// The same fixture, same changed file, same coordinate, with only the marker removed, must still report drift.
/// Without this, a change that disabled content comparison entirely would pass the test above just as well,
/// which is the way a gate goes silently green.
#[test]
fn gate_unmarked_ambiguous_citation_still_reports_drift_sam() {
    let root = synth_pair_sam("unmarked", "see `README.md:66` for the installer");
    let (tally, findings) = drift_for_sam(&root);
    let readme: Vec<_> = findings
        .iter()
        .filter(|f| f.citation.file == "README.md" && f.kind == citation::Kind::Drift)
        .collect();
    assert_eq!(
        readme.len(),
        1,
        "the unmarked citation points at our own README.md, whose line 66 really did change; losing this \
         finding means content comparison was switched off rather than made precise: {findings:?}"
    );
    assert!(
        tally.drift_compared > 0,
        "no coordinates were compared: {}",
        tally.describe()
    );
    std::fs::remove_dir_all(root.parent().unwrap()).ok();
}

/// gate: a skip has to be visible in the tally, never just absent from the findings.
///
/// Suppressing a guess is only honest if the report says so. A count that cannot be seen cannot be asserted on,
/// and a future widening of the skip rule would look like a cleaner corpus instead of a blinder one.
#[test]
fn gate_drift_reports_ambiguous_skips_sam() {
    let parent = std::env::temp_dir().join(format!("citation-skip-{}", std::process::id()));
    std::fs::remove_dir_all(&parent).ok();
    let root = parent.join("repo");
    std::fs::create_dir_all(root.join("fibmalloc-core/src")).expect("mkdir");
    std::fs::create_dir_all(root.join("docs-sam")).expect("mkdir");
    // Two files inside the repository share a basename, and the document cites it bare.
    std::fs::write(root.join("topology.rs"), "a\nb\nc\n").expect("write");
    std::fs::write(root.join("fibmalloc-core/src/topology.rs"), "a\nb\nc\n").expect("write");
    std::fs::write(
        root.join("docs-sam/a.md"),
        "see `topology.rs:2` for the layout\n",
    )
    .expect("write");
    git_commit_all_sam(&root);

    let (tally, findings) = drift_for_sam(&root);
    assert_eq!(
        tally.drift_ambiguous_skips,
        1,
        "a bare name with two in-tree files was not counted as skipped: {}",
        tally.describe()
    );
    assert!(
        findings.iter().all(|f| f.kind != citation::Kind::Drift),
        "an unresolvable bare name produced {findings:?} instead of a skip"
    );
    // Counting it must also make it observable through the report the gate prints, not only through the field.
    assert!(
        tally.describe().contains("drift_skips=1"),
        "the skip is invisible in the summary, so no gate can assert on it: {}",
        tally.describe()
    );
    std::fs::remove_dir_all(&parent).ok();
}

/// A committed repository whose target file has 30 numbered lines, plus documents citing it.
///
/// The target name is unique to this test so candidate resolution cannot land on a real file elsewhere, and the
/// range is written with an en dash so the scanner fix is exercised by the same run as the repair.
fn shift_repo_sam(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("citation-shift-{}-{}", std::process::id(), tag));
    std::fs::remove_dir_all(&root).ok();
    std::fs::create_dir_all(root.join("fibmalloc-core/src")).expect("mkdir");
    std::fs::create_dir_all(root.join("docs-sam")).expect("mkdir");
    let body: String = (1..=30u32).map(|i| format!("target line {i}\n")).collect();
    std::fs::write(root.join("fibmalloc-core/src/shift-target-sam.rs"), body).expect("write");
    // Pre-existing and untouched after the commit: its numbers were written against the baseline numbering.
    std::fs::write(
        root.join("docs-sam/old-sam.md"),
        "see shift-target-sam.rs:20\u{2013}:22 for the range\n",
    )
    .expect("write");
    // Placeholder only. The test overwrites this line *after* the insertion, which is what makes the citation
    // on it one that was written against the new numbering and must be spared.
    std::fs::write(root.join("docs-sam/new-sam.md"), "nothing here yet\n").expect("write");
    // A second document, so a plan that edits nothing can never look like success.
    std::fs::write(
        root.join("docs-sam/always-sam.md"),
        "anchor shift-target-sam.rs:27 too\n",
    )
    .expect("write");
    git_commit_all_sam(&root);
    root
}

/// Insert `n` lines after target line `after`, leaving every other line byte-identical.
fn insert_into_target_sam(root: &Path, after: usize, n: usize) {
    let p = root.join("fibmalloc-core/src/shift-target-sam.rs");
    let mut lines: Vec<String> = std::fs::read_to_string(&p)
        .expect("read")
        .lines()
        .map(str::to_string)
        .collect();
    lines.splice(after..after, (0..n).map(|i| format!("inserted {i}")));
    std::fs::write(&p, lines.join("\n") + "\n").expect("write");
}

/// The repair moves pre-existing citations, spares lines written after the insertion, and is inert on a re-run.
#[test]
fn shift_moves_preexisting_citations_and_spares_new_lines_sam() {
    let root = shift_repo_sam("basic");
    insert_into_target_sam(&root, 10, 5);
    // Only now is a citation typed that counts the inserted lines, on a line the baseline does not have.
    std::fs::write(
        root.join("docs-sam/new-sam.md"),
        "fresh note shift-target-sam.rs:27 counts the inserted lines\n",
    )
    .expect("write");

    let repo = Repo::open(&root);
    let target = std::path::Path::new("fibmalloc-core/src/shift-target-sam.rs");
    let moved = |plan: &citation::Shift| -> Vec<(String, u32, u32)> {
        let mut v: Vec<(String, u32, u32)> = plan
            .edits
            .iter()
            .map(|e| {
                (
                    e.path.file_name().unwrap().to_string_lossy().into_owned(),
                    e.old,
                    e.new,
                )
            })
            .collect();
        v.sort();
        v
    };

    let plan =
        citation::shift(&repo, target, "HEAD", false).expect("pure insertion should be accepted");
    // The cut and the delta are measured off the two contents, never supplied by the caller.
    assert_eq!(
        (plan.cut, plan.delta, plan.hunks, plan.replaced_lines),
        (10, 5, 1, 0),
        "{}",
        plan.describe()
    );
    assert_eq!(
        moved(&plan),
        vec![
            ("always-sam.md".to_string(), 27, 32),
            ("old-sam.md".to_string(), 20, 25),
            ("old-sam.md".to_string(), 22, 27),
        ],
        "unexpected edit set"
    );
    assert!(
        plan.skips
            .iter()
            .any(|(_, _, _, w)| *w == citation::Skip::SiteIsNew),
        "a line added since the baseline was not spared: {:?}",
        plan.skips
    );
    // A dry run must not touch a byte.
    let before = std::fs::read_to_string(root.join("docs-sam/old-sam.md")).expect("read");
    assert!(
        before.contains(":20\u{2013}:22"),
        "dry run wrote: {before:?}"
    );

    let plan = citation::shift(&repo, target, "HEAD", true).expect("apply");
    assert_eq!(plan.edits.len(), 3);
    let after = std::fs::read_to_string(root.join("docs-sam/old-sam.md")).expect("read");
    assert!(
        after.contains("shift-target-sam.rs:25\u{2013}:27"),
        "range not rewritten: {after:?}"
    );
    assert!(after.ends_with('\n'), "final newline dropped: {after:?}");
    let spared = std::fs::read_to_string(root.join("docs-sam/new-sam.md")).expect("read");
    assert!(
        spared.contains(":27") && !spared.contains(":32"),
        "a citation written after the insertion was shifted: {spared:?}"
    );

    // Re-running is inert rather than destructive: the repaired lines are themselves new relative to HEAD, so
    // they are spared. That is what a hand-run regex repair cannot promise.
    let again = citation::shift(&repo, target, "HEAD", true).expect("second run");
    assert!(
        again.edits.is_empty(),
        "second apply moved things again: {:?}",
        moved(&again)
    );
    assert!(
        again
            .skips
            .iter()
            .any(|(_, _, _, w)| *w == citation::Skip::SiteIsNew),
        "the sparing reason is not reported: {:?}",
        again.skips
    );
    std::fs::remove_dir_all(&root).ok();
}

/// Several hunks each carry their own offset, a rewritten line is refused per coordinate, and an untracked
/// citing file is refused rather than guessed.
#[test]
fn shift_handles_multiple_hunks_and_refuses_replaced_lines_sam() {
    let root = shift_repo_sam("multi");
    let target = std::path::Path::new("fibmalloc-core/src/shift-target-sam.rs");
    let p = root.join(target);
    let mut lines: Vec<String> = std::fs::read_to_string(&p)
        .expect("read")
        .lines()
        .map(str::to_string)
        .collect();

    // Insert 5 lines after target 10, insert 4 more after target 20, then rewrite target 27 in place. That is
    // the shape a real gate-runner edit has, and the old single-cut code refused it outright. Target 28 is
    // rewritten alongside 27 and is never cited, which is what separates the two counts below.
    lines.splice(10..10, (0..5).map(|i| format!("inserted {i}")));
    lines.splice(25..25, (0..4).map(|i| format!("second {i}")));
    // Both splices above are accounted for here: old 27 lands at index 35 and old 28 at index 36, once 5 and 4
    // lines precede them. Keeping 28 adjacent to 27 makes them one hunk, and six unchanged lines still separate
    // that hunk from the insertion at 20, so the shape stays three hunks.
    lines[35] = "THIS LINE WAS REWRITTEN".to_string();
    lines[36] = "THIS LINE WAS REWRITTEN TOO".to_string();
    std::fs::write(&p, lines.join("\n") + "\n").expect("write");

    let repo = Repo::open(&root);
    let plan =
        citation::shift(&repo, target, "HEAD", false).expect("multi-hunk edit should be accepted");
    // The mapping is piecewise, not one offset. `old-sam.md` cites the range 20-22: 20 falls between the two
    // insertions so it moves by 5 alone, while 22 is past both and moves by 9. `always-sam.md` cites 27, which
    // the third hunk rewrote, so it is refused instead of being pointed at a line whose content changed.
    let mut moved: Vec<(String, u32, u32)> = plan
        .edits
        .iter()
        .map(|e| {
            (
                e.path.file_name().unwrap().to_string_lossy().into_owned(),
                e.old,
                e.new,
            )
        })
        .collect();
    moved.sort();
    assert_eq!(
        moved,
        vec![
            ("old-sam.md".to_string(), 20, 25),
            ("old-sam.md".to_string(), 22, 31),
        ],
        "piecewise offsets are wrong: {moved:?}"
    );
    let deltas: Vec<u32> = plan.edits.iter().map(|e| e.new - e.old).collect();
    assert!(
        deltas.contains(&5) && deltas.contains(&9),
        "a uniform delta was applied to a multi-hunk change: {deltas:?}"
    );
    assert_eq!(plan.hunks, 3, "{}", plan.describe());
    // Two target lines were rewritten but only one coordinate sat on one of them, since old 28 is uncited and
    // old 20 moved. A single number could not report both facts, which is why they are two fields.
    assert_eq!(plan.replaced_lines, 2, "{}", plan.describe());
    assert_eq!(plan.blocked(), 1, "{}", plan.describe());
    assert!(
        plan.skips
            .iter()
            .any(|(_, _, l, w)| *w == citation::Skip::LineReplaced && *l == 27),
        "a rewritten cited line was not reported as refused: {:?}",
        plan.skips
    );
    std::fs::remove_dir_all(&root).ok();
}

/// An unchanged target has nothing to repair, and an untracked citing file is refused rather than guessed.
#[test]
fn shift_refuses_no_change_and_untracked_sites_sam() {
    let root = shift_repo_sam("refuse");
    let target = std::path::Path::new("fibmalloc-core/src/shift-target-sam.rs");
    let repo = Repo::open(&root);

    // No change at all: an empty hunk list means no numbering moved, so a plan with edits would be fabricated.
    let err = citation::shift(&repo, target, "HEAD", false).unwrap_err();
    assert!(
        err.contains("no diff hunks"),
        "an unchanged target was accepted: {err}"
    );

    // A rewrite of a baseline line alongside an insertion is no longer a refusal, which is the point of reading
    // both hunk ranges: the moved lines get their own offset and the rewritten one is refused per coordinate.
    let p = root.join(target);
    let mut lines: Vec<String> = std::fs::read_to_string(&p)
        .expect("read")
        .lines()
        .map(str::to_string)
        .collect();
    lines[4] = "THIS LINE WAS REWRITTEN".to_string();
    lines.insert(10, "inserted".to_string());
    std::fs::write(&p, lines.join("\n") + "\n").expect("write");
    let plan =
        citation::shift(&repo, target, "HEAD", false).expect("mixed edit should be accepted");
    assert_eq!(
        (plan.delta, plan.hunks, plan.replaced_lines, plan.blocked()),
        (1, 2, 1, 0),
        "{}",
        plan.describe()
    );
    // Nothing above the rewrite is edited blindly: coordinates that still name their own line stay put.
    assert!(
        plan.edits.iter().all(|e| e.new > e.old),
        "a rewrite produced a backwards move: {:?}",
        plan.edits
    );

    // Restore a clean insertion, then add a citing document the baseline has never seen: it has no old
    // numbering to shift from, and `git diff` reports its absence exactly like it reports no change.
    let body: String = (1..=30u32).map(|i| format!("target line {i}\n")).collect();
    std::fs::write(&p, body).expect("restore");
    insert_into_target_sam(&root, 10, 5);
    std::fs::write(
        root.join("docs-sam/brandnew-sam.md"),
        "fresh shift-target-sam.rs:20\n",
    )
    .expect("write");
    let plan = citation::shift(&Repo::open(&root), target, "HEAD", false).expect("valid insertion");
    assert!(
        plan.skips
            .iter()
            .any(|(_, _, _, w)| *w == citation::Skip::NoBaseline),
        "an untracked citing file was not refused: {:?}",
        plan.skips
    );
    assert!(
        !plan
            .edits
            .iter()
            .any(|e| e.path.ends_with("brandnew-sam.md")),
        "an untracked document was scheduled for rewriting"
    );
    // The tracked documents are still repaired, so the refusal above is specific and not a blanket failure.
    assert_eq!(
        plan.edits.len(),
        3,
        "tracked repairs lost: {:?}",
        plan.edits
    );
    std::fs::remove_dir_all(&root).ok();
}

// ---------------------------------------------------------------------------
// README policy: the owner's ruling of 2026-12-24, encoded.
//
// A README states how to use the library, how to test it, and what is done and not done. It carries no citation
// coordinates and no evidence prose. Both halves were violated at once, in the same table, and the evidence half
// was also the cause of a rendering complaint (rows that wrapped many lines tall), which is why a rule about
// noise has a width clause in it.
// ---------------------------------------------------------------------------

/// The two READMEs the policy applies to, resolved from this crate's manifest directory.
///
/// Deliberately not a `SKIP`: a path that fails to resolve would otherwise read as a clean sweep, which is the
/// exact shape of false green this repository keeps having to relearn.
fn readme_pair_sam() -> (PathBuf, PathBuf) {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    (
        root.join("README.md"),
        root.join("rs-fibmalloc").join("README.md"),
    )
}

/// Width budget for a dashboard row. Measured, not chosen: the score-row cells that broke the layout were 453,
/// 639 and 702 characters; the widest score-row cell in either README after the repair is 44. 200 sits far from
/// both so a normal capability name passes and a sentence does not.
const README_CELL_LIMIT: usize = 200;

#[test]
fn gate_readme_policy_holds_in_the_real_tree_sam() {
    let (ws, lib) = readme_pair_sam();
    for path in [ws, lib] {
        assert!(path.exists(), "README not found at {}", path.display());
        let v = citation::readme_violations(&path, README_CELL_LIMIT).expect("read README");
        assert!(
            v.is_empty(),
            "README {} breaks the citation policy: {:?}",
            path.display(),
            v.iter()
                .map(|x| format!("{} {} {}", x.line, x.kind, x.detail))
                .collect::<Vec<_>>()
        );
    }
}

#[test]
fn gate_readme_policy_detects_a_planted_coordinate_sam() {
    let root = synth_repo_sam("readme", &[("docs-sam/target.rs", 40)]);
    let path = root.join("README.md");
    std::fs::write(&path, "call `target.rs:24` for the details\n").expect("write readme");
    let v = citation::readme_violations(&path, README_CELL_LIMIT).expect("read");
    assert_eq!(v.len(), 1, "planted coordinate missed: {v:?}");
    assert_eq!(v[0].kind, citation::ReadmeBreach::Coordinate);
    assert_eq!(v[0].line, 1);
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn gate_readme_policy_detects_a_bare_continuation_sam() {
    let root = synth_repo_sam("readmebare", &[("docs-sam/target.rs", 40)]);
    let path = root.join("README.md");
    // No file name in front of `:1185`, so this is the shape that attributes to the last named file and then
    // range-checks against the wrong one. It must be caught even though no cluster names a file.
    std::fs::write(&path, "`target.rs:12` then a bare `:1185`-`:1217` range\n").expect("write");
    let v = citation::readme_violations(&path, README_CELL_LIMIT).expect("read");
    let kinds: Vec<String> = v.iter().map(|x| x.kind.to_string()).collect();
    assert!(
        kinds.iter().any(|k| *k == "bare-coordinate"),
        "bare continuation not flagged: {v:?}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn gate_readme_policy_ignores_times_urls_and_ports_sam() {
    let root = synth_repo_sam("readmenon", &[]);
    // `synth_repo_sam` only mkdirs for the files it is handed, so with an empty list the root itself
    // does not exist yet. Create it rather than teach the helper a case it was never meant to cover.
    std::fs::create_dir_all(&root).expect("mkdir root");
    let path = root.join("README.md");
    std::fs::write(
        &path,
        "swept 23:33Z at https://example.invalid:8443/x and 11:40 local\n",
    )
    .expect("write");
    let v = citation::readme_violations(&path, README_CELL_LIMIT).expect("read");
    assert!(
        v.is_empty(),
        "clock time or port read as a coordinate: {v:?}"
    );
    std::fs::remove_dir_all(&root).ok();
}

#[test]
fn gate_readme_policy_flags_a_wide_score_row_only_sam() {
    let root = synth_repo_sam("readerow", &[]);
    // `synth_repo_sam` only mkdirs for the files it is handed, so with an empty list the root itself
    // does not exist yet. Create it rather than teach the helper a case it was never meant to cover.
    std::fs::create_dir_all(&root).expect("mkdir root");
    let path = root.join("README.md");
    let long = "x".repeat(300);
    std::fs::write(
        &path,
        format!(
            "| # | Capability | M | E | S | B | % |\n|---|---|---|---|---|---|---|\n| 1 | allocate | \u{2713} | \u{2717} | \u{2713} | \u{2713} | **{long}** |\n| Doc | Notes |\n|---|---|\n| usage | {long} |\n"
        ),
    )
    .expect("write");
    let v = citation::readme_violations(&path, README_CELL_LIMIT).expect("read");
    let wide: Vec<u32> = v
        .iter()
        .filter(|x| x.kind == citation::ReadmeBreach::WideCell)
        .map(|x| x.line)
        .collect();
    // Line 3 is the score row carrying the oversized cell. Line 6 is the same text in a navigation table, which
    // the policy wants to allow: prose belongs in a doc map, just not in a dashboard. My first draft of this
    // assertion said line 5, which is the separator of that second table - the fixture is numbered from the
    // header, and the failure message showed the engine had it right and I did not.
    assert_eq!(wide, vec![3], "width rule hit the wrong rows: {v:?}");
    std::fs::remove_dir_all(&root).ok();
}
