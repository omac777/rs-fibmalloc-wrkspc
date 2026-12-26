//! Mutation battery: the hand-authored row 6 ALIGN rounds, over the facade alignment machinery and the ABI
//! aligned entry points.
//!
//! Same two-tier split as `mutate_zeroed_sam.rs`. Everything except the `*_full_sweep_sam` tests reads files and
//! runs no `cargo`, so it belongs in an ordinary test run. The static tier carries the weight here for the reason
//! the engine already got wrong elsewhere: an anchor that matches nothing does not fail, it reports "0 mutants
//! applicable", which reads as a clean sweep and measures nothing. `dry_run` turns that into a hard failure, and
//! `align_anchors_are_unique_within_scope_sam` catches an anchor that still exists but has drifted out of the
//! function it was meant to edit.
//!
//! Five rounds. Three of them (`align_facade`, `align_scenario`, `align_matrix`) sweep the same ten facade edits
//! against three different batteries, one sweeps them again against the C entry points in a child process, and one
//! sweeps the eleven ABI entry-point edits against that same child. The split is deliberate: an earlier draft put
//! the facade and ABI edits in one round, and a survivor there would not say which crate missed it. Two rounds
//! with one file each keeps every row attributable, and the ABI crate has no test harness of its own and cannot
//! have one (building its source as a test binary would define strong `malloc`/`free` in the process running the
//! suite), so the preloaded child is its only oracle.

use fibmalloc_sam_tools::mutate;
use fibmalloc_sam_tools::mutate_rounds_align as align;

use mutate::{
    Mutant, Report, Status, apply_mutant, dry_run, full_sweeps_enabled, options_from_env,
    repo_root, round_selected, sweep,
};

/// The always-run tier, for all four rounds: scopes resolve against the current sources, every anchor applies,
/// and each round stays honest about its size.
#[test]
fn align_rounds_resolve_against_the_current_source_sam() {
    let root = repo_root();
    let paths: Vec<std::path::PathBuf> = align::all()
        .iter()
        .flat_map(|r| r.files.iter().map(|f| root.join(f.path)))
        .collect();
    let before: Vec<Vec<u8>> = paths
        .iter()
        .map(|p| std::fs::read(p).expect("round file readable"))
        .collect();

    for r in align::all() {
        for t in r.targets {
            assert!(
                t.sig.contains("fn "),
                "round {} scope {:?} is not signature-shaped: {:?}",
                r.name,
                t.key,
                t.sig
            );
        }
        assert!(
            !r.filters.is_empty(),
            "round {} has no test filter, so a sweep would run the whole suite per mutant",
            r.name
        );

        let view = r.select_targets(&[]);
        assert_eq!(
            view.mutants.len(),
            r.mutants.len(),
            "round {}: selecting all scopes must keep every mutant",
            r.name
        );

        let rep = dry_run(&view, &root)
            .unwrap_or_else(|e| panic!("round {} dry run failed: {e}", r.name));
        assert_eq!(
            rep.total,
            r.mutants.len(),
            "round {}: the dry run saw a different number of mutants than the table",
            r.name
        );
        assert_eq!(
            rep.invalid,
            0,
            "round {}: {} mutant(s) are not applicable against the current source (an edit to the target moved \
             an anchor):\n{}",
            r.name,
            rep.invalid,
            rep.rows
                .iter()
                .filter(|row| row.status == Status::Invalid)
                .map(|row| format!("  {:?} (scope {:?}): {}", row.name, row.target, row.detail))
                .collect::<Vec<_>>()
                .join("\n")
        );
        assert_eq!(
            rep.survived,
            r.mutants.len(),
            "round {}: every applicable mutant is reported before a run",
            r.name
        );
        assert!(rep.restored, "a dry run must write nothing");
    }

    for (p, b) in paths.iter().zip(&before) {
        assert_eq!(
            std::fs::read(p).unwrap(),
            *b,
            "the battery must leave {} byte-identical",
            p.display()
        );
    }
}

/// TOTAL has to track the tables, and the round must not claim an equivalence it has not proven. Every unlabelled
/// mutant is expected to be killable by a witness that exists; a survivor is a gap and the sweep says so.
#[test]
fn align_expectations_are_recorded_and_stated_sam() {
    assert_eq!(
        align::TOTAL,
        51,
        "ten facade shift edits swept against four batteries (facade unit, level-0 scenario, level-1 matrix, and \
         the child-process route), plus eleven ABI entry-point edits swept once through the route"
    );
    assert_eq!(
        align::TOTAL,
        align::all().iter().map(|r| r.mutants.len()).sum::<usize>(),
        "TOTAL must track the tables across every round"
    );

    // One measured equivalence (the redundant power-of-two guard) and one honest compile case, each only in the
    // table that actually carries it, and nothing else may dodge the runtime buckets.
    let mut equiv_total = 0;
    let mut compile_total = 0;
    for r in align::all() {
        equiv_total += Mutant::count_equiv(r.mutants);
        compile_total += Mutant::count_compile(r.mutants);
    }
    assert_eq!(
        equiv_total, 1,
        "the single `equiv`-labelled guard (power-of-two rule dropped) lives in the ABI entry table, which exactly \
         one round sweeps"
    );
    assert_eq!(
        compile_total, 4,
        "the single `compile`-labelled edit (grant overflows instead of refusing) rides the shift table, which four \
         rounds sweep (facade, scenario, matrix, route)"
    );
    assert_eq!(
        Mutant::count_equiv(align::ALIGN_SHIFT_MUTANTS),
        0,
        "no facade edit is claimed equivalent; every one of them is predicted killed by a named witness"
    );
    for r in align::all() {
        let equiv: Vec<&str> = r
            .mutants
            .iter()
            .filter(|m| m.labels.equiv)
            .map(|m| m.name)
            .collect();
        for name in &equiv {
            assert!(
                *name == "power-of-two rule dropped",
                "round {} labels {name:?} equiv; only the measured redundancy may",
                r.name
            );
        }
        for m in r.mutants {
            if m.labels.equiv || m.labels.compile {
                continue;
            }
            // Everything else is predicted KILLED by a named witness, so the round must give the sweep a way to
            // run at all: a non-empty filter and a runtime classifier.
            assert!(!r.filters.is_empty(), "round {} gives no oracle", r.name);
        }
    }

    // The two measured equivalences that are notes rather than mutants still have to be on record, or the gap they
    // close looks like an oversight.
    assert_eq!(
        align::ALIGN_EQUIV_NOTES.len(),
        2,
        "header_of's lower bound and aligned_alloc's power-of-two guard are both recorded as measured equivalences"
    );
    assert!(
        align::ALIGN_EQUIV_NOTES
            .iter()
            .any(|n| n.contains("header_of")),
        "the header_of defense-in-depth equivalence must be written down"
    );
    assert!(
        align::ALIGN_EQUIV_NOTES
            .iter()
            .any(|n| n.contains("from_size_align") || n.contains("power")),
        "the redundant power-of-two guard equivalence must be written down"
    );
}

