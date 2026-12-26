//! Mutation battery: the hand-authored row 8 PRE-WARM rounds, over the arena's provisioning path.
//!
//! Same two-tier split as `mutate_teardown_sam.rs`: everything except the `*_full_sweep_sam` tests reads files and
//! runs no `cargo`, so it belongs in an ordinary test run; the live sweeps rebuild once per mutant and are opt-in
//! through `FIBMALLOC_MUTATE_FULL=1`. This is the battery that has to pass before dashboard row 8 moves from 50 to
//! 100. Row 8 sat at 50 because a green `Arena::boot` unit test proves the memo and the one-window bound but proves
//! nothing about the *shape* UC-13 is actually about. The shipped riscv64 profile sets `BYTES_PER_WORKER = 0`, so
//! `INITIAL_WINDOWS` folds to the constant `1`, `CLASS_DEMAND` is all zeros so the inner demand-fill body is never
//! entered, and the provisioning loop runs exactly once. A test that only checks "after boot the count is 1 and the
//! flag is set" passes against a `boot` whose whole provisioning curve was transcribed wrong, because the wrong
//! curve still yields 1 at the shipped budget. That is the gap this battery closes: the byte-budget curve is lifted
//! out of the folded constant into a real `const fn initial_windows(bytes)`, so the [c47] division, the off-by-one
//! bias, the base window, and the zero-arm can all be attacked and killed, and the boot/reserve_run/allocate edits
//! are attacked against three separate batteries.
//!
//! Five rounds. Three of them (`prewarm-core`, `prewarm-scenario`, `prewarm-matrix`) sweep the same twelve core edits
//! (ten inside `boot`/`reserve_run`, two at `allocate`'s auto-boot call site) against three different batteries - the
//! arena unit tests, the level-0 UC-13 scenario, and the level-1 pre-warm matrix. A fourth (`prewarm-budget`) sweeps
//! six edits inside `initial_windows` against the config test module, and a fifth (`prewarm-facade`) sweeps the two
//! `Heap::boot` route edits against the facade's inline module. The split is load-bearing: the edit `boot ignores
//! the memo flag` survives in the unit battery (both loops are already at their bounds after a first boot, so re-
//! entering them changes no field a unit test reads) and is killed only by matrix cell `c03`, which hand-sets the
//! cursor pair before the second boot and asserts it is untouched. If the three core rounds ran as one, that survivor
//! would be indistinguishable from a passing row, exactly the false-green the row split exists to refuse.
//!
//! # The traps the static tier is written against
//!
//! * An anchor that matches nothing does not fail; it reports "0 mutants applicable", which reads as a clean sweep
//!   and measures nothing. `dry_run` turns that into a hard failure, and `prewarm_anchors_are_unique_within_scope_sam`
//!   catches an anchor that still exists but has drifted out of the function it was meant to edit. That test is the
//!   reason the row exists at all: `pub fn boot(&mut self) -> bool {` and `pub fn new() -> Self {` are the two
//!   ambiguity traps here, and the scope resolution is verified rather than trusted.
//! * A filter that matches nothing is a silent no-op, so every filter is checked against the test names that exist in
//!   the battery it is passed to, and the three core batteries' filters are checked for *disjointness*: cargo stops at
//!   the first failing target, so a filter that reached both binaries would let one level be credited with the
//!   other's kills.
//! * A filter that matches only an `#[ignore]`d cell reports a pass, which would book a kill that never ran. The
//!   pre-warm matrix has no ignored cells (its six cases are all deterministic state/bytes/memo reads - there is no
//!   RSS witness in this row, so the row-9 exclusion trap does not arise); `prewarm_matrix_has_no_ignored_cells_sam`
//!   pins that so a future RSS cell added here cannot silently enter a live filter.
//! * An `[equiv]` label is a claim resting on source facts, not a result, so each premise is re-read from the sources
//!   (`prewarm_equiv_premises_stay_true_sam`) and a premise that stops holding fails the battery rather than leaving a
//!   survivor half-explained. Row 7 found a `[compile]` label claimed on eight edits that all compiled, which silently
//!   inflated that row; here exactly ONE edit carries `[compile]` - the `zero-budget else arm returns 0` edit, which
//!   breaks the const-evaluated `assert!(INITIAL_WINDOWS == 1, "[c300]")` - and `prewarm_compile_claim_is_measured_sam`
//!   pins that it lands on a real const assert whose value that arm feeds, so a bogus future label fails here first.
//!
//! # Why the canned sweep here is hermetic
//!
//! `mutate_usage_sam` runs its canned-output sweep against `repo_root()`, so the engine's `sweep` writes the real
//! `arena.rs` transiently (mutate, "run", restore) while sibling tests in the same binary are reading those files for
//! their own anchor checks. That is a self-race: it is why row 7's battery flakes at high `--test-threads`. This row
//! avoids it by pointing the canned sweep at a throwaway copy of only the files the round edits, built under the
//! process temp dir and removed at the end, so no live test ever observes a mutated source.

use fibmalloc_sam_tools::mutate;
use fibmalloc_sam_tools::mutate_rounds_prewarm as prewarm;

use mutate::{
    Classify, Mutant, Report, Scripted, Status, apply_mutant, block_len, dry_run,
    full_sweeps_enabled, options_from_env, repo_root, round_selected, sweep,
};

/// A throwaway tree containing only the files `r` edits, under a unique per-process temp dir. The canned sweep
/// writes here, never at `repo_root()`, so it cannot race the parallel file-reading tests that check the real tree.
fn hermetic_copy(r: &mutate::Round) -> std::path::PathBuf {
    let real = repo_root();
    let dir = std::env::temp_dir().join(format!(
        "fib-prewarm-canned-{}-{}",
        std::process::id(),
        r.name
    ));
    let _ = std::fs::remove_dir_all(&dir);
    for f in r.files {
        let src = real.join(f.path);
        let dst = dir.join(f.path);
        std::fs::create_dir_all(dst.parent().expect("parent")).expect("mkdir");
        std::fs::copy(&src, &dst).unwrap_or_else(|e| panic!("copy {}: {e}", src.display()));
    }
    dir
}

/// The always-run tier, for all five rounds: scopes resolve against the current sources, every anchor applies, and
/// each round stays honest about its size. The dry run is hermetic, and the real tree is asserted byte-identical at
/// the end because nothing in this tier should touch it.
#[test]
fn prewarm_rounds_resolve_against_the_current_source_sam() {
    let root = repo_root();
    let paths: Vec<std::path::PathBuf> = prewarm::all()
        .iter()
        .flat_map(|r| r.files.iter().map(|f| root.join(f.path)))
        .collect();
    let before: Vec<Vec<u8>> = paths
        .iter()
        .map(|p| std::fs::read(p).expect("round file readable"))
        .collect();

    for r in prewarm::all() {
        for t in r.targets {
            assert!(
                t.sig.contains("fn "),
                "round {} scope {:?} is not signature-shaped: {:?}",
                r.name,
                t.key,
                t.sig
            );
            assert!(
                t.file < r.files.len(),
                "round {} scope {:?} names file index {} but the round carries {} file(s)",
                r.name,
                t.key,
                t.file,
                r.files.len()
            );
        }
        assert!(
            !r.filters.is_empty(),
            "round {} has no test filter, so a sweep would run the whole suite per mutant",
            r.name
        );
        assert_eq!(
            r.files.len(),
            1,
            "round {} edits {} files; one file per round is what makes a survivor attributable",
            r.name,
            r.files.len()
        );

        let view = r.select_targets(&[]);
        assert_eq!(
            view.mutants.len(),
            r.mutants.len(),
            "round {}: selecting all scopes must keep every mutant",
            r.name
        );

        // Dry-run the copy, so no live reader can see a tree the harness is holding.
        let tmp = hermetic_copy(r);
        let rep =
            dry_run(&view, &tmp).unwrap_or_else(|e| panic!("round {} dry run failed: {e}", r.name));
        std::fs::remove_dir_all(&tmp).expect("temp removed");
        assert_eq!(
            rep.total,
            r.mutants.len(),
            "round {}: the dry run saw a different number of mutants than the table",
            r.name
        );
        assert_eq!(
            rep.invalid,
            0,
            "round {}: {} mutant(s) are not applicable against the current source (an edit to the target moved an \
             anchor):\n{}",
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
            "the static tier must leave {} byte-identical",
            p.display()
        );
    }
}

