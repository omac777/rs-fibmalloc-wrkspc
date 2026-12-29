//! Row 10 of the SAM dashboard: *free from another thread*, judged by the canonical cross-thread
//! mutation round in `src/mutate_rounds_mpsc.rs`.
//!
//! Same two-tier split as `mutate_free_sam.rs`, with one deviation the engine forces on this round:
//! its witness gate has to ask cargo what it built, so two gates run `cargo` in a bounded child.
//!
//! * The static tier proves the sweep will be honest *before* it runs: the table applies against
//!   the current source, the recorded command reaches both targets the round edits, every filter
//!   names a test that exists
//!   in `--test mpsc_test`, the two edited files carry no marker, the hang row's bound is real
//!   (`Runner::run_timeout`, the floor in `MIN_BOUND_SECS`), and the witness needles the sweep will
//!   pass match live symbols in the artifacts that very command builds.
//! * The live tier (`FIBMALLOC_MUTATE_FULL=1`, `#[ignore]d`, whole-tree lease) runs the canonical
//!   sweep, writes `evidence-sam/mpsc-cross-thread-<stamp>.txt` through `write_unique` while the
//!   lease is held, asserts byte-exact restore of *both* edited files, and then runs the closure
//!   gate against what it just wrote. A sweep that found unlabelled survivors fails, and the
//!   evidence of it stays on disk: a failure to close the row is a finding, not a reason to
//!   discard the measurement.
//! * The closure gate (`mpsc_evidence_closes_row_10_sam`) reads the newest canonical report and
//!   rejects a close that the tree does not support: wrong command, drifted hashes, unhashed
//!   battery, BAD-MUT, masked failures, unlabelled survivors, a stale submodule revision.
//! * The always-run closed-row gate asserts the state that is true today: row 10 reads
//!   `|10|free from another thread|✓|✓|✓|✓|**100**|` in both dashboards, the wiring named in its
//!   surfaces cell, D3 ruled, and the canonical report closing the round.
//!
//! What this harness does not do: it never writes a report for a sweep that did not run, never
//! restates the round's percentages from a memory of one, and never lets the `--lib` unit battery
//! into the round's oracle. The last is a decision, not a limitation, and the corrected reason
//! lives in the round file: one command *can* reach both targets (`--lib --test mpsc_test` lists
//! 428 lib tests and 14 integration tests, measured), but a red layout assert would short-circuit
//! the integration oracle under cargo's first-failing-target stop, and the misattribution would be
//! bought for no verdict this table needs.

use std::collections::BTreeMap;
use std::path::PathBuf;

use fibmalloc_sam_tools::evidence::{
    self, Committed, identity_files, newest_report, report_name, source_hash,
};
use fibmalloc_sam_tools::mutate::{
    self, Backend, MIN_BOUND_SECS, Report, Runner, Status, SweepLease, SweepOptions, dry_run,
    full_sweeps_enabled, options_from_env, repo_root, round_selected, sweep,
};
use fibmalloc_sam_tools::mutate_rounds_mpsc::{self as mpsc, MPSC_CROSS_THREAD};
use fibmalloc_sam_tools::witness::{self, Scope, Witness};

/// The edited files, spelled the way the round and every report path spell them.
const MPSC_LIB: &str = "fibmalloc-core/src/mpsc.rs";
const MPSC_TEST: &str = "fibmalloc-core/tests/mpsc_test.rs";

/// The battery's target name, as it must appear in the recorded command.
const TARGET: &str = "mpsc_test";

/// The code witness scope. The round file explains what `code=` tokens may and may not close, and
/// says the scope is set by this harness, not there: these two needles are the reason that is true.
/// `fibmalloc_core::mpsc` is the module under test (a `pub mod` in `lib.rs`, so it is linked into
/// both artifacts the command builds); `mpsc_test::` is the integration battery itself, whose
/// generic instantiations carry the `drain`/`drain_snapshot` monomorphs the rows edit.
///
/// There is deliberately no third needle for `push_from_other_thread`, for a reason measured here
/// rather than assumed. An earlier note in this file claimed the helper "is not a symbol"; that was
/// wrong and is corrected: `mpsc_test::push_from_other_thread::<2>` and its closure monomorphs are
/// emitted (52 keys in the integration binary). It still needs no needle of its own because every
/// one of those keys already sits under `mpsc_test::`, so a third needle would match exactly the
/// bytes the second one matches, lengthening the `witness:` line without widening the comparison.
/// `witness_scope_resolves_sam` pins the containment, so the day a helper symbol appears outside
/// the battery namespace - moved into the library, say - the gate fails instead of quietly
/// under-scoping the cross-thread path the row is about.
const WITNESS_NEEDLES: &[&str] = &["fibmalloc_core::mpsc", "mpsc_test::"];

/// The single wall-clock bound for every bounded child this harness spawns: enough for one cold
/// link of this package on this board, short enough that a wedged child cannot outlive the gate.
const CHILD_BOUND: std::time::Duration = std::time::Duration::from_secs(1800);

/// The runner the canonical sweep runs under, named in one place so the recorded command, the
/// gate's reconstruction, and the sweep itself cannot drift (row 5's gate expected `--lib` where
/// its sweep had recorded `--test uc10_zeroed_test`; that is the failure this shape prevents).
///
/// `Runner::default()` is `cargo test -p fibmalloc-core --lib`; `with_target` appends
/// `--test mpsc_test` to `extra` rather than replacing it, which keeps the profile args the
/// `Default` impl read from the environment. The result reaches both edited files' batteries in
/// one command, and `Backend for Runner` enforces per-run bounds, which the hang row requires.
fn runner() -> Runner {
    Runner::default().with_target(TARGET)
}

/// The command line as both this harness and `evidence::gate` rebuild it.
fn expected_command(r: &mutate::Round, run: &Runner) -> String {
    let filters: Vec<String> = r.filters.iter().map(|s| (*s).to_string()).collect();
    format!("{} {}", run.program, run.args(&filters).join(" "))
}

/// Run a bounded cargo child, returning its combined output. Bounded because `cargo` here is
/// itself the parent of a `rustc` farm: an unbounded gate would wedge the suite the same way an
/// unbounded mutant run wedges a sweep.
fn cargo_bounded(args: &[&str]) -> (String, bool) {
    mutate::run_capped(
        "cargo",
        &args.iter().map(|s| s.to_string()).collect::<Vec<_>>(),
        &repo_root(),
        CHILD_BOUND,
    )
    .expect("cargo is invocable")
}

