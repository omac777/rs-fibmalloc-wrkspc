//! Mutation battery: the hand-authored row 9 TEARDOWN rounds, over the arena's memory-hand-back path.
//!
//! Same two-tier split as `mutate_usage_sam.rs`: everything except the `*_full_sweep_sam` tests reads files and
//! runs no `cargo`, so it belongs in an ordinary test run; the live sweeps rebuild once per mutant and are opt-in
//! through `FIBMALLOC_MUTATE_FULL=1`. This is the battery that has to pass before dashboard row 9 moves from 75 to
//! 100. Row 9 sat at 75 because the level-0 scenario and the level-1 matrix were green while nothing had attacked
//! the teardown source at the level of the individual arms: a `while` that drained only the head, an `unback` that
//! was skipped but whose field was still cleared on the next line, a standby or idle descriptor whose `unmap` never
//! ran, or a facade route that forwarded to nothing. A "does the arena end up empty" assertion cannot see those,
//! because the empty end state is reached by the surviving arms. That is the gap this battery closes, and closing it
//! is what licenses the row's B (breadth/mutation) column.
//!
//! Four rounds. Three of them (`teardown-core`, `teardown-scenario`, `teardown-matrix`) sweep the same eighteen core
//! edits against three different batteries - the arena unit tests, the level-0 scenario, the level-1 matrix - and one
//! (`teardown-facade`) sweeps the two `Heap::release_spare` edits against the facade's own module. The split is
//! deliberate and it is the load-bearing part of the row: the edit `drop_spare clears the field but keeps the
//! address` (unback skipped, `spare = Region::new()` on the very next line still runs) is invisible to the unit
//! tests and to a field-only scenario read, which ask only whether `spare.base` is null. It is killed only by a
//! battery that asks the va stack whether the address came back, which is what the matrix's VA-reuse cells and the
//! rewritten scenario half 2 do. If the three core rounds ran as one, that survivor would be indistinguishable from
//! a passing row.
//!
//! # The traps the static tier is written against
//!
//! * An anchor that matches nothing does not fail; it reports "0 mutants applicable", which reads as a clean sweep
//!   and measures nothing. `dry_run` turns that into a hard failure, and
//!   `teardown_anchors_are_unique_within_scope_sam` catches an anchor that still exists but has drifted out of the
//!   function it was meant to edit. `teardown_replacements_are_runtime_edits_sam` checks the other direction: a
//!   replacement that does not compile makes an *unlabelled* mutant land in the compile bucket, which the engine
//!   counts as a kill, so a broken edit would inflate the row instead of failing it.
//! * A filter that matches nothing is a silent no-op, so every filter is checked against the test names that exist
//!   in the battery it is passed to, and the scenario/matrix filters are checked for *disjointness*: cargo stops at
//!   the first failing target, so a filter that reached both binaries would let one level be credited with the
//!   other's kills.
//! * A filter that matches only an `#[ignore]`d cell reports a pass, which would book a kill that never ran. The
//!   matrix keeps three RSS-backed cells ignored (they need `--test-threads=1` to be attributable), so they are
//!   excluded from the live filter list; `teardown_ignored_cells_are_not_filters_sam` pins that no live filter names
//!   one, and `teardown_matrix_kill_paths_are_parallel_sam` shows each non-equivalent mutant still has a non-ignored
//!   cell that can kill it.
//! * An `[equiv]` label is a claim resting on source facts, not a result, so each premise is re-read from the
//!   sources (`teardown_equiv_premises_stay_true_sam`) and a premise that stops holding fails the battery rather
//!   than leaving a survivor half-explained. Row 7 found a `[compile]` label claimed on eight edits that all
//!   compiled, which silently inflated that row; no edit in this row carries a `[compile]` label, and
//!   `teardown_expectations_are_recorded_sam` pins that count at zero so a future label has to be measured first.
//!
//! # Why the canned sweep here is hermetic
//!
//! `mutate_usage_sam` runs its canned-output sweep against `repo_root()`, so the engine's `sweep` writes the real
//! `arena.rs` and `lib.rs` transiently (mutate, "run", restore) while sibling tests in the same binary are reading
//! those files for their own anchor checks. That is a self-race: it is why row 7's battery flakes at high
//! `--test-threads`. This row avoids it by pointing the canned sweep at a throwaway copy of only the files the
//! round edits, built under the process temp dir and removed at the end, so no live test ever observes a mutated
//! source. Same `sweep` call, same `Scripted` backend, same assertions on the `Report`; only `root` differs.

use fibmalloc_sam_tools::mutate;
use fibmalloc_sam_tools::mutate_rounds_teardown as teardown;

use mutate::{
    Mutant, Report, Scripted, Status, apply_mutant, block_len, dry_run, full_sweeps_enabled,
    options_from_env, repo_root, round_selected, sweep,
};