/// The row's arithmetic, stated as numbers and pinned to the tables. Twenty distinct edits ride forty-four sweeps:
/// twelve core edits x three batteries (unit, scenario, matrix) plus six budget edits x one battery plus two facade
/// edits x one battery. `TOTAL` counts *edits* (twenty); the sweep count (forty-four) is what the batteries record.
/// The two answer different questions and conflating them is how a row claims a breadth it did not measure, so both
/// are asserted, and `expected_sweeps()` (which folds the three-battery x core-edit product) must equal the summed
/// table lengths.
#[test]
fn prewarm_expectations_are_recorded_sam() {
    assert_eq!(
        prewarm::PREWARM_CORE_MUTANTS.len(),
        12,
        "twelve core edits: eight arms of `boot` (the gate, the memo read, the memo write, two provisioning-loop \
         bounds, two demand-loop bounds, the per-class reset, the wrong-class index), one `reserve_run` arm (the \
         advance_window guard), and two `allocate` arms (the auto-boot guard, the auto-boot condition)"
    );
    assert_eq!(
        prewarm::PREWARM_BUDGET_MUTANTS.len(),
        6,
        "six budget edits: divisor, off-by-one bias, base window, zero-budget else arm, zero-budget guard inverted, \
         zero-budget guard as the unsigned-equal `> 0` form"
    );
    assert_eq!(
        prewarm::PREWARM_FACADE_MUTANTS.len(),
        2,
        "two facade edits: the forward to the arena, and the inversion of its answer"
    );
    assert_eq!(
        prewarm::TOTAL,
        12 + 6 + 2,
        "TOTAL counts distinct edits (twenty), each counted once"
    );
    assert_eq!(
        prewarm::expected_sweeps(),
        12 * 3 + 6 + 2,
        "44 sweeps: twelve core edits x three batteries + six budget x one + two facade x one"
    );
    assert_eq!(
        prewarm::all()
            .iter()
            .map(|r| r.mutants.len())
            .sum::<usize>(),
        prewarm::expected_sweeps(),
        "the sum of the five round tables equals the row's sweep count"
    );

    // Label totals, per table: a label added to the wrong table or dropped from one fails here.
    let equiv: Vec<&str> = prewarm::all()
        .iter()
        .flat_map(|r| r.equivalence_names())
        .filter(|n| {
            matches!(
                *n,
                "boot skips the owner gate"
                    | "demand loop skips the per-class hint_filled reset"
                    | "demand read indexes the wrong class"
                    | "zero-budget guard replaced with a value-equal form"
            )
        })
        .collect::<std::collections::BTreeSet<&str>>()
        .into_iter()
        .collect();
    assert_eq!(
        equiv.len(),
        4,
        "four distinct equivalence edits: one core gate + two core demand-loop + one budget zero-guard; each for a \
         reason `prewarm_equiv_premises_stay_true_sam` re-reads"
    );
    let core_equiv: Vec<&str> = prewarm::PREWARM_CORE_MUTANTS
        .iter()
        .filter(|m| m.labels.equiv)
        .map(|m| m.name)
        .collect();
    assert_eq!(
        core_equiv,
        vec![
            "boot skips the owner gate",
            "demand loop skips the per-class hint_filled reset",
            "demand read indexes the wrong class",
        ],
        "the core table carries exactly three `[equiv]` edits"
    );
    let budget_equiv: Vec<&str> = prewarm::PREWARM_BUDGET_MUTANTS
        .iter()
        .filter(|m| m.labels.equiv)
        .map(|m| m.name)
        .collect();
    assert_eq!(
        budget_equiv,
        vec!["zero-budget guard replaced with a value-equal form"],
        "the budget table carries exactly one `[equiv]` edit, the `bytes != 0` -> `bytes > 0` rewrite"
    );
    assert!(
        prewarm::PREWARM_FACADE_MUTANTS
            .iter()
            .all(|m| !m.labels.equiv),
        "no facade edit is claimed equivalent: both are killed by the same witness"
    );

    // Exactly one `[compile]` label, on the budget table's else-arm edit. Row 7's mistake was claiming the type
    // system refused eight edits when all eight compiled; `prewarm_compile_claim_is_measured_sam` re-derives the
    // one claim here from the const assert it actually breaks. No core or facade edit is a compile claim - each
    // core edit is a shape the port can build, and killing it is the runtime tests' job, not the type system's.
    assert_eq!(
        Mutant::count_compile(prewarm::PREWARM_BUDGET_MUTANTS),
        1,
        "one budget edit is claimed to fail to build (the zero-budget else arm, which breaks [c300])"
    );
    assert_eq!(
        Mutant::count_compile(prewarm::PREWARM_CORE_MUTANTS),
        0,
        "no core edit is claimed to fail to build"
    );
    assert_eq!(
        Mutant::count_compile(prewarm::PREWARM_FACADE_MUTANTS),
        0,
        "no facade edit is claimed to fail to build"
    );

    // Swept equivalence rows: three distinct core equivalences ride three batteries = 9, plus the budget table's
    // single equivalence rides one battery = 1, plus zero facade equivalences. Ten swept equivalence rows over four
    // distinct edits.
    assert_eq!(
        prewarm::all()
            .iter()
            .map(|r| Mutant::count_equiv(r.mutants))
            .sum::<usize>(),
        3 * 3 + 1,
        "three core equivalences x three core batteries + one budget equivalence x one battery"
    );
}

/// Every mutant has to actually change the file, and change it inside the function its scope names. The bound comes
/// from the resolved span, not a literal line range, so it survives the file growing.
#[test]
fn prewarm_mutants_all_apply_and_are_not_no_ops_sam() {
    let root = repo_root();
    for r in prewarm::all() {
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

/// Each `old` must occur exactly once *inside its scope*. Whole-file uniqueness is not required and is not the
/// point: the engine resolves the target's span and edits inside it, so an anchor that is unique in the file but
/// lands outside its named function, or an anchor that appears twice inside one body, is an edit that would hit the
/// wrong arm or nothing at all. `let _access = self.gate.acquire();` is the case the scope exists for: five times
/// file-wide, once inside `boot`. And `pub fn boot(&mut self) -> bool {` is the scope-name case: `boot` and `new`
/// would both resolve `pub fn new() -> Self {` ambiguously (two `fn new` in the file), so the row uses the distinct
/// `pub fn boot(&mut self) -> bool {` for the boot scope and `pub fn allocate(&mut self, n: usize) -> Chunk {` for
/// the allocate scope, and this test verifies both spans are unique and contain exactly one of each scoped anchor.
#[test]
fn prewarm_anchors_are_unique_within_scope_sam() {
    let root = repo_root();
    for r in prewarm::all() {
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
                    "round {}: anchor {:?} appears {} times in the {} body, so occ={} could land on the wrong arm \
                     (scope resolves to lines {}-{})",
                    r.name, m.old, n, t.key, m.occ, span.start_line, span.end_line
                );
            }
        }
    }
}

/// The scope has to be doing real work where it is the only thing that separates an edit, and be harmless where the
/// anchor is already unique. Both directions are pinned, so a future edit that makes one of these anchors unique
/// (or duplicates another) fails here instead of silently changing what a scope means.
#[test]
fn prewarm_scope_separation_is_measured_not_assumed_sam() {
    let root = repo_root();
    let arena = std::fs::read_to_string(root.join(prewarm::CORE.path)).expect("core readable");
    let config = std::fs::read_to_string(root.join(prewarm::CONFIG.path)).expect("config readable");
    let facade = std::fs::read_to_string(root.join(prewarm::FACADE.path)).expect("facade readable");

    // The gate anchor is five times file-wide, so only the `boot` scope separates it. Each of the other anchors is
    // the only arm of its kind, so a drift that moved an anchor out of its function would show up here first.
    assert_eq!(
        arena.matches("let _access = self.gate.acquire();").count(),
        5,
        "expected exactly five file-wide occurrences for the boot scope to separate"
    );
    assert_eq!(
        arena.matches("pub fn boot(&mut self) -> bool {").count(),
        1,
        "the boot scope signature must be file-unique, or `Target::body` cannot resolve it"
    );
    // The `pub fn new() -> Self {` ambiguity trap that motivated using `pub fn boot(...)` for the scope: two `fn new`
    // in the file, so the boot scope must NOT be written that way. Pinned so a future edit cannot silently switch it.
    assert!(
        arena.matches("pub fn new() -> Self {").count() >= 2,
        "the boot scope was kept distinct from the two-`fn new` name to avoid a scope-resolution ambiguity; if the \
         file dropped below two `pub fn new() -> Self {{` occurrences, the trap is gone but the scope-name choice is \
         now over-cautious and the comment here should be re-read"
    );
    for anchor in [
        "if self.state.provisioned {",
        "self.state.provisioned = true;",
        "while self.state.window_count < INITIAL_WINDOWS {",
        "while (self.state.hint_class as usize) < FIB_CLASSES {",
        "crate::config::CLASS_DEMAND[self.state.hint_class as usize]",
        "self.state.hint_filled = 0;",
        "if !PERSISTENT_MODE && self.provisioned {",
        "if !self.state.provisioned && !self.boot() {",
    ] {
        assert_eq!(
            arena.matches(anchor).count(),
            1,
            "expected a file-wide-unique core anchor: {anchor}"
        );
    }
    // The demand-loop bound appears twice (the two budget mutants target it) and the auto-boot guard appears twice
    // (the two alloc mutants share it); they're distinguished by their `new`, not by occurrence, and both `old`
    // strings appear once per scope.
    // The byte-budget curve: the whole if/else line is unique so the else-arm edit's anchor is unambiguous.
    assert_eq!(
        config
            .matches("if bytes != 0 { 1 + (bytes - 1) / (FIB_UNITS * FIB_UNIT) } else { 1 }")
            .count(),
        1,
        "the initial_windows curve line must be file-unique so the else-arm and curve edits resolve"
    );
    // The facade route: one instance forward, and the static `Heap::teardown` differently-named entry that row 9
    // owns. Row 8 must not be sweeping row 9's scope by accident.
    assert_eq!(
        facade.matches("self.arena.boot()").count(),
        1,
        "the Heap route's forward must be the unique instance-form one"
    );
    assert!(
        facade.contains("pub fn boot(&mut self) -> bool {"),
        "`Heap::boot` must still exist with its own signature"
    );
}