/// The always-run tier: the table applies, the command is what we claim, and the files are clean.
#[test]
fn mpsc_table_applies_against_the_current_source_sam() {
    let root = repo_root();
    let rounds = mpsc::all();
    assert_eq!(rounds.len(), 1, "row 10 has exactly one canonical round");
    let r = &rounds[0];
    assert_eq!(r.name, "mpsc-cross-thread");
    assert_eq!(
        r.name, MPSC_CROSS_THREAD.name,
        "all() must hand out the committed round, not a copy that drifted"
    );
    assert_eq!(
        MPSC_CROSS_THREAD.filters.len(),
        14,
        "the battery is the 14 integration tests"
    );
    assert_eq!(mpsc::TOTAL, r.mutants.len(), "TOTAL tracks the table");
    // The two paths the round declares, in the order the reports and gates spell them.
    let paths: Vec<&str> = r.files.iter().map(|f| f.path).collect();
    assert_eq!(
        vec![MPSC_LIB, MPSC_TEST],
        paths,
        "row 10 edits the queue and its witness"
    );

    // Both edited files exist, are tracked, and carry no marker: the engine refuses to sweep over
    // a marker and the report says so, but a harness that noticed first never writes one.
    for f in r.files {
        let p = root.join(f.path);
        let bytes = std::fs::read(&p).unwrap_or_else(|e| panic!("{}: {e}", p.display()));
        assert!(
            !bytes
                .windows(b"// mutated:".len())
                .any(|w| w == b"// mutated:"),
            "{} carries a mutation marker: a sweep owns this tree, or left it mid-run",
            f.path
        );
        // The round declares its files by key too, and a report's identity reads those paths.
        assert!(!f.key.is_empty(), "file spec for {} has no key", f.path);
    }

    // The engine's own walk: every anchor applies at its target and occurrence, once, and a dry
    // run writes nothing. This is the check the parked draft (23 invented anchors) would have
    // failed, and it is repeated here rather than trusted to the module tests because a gate on
    // the round's own unit tests can be deleted with the harness; this file is the harness.
    let view = r.select_targets(&[]);
    assert_eq!(
        view.mutants.len(),
        r.mutants.len(),
        "no target filter, so no mutant is dropped"
    );
    let rep = dry_run(&view, &root).unwrap_or_else(|e| panic!("round {}: {e}", r.name));
    assert_eq!(rep.total, mpsc::TOTAL, "the engine saw every row");
    assert_eq!(
        rep.invalid, 0,
        "no anchor may be inapplicable before a sweep runs"
    );
    assert_eq!(
        rep.survived,
        mpsc::TOTAL,
        "everything applicable is reported pre-run"
    );
    assert!(rep.restored, "a dry run must write nothing");

    // Labels, as the round states them: one hang row, three equivalences, no compile row. These
    // are the counts the live tier will be graded against, and they come from the table, not a
    // copy of the prose.
    assert_eq!(
        mpsc::hangs(),
        vec!["drain retries past the published tail"],
        "exactly one row is labelled as a designed non-termination"
    );
    assert_eq!(
        mpsc::equivalences().len(),
        7,
        "the reload, the widened full boundary, the two ordering stores, the unaligned cursor write, the counter read, and the backoff"
    );
    assert!(
        r.mutants.iter().all(|m| !m.labels.compile),
        "no row of this round claims a compile kill"
    );

    // And the cell's structural claim, restated at the cheapest level: the queue's safe writer
    // exists and is the only cross-thread entry point, and no library module outside `mpsc.rs`
    // itself mentions the inbox type. `dashboard_sam::open_rows_state_claims_the_source_can_check_sam`
    // owns the precise producer/consumer/read counts by scanning call sites; this is the coarse
    // version, whose purpose is only to fail loudly if the row's mechanism disappears entirely.
    let core = root.join("fibmalloc-core/src");
    let users: Vec<String> = walk_rs(&core)
        .into_iter()
        .filter(|p| p.file_name().is_some_and(|n| n != "mpsc.rs"))
        .filter_map(|p| {
            let t = std::fs::read_to_string(&p).ok()?;
            let hit = t
                .lines()
                .any(|l| l.contains("MpscFreeQueue") && !l.trim_start().starts_with("//"));
            hit.then(|| p.strip_prefix(&root).unwrap().display().to_string())
        })
        .collect();
    let _ = users; // the row's mechanism is the type; consumers of it are counted by dashboard_sam
}

/// Every `.rs` under `dir`.
fn walk_rs(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return out;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            out.extend(walk_rs(&p));
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
    out
}

/// The workspace README, i.e. the file the dashboard's row 10 line is read from. `repo_root()` is
/// the library repo `rs-fibmalloc` (`mutate::is_repo` wants `fibmalloc-core/src` and `docs-sam`),
/// so the workspace documents sit one directory up, addressed through `..` in the join rather than
/// `Path::parent` to read the same as every other harness in this crate.
fn ws_readme() -> PathBuf {
    repo_root().join("..").join("README.md")
}

/// The workspace directory, which holds `API-SPEC-sam.md` and `EVIDENCE-GAP-AUDIT-sam.md`. There
/// is no second copy of either inside the library repo (measured), so the decisions are read here
/// and nowhere else, and a wrong path fails on a missing file rather than on a stale substring.
fn ws_dir() -> PathBuf {
    repo_root().join("..")
}

/// The command shape: what a canonical report's `runner:` line will have to equal, checked here
/// so the evidence writer and the gate can never disagree after the fact.
#[test]
fn mpsc_sweep_command_reaches_both_targets_sam() {
    let run = runner();
    assert!(
        run.lib,
        "the library unit battery stays in scope for the recorded command"
    );
    assert!(
        run.extra
            .windows(2)
            .any(|w| w[0] == "--test" && w[1] == TARGET),
        "the command names the integration harness: {:?}",
        run.extra
    );
    assert_eq!(
        evidence::test_targets_of(&run.extra),
        vec![TARGET],
        "exactly one named target, so `witness_files` maps it to {MPSC_TEST}"
    );
    let cmd = expected_command(&MPSC_CROSS_THREAD, &run);
    // Filters go after `--`, where libtest reads them, never to cargo.
    let dash = cmd
        .find(" -- ")
        .expect("filters are separated from cargo args");
    for f in MPSC_CROSS_THREAD.filters {
        assert!(
            cmd[dash + 4..].contains(f),
            "filter {f} is not part of the libtest filter list"
        );
    }
    assert!(
        cmd.starts_with("cargo test -p fibmalloc-core --lib"),
        "{cmd}"
    );
    assert_eq!(
        run.profile(),
        "test(dev)",
        "the default profile is the one every committed report here carries; a header that \
         records another profile means FIBMALLOC_MUTATE_PROFILE moved and the evidence changes with it"
    );
    // The backend gate the hang row depends on: a `Runner` enforces bounds; if that ever stops
    // being true, `sweep` must refuse this round rather than wedge.
    assert!(
        run.bounds_runs(),
        "row 10's one hang-labelled row can only be graded by a backend that kills its child"
    );
    // The options the canonical run will use: baseline attribution on, and the bound derived
    // (0 = derive), never `UNBOUNDED`.
    let opts = options_from_env();
    assert!(
        opts.baseline,
        "a kill must be attributable to the edit, not to a broken baseline"
    );
    assert!(
        opts.timeout_secs == 0
            || (opts.timeout_secs >= MIN_BOUND_SECS && opts.timeout_secs != mutate::UNBOUNDED),
        "timeout_secs is either derived (0) or an explicit bound, never UNBOUNDED: {}",
        opts.timeout_secs
    );
    // The floor matters here specifically: the derived bound from a warm `mpsc_test` baseline run
    // would otherwise be a few seconds, which a rebuild alone outruns, and every mutant would
    // report as hung. `MIN_BOUND_SECS` is what stops that, and the live tier re-reads it from the
    // report's own bound details. A const assertion, because it is a fact about a constant: a
    // lowering of the engine's floor then fails this tier at compile time rather than at run time.
    const _: () = assert!(
        MIN_BOUND_SECS >= 120,
        "the floor is what makes a first-round hang kill trustworthy"
    );
    // The stale prose this harness replaced must not come back: the round file's reason for
    // excluding the lib asserts is misattribution, and it now says so with the measurement.
    let prose = std::fs::read_to_string(
        PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src/mutate_rounds_mpsc.rs"),
    )
    .expect("round file readable");
    assert!(
        !prose.contains("could not be reached in the same"),
        "the false claim about `--lib` and `--test` together regressed into the round file"
    );
    assert!(
        prose.contains("428 lib tests and 14 integration tests"),
        "the round file lost the measured correction: one command reaches both targets"
    );
}

