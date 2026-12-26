//! Mutation battery: the hand-authored row 5 ZEROED rounds, over `Arena::push_zeroed` and `alloc_zeroed_in`.
//!
//! Same two-tier split as `mutate_alloc_sam.rs`. Everything except the two `*_full_sweep_sam` tests reads files
//! and runs no `cargo`, so it belongs in an ordinary test run. The static tier carries the weight here for the
//! reason this round already got wrong once: an anchor that matches nothing does not fail, it reports "0 mutants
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
            "the battery must leave {} byte-identical",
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

/// The runner each zeroed round is swept with, in one place.
///
/// The gate in [`zeroed_evidence_closes_row_5_sam`] has to reconstruct the command string the report recorded,
/// and if this table and the sweep entry points disagree the gate rejects a report the sweep legitimately wrote.
/// That is not hypothetical: writing the runners out a second time inside the gate first produced `--lib` where
/// the sweep had recorded `--test uc10_zeroed_test`, which would have failed row 5 on a clean tree. Deriving
/// both sides from here means a round can only be swept one way.
fn runner_for(name: &str) -> mutate::Runner {
    let mut runner = mutate::Runner::default();
    match name {
        // Facade and edge rounds run against the `fibmalloc` crate, not the core lib.
        "zeroed-facade" => {
            runner.pkg = "fibmalloc".to_string();
            runner.lib = false;
        }
        "zeroed-edge" => {
            runner.pkg = "fibmalloc".to_string();
            runner.lib = false;
            runner = runner.with_target("uc10_calloc_matrix_sam");
        }
        "zeroed-scenario" | "zeroed-width-core" => scenario_only(&mut runner),
        "zeroed-core-matrix" => core_matrix_only(&mut runner),
        "zeroed-miri" => {
            runner.program = miri_driver();
            runner.pkg = "fibmalloc-core".to_string();
            runner.lib = false;
            runner = runner.with_target("uc10_zeroed_miri_sam");
        }
        // The core round is the plain `--lib` default.
        _ => {}
    }
    runner
}

/// The core sweep. Opt-in, and it refuses to run on a tree another sweep owns.
#[test]
fn zeroed_core_full_sweep_sam() {
    let r = &zeroed::ZEROED;
    let mut runner = runner_for(r.name);
    sweep_round(r, &mut runner, zeroed::ZEROED.name);
}

/// The facade sweep. `lib = false` is deliberate: `--lib` excludes `fibmalloc/tests/`, and the UC-10 integration
/// witnesses are the ones that assert the answers several facade mutants break. A first sweep ran with `--lib`
/// and reported three survivors, which measured the battery's scope rather than the code.
#[test]
fn zeroed_facade_full_sweep_sam() {
    let r = &zeroed::ZEROED_FACADE;
    let mut runner = runner_for(r.name);
    sweep_round(r, &mut runner, zeroed::ZEROED_FACADE.name);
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
    let mut runner = runner_for(r.name);
    sweep_round(r, &mut runner, zeroed::ZEROED_EDGE.name);
}

/// The level-0 scenario sweep: the same five core edits as `zeroed_core_full_sweep_sam`, judged by the core
/// scenario rather than the unit witness. `lib = false` so the integration target runs, which is the point: a
/// 64-byte grant cannot separate a one-page clear from a whole-grant clear, and this sweep measures whether the
/// scenario's wider extent can.
#[test]
fn zeroed_scenario_full_sweep_sam() {
    let r = &zeroed::ZEROED_SCENARIO;
    let mut runner = runner_for(r.name);
    sweep_round(r, &mut runner, zeroed::ZEROED_SCENARIO.name);
}

