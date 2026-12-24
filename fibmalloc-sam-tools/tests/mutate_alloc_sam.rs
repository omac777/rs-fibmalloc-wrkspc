//! Mutation battery: the hand-authored ALLOC round over `Arena::allocate`'s dispatch arms.
//!
//! Same two-tier split as `mutate_resize_sam.rs`. Everything except `alloc_full_sweep_sam` reads files and runs
//! no `cargo`, so it belongs in an ordinary test run. The static tier carries most of the weight, because the
//! failure mode here is silent: an anchor that stops matching after an edit to `allocate` makes the engine
//! report "0 mutants applicable", which reads as a clean sweep and measures nothing. `dry_run` is what turns
//! that into a hard failure.
//!
//! The sweep tier is opt-in and takes the same lease file as every other whole-tree sweep, so ALLOC and RESIZE
//! cannot rewrite `arena.rs` at once.

use fibmalloc_sam_tools::mutate;
use fibmalloc_sam_tools::mutate_rounds_alloc as alloc;

use mutate::{
    Mutant, Report, Status, apply_mutant, dry_run, full_sweeps_enabled, options_from_env,
    repo_root, round_selected, sweep,
};

/// The always-run tier: the scope resolves against the current `arena.rs`, every anchor applies, and the round
/// stays honest about its size.
#[test]
fn alloc_round_resolves_against_the_current_source_sam() {
    let root = repo_root();
    let arena = root.join("fibmalloc-core/src/arena.rs");
    let before = std::fs::read(&arena).expect("arena.rs readable");

    for r in alloc::all() {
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
            "selecting all scopes keeps every mutant"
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
            "round {}: {} mutant(s) are not applicable against the current source (an edit to `allocate` \
             moved an anchor):\n{}",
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
            "every applicable mutant is reported before a run"
        );
        assert!(rep.restored, "a dry run must write nothing");
    }

    assert_eq!(
        std::fs::read(&arena).unwrap(),
        before,
        "the battery must leave arena.rs byte-identical"
    );
    assert!(
        !before
            .windows(b"// mutated:".len())
            .any(|w| w == b"// mutated:"),
        "arena.rs carries a mutation marker: a sweep owns this tree"
    );
}

/// The label counts are the substance of the round, so they are asserted, not described. There is exactly one
/// equivalence claim (`zero arm extent`, equivalent by the arm's `n == 0` precondition) and no compile-rejection
/// claim; everything else asserts no equivalence and must be measured by the sweep.
#[test]
fn alloc_expectations_are_recorded_and_stated_sam() {
    let r = &alloc::ALLOC;
    assert_eq!(alloc::TOTAL, r.mutants.len(), "TOTAL must track the table");
    assert_eq!(
        Mutant::count_equiv(r.mutants),
        1,
        "exactly one mutant is claimed unkillable-by-any-input: the zero arm's `Chunk::EMPTY` -> `Chunk {{ len: n }}` \
         where `n == 0` on that arm. The two uncertain cases (boot polarity, rank truncation) are deliberately \
         left unlabelled so a survivor reads as a GAP, not a passed-off equivalence"
    );
    assert_eq!(
        Mutant::count_compile(r.mutants),
        0,
        "no edit is claimed unrepresentable in the type system"
    );
    let unlabelled =
        r.mutants.len() - Mutant::count_equiv(r.mutants) - Mutant::count_compile(r.mutants);
    assert_eq!(
        unlabelled, 13,
        "thirteen mutants assert no equivalence and must be decided by the sweep"
    );
    assert_eq!(
        r.classify,
        mutate::Classify::Runtime,
        "the round is scored by runtime test outcomes"
    );
    assert!(
        r.neuter.is_none(),
        "no confirming pass is defined for this round"
    );
}

#[test]
fn alloc_mutant_names_are_unique_sam() {
    let names: Vec<&str> = alloc::ALLOC.mutants.iter().map(|m| m.name).collect();
    let uniq: std::collections::BTreeSet<&str> = names.iter().copied().collect();
    assert_eq!(
        uniq.len(),
        names.len(),
        "duplicate mutant name in the alloc round"
    );
}