/// Mutant names are unique within a round. Across rounds the shift table repeats on purpose (four batteries), but
/// no round may hold the same name twice, and the only cross-round repetition is the deliberate shift-table reuse.
#[test]
fn align_mutant_names_are_unique_sam() {
    for r in align::all() {
        let names: Vec<&str> = r.mutants.iter().map(|m| m.name).collect();
        let uniq: std::collections::BTreeSet<&str> = names.iter().copied().collect();
        assert_eq!(
            uniq.len(),
            names.len(),
            "round {} has a duplicate mutant name, so a sweep row could not be attributed to one edit",
            r.name
        );
    }

    // The shared table is the shift edits, which the route and the three facade batteries all re-sweep. The ABI
    // entry edits appear only in the route.
    let shared: std::collections::BTreeSet<&str> =
        align::ALIGN_SHIFT_MUTANTS.iter().map(|m| m.name).collect();
    let mut counts: std::collections::BTreeMap<&str, usize> = Default::default();
    for r in align::all() {
        for m in r.mutants {
            *counts.entry(m.name).or_default() += 1;
        }
    }
    let repeated: Vec<&str> = counts
        .iter()
        .filter(|(_, n)| **n > 1)
        .map(|(k, _)| *k)
        .collect();
    let unexpected: Vec<&str> = repeated
        .iter()
        .copied()
        .filter(|n| !shared.contains(n))
        .collect();
    assert!(
        unexpected.is_empty(),
        "only the shift table may repeat across rounds; unexpected duplicates: {unexpected:?}"
    );
    assert_eq!(
        repeated.len(),
        shared.len(),
        "every shift edit is expected to ride more than one battery; got {} of {}",
        repeated.len(),
        shared.len()
    );
    // And only the ABI round reaches the entry edits, so each appears exactly once.
    for m in align::ALIGN_ENTRY_MUTANTS {
        assert_eq!(
            counts[m.name], 1,
            "ABI entry edit {:?} must appear in exactly one round, since only ALIGN_ABI links the crate",
            m.name
        );
    }
    for m in align::ALIGN_SHIFT_MUTANTS {
        assert_eq!(
            counts[m.name], 4,
            "facade shift edit {:?} must ride all four facade-edit batteries",
            m.name
        );
    }
}

/// Each `old` must occur exactly once *inside its scope*. Whole-file uniqueness is not required and is false here:
/// `set_errno(ENOMEM);` occurs six times in the ABI file, and `return core::ptr::null_mut();` twice in `alloc_in`,
/// so the in-body count is what `apply_mutant` respects when it resolves the mutant's target and edits inside
/// that span.
#[test]
fn align_anchors_are_unique_within_scope_sam() {
    let root = repo_root();
    for r in align::all() {
        for t in r.targets {
            let text = std::fs::read_to_string(root.join(r.files[t.file].path))
                .expect("round file readable");
            let span = t.span(&text).unwrap_or_else(|e| {
                panic!("round {} scope {:?} does not resolve: {e}", r.name, t.key)
            });
            let body: String = text
                .lines()
                .skip(span.start_line - 1)
                .take(span.lines())
                .collect::<Vec<_>>()
                .join("\n");
            for m in r.mutants.iter().filter(|m| m.target == t.key) {
                let n = body.matches(m.old).count();
                assert_eq!(
                    n, 1,
                    "round {}: anchor {:?} appears {} times in the {} body, so occ={} could land on the wrong \
                     arm (scope resolves to lines {}-{})",
                    r.name, m.old, n, t.key, m.occ, span.start_line, span.end_line
                );
            }
        }
    }
}