/// Every replacement has to be a *runtime* claim, not a compile failure the engine would book as a kill - except
/// the one edit that legitimately is a compile kill. The static tier cannot run the compiler on all edits cheaply,
/// so it checks the property that would actually break: a statement-deletion replacement must not orphan a binding
/// the surrounding body reads, and an `if cond` -> `if false` swap must preserve the body.
#[test]
fn prewarm_replacements_are_runtime_edits_sam() {
    for r in prewarm::all() {
        let view = r.select_targets(&[]);
        for m in view.mutants {
            if m.new.trim() == ";" {
                // A `;` replacement deletes a statement. If the statement bound a live name, the body would then
                // read an unbound identifier and stop compiling, so an unlabelled mutant would be booked as a
                // compile kill. Only deletions of the `_access` guard binding (which the compiler accepts unused)
                // and the two field writes are legal `;` targets.
                let old = m.old.trim();
                let binds = old.starts_with("let ") && !old.contains("let _access");
                assert!(
                    !binds,
                    "{:?}: a `;` replacement would drop a live binding ({:?}) and stop compiling, so an unlabelled \
                     mutant would be booked as a compile kill",
                    m.name, m.old
                );
            }
            // The `if cond {` -> `if false {` shape: the body must be unchanged. It still needs to compile against
            // `false`, which every if-body here does (the memo's `return true` remains reachable, the two while
            // loops' bodies remain typed, the auto-boot's `return Chunk::EMPTY` is fine).
            if m.new.trim() == "if false {" {
                assert!(
                    m.old.ends_with("{"),
                    "{:?}: expected an `if <cond> {{` shape for the always-false replacement",
                    m.name
                );
            }
            // Curve replacements keep `bytes` in scope and never bind a name, so they're runtime claims.
            if m.target == "iw" {
                assert!(
                    !m.new.contains("let ") && !m.new.contains("for "),
                    "curve mutant {:?} unexpectedly binds a name, which would change the const-fn shape",
                    m.name
                );
            }
        }
    }
}

/// The filters must resolve to tests that exist, and the three core batteries must be *separate* batteries. If a
/// scenario filter also matched a matrix case, cargo's fail-fast would let one level be credited with kills the
/// other produced, which is the defect the level split exists to avoid.
#[test]
fn prewarm_filters_reach_their_own_battery_sam() {
    let root = repo_root();
    let read = |p: &str| std::fs::read_to_string(root.join(p)).expect("battery readable");
    let unit = read("fibmalloc-core/src/arena_test.rs");
    let scenario = read("fibmalloc-core/tests/uc_slice_test.rs");
    let matrix = read("fibmalloc-core/tests/uc13_prewarm_matrix_sam.rs");
    let config = read("fibmalloc-core/src/config.rs");
    let facade = read("fibmalloc/src/lib.rs");
    let has = |text: &str, f: &str| text.lines().any(|l| l.contains("fn ") && l.contains(f));

    // The unit battery is `prewarm-core`'s oracle; every one of its four filters must be a real test there.
    for f in prewarm::PREWARM_CORE.filters {
        assert!(
            has(&unit, f),
            "core filter {f:?} matches no test in arena_test.rs"
        );
    }
    // And the same edits, judged by the two use-case levels, must reach only their own file.
    for f in prewarm::PREWARM_SCENARIO.filters {
        assert!(
            has(&scenario, f),
            "scenario filter {f:?} matches no case in uc_slice_test.rs"
        );
        assert!(
            !has(&matrix, f),
            "scenario filter {f:?} also matches a matrix case, so the two levels are not separate batteries"
        );
    }
    for f in prewarm::PREWARM_MATRIX.filters {
        assert!(
            has(&matrix, f),
            "matrix filter {f:?} matches no case in uc13_prewarm_matrix_sam.rs"
        );
        assert!(
            !has(&scenario, f),
            "matrix filter {f:?} also matches the scenario case"
        );
    }
    // The matrix is the level-1 battery, so it must actually be a matrix of pre-warm cells.
    let cases = matrix
        .lines()
        .filter(|l| l.trim_start().starts_with("fn c0") || l.contains("fn c0"))
        .count();
    assert!(
        cases >= 6,
        "the pre-warm matrix holds {cases} cells; breadth needs the six c01..c06 cells, not a second scenario"
    );
    // The budget round's config tests must be there.
    for f in prewarm::PREWARM_BUDGET.filters {
        assert!(
            has(&config, f),
            "budget filter {f:?} matches no test in config.rs"
        );
    }
    // And the facade filter must match a test in the facade module.
    for f in prewarm::PREWARM_FACADE.filters {
        assert!(
            has(&facade, f),
            "facade filter {f:?} matches no facade test"
        );
    }
    assert!(
        prewarm::PREWARM_FACADE
            .filters
            .contains(&"heap_release_spare_routes_to_the_arena_release"),
        "the release-spare witness must be in the facade filters, since it is the one facade cell that boots and \
         then asserts window_count==1, so a boot mutant leaving the arena unbooted is visible"
    );
}

/// A live filter that names an `#[ignore]`d cell reports a pass, which would book a kill that never ran. The pre-warm
/// matrix carries NO ignored cells - its six cases are all deterministic state/bytes/memo reads, none RSS - so every
/// filter in `PREWARM_MATRIX.filters` runs under the default parallel harness. That's an invariant of this row: the
/// moment a `#[ignore]` cell is added here (e.g. a future RSS "boot actually pinned pages" witness), the filter list
/// must be pruned, and this test fails to force that.
#[test]
fn prewarm_matrix_has_no_ignored_cells_sam() {
    let root = repo_root();
    let matrix =
        std::fs::read_to_string(root.join("fibmalloc-core/tests/uc13_prewarm_matrix_sam.rs"))
            .expect("matrix readable");
    let ignored: Vec<&str> = matrix
        .lines()
        .filter(|l| l.trim_start().starts_with("#[ignore"))
        .collect();
    assert_eq!(
        ignored.len(),
        0,
        "the pre-warm matrix carries {} ignored cell(s); every live filter must be parallel-runnable, so either \
         prune them from PREWARM_MATRIX.filters or run them under --test-threads=1 with a note. The row-9 design \
         left them out of filters entirely; this row can afford none of that complexity yet.",
        ignored.len()
    );
    // And the filter list is exactly the six matrix cells.
    let cases = matrix
        .lines()
        .filter(|l| l.trim_start().starts_with("fn c0"))
        .count();
    assert_eq!(
        prewarm::PREWARM_MATRIX.filters.len(),
        cases,
        "the matrix round must carry every cell (six), matching the file's total"
    );
}