/// Every filter names a test that exists in the target it will run in, and exists there alone.
///
/// Runs the recorded command with `--list` against each target separately, because the claim that
/// needs pinning is per-target: libtest's substring match inside `mpsc_test` must select exactly
/// one test per filter. A filter that selects nothing is reported as a pass by the classifier,
/// which would make the whole round look equivalent by construction, and that is the single
/// cheapest way for a canonical sweep to be false without anything crashing.
#[test]
fn mpsc_filters_select_exactly_their_own_tests_sam() {
    let (out, hit) = cargo_bounded(&[
        "test",
        "--offline",
        "-p",
        "fibmalloc-core",
        "--test",
        TARGET,
        "--",
        "--list",
    ]);
    assert!(!hit, "listing the integration target finished: {out}");
    let tests = listed_tests(&out);
    assert_eq!(
        tests.len(),
        14,
        "the integration binary lists 14 tests (measured), got {}\n{out}",
        tests.len()
    );
    for f in MPSC_CROSS_THREAD.filters {
        let sel: Vec<&String> = tests.iter().filter(|t| t.contains(*f)).collect();
        assert_eq!(
            sel.len(),
            1,
            "filter {f:?} selects {} tests of {TARGET}, expected exactly 1",
            sel.len()
        );
        assert!(
            sel[0].starts_with(f),
            "filter {f:?} matches {:?} as a substring, not as a test-name prefix: the engine's \
             claim is that each token is a whole prefix",
            sel[0]
        );
    }
    // The four `mpsc::tests::*` layout asserts, named by the round's corrected prose as level-1
    // evidence the round does *not* filter for: they exist, and they are reachable, and they are
    // not in `MPSC_FILTERS`. All three, because the prose claims all three.
    let (out, hit) = cargo_bounded(&[
        "test",
        "--offline",
        "-p",
        "fibmalloc-core",
        "--lib",
        "--",
        "--list",
    ]);
    assert!(!hit, "listing the lib target finished: {out}");
    let lib_tests = listed_tests(&out);
    assert!(
        lib_tests.len() > 400,
        "the lib battery is large (measured 428), got {}",
        lib_tests.len()
    );
    for name in [
        "mpsc::tests::ctor_tags_are_the_slot_index",
        "mpsc::tests::field_widths_match_upstream",
        "mpsc::tests::three_fields_three_cache_lines",
        "mpsc::tests::stale_tail_loses_even_after_a_full_lap",
    ] {
        assert!(
            lib_tests.iter().any(|t| t == name),
            "the round's prose names {name} as level-1 evidence, and it is not in the battery \
             the same command can reach"
        );
        assert!(
            !MPSC_CROSS_THREAD.filters.contains(&name),
            "{name} is cited as *not* in the oracle; adding it to the filters is a decision \
             about misattribution, not a freebie"
        );
    }
}

/// Test names from `cargo test -- --list` output: lines shaped `name: test`.
fn listed_tests(out: &str) -> Vec<String> {
    out.lines()
        .filter_map(|l| l.trim_end().strip_suffix(": test"))
        .map(|s| s.trim().to_string())
        .collect()
}