/// Every one-line anchor is unique inside the `allocate` body, so no mutant needs an `occ` and none can
/// silently retarget when the file changes. The two-line `zero arm extent` anchor is checked the same way: it
/// is a literal substring of the joined body and still occurs once.
#[test]
fn alloc_anchors_are_unique_within_scope_sam() {
    let root = repo_root();
    let text = std::fs::read_to_string(root.join(alloc::ALLOC.files[0].path)).expect("readable");
    let span = alloc::ALLOC.targets[0]
        .span(&text)
        .expect("the allocate scope resolves");
    let body: String = text
        .lines()
        .skip(span.start_line - 1)
        .take(span.lines())
        .collect::<Vec<_>>()
        .join("\n");
    for m in alloc::ALLOC.mutants {
        assert_eq!(
            body.matches(m.old).count(),
            1,
            "anchor {:?} appears {} times in the allocate body, so occ={} could land on the wrong arm",
            m.old,
            body.matches(m.old).count(),
            m.occ
        );
    }
}

/// Every mutant is a real change of text applied through the sweep's own path, landing inside the body.
#[test]
fn alloc_mutants_all_apply_and_are_not_no_ops_sam() {
    let root = repo_root();
    let text = std::fs::read_to_string(root.join(alloc::ALLOC.files[0].path)).expect("readable");
    let start = span_start(&text);
    let view = alloc::ALLOC.select_targets(&[]);
    for m in &view.mutants {
        let a = apply_mutant(&view, &text, m)
            .unwrap_or_else(|e| panic!("{:?} must apply: {e}", m.name));
        assert_ne!(a.text, text, "{:?} changed nothing", m.name);
        // The body is 6560-6608, so +60 is roomier than the resize check needed but bounded well short of the
        // next function, which is what catches an anchor that drifted out of scope.
        assert!(
            a.line >= start && a.line <= start + 60,
            "{:?} landed on line {}, outside the allocate body",
            m.name,
            a.line
        );
    }
}

/// The scope starts at the signature line, derived rather than pinned to a number.
fn span_start(text: &str) -> usize {
    text.lines()
        .position(|l| l.contains("pub fn allocate(&mut self, n: usize) -> Chunk {"))
        .map(|i| i + 1)
        .expect("allocate is present in arena.rs")
}

/// The parity contract: the hand-authored round must not disturb the generated catalogue's numbers.
#[test]
fn alloc_round_is_not_counted_in_the_generated_catalogue_sam() {
    let names: Vec<&str> = fibmalloc_sam_tools::mutate_rounds::all()
        .iter()
        .map(|r| r.name)
        .collect();
    assert!(
        !names.contains(&"alloc"),
        "ALLOC leaked into the generated catalogue"
    );
    assert_eq!(names.len(), 12, "the generated catalogue is twelve rounds");
    assert_eq!(
        fibmalloc_sam_tools::mutate_rounds::TOTAL,
        377,
        "and its mutant count is untouched by this round"
    );
}

/// The live sweep. Opt-in, and it refuses to run on a tree another sweep owns.
#[test]
fn alloc_full_sweep_sam() {
    if !full_sweeps_enabled() {
        eprintln!(
            "skipped: set FIBMALLOC_MUTATE_FULL=1 to sweep the alloc round ({} mutants, one rebuild each).",
            alloc::TOTAL
        );
        return;
    }
    if !round_selected(alloc::ALLOC.name) {
        eprintln!(
            "skipped: FIBMALLOC_MUTATE_ROUND does not select {:?}",
            alloc::ALLOC.name
        );
        return;
    }
    let root = repo_root();
    let arena = root.join("fibmalloc-core/src/arena.rs");
    let before = std::fs::read(&arena).expect("arena.rs readable");
    assert!(
        !before
            .windows(b"// mutated:".len())
            .any(|w| w == b"// mutated:"),
        "arena.rs already carries a mutation marker; another sweep owns this tree"
    );
    // Same lease file as the resize and generated sweeps, so all whole-tree sweeps serialise against each other.
    let lease = root.join("target/mutate-sweep-sam.lock");
    let _ = std::fs::create_dir_all(lease.parent().expect("target exists"));
    let handle = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&lease)
        .expect("another mutation sweep holds the lease; wait for it");
    std::io::Write::write_all(
        &mut std::io::BufWriter::new(&handle),
        format!("pid {} alloc sweep\n", std::process::id()).as_bytes(),
    )
    .ok();
    drop(handle);

    let opts = options_from_env();
    let mut runner = mutate::Runner::default();
    let view =
        alloc::ALLOC.select_targets(&opts.targets.iter().map(|s| s.as_str()).collect::<Vec<_>>());
    let report: Report = sweep(&view, &root, &opts, &mut runner);
    eprint!("{}", report.text());

    let after = std::fs::read(&arena).expect("arena.rs readable");
    let _ = std::fs::remove_file(&lease);
    assert_eq!(
        after, before,
        "the sweep must restore arena.rs byte-for-byte, whatever it measured"
    );
    assert_eq!(report.total, alloc::TOTAL);
}