/// The other half of the parallel-safety rule: every non-equivalence core mutant has a kill path that runs under
/// the default parallel harness. The mapping is the module-level `MATRIX_KILL_PATHS` const, derived from the
/// MEASURED matrix report, and each witness's assertion is re-read in
/// `prewarm_witnesses_still_assert_what_the_claims_need_sam`. This test checks the table's SHAPE (every name exists,
/// every cell exists and is filtered); `prewarm_kill_paths_match_the_recorded_matrix_sam` checks the table's
/// CONTENTS against the committed evidence, so a hand-authored cell that did not actually fail cannot stand.
#[test]
fn prewarm_matrix_kill_paths_are_parallel_sam() {
    let root = repo_root();
    let matrix =
        std::fs::read_to_string(root.join("fibmalloc-core/tests/uc13_prewarm_matrix_sam.rs"))
            .expect("matrix readable");
    let live = MATRIX_KILL_PATHS;
    let equiv_names: Vec<&str> = prewarm::PREWARM_CORE_MUTANTS
        .iter()
        .filter(|m| m.labels.equiv)
        .map(|m| m.name)
        .collect();
    for (name, cells) in live {
        assert!(
            prewarm::PREWARM_CORE_MUTANTS
                .iter()
                .any(|m| m.name == *name),
            "the kill-path table names {name:?}, which is no longer in the core table"
        );
        for c in *cells {
            assert!(
                matrix.contains(&format!("fn {c}")),
                "{name:?}'s oracle cell {c} is gone from the matrix"
            );
            assert!(
                prewarm::PREWARM_MATRIX.filters.contains(c),
                "{name:?}'s oracle {c} is not in the matrix filter list"
            );
        }
    }
    // The edits not in the table above are the labelled equivalences, so they need no kill path by design.
    let covered: Vec<&str> = live.iter().map(|(n, _)| *n).collect();
    let unlabelled: Vec<&str> = prewarm::PREWARM_CORE_MUTANTS
        .iter()
        .map(|m| m.name)
        .filter(|n| !covered.contains(n) && !equiv_names.contains(n))
        .collect();
    assert!(
        unlabelled.is_empty(),
        "these core edits have neither a parallel kill path nor an [equiv] label: {unlabelled:?}"
    );
    // 12 kill-pathed + 3 equivalences = 15 entries in `live`, of which 3 have empty cells (the [equiv] ones).
    assert_eq!(
        live.len(),
        prewarm::PREWARM_CORE_MUTANTS.len(),
        "every core edit is named in the kill-path table, equivalences included (with empty cells)"
    );
}

/// The kill-path table's contents, cross-checked against the committed matrix report. For every core edit the table
/// names a set of matrix cells and claims each one fails when that edit is applied. The recorded body line for the
/// edit either says `KILLED-RUNTIME ... failed: <cells>` or `SURVIVED ... expected` (an `[equiv]` edit). This test
/// re-reads `evidence-sam/prewarm-matrix.txt` and asserts: a cell in the table appears on the edit's failed list;
/// the edit's status matches the table (a cell list implies KILLED, an empty list implies a labelled SURVIVED);
/// and no `[equiv]` edit was actually killed. It is the guard against the hand table drifting from what the sweeps
/// measured, which is exactly how a row books a breadth claim no test backs.
#[test]
fn prewarm_kill_paths_match_the_recorded_matrix_sam() {
    let text = match std::fs::read_to_string(evidence_path("prewarm-matrix")) {
        Ok(t) => t,
        Err(_) => {
            eprintln!(
                "skipped: no committed prewarm-matrix.txt yet; run the matrix sweep to populate this cross-check"
            );
            return;
        }
    };
    // Edit name -> (status, failing cells) from the verbatim body, keyed off the body lines, not the verdict
    // lines, so the cell names are available.
    let mut measured: std::collections::BTreeMap<&str, (String, Vec<String>)> = Default::default();
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("KILLED-RUNTIME  ") {
            let (head, tail) = rest
                .split_once("failed: ")
                .expect("a kill names its failing cells");
            let name = head
                .split_once("  ")
                .map(|x| x.1)
                .unwrap_or(head)
                .split(" (line")
                .next()
                .unwrap_or(head)
                .trim();
            measured.insert(
                name.to_string().leak(),
                ("KILLED".to_string(), cell_names(tail)),
            );
        } else if let Some(rest) = line.strip_prefix("SURVIVED        ") {
            let name = rest
                .split_once("  ")
                .map(|x| x.1)
                .unwrap_or(rest)
                .split(" (line")
                .next()
                .unwrap_or(rest)
                .trim();
            measured.insert(
                name.to_string().leak(),
                ("SURVIVED".to_string(), Vec::new()),
            );
        }
    }
    let equiv: std::collections::BTreeSet<&str> = prewarm::PREWARM_CORE_MUTANTS
        .iter()
        .filter(|m| m.labels.equiv)
        .map(|m| m.name)
        .collect();
    for (name, cells) in MATRIX_KILL_PATHS {
        let (status, measured_cells) = measured
            .get(*name)
            .unwrap_or_else(|| panic!("{name:?} is not a row of the recorded matrix report"));
        if cells.is_empty() {
            // A `[equiv]` edit: it must carry the label and must have survived the matrix battery.
            assert!(
                equiv.contains(name),
                "{name:?} has an empty kill-path (claimed [equiv]) but is not labelled [equiv] in the table"
            );
            assert_eq!(
                status, "SURVIVED",
                "{name:?} is labelled [equiv] yet the recorded matrix killed it via {measured_cells:?}, so the \
                 equivalence claim is disproven by the measurement"
            );
        } else {
            assert_eq!(
                status, "KILLED",
                "{name:?} claims a kill via {cells:?} but the recorded matrix report says {status}"
            );
            for c in *cells {
                assert!(
                    measured_cells.iter().any(|m| m == c),
                    "{name:?}: the kill-path table names {c} but the recorded report lists only {measured_cells:?}"
                );
            }
        }
    }
}

/// Mutant names are the row key a sweep reports by, so they must be unique within a round and across the three
/// distinct tables, and each edit must ride exactly the batteries its table claims. A core edit that lost a battery
/// would make the union's "killed somewhere" weaker than the row's own claim of three-level breadth; a facade or
/// budget edit that rode a core battery would misattribute a kill to the wrong crate or wrong file.
#[test]
fn prewarm_mutant_names_are_unique_and_ride_their_batteries_sam() {
    for r in prewarm::all() {
        let names: Vec<&str> = r.mutants.iter().map(|m| m.name).collect();
        let uniq: std::collections::BTreeSet<&str> = names.iter().copied().collect();
        assert_eq!(
            uniq.len(),
            names.len(),
            "round {} has a duplicate mutant name, so a sweep row could not be attributed to one edit",
            r.name
        );
    }

    let core: std::collections::BTreeSet<&str> = prewarm::PREWARM_CORE_MUTANTS
        .iter()
        .map(|m| m.name)
        .collect();
    let budget: std::collections::BTreeSet<&str> = prewarm::PREWARM_BUDGET_MUTANTS
        .iter()
        .map(|m| m.name)
        .collect();
    let facade: std::collections::BTreeSet<&str> = prewarm::PREWARM_FACADE_MUTANTS
        .iter()
        .map(|m| m.name)
        .collect();
    let overlap_core_budget: Vec<&&str> = core.iter().filter(|n| budget.contains(*n)).collect();
    let overlap_core_facade: Vec<&&str> = core.iter().filter(|n| facade.contains(*n)).collect();
    let overlap_budget_facade: Vec<&&str> = budget.iter().filter(|n| facade.contains(*n)).collect();
    assert!(
        overlap_core_budget.is_empty()
            && overlap_core_facade.is_empty()
            && overlap_budget_facade.is_empty(),
        "the three tables must not share names: cb={overlap_core_budget:?} cf={overlap_core_facade:?} bf={overlap_budget_facade:?}",
    );
    let mut counts: std::collections::BTreeMap<&str, usize> = Default::default();
    for r in prewarm::all() {
        for m in r.mutants {
            *counts.entry(m.name).or_default() += 1;
        }
    }
    for n in core {
        assert_eq!(
            counts[n], 3,
            "core edit {n:?} must ride exactly three batteries: unit, scenario, matrix"
        );
    }
    for n in budget {
        assert_eq!(
            counts[n], 1,
            "budget edit {n:?} must ride exactly one battery: the config module"
        );
    }
    for n in facade {
        assert_eq!(
            counts[n], 1,
            "facade edit {n:?} must ride exactly one battery: the facade module"
        );
    }
}

/// The edits this row's labels rest on must still attack the shapes they name, which is what makes them runtime
/// claims and equivalence claims rather than nothing. If any of these anchors moved, the corresponding mutant edits
/// code that is no longer there and the round reports a survivor for an edit that never happened.
#[test]
fn prewarm_labels_rest_on_what_the_source_says_sam() {
    let root = repo_root();
    let arena = std::fs::read_to_string(root.join(prewarm::CORE.path)).expect("core readable");
    let config = std::fs::read_to_string(root.join(prewarm::CONFIG.path)).expect("config readable");
    let facade = std::fs::read_to_string(root.join(prewarm::FACADE.path)).expect("facade readable");

    // The boot arms still read as the anchors claim, so the arm-level mutants are real.
    for anchor in [
        "if self.state.provisioned {",
        "self.state.provisioned = true;",
        "while self.state.window_count < INITIAL_WINDOWS {",
        "while (self.state.hint_class as usize) < FIB_CLASSES {",
        "crate::config::CLASS_DEMAND[self.state.hint_class as usize]",
        "self.state.hint_filled = 0;",
        "if !PERSISTENT_MODE && self.provisioned {",
        "if !self.state.provisioned && !self.boot() {",
    ] {
        assert!(
            arena.contains(anchor),
            "arena.rs no longer contains {anchor:?}, so the arm mutant that names it attacks nothing"
        );
    }
    // The curve line, and the base-window form within it.
    assert!(
        config.contains("pub const fn initial_windows(bytes: usize) -> usize {"),
        "`initial_windows` is no longer a `const fn` over `bytes: usize`"
    );
    assert!(
        config.contains("if bytes != 0 { 1 + (bytes - 1) / (FIB_UNITS * FIB_UNIT) } else { 1 }"),
        "`initial_windows`'s curve line has been rewritten; the four curve edits no longer attack what they claim"
    );
    // The facade route: the forward, and the shape of what it returns.
    assert!(
        facade.contains("pub fn boot(&mut self) -> bool {\n        self.arena.boot()\n    }"),
        "`Heap::boot` no longer forwards `self.arena.boot()`, so both facade mutants attack code that is not there"
    );
}

