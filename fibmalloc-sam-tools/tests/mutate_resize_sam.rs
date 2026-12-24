//! U10b mutation battery: the hand-authored RESIZE round.
//!
//! Split into two tiers deliberately. Everything except `resize_full_sweep_sam` reads files and runs no
//! `cargo`, so it belongs in an ordinary test run and costs a millisecond. The sweep rewrites `arena.rs`
//! between builds and is opt-in, exactly like `check_full_sweep_sam` in `mutate_engine_sam.rs`; it takes the same
//! lease file, so the two batteries cannot sweep the same tree concurrently.
//!
//! The static tier is the one that carries most of the weight here, because the failure this round is exposed
//! to is a silent one: an anchor that stops matching after an edit to `resize` would make the engine report
//! "0 mutants", which reads as a clean sweep and measures nothing.

use fibmalloc_sam_tools::mutate;
use fibmalloc_sam_tools::mutate_rounds_resize as resize;

use mutate::{
    Classify, Labels, Mutant, Report, Status, apply_mutant, classify_output, dry_run,
    full_sweeps_enabled, options_from_env, repo_root, round_selected, sweep,
};

/// The always-run tier: every scope resolves, every anchor applies, and the round stays honest about its size.
#[test]
fn resize_round_resolves_against_the_current_source_sam() {
    let root = repo_root();
    let arena = root.join("fibmalloc-core/src/arena.rs");
    let before = std::fs::read(&arena).expect("arena.rs readable");

    for r in resize::all() {
        // A round registered without any retired ancestor must still satisfy the structural contract the
        // generated rounds are held to: signature-shaped scopes, a resolvable target, an in-scope anchor.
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
            "selecting all scopes must keep every mutant"
        );

        // dry_run reads the file and writes nothing, so this is safe while anything else is building.
        let rep = dry_run(&view, &root)
            .unwrap_or_else(|e| panic!("round {} dry run failed: {e}", r.name));
        assert_eq!(rep.total, r.mutants.len());
        assert_eq!(
            rep.invalid,
            0,
            "round {}: {} mutant(s) are not applicable against the current source:\n{}",
            r.name,
            rep.invalid,
            rep.rows
                .iter()
                .filter(|row| row.status == Status::Invalid)
                .map(|row| format!("  {:?} (scope {:?}): {}", row.name, row.target, row.detail))
                .collect::<Vec<_>>()
                .join("\n")
        );
        // `dry_run` marks every applicable mutant Survived; a count below the total means something was dropped.
        assert_eq!(rep.survived, r.mutants.len());
        assert!(rep.restored, "dry run must leave the tree untouched");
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

/// The equivalence claims are the substance of the round, so they are counted rather than described. The
/// numbers were taken from the file with `rg -c` *after* writing it, and again after relabelling on the evidence
/// of the first sweep: an earlier draft had the equivalence and behavioural counts transposed, and a later one
/// claimed four survivors as equivalences that measurement showed to be unexercised inputs.
#[test]
fn resize_expectations_are_recorded_and_stated_sam() {
    let r = &resize::RESIZE;
    assert_eq!(resize::TOTAL, r.mutants.len(), "TOTAL must track the table");
    assert_eq!(
        Mutant::count_equiv(r.mutants),
        3,
        "only three mutants are claimed unkillable-by-any-input: the two dead `claimed` extents and the \
         provably redundant `.min(n)`. Everything else that survived the first sweep is a missing test case, \
         and must stay unlabelled so the engine reports it as a GAP"
    );
    assert_eq!(
        Mutant::count_compile(r.mutants),
        1,
        "exactly one edit is claimed unrepresentable in the type system"
    );
    // Eight carry no equivalence claim: the four the first sweep killed, and the four survivors that are
    // missing test cases rather than unkillable edits. Stating the two apart is what the labels are for.
    let unlabelled =
        r.mutants.len() - Mutant::count_equiv(r.mutants) - Mutant::count_compile(r.mutants);
    assert_eq!(unlabelled, 8, "eight mutants assert no equivalence");
    assert_eq!(
        r.classify,
        Classify::Runtime,
        "the guard-ordering kill arrives as a compile rejection, which `Runtime` classifies when `[compile]` \
         is labelled; `ConstAware` would try to attribute it to a const oracle that does not exist here"
    );
    assert!(
        r.neuter.is_none(),
        "no confirming pass is defined for this round"
    );
}

/// A name repeated inside a round makes a report row unattributable.
#[test]
fn resize_mutant_names_are_unique_sam() {
    let names: Vec<&str> = resize::RESIZE.mutants.iter().map(|m| m.name).collect();
    let uniq: std::collections::BTreeSet<&str> = names.iter().copied().collect();
    assert_eq!(
        uniq.len(),
        names.len(),
        "duplicate mutant name in the resize round"
    );
}

/// Anchors were chosen for uniqueness inside the scope. If that stops being true the mutant can silently
/// retarget, which is the failure mode `occ` exists for and the one this assertion detects.
#[test]
fn resize_anchors_are_unique_within_scope_sam() {
    let root = repo_root();
    let text = std::fs::read_to_string(root.join(resize::RESIZE.files[0].path)).expect("readable");
    let span = resize::RESIZE.targets[0]
        .span(&text)
        .expect("the resize scope resolves");
    let body: String = text
        .lines()
        .skip(span.start_line - 1)
        .take(span.lines())
        .collect::<Vec<_>>()
        .join("\n");
    for m in resize::RESIZE.mutants {
        assert_eq!(
            body.matches(m.old).count(),
            1,
            "anchor {:?} appears {} times in the resize body, so occ={} can land anywhere",
            m.old,
            body.matches(m.old).count(),
            m.occ
        );
    }
}

/// Every mutant must be a change of text, applied through the same path the sweep uses.
#[test]
fn resize_mutants_all_apply_and_are_not_no_ops_sam() {
    let root = repo_root();
    let text = std::fs::read_to_string(root.join(resize::RESIZE.files[0].path)).expect("readable");
    let view = resize::RESIZE.select_targets(&[]);
    for m in &view.mutants {
        let a = apply_mutant(&view, &text, m)
            .unwrap_or_else(|e| panic!("{:?} must apply: {e}", m.name));
        assert_ne!(a.text, text, "{:?} changed nothing", m.name);
        assert!(
            a.line >= span_start(&text) && a.line <= span_start(&text) + 80,
            "{:?} landed on line {}, outside the resize body",
            m.name,
            a.line
        );
    }
}

/// The scope starts where the signature is. Derived, not pinned to a line number.
fn span_start(text: &str) -> usize {
    text.lines()
        .position(|l| l.contains("pub fn resize(&mut self, p: *mut u8"))
        .map(|i| i + 1)
        .expect("resize is present in arena.rs")
}

/// The parity contract: the hand-authored round must not disturb the generated catalogue's numbers.
#[test]
fn resize_round_is_not_counted_in_the_generated_catalogue_sam() {
    // The check that pins one row per retired harness iterates `mutate_rounds::all()`. A thirteenth entry there
    // would fail a check whose purpose is to detect losses, so registration here is asserted, not assumed.
    let names: Vec<&str> = fibmalloc_sam_tools::mutate_rounds::all()
        .iter()
        .map(|r| r.name)
        .collect();
    assert!(
        !names.contains(&"resize"),
        "RESIZE leaked into the generated catalogue"
    );
    assert_eq!(names.len(), 12, "the generated catalogue is twelve rounds");
    assert_eq!(
        fibmalloc_sam_tools::mutate_rounds::TOTAL,
        377,
        "and its mutant count is untouched by this round"
    );
}

/// The engine must read a compile failure from whatever runner it is pointed at. `Runner::default` picks
/// `cargo`, but `FIBMALLOC_MUTATE_CMD` can still name a wrapper, and the two word their failures differently.
/// This was found by a RESIZE sweep scoring a genuine borrow-check kill as `BAD-MUT`, and it is pinned here
/// rather than in `mutate_engine_sam.rs` because the one-file-per-worker rule had me holding `mutate.rs` there.
#[test]
fn classify_reads_wrapper_output_not_only_cargo_sam() {
    // Verbatim shape from `mitts test --release -p fibmalloc-core --lib resize_` with `drop(_access)` replaced
    // by a rebind, kept as the wrapper-wording fixture; `$JCODE_SCRATCH_DIR/mitts-fail-sam.txt` held the
    // untrimmed original (scratch is disposable, the fixture bytes above are the durable copy).
    const MITTS_COMPILE: &str = "rustc::E0499\n\n  \u{d7} Failed to compile fibmalloc-core v0.1.0 [lib:fibmalloc_core]\n      \u{256d}\u{2500}[rs-fibmalloc/fibmalloc-core/src/arena.rs:7219:25]\n rustc::error\n\n  \u{d7} Failed to compile fibmalloc-core v0.1.0 [lib:fibmalloc_core]\n  help: aborting due to 2 previous errors\n";

    // An unlabelled compile failure stays INVALID: the catalogue may simply contain a typo. That is intended and
    // must not change. What must change is that the failure is *detected* at all.
    let (s, d) = classify_output(MITTS_COMPILE, Classify::Runtime, Labels::default());
    assert_eq!(s, Status::Invalid, "unlabelled stays uncounted: {d}");
    assert!(
        d.contains("E0499"),
        "the error code must be parsed out of a wrapper's `rustc::E0499` label, got {d:?}"
    );

    // With the `[compile]` label the same output is the designed kill.
    let lab = Labels {
        equiv: false,
        compile: true,
    };
    let (s2, d2) = classify_output(MITTS_COMPILE, Classify::Runtime, lab);
    assert_eq!(
        s2,
        Status::KilledCompile,
        "wrapper output must classify as a compile kill when labelled, got {s2:?} / {d2}"
    );
    assert!(d2.contains("E0499"), "and name the code: {d2}");

    // A crashed run must still be a runtime kill and must not be reclassified by the widened pattern.
    let crash = "running 11 tests\ntest arena::arena_test::resize_shrink_is_in_place ... \u{500} panicked at src/arena.rs:7194:9\n";
    let (s3, _) = classify_output(crash, Classify::Runtime, Labels::default());
    assert_eq!(
        s3,
        Status::KilledRuntime,
        "a panic is not a compile failure"
    );
}

/// The live sweep. Opt-in, and it refuses to run on a tree another sweep owns.
#[test]
fn resize_full_sweep_sam() {
    if !full_sweeps_enabled() {
        eprintln!(
            "skipped: set FIBMALLOC_MUTATE_FULL=1 to sweep the resize round ({} mutants, one rebuild each).",
            resize::TOTAL
        );
        return;
    }
    if !round_selected(resize::RESIZE.name) {
        eprintln!(
            "skipped: FIBMALLOC_MUTATE_ROUND does not select {:?}",
            resize::RESIZE.name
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
    // Same lease file as the generated-catalogue sweep, so the two batteries serialise against each other.
    let lease = root.join("target/mutate-sweep-sam.lock");
    let _ = std::fs::create_dir_all(lease.parent().expect("target exists"));
    let handle = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&lease)
        .expect("another mutation sweep holds the lease; wait for it");
    std::io::Write::write_all(
        &mut std::io::BufWriter::new(&handle),
        format!("pid {} resize sweep\n", std::process::id()).as_bytes(),
    )
    .ok();
    drop(handle);

    let opts = options_from_env();
    let mut runner = mutate::Runner::default();
    let view =
        resize::RESIZE.select_targets(&opts.targets.iter().map(|s| s.as_str()).collect::<Vec<_>>());
    let report: Report = sweep(&view, &root, &opts, &mut runner);
    eprint!("{}", report.text());

    let after = std::fs::read(&arena).expect("arena.rs readable");
    let _ = std::fs::remove_file(&lease);
    assert_eq!(
        after, before,
        "the sweep must restore arena.rs byte-for-byte, whatever it measured"
    );
    assert_eq!(report.total, resize::TOTAL);
}