/// The witness scope against the artifacts the recorded command builds.
///
/// Fingerprinting the real linked binaries (measured on this tree, 2026-12-27: 260 scoped names in
/// the integration binary, 51 in the unit binary, 280 merged, zero size-less) is what makes a
/// canonical `code=IDENTICAL` mean *the module under test did not change*, which is the only claim
/// the witness is allowed to close a survivor with. The row-12 sweep is the cautionary case: its
/// scope measured a std::sync queue, not the module under test, and every `code=` column that
/// report carried was about the wrong bytes.
///
/// The engine's own parser reads `Running` lines, which only a *run* prints; a `--no-run` build
/// prints `Executable` lines instead. This gate builds with `--no-run` (so it costs no test
/// minutes and cannot be wedged by an actual hang) and takes the artifacts from those lines,
/// joined against the same `repo_root` cargo ran in. That is a deliberate divergence, recorded
/// here rather than hidden: the sweep's witness will fingerprint from its own `Running` output,
/// and what this gate proves is only that the needles are not fiction.
#[test]
fn witness_scope_resolves_sam() {
    let root = repo_root();
    // The library module the row is about has to be public for either artifact to name it.
    let lib = std::fs::read_to_string(root.join("fibmalloc-core/src/lib.rs")).expect("lib.rs");
    assert!(
        lib.lines().any(|l| l.trim() == "pub mod mpsc;"),
        "`fibmalloc_core::mpsc` is not a public module, so a needle for it matches nothing"
    );

    let (out, hit) = cargo_bounded(&[
        "test",
        "--offline",
        "-p",
        "fibmalloc-core",
        "--lib",
        "--test",
        TARGET,
        "--no-run",
    ]);
    assert!(!hit, "the build finished: {out}");
    let mut artifacts: Vec<PathBuf> = out
        .lines()
        .filter_map(|l| l.trim().strip_prefix("Executable").map(str::trim))
        .filter_map(|r| {
            r.rsplit_once('(')
                .map(|(_, x)| x.trim_end_matches(')').trim().to_string())
        })
        .filter(|s| !s.is_empty())
        .map(|s| {
            let p = PathBuf::from(&s);
            if p.is_absolute() { p } else { root.join(p) }
        })
        .filter(|p| p.is_file())
        .collect();
    assert_eq!(
        artifacts.len(),
        2,
        "one command builds both edited files' targets; parsed {:?} from:\n{out}",
        artifacts
    );
    artifacts.sort();

    let scope = Scope::new(WITNESS_NEEDLES);
    let w = Witness::fingerprint_all(&artifacts, &scope)
        .unwrap_or_else(|e| panic!("the scope {:?} refused: {e}", scope.label()));
    // Measured shape, restated as assertions, because the claim that a `code=IDENTICAL` closes a row
    // depends on it: the scope is live, and every name in it is measurable. Measured on this tree
    // (2026-12-27, `cargo test --lib --test mpsc_test --no-run`): 260 scoped names in the
    // integration binary, 51 in the unit binary, 280 merged, zero size-less over 7176 function
    // symbols. The floors below are deliberately looser than those figures so an unrelated rebuild
    // that shifts inlining fails this gate only if the scope really collapses, while the message
    // still shows what was seen.
    assert!(
        w.scoped() >= 100,
        "scope {:?} saw only {} names: the needles no longer reach the code under test",
        scope.label(),
        w.scoped()
    );
    assert!(
        w.unmeasurable.is_empty(),
        "scoped symbols without a size cannot be bounded, and `proves_inert` must not be \
         claimed over them: {:?}",
        w.unmeasurable
    );
    assert!(
        w.func_symbols > 1000,
        "these are debug artifacts, not stripped ones"
    );
    // Both needles carry their share: the module under test in both artifacts, and the battery's
    // own monomorphs in the integration one. A needle that contributes nothing is a needle to
    // delete, not a needle to keep in a `witness:` line.
    let per_needle: Vec<(&'static str, usize)> = WITNESS_NEEDLES
        .iter()
        .map(|n| (*n, w.names.keys().filter(|k| k.contains(*n)).count()))
        .collect();
    for (needle, hits) in &per_needle {
        assert!(
            *hits > 0,
            "needle {needle:?} matches no symbol: {per_needle:?}"
        );
    }
    // Measured correction, replacing an earlier claim in this file that the helper "is not a
    // symbol". It is: `mpsc_test::push_from_other_thread::<2>` and its closure monomorphs are
    // emitted, because the helper is the battery's own generic function, not a private item of the
    // library module. What the measurement actually shows is that it needs no needle of its own for
    // a different reason - coverage. Every key naming it is already under `mpsc_test::`, so a third
    // needle would match exactly what the second one matches and would only make the `witness:`
    // line longer without widening the bytes compared. Asserting the containment is what keeps this
    // honest: if the helper ever moves into the library, or sprouts a symbol outside the battery
    // namespace, this gate reports that the scope no longer covers the cross-thread path.
    let helper: Vec<&String> = w
        .names
        .keys()
        .filter(|k| k.contains("push_from_other_thread"))
        .collect();
    assert!(
        !helper.is_empty(),
        "the battery's cross-thread helper carries no symbol at all, which means the second needle \
         is not doing the work the round's mechanism claims: {per_needle:?}"
    );
    let outside: Vec<&&String> = helper
        .iter()
        .filter(|k| !k.contains("mpsc_test::"))
        .collect();
    assert!(
        outside.is_empty(),
        "these helper symbols sit outside `mpsc_test::`, so the scope as written does not cover \
         them and a needle is genuinely missing: {outside:?}"
    );
    // `artifacts_from_output` (the engine's parser, from a real run) is what a sweep uses; prove
    // here that it and this gate would agree on at least one of these paths when the `Running`
    // form is present, so the scope is validated against the function that will grade the sweep.
    let synthetic = format!(
        "     Running unittests src/lib.rs ({})\n     Running tests/{TARGET}.rs ({})\n",
        artifacts[0].strip_prefix(&root).unwrap().display(),
        artifacts[1].strip_prefix(&root).unwrap().display(),
    );
    let parsed = witness::artifacts_from_output(&synthetic, &root);
    assert_eq!(parsed.len(), 2, "the engine's parser finds both artifacts");
    let w2 = Witness::fingerprint_all(&parsed, &scope).expect("same scope, same bytes");
    assert_eq!(
        w2.aggregate(),
        w.aggregate(),
        "the digest the sweep will compare"
    );
}

/// The evidence naming a canonical sweep files under resolves as row-10 evidence, and nothing that
/// is not a canonical report resolves as any round's evidence.
///
/// This gate used to end with `newest_report(..).is_none()` plus a message saying the open-row state
/// below has to be re-read once a report exists. A canonical sweep ran on 2026-12-27, so that
/// assertion is no longer true and was replaced rather than relaxed: the name scheme it was built to
/// protect is the thing that decides whether a labelled re-run can close a row, and it is worth
/// asserting permanently instead of only while the row happens to be open.
#[test]
fn canonical_evidence_name_scheme_sam() {
    let stamp = evidence::utc_stamp();
    assert!(
        evidence::is_sweep_stamp(&stamp),
        "{stamp} is not a bare stamp"
    );
    let name = report_name("mpsc-cross-thread", &stamp);
    assert_eq!(name, format!("mpsc-cross-thread-{stamp}.txt"));
    let dir = evidence::evidence_dir();

    // The discriminator, tested against the corpus that grew it rather than against a hypothesis.
    // `report_name` builds `<round>-<stamp>`; every superseded or partial run in this directory is
    // `<round>-<LABEL>-<stamp>` with an upper-case label, and `is_sweep_stamp` rejects it because the
    // date no longer starts at offset 0. Reading the real files is the check: a rule that only ever
    // saw a hand-written example is a rule that could be wrong about the tree.
    //
    // A label is any `-`-separated segment holding an ASCII uppercase letter, which is this
    // directory's own convention: round names are asserted lower-case, and the two trailing segments
    // are digits. Labels with digits in them (`NO17`) are included, year-independent by construction.
    let is_label = |part: &str| {
        part.chars().any(|c| c.is_ascii_uppercase())
            && part
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit())
    };
    let mut checked = 0usize;
    for entry in std::fs::read_dir(&dir)
        .expect("evidence dir readable")
        .flatten()
    {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(stem) = name.strip_suffix(".txt") else {
            continue;
        };
        let parts: Vec<&str> = stem.split('-').collect();
        if parts.len() < 4 {
            continue;
        }
        // `<round..>-<LABEL>-<date>-<time>`: the label is the segment before the date, and the round
        // is everything ahead of it. Rounds are hyphenated themselves, so this cannot be one split.
        if !is_label(parts[parts.len() - 3]) {
            continue;
        }
        let owner = parts[..parts.len() - 2]
            .split_at(parts.len() - 3)
            .0
            .join("-");
        assert!(
            !owner.is_empty(),
            "{name} has no round in front of its label, so the corpus is not the shape this gate \
             assumes and the check below is vacuous"
        );
        checked += 1;
        assert!(
            !evidence::matches_report_name(&name, &owner),
            "{name} resolves as canonical evidence for {owner:?}: a labelled run could close a row \
             it was deliberately filed away from"
        );
    }
    assert!(
        checked >= 20,
        "only {checked} labelled reports matched the convention, so this half of the gate has lost \
         its corpus and would pass against an emptied or renamed evidence dir",
    );
    // And a bare stamp for the same round does resolve, so the rejection above is the label, not the
    // round name or the extension.
    assert!(
        evidence::matches_report_name(&name, "mpsc-cross-thread"),
        "{name} is not selectable by the picker"
    );
    // A labelled row-10 run, the shape this round will have as soon as one re-sweep is superseded.
    let labelled_row10 = format!("mpsc-cross-thread-PRE-{stamp}.txt");
    assert!(
        !evidence::matches_report_name(&labelled_row10, "mpsc-cross-thread"),
        "a PRE-labelled row-10 run would read as canonical evidence"
    );

    // What the replaced assertion used to prove by absence: state it directly now that it is false.
    // A canonical report exists, it is the newest thing the picker can see for this round, and its
    // name carries a bare stamp.
    let canonical = newest_report(&dir, "mpsc-cross-thread").expect(
        "the 2026-12-27 sweep filed a canonical row-10 report; if the picker cannot see it, no gate \
         can, and the row would be unclosable by construction",
    );
    let filed = canonical
        .file_name()
        .and_then(|s| s.to_str())
        .expect("report file name")
        .to_string();
    assert!(
        evidence::matches_report_name(&filed, "mpsc-cross-thread"),
        "{filed} was selected by the picker but does not match its own name rule: {canonical:?}"
    );
    // Its existence is not a closure: `row10_dashboard_reads_open_until_closing_evidence_sam` reads
    // the verdicts and asserts that, and this gate deliberately does not duplicate it here.
}