/// Each `[equiv]` label is a claim resting on facts in the source, and a claim that goes stale is worse than no
/// claim: the sweep still prints SURVIVED and the row still books it as asserted-equivalent. Every premise is
/// re-read here, so a premise that stops holding fails this test rather than quietly turning a proven equivalence
/// into an unmeasured survivor.
#[test]
fn prewarm_equiv_premises_stay_true_sam() {
    let root = repo_root();
    let arena = std::fs::read_to_string(root.join(prewarm::CORE.path)).expect("core readable");
    let config = std::fs::read_to_string(root.join(prewarm::CONFIG.path)).expect("config readable");
    let unit = std::fs::read_to_string(root.join("fibmalloc-core/src/arena_test.rs"))
        .expect("unit readable");

    // (a) The owner-gate equivalence: no in-process witness can *compete* for the gate because `Arena` is not
    // `Send`. Same premise row 9's teardown battery re-reads, so the two rows share their reasoning here.
    assert!(
        unit.contains("deleting the `acquire` was confirmed to leave all U7a tests passing"),
        "the unit test's own statement of the single-thread unobservability of the gate is gone, so the gate \
         equivalence is no longer a measured claim"
    );
    assert!(
        arena.contains("let _access = self.gate.acquire();"),
        "`boot` no longer acquires the owner gate, so the equivalence edits code that is not there"
    );
    assert!(
        arena.contains("pub standby: Option<NonNull<Window>>"),
        "the arena's state has stopped carrying `NonNull` fields, so the not-`Send` premise behind the gate label \
         needs re-deriving"
    );

    // (b) The two demand-loop equivalences rest on `CLASS_DEMAND` being all-zero. The `hint_filled = 0` reset
    // writes 0 to a field the inner loop never incremented, and the wrong-class index reads 0 either way. On a
    // profile that ships a non-zero demand row, both become live mutants and this assertion fires.
    assert!(
        config.contains("pub const CLASS_DEMAND: [usize; FIB_CLASSES] = [0; FIB_CLASSES];"),
        "CLASS_DEMAND's type or shape changed; re-derive the zero-demand premise before keeping the two \
         demand-loop equivalence labels"
    );
    assert!(
        arena.contains("crate::config::CLASS_DEMAND[self.state.hint_class as usize]"),
        "`boot`'s demand read has been rewritten; the wrong-class-index equivalence has no anchor"
    );
    // (c) The `bytes != 0` -> `bytes > 0` equivalence rests on `bytes` being `usize` (unsigned). A signed `bytes`
    // would make them differ at negatives.
    assert!(
        config.contains("pub const fn initial_windows(bytes: usize) -> usize {"),
        "initial_windows no longer takes `usize`, so the unsigned-equality premise behind the zero-guard \
         equivalence must be re-derived"
    );
}

/// The `[compile]` label: only one edit in the row carries it, and the claim is that it breaks a compile-time
/// const-evaluated assert whose value depends on the curve. The test re-reads both: the assert, and the shape that
/// makes INITIAL_WINDOWS depend on the curve.
#[test]
fn prewarm_compile_claim_is_measured_sam() {
    let root = repo_root();
    let config = std::fs::read_to_string(root.join(prewarm::CONFIG.path)).expect("config readable");

    // The one `[compile]` mutant in the row.
    let compile: Vec<&str> = prewarm::all()
        .iter()
        .flat_map(|r| r.compile_names())
        .collect();
    assert_eq!(
        compile,
        vec!["zero-budget else arm returns 0"],
        "the budget table's zero-else-arm is the only edit claimed to fail to build"
    );

    // Its premise: INITIAL_WINDOWS is *defined* by calling the curve, so the else arm feeds the const-evaluated
    // budget point. If someone moves the definition back to an inline `if`, the const-eval assert no longer reads
    // the curve's else arm, and the `[compile]` label loses its teeth.
    assert!(
        config.contains("pub const INITIAL_WINDOWS: usize = initial_windows(BYTES_PER_WORKER);"),
        "INITIAL_WINDOWS is no longer defined by the curve, so a broken else arm may not fail a compile-time assert"
    );
    // And the assert that actually fails: [c300]'s const-evaluation of INITIAL_WINDOWS == 1 with BYTES_PER_WORKER == 0.
    assert!(
        config.contains("const _: () = assert!(INITIAL_WINDOWS == 1, \"[c300]"),
        "[c300]'s const-evaluated assert is gone or renamed, so the [compile] label rests on nothing"
    );
    // The zero-budget premise: the shipped profile really does hit the else arm.
    assert!(
        config.contains("pub const BYTES_PER_WORKER: usize = 0"),
        "BYTES_PER_WORKER is no longer 0, so the curve's else arm is not the shipped path and the [compile] label's \
         premise needs re-deriving"
    );
}