/// Every mutant has to actually change the file, and change it inside the function named by its scope. The bound
/// is derived from the resolved span, not a literal line range, so it survives the file growing. Unlike the
/// single-file zeroed helper, this resolves each mutant against the file its *target* names, because `ALIGN_ROUTE`
/// edits both the facade crate (file 0) and the ABI crate (file 1).
#[test]
fn align_mutants_all_apply_and_are_not_no_ops_sam() {
    let root = repo_root();
    for r in align::all() {
        let view = r.select_targets(&[]);
        for m in &view.mutants {
            let t = view
                .target(m.target)
                .expect("every mutant names a scope that exists");
            let text = std::fs::read_to_string(root.join(r.files[t.file].path))
                .expect("the file the mutant's target names is readable");
            let a = apply_mutant(&view, &text, m)
                .unwrap_or_else(|e| panic!("{:?} must apply: {e}", m.name));
            assert_ne!(a.text, text, "{:?} changed nothing", m.name);
            let span = t.span(&text).expect("the scope resolves");
            assert!(
                a.line >= span.start_line && a.line <= span.end_line,
                "{:?} landed on line {}, outside the {} body ({}-{})",
                m.name,
                a.line,
                t.key,
                span.start_line,
                span.end_line
            );
        }
    }
}

/// The parity contract: the row 6 rounds must not disturb the generated catalogue's numbers.
#[test]
fn align_rounds_are_not_counted_in_the_generated_catalogue_sam() {
    let names: Vec<&str> = fibmalloc_sam_tools::mutate_rounds::all()
        .iter()
        .map(|r| r.name)
        .collect();
    for n in [
        "align-facade",
        "align-scenario",
        "align-matrix",
        "align-route",
        "align-abi",
    ] {
        assert!(
            !names.contains(&n),
            "{n} leaked into the generated catalogue"
        );
    }
    assert_eq!(names.len(), 12, "the generated catalogue is twelve rounds");
    assert_eq!(
        fibmalloc_sam_tools::mutate_rounds::TOTAL,
        377,
        "and its mutant count is untouched by these rounds"
    );
}

/// The facade-alignment filters must resolve to tests inside `fibmalloc/src/lib.rs` (the inline `mod tests`) and
/// to nothing under `tests/`, so the `--lib` sweep genuinely runs the unit witnesses and not a crash from an
/// integration binary that cargo would reach first.
#[test]
fn align_facade_filters_reach_only_the_unit_tests_sam() {
    let root = repo_root();
    let unit = std::fs::read_to_string(root.join("fibmalloc/src/lib.rs")).expect("facade readable");
    let r = &align::ALIGN_FACADE;
    for f in r.filters {
        let in_unit = unit
            .lines()
            .filter(|l| l.contains("fn ") && l.contains(f))
            .count();
        assert!(
            in_unit >= 1,
            "facade filter {f:?} matches no unit test in fibmalloc/src/lib.rs, so the sweep runs an empty battery",
        );
    }
    // An `#[ignore]`d witness reports as a pass and would make every kill a fiction.
    let unit_tests = unit
        .split("mod tests")
        .nth(1)
        .expect("facade carries an inline mod tests");
    assert!(
        !unit_tests.contains("#[ignore]"),
        "the facade unit tests carry an #[ignore], so a filter match there may not actually run"
    );
}

/// The scenario and matrix rounds each claim a level as their oracle, so their filters must resolve inside the
/// matching integration file and not the other one, the way the zeroed file pins: if a filter matched a test that
/// lives in the same package under a different target, cargo's fail-fast could stop at whichever binary failed
/// first and one level would be credited with kills the other produced.
#[test]
fn align_scenario_and_matrix_filters_reach_their_own_target_sam() {
    let root = repo_root();
    let scenario = std::fs::read_to_string(root.join("fibmalloc/tests/uc11_aligned_sam.rs"))
        .expect("scenario readable");
    let matrix = std::fs::read_to_string(root.join("fibmalloc/tests/uc11_aligned_matrix_sam.rs"))
        .expect("matrix readable");

    for f in align::ALIGN_SCENARIO.filters {
        assert!(
            scenario
                .lines()
                .filter(|l| l.contains("fn ") && l.contains(f))
                .count()
                >= 1,
            "scenario filter {f:?} matches no case in uc11_aligned_sam.rs",
        );
        // The scenario battery must not silently reach a matrix case.
        assert_eq!(
            matrix
                .lines()
                .filter(|l| l.contains("fn ") && l.contains(f))
                .count(),
            0,
            "scenario filter {f:?} also matches a case in the matrix file, so the two levels would not be \
             separate batteries",
        );
    }

    for f in align::ALIGN_MATRIX.filters {
        assert!(
            matrix
                .lines()
                .filter(|l| l.contains("fn ") && l.contains(f))
                .count()
                >= 1,
            "matrix filter {f:?} matches no case in uc11_aligned_matrix_sam.rs, so the sweep runs an empty \
             battery",
        );
        assert_eq!(
            scenario
                .lines()
                .filter(|l| l.contains("fn ") && l.contains(f))
                .count(),
            0,
            "matrix filter {f:?} also matches a case in the scenario file",
        );
    }

    // The matrix is the level-1 battery, so it must actually be a matrix: several cases, none ignored.
    let cases = matrix
        .lines()
        .filter(|l| l.trim_start().starts_with("fn "))
        .count();
    assert!(
        cases >= 5,
        "the matrix holds {cases} cases; breadth needs a matrix, not a second scenario"
    );
    assert!(
        !matrix.contains("#[ignore") && !scenario.contains("#[ignore"),
        "a UC-11 battery carries an #[ignore], so a filter match there may not actually run",
    );
}