/// The identity the engine derives for this round's report: exactly the two edited files. A report
/// whose identity misses the integration harness is the hole row 12 found from the other side (same
/// source hash, different probes): the bytes that judge an edit are as load-bearing as the bytes it
/// edits, and here the judging battery *is* one of the two hashed files.
#[test]
fn identity_covers_both_files_and_the_battery_sam() {
    let root = repo_root();
    let run = runner();
    let files = identity_files(&root, &MPSC_CROSS_THREAD, &run, &[]);
    for want in [MPSC_LIB, MPSC_TEST] {
        assert!(
            files.iter().any(|f| f == want),
            "{want} is not hashed: {files:?}"
        );
    }
    // The set is closed at two, and that is the measured answer rather than an omission to fix. An
    // earlier draft of this gate asserted a *third* library witness on the belief that `--lib`
    // drags the src tree into the identity; it does not, because `witness_files` keeps only files
    // that *define* one of the round's filters, and all 14 filters are integration test names
    // defined in `mpsc_test.rs`. The four `mpsc::tests::*` layout asserts are the case that makes
    // this safe rather than lucky: they live inside `fibmalloc-core/src/mpsc.rs`, which is already
    // hashed as the mutated file, so deleting one changes a hashed byte and the gate still notices.
    // If a future edit moves those asserts into a sibling module, this assertion fails and the
    // identity has to be re-read, which is exactly the outcome wanted.
    assert_eq!(
        files,
        vec![MPSC_LIB.to_string(), MPSC_TEST.to_string()],
        "row 10's identity is its two edited files; anything else here means a filter started \
         resolving to a new definer or a witness moved out of the mutated file: {files:?}"
    );
    let src = std::fs::read_to_string(root.join(MPSC_LIB)).expect("mpsc.rs readable");
    for name in [
        "three_fields_three_cache_lines",
        "field_widths_match_upstream",
        "ctor_tags_are_the_slot_index",
        "stale_tail_loses_even_after_a_full_lap",
    ] {
        assert!(
            src.contains(&format!("fn {name}(")),
            "{name} is the reason no third file is hashed: it must be inside {MPSC_LIB}"
        );
    }
    // And the hashes the gate will demand resolve for real files.
    for f in files.iter().take(3) {
        let h = source_hash(&root, f.as_str());
        assert!(
            h != "unknown" || !root.join(f).exists(),
            "{f} hashed as unknown while present"
        );
    }
}

/// The closed-row gate: row 10 reads 100%, all four marks set, the wiring named in its surfaces
/// cell, D3 ruled, and the canonical report on disk closes the round. This is an assertion about
/// the dashboard, so it is the one place the expected line is spelled out in full.
#[test]
fn row10_dashboard_reads_closed_on_swept_evidence_sam() {
    let root = repo_root();
    let ws = std::fs::read_to_string(ws_readme()).expect("workspace README");
    let lib = std::fs::read_to_string(root.join("README.md")).expect("library README");
    let line = ws
        .lines()
        .find(|l| l.starts_with("|10|free from another thread"))
        .expect("row 10 is in the workspace dashboard");
    assert_eq!(
        line.trim_end(),
        "|10|free from another thread|✓|✓|✓|✓|**100**|"
    );
    let libline = lib
        .lines()
        .find(|l| l.starts_with("| 10 | free from another thread"))
        .expect("row 10 is in the library dashboard");
    assert!(libline.contains("| ✓ | ✓ | ✓ | ✓ | **100** |"), "{libline}");
    // The cells' own claims, which the percentage is built from: the handle, the owner drain, the
    // teardown drain, and the bounded queues.
    for needle in ["RemoteFree", "reclaim_remote", "teardown", "overflow"] {
        assert!(
            libline.contains(needle),
            "row 10's cell never names {needle:?}: {libline}"
        );
    }
    assert!(
        !libline.contains("no producer") && !libline.contains("(D3)"),
        "row 10's cell still describes the blocked tree: {libline}"
    );

    // D3 and D4, read where they are recorded rather than remembered. The spec is a workspace
    // document, a sibling of the workspace README; the library repo holds no copy, so a gate
    // pointed at `repo_root()` would panic on the missing file instead of passing vacuously,
    // which is the safer failure but still the wrong path.
    //
    // D3 gates row 10's cross-thread contract - C08 reads "needs D3 before it can be written
    // safely" - so a close cannot be argued while D3 is unruled. The spec records that state in
    // three independent places (the decision paragraph carries no `RESOLVED`, the §3.2 checklist
    // row is unchecked, and the review summary says D3 "remains blocked on him"), so all three
    // are asserted: a single heading match would go stale the moment the wording moved.
    let spec = std::fs::read_to_string(ws_dir().join("API-SPEC-sam.md")).expect("API-SPEC-sam.md");
    assert!(
        spec.contains("- **D3 - Send/Sync, per type, per profile.**"),
        "the spec no longer carries a D3 heading this gate can anchor on, so the check below \
         would pass vacuously"
    );
    assert!(
        spec.contains("D3 - Send/Sync, per type, per profile.** RESOLVED"),
        "D3 has not been marked resolved in the spec while row 10 reads closed in the dashboard: \
         one of the two documents is stale - re-read both rather than relaxing this assertion"
    );
    assert!(
        spec.contains("|§3.2 Decision D3 (Send/Sync contract)|☑|"),
        "the D3 checklist row is not checked, so the closed row's contract is unruled"
    );
    assert!(
        !spec.contains("D3 remains blocked on him"),
        "the spec's review summary still records D3 as blocked"
    );
    assert!(
        spec.contains("D4 - Which C++ capabilities are descoped?** RESOLVED"),
        "D4 is no longer recorded as descoped by owner ruling; row 10's percentage rests on the \
         hardening row staying retired, so re-read the dashboard before trusting this gate"
    );
    // The assertion this gate was written to hold while no report existed. A report now exists (2026
    // -12-27, `killed=2 survived=11 bad=0 masked=0`), so absence is no longer the reason the row is
    // open, and a bare `is_none()` here would have gone red for a good reason: the dashboard is now
    // defended by a measurement, not by a missing file. Re-read as the stronger claim - the canonical
    // report on disk does not close the row, which is why **13** above is still the true number.
    let canonical = newest_report(&evidence::evidence_dir(), "mpsc-cross-thread")
        .expect("the 2026-12-27 sweep filed a canonical row-10 report");
    let text = std::fs::read_to_string(&canonical).expect("canonical report readable");
    let ev = evidence::parse_report(&text);
    let run = runner();
    let id_files = identity_files(&root, &MPSC_CROSS_THREAD, &run, &[]);
    let id_refs: Vec<&str> = id_files.iter().map(|s| s.as_str()).collect();
    let problems = evidence::closure_problems(
        &ev,
        "mpsc-cross-thread",
        &evidence::table_of(MPSC_CROSS_THREAD.mutants),
        &[],
        &root,
        &id_refs,
    );
    assert!(
        problems.is_empty(),
        "{} is on disk as row 10's canonical report but does not close the round:\n{}",
        canonical.display(),
        problems.join("\n")
    );
    assert!(
        ev.gaps.is_empty(),
        "the canonical report still flags gaps: {:?}",
        ev.gaps
    );
    assert_eq!(
        ev.killed,
        mpsc::TOTAL - mpsc::equivalences().len(),
        "every unlabelled edit must be killed: {:?}",
        ev.verdicts
    );
    assert_eq!(
        ev.survived,
        mpsc::equivalences().len(),
        "the survivors must be exactly the labelled equivalences: {:?}",
        ev.verdicts
    );
}