/// A throwaway tree containing only the files `r` edits, under a unique per-process temp dir. The canned sweep
/// writes here, never at `repo_root()`, so it cannot race the parallel file-reading tests that check the real tree.
fn hermetic_copy(r: &mutate::Round) -> std::path::PathBuf {
    let real = repo_root();
    let dir = std::env::temp_dir().join(format!(
        "fib-teardown-canned-{}-{}",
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

/// The always-run tier, for all four rounds: scopes resolve against the current sources, every anchor applies, and
/// each round stays honest about its size. The dry run is hermetic, and the real tree is asserted byte-identical at
/// the end because nothing in this tier should touch it.
#[test]
fn teardown_rounds_resolve_against_the_current_source_sam() {
    let root = repo_root();
    let paths: Vec<std::path::PathBuf> = teardown::all()
        .iter()
        .flat_map(|r| r.files.iter().map(|f| root.join(f.path)))
        .collect();
    let before: Vec<Vec<u8>> = paths
        .iter()
        .map(|p| std::fs::read(p).expect("round file readable"))
        .collect();

    for r in teardown::all() {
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

/// The row's arithmetic, stated as numbers and pinned to the tables. Twenty distinct edits ride fifty-six sweeps:
/// eighteen core edits x three batteries (unit, scenario, matrix) plus two facade edits x one battery. `TOTAL`
/// counts *edits* (twenty); the sweep count (fifty-six) is what the batteries record. The two answer different
/// questions and conflating them is how a row claims a breadth it did not measure, so both are asserted and the
/// equivalence of `TOTAL` to the summed table lengths is what ties "distinct edits" to the tables a reader checks.
#[test]
fn teardown_expectations_are_recorded_sam() {
    assert_eq!(
        teardown::TEARDOWN_CORE_MUTANTS.len(),
        18,
        "eighteen core edits: eleven arms of `teardown` (release leg, the two walks, the standby triple, the idle \
         triple x2), three of the `release_spare` wrapper (gate, HOT guard, the drop_spare call), three of \
         `drop_spare` (unback, field reset, guard), and the Drop reach-through"
    );
    assert_eq!(
        teardown::TEARDOWN_FACADE_MUTANTS.len(),
        2,
        "two facade edits: the forward, and what it forwards to"
    );
    assert_eq!(
        teardown::TOTAL,
        18 + 2,
        "TOTAL counts distinct edits (twenty), each counted once"
    );
    assert_eq!(
        teardown::all()
            .iter()
            .map(|r| r.mutants.len())
            .sum::<usize>(),
        18 * 3 + 2,
        "fifty-six sweeps over the four rounds: eighteen core edits x three batteries + two facade edits x one"
    );

    // Label totals, per table: a label added to the wrong table or dropped from one fails here.
    let equiv: Vec<&str> = teardown::TEARDOWN_CORE_MUTANTS
        .iter()
        .filter(|m| m.labels.equiv)
        .map(|m| m.name)
        .collect();
    assert_eq!(
        equiv,
        vec![
            "release_spare skips the owner gate",
            "release_spare runs regardless of HOT",
            "drop_spare releases an empty spare too",
        ],
        "exactly three core edits are claimed equivalent, each for a reason \
         `teardown_equiv_premises_stay_true_sam` re-reads from the source; nothing else in this row may be labelled \
         away: {equiv:?}"
    );
    assert!(
        teardown::TEARDOWN_FACADE_MUTANTS
            .iter()
            .all(|m| !m.labels.equiv),
        "no facade edit is claimed equivalent: both are killed by the park-and-check witness"
    );
    // Nothing in this row is a compile claim. Row 7 labelled eight edits `[compile]` on a type argument that was
    // wrong on all eight, and the engine books a compile failure as a kill, so a bogus label silently inflates the
    // row. An edit here labelled `[compile]` would claim the port cannot express skipping a teardown step, which is
    // false: the runtime edits typecheck as written. Pinning zero means a future label has to be measured first.
    assert_eq!(
        Mutant::count_compile(teardown::TEARDOWN_CORE_MUTANTS),
        0,
        "no core edit is claimed to fail to build"
    );
    assert_eq!(
        Mutant::count_compile(teardown::TEARDOWN_FACADE_MUTANTS),
        0,
        "no facade edit is claimed to fail to build"
    );
    // Four equivalence-bearing rounds: the three core batteries each ride the same three `[equiv]` edits, so twelve
    // swept equivalence rows over three distinct edits; the facade table carries none.
    assert_eq!(
        teardown::all()
            .iter()
            .map(|r| Mutant::count_equiv(r.mutants))
            .sum::<usize>(),
        9,
        "three distinct equivalences ride three core batteries = nine swept equivalence rows, no facade equivalence"
    );
}

/// Every mutant has to actually change the file, and change it inside the function its scope names. The bound comes
/// from the resolved span, not a literal line range, so it survives the file growing.
#[test]
fn teardown_mutants_all_apply_and_are_not_no_ops_sam() {
    let root = repo_root();
    for r in teardown::all() {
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
/// wrong arm or nothing at all. `self.spare = Region::new();` is the case the scope exists for: twice file-wide,
/// once inside `drop_spare`.
#[test]
fn teardown_anchors_are_unique_within_scope_sam() {
    let root = repo_root();
    for r in teardown::all() {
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
fn teardown_scope_separation_is_measured_not_assumed_sam() {
    let root = repo_root();
    let arena = std::fs::read_to_string(root.join(teardown::CORE.path)).expect("core readable");

    // Twice file-wide, so only the scope separates them: `drop_spare` resets `spare` at one site (line 6043) and an
    // adopt/reuse path at the other (line 1337). An unscoped edit of this anchor would be ambiguous, which is why
    // this row's `drop_spare` edits name `drop_spare` rather than trusting the file.
    assert_eq!(
        arena.matches("self.spare = Region::new();").count(),
        2,
        "expected exactly two file-wide occurrences for the scope to separate"
    );
    // Once file-wide, so the scope is a belt rather than the whole mechanism. Each is the only arm of its kind, so a
    // drift that moved the anchor out of its function would show up here first.
    for anchor in [
        "self.release_spare();",
        "while let Some(mut w) = self.state.windows {",
        "while let Some(d) = self.state.large {",
        "if let Some(s) = self.state.standby.take() {",
        "unsafe { crate::region::unback(&s.as_ref().region) };",
        "crate::region::unmap(s.as_ptr().cast(), size_of::<Window>());",
        "while let Some(w) = self.state.idle_window.take() {",
        "crate::region::unmap(ptr, size_of::<Window>());",
        "while let Some(d) = self.state.idle_direct.take() {",
        "crate::region::unmap(ptr, size_of::<Direct>());",
        "unsafe { crate::region::unback(&self.spare) };",
        "self.teardown();",
    ] {
        assert_eq!(
            arena.matches(anchor).count(),
            1,
            "expected a file-wide-unique anchor: {anchor}"
        );
    }
    // The two idle unmaps differ only in the type argument, so the pair is what makes the length-swap edit
    // meaningful: each `unmap(ptr, size_of::<...>())` form appears once and they must stay distinct lengths.
    assert_eq!(
        arena
            .matches("crate::region::unmap(ptr, size_of::<Window>());")
            .count(),
        1,
        "the idle_window unmap anchor is gone or duplicated, so the length-swap edit has no clean target"
    );

    // The facade route: one instance-forward, and the static allocator's differently-named entry that row 7 owns.
    // Row 9 must not be sweeping row 7's scope by accident.
    let facade =
        std::fs::read_to_string(root.join(teardown::FACADE.path)).expect("facade readable");
    assert_eq!(
        facade.matches("self.arena.release_spare();").count(),
        1,
        "the Heap route's forward must be the unique instance-form one"
    );
    assert!(
        facade.contains("pub fn release_spare(&mut self) {"),
        "the instance `Heap::release_spare` (row 9's scope) must still exist with its own signature"
    );
    assert!(
        facade.contains("pub fn release_spare() {"),
        "the static `Allocator::release_spare` (row 7's scope) must still exist; if it was renamed or merged, this \
         row's scope note about what it does NOT own needs re-reading"
    );
    // The two signatures are distinct strings, so `Target::body("heapspare", 0, "pub fn release_spare(&mut self) {")`
    // resolves to the instance form and not the static one.
    assert_ne!(
        "pub fn release_spare(&mut self) {", "pub fn release_spare() {",
        "if these ever collapse to one signature, the facade scope separates nothing"
    );
}

/// Every replacement has to be a *runtime* claim, not a compile failure the engine would book as a kill. The static
/// tier cannot run the compiler on all twenty edits cheaply, so it checks the property that would actually break:
/// a statement-deletion replacement must not orphan a binding the surrounding body reads, a `while` -> `if` swap
/// must preserve the destructuring pattern, and the standby-skip replacement must name types the module imports.
/// `teardown_*_full_sweep_sam` measures the real build; this is the cheap guard against the class of mistake row 7
/// found in its labels.
#[test]
fn teardown_replacements_are_runtime_edits_sam() {
    let root = repo_root();
    let core = std::fs::read_to_string(root.join(teardown::CORE.path)).expect("core readable");
    for r in teardown::all() {
        let view = r.select_targets(&[]);
        for m in view.mutants {
            // A `;` replacement deletes a statement. If the statement bound a live name the body would then read an
            // unbound identifier, so deletions are only allowed where the anchor is a call or an underscored guard
            // binding (`let _access = ...`), whose non-use the compiler accepts.
            if m.new.trim() == ";" {
                let old = m.old.trim();
                let binds = old.starts_with("let ") && !old.contains("let _access");
                assert!(
                    !binds,
                    "{:?}: a `;` replacement would drop a live binding ({:?}) and stop compiling, so an unlabelled \
                     mutant would be booked as a compile kill",
                    m.name, m.old
                );
            }
            // The standby-skip replacement `Option::<NonNull<Window>>::None` must use names the arena module imports,
            // or the edit is a compile failure wearing a runtime label.
            if m.new.contains("Option::<NonNull<Window>>::None") {
                assert!(
                    core.contains("use core::ptr::NonNull;")
                        && core.contains("Window")
                        && core.contains("pub standby: Option<NonNull<Window>>"),
                    "the standby-skip replacement names types the arena module does not import or a field it does \
                     not have"
                );
            }
            // Every `while` -> `if` swap keeps the loop's destructuring binding intact, so no downstream read breaks;
            // only the iteration count changes, which is the behaviour the mutant claims.
            if m.old.starts_with("while let ") && m.new.starts_with("if let ") {
                let lhs = m.old["while let ".len()..]
                    .split(" = ")
                    .next()
                    .unwrap_or("");
                let new_lhs = m.new["if let ".len()..].split(" = ").next().unwrap_or("");
                assert_eq!(
                    lhs.trim(),
                    new_lhs.trim(),
                    "{:?}: the loop->branch swap changed the destructuring pattern, which changes what the body \
                     sees, not just how many times it runs",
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
fn teardown_filters_reach_their_own_battery_sam() {
    let root = repo_root();
    let read = |p: &str| std::fs::read_to_string(root.join(p)).expect("battery readable");
    let unit = read("fibmalloc-core/src/arena_test.rs");
    let scenario = read("fibmalloc-core/tests/uc_slice_test.rs");
    let matrix = read("fibmalloc-core/tests/uc09_teardown_matrix_sam.rs");
    let facade = read("fibmalloc/src/lib.rs");
    let has = |text: &str, f: &str| text.lines().any(|l| l.contains("fn ") && l.contains(f));

    // The unit battery is `teardown-core`'s oracle; every one of its filters must be a real test there.
    for f in teardown::TEARDOWN_CORE.filters {
        assert!(
            has(&unit, f),
            "core filter {f:?} matches no test in arena_test.rs"
        );
    }
    // And the same edits, judged by the two use-case levels, must reach only their own file.
    for f in teardown::TEARDOWN_SCENARIO.filters {
        assert!(
            has(&scenario, f),
            "scenario filter {f:?} matches no case in uc_slice_test.rs"
        );
        assert!(
            !has(&matrix, f),
            "scenario filter {f:?} also matches a matrix case, so the two levels are not separate batteries"
        );
    }
    for f in teardown::TEARDOWN_MATRIX.filters {
        assert!(
            has(&matrix, f),
            "matrix filter {f:?} matches no case in uc09_teardown_matrix_sam.rs"
        );
        assert!(
            !has(&scenario, f),
            "matrix filter {f:?} also matches the scenario case"
        );
    }
    // The matrix is the level-1 battery, so it must actually be a matrix.
    let cases = matrix
        .lines()
        .filter(|l| l.trim_start().starts_with("fn uc09_"))
        .count();
    assert!(
        cases >= 15,
        "the matrix holds {cases} cases; breadth needs a matrix, not a second scenario"
    );
    // The facade round carries both cells: the block-liveness cell (kills the wrong-target mutant) and the
    // park-and-check cell (kills the skipped-forward mutant). Both are needed for the union to close the facade.
    assert_eq!(
        teardown::TEARDOWN_FACADE.filters.len(),
        2,
        "the facade round must ride both the block-liveness cell and the park-and-check cell"
    );
    for f in teardown::TEARDOWN_FACADE.filters {
        assert!(
            has(&facade, f),
            "facade filter {f:?} matches no facade test"
        );
    }
    assert!(
        teardown::TEARDOWN_FACADE
            .filters
            .contains(&"heap_release_spare_routes_to_the_arena_release"),
        "the park-and-check witness must be in the facade filters, since it is the only facade cell that can see a \
         forward replaced with nothing"
    );
}

/// A filter that matches only an `#[ignore]`d cell reports a pass. That would book a kill for a mutant whose only
/// oracle never ran, which is precisely the false-green this row was written out to avoid, so the ignored cells are
/// kept out of the live filter list by construction and that construction is pinned here.
#[test]
fn teardown_ignored_cells_are_not_filters_sam() {
    let root = repo_root();
    let matrix =
        std::fs::read_to_string(root.join("fibmalloc-core/tests/uc09_teardown_matrix_sam.rs"))
            .expect("matrix readable");
    // Which cells are ignored, read from the attribute that precedes each `fn uc09_...` test: for every `#[ignore`
    // line, take the name of the first `fn ` within the next few lines (attribute, doc lines, `#[test]`).
    let lines: Vec<&str> = matrix.lines().collect();
    let ignored: Vec<String> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.trim_start().starts_with("#[ignore"))
        .filter_map(|(i, _)| {
            lines[i + 1..]
                .iter()
                .take(4)
                .find_map(|n| n.strip_prefix("fn "))
                .map(|rest| {
                    rest.trim_end_matches("() {")
                        .trim_end_matches("()")
                        .to_string()
                })
        })
        .collect();
    assert_eq!(
        ignored.len(),
        3,
        "the matrix carries three #[ignore]d RSS cells ({ignored:?}); if that changed, the filter-exclusion rule \
         below and the matrix round header need re-reading"
    );
    for f in teardown::TEARDOWN_MATRIX.filters {
        assert!(
            !ignored.iter().any(|ig| ig == f),
            "matrix filter {f:?} names an #[ignore]d cell, so a match there reports a pass without running and a \
             mutant could be credited with a kill that never happened"
        );
    }
    // The matrix filter list is exactly the non-ignored cells: 21 total minus 3 ignored.
    let total = matrix
        .lines()
        .filter(|l| l.trim_start().starts_with("fn uc09_"))
        .count();
    assert_eq!(
        teardown::TEARDOWN_MATRIX.filters.len(),
        total - ignored.len(),
        "the matrix round must carry every runnable cell and no ignored one"
    );
}

/// ... and the other half of that rule: excluding the RSS cells must not leave any mutant with no oracle. Each of
/// the eighteen core edits is mapped to at least one cell in the *live* filter list that asserts the thing the edit
/// breaks. This is the table the union verdict depends on, so it is stated per mutant rather than trusted to the
/// union test's set logic.
#[test]
fn teardown_matrix_kill_paths_are_parallel_sam() {
    let root = repo_root();
    let matrix =
        std::fs::read_to_string(root.join("fibmalloc-core/tests/uc09_teardown_matrix_sam.rs"))
            .expect("matrix readable");
    let live: Vec<(&str, &[&str])> = vec![
        (
            "teardown drops the release leg",
            &["uc09_teardown_returns_the_spare_address"],
        ),
        (
            "teardown drains only the head window",
            &["uc09_walk_drains_every_window_not_just_the_head"],
        ),
        (
            "teardown drains only the head dedicated range",
            &["uc09_teardown_drains_the_dedicated_list"],
        ),
        (
            "teardown skips the standby arm",
            &["uc09_teardown_releases_a_half_prepared_standby"],
        ),
        (
            "standby backing is never unbacked",
            &["uc09_teardown_returns_the_standby_address"],
        ),
        (
            "standby descriptor is never unmapped",
            &["uc09_teardown_releases_a_half_prepared_standby"],
        ),
        (
            "idle_window drains only the head",
            &["uc09_teardown_drains_a_multi_node_idle_window_list"],
        ),
        (
            "idle_window descriptor is never unmapped",
            &["uc09_teardown_unmaps_the_idle_window_descriptor"],
        ),
        (
            "idle_window unmap uses the Direct length",
            &["uc09_idle_window_descriptor_tail_is_unmapped"],
        ),
        (
            "idle_direct drains only the head",
            &["uc09_teardown_drains_a_multi_node_idle_direct_list"],
        ),
        (
            "idle_direct descriptor is never unmapped",
            &["uc09_teardown_unmaps_the_idle_direct_descriptor"],
        ),
        (
            "release_spare never reaches drop_spare",
            &["uc09_release_returns_the_spare_address_to_the_stack"],
        ),
        (
            "drop_spare clears the field but keeps the address",
            &["uc09_release_returns_the_spare_address_to_the_stack"],
        ),
        (
            "drop_spare forgets to reset the field",
            &["uc09_release_clears_a_parked_spare"],
        ),
        (
            "Drop never calls teardown",
            &["uc09_drop_returns_the_spare_address"],
        ),
    ];
    let equiv_names: Vec<&str> = teardown::TEARDOWN_CORE_MUTANTS
        .iter()
        .filter(|m| m.labels.equiv)
        .map(|m| m.name)
        .collect();
    for (name, cells) in &live {
        assert!(
            teardown::TEARDOWN_CORE_MUTANTS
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
                teardown::TEARDOWN_MATRIX.filters.contains(c),
                "{name:?}'s oracle {c} is not in the matrix filter list"
            );
        }
    }
    // The edits not in the table above are the labelled equivalences, so they need no kill path by design.
    let covered: Vec<&str> = live.iter().map(|(n, _)| *n).collect();
    let unlabelled: Vec<&str> = teardown::TEARDOWN_CORE_MUTANTS
        .iter()
        .map(|m| m.name)
        .filter(|n| !covered.contains(n) && !equiv_names.contains(n))
        .collect();
    assert!(
        unlabelled.is_empty(),
        "these core edits have neither a parallel kill path nor an [equiv] label: {unlabelled:?}"
    );
    // 15 kill-pathed + 3 equivalences = 18.
    assert_eq!(
        live.len() + equiv_names.len(),
        teardown::TEARDOWN_CORE_MUTANTS.len(),
        "every core edit is either kill-pathed or labelled"
    );
}

/// Mutant names are the row key a sweep reports by, so they must be unique within a round and across the two
/// distinct tables, and each edit must ride exactly the batteries its table claims. A core edit that lost a battery
/// would make the union's "killed somewhere" weaker than the row's own claim of three-level breadth; a facade edit
/// that rode a core battery would misattribute a kill to the wrong crate.
#[test]
fn teardown_mutant_names_are_unique_and_ride_their_batteries_sam() {
    for r in teardown::all() {
        let names: Vec<&str> = r.mutants.iter().map(|m| m.name).collect();
        let uniq: std::collections::BTreeSet<&str> = names.iter().copied().collect();
        assert_eq!(
            uniq.len(),
            names.len(),
            "round {} has a duplicate mutant name, so a sweep row could not be attributed to one edit",
            r.name
        );
    }

    let core: std::collections::BTreeSet<&str> = teardown::TEARDOWN_CORE_MUTANTS
        .iter()
        .map(|m| m.name)
        .collect();
    let facade: std::collections::BTreeSet<&str> = teardown::TEARDOWN_FACADE_MUTANTS
        .iter()
        .map(|m| m.name)
        .collect();
    assert_eq!(
        core.len(),
        teardown::TEARDOWN_CORE_MUTANTS.len(),
        "the core table has no duplicate name"
    );
    let overlap: Vec<&&str> = core.iter().filter(|n| facade.contains(*n)).collect();
    assert!(
        overlap.is_empty(),
        "the core and facade tables must not share names: {overlap:?}"
    );
    let mut counts: std::collections::BTreeMap<&str, usize> = Default::default();
    for r in teardown::all() {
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
fn teardown_labels_rest_on_what_the_source_says_sam() {
    let root = repo_root();
    let arena = std::fs::read_to_string(root.join(teardown::CORE.path)).expect("core readable");
    let facade =
        std::fs::read_to_string(root.join(teardown::FACADE.path)).expect("facade readable");

    // The eleven `teardown` arms still read as the anchors claim, so the arm-level mutants are real.
    for anchor in [
        "self.release_spare();",
        "while let Some(mut w) = self.state.windows {",
        "while let Some(d) = self.state.large {",
        "if let Some(s) = self.state.standby.take() {",
        "unsafe { crate::region::unback(&s.as_ref().region) };",
        "crate::region::unmap(s.as_ptr().cast(), size_of::<Window>());",
        "while let Some(w) = self.state.idle_window.take() {",
        "crate::region::unmap(ptr, size_of::<Window>());",
        "while let Some(d) = self.state.idle_direct.take() {",
        "crate::region::unmap(ptr, size_of::<Direct>());",
    ] {
        assert!(
            arena.contains(anchor),
            "`teardown` no longer contains {anchor:?}, so the arm mutant that names it attacks nothing"
        );
    }
    // The replacement texts must NOT already be in the source, or the edit is a no-op the dry run would flag.
    assert!(
        !arena.contains("if let Some(mut w) = self.state.windows {"),
        "the head-drain replacement is already in the source, so the walk mutant is not the one it claims"
    );
    // The two facade arms: the instance forward, and the static entry row 7 owns, still distinct.
    assert!(
        facade.contains("pub fn release_spare(&mut self) {\n        self.arena.release_spare();"),
        "`Heap::release_spare` no longer forwards to `self.arena.release_spare()`, so both facade mutants attack \
         code that is not there"
    );
    assert!(
        !facade.contains("self.arena.teardown();\n        self.arena.release_spare();"),
        "the wrong-target replacement is partially present, so the edit is not a clean forward replacement"
    );
}

/// Each `[equiv]` label is a claim resting on facts in the source, and a claim that goes stale is worse than no
/// claim: the sweep still prints SURVIVED and the row still books it as asserted-equivalent. Every premise is
/// re-read here, so a premise that stops holding fails this test rather than quietly turning a proven equivalence
/// into an unmeasured survivor.
#[test]
fn teardown_equiv_premises_stay_true_sam() {
    let root = repo_root();
    let arena = std::fs::read_to_string(root.join(teardown::CORE.path)).expect("core readable");
    let unit = std::fs::read_to_string(root.join("fibmalloc-core/src/arena_test.rs"))
        .expect("unit readable");
    let config = std::fs::read_to_string(root.join("fibmalloc-core/src/config.rs"))
        .expect("config readable");
    let va = std::fs::read_to_string(root.join("fibmalloc-core/src/va.rs")).expect("va readable");

    // (a) The owner-gate equivalence. Its premise is that no in-process witness can *compete* for the gate, because
    // `Arena` is not `Send`: the state carries `NonNull` fields. The unit test that calls `release_spare` says so
    // itself, and the measured consequence is recorded there ("deleting the `acquire` was confirmed to leave all U7a
    // tests passing"). If a future change makes `Arena: Send`, the witness becomes constructible, this premise is
    // dead, and the label must go back in the table as a live mutant.
    assert!(
        unit.contains("deleting the `acquire` was confirmed to leave all U7a tests passing"),
        "the unit test's own statement of the single-thread unobservability of the gate is gone, so the gate \
         equivalence is no longer a measured claim"
    );
    assert!(
        arena.contains("let _access = self.gate.acquire();"),
        "`release_spare` no longer acquires the owner gate, so the equivalence edits code that is not there"
    );
    assert!(
        arena.contains("pub standby: Option<NonNull<Window>>"),
        "the arena's state has stopped carrying `NonNull` fields, so the not-`Send` premise behind the gate label \
         needs re-deriving"
    );

    // (b) The HOT-arm equivalence. `if const { HOT_ENABLED }` -> `if true` is identical only while the const is
    // true. `HOT_ENABLED = !DOCTOR`, and `DOCTOR = false`, both read here rather than trusted.
    assert!(
        config.contains("pub const HOT_ENABLED: bool = !DOCTOR"),
        "`HOT_ENABLED` is no longer `!DOCTOR`, so the claim that the arm is live needs re-deriving"
    );
    assert!(
        config.contains("pub const DOCTOR: bool = false"),
        "`DOCTOR` is no longer false, so `HOT_ENABLED` may be off and the `if const` arm to `if true` edit would \
         no longer be an equivalence, it would be a mutant that un-gates a cold path"
    );
    assert!(
        arena.contains("if const { HOT_ENABLED } {"),
        "`release_spare` no longer wraps its body in the HOT arm, so the equivalence has no anchor"
    );

    // (c) The empty-spare guard equivalence. Removing `if !self.spare.base.is_null()` makes `drop_spare` call
    // `unback(&Region::new())` on an empty spare. That is equivalent only because `unback` reaches `va::release`,
    // which returns at once on a null slot, so no accounting moves. If `va::release`'s null early-return is removed,
    // this label becomes a real behaviour change and the sweep's SURVIVED row would be lying.
    assert!(
        va.contains("if slot.is_null() {"),
        "`va::release` no longer early-returns on a null slot, so `unback` on an empty region could touch the free \
         list and the guard equivalence would be a behaviour change, not a fast path"
    );
    assert!(
        va.contains("pub unsafe fn release(slot: *mut u8, bytes: usize)"),
        "`va::release`'s signature moved; re-read its null handling before keeping the guard label"
    );
    assert!(
        arena.contains("if !self.spare.base.is_null() {")
            && arena.contains("unsafe { crate::region::unback(&self.spare) };"),
        "`drop_spare` no longer has the guard/unback pair this equivalence is about"
    );
    assert_eq!(
        arena.matches("if !self.spare.base.is_null() {").count(),
        1,
        "the guard now appears {} times, so the edit no longer names one site",
        arena.matches("if !self.spare.base.is_null() {").count()
    );
}

/// The witnesses this row's claims rest on, checked by name *and* by the assertion each one is cited for. A renamed
/// witness is caught by the filter test above; a witness whose load-bearing line was deleted is not, and that is the
/// failure that would turn a real sweep into a report of kills from tests that no longer assert.
#[test]
fn teardown_witnesses_still_assert_what_the_claims_need_sam() {
    let root = repo_root();
    let read = |p: &str| std::fs::read_to_string(root.join(p)).expect("source readable");
    let unit = read("fibmalloc-core/src/arena_test.rs");
    let scenario = read("fibmalloc-core/tests/uc_slice_test.rs");
    let matrix = read("fibmalloc-core/tests/uc09_teardown_matrix_sam.rs");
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

    // Claim 1: the scenario actually parks a spare, so teardown's release leg is reachable. This is the defect the
    // old scenario had - it asserted on an arena that parked nothing, so deleting the leg passed.
    let sc = body(&scenario, "uc09_arena_teardown_returns_its_memory");
    assert!(
        sc.contains("!a.state.spare.base.is_null()") && sc.contains("a.teardown()"),
        "the scenario no longer parks a spare before teardown, which is the only reason the release leg is reached"
    );
    // Claim 2: the scenario asks the va stack, not just the field, so a cleared-without-unbacked spare is caught.
    assert!(
        sc.contains("va::carve(FIB_UNIT) == spare_base"),
        "the scenario no longer reads the va stack for the released spare address, so the skip-unback mutant has no \
         level-0 oracle"
    );
    // Claim 3: the matrix's spare-address cells are the level-1 oracle for the same edit, one per entry point.
    for (cell, needle) in [
        (
            "uc09_release_returns_the_spare_address_to_the_stack",
            "va_reuses(base)",
        ),
        ("uc09_teardown_returns_the_spare_address", "va_reuses(base)"),
        ("uc09_drop_returns_the_spare_address", "va_reuses"),
    ] {
        let b = body(&matrix, cell);
        assert!(
            b.contains(needle),
            "{cell} no longer contains {needle:?}, so it cannot see an address that was never handed back"
        );
    }
    // Claim 4: the standby arm has both a maps oracle and an address oracle.
    assert!(
        body(&matrix, "uc09_teardown_releases_a_half_prepared_standby").contains("mapped(ptr)"),
        "the standby cell no longer checks the descriptor mapping, so a skipped standby unmap has no oracle"
    );
    assert!(
        body(&matrix, "uc09_teardown_returns_the_standby_address").contains("va_reuses(base)"),
        "the standby address cell no longer reads the va stack, so a skipped standby unback has no oracle"
    );
    // Claim 5: the two multi-node cells assert a depth precondition, not just an empty list, or they would pass on a
    // one-element list that a head-only drain fully empties.
    for cell in [
        "uc09_teardown_drains_a_multi_node_idle_window_list",
        "uc09_teardown_drains_a_multi_node_idle_direct_list",
    ] {
        let b = body(&matrix, cell);
        assert!(
            b.contains(">= 2"),
            "{cell} no longer asserts a multi-node precondition, so it would pass on a single-descriptor list and \
             prove nothing about the walk"
        );
    }
    // Claim 6: the tail cell reads the descriptor's last page, which is the only address the length-swap changes.
    let tail = body(&matrix, "uc09_idle_window_descriptor_tail_is_unmapped");
    assert!(
        tail.contains("size_of::<Window>() - 1"),
        "the tail cell no longer addresses the descriptor's final page, so a Window->Direct length swap would go \
         unmeasured"
    );
    // Claim 7: the facade park-and-check witness asserts both halves - the field drained, and the boot window kept.
    let fr = body(&facade, "heap_release_spare_routes_to_the_arena_release");
    assert!(
        fr.contains("spare.base.is_null()") && fr.contains("window_count, 1"),
        "the facade witness no longer separates a release from a teardown (field + window_count), so one of the two \
         facade mutants has no oracle"
    );
    // Claim 8: the unit witness still reads the field, which is what `teardown-core` alone can see - and, with it,
    // documented, that it cannot see the gate.
    let u = body(&unit, "release_spare_drops_the_retained_mapping");
    assert!(
        u.contains("a.state.spare.base.is_null()") && u.contains("a.state.spare.bytes, 0"),
        "the unit release witness no longer asserts the field is cleared, which is the whole of the unit battery's \
         oracle for `drop_spare`"
    );
}

/// The engine's own loop, exercised on these tables against canned output, run **hermetically** so it never writes
/// the real tree while other tests read it. Every edit seen failing is a runtime kill, a labelled equivalence
/// survives as asserted, and a battery that ran zero tests is vacuous rather than a kill. This is the cheap half of
/// "the harness measures what the report says it measured", and it is what runs in an ordinary `cargo test`.
#[test]
fn teardown_sweep_loop_classifies_canned_output_sam() {
    for r in teardown::all() {
        let tmp = hermetic_copy(r);
        let view = r.select_targets(&[]);
        let mut outs: Vec<String> = Vec::new();
        for m in r.mutants {
            outs.push(if m.labels.equiv {
                "running 12 tests\ntest result: ok. 12 passed; 0 failed; 0 ignored; measured\n"
                    .to_string()
            } else {
                "running 12 tests\ntest alpha ... FAILED\ntest result: FAILED. 9 passed; 3 failed\n"
                    .to_string()
            });
        }
        let expected_kills = r.mutants.iter().filter(|m| !m.labels.equiv).count();
        let expected_equiv = Mutant::count_equiv(r.mutants);
        let expected_compile = Mutant::count_compile(r.mutants);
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
            "the equivalence assertion count for the {} round",
            r.name,
        );
        assert_eq!(
            rep.unexpected_kills,
            Vec::<String>::new(),
            "round {}",
            r.name
        );
        assert!(rep.restored, "the sweep must leave the tree clean");
        let killed_compile = rep
            .rows
            .iter()
            .filter(|row| row.status == Status::KilledCompile)
            .count();
        assert_eq!(
            killed_compile, expected_compile,
            "compile-labelled edits must land in the compile bucket for the {} round",
            r.name,
        );
        assert!(rep.passes(), "round {} must pass: {}", r.name, rep.text());

        // And the vacuous shape: a battery that ran no tests measures nothing, whatever else the run printed.
        let mut backend = Scripted::new(&[
            "running 0 tests\ntest result: ok. 0 passed; 0 failed; 0 ignored; measured\n",
        ]);
        let rep = sweep(&view, &tmp, &Default::default(), &mut backend);
        assert_eq!(
            rep.killed, 0,
            "round {}: a zero-test run is not a kill",
            r.name
        );
        assert!(
            rep.invalid > 0 || rep.gaps.len() + rep.equivalences.len() == r.mutants.len(),
            "round {}: a vacuous sweep must be visible as invalid or as an asserted equivalence, not as a clean \
             result: {}",
            r.name,
            rep.summary_line()
        );
        assert!(!rep.passes(), "a vacuous sweep cannot pass: {}", r.name);

        std::fs::remove_dir_all(&tmp).expect("temp removed");
    }
}

/// The parity contract: the row 9 rounds must not disturb the generated catalogue's numbers.
#[test]
fn teardown_rounds_are_not_counted_in_the_generated_catalogue_sam() {
    let names: Vec<&str> = fibmalloc_sam_tools::mutate_rounds::all()
        .iter()
        .map(|r| r.name)
        .collect();
    for n in [
        "teardown-core",
        "teardown-scenario",
        "teardown-matrix",
        "teardown-facade",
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
/// discipline as `mutate_usage_sam.rs`, including the shared lease file, so two whole-tree sweeps cannot interleave.
///
/// The pass criterion is the union across the batteries, not this round alone. Each report is written to
/// `evidence-sam/` so `teardown_union_closes_the_row_sam` can read all four back and check that every distinct edit
/// is killed somewhere, labelled with a premise, or a gap. Asserting `gaps.is_empty()` per round instead would
/// demand what the level split exists to refuse: that each battery independently see every edit. The unit battery
/// cannot see an unback it does not read, and a facade module cannot see an arena arm it does not drive.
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
fn evidence_path(round: &str) -> std::path::PathBuf {
    fibmalloc_sam_tools::evidence::resolve_report(
        &fibmalloc_sam_tools::evidence::evidence_dir(),
        round,
    )
}

/// The runner that judges each round, keyed by the round's name.
///
/// Shared by the sweeps and by the closure gate. Row 9 built a runner inside each test, so a gate that
/// wanted to ask "which battery produced this kill?" had nothing to ask it about, and its reports carried
/// no identity at all: every verdict was attributed to a file nothing hashed.
pub(crate) fn runner_for(name: &str) -> mutate::Runner {
    let core = mutate::Runner {
        pkg: "fibmalloc-core".to_string(),
        lib: false,
        ..Default::default()
    };
    match name {
        "teardown-core" => mutate::Runner { lib: true, ..core },
        // A fresh runner per arm: `with_target` pushes onto `extra`, so sharing one value between two
        // arms would give the second round the first one's harness as well as its own.
        "teardown-scenario" => mutate::Runner {
            pkg: "fibmalloc-core".to_string(),
            lib: false,
            ..Default::default()
        }
        .with_target("uc_slice_test"),
        "teardown-matrix" => mutate::Runner {
            pkg: "fibmalloc-core".to_string(),
            lib: false,
            ..Default::default()
        }
        .with_target("uc09_teardown_matrix_sam"),
        // `--lib` on the facade crate, with no target named: the oracle for these two edits is the
        // facade's own inline module, so the unit tests are the whole battery.
        "teardown-facade" => mutate::Runner {
            pkg: "fibmalloc".to_string(),
            lib: true,
            ..Default::default()
        },
        _ => mutate::Runner::default(),
    }
}

/// The verbatim report plus the header a later verdict needs. `Report::text()` prints the human rows and the
/// summary lines but not the round name or the battery, and those are what make a kill attributable
/// (`teardown-core` and `teardown-matrix` judge the same eighteen edits through different oracles). The `verdict`
/// lines are the machine-readable copy of `report.rows`, written from the struct rather than re-parsed from its
/// `Display` output, because the human line puts a free-form detail and a flag after the name and the names
/// themselves are multi-word prose.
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
    // Which bytes this sweep judged, and which batteries judged them. Without the oracle files hashed,
    // a report proves the source was current and says nothing about the assertions that produced a kill.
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
    /// Mutants the report says were not measured. A clean sweep has none; `Report::text()` only mentions masking
    /// when something was masked, so the header line is what makes the zero readable.
    masked: Option<usize>,
    /// edit name to verdict label, with the scope key it was attacked in.
    rows: Vec<(String, String, String)>,
}

/// Read a recorded report. Anything that is not a `verdict` line is the human report, kept for the reader; the
/// summary line is kept because the union test checks it says `bad=0 restored=yes`.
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

/// The row-9 verdict, read off the recorded reports rather than reasoned: every distinct edit in the four rounds is
/// either killed by at least one battery, labelled `[equiv]` with premises the tests above re-read from the source,
/// or a gap that fails here. Per-round survivors are expected and are not a defect - the unit battery reads a field
/// and cannot see an address, which is the whole reason there are three core batteries. What is *not* acceptable is
/// an edit that no battery killed and no premise explains. This runs un-gated on `FIBMALLOC_MUTATE_FULL` (like row
/// 7): the reports are committed under `evidence-sam/`, so a missing or short file is a failure rather than a skip.
#[test]
fn teardown_union_closes_the_row_sam() {
    let mut by_round: std::collections::BTreeMap<String, RoundEvidence> = Default::default();
    let mut missing: Vec<&str> = Vec::new();
    for r in teardown::all() {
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
        "no recorded report for {missing:?}; row 9's breadth claim needs all four sweeps on file. Re-measure with \
         FIBMALLOC_MUTATE_FULL=1 cargo test -p fibmalloc-sam-tools --test mutate_teardown_sam -- \
         --exact teardown_<round>_full_sweep_sam, which writes evidence-sam/<round>.txt."
    );

    // Each round's rows must carry the names its table declares, so a stale file from a renamed round cannot be
    // counted toward the union.
    for r in teardown::all() {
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
        ("core", teardown::TEARDOWN_CORE_MUTANTS),
        ("facade", teardown::TEARDOWN_FACADE_MUTANTS),
    ] {
        for m in table.1 {
            let rounds: Vec<&str> = teardown::all()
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
        teardown::all().len(),
        lines.join("\n")
    );
    assert!(
        gaps.is_empty(),
        "row 9 is not closed by the union: {}\n",
        gaps.join("\n")
    );
    // Quantitative close: 15 core + 2 facade edits killed, 3 core labelled equivalent = 20 distinct edits.
    assert_eq!(
        killed_edits, 17,
        "seventeen of the twenty distinct edits must be killed by at least one battery; the other three core edits \
         are labelled `[equiv]`"
    );
    // And each recorded round was clean in the ways a single round can be: nothing masked, nothing invalid, the tree
    // restored. The per-round sweep tests assert this for the run they make; re-reading it here means a stale file
    // cannot claim a pass the summary line does not support.
    for r in teardown::all() {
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
        // The command is re-derived from the round's runner rather than trusted because it is non-empty:
        // a report swept against a different package, target, or filter set is a different measurement, and
        // before this the only check on the line was that it existed.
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

/// The core sweep: the eighteen edits, judged by the arena unit tests. `--lib` is the battery, and no target is
/// named, so cargo runs the unit module the witnesses live in. This is the round expected to *survive* the skip-unback
/// edit: the unit tests read `spare`, not the va stack, and that survivor is the row's evidence for why the matrix
/// battery exists.
#[test]
fn teardown_core_full_sweep_sam() {
    sweep_round(
        &teardown::TEARDOWN_CORE,
        &mut runner_for("teardown-core"),
        "teardown core",
    );
}

/// The level-0 sweep: the same eighteen edits, judged by the integration scenario. The target is named because
/// `lib = false` alone would run every target in the package, cargo would stop at the first failure, and the
/// classifier would sum whatever summaries it saw, crediting the scenario with kills another binary produced.
#[test]
fn teardown_scenario_full_sweep_sam() {
    sweep_round(
        &teardown::TEARDOWN_SCENARIO,
        &mut runner_for("teardown-scenario"),
        "teardown scenario",
    );
}

/// The level-1 breadth sweep: the same edits, judged by the matrix. The default parallel runner is deliberate - the
/// filter list holds only the eighteen non-ignored cells, so a kill reported here is a kill that actually ran.
#[test]
fn teardown_matrix_full_sweep_sam() {
    sweep_round(
        &teardown::TEARDOWN_MATRIX,
        &mut runner_for("teardown-matrix"),
        "teardown matrix",
    );
}

/// The facade sweep: the two route edits, judged by the facade's inline module. `--lib` on the `fibmalloc` package
/// is the battery, which is where the park-and-check witness lives; no integration target is named because the
/// facade row's oracle is that one module.
#[test]
fn teardown_facade_full_sweep_sam() {
    sweep_round(
        &teardown::TEARDOWN_FACADE,
        &mut runner_for("teardown-facade"),
        "teardown facade",
    );
}