/// The route is judged only by the preloaded child, so its single filter must resolve to a case in
/// `abi_interpose_sam.rs` and to nothing in `src/` or the other UC-11 files; a filter that also matched a facade
/// unit test would let cargo fail on the lib target and credit the child with kills it never produced.
#[test]
fn align_route_filter_reaches_only_the_child_witness_sam() {
    let root = repo_root();
    let abi = std::fs::read_to_string(root.join("fibmalloc/tests/abi_interpose_sam.rs"))
        .expect("abi interpose witness readable");
    let unit = std::fs::read_to_string(root.join("fibmalloc/src/lib.rs")).expect("facade readable");
    for r in [&align::ALIGN_ROUTE, &align::ALIGN_ABI] {
        assert_eq!(
            r.filters.len(),
            1,
            "round {} has one oracle, so one filter",
            r.name
        );
    }
    let r = &align::ALIGN_ROUTE;
    let f = r.filters[0];
    assert!(
        abi.lines()
            .filter(|l| l.contains("fn ") && l.contains(f))
            .count()
            >= 1,
        "route filter {f:?} matches no test in abi_interpose_sam.rs",
    );
    assert_eq!(
        unit.lines()
            .filter(|l| l.contains("fn ") && l.contains(f))
            .count(),
        0,
        "route filter {f:?} also matches a facade unit test, so cargo would stop at the lib target and the \
         child binary never run",
    );
    // Each child-judged round edits exactly the crate its mutants are scoped into: the route touches the facade
    // file, the ABI round the ABI file. A round whose single file is the wrong one would splice its edits into a
    // source the sweep never rebuilds for that oracle.
    let facade_round =
        std::fs::read_to_string(root.join("fibmalloc/src/lib.rs")).expect("facade readable");
    assert!(
        facade_round.contains("fn tag(base: *mut u8, layout: Layout) -> *mut u8 {"),
        "ALIGN_ROUTE's scopes no longer resolve in the facade source"
    );
    let abi_src = std::fs::read_to_string(root.join("fibmalloc-abi/src/lib.rs"))
        .expect("abi source readable");
    for k in [
        "aligned_alloc",
        "posix_memalign",
        "pvalloc",
        "allocate_aligned",
    ] {
        assert!(
            align::ALIGN_ABI_TARGETS.iter().any(|t| t.key == k),
            "ABI scope {k:?} is missing from ALIGN_ABI_TARGETS",
        );
        assert!(
            abi_src.contains(k),
            "ABI scope {k:?} names a function the ABI source no longer has",
        );
    }
    // The route edits the ABI crate, so its target scopes must resolve in the ABI file, and the child witness
    // must really preload it (a build-shape check, kept as file inspection so the static tier runs no cargo).
    assert!(
        abi.contains("LD_PRELOAD") || abi.contains("cdylib"),
        "the ABI witness no longer preloads a built artifact, so the route round has no live oracle"
    );
}

/// The facade sweep: the crate's own unit tests judge the ten shift edits. `--lib` is correct here because the
/// facade witnesses live in `fibmalloc/src/lib.rs` and the round edits only that file.
#[test]
fn align_facade_full_sweep_sam() {
    let r = &align::ALIGN_FACADE;
    let mut runner = runner_for(r.name);
    sweep_round(r, &mut runner, align::ALIGN_FACADE.name);
}

/// The level-0 scenario sweep: the same ten edits, judged by the integration scenario rather than the unit
/// witness. The runner names `uc11_aligned_sam` explicitly: `lib = false` alone would run every target in the
/// package, cargo would stop at the first failing one, and `classify_output` would sum whatever summaries it did
/// see, crediting the scenario with kills another binary produced.
#[test]
fn align_scenario_full_sweep_sam() {
    let r = &align::ALIGN_SCENARIO;
    let mut runner = runner_for(r.name);
    sweep_round(r, &mut runner, align::ALIGN_SCENARIO.name);
}

/// The level-1 breadth sweep: the same ten edits, judged by the matrix. Same isolation rule as the scenario.
#[test]
fn align_matrix_full_sweep_sam() {
    let r = &align::ALIGN_MATRIX;
    let mut runner = runner_for(r.name);
    sweep_round(r, &mut runner, align::ALIGN_MATRIX.name);
}

/// The route sweep: the facade shift edits *and* the ABI entry-point edits, judged by the C entry points running
/// in a real preloaded child process. This is the only oracle that can see the ABI crate at all, so the eleven
/// entry edits live here and nowhere else, and the ten shift edits are re-seen through the child's
/// `posix_memalign`/`aligned_alloc` traffic. The runner names the `abi_interpose_sam` target; the nested
/// `cargo build -p fibmalloc-abi` inside the witness inherits the ambient `RUSTFLAGS`, so the mutated source is
/// the one the child loads.
#[test]
fn align_route_full_sweep_sam() {
    let r = &align::ALIGN_ROUTE;
    let mut runner = runner_for(r.name);
    sweep_round(r, &mut runner, align::ALIGN_ROUTE.name);
}

/// The ABI sweep: the eleven entry-point edits, judged by the same preloaded child. Separate from
/// `align_route_full_sweep_sam` because it edits a different crate: the two rounds share an oracle but not a
/// source file, and keeping them apart is what makes a survivor attributable to one crate rather than "somewhere
/// in the route".
#[test]
fn align_abi_full_sweep_sam() {
    let r = &align::ALIGN_ABI;
    let mut runner = runner_for(r.name);
    sweep_round(r, &mut runner, align::ALIGN_ABI.name);
}