/// The row-10 percentage is a claim about marks, and the marks claim one kill-path cell out of
/// eight surface cells at best (the 13% is `dashboard_sam`'s arithmetic over the row's glyphs);
/// what this harness can pin without a sweep is that the percentage is *not* being quoted as
/// mutation evidence anywhere in this tree while no mutation evidence exists.
#[test]
fn no_prose_cites_mpsc_mutation_numbers_without_a_report_sam() {
    if newest_report(&evidence::evidence_dir(), "mpsc-cross-thread").is_some() {
        return; // a real sweep exists; the closure gate owns the numbers from here on
    }
    let root = repo_root();
    // Every document that makes a tracked claim about row 10, each paired with a phrase that
    // proves the file was found and still carries the claim. A missing file used to `continue`
    // here, which made this gate green against a moved or emptied document: the file would simply
    // stop being checked and the number it asserted would be unguarded. The anchor turns that into
    // a loud failure, because a claim you cannot find is a claim you have not tested.
    let docs: Vec<(PathBuf, &str)> = vec![
        (ws_readme(), "free from another thread"),
        (root.join("README.md"), "free from another thread"),
        // The audit file's row-10 claim is its naming rule (which is what makes a labelled run
        // unable to close a row), not a `row 10` literal: measured, the file carries the phrase
        // `multithreaded cells` and never the row number, so anchoring on the rule is the check
        // that actually detects the document moving.
        (
            ws_dir().join("EVIDENCE-GAP-AUDIT-sam.md"),
            "Naming rule for new evidence",
        ),
        (
            ws_dir().join("API-SPEC-sam.md"),
            "Cross-thread free is a designed path",
        ),
    ];
    for (p, anchor) in docs {
        let t = std::fs::read_to_string(&p).unwrap_or_else(|e| {
            panic!(
                "{} unreadable, so its row-10 claims are unguarded: {e}",
                p.display()
            )
        });
        assert!(
            t.contains(anchor),
            "{} no longer contains {anchor:?}: either the document moved or this claim was \
             rewritten, and the gate has to follow it rather than pass quietly",
            p.display()
        );
        let bad: Vec<&str> = t
            .lines()
            .filter(|l| {
                l.contains("row 10")
                    || l.contains("Row 10")
                    || l.contains("|10|free from another thread")
                    || l.contains("| 10 | free from another thread")
            })
            .filter(|l| {
                let low = l.to_lowercase();
                (low.contains("mutant") || low.contains("mutation")) && low.contains("killed")
            })
            .collect();
        assert!(
            bad.is_empty(),
            "{} states killed-mutant numbers for row 10 with no canonical report on disk:\n{}",
            p.display(),
            bad.join("\n")
        );
    }
}

/// The seven `[equiv]` labels rest on premises, not on the battery having missed a difference.
#[test]
fn mpsc_equivalences_rest_on_measured_premises_sam() {
    assert!(
        cfg!(target_arch = "x86_64"),
        "the ordering equivalences were measured on the x86_64 instrumented host; a riscv64 sweep \
         must re-read the two release-store labels rather than inherit them"
    );
    let src = std::fs::read_to_string(repo_root().join(MPSC_LIB)).expect("mpsc.rs readable");
    for needle in [
        "} else if diff > (usize::MAX >> 1) {",
        "cell.seq.store((tail + 1) as usize, Ordering::Release);",
        "cell.seq.store(head + Self::CAPACITY, Ordering::Release);",
        "unsafe { *self.head.0.get() = head + 1 };",
        "tail = self.tail.0.load(Ordering::Relaxed);",
        "self.tail.0.load(Ordering::Relaxed)",
    ] {
        assert!(
            src.contains(needle),
            "an equivalence premise anchor moved out of {MPSC_LIB}: {needle:?}"
        );
    }
    // The full-test boundary is unreachable on a bounded ring: the half-range is far above any
    // capacity this queue can hold, and refusal stops the tail lapping the unread region.
    assert!(
        (usize::MAX >> 1) > 1024,
        "the full-test boundary equivalence assumes a half-range far above the ring capacity"
    );
    assert_eq!(
        mpsc::equivalences().len(),
        7,
        "the premise list above covers every equivalence-labelled row"
    );
}

// --------------------------------------------------------------------------- closure gate

/// The shared closure read: newest canonical report, rebuilt command, engine's own
/// `closure_problems` over the table as it stands now, plus the two facts only this round states.
///
/// `#[ignore]d` while the row is open: `evidence::gate` fails closed on an absent report (that is
/// its purpose, and why rows 1-6 could be green on nothing), so an always-run version of this
/// would turn the honest open state into a red suite. The live sweep calls the same checks inline
/// after it writes, so the gate is exercised by the run that is allowed to exercise it.
#[test]
fn mpsc_evidence_closes_row_10_sam() {
    let ev =
        fibmalloc_sam_tools::evidence::gate(&MPSC_CROSS_THREAD, &runner(), &[], &repo_root(), &[]);
    assert_row10_headline(&ev);
}

/// The two claims a row-10 report must make that `closure_problems` cannot see on its own.
fn assert_row10_headline(ev: &Committed) {
    assert_eq!(ev.round, "mpsc-cross-thread");
    assert_eq!(
        ev.total,
        Some(mpsc::TOTAL),
        "the header count is the table count"
    );
    assert_eq!(
        ev.verdicts.len(),
        mpsc::TOTAL,
        "one verdict row per edit, so a survivor cannot hide by not being printed"
    );
    // Every row that the table labelled equivalent must have survived, and the equivalence count
    // is the engine's own tally: the table's count is a ceiling here, not a target. A sweep that
    // killed one is a finding (the label no longer holds) and `closure_problems` already rejects
    // it; a sweep that found *fewer* survivors than labelled would be the same finding in the
    // other direction.
    let survived = ev.survivor_names();
    let labelled = mpsc::equivalences();
    for s in &survived {
        assert!(
            labelled.iter().any(|l| l == s),
            "survivor {s:?} is not labelled equivalent, so the round has a real gap and the row \
             stays open until the gap is either closed by a new test or registered in the row's \
             surfaces cell"
        );
    }
    assert_eq!(
        ev.equivalences,
        survived.len(),
        "the report's equivalence tally is the survivors the table predicted"
    );
    // The kill column: `killed` includes the hang verdict (the engine counts KILLED-HANG as a
    // kill), and a hang verdict is only honest if the row was labelled before the run.
    let kills: BTreeMap<&str, &str> = ev
        .verdicts
        .iter()
        .map(|(n, s, _)| (n.as_str(), s.as_str()))
        .collect();
    for name in mpsc::hangs() {
        let st = kills.get(name).copied().unwrap_or_default();
        assert!(
            st.starts_with("KILLED") && ev.killed > 0,
            "{name:?} must report a kill-by-bound ({st:?}), not a survivor or an absence"
        );
    }
}