/// The witnesses this row's claims rest on, checked by name *and* by the assertion each one is cited for. A renamed
/// witness is caught by the filter test above; a witness whose load-bearing line was deleted is not, and that is the
/// failure that would turn a real sweep into a report of kills from tests that no longer assert.
#[test]
fn prewarm_witnesses_still_assert_what_the_claims_need_sam() {
    let root = repo_root();
    let read = |p: &str| std::fs::read_to_string(root.join(p)).expect("source readable");
    let unit = read("fibmalloc-core/src/arena_test.rs");
    let scenario = read("fibmalloc-core/tests/uc_slice_test.rs");
    let matrix = read("fibmalloc-core/tests/uc13_prewarm_matrix_sam.rs");
    let config = read("fibmalloc-core/src/config.rs");
    let facade = read("fibmalloc/src/lib.rs");
    let body = |text: &str, name: &str| -> String {
        let at = text
            .find(&format!("fn {name}"))
            .unwrap_or_else(|| panic!("witness {name} is gone"));
        let rest = &text[at..];
        let open = rest.find('{').expect("witness has a body");
        let n = block_len(&rest[open..]);
        assert!(n > 0, "witness {name} has an unbalanced body");
        rest[..open + n].to_string()
    };

    // Claim 0: the level-0 scenario witness is what makes the row's three-level claim real, so it must still
    // allocate through the heap/arena and observe the hot loop mapping nothing beyond boot's window.
    let sc = body(
        &scenario,
        "uc13_boot_prewarms_the_first_window_so_the_hot_loop_maps_nothing",
    );
    assert!(
        sc.contains("window_count") && sc.contains("mapped_bytes"),
        "the level-0 scenario no longer reads `window_count`/`mapped_bytes`, so it cannot witness that a pre-warmed\
         hot loop maps nothing and the scenario battery is vacuous"
    );
    // Claim 1: the boot unit witness reads the memo *and* the cursor, and its own comment records the loop is
    // load-bearing. That assertion (`hint_class == FIB_CLASSES`) is the only field that kills the two demand-bound
    // and cursor mutants.
    let u = body(
        &unit,
        "boot_provisions_one_window_and_leaves_the_demand_loop_at_the_end",
    );
    assert!(
        u.contains("a.state.hint_class, FIB_CLASSES as u32")
            && u.contains("a.state.provisioned, \"`[c245]`")
            && u.contains("deleting the loop was confirmed to fail this test"),
        "the boot unit witness no longer asserts the cursor landing and the memo side effect that the demand-loop \
         and memo mutants depend on"
    );
    // Claim 2: the reserve_run unit witness reads the standby before and after the flag. Its `standby.is_none()`
    // control and `standby.is_some()` after are what kills the `advance_window arm dropped` mutant.
    let ru = body(
        &unit,
        "reserve_run_advances_the_window_only_when_provisioned",
    );
    assert!(
        ru.contains("not provisioned: advance_window never runs")
            && ru.contains("provisioned: advance_window pre-touched a standby"),
        "the reserve_run witness no longer asserts both halves of the standby-is-armed-by-`provisioned` claim"
    );
    // Claim 3: the allocate witness distinguishes boot's *side effect* from its *return value*. A "return false
    // instead" mutant would look identical on `chunk.is_null()`.
    let ar = body(&unit, "allocate_refuses_zero_and_oversize_before_it_boots");
    assert!(
        ar.contains("a.state.provisioned") && ar.contains("a.state.window_count, 1"),
        "the allocate witness no longer reads the side effect that distinguishes a real boot from a refused one"
    );
    // Claim 4: c03's hand-set cursor pair is what makes "memo ignored" (loop re-entry) observable; without it, the
    // boot_provisions witness would miss it because the loops no-op on the second call.
    let c3 = body(
        &matrix,
        "c03_the_per_class_reset_leaves_hint_filled_at_zero",
    );
    assert!(
        c3.contains("a.state.hint_class = 1") && c3.contains("a.state.hint_filled = 7"),
        "c03 no longer hand-sets the cursor pair before a second boot, so the memo-ignored mutant has no level-1 \
         witness and the row loses its three-level breadth claim"
    );
    // Claim 5: c04's provisioned-armed standby is the matrix's answer to the downstream-effect claim; c05's state-
    // equality is what kills the two `allocate`-scoped edits in the matrix battery.
    let c4 = body(&matrix, "c04_boot_arms_reserve_run_to_pre_touch_a_standby");
    assert!(
        c4.contains("st.state.standby.is_some()"),
        "c04 no longer reads the standby, so a boot that sets `provisioned` but whose downstream effect never fires \
         is invisible at level 1"
    );
    let c5 = body(
        &matrix,
        "c05_allocate_boots_on_demand_and_the_arena_reaches_the_same_state",
    );
    assert!(
        c5.contains("b.state.provisioned") && c5.contains("explicit"),
        "c05 no longer compares explicit-boot state to auto-boot state, so the two `allocate`-scoped edits have no \
         level-1 witness"
    );
    // Claim 6: the byte-budget curve witness is the only in-process surface for the [c47] division; the shipped
    // const-eval assert covers the else arm, and the curve function covers every other branch.
    let iw = body(&config, "initial_windows_is_the_byte_budget_curve");
    assert!(
        iw.contains("initial_windows(span + 1)")
            || (iw.contains("(span + 1, 2)") && iw.contains("initial_windows(bytes)")),
        "the curve witness no longer asserts non-shipped budgets, so a wrong divisor or a dropped bias would pass \
         unnoticed at the shipped point"
    );
    let div = body(
        &config,
        "initial_windows_divisor_is_the_usable_span_not_sheet_align",
    );
    assert!(
        div.contains("SHEET_ALIGN")
            && (div.contains("initial_windows(bytes), 2")
                || div.contains("initial_windows(span + 1), 2")),
        "the divisor test no longer distinguishes the usable span from the sheet align, so the sheet-align mutant \
         has no witness"
    );
    // Claim 7: the facade witness boots a Heap and asserts the arena's window count, so both facade mutants are
    // visible from the caller's side.
    let fr = body(&facade, "heap_release_spare_routes_to_the_arena_release");
    assert!(
        fr.contains("heap.boot()") && fr.contains("window_count, 1"),
        "the facade witness no longer reads `window_count == 1` after `heap.boot()`, so a boot-mutant leaving the \
         arena unbooted is invisible from the facade"
    );
}

/// The engine's own loop, exercised on these tables against canned output, run **hermetically** so it never writes
/// the real tree while other tests read it. Every edit seen failing is a runtime kill, a labelled equivalence
/// survives as asserted, and a battery that ran zero tests is vacuous rather than a kill. This is the cheap half of
/// "the harness measures what the report says it measured", and it is what runs in an ordinary `cargo test`.
#[test]
fn prewarm_sweep_loop_classifies_canned_output_sam() {
    for r in prewarm::all() {
        let tmp = hermetic_copy(r);
        let view = r.select_targets(&[]);
        let mut outs: Vec<String> = Vec::new();
        for m in r.mutants {
            // The engine's classifier distinguishes "the tests ran and one failed" from "the build failed" from
            // "nothing was measured", and the round's `classify` mode picks which failure buckets are trusted. The
            // canned outputs are picked so each mutant lands in the *expected* bucket: runtime kill for the
            // unlabelled, survived for the equivalence, and for the one budget `[compile]` mutant, a const-eval
            // failure that `Classify::ConstAware` classifies as a kill without a test summary.
            let canned = if m.labels.equiv {
                "running 12 tests\ntest result: ok. 12 passed; 0 failed; 0 ignored; measured\n"
            } else if m.labels.compile && r.classify == Classify::ConstAware {
                // A const-evaluated assert broke during build, and the diagnostic points at a test file, which
                // ConstAware routes to KILLED-CONST. The exact wording is what cargo emits for an E0080 on a
                // `const _: () = assert!(...)`.
                "error[E0080]: evaluation of constant value failed\n  --> fibmalloc-core/tests/config_curve.rs:14:1\n"
            } else {
                "running 12 tests\ntest alpha ... FAILED\ntest result: FAILED. 9 passed; 3 failed\n"
            };
            outs.push(canned.to_string());
        }
        let expected_kills = r.mutants.iter().filter(|m| !m.labels.equiv).count();
        let expected_equiv = Mutant::count_equiv(r.mutants);
        let mut backend = Scripted::new(&outs.iter().map(|s| s.as_str()).collect::<Vec<_>>());
        let rep: Report = sweep(&view, &tmp, &Default::default(), &mut backend);
        assert_eq!(rep.total, r.mutants.len(), "round {}", r.name);
        assert_eq!(
            rep.killed,
            expected_kills,
            "round {}: canned kills: {}",
            r.name,
            rep.summary_line()
        );
        assert_eq!(rep.invalid, 0, "round {}: {:?}", r.name, rep.rows);
        assert_eq!(rep.masked, 0, "round {}: {:?}", r.name, rep.rows);
        assert_eq!(rep.gaps, Vec::<String>::new(), "round {}", r.name);
        assert_eq!(
            rep.equivalences.len(),
            expected_equiv,
            "round {}: canned equivalences: {:?}",
            r.name,
            rep.equivalences
        );
        assert!(
            rep.restored,
            "round {}: the sweep must restore the copy",
            r.name
        );

        std::fs::remove_dir_all(&tmp).expect("temp removed");
    }
}

/// A battery that never runs is worse than a missing battery: an anchor that stopped matching, or a filter that
/// matches zero tests, both report a "killed=N survived=0" line that reads as if the round ran. Forcing a
/// *vacuous* backend (a canned `ok. 0 passed; 0 failed` for every mutant) proves the classifier marks every row
/// Invalid rather than crediting the round with a silent pass.
#[test]
fn prewarm_canned_zero_tests_is_vacuous_not_clean_sam() {
    for r in prewarm::all() {
        let tmp = hermetic_copy(r);
        let view = r.select_targets(&[]);
        let n = r.mutants.len();
        let vacuous =
            "running 0 tests\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured\n";
        let outs: Vec<&str> = vec![vacuous; n];
        let mut backend = Scripted::new(&outs);
        let rep: Report = sweep(&view, &tmp, &Default::default(), &mut backend);
        std::fs::remove_dir_all(&tmp).expect("temp removed");
        assert_eq!(rep.invalid, n, "{:?} must be reported vacuous", r.name);
        assert_eq!(
            rep.equivalences.len(),
            0,
            "{:?} has no measured rows",
            r.name
        );
        assert_eq!(rep.killed, 0, "{:?} measured nothing", r.name);
        assert_eq!(rep.survived, 0, "{:?} measured nothing", r.name);
        assert!(!rep.passes(), "a vacuous sweep cannot pass: {}", r.name);
    }
}