/// The runner each align round is swept with, in one place.
///
/// The gate in [`align_evidence_closes_row_6_sam`] reconstructs the command its report must have recorded, and a
/// second copy of these shapes is how row 5's gate came to expect `--lib` where the sweep had written
/// `--test uc10_zeroed_test`: two descriptions of one run, drift, and a green that was really a bug in the check.
/// `align-facade` and `align-scenario` differ only in `lib`, so the table has to be exact.
fn runner_for(name: &str) -> mutate::Runner {
    match name {
        "align-facade" => mutate::Runner { pkg: "fibmalloc".to_string(), lib: true, ..Default::default() },
        "align-scenario" => mutate::Runner { pkg: "fibmalloc".to_string(), lib: false, ..Default::default() }
        .with_target("uc11_aligned_sam"),
        "align-matrix" => mutate::Runner { pkg: "fibmalloc".to_string(), lib: false, ..Default::default() }
        .with_target("uc11_aligned_matrix_sam"),
        "align-route" => mutate::Runner { pkg: "fibmalloc".to_string(), lib: false, ..Default::default() }
        .with_target("abi_interpose_sam"),
        "align-abi" => mutate::Runner { pkg: "fibmalloc".to_string(), lib: false, ..Default::default() }
        .with_target("abi_interpose_sam"),
        _ => mutate::Runner::default(),
    }
}

/// Shared sweep body: lease, preconditions, one round, byte-exact restore asserted whatever it measured. The
/// preconditions check every file the round edits (both, for the route), not just `files[0]`.
fn sweep_round(r: &'static mutate::Round, runner: &mut mutate::Runner, label: &str) {
    if !full_sweeps_enabled() {
        eprintln!(
            "skipped: set FIBMALLOC_MUTATE_FULL=1 to sweep the {label} round ({} mutants, one rebuild each).",
            r.mutants.len()
        );
        return;
    }
    if !round_selected(r.name) {
        eprintln!(
            "skipped: FIBMALLOC_MUTATE_ROUND does not select {:?}",
            r.name
        );
        return;
    }
    // The evidence file is named from `r.name`, so a caller that passes a different label is filing a round's
    // report under a name no checker can resolve. Checked before the lease is taken so a mismatch costs nothing.
    assert_eq!(label, r.name, "the report name must match the round label");
    let root = repo_root();
    let originals: Vec<(std::path::PathBuf, Vec<u8>)> = r
        .files
        .iter()
        .map(|f| {
            let path = root.join(f.path);
            let before = std::fs::read(&path).expect("round file readable");
            assert!(
                !before
                    .windows(b"// mutated:".len())
                    .any(|w| w == b"// mutated:"),
                "{} already carries a mutation marker; another sweep owns this tree",
                f.path
            );
            (path, before)
        })
        .collect();

    // The same lease file every other whole-tree sweep uses, so they serialise against each
    // other, held by a guard rather than written-and-dropped. The old shape left the file on
    // disk whenever a sweep failed an assertion mid-run, which is routine here because a
    // runtime abort is a legitimate kill; every later sweep then refused with "another
    // mutation sweep holds the lease" until the file was deleted by hand. Bound to a name,
    // not `_`: `let _ = guard;` drops on the next statement and releases early.
    let _lease = mutate::SweepLease::acquire(&root.join("target/mutate-sweep-sam.lock"), label)
        .expect("another mutation sweep holds the lease; these sweeps must not run in parallel");
    let opts = options_from_env();
    let view = r.select_targets(&opts.targets.iter().map(|s| s.as_str()).collect::<Vec<_>>());
    let report: Report = sweep(&view, &root, &opts, runner);
    eprint!("{}", report.text());
    // Evidence before the checks and before the files are re-read, so it lands while the lease is still held. A
    // sweep that measured something awkward has to leave its report behind: discarding the evidence of a failure
    // is how a row ends up argued instead of measured. This is the gap that left row 6 unreproducible, since
    // `report.text()` on stderr dies with the test run.
    let text = evidence_text(r, runner, &report);
    let ev_path = fibmalloc_sam_tools::evidence::write_unique(r.name, &text);
    assert_eq!(
        ev_path.parent().map(|p| p.to_path_buf()),
        Some(fibmalloc_sam_tools::evidence::evidence_dir()),
        "reports must land beside the battery, not under repo_root()"
    );
    eprintln!("evidence: {}", ev_path.display());

    for (path, before) in &originals {
        let after = std::fs::read(path).expect("round file readable");
        assert_eq!(
            &after,
            before,
            "the sweep must restore {} byte-for-byte, whatever it measured",
            path.display()
        );
    }
    assert_eq!(report.total, r.mutants.len(), "the report saw every mutant");
}