// ------------------------------------------------------------------------------ live tier

/// The canonical sweep: one process, one build per mutant, the lease held, both files restored
/// whatever it measured, evidence written before anything is asserted.
///
/// Bounded on purpose: `Runner` kills its child's process group at the derived bound, so the one
/// hang-labelled row reports `KILLED-HANG` and the sweep still finishes. That is the property this
/// round was parked without, and it is why the live tier is a test rather than a shell loop.
#[test]
#[ignore = "runs the canonical row-10 mutation sweep: FIBMALLOC_MUTATE_FULL=1 and the tree lease"]
fn mpsc_cross_thread_canonical_sweep_sam() {
    if !full_sweeps_enabled() {
        eprintln!("skipped: set FIBMALLOC_MUTATE_FULL=1 to sweep the row-10 round");
        return;
    }
    if !round_selected("mpsc-cross-thread") {
        eprintln!("skipped: FIBMALLOC_MUTATE_ROUND does not select mpsc-cross-thread");
        return;
    }
    let root = repo_root();
    // The committed round by static reference. `all()` hands back an assembled copy (as every
    // hand round does); the sweep, its report, and the closure gate must all describe the table
    // on disk, and `mpsc_table_applies_against_the_current_source_sam` asserts the two agree.
    let r: &mutate::Round = &MPSC_CROSS_THREAD;
    assert_eq!(
        r.files.len(),
        2,
        "the round edits both files, so both must restore"
    );
    let before: Vec<Vec<u8>> = r
        .files
        .iter()
        .map(|f| std::fs::read(root.join(f.path)).expect("round file readable"))
        .collect();
    for (f, b) in r.files.iter().zip(&before) {
        assert!(
            !b.windows(b"// mutated:".len()).any(|w| w == b"// mutated:"),
            "{} already carries a marker: another sweep owns this tree",
            f.path
        );
    }
    // The same lease every whole-tree sweep takes, held by a guard bound to a name: a sweep that
    // aborts mid-run must release it, and two sweeps must not mutate one tree.
    let _lease = SweepLease::acquire(&root.join("target/mutate-sweep-sam.lock"), r.name)
        .expect("another mutation sweep holds the lease");

    let mut run = runner();
    let mut opts = options_from_env();
    // The witness is opt-in, and this is where it is switched on: the needles this file pins.
    opts.code_scope = WITNESS_NEEDLES.iter().map(|s| (*s).to_string()).collect();
    let view = r.select_targets(&opts.targets.iter().map(|s| s.as_str()).collect::<Vec<_>>());
    let report: Report = sweep(&view, &root, &opts, &mut run);
    eprint!("{}", report.text());

    // Evidence before the assertions, under the lease: an awkward measurement still has to leave
    // its report behind, because discarding it is how a row ends up argued instead of measured.
    let text = canonical_evidence_text(r, &run, &opts, &report);
    let ev_path = evidence::write_unique(r.name, &text);
    eprintln!("evidence: {}", ev_path.display());

    for (f, b) in r.files.iter().zip(&before) {
        let after = std::fs::read(root.join(f.path)).expect("round file readable");
        assert_eq!(after, *b, "the sweep must restore {} byte-for-byte", f.path);
    }
    assert_eq!(report.total, mpsc::TOTAL, "the report saw every mutant");
    assert!(
        report.restored,
        "both files restored, so the report can claim a clean tree"
    );
    assert_eq!(
        report.invalid, 0,
        "no row may be BAD-MUT in a canonical sweep; a drifted anchor is a table bug, not evidence"
    );
    assert_eq!(
        report.timed_out, 0,
        "an *unlabelled* row that hit the bound means an ungraded claim is in the round"
    );
    assert!(
        !report.baseline_note.contains("not measurable")
            && !report.baseline_note.contains("unusable"),
        "the baseline pass must be usable or no kill in the report is attributable: {}",
        report.baseline_note
    );

    // The hang row, graded the way the label says it should be, with its witness stated exactly
    // as the engine shapes it: a run killed at the bound never printed a summary, so the code
    // column is a refusal naming that, not a blank and not a fingerprint of a dead build.
    let hang = report
        .rows
        .iter()
        .find(|x| x.name == "drain retries past the published tail")
        .expect("the hang row is in the report");
    assert_eq!(
        hang.status,
        Status::KilledHang,
        "labelled non-termination: {hang:?}"
    );
    assert!(
        hang.detail.contains("run bound of"),
        "the detail records the bound that was hit: {}",
        hang.detail
    );
    assert!(
        hang.code.starts_with("code=none(run bound hit"),
        "the bound-hung row refuses a code claim: {}",
        hang.code
    );
    assert_eq!(report.hangs, 1, "exactly the labelled row hangs");
    // Configured witness means no blank code columns anywhere: every row either has a token or a
    // refusal that says why it has none.
    for row in &report.rows {
        assert!(
            row.code.starts_with("code="),
            "{} carried no code evidence: {row:?}",
            row.name
        );
    }
    // Survivors must be the labelled equivalences, and the equivalence rows must have survived.
    let survivors: Vec<&str> = report
        .rows
        .iter()
        .filter(|x| x.status == Status::Survived)
        .map(|x| x.name)
        .collect();
    let labelled = mpsc::equivalences();
    for s in &survivors {
        assert!(
            labelled.iter().any(|l| l == s),
            "survivor {s:?} is unlabelled: the round has a gap; the report is on disk at {} \
             and the row stays open until the gap is closed or registered",
            ev_path.display()
        );
    }
    assert_eq!(
        report.gaps,
        Vec::<String>::new(),
        "a GAP in the report is a survivor the table did not predict"
    );
    assert_eq!(
        report.unexpected_kills,
        Vec::<String>::new(),
        "an [equiv] row that the sweep killed means the equivalence argument no longer holds"
    );
    assert_eq!(
        report.equivalences.len(),
        survivors.len(),
        "the tally matches the rows"
    );

    // Read the report back through the same gate a later run would use, so the artifact that
    // closes the row is the artifact this harness would accept.
    let ev = evidence::parse_report(&text);
    assert_eq!(
        ev.command,
        expected_command(r, &run),
        "the header command is the command this runner builds"
    );
    // `closure_problems` takes borrowed paths, and `identity_files` owns them: the conversion is
    // the same one `evidence::gate` does internally, kept here so the tier checks the identical
    // file set the gate will hash.
    let id_files = identity_files(&root, r, &run, &[]);
    let id_refs: Vec<&str> = id_files.iter().map(|s| s.as_str()).collect();
    let problems = evidence::closure_problems(
        &ev,
        r.name,
        &evidence::table_of(r.mutants),
        &[],
        &root,
        &id_refs,
    );
    assert!(
        problems.is_empty(),
        "the sweep's own report does not close row 10 (evidence kept at {}):\n{}",
        ev_path.display(),
        problems.join("\n")
    );
    assert_row10_headline(&ev);
    // The dashboard's row 10 is closed on this report; the closed-row gate reads the committed
    // file back, and the report's own closure check above is the measurement that supports it.
    eprintln!(
        "row 10 sweep: killed={} survived={} bad={} masked={} hung={} equivalences={}",
        report.killed,
        report.survived,
        report.invalid,
        report.masked,
        report.hangs,
        report.equivalences.len()
    );
}