/// The parity contract: the row 8 rounds must not disturb the generated catalogue's numbers.
#[test]
fn prewarm_rounds_are_not_counted_in_the_generated_catalogue_sam() {
    let names: Vec<&str> = fibmalloc_sam_tools::mutate_rounds::all()
        .iter()
        .map(|r| r.name)
        .collect();
    for n in [
        "prewarm-core",
        "prewarm-scenario",
        "prewarm-matrix",
        "prewarm-budget",
        "prewarm-facade",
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

/// Shared sweep body: lease, preconditions, one round, byte-exact restore asserted whatever it measured. Same
/// discipline as `mutate_teardown_sam.rs`, including the shared lease file, so two whole-tree sweeps cannot
/// interleave.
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
    let evidence = evidence_text(r, runner, &report);
    // Written before the checks, so a sweep that measures something awkward still leaves its report behind for the
    // union test and for whoever reads it next; discarding the evidence of a failure is how a row ends up argued
    // instead of measured.
    write_evidence(r.name, &evidence);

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
    assert_eq!(report.masked, 0, "{label}: masked rows were not measured");
    assert_eq!(
        report.invalid,
        0,
        "{label}: invalid rows: {}",
        report.text()
    );
    assert!(
        report.unexpected_kills.is_empty(),
        "{label}: a labelled equivalence was killed, so the label claims indistinguishability that this battery \
         disproves: {:?}",
        report.unexpected_kills
    );
    assert!(report.restored, "{label}: source not restored");
}

/// Put a report where the union test and a reader will find it.
///
/// Delegates to `fibmalloc_sam_tools::evidence`: the name is unique per run, so a rerun preserves the report it
/// is checking against instead of truncating it, and two tasks sweeping at once cannot write the same file.
fn write_evidence(round: &str, text: &str) -> std::path::PathBuf {
    fibmalloc_sam_tools::evidence::write_unique(round, text)
}

/// Where a round's measured report is read from: the newest timestamped sweep, falling back to a bare name.
/// Committed rather than scratch: a dashboard number with no report behind it is the thing this row was at
/// 50 for. Beside the battery rather than under `repo_root()`, which resolves to the library tree - a separate
/// repository - while these reports are evidence about the tools crate's claim.
fn evidence_path(round: &str) -> std::path::PathBuf {
    fibmalloc_sam_tools::evidence::resolve_report(
        &fibmalloc_sam_tools::evidence::evidence_dir(),
        round,
    )
}

/// The runner that judges each round, keyed by the round's name.
///
/// Shared by the sweeps and by the closure gate. Row 8 built a runner inside each test, so a gate that
/// wanted to ask which battery produced a kill had nothing to ask it about, and the reports carried no
/// identity at all: every verdict was attributed to a file nothing hashed. A fresh runner per arm,
/// because `with_target` pushes onto `extra` and two arms sharing one value would inherit each other's
/// harness.
pub(crate) fn runner_for(name: &str) -> mutate::Runner {
    let core = || mutate::Runner {
        pkg: "fibmalloc-core".to_string(),
        lib: false,
        ..Default::default()
    };
    match name {
        "prewarm-core" => mutate::Runner {
            lib: true,
            ..core()
        },
        "prewarm-scenario" => core().with_target("uc_slice_test"),
        "prewarm-matrix" => core().with_target("uc13_prewarm_matrix_sam"),
        "prewarm-budget" => mutate::Runner {
            lib: true,
            ..core()
        },
        "prewarm-facade" => mutate::Runner {
            pkg: "fibmalloc".to_string(),
            lib: true,
            ..Default::default()
        },
        _ => mutate::Runner::default(),
    }
}

/// The verbatim report plus the header a later verdict needs.
fn evidence_text(
    r: &'static mutate::Round,
    runner: &mut mutate::Runner,
    report: &Report,
) -> String {
    let args = runner.args(
        &r.filters
            .iter()
            .map(|s| (*s).to_string())
            .collect::<Vec<String>>(),
    );
    let mut s = format!(
        "round: {}\nprofile: {}\ncargo: {}\ntotal: {}\nmasked: {}\n",
        r.name,
        runner.profile(),
        args.join(" "),
        report.total,
        report.masked
    );
    // Which bytes this sweep judged, and which batteries judged them. Without the oracle files hashed a
    // report proves the source was current and says nothing about the assertions that produced a kill.
    s.push_str(&fibmalloc_sam_tools::evidence::round_identity(
        &repo_root(),
        r,
        runner,
        &[],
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

/// One recorded round, read back.
struct RoundEvidence {
    round: String,
    cargo: String,
    summary: String,
    masked: Option<usize>,
    /// edit name to verdict label, with the scope key it was attacked in.
    rows: Vec<(String, String, String)>,
}

/// Read a recorded report.
fn parse_evidence(text: &str) -> RoundEvidence {
    let mut ev = RoundEvidence {
        round: String::new(),
        cargo: String::new(),
        summary: String::new(),
        masked: None,
        rows: Vec::new(),
    };
    for l in text.lines() {
        if let Some(rest) = l.strip_prefix("round: ") {
            ev.round = rest.trim().to_string();
        } else if let Some(rest) = l.strip_prefix("cargo: ") {
            ev.cargo = rest.trim().to_string();
        } else if let Some(rest) = l.strip_prefix("masked: ") {
            ev.masked = rest.trim().parse().ok();
        } else if let Some(rest) = l.strip_prefix("killed=") {
            ev.summary = rest.trim().to_string();
        } else if let Some(rest) = l.strip_prefix("verdict\t") {
            let mut f = rest.split('\t');
            let name = f.next().unwrap_or_default().to_string();
            let status = f.next().unwrap_or_default().to_string();
            let target = f.next().unwrap_or_default().to_string();
            if !name.is_empty() && !status.is_empty() {
                ev.rows.push((name, status, target));
            }
        }
    }
    ev
}

/// The verdict recorded for one edit in one round, if the round carried it.
fn verdict_of<'a>(ev: &'a RoundEvidence, name: &str) -> Option<&'a str> {
    ev.rows
        .iter()
        .find(|(n, _, _)| n == name)
        .map(|(_, s, _)| s.as_str())
}

/// The matrix cells named on a mutant's `... failed: <cell>, <cell>` body line, after the `failed: ` marker.
fn cell_names(tail: &str) -> Vec<String> {
    tail.split(", ")
        .map(|n| n.trim().to_string())
        .filter(|n| !n.is_empty())
        .collect()
}

/// One core edit and the matrix cell(s) recorded as killing it, with an empty list marking a `[equiv]` edit that
/// no battery is expected to kill. A module-level const so the hand-written table, its per-cell existence check,
/// and the cross-check against the recorded matrix report all read the *same* source of truth - a stale
/// `prewarm-matrix.txt` cannot leave the table passing while no longer supporting it.
const MATRIX_KILL_PATHS: &[(&str, &[&str])] = &[
    (
        "boot ignores the memo flag",
        &["c03_the_per_class_reset_leaves_hint_filled_at_zero"],
    ),
    (
        "boot forgets to set the memo",
        &[
            "c01_boot_provisions_initial_windows_and_the_memo_is_idempotent",
            "c03_the_per_class_reset_leaves_hint_filled_at_zero",
            "c04_boot_arms_reserve_run_to_pre_touch_a_standby",
        ],
    ),
    ("boot skips the owner gate", &[]),
    (
        "provisioning loop bound is one too high",
        &[
            "c01_boot_provisions_initial_windows_and_the_memo_is_idempotent",
            "c04_boot_arms_reserve_run_to_pre_touch_a_standby",
            "c06_boot_returns_true_and_provisions_exactly_the_bound",
        ],
    ),
    (
        "provisioning loop never runs",
        &[
            "c01_boot_provisions_initial_windows_and_the_memo_is_idempotent",
            "c06_boot_returns_true_and_provisions_exactly_the_bound",
        ],
    ),
    (
        "demand loop bound is one too high",
        &[
            "c01_boot_provisions_initial_windows_and_the_memo_is_idempotent",
            "c02_the_demand_loop_advances_the_cursor_to_classes_even_at_zero_demand",
            "c03_the_per_class_reset_leaves_hint_filled_at_zero",
            "c04_boot_arms_reserve_run_to_pre_touch_a_standby",
            "c05_allocate_boots_on_demand_and_the_arena_reaches_the_same_state",
            "c06_boot_returns_true_and_provisions_exactly_the_bound",
        ],
    ),
    (
        "demand loop bound is one too low",
        &["c02_the_demand_loop_advances_the_cursor_to_classes_even_at_zero_demand"],
    ),
    ("demand loop skips the per-class hint_filled reset", &[]),
    ("demand read indexes the wrong class", &[]),
    (
        "advance_window arm dropped",
        &["c04_boot_arms_reserve_run_to_pre_touch_a_standby"],
    ),
    (
        "allocate skips the auto-boot call",
        &["c05_allocate_boots_on_demand_and_the_arena_reaches_the_same_state"],
    ),
    (
        "allocate boots only when already provisioned",
        &["c05_allocate_boots_on_demand_and_the_arena_reaches_the_same_state"],
    ),
];

/// The row-8 verdict, read off the recorded reports rather than reasoned: every distinct edit in the five rounds is
/// either killed by at least one battery, labelled `[equiv]` with premises the tests above re-read from the source,
/// or a gap that fails here. Per-round survivors are expected and are not a defect - the unit battery reads no
/// cursor-pair state so a second `boot` re-entry is invisible there, and the matrix reads no RSS or page-level
/// effect, which is the whole reason there are three core batteries. What is *not* acceptable is an edit that no
/// battery killed and no premise explains. This runs un-gated on `FIBMALLOC_MUTATE_FULL` (like row 7): the reports
/// are committed under `evidence-sam/`, so a missing or short file is a failure rather than a skip.
#[test]
fn prewarm_union_closes_the_row_sam() {
    let mut by_round: std::collections::BTreeMap<String, RoundEvidence> = Default::default();
    let mut missing: Vec<&str> = Vec::new();
    for r in prewarm::all() {
        let p = evidence_path(r.name);
        match std::fs::read_to_string(&p) {
            Ok(text) => {
                let ev = parse_evidence(&text);
                assert_eq!(
                    ev.rows.len(),
                    r.mutants.len(),
                    "{}: the recorded report has {} row(s), the table has {} mutant(s), so the file is not this \
                     round's report",
                    r.name,
                    ev.rows.len(),
                    r.mutants.len()
                );
                fibmalloc_sam_tools::evidence::require_report_identity(
                    r,
                    &runner_for(r.name),
                    &text,
                    &p,
                    &repo_root(),
                );
                by_round.insert(r.name.to_string(), ev);
            }
            Err(_) => missing.push(r.name),
        }
    }
    assert!(
        missing.is_empty(),
        "no recorded report for {missing:?}; row 8's breadth claim needs all five sweeps on file. Re-measure with \
         FIBMALLOC_MUTATE_FULL=1 cargo test -p fibmalloc-sam-tools --test mutate_prewarm_sam -- \
         --exact prewarm_<round>_full_sweep_sam, which writes evidence-sam/<round>.txt."
    );

    // Each round's rows must carry the names its table declares, so a stale file from a renamed round cannot be
    // counted toward the union.
    for r in prewarm::all() {
        let ev = &by_round[r.name];
        let recorded: std::collections::BTreeSet<&str> =
            ev.rows.iter().map(|(n, _, _)| n.as_str()).collect();
        let declared: std::collections::BTreeSet<&str> = r.mutants.iter().map(|m| m.name).collect();
        assert_eq!(
            recorded, declared,
            "{}: the recorded report's rows are not the table's edits",
            r.name
        );
    }

    let mut gaps: Vec<String> = Vec::new();
    let mut lines: Vec<String> = Vec::new();
    let mut killed_edits = 0usize;
    for table in [
        ("core", prewarm::PREWARM_CORE_MUTANTS),
        ("budget", prewarm::PREWARM_BUDGET_MUTANTS),
        ("facade", prewarm::PREWARM_FACADE_MUTANTS),
    ] {
        for m in table.1 {
            let rounds: Vec<&str> = prewarm::all()
                .iter()
                .filter(|r| r.mutants.iter().any(|x| x.name == m.name))
                .map(|r| r.name)
                .collect();
            let killed_in: Vec<&str> = rounds
                .iter()
                .copied()
                .filter(|rn| {
                    verdict_of(&by_round[*rn], m.name).is_some_and(|s| s.starts_with("KILLED"))
                })
                .collect();
            let survived_in: Vec<&str> = rounds
                .iter()
                .copied()
                .filter(|rn| verdict_of(&by_round[*rn], m.name) == Some("SURVIVED"))
                .collect();
            let marks: String = rounds
                .iter()
                .map(|rn| {
                    let v = verdict_of(&by_round[*rn], m.name).unwrap_or("ABSENT");
                    format!(" {rn}={v}")
                })
                .collect();
            lines.push(format!(
                "  {:<6} {:<50} killed by {}{}",
                table.0,
                m.name,
                if killed_in.is_empty() {
                    "none".to_string()
                } else {
                    format!("[{}]", killed_in.join(", "))
                },
                if m.labels.equiv {
                    "  [equiv]".to_string()
                } else {
                    String::new()
                }
            ));
            if !marks.is_empty() {
                lines.last_mut().expect("just pushed").push_str(&marks);
            }
            // An unlabelled edit that no battery killed is a gap; a labelled one that every battery let live is
            // what `[equiv]` means, and its premises are checked by the other tests in this file.
            if killed_in.is_empty() && !m.labels.equiv {
                gaps.push(format!(
                    "{}/{} survived [{}] and carries no `[equiv]` label",
                    table.0,
                    m.name,
                    survived_in.join(", ")
                ));
            }
            // A labelled equivalence that some battery killed is a contradiction, not a survivor: the label claims
            // no caller-visible oracle can tell the two forms apart, and one just did.
            if m.labels.equiv && !killed_in.is_empty() {
                gaps.push(format!(
                    "{}/{} is labelled `[equiv]` but {} killed it, so a battery disproves the claim",
                    table.0,
                    m.name,
                    killed_in.join(", ")
                ));
            }
            if !killed_in.is_empty() {
                killed_edits += 1;
            }
        }
    }
    eprintln!(
        "union over {} rounds:\n{}",
        prewarm::all().len(),
        lines.join("\n")
    );
    assert!(
        gaps.is_empty(),
        "row 8 is not closed by the union: {}\n",
        gaps.join("\n")
    );
    // Quantitative close: 9 core + 5 budget + 2 facade edits killed, 3 core + 1 budget labelled equivalent = 20
    // distinct edits.
    assert_eq!(
        killed_edits, 16,
        "sixteen of the twenty distinct edits must be killed by at least one battery; the other four are labelled \
         `[equiv]`"
    );
    // And each recorded round was clean in the ways a single round can be: nothing masked, nothing invalid, the tree
    // restored. The per-round sweep tests assert this for the run they make; re-reading it here means a stale file
    // cannot claim a pass the summary line does not support.
    for r in prewarm::all() {
        let name = r.name;
        let ev = &by_round[name];
        assert_eq!(
            ev.round, name,
            "{name}: the recorded file names round {:?}, so it came from a different table",
            ev.round
        );
        assert!(
            ev.summary.contains("bad=0") && ev.summary.contains("restored=yes"),
            "{name}: the recorded summary is not a clean measurement: {}",
            ev.summary
        );
        assert_eq!(
            ev.masked,
            Some(0),
            "{name}: the recorded report does not state that every mutant was measured"
        );
        assert!(
            !ev.cargo.is_empty(),
            "{name}: the recorded report does not say which battery ran, so its kills are not attributable"
        );
        // The command is re-derived from the round's runner instead of trusted for being non-empty: a
        // report swept against a different package, target, or filter set measured something else, and
        // until now the only check on the line was that it existed at all.
        let runner = runner_for(name);
        assert_eq!(
            ev.cargo,
            runner
                .args(
                    &r.filters
                        .iter()
                        .map(|s| s.to_string())
                        .collect::<Vec<String>>()
                )
                .join(" "),
            "{name}: the recorded command is not this round's sweep command"
        );
    }
}

/// The core sweep: the twelve edits, judged by the arena unit tests. `--lib` is the battery, and no target is
/// named, so cargo runs the unit module the witnesses live in. This is the round expected to *survive* the memo
/// and the advance-window skip: those edits are invisible to a unit test that only checks the first-boot state and
/// the memo's return value, which is the row's evidence for why the scenario and matrix batteries exist.
#[test]
fn prewarm_core_full_sweep_sam() {
    sweep_round(
        &prewarm::PREWARM_CORE,
        &mut runner_for("prewarm-core"),
        "prewarm core",
    );
}

/// The level-0 sweep: the same twelve edits, judged by the UC-13 integration scenario. The target is named because
/// `lib = false` alone would run every target in the package, cargo would stop at the first failure, and the
/// classifier would sum whatever summaries it saw, crediting the scenario with kills another binary produced.
#[test]
fn prewarm_scenario_full_sweep_sam() {
    sweep_round(
        &prewarm::PREWARM_SCENARIO,
        &mut runner_for("prewarm-scenario"),
        "prewarm scenario",
    );
}

/// The level-1 breadth sweep: the same twelve edits, judged by the pre-warm matrix. The default parallel runner is
/// deliberate - the filter list holds only the six deterministic c01..c06 cells (none `#[ignore]`d, so the row-9
/// RSS exclusion issue does not arise), and a kill reported here is a kill that actually ran.
#[test]
fn prewarm_matrix_full_sweep_sam() {
    sweep_round(
        &prewarm::PREWARM_MATRIX,
        &mut runner_for("prewarm-matrix"),
        "prewarm matrix",
    );
}

/// The budget sweep: the six `initial_windows` edits, judged by the config module's tests. `--lib` on
/// `fibmalloc-core` runs the `mod tests` in `config.rs`. Classify is ConstAware, so a `[compile]`-labelled
/// const-eval failure and a runtime test failure land in different buckets, both counted as kills.
#[test]
fn prewarm_budget_full_sweep_sam() {
    sweep_round(
        &prewarm::PREWARM_BUDGET,
        &mut runner_for("prewarm-budget"),
        "prewarm budget",
    );
}

/// The facade sweep: the two route edits, judged by the facade's inline module. `--lib` on the `fibmalloc`
/// package is the battery.
#[test]
fn prewarm_facade_full_sweep_sam() {
    sweep_round(
        &prewarm::PREWARM_FACADE,
        &mut runner_for("prewarm-facade"),
        "prewarm facade",
    );
}
