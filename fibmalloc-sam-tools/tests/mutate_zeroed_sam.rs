//! Gate: the hand-authored row 5 ZEROED rounds, over `Arena::push_zeroed` and `alloc_zeroed_in`.
//!
//! Same two-tier split as `mutate_alloc_sam.rs`. Everything except the two `*_full_sweep_sam` tests reads files
//! and runs no `cargo`, so it belongs in an ordinary test run. The static tier carries the weight here for the
//! reason this lane already got wrong once: an anchor that matches nothing does not fail, it reports "0 mutants
//! applicable", which reads as a clean sweep and measures nothing. `dry_run` is what turns that into a hard
//! failure, and `zeroed_anchors_are_unique_within_scope_sam` is what catches an anchor that still exists but has
//! drifted out of the function it was meant to edit.
//!
//! Two rounds, two packages: `ZEROED` sweeps `fibmalloc-core --lib` and `ZEROED_FACADE` sweeps `fibmalloc --lib`,
//! so each sweep tier builds its own `Runner` rather than trusting `Runner::default`.

use fibmalloc_sam_tools::mutate;
use fibmalloc_sam_tools::mutate_rounds_zeroed as zeroed;

use mutate::{
    Mutant, Report, Status, apply_mutant, dry_run, full_sweeps_enabled, options_from_env,
    repo_root, round_selected, sweep,
};

/// The always-run tier, for both rounds: scopes resolve against the current sources, every anchor applies, and
/// the round stays honest about its size.
#[test]
fn zeroed_rounds_resolve_against_the_current_source_sam() {
    let root = repo_root();
    let paths: Vec<std::path::PathBuf> = zeroed::all()
        .iter()
        .flat_map(|r| r.files.iter().map(|f| root.join(f.path)))
        .collect();
    let before: Vec<Vec<u8>> = paths
        .iter()
        .map(|p| std::fs::read(p).expect("round file readable"))
        .collect();

    for r in zeroed::all() {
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
            "the gate must leave {} byte-identical",
            p.display()
        );
    }
}

/// TOTAL has to track the tables, and neither round may claim an equivalence it has not proven. Every mutant is
/// expected to be killable by a witness that exists; a survivor is a gap, and the sweep is supposed to say so.
#[test]
fn zeroed_expectations_are_recorded_and_stated_sam() {
    assert_eq!(
        zeroed::TOTAL,
        12,
        "seven core anchors plus five facade anchors"
    );
    for r in zeroed::all() {
        assert_eq!(
            zeroed::TOTAL,
            zeroed::all().iter().map(|x| x.mutants.len()).sum::<usize>(),
            "TOTAL must track the tables"
        );
        assert_eq!(
            Mutant::count_equiv(r.mutants),
            0,
            "round {} claims no mutant is unkillable by any input; a survivor is a battery gap, not an \
             equivalence",
            r.name
        );
        assert_eq!(
            Mutant::count_compile(r.mutants),
            0,
            "round {} claims no edit is unrepresentable in the type system",
            r.name
        );
        assert_eq!(
            r.classify,
            mutate::Classify::Runtime,
            "round {} is scored by runtime test outcomes",
            r.name
        );
        assert!(
            r.neuter.is_none(),
            "no confirming pass is defined for round {}",
            r.name
        );
    }
}

#[test]
fn zeroed_mutant_names_are_unique_sam() {
    let names: Vec<&str> = zeroed::all()
        .iter()
        .flat_map(|r| r.mutants.iter().map(|m| m.name))
        .collect();
    let uniq: std::collections::BTreeSet<&str> = names.iter().copied().collect();
    assert_eq!(
        uniq.len(),
        names.len(),
        "duplicate mutant name across the row 5 rounds"
    );
}

/// The anchor rule that the earlier draft of this sweep violated: each `old` must occur exactly once *inside its
/// scope*. Whole-file uniqueness is not required and is sometimes false - `return Chunk::EMPTY;` appears 13 times
/// in `arena.rs` - so this asserts the in-body count, which is what `apply_mutant` respects when it resolves the
/// mutant's target and edits inside that span.
#[test]
fn zeroed_anchors_are_unique_within_scope_sam() {
    let root = repo_root();
    for r in zeroed::all() {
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
/// is derived from the resolved span, not from a literal line range, so it survives the file growing.
#[test]
fn zeroed_mutants_all_apply_and_are_not_no_ops_sam() {
    let root = repo_root();
    for r in zeroed::all() {
        let view = r.select_targets(&[]);
        for m in &view.mutants {
            let text =
                std::fs::read_to_string(root.join(r.files[0].path)).expect("round file readable");
            let a = apply_mutant(&view, &text, m)
                .unwrap_or_else(|e| panic!("{:?} must apply: {e}", m.name));
            assert_ne!(a.text, text, "{:?} changed nothing", m.name);
            let t = view
                .target(m.target)
                .expect("every mutant names a scope that exists");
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

/// The parity contract: the row 5 rounds must not disturb the generated catalogue's numbers.
#[test]
fn zeroed_rounds_are_not_counted_in_the_generated_catalogue_sam() {
    let names: Vec<&str> = fibmalloc_sam_tools::mutate_rounds::all()
        .iter()
        .map(|r| r.name)
        .collect();
    for n in ["zeroed", "zeroed-facade", "zeroed-edge"] {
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

/// The core sweep. Opt-in, and it refuses to run on a tree another sweep owns.
#[test]
fn zeroed_core_full_sweep_sam() {
    let r = &zeroed::ZEROED;
    let mut runner = mutate::Runner::default();
    sweep_round(r, &mut runner, "zeroed core");
}

/// The facade sweep. `lib = false` is deliberate: `--lib` excludes `fibmalloc/tests/`, and the UC-10 integration
/// witnesses are the ones that assert the answers several facade mutants break. A first sweep ran with `--lib`
/// and reported three survivors, which measured the battery's scope rather than the code.
#[test]
fn zeroed_facade_full_sweep_sam() {
    let r = &zeroed::ZEROED_FACADE;
    let mut runner = mutate::Runner::default();
    runner.pkg = "fibmalloc".to_string();
    runner.lib = false;
    sweep_round(r, &mut runner, "zeroed facade");
}

/// The width sweep: edits the core file, judged by the breadth battery for the reason given on `ZEROED_EDGE`. A
/// 64-byte grant cannot separate a one-page clear from a whole-grant clear, so the core unit witness is the wrong
/// oracle for these two and the matrix is the right one.
#[test]
fn zeroed_edge_full_sweep_sam() {
    let r = &zeroed::ZEROED_EDGE;
    let mut runner = mutate::Runner::default();
    runner.pkg = "fibmalloc".to_string();
    runner.lib = false;
    sweep_round(r, &mut runner, "zeroed edge");
}

/// Shared sweep body: lease, preconditions, one round, byte-exact restore asserted whatever it measured.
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
    let file = root.join(r.files[0].path);
    let before = std::fs::read(&file).expect("round file readable");
    assert!(
        !before
            .windows(b"// mutated:".len())
            .any(|w| w == b"// mutated:"),
        "{} already carries a mutation marker; another sweep owns this tree",
        r.files[0].path
    );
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

    let after = std::fs::read(&file).expect("round file readable");
    let _ = std::fs::remove_file(&lease);
    assert_eq!(
        after, before,
        "the sweep must restore {} byte-for-byte, whatever it measured",
        r.files[0].path
    );
    assert_eq!(report.total, r.mutants.len(), "the report saw every mutant");
}
