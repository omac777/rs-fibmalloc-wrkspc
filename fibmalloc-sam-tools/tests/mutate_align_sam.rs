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
    let mut runner = mutate::Runner {
        pkg: "fibmalloc".to_string(),
        lib: true,
        ..Default::default()
    };
    sweep_round(r, &mut runner, "align facade");
}

/// The level-0 scenario sweep: the same ten edits, judged by the integration scenario rather than the unit
/// witness. The runner names `uc11_aligned_sam` explicitly: `lib = false` alone would run every target in the
/// package, cargo would stop at the first failing one, and `classify_output` would sum whatever summaries it did
/// see, crediting the scenario with kills another binary produced.
#[test]
fn align_scenario_full_sweep_sam() {
    let r = &align::ALIGN_SCENARIO;
    let mut runner = mutate::Runner {
        pkg: "fibmalloc".to_string(),
        lib: false,
        ..Default::default()
    }
    .with_target("uc11_aligned_sam");
    sweep_round(r, &mut runner, "align scenario");
}

/// The level-1 breadth sweep: the same ten edits, judged by the matrix. Same isolation rule as the scenario.
#[test]
fn align_matrix_full_sweep_sam() {
    let r = &align::ALIGN_MATRIX;
    let mut runner = mutate::Runner {
        pkg: "fibmalloc".to_string(),
        lib: false,
        ..Default::default()
    }
    .with_target("uc11_aligned_matrix_sam");
    sweep_round(r, &mut runner, "align matrix");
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
    let mut runner = mutate::Runner {
        pkg: "fibmalloc".to_string(),
        lib: false,
        ..Default::default()
    }
    .with_target("abi_interpose_sam");
    sweep_round(r, &mut runner, "align route");
}

/// The ABI sweep: the eleven entry-point edits, judged by the same preloaded child. Separate from
/// `align_route_full_sweep_sam` because it edits a different crate: the two rounds share an oracle but not a
/// source file, and keeping them apart is what makes a survivor attributable to one crate rather than "somewhere
/// in the route".
#[test]
fn align_abi_full_sweep_sam() {
    let r = &align::ALIGN_ABI;
    let mut runner = mutate::Runner {
        pkg: "fibmalloc".to_string(),
        lib: false,
        ..Default::default()
    }
    .with_target("abi_interpose_sam");
    sweep_round(r, &mut runner, "align abi");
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

    // Same lease file as every other whole-tree sweep, so they serialise against each other.
    let lease = root.join("target/mutate-sweep-sam.lock");
    let _ = std::fs::create_dir_all(lease.parent().expect("target exists"));
    let handle = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&lease)
        .expect("another mutation sweep holds the lease; wait for it");
    std::io::Write::write_all(
        &mut std::io::BufWriter::new(&handle),
        format!("pid {} {label} sweep\n", std::process::id()).as_bytes(),
    )
    .ok();
    drop(handle);

    let opts = options_from_env();
    let view = r.select_targets(&opts.targets.iter().map(|s| s.as_str()).collect::<Vec<_>>());
    let report: Report = sweep(&view, &root, &opts, runner);
    eprint!("{}", report.text());

    for (path, before) in &originals {
        let after = std::fs::read(path).expect("round file readable");
        assert_eq!(
            &after,
            before,
            "the sweep must restore {} byte-for-byte, whatever it measured",
            path.display()
        );
    }
    let _ = std::fs::remove_file(&lease);
    assert_eq!(report.total, r.mutants.len(), "the report saw every mutant");
}