/// The verbatim report plus the header a later verdict needs: the round, the exact command (so a reader can
/// re-run the same battery), the profile, and one machine-readable verdict line per edit.
///
/// `Report::text()` carries the human rows and the summary lines but neither the round name nor the battery, and
/// those are what make a kill attributable: several rounds in this table judge the same edits through different
/// oracles. The `verdict` lines come from `report.rows` rather than being re-parsed from its `Display` output,
/// because the human line puts free-form detail and a flag after a multi-word name. Both forms are kept, so a
/// checker reads what the engine decided and a human still gets the report the sweep printed. Duplicated per tier
/// because integration test targets cannot share a module.
fn evidence_text(r: &'static mutate::Round, runner: &mutate::Runner, report: &Report) -> String {
    let filters: Vec<String> = r.filters.iter().map(|s| (*s).to_string()).collect();
    let mut s = format!(
        "round: {}\nrunner: {} {}\nprofile: {}\nfilters: {}\ntotal: {}\nmasked: {}\n",
        r.name,
        // The program that actually ran, not a literal `cargo`: the Miri round overrides `Runner::program` with
        // the driver, and a report that printed `cargo test` for a run no cargo performed would fail the gate's
        // command check on the one tier whose harness is the point of it.
        runner.program,
        runner.args(&filters).join(" "),
        runner.profile(),
        r.filters.len(),
        report.total,
        report.masked
    );
    // Which bytes this sweep judged. Without these lines a report is a claim about some tree: the round tables
    // carry anchor strings and line numbers, so a report written before an edit to the mutated file reads as
    // though it measured the file that exists now. Computed after `sweep` returns, so the tree is restored and
    // the hashes are the clean bytes the verdicts were taken against.
    // The oracle's bytes matter as much as the mutated file's. Row 12 hit the opposite case: two sweeps with
    // different probe sets stamped the same `fibmalloc-abi/src/lib.rs` hash, so identity could not tell them
    // apart - a verdict is produced by the test file as much as the code under test, and dropping an assertion
    // turns a real kill into a survivor while every hash of the mutated file still matches. Derived from the
    // runner (package, `--lib`, `--test` target) plus each mutated file's `_test` sibling, so a tier cannot
    // forget to list its battery by hand.
    let batteries = fibmalloc_sam_tools::evidence::battery_files(
        &repo_root(),
        &runner.pkg,
        runner.lib,
        fibmalloc_sam_tools::evidence::test_target_of(&runner.extra),
        &r.files.iter().map(|f| f.path).collect::<Vec<_>>(),
        // The round's own filters are the query, so the oracle set is the set of files that define a test the
        // sweep asked libtest to run. The gate re-derives them from the recorded command, which is the same list.
        r.filters,
    );
    let mut id_files: Vec<&str> = r.files.iter().map(|f| f.path).collect();
    id_files.extend(batteries.iter().map(String::as_str));
    id_files.sort_unstable();
    id_files.dedup();
    s.push_str(&fibmalloc_sam_tools::evidence::tree_identity(
        &repo_root(),
        &id_files,
    ));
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

/// The naming a sweep files its report under, checked against the round table without running anything.
///
/// Always-run, and deliberately independent of whether any report exists on file yet: it proves a future sweep
/// lands at a name a checker can resolve. Two temptations this resists. Counting the files in the evidence
/// directory, or asserting a report exists, would make the cell a snapshot of history instead of an invariant, and
/// it would then fail the next lane that legitimately re-sweeps, which reads as a regression and is not one. And a
/// gate that reads a report and treats the missing file as a pass is the silent-skip hole this change exists to
/// close, so that path stays out of here entirely.
///
/// TODO(align-evidence-union): once `FIBMALLOC_MUTATE_FULL=1 cargo test -p fibmalloc-sam-tools --test
/// mutate_align_sam` has been run, a union gate may read `evidence::resolve_report` and check the tallies
/// against the tables. It must fail, not skip, when the file is absent.
#[test]
fn align_evidence_naming_matches_round_labels_sam() {
    let stamp = "20260101-000000";
    let rounds = align::all();
    // A floor, not an exact count: a lane that adds a round must not read its own addition as a failure here.
    assert!(
        rounds.len() >= 5,
        "expected at least 5 rounds in the align table, got {}",
        rounds.len()
    );
    for r in &rounds {
        // `write_unique` passes the round name straight into `report_name`, which asserts its preconditions
        // rather than returning an error, so a round that violated one would panic mid-sweep, after the rebuilds.
        // Lower case is also the discriminator that keeps a `<round>-<LABEL>-<stamp>` superseded run out of
        // `newest_report`, so a sweep filed under an upper-case name would be unaddressable, not merely ugly.
        assert_eq!(
            r.name.to_lowercase(),
            r.name,
            "round {r_name:?} is not lower-case, so its reports would collide with labelled superseded runs",
            r_name = r.name
        );
        assert!(
            !r.name.ends_with('-'),
            "round {r_name:?} ends in a separator, which makes `round-<stamp>` ambiguous",
            r_name = r.name
        );
        assert!(
            !r.name.contains('/') && !r.name.contains(".txt"),
            "round {r_name:?} is not a bare round identifier",
            r_name = r.name
        );
        let name = fibmalloc_sam_tools::evidence::report_name(r.name, stamp);
        // `matches_report_name` is the shared decomposition of the name `report_name` builds, so this
        // cell asks the same question the picker asks instead of re-spelling the prefix strip, the
        // `.txt` strip and the digit test. Hand-rolled copies of that decomposition are how three
        // tiers ended up disagreeing about which files count as reports at all.
        assert!(
            fibmalloc_sam_tools::evidence::matches_report_name(&name, r.name),
            "{round}: {name:?} is not a name `newest_report` can select, so this sweep's evidence \
             would be written where no gate looks for it",
            round = r.name
        );
    }
    // The label a call site passes becomes the report's name through `r.name`, and the runtime assert inside
    // `sweep_round` is the only guard against a prose label. That assert fires only if the sweep is actually run,
    // which is precisely the condition that has not held for the rows these tiers measure, so the call sites are
    // checked here instead: every one passes a name read out of the round table, never a literal.
    let labels = sweep_round_labels(&tier_source());
    let names: Vec<&str> = rounds.iter().map(|r| r.name).collect();
    assert_eq!(
        labels.len(),
        rounds.len(),
        "one sweep call site per round in the table"
    );
    for l in &labels {
        assert!(
            l.ends_with(".name") && !l.starts_with('"'),
            "call site passes {l:?}, which is not a round name read from the table. A prose label reaches this \
             helper as an empty literal after comment and string stripping, and would mis-file the report against \
             the label/name assert.",
        );
        // And that `.name` must resolve to a round that exists, so a call site cannot point at a stale constant.
        // The convention is exact: a round declared as `NAME` carries the lower-case, dash-separated `name`.
        let key = l
            .strip_prefix("align::")
            .and_then(|t| t.strip_suffix(".name"))
            .unwrap_or(l.as_str());
        let want = key.to_lowercase().replace('_', "-");
        assert!(
            names.iter().any(|n| *n == want),
            "label {l:?} would read the name {want:?}, which is not a round in the table: {names:?}"
        );
    }
}

/// This file, read for the call-site scan. Pinned to the manifest dir with a target-relative path, because
/// `file!()` is workspace-relative and joining it onto `CARGO_MANIFEST_DIR` would double the crate segment.
fn tier_source() -> String {
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/mutate_align_sam.rs");
    std::fs::read_to_string(path).expect("this test file is readable")
}

/// The third argument of every `sweep_round` call site, taken from the file's own text.
///
/// Comments are dropped and string contents are blanked first, then arguments are split on balanced parentheses.
/// Each of those choices removes a way the scan could lie: a line-based grep reads a call rustfmt wrapped across
/// lines as absent; an unstripped scan matches the `sweep_round(` that appears in this file's prose and in the
/// scanner's own comparison literal; and blanking string contents is what turns a prose label such as
/// "align facade" into the empty literal the caller rejects. Lifetimes are not char literals, so a `'` followed by
/// an identifier character is passed through unchanged, which is what lets `&'static mutate::Round` lex.
fn sweep_round_labels(src: &str) -> Vec<String> {
    let code = blank_comments_and_strings(src);
    let chars: Vec<char> = code.chars().collect();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i + 12 <= chars.len() {
        if chars[i..i + 12].iter().collect::<String>() != "sweep_round(" {
            i += 1;
            continue;
        }
        // The definition reads `fn sweep_round(`; only call sites carry a label worth checking. Indexing on
        // `chars` rather than slicing `code` keeps this a char offset: a byte slice at a char index would panic
        // on any file carrying non-ASCII text ahead of the call.
        let is_def = preceded_by_fn(&chars, i);
        let (args, end) = read_call_args(&chars, i + 12);
        if !is_def && args.len() == 3 {
            out.push(args.into_iter().next_back().expect("three args"));
        }
        i = end + 1;
    }
    out
}

/// True when the token ending just before `at` is the keyword `fn` and not the tail of a longer identifier.
fn preceded_by_fn(chars: &[char], at: usize) -> bool {
    let mut k = at;
    while k > 0 && chars[k - 1].is_whitespace() {
        k -= 1;
    }
    if k < 2 || !(chars[k - 2] == 'f' && chars[k - 1] == 'n') {
        return false;
    }
    k == 2 || {
        let p = chars[k - 3];
        !(p.is_alphanumeric() || p == '_')
    }
}

/// Strip comments and blank the contents of string and char literals, keeping the delimiters.
fn blank_comments_and_strings(src: &str) -> String {
    let chars: Vec<char> = src.chars().collect();
    let mut out = String::with_capacity(src.len());
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c == '/' && next == Some('/') {
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            continue;
        }
        if c == '/' && next == Some('*') {
            let mut depth = 1usize;
            i += 2;
            while i < chars.len() && depth > 0 {
                if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                    depth += 1;
                    i += 2;
                } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    i += 2;
                } else {
                    if chars[i] == '\n' {
                        out.push('\n');
                    }
                    i += 1;
                }
            }
            continue;
        }
        if c == '"' {
            i += 1;
            while i < chars.len() && chars[i] != '"' {
                if chars[i] == '\\' {
                    i += 1;
                }
                i += 1;
            }
            i += 1;
            out.push_str("\"\"");
            continue;
        }
        // A `'` begins a char literal only when it is not a lifetime, i.e. when the character after it cannot be
        // part of an identifier. `'\n'`, `'/'`, `'"'` and `'{'` are literals; `'static` and `<'a>` are not.
        if c == '\''
            && let Some(n) = next
            && !(n.is_alphanumeric() || n == '_')
        {
            out.push('\'');
            i += 1;
            while i < chars.len() && chars[i] != '\'' {
                if chars[i] == '\\' {
                    out.push(chars[i]);
                    i += 1;
                    if i < chars.len() {
                        out.push(chars[i]);
                        i += 1;
                    }
                    continue;
                }
                out.push(chars[i]);
                i += 1;
            }
            if i < chars.len() {
                out.push('\'');
                i += 1;
            }
            continue;
        }
        out.push(c);
        i += 1;
    }
    out
}