/// The core-altitude width sweep: the two width edits judged by the level-0 scenario instead of the facade matrix.
/// Same isolation rule as the scenario sweep, so the scenario is genuinely the oracle.
#[test]
fn zeroed_width_core_full_sweep_sam() {
    let r = &zeroed::ZEROED_WIDTH_CORE;
    let mut runner = runner_for(r.name);
    sweep_round(r, &mut runner, zeroed::ZEROED_WIDTH_CORE.name);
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
    let mut runner = runner_for(r.name);
    sweep_round(r, &mut runner, zeroed::ZEROED_CORE_MATRIX.name);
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
    let mut runner = runner_for(r.name);
    sweep_round(r, &mut runner, zeroed::ZEROED_MIRI.name);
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
        ..Default::default()
    }
    .with_target("uc10_zeroed_miri_sam");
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
/// masking already caught twice.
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
    // The evidence file is named from `r.name`, so a caller that passes a different label is filing a round's
    // report under a name no checker can resolve. Checked before the lease is taken so a mismatch costs nothing.
    assert_eq!(label, r.name, "the report name must match the round label");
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
    // Evidence before the checks, and before the file is re-read, so it lands while the lease is still held. A
    // sweep that measured something awkward has to leave its report behind: discarding the evidence of a failure
    // is how a row ends up argued instead of measured. This is the gap that left rows 1-5 unreproducible, since
    // `report.text()` on stderr dies with the test run.
    let text = evidence_text(r, runner, &report);
    let path = fibmalloc_sam_tools::evidence::write_unique(r.name, &text);
    assert_eq!(
        path.parent().map(|p| p.to_path_buf()),
        Some(fibmalloc_sam_tools::evidence::evidence_dir()),
        "reports must land beside the battery, not under repo_root()"
    );
    eprintln!("evidence: {}", path.display());

    let after = std::fs::read(&file).expect("round file readable");
    assert_eq!(
        after, before,
        "the sweep must restore {} byte-for-byte, whatever it measured",
        r.files[0].path
    );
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
/// The union gate this note asked for is [`zeroed_evidence_closes_row_5_sam`]: it reads the committed reports,
/// fails rather than skips when one is absent, and cross-checks tallies against the round tables.
#[test]
fn zeroed_evidence_naming_matches_round_labels_sam() {
    let stamp = "20260101-000000";
    let rounds = zeroed::all();
    // A floor, not an exact count: a lane that adds a round must not read its own addition as a failure here.
    assert!(
        rounds.len() >= 7,
        "expected at least 7 rounds in the zeroed table, got {}",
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
        // The round-name legality asserts above exist because a declared table must not be able to
        // produce a colliding name; this is the other half. `matches_report_name` is the shared
        // decomposition of the name `report_name` builds, so this cell asks the same question the
        // picker asks instead of re-spelling the prefix strip, the `.txt` strip and the digit test.
        // A hand-rolled version of that decomposition is how three tiers ended up disagreeing about
        // which files count as reports at all.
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
            .strip_prefix("zeroed::")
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
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/mutate_zeroed_sam.rs");
    std::fs::read_to_string(path).expect("this test file is readable")
}

/// The third argument of every `sweep_round` call site, taken from the file's own text.
///
/// Comments are dropped and string contents are blanked first, then arguments are split on balanced parentheses.
/// Each of those choices removes a way the scan could lie: a line-based grep reads a call rustfmt wrapped across
/// lines as absent; an unstripped scan matches the `sweep_round(` that appears in this file's prose and in the
/// scanner's own comparison literal; and blanking string contents is what turns a prose label such as
/// "zeroed core" into the empty literal the caller rejects. Lifetimes are not char literals, so a `'` followed by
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

/// Two sweeps of one round must not be interchangeable to a reader.
///
/// Run against a scratch directory rather than the committed tree, so it asserts behaviour instead of history and
/// leaves nothing behind for a later lane to clean up. This is the property the rows depend on once their sweeps
/// have been re-run: the older report stays on disk as the record, and a reader resolves the round to the newest.
#[test]
fn zeroed_newest_report_wins_and_the_older_stays_unread_sam() {
    let dir = std::env::temp_dir().join(format!(
        "fibmalloc-zeroed-evidence-sam-{}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).expect("scratch dir");
    for r in zeroed::all() {
        let round = r.name;
        let older = fibmalloc_sam_tools::evidence::report_path(&dir, round, "20260101-000000");
        let newer = fibmalloc_sam_tools::evidence::report_path(&dir, round, "20260102-000000");
        std::fs::write(&older, "older sweep").expect("older report");
        std::fs::write(&newer, "newer sweep").expect("newer report");
        assert_eq!(
            fibmalloc_sam_tools::evidence::newest_report(&dir, round).as_deref(),
            Some(newer.as_path()),
            "{round}: a reader must get the latest sweep, not whichever file the directory walk reached first"
        );
        assert_eq!(
            fibmalloc_sam_tools::evidence::resolve_report(&dir, round),
            newer,
            "{round}: resolve_report must prefer a stamped run over the legacy bare name"
        );
        // Both stay on disk: a re-run preserves what it supersedes, so a corrected label is distinguishable from
        // quietly rewritten history.
        assert!(
            older.exists(),
            "{round}: the superseded report was destroyed"
        );
        // A labelled run carrying a *newer* stamp still never wins, which is what the case split buys.
        let labelled =
            fibmalloc_sam_tools::evidence::labelled_path(&dir, round, "PRE", "20260103-000000");
        std::fs::write(&labelled, "labelled pre-correction run").expect("labelled report");
        assert_eq!(
            fibmalloc_sam_tools::evidence::newest_report(&dir, round).as_deref(),
            Some(newer.as_path()),
            "{round}: a labelled superseded run was auto-selected as the report that closes the row"
        );
    }
    std::fs::remove_dir_all(&dir).expect("scratch removed");
}

/// Row 5's closure gate: seven rounds back one promise, each checked against its own artifact.
///
/// The same edit is judged by different oracles (core unit tests, facade tests, the level-0 scenario, the level-1
/// matrix, the C child, Miri), and a survivor in one battery is not a gap when another battery kills it. So a
/// round may report a survivor only if a *sibling round's committed report* kills that same edit. Exemptions are
/// read out of those files rather than hand-written, because a hand-written list goes stale silently: delete the
/// sibling's test and a hardcoded exemption keeps the row green with nothing left behind it.
///
/// `zeroed-miri` is checked separately. Its runner is the Miri driver, not `cargo`, so the recorded command is not
/// reconstructible from a `Runner` and is instead required to name the driver it actually ran.
#[test]
fn zeroed_evidence_closes_row_5_sam() {
    let root = repo_root();
    let dir = fibmalloc_sam_tools::evidence::evidence_dir();
    let committed = |name: &str| -> Option<fibmalloc_sam_tools::evidence::Committed> {
        let p = fibmalloc_sam_tools::evidence::resolve_report(&dir, name);
        p.is_file().then(|| {
            fibmalloc_sam_tools::evidence::parse_report(&std::fs::read_to_string(&p).expect("readable report"))
        })
    };

    // Rounds that run through `cargo`, each with the runner that swept it.
    // The rounds, taken in the order the tier's own declarations list them. Runners come from `runner_for`, the
    // single place a zeroed round's command is described, which is what the sweep entry points use too.
    let cargo_rounds: &[&mutate::Round] = &[
        &zeroed::ZEROED,
        &zeroed::ZEROED_CORE_MATRIX,
        &zeroed::ZEROED_SCENARIO,
        &zeroed::ZEROED_WIDTH_CORE,
        &zeroed::ZEROED_FACADE,
        &zeroed::ZEROED_EDGE,
    ];

    // Kills per round, taken from the files, so the exemption below is evidence and not assertion.
    let kills: Vec<Vec<String>> = cargo_rounds
        .iter()
        .map(|r| {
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
    let mut absorb = |ev: &fibmalloc_sam_tools::evidence::Committed| {
        for (n, s, _) in &ev.verdicts {
            if !union_seen.iter().any(|x| x == n) {
                union_seen.push(n.clone());
            }
            if fibmalloc_sam_tools::evidence::Committed::is_kill(s) && !union_killed.iter().any(|x| x == n) {
                union_killed.push(n.clone());
            }
        }
    };

    for (i, r) in cargo_rounds.iter().enumerate() {
        let runner = runner_for(r.name);
        let ev = match committed(r.name) {
            Some(ev) => ev,
            None => {
                assert!(
                    mutate::full_sweeps_enabled(),
                    "no committed report at {}: row 5 cites round {:?} and nothing on disk records it. Run \
                     FIBMALLOC_MUTATE_FULL=1 cargo test -p fibmalloc-sam-tools --test mutate_zeroed_sam -- \
                     --test-threads=1, which writes evidence-sam/, then commit the reports.",
                    fibmalloc_sam_tools::evidence::resolve_report(&dir, r.name).display(),
                    r.name
                );
                return; // a sweep in this process is about to write it
            }
        };
        // Excuse this round's survivors only where a sibling round's file kills the same edit.
        let allow: Vec<&str> = ev
            .survivor_names()
            .into_iter()
            .filter(|n| kills.iter().enumerate().any(|(j, ks)| j != i && ks.iter().any(|k| k == *n)))
            .collect();
        let checked = fibmalloc_sam_tools::evidence::gate(r, &runner, &allow, &root, &[]);
        absorb(&checked);
    }

    // Miri: identity and tally, command required to name the driver.
    match committed(zeroed::ZEROED_MIRI.name) {
        Some(ev) => {
            assert!(
                ev.command.contains("miri"),
                "the miri report's command does not name the driver: {:?}",
                ev.command
            );
            let problems = fibmalloc_sam_tools::evidence::closure_problems(
                &ev,
                zeroed::ZEROED_MIRI.name,
                &fibmalloc_sam_tools::evidence::table_of(zeroed::ZEROED_MIRI.mutants),
                &[],
                &root,
                &zeroed::ZEROED_MIRI.files.iter().map(|f| f.path).collect::<Vec<_>>(),
            );
            assert!(
                problems.is_empty(),
                "the miri report does not close its part of row 5:\n{}",
                problems.join("\n")
            );
            absorb(&ev);
        }
        None => assert!(
            mutate::full_sweeps_enabled(),
            "no committed miri report for row 5"
        ),
    }

    // Sweeps and distinct edits are counted from the rounds themselves, not from a number in a comment. The
    // first version of this gate asserted 13 distinct edits because that was the figure in the backfill note;
    // the tables carry 25 sweeps over 12 names, so the assertion was a claim about prose, and it would have
    // failed a correct sweep rather than describing the evidence. `union_seen` is what the reports actually
    // record, so it is compared against the union of the round tables rather than a remembered total.
    let declared: Vec<&str> = {
        let mut v: Vec<&str> = cargo_rounds
            .iter()
            .chain(std::iter::once(&&zeroed::ZEROED_MIRI))
            .flat_map(|r| r.mutants.iter().map(|m| m.name))
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    };
    let sweeps: usize = cargo_rounds
        .iter()
        .chain(std::iter::once(&&zeroed::ZEROED_MIRI))
        .map(|r| r.mutants.len())
        .sum();
    assert_eq!(
        union_seen.len(),
        declared.len(),
        "the committed reports cover {} distinct edits, the seven rounds declare {}: {union_seen:?}",
        union_seen.len(),
        declared.len()
    );
    assert_eq!(
        sweeps, 25,
        "row 5 is described as 25 sweeps over its batteries; the round tables now declare {sweeps}"
    );
    let uncovered: Vec<&String> = union_seen.iter().filter(|n| !union_killed.contains(n)).collect();
    assert!(
        uncovered.is_empty(),
        "row 5 cannot close: {uncovered:?} survive every battery that swept them"
    );
}
