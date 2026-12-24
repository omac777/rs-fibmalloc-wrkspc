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
        25,
        "five core anchors swept against three batteries (unit witness, level-0 scenario, level-1 core matrix), \
         plus five facade anchors, plus two width anchors swept against two batteries (facade matrix and core \
         scenario), plus the guard anchor swept against the interpreter"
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

/// Mutant names must be unique *within* a round, because `apply_mutant` resolves an edit by its scope key and
/// occurrence inside the round's own table.
///
/// Across rounds the overlap here is intentional and is pinned rather than hidden: `ZEROED` and `ZEROED_SCENARIO`
/// carry the same five core edits on purpose, because the question being measured is whether a second battery kills
/// what the first one does not. Same edit, different oracle, so same name. Any *other* cross-round duplicate is a
/// copy-paste accident and fails.
#[test]
fn zeroed_mutant_names_are_unique_sam() {
    for r in zeroed::all() {
        let names: Vec<&str> = r.mutants.iter().map(|m| m.name).collect();
        let uniq: std::collections::BTreeSet<&str> = names.iter().copied().collect();
        assert_eq!(
            uniq.len(),
            names.len(),
            "round {} has a duplicate mutant name, so a sweep row could not be attributed to one edit",
            r.name
        );
    }

    // And the only allowed cross-round repetitions are the two deliberately re-swept tables: the core edits judged
    // by two batteries, and the width edits judged by two batteries.
    let shared: std::collections::BTreeSet<&str> = zeroed::ZEROED_CORE_MUTANTS
        .iter()
        .chain(zeroed::ZEROED_EDGE.mutants.iter())
        .map(|m| m.name)
        .collect();
    let mut counts: std::collections::BTreeMap<&str, usize> = Default::default();
    for r in zeroed::all() {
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
        "only the core table (two batteries) and the width table (two batteries) may repeat across rounds; \
         unexpected duplicates: {unexpected:?}"
    );
    assert_eq!(
        repeated.len(),
        shared.len(),
        "every shared edit is expected to repeat, so a sweep tier cannot silently drop one of its batteries; \
         got {} of {}",
        repeated.len(),
        shared.len()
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
    for n in [
        "zeroed",
        "zeroed-facade",
        "zeroed-edge",
        "zeroed-scenario",
        "zeroed-width-core",
        "zeroed-core-matrix",
        "zeroed-miri",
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
    let mut runner = mutate::Runner {
        pkg: "fibmalloc".to_string(),
        lib: false,
        ..Default::default()
    };
    sweep_round(r, &mut runner, "zeroed facade");
}

/// The width sweep: the two width edits judged by the breadth matrix, which is what `ZEROED_EDGE` says it does.
///
/// The runner names the matrix target explicitly for the reason recorded on `scenario_only`. A first version set
/// only `lib = false`, which runs every target in `fibmalloc`, and cargo stops at the first failing one: the
/// facade crate's own `tests::alloc_zeroed_clears_the_whole_grant_not_just_the_request` failed first, the matrix
/// binary never ran, and the report credited six breadth cases with kills they did not produce. What exposed it is
/// that the named test lives in `src/lib.rs` (inline `mod tests` at `:971`) rather than in the matrix file - not
/// the `tests::` prefix, which is only what an inline `mod tests` looks like and would read backwards here.
#[test]
fn zeroed_edge_full_sweep_sam() {
    let r = &zeroed::ZEROED_EDGE;
    let mut runner = mutate::Runner {
        pkg: "fibmalloc".to_string(),
        lib: false,
        extra: matrix_target_args(),
        ..Default::default()
    };
    sweep_round(r, &mut runner, "zeroed edge");
}

/// The level-0 scenario sweep: the same five core edits as `zeroed_core_full_sweep_sam`, judged by the core
/// scenario rather than the unit witness. `lib = false` so the integration target runs, which is the point: a
/// 64-byte grant cannot separate a one-page clear from a whole-grant clear, and this sweep measures whether the
/// scenario's wider extent can.
#[test]
fn zeroed_scenario_full_sweep_sam() {
    let r = &zeroed::ZEROED_SCENARIO;
    let mut runner = mutate::Runner::default();
    // Only the scenario binary, not every target in the package.
    scenario_only(&mut runner);
    sweep_round(r, &mut runner, "zeroed scenario");
}

/// The core-altitude width sweep: the two width edits judged by the level-0 scenario instead of the facade matrix.
/// Same isolation rule as the scenario sweep, so the scenario is genuinely the oracle.
#[test]
fn zeroed_width_core_full_sweep_sam() {
    let r = &zeroed::ZEROED_WIDTH_CORE;
    let mut runner = mutate::Runner::default();
    scenario_only(&mut runner);
    sweep_round(r, &mut runner, "zeroed core width");
}

/// The core-altitude breadth sweep: the same five core edits as `zeroed_core_full_sweep_sam`, judged by the
/// level-1 core matrix. This is the round that makes row 5's `B` evidence live at core altitude instead of only
/// at the crust.
///
/// The runner names `uc10_zeroed_test` explicitly for the reason recorded on `scenario_only`: cargo stops at the
/// first failing target and `classify_output` sums the summaries it does see, so an unnamed battery can report a
/// clean total for a matrix binary that never started.
#[test]
fn zeroed_core_matrix_full_sweep_sam() {
    let r = &zeroed::ZEROED_CORE_MATRIX;
    let mut runner = mutate::Runner::default();
    core_matrix_only(&mut runner);
    sweep_round(r, &mut runner, "zeroed core matrix");
}

/// The interpreter sweep. Named without `full_sweep` on purpose: the always-run tier invokes this file with
/// `--skip full_sweep` so no live sweep runs by accident, and this one is slow enough (one Miri build per mutant)
/// that it should be reachable only when asked for. `sweep_round` still refuses to run unless
/// `FIBMALLOC_MUTATE_FULL=1` and the round selector names it, so opting in is deliberate twice over.
///
/// The runner points at the Miri driver rather than at `cargo`, because `Runner::args` cannot express `cargo miri
/// test` (see the module note on `ZEROED_MIRI`). Everything else - the anchor, the classifier, the restore - is the
/// ordinary engine.
#[test]
fn zeroed_miri_battery_sam() {
    let r = &zeroed::ZEROED_MIRI;
    let mut runner = mutate::Runner {
        program: miri_driver(),
        pkg: "fibmalloc-core".to_string(),
        lib: false,
        extra: vec!["--test".to_string(), "uc10_zeroed_miri_sam".to_string()],
    };
    sweep_round(r, &mut runner, "zeroed miri tier");
}

/// Path to the Miri driver binary, as cargo builds it for this crate's tests.
fn miri_driver() -> String {
    env!("CARGO_BIN_EXE_fib-miri-sam").to_string()
}

/// The driver has to be handed what `Runner::args` actually produces, so pin the shape instead of trusting the
/// doc comment. A future change to `args` that moved the leading subcommand would break every Miri round, and a
/// driver that silently passed a wrong argv to cargo would report a build error as a mutant verdict.
#[test]
fn miri_driver_takes_the_runners_own_argv_sam() {
    let runner = mutate::Runner {
        program: miri_driver(),
        pkg: "fibmalloc-core".to_string(),
        lib: false,
        extra: vec!["--test".to_string(), "uc10_zeroed_miri_sam".to_string()],
    };
    let argv = runner.args(&["zeroed_null_answer_writes_through_no_pointer".to_string()]);
    assert_eq!(
        argv[0], "test",
        "the driver rejects anything whose first argument is not `test`, so a change to args() must be a change \
         to the driver too"
    );
    assert!(
        !argv.iter().any(|a| a == "--lib"),
        "--lib would build only the library target and the Miri tier lives under tests/, so the sweep would run \
         an empty battery and report it as a pass"
    );
    let named = argv
        .windows(2)
        .any(|w| w[0] == "--test" && w[1] == "uc10_zeroed_miri_sam");
    assert!(
        named,
        "the Miri round must name its one target, or cargo runs every target and stops at the first failure: {argv:?}"
    );
}

/// The driver's own argument check: a bad argv is an error, not a silent fallback to a hardware run.
#[test]
fn miri_driver_refuses_an_argv_it_cannot_rewrite_sam() {
    let out = std::process::Command::new(miri_driver())
        .arg("build")
        .arg("-p")
        .arg("fibmalloc-core")
        .output()
        .expect("driver is executable");
    assert!(
        !out.status.success(),
        "the driver accepted a non-`test` argv; it would have run `cargo miri build` and reported that as a \
         battery result"
    );
    let text = String::from_utf8_lossy(&out.stderr);
    assert!(
        text.contains("expected argv[1]"),
        "the driver failed without naming the contract it enforces: {text}"
    );
    assert!(
        !text.contains("Undefined Behavior"),
        "a rejected invocation must not look like a Miri finding: {text}"
    );
}

/// The filter rule, same reason as `zeroed_matrix_filters_reach_only_the_matrix_sam`: the interpreter round reads
/// one target's result, so its filter has to resolve to a case in the Miri tier and to nothing anywhere else that
/// the same `cargo miri test` invocation could fail on first.
#[test]
fn zeroed_miri_filter_reaches_only_the_tier_sam() {
    let root = repo_root();
    let tier = std::fs::read_to_string(root.join("fibmalloc-core/tests/uc10_zeroed_miri_sam.rs"))
        .expect("miri tier readable");
    let r = &zeroed::ZEROED_MIRI;
    assert_eq!(r.filters.len(), 1, "one oracle, one filter");
    for f in r.filters {
        assert!(
            tier.lines().any(|l| l.contains("fn ") && l.contains(f)),
            "filter {f:?} matches no test in the Miri tier, so the sweep runs an empty battery and calls the \
             clean result a kill"
        );
        for other in [
            "fibmalloc-core/tests/uc10_zeroed_test.rs",
            "fibmalloc-core/tests/uc_slice_test.rs",
            "fibmalloc-core/src/arena_test.rs",
        ] {
            let text = std::fs::read_to_string(root.join(other)).expect("other battery readable");
            assert_eq!(
                text.lines()
                    .filter(|l| l.contains("fn ") && l.contains(f))
                    .count(),
                0,
                "filter {f:?} also matches a test in {other}, so cargo would stop at whichever target failed \
                 first and the interpreter verdict would be attributed to the wrong battery"
            );
        }
    }
}

/// The level-1 matrix round claims one oracle: every filter must resolve to a case inside
/// `fibmalloc-core/tests/uc10_zeroed_test.rs` and to nothing in `src/`, and no case name may also appear in the
/// level-0 scenario file. If a filter matched a lib-target test, cargo's fail-fast would stop at the lib target,
/// the matrix binary would never run, and the sweep would credit the matrix with kills it did not produce - the
/// masking this lane has already been caught by twice.
#[test]
fn zeroed_matrix_filters_reach_only_the_matrix_sam() {
    let root = repo_root();
    let matrix_path = root.join("fibmalloc-core/tests/uc10_zeroed_test.rs");
    let matrix = std::fs::read_to_string(&matrix_path).expect("core matrix file readable");
    let unit = std::fs::read_to_string(root.join("fibmalloc-core/src/arena_test.rs"))
        .expect("unit file readable");
    let scenario = std::fs::read_to_string(root.join("fibmalloc-core/tests/uc_slice_test.rs"))
        .expect("scenario file readable");
    let r = &zeroed::ZEROED_CORE_MATRIX;
    for f in r.filters {
        let in_matrix = matrix
            .lines()
            .filter(|l| l.contains("fn ") && l.contains(f))
            .count();
        assert!(
            in_matrix >= 1,
            "filter {f:?} matches no case in the core matrix, so the sweep runs an empty battery",
        );
        assert_eq!(
            unit.lines()
                .filter(|l| l.contains("fn ") && l.contains(f))
                .count(),
            0,
            "filter {f:?} also matches a test in src/arena_test.rs, so the lib target would fail first and \
             uc10_zeroed_test would never run",
        );
        // And it must not silently reach the level-0 scenario either, or the two batteries stop being separate.
        assert_eq!(
            scenario
                .lines()
                .filter(|l| l.contains("fn ") && l.contains(f))
                .count(),
            0,
            "filter {f:?} reaches the scenario file too, so the scenario and matrix sweeps would not be \
             measuring different batteries",
        );
    }
    // The matrix is the level-1 battery, so it must actually hold a matrix: several cases, none ignored.
    let cases = matrix
        .lines()
        .filter(|l| l.trim_start().starts_with("fn "))
        .count();
    assert!(
        cases >= 5,
        "the core matrix holds {cases} cases; breadth needs a matrix, not a second scenario"
    );
    assert!(
        !matrix.contains("#[ignore"),
        "the core matrix carries an #[ignore], so a filter match there may not actually run",
    );
}

/// Point the battery at exactly one integration target, and why that is load-bearing.
///
/// `Runner::default()` is `-p fibmalloc-core` with `lib` toggled off, which runs *every* test target in the
/// package. `classify_output` sums the `test result:` lines across them, so a mutant that crashes the scenario
/// binary before libtest prints its own summary is read from the other targets instead: they match the filter
/// zero times, report `0 passed; 0 failed`, and the sweep files the mutant as `BAD-MUT, vacuous run` while the
/// scenario actually segfaulted. Measured by hand: with `c.len` written as `c.len + 1` and `--test uc_slice_test`
/// the run ends in `signal: 11, SIGSEGV`, which the crash arm scores as a runtime kill; without it the same
/// mutant is reported as never having been tested. Naming the target removes the other summaries from the
/// picture, so a crash is the outcome the classifier sees.
fn scenario_only(runner: &mut mutate::Runner) {
    runner.lib = false;
    runner.extra.push("--test".to_string());
    runner.extra.push("uc_slice_test".to_string());
}

/// The core matrix target, named the same way.
fn core_matrix_only(runner: &mut mutate::Runner) {
    runner.lib = false;
    runner.extra.push("--test".to_string());
    runner.extra.push("uc10_zeroed_test".to_string());
}

/// Same rule for the facade crate's breadth matrix: name the one target so its own result is what gets read.
fn matrix_target_args() -> Vec<String> {
    vec!["--test".to_string(), "uc10_calloc_matrix_sam".to_string()]
}

/// The trap that made the first scenario sweep measure nothing, pinned so it cannot come back.
///
/// The harness runs one `cargo test` per mutant, and cargo stops at the first failing test *target*. So if a round
/// that means to judge an integration oracle also filters on a name that matches a lib-target test, the lib target
/// fails first, the integration binary never runs, and the report shows the lib test's kills as if the scenario had
/// produced them. The numbers look clean and mean nothing. Same filter twice is not a second oracle.
///
/// This asserts the scenario round's filters resolve to tests in `tests/` and to nothing inside `src/`, which is
/// the property the round depends on.
#[test]
fn zeroed_scenario_filters_reach_the_integration_target_sam() {
    let unit = repo_root().join("fibmalloc-core/src/arena_test.rs");
    let unit_text = std::fs::read_to_string(&unit).expect("unit witness file readable");
    let scenario = repo_root().join("fibmalloc-core/tests/uc_slice_test.rs");
    let scenario_text = std::fs::read_to_string(&scenario).expect("scenario file readable");
    // Both rounds that claim the scenario as their oracle.
    for r in [&zeroed::ZEROED_SCENARIO, &zeroed::ZEROED_WIDTH_CORE] {
        assert_eq!(
            r.filters.len(),
            1,
            "round {} is meant to have exactly one oracle",
            r.name
        );
        let f = r.filters[0];
        let in_scenario = scenario_text
            .lines()
            .filter(|l| l.contains("fn ") && l.contains(f))
            .count();
        let in_unit = unit_text
            .lines()
            .filter(|l| l.contains("fn ") && l.contains(f))
            .count();
        assert!(
            in_scenario >= 1,
            "round {}: filter {f:?} matches no test in the scenario file, so the sweep runs an empty battery",
            r.name
        );
        assert_eq!(
            in_unit, 0,
            "round {}: filter {f:?} also matches {} test(s) in src/arena_test.rs, so cargo's fail-fast would \
             stop at the lib target and the scenario binary would never run",
            r.name, in_unit
        );
        // And the scenario must be able to run at all: an `#[ignore]`d witness reports as a pass and would make
        // every "kill" a fiction. Kept as file inspection so this tier still runs no cargo, per this file's contract.
        assert!(
            !scenario_text.contains("#[ignore"),
            "the scenario file carries an #[ignore], so a filter match there may not actually run",
        );
    }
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