/// Arguments of a call whose open paren was just consumed, plus the index of its close paren.
fn read_call_args(chars: &[char], mut j: usize) -> (Vec<String>, usize) {
    let mut depth = 1usize;
    let mut args: Vec<String> = Vec::new();
    let mut cur = String::new();
    while j < chars.len() {
        let c = chars[j];
        match c {
            '(' | '[' | '{' => {
                depth += 1;
                cur.push(c);
            }
            ')' | ']' | '}' => {
                depth -= 1;
                if depth == 0 {
                    break;
                }
                cur.push(c);
            }
            ',' if depth == 1 => {
                args.push(cur.trim().to_string());
                cur.clear();
            }
            _ => cur.push(c),
        }
        j += 1;
    }
    args.push(cur.trim().to_string());
    (args, j)
}

/// Row 6's closure gate: five rounds, two distinct edit sets, and the union is what closes the row.
///
/// Four tiers (`align-facade`, `align-scenario`, `align-matrix`, `align-route`) all sweep the same ten shift
/// edits through different batteries, and `align-abi` alone sweeps the eleven ABI entry-point edits. No single
/// tier kills all ten shift edits: `grant does not reserve a tag` survives facade, matrix and scenario and is
/// killed by route, while `dangling answer not the alignment` survives route and scenario and is killed by
/// matrix. The row therefore closes on union, and the exemption is read from the sibling reports rather than
/// written by hand - a hardcoded list would keep the row green after the test that justified it was deleted.
///
/// `align-abi`'s eleven edits are swept through the preloaded C child, so its oracle file is hashed into
/// identity explicitly: the child is a separate translation unit and the runner cannot name it.
#[test]
fn align_evidence_closes_row_6_sam() {
    let root = repo_root();
    let dir = fibmalloc_sam_tools::evidence::evidence_dir();
    let committed = |name: &str| -> Option<fibmalloc_sam_tools::evidence::Committed> {
        let p = fibmalloc_sam_tools::evidence::resolve_report(&dir, name);
        p.is_file()
            .then(|| fibmalloc_sam_tools::evidence::parse_report(&std::fs::read_to_string(&p).expect("readable")))
    };

    // Rounds plus the identity files the runner cannot name by itself. The runner comes from `runner_for`, the
    // same function the sweep entry points above call, so a report is checked against the command that wrote it.
    let rounds: &[(&mutate::Round, &[&str])] = &[
        (&align::ALIGN_FACADE, &[]),
        (&align::ALIGN_SCENARIO, &[]),
        (&align::ALIGN_MATRIX, &[]),
        (&align::ALIGN_ROUTE, &[]),
        (
            &align::ALIGN_ABI,
            // Only the harness this round's runner names. `libc_surface_sam.rs` belongs to the row 12 sweep,
            // which loads the shared object under a real libc call; `align-abi` filters on
            // `interposed_symbols_serve_a_real_process`, which lives in `abi_interpose_sam.rs`. Declaring the
            // extra file was a copy of row 12's identity list, and it asserted a dependency that no command in
            // this round executes - the gate then rejected the report because the file it never ran had no
            // recorded hash.
            &["fibmalloc/tests/abi_interpose_sam.rs"],
        ),
    ];

    // Kills per tier, from the files.
    let kills: Vec<Vec<String>> = rounds
        .iter()
        .map(|(r, _)| {
            committed(r.name)
                .unwrap_or_default()
                .verdicts
                .iter()
                .filter(|(_, s, _)| fibmalloc_sam_tools::evidence::Committed::is_kill(s))
                .map(|(n, _, _)| n.clone())
                .collect()
        })
        .collect();

    let mut union_seen: Vec<String> = Vec::new();
    let mut union_killed: Vec<String> = Vec::new();
    for (i, (r, extra)) in rounds.iter().enumerate() {
        let runner = runner_for(r.name);
        let ev = match committed(r.name) {
            Some(ev) => ev,
            None => {
                assert!(
                    mutate::full_sweeps_enabled(),
                    "no committed report at {}: row 6 cites round {:?} and nothing on disk records it. Run \
                     FIBMALLOC_MUTATE_FULL=1 cargo test -p fibmalloc-sam-tools --test mutate_align_sam -- \
                     --test-threads=1, then commit the reports.",
                    fibmalloc_sam_tools::evidence::resolve_report(&dir, r.name).display(),
                    r.name
                );
                return;
            }
        };
        // Only the shared shift-edit tiers excuse each other; the ABI round's edits exist nowhere else.
        let allow: Vec<&str> = if r.mutants.len() == align::ALIGN_SHIFT_MUTANTS.len() {
            ev.survivor_names()
                .into_iter()
                .filter(|n| {
                    kills.iter().enumerate().any(|(j, ks)| j != i && ks.iter().any(|k| k == *n))
                })
                .collect()
        } else {
            Vec::new()
        };
        let checked = fibmalloc_sam_tools::evidence::gate(r, &runner, &allow, &root, extra);
        for (n, s, _) in &checked.verdicts {
            if !union_seen.iter().any(|x| x == n) {
                union_seen.push(n.clone());
            }
            if fibmalloc_sam_tools::evidence::Committed::is_kill(s) && !union_killed.iter().any(|x| x == n) {
                union_killed.push(n.clone());
            }
        }
    }

    // The row's claim: 51 sweeps over 21 distinct edits - 10 shift edits closed on the union across the four
    // batteries, 11 ABI entry points closed by `align-abi`, whose one survivor is `power-of-two rule dropped`,
    // labelled equivalent in the table. So the requirement is that every edit the table does *not* claim
    // equivalent has been killed somewhere, not that all 21 died: demanding a kill for a declared equivalence
    // would fail a correct sweep and invite deleting the label to get green.
    assert_eq!(union_seen.len(), 21, "distinct align edits: {union_seen:?}");
    let shift: Vec<&String> = union_seen
        .iter()
        .filter(|n| align::ALIGN_SHIFT_MUTANTS.iter().any(|m| &m.name == n))
        .collect();
    assert_eq!(shift.len(), 10, "all ten shift edits must be swept somewhere");
    let equiv = |n: &str| {
        align::ALIGN_SHIFT_MUTANTS
            .iter()
            .chain(align::ALIGN_ENTRY_MUTANTS.iter())
            .any(|m| m.name == n && m.labels.equiv)
    };
    let uncovered: Vec<&String> = union_seen
        .iter()
        .filter(|n| !union_killed.contains(n) && !equiv(n))
        .collect();
    assert!(
        uncovered.is_empty(),
        "row 6 cannot close: {uncovered:?} survive every battery that swept them and are not labelled \
         equivalent"
    );
    // And the declared equivalence must actually have survived: a kill there means the claim is wrong.
    assert!(
        !union_killed.iter().any(|n| equiv(n)),
        "a labelled equivalence was killed, so the label is stale"
    );
}