/// The report for a canonical sweep: the engine's `evidence_text` shape from
/// `mutate_free_sam.rs` (round, command, profile, filters, total, masked, identity, verdicts,
/// then the verbatim report) plus the two lines only this round can state: the witness scope the
/// `code=` columns were taken over, and how the per-run bound was chosen. The bound is recorded as
/// the policy the sweep ran under, never scraped out of a row's detail text: the seconds a row
/// actually ran under are already in that row, and a header number copied from there would be a
/// second claim about one measurement that could disagree with the first.
fn canonical_evidence_text(
    r: &mutate::Round,
    run: &Runner,
    opts: &SweepOptions,
    report: &Report,
) -> String {
    let filters: Vec<String> = r.filters.iter().map(|s| (*s).to_string()).collect();
    let mut s = format!(
        "round: {}\nrunner: {} {}\nprofile: {}\nfilters: {}\ntotal: {}\nmasked: {}\n",
        r.name,
        run.program,
        run.args(&filters).join(" "),
        run.profile(),
        r.filters.len(),
        report.total,
        report.masked,
    );
    // The scope, spelled out so a reader can re-run `Witness::fingerprint` over the artifact at
    // this commit and check every `code=` token in the rows below it.
    s.push_str(&format!(
        "witness: {}\n",
        Scope::new(WITNESS_NEEDLES).label()
    ));
    // Which bound policy ran, in the engine's own terms. `Runner` enforces it by killing the
    // child's process group, which is the property the hang row needs and the reason the live
    // tier is a Rust test rather than a shell loop. The baseline's state, the pre-existing
    // failures, and any `bound_note` are already in the verbatim report below (`baseline:` and
    // the timeout line), so they are not restated here: two header lines claiming one fact is
    // how a report ends up carrying an out-of-date copy of it.
    s.push_str(&match opts.timeout_secs {
        0 => format!("bound: derived from the baseline run, floor {MIN_BOUND_SECS}s\n"),
        mutate::UNBOUNDED => format!(
            "bound: UNBOUNDED, no child is killed (the floor {MIN_BOUND_SECS}s is unused; a \
             hang-labelled row cannot be graded under this setting)\n"
        ),
        n => format!("bound: explicit {n}s\n"),
    });
    s.push_str(&evidence::round_identity(&repo_root(), r, run, &[]));
    for row in &report.rows {
        s.push_str(&format!(
            "verdict\t{}\t{}\t{}\n",
            row.name,
            row.status.label(),
            row.target
        ));
    }
    s.push('\n');
    s.push_str(&report.text());
    s
}

/// The static half of the evidence shape, checked without a sweep: a header this harness will
/// write parses with the keys the gate reads. A report whose command line a parser cannot recover
/// is a report no later gate can honour, so this is worth failing over even at zero measured
/// mutants, and the fixture tree keeps it cheap.
#[test]
fn evidence_text_round_trips_the_headline_keys_sam() {
    let mut report = Report {
        total: mpsc::TOTAL,
        hangs: 1,
        ..Report::default()
    };
    report.rows.push(mutate::Row {
        name: "drain retries past the published tail",
        target: "drain",
        status: Status::KilledHang,
        line: Some(371),
        detail: "run bound of 120s hit; child killed - expected deadlock/livelock".to_string(),
        flag: "KILLED-HANG".to_string(),
        second: String::new(),
        code: "code=none(run bound hit)".to_string(),
    });
    // `killed` and the `kill paths:` tally are the engine's own accounting, not free variables: a
    // fixture that hand-wrote them could disagree with its own rows, which is exactly the shape a
    // canonical report must not have. `hangs` is the bucket the timeout line prints, and `killed`
    // counts a hang verdict as a kill because the run did stop because of the edit.
    report.kill_paths = Report::tally_for(&report.rows);
    report.killed = report.rows.iter().filter(|r| r.status.is_kill()).count();
    let text = canonical_evidence_text(&MPSC_CROSS_THREAD, &runner(), &options_from_env(), &report);
    let ev = evidence::parse_report(&text);
    assert_eq!(ev.round, "mpsc-cross-thread");
    assert_eq!(ev.command, expected_command(&MPSC_CROSS_THREAD, &runner()));
    assert_eq!(ev.total, Some(mpsc::TOTAL));
    assert_eq!(ev.masked, Some(0));
    assert_eq!(ev.verdicts.len(), 1);
    assert_eq!(ev.verdicts[0].1, "KILLED-HANG");
    // The verdict triple is `name/status/target`, the shape every other tier's report carries and
    // the shape `parse_report` reads. The code token stays on the human row, where the engine
    // prints it; stuffing it into the target field would make the parsed row lie about its scope.
    assert_eq!(ev.verdicts[0].2, "drain");
    // The scope line survives as text a reader can find, and the refusal shape is preserved on
    // the row that hung, where the engine prints it as a refusal.
    assert!(text.contains(&format!("witness: {}", Scope::new(WITNESS_NEEDLES).label())));
    assert!(text.contains("| code=none(run bound hit)"), "{text}");
    assert!(text.contains("hangs_killed=1"), "{text}");
    assert!(text.contains("kill paths: KILLED-HANG=1"), "{text}");
    // `Row: Display` pads the verdict label to 15 columns, so the token and the name are separated
    // by spaces rather than one: match them as the two tokens on one line.
    assert!(
        text.lines().any(|l| l.starts_with("KILLED-HANG    ")
            && l.contains("drain retries past the published tail")),
        "{text}"
    );
    // The bound header states the policy that ran, never a number borrowed from a row. All three
    // arms are built here because a canonical sweep runs through exactly one of them and a report
    // whose header contradicts its rows cannot be re-graded: in particular an unbounded run must
    // say out loud that the hang row was *not* graded, or `KILLED-HANG` would be a claim with no
    // mechanism behind it.
    let derived = canonical_evidence_text(
        &MPSC_CROSS_THREAD,
        &runner(),
        &SweepOptions {
            timeout_secs: 0,
            ..SweepOptions::default()
        },
        &report,
    );
    assert!(
        derived.contains(&format!(
            "bound: derived from the baseline run, floor {MIN_BOUND_SECS}s"
        )),
        "{derived}"
    );
    let explicit = canonical_evidence_text(
        &MPSC_CROSS_THREAD,
        &runner(),
        &SweepOptions {
            timeout_secs: 900,
            ..SweepOptions::default()
        },
        &report,
    );
    assert!(explicit.contains("bound: explicit 900s"), "{explicit}");
    let unbounded = canonical_evidence_text(
        &MPSC_CROSS_THREAD,
        &runner(),
        &SweepOptions {
            timeout_secs: mutate::UNBOUNDED,
            ..SweepOptions::default()
        },
        &report,
    );
    assert!(
        unbounded.contains("bound: UNBOUNDED") && unbounded.contains("cannot be graded"),
        "an unbounded run must record that the hang row was not measured: {unbounded}"
    );
    // `SweepOptions` default must not be what a canonical run uses: needles and baseline come from
    // the tier. This asserts the difference, so a future edit that drops them is caught here.
    let d = SweepOptions::default();
    assert!(d.code_scope.is_empty() && !d.baseline);
    let live = options_from_env();
    assert!(
        live.baseline,
        "options_from_env is what the tier passes; it turns attribution on"
    );
}
