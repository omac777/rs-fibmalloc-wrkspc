//! Mutation battery: the hand-authored row 7 USAGE rounds, over the `musage`-style introspection surface.
//!
//! Same two-tier split as `mutate_align_sam.rs`: everything except the `*_full_sweep_sam` tests reads files and
//! runs no `cargo`, so it belongs in an ordinary test run; the sweeps rebuild once per mutant and are opt-in
//! through `FIBMALLOC_MUTATE_FULL=1`.
//!
//! This is the battery that has to pass before dashboard row 7 moves from 75 to 100. Row 7 was at 75 because the
//! level-0 scenario and the level-1 matrix pass while nothing had attacked the const-query block at the source: a
//! counter that reads the wrong atomic, a class table in the wrong order, an extent mask applied to the wrong
//! address, or a facade that reports the grant instead of the payload. Those tests assert the right values and no
//! existing round had a scope whose signature is any of the lines that compute them, so the assertions were never
//! attacked, and an introspection query that answers the wrong number is exactly the kind of defect an "is the
//! query inert" assertion cannot see. That is the gap this battery closes.
//!
//! Six rounds. Three of them (`usage-core`, `usage-scenario`, `usage-matrix`) sweep the same twenty-seven core edits
//! against three different batteries - the arena unit tests, the level-0 scenario, the level-1 matrix - one sweeps
//! the seven facade edits against the facade's own batteries, one re-sees those same edits through the C entry points
//! in a real preloaded child and through the process-wide allocator, and one sweeps the four shim entry-point edits
//! against that child. The split is deliberate: an earlier draft put the facade and ABI edits in one round and a
//! survivor there would not say which crate missed it, and a second draft carried shim target scopes in a round
//! whose only file was the facade, which the engine rejects before it reaches a test. One file per round keeps every
//! row attributable. `fibmalloc-abi` has no test harness and cannot have one (building its source as a test binary
//! would define strong `malloc`/`free` in the process running the suite), so the preloaded child is its only oracle.
//!
//! # The traps the static tier is written against
//!
//! * An anchor that matches nothing does not fail; it reports "0 mutants applicable", which reads as a clean sweep
//!   and measures nothing. `dry_run` turns that into a hard failure, and
//!   `usage_anchors_are_unique_within_scope_sam` catches an anchor that still exists but has drifted out of the
//!   function it was meant to edit. Both drafts of the rounds had at least one anchor that is not in the source at
//!   all (`Self::account(tier4, t)`, and a facade replacement naming `FIB_UNIT` which the facade crate does not
//!   import), and both would have been reported as survivors of edits that never happened.
//! * A filter that matches nothing is a silent no-op, so every filter is checked against the test names that exist
//!   in the battery it is passed to, and the scenario/matrix filters are checked for *disjointness*: cargo stops at
//!   the first failing target, so a filter that reaches both binaries would let one level be credited with the
//!   other's kills.
//! * A `[compile]` or `[equiv]` label is a claim, not a result. The first draft labelled eight edits `[compile]` on
//!   a type argument that was wrong on all eight, which is exactly the failure this trap describes: the bucket books
//!   a kill the compiler never refused. So the labels are measured, not reasoned (`usage_compile_labels_measured_sam`
//!   in `probe_labels_usage_sam.rs` writes each labelled edit into its file and asks `cargo check`), the label set is
//!   pinned by name, and the reason each remaining one rests on is re-read from the source. A label whose basis has
//!   been deleted is a claim about behaviour the contract no longer makes.
//! * An omission is indistinguishable from an oversight unless it is checked, so the two candidate edits this row
//!   deliberately does not make are pinned to the source facts that justify them.

use fibmalloc_sam_tools::mutate;
use fibmalloc_sam_tools::mutate_rounds_usage as usage;

use mutate::{
    Mutant, Report, Scripted, Status, apply_mutant, dry_run, full_sweeps_enabled, options_from_env,
    repo_root, round_selected, sweep,
};

/// The always-run tier, for all six rounds: scopes resolve against the current sources, every anchor applies, and
/// each round stays honest about its size.
#[test]
fn usage_rounds_resolve_against_the_current_source_sam() {
    let root = repo_root();
    let paths: Vec<std::path::PathBuf> = usage::all()
        .iter()
        .flat_map(|r| r.files.iter().map(|f| root.join(f.path)))
        .collect();
    let before: Vec<Vec<u8>> = paths
        .iter()
        .map(|p| std::fs::read(p).expect("round file readable"))
        .collect();

    for r in usage::all() {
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
                "round {} scope {:?} names file index {} but the round carries {} file(s) - this is the shape \
                 error one of the drafts had, and the engine rejects it before any test runs",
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

/// The row's arithmetic: thirty-eight distinct edits, ninety-nine sweeps, because the core table rides three
/// batteries and the facade table rides two. Overlap stated as a number rather than left to prose, and pinned to the
/// tables.
#[test]
fn usage_expectations_are_recorded_and_stated_sam() {
    assert_eq!(
        usage::USAGE_CORE_MUTANTS.len(),
        27,
        "twenty-seven core edits: two footprint, six class-table, two buffer, ten pointer-query, four counter \
         writer, three release-side"
    );
    assert_eq!(usage::USAGE_FACADE_MUTANTS.len(), 7, "seven facade edits");
    assert_eq!(usage::USAGE_ABI_MUTANTS.len(), 4, "four shim edits");
    assert_eq!(
        usage::TOTAL,
        27 * 3 + 7 * 2 + 4,
        "twenty-seven core edits x three batteries (unit, scenario, matrix) + seven facade edits x two (facade \
         batteries, the C route) + four shim edits x one (the child)"
    );
    assert_eq!(
        usage::TOTAL,
        usage::all().iter().map(|r| r.mutants.len()).sum::<usize>(),
        "TOTAL must track the tables across every round"
    );

    // Label totals, per table: a label added to the wrong table or dropped from one fails here.
    let equiv: Vec<&str> = usage::USAGE_CORE_MUTANTS
        .iter()
        .filter(|m| m.labels.equiv)
        .map(|m| m.name)
        .collect();
    assert!(
        equiv.is_empty(),
        "no core edit is claimed equivalent; the release-side reservation confusion is observable because `back` \
         rounds to a 2 MiB granule while the dedicated witnesses ask for 700,000 and 3,000,000 bytes: {equiv:?}"
    );
    assert!(
        usage::USAGE_FACADE_MUTANTS.iter().all(|m| !m.labels.equiv),
        "no facade edit is claimed equivalent"
    );
    let abi_equiv: Vec<&str> = usage::USAGE_ABI_MUTANTS
        .iter()
        .filter(|m| m.labels.equiv)
        .map(|m| m.name)
        .collect();
    assert_eq!(
        abi_equiv,
        vec!["trim body emptied"],
        "row 7 has exactly one measured equivalence: the trim body, whose entry still reports 1 and whose \
         reclaim no battery reads"
    );
    // Nothing in this row is a compile claim. The first draft labelled eight edits `[compile]` on a type argument
    // that was wrong on every one of them (`owned` binds a bool, `self.size_of_alloc(p) != 0` is a bool
    // expression), and the probe re-measures the whole table on both sides of the claim: a `[compile]` label that
    // builds and an unlabelled edit that does not each fail it. Until that probe runs green against a table with
    // labels in it, an empty label set is what the measurement supports.
    assert_eq!(
        Mutant::count_compile(usage::USAGE_CORE_MUTANTS),
        0,
        "no core edit is claimed to fail to build; see the probe's measured inventory"
    );
    assert_eq!(
        Mutant::count_compile(usage::USAGE_FACADE_MUTANTS),
        0,
        "no facade edit is claimed to fail to build; the first draft's two labels were measured false"
    );
    assert_eq!(
        Mutant::count_compile(usage::USAGE_ABI_MUTANTS),
        0,
        "every shim edit is a runtime claim through the child"
    );
}

/// Every label is a claim re-read from the source rather than trusted. A `[compile]` label claims the port's type
/// rules reject the edit where it lands; a `[equiv]` label claims the entry's own documented contract makes the two
/// forms indistinguishable. Both claims go stale silently: an anchor that moves makes a labelled edit a different
/// edit, and a doc comment that changes its wording makes an equivalence about a promise that is no longer made.
#[test]
fn usage_labels_rest_on_what_the_source_says_sam() {
    let root = repo_root();
    let arena = std::fs::read_to_string(root.join("fibmalloc-core/src/arena.rs")).expect("core readable");
    let facade = std::fs::read_to_string(root.join("fibmalloc/src/lib.rs")).expect("facade readable");
    let abi = std::fs::read_to_string(root.join("fibmalloc-abi/src/lib.rs")).expect("abi readable");

    // The edits the first draft labelled `[compile]` still attack the shapes they name, which is what makes them
    // runtime claims rather than nothing. `owned` is a bool bound from the owner comparison, and the query arms
    // still forward, so `true` substitutes for a whole comparison cleanly. If any of these lines moves, the
    // corresponding mutant edits code that is no longer there and the round reports a survivor for an edit that
    // never happened.
    assert!(
        arena.contains("let owned = unsafe { &*region }.owner == self.const_owner();"),
        "the owner comparison `every pointer reads as ours` edits has changed shape; its runtime claim needs \
         re-deriving"
    );
    assert!(
        !arena.contains("let owned = true;"),
        "the replacement text is already in the source, so the edit is not the one it claims"
    );
    assert!(
        arena.contains("self.size_of_alloc(p) != 0"),
        "`present` no longer forwards through a comparison, so `present follows extent` attacks nothing"
    );
    assert!(
        arena.contains("self.present(p)"),
        "`is_valid_block` no longer forwards to `present`, so `valid answers present` attacks nothing"
    );
    assert!(
        arena.contains("&& unsafe { &*region }.owner == self.const_owner()"),
        "`has_provenance` no longer conjunctions the owner test, so `provenance skips the owner test` attacks \
         nothing"
    );
    // The facade refusals: `usable_size` still answers `usize` and still refuses through `grant_extent`, and
    // `is_ours` still compares the payload size with 0.
    assert!(
        facade.contains("pub fn usable_size(state: &ArenaState, p: *const u8) -> usize {"),
        "`usable_size`'s return type moved off `usize`, so `usable answers a granule for a pointer it refuses` \
         is no longer a well-typed edit"
    );
    assert!(
        facade.contains("usable_size(state, p) != 0"),
        "`is_ours` no longer compares the payload size with 0, so `owns answers for every pointer` attacks nothing"
    );

    // The label sets, pinned by name. The compile bucket is empty because the probe measured every one of the
    // first draft's eight labels false; the runtime claims stay runtime claims until a build disagrees.
    let core_compile: std::collections::BTreeSet<&str> =
        usage::USAGE_CORE.compile_names().into_iter().collect();
    assert!(!core_compile.contains("released direct answers like a live one"));
    assert!(
        core_compile.is_empty(),
        "no core edit is labelled `[compile]`: {core_compile:?}"
    );
    assert!(
        usage::USAGE_FACADE.compile_names().is_empty(),
        "no facade edit is labelled `[compile]`: {:?}",
        usage::USAGE_FACADE.compile_names()
    );
    assert_eq!(
        usage::USAGE_ABI.compile_names(),
        Vec::<&str>::new(),
        "no shim edit is labelled `[compile]`"
    );
    assert_eq!(
        usage::USAGE_ABI.equivalence_names(),
        vec!["trim body emptied"],
        "exactly one shim edit is claimed equivalent"
    );

    // The one equivalence: `malloc_trim`'s doc says the reclaim is not promised, so an emptied body and a
    // forwarding body are indistinguishable to every caller-visible oracle. If the doc is changed to a promise,
    // the label is wrong and this fails rather than the sweep quietly reporting a survivor. The doc is the whole
    // `///` block above the entry, not its last line: the last line is the `# Safety` note, which says nothing
    // about RSS either way, so a tail-only read would pass on the wrong paragraph.
    let trim = abi
        .find("pub unsafe extern \"C\" fn malloc_trim(_pad: usize) -> c_int {")
        .expect("malloc_trim entry point");
    let doc = doc_block(&abi[..trim]);
    assert!(
        doc.contains("RSS") && doc.contains("not being promised"),
        "malloc_trim no longer documents that RSS is not promised, so `[equiv]` on `trim body emptied` is a claim \
         about a contract that has changed: {doc}"
    );
    // And the entry still answers with the convention the sibling edit flips, or that mutant is not attacking the
    // return value it names.
    assert_eq!(
        abi[trim..].matches("Allocator::release_spare();").count(),
        1,
        "malloc_trim's forwarding call is no longer uniquely addressable"
    );
    assert!(
        abi[trim..].contains("Allocator::release_spare();\n    1"),
        "malloc_trim no longer returns 1, so `ABI trim reports the other convention` attacks the wrong literal"
    );
}

/// The `///` doc block that documents `before`'s first item, skipping the attributes and blank lines between the
/// block and the item. Walking back from the last line of the prefix would stop on `#[unsafe(no_mangle)]` and
/// return nothing, and taking only the tail would land on the `# Safety` note.
fn doc_block(before: &str) -> String {
    let mut lines: Vec<&str> = Vec::new();
    for l in before.lines().rev() {
        let t = l.trim();
        if t.starts_with("///") {
            lines.push(t);
        } else if t.is_empty() || t.starts_with("#[") || t.starts_with("#!") {
            continue;
        } else {
            break;
        }
    }
    lines.reverse();
    lines.join("\n")
}

/// Mutant names are unique within a round. Across rounds the core table repeats on purpose (three batteries) and
/// the facade table twice; nothing else may repeat, or a sweep row cannot be attributed to one edit.
#[test]
fn usage_mutant_names_are_unique_sam() {
    for r in usage::all() {
        let names: Vec<&str> = r.mutants.iter().map(|m| m.name).collect();
        let uniq: std::collections::BTreeSet<&str> = names.iter().copied().collect();
        assert_eq!(
            uniq.len(),
            names.len(),
            "round {} has a duplicate mutant name, so a sweep row could not be attributed to one edit",
            r.name
        );
    }

    let core: std::collections::BTreeSet<&str> =
        usage::USAGE_CORE_MUTANTS.iter().map(|m| m.name).collect();
    let facade: std::collections::BTreeSet<&str> =
        usage::USAGE_FACADE_MUTANTS.iter().map(|m| m.name).collect();
    let mut counts: std::collections::BTreeMap<&str, usize> = Default::default();
    for r in usage::all() {
        for m in r.mutants {
            *counts.entry(m.name).or_default() += 1;
        }
    }
    let overlap: Vec<&&str> = core.iter().filter(|n| facade.contains(*n)).collect();
    assert!(
        overlap.is_empty(),
        "the core and facade tables must not share names: {overlap:?}"
    );
    for n in core {
        assert_eq!(
            counts[n],
            3,
            "core edit {n:?} must ride exactly three batteries: unit, scenario, matrix"
        );
    }
    for n in facade {
        assert_eq!(
            counts[n],
            2,
            "facade edit {n:?} must ride exactly two batteries: the facade pair and the C route"
        );
    }
    for m in usage::USAGE_ABI_MUTANTS {
        assert_eq!(
            counts[m.name],
            1,
            "shim edit {:?} must appear in exactly one round, since only USAGE_ABI links that crate",
            m.name
        );
    }
}

/// Each `old` must occur exactly once *inside its scope*. Whole-file uniqueness is not required and is false here:
/// the tier charge appears in both `new_small` and `whole`, and the `get_mut(4)` slot guard in both `dedicated` and
/// `drop_direct`, so the in-body count is what `apply_in_span` respects when it resolves the mutant's target and
/// edits inside that span.
#[test]
fn usage_anchors_are_unique_within_scope_sam() {
    let root = repo_root();
    for r in usage::all() {
        for t in r.targets {
            let text = std::fs::read_to_string(root.join(r.files[t.file].path))
                .expect("round file readable");
            let span = t
                .span(&text)
                .unwrap_or_else(|e| panic!("round {} scope {:?} does not resolve: {e}", r.name, t.key));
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

/// The scope has to be doing real work for the edits where it is the only thing that separates them, and be
/// harmless where the anchor is already unique. Both directions are pinned so a future edit that makes one of these
/// anchors unique (or duplicates another) fails here instead of silently changing what a scope means.
#[test]
fn usage_scope_separation_is_measured_not_assumed_sam() {
    let root = repo_root();
    let arena = std::fs::read_to_string(root.join("fibmalloc-core/src/arena.rs")).expect("core readable");
    let abi = std::fs::read_to_string(root.join("fibmalloc-abi/src/lib.rs")).expect("abi readable");

    // Twice file-wide, so only the scope separates them. The mapped-bytes writers are *not* in this list: the
    // `saturating_add` site (in `dedicated`) and the `saturating_sub` site (in `drop_direct`) are each unique
    // file-wide, so the scope is a belt there rather than the whole mechanism, and a future fourth writer to
    // `mapped_bytes` moves the pair above and fails this line.
    for anchor in [
        "Self::account(&self.tier_bytes[tier], charged.saturating_add(bytes));",
        "if let Some(tier4) = self.tier_bytes.get_mut(4) {",
    ] {
        assert_eq!(
            arena.matches(anchor).count(),
            2,
            "expected exactly two file-wide occurrences for the scope to separate: {anchor}"
        );
    }
    // Once file-wide, so the scope is a belt rather than the whole mechanism.
    for anchor in [
        "Self::account(&self.mapped_bytes, mapped.saturating_add(bytes));",
        "Self::account(&self.mapped_bytes, mapped.saturating_sub(bytes));",
        "Self::account(tier4, t.saturating_sub(bytes));",
        "let bytes = dr.region.bytes;",
        "pub unsafe fn extent(region: *const Region, p: *const u8) -> usize {",
    ] {
        assert_eq!(
            arena.matches(anchor).count(),
            1,
            "expected a file-wide-unique anchor: {anchor}"
        );
    }
    // The shim's null guard: six `if p.is_null() {` file-wide, which is why the anchor carries its `return 0;`
    // line, and even then only one of them is inside `malloc_usable_size`.
    assert!(
        abi.matches("if p.is_null() {").count() >= 5,
        "the shim's null-guard anchors are no longer duplicated, so the block anchor's rationale is stale"
    );
    assert_eq!(
        abi.matches("if p.is_null() {\n        return 0;").count(),
        1,
        "exactly one null guard in the shim returns 0"
    );
}

/// Every mutant has to actually change the file, and change it inside the function named by its scope. The bound
/// comes from the resolved span, not a literal line range, so it survives the file growing.
#[test]
fn usage_mutants_all_apply_and_are_not_no_ops_sam() {
    let root = repo_root();
    for r in usage::all() {
        let view = r.select_targets(&[]);
        for m in &view.mutants {
            let t = view.target(m.target).expect("every mutant names a scope that exists");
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

/// The filters must resolve to tests that exist, and the three core batteries must be *separate* batteries. If a
/// scenario filter also matched a matrix case, cargo's fail-fast would let one level be credited with kills the
/// other produced, which is the defect the level split exists to avoid.
#[test]
fn usage_filters_reach_their_own_battery_sam() {
    let root = repo_root();
    let read = |p: &str| std::fs::read_to_string(root.join(p)).expect("battery readable");
    let unit = read("fibmalloc-core/src/arena_test.rs");
    let scenario = read("fibmalloc-core/tests/uc06_usage_sam.rs");
    let matrix = read("fibmalloc-core/tests/uc06_usage_matrix_sam.rs");
    let facade = read("fibmalloc/src/lib.rs");
    let surface = read("fibmalloc/tests/facade_surface_sam.rs");
    let child = read("fibmalloc/tests/abi_interpose_sam.rs");
    let global = read("fibmalloc/tests/global_allocator_sam.rs");
    let has = |text: &str, f: &str| {
        text.lines()
            .any(|l| l.contains("fn ") && l.contains(f))
    };

    // The unit battery is `usage-core`'s oracle; every one of its filters must be a real test there.
    for f in usage::USAGE_CORE.filters {
        assert!(has(&unit, f), "core filter {f:?} matches no unit test in arena_test.rs");
    }
    // And the same edits, judged by the two use-case levels, must reach only their own file.
    for f in usage::USAGE_SCENARIO.filters {
        assert!(
            has(&scenario, f),
            "scenario filter {f:?} matches no case in uc06_usage_sam.rs"
        );
        assert!(
            !has(&matrix, f),
            "scenario filter {f:?} also matches a matrix case, so the two levels are not separate batteries"
        );
    }
    for f in usage::USAGE_MATRIX.filters {
        assert!(
            has(&matrix, f),
            "matrix filter {f:?} matches no case in uc06_usage_matrix_sam.rs"
        );
        assert!(
            !has(&scenario, f),
            "matrix filter {f:?} also matches the scenario case"
        );
    }
    // The matrix is the level-1 battery, so it must actually be a matrix.
    let cases = matrix
        .lines()
        .filter(|l| l.trim_start().starts_with("fn uc06_"))
        .count();
    assert!(cases >= 5, "the matrix holds {cases} cases; breadth needs a matrix");

    // The facade round spans two batteries, so each filter must resolve in one of them and every witness the row
    // cites must still be present.
    for f in usage::USAGE_FACADE.filters {
        assert!(
            has(&facade, f) || has(&surface, f),
            "facade filter {f:?} matches neither the inline unit module nor facade_surface_sam"
        );
    }
    assert!(
        has(&facade, "heap_introspection_reports_the_payload_not_the_grant"),
        "the payload-not-grant witness this row adds must exist in the facade's own module, since it is the only \
         exact equality that can see the offset subtraction"
    );
    // The route is judged by processes: the child and the global-allocator battery.
    for f in usage::USAGE_ROUTE.filters {
        assert!(
            has(&child, f) || has(&global, f),
            "route filter {f:?} matches no test in either process-level battery"
        );
    }
    assert_eq!(usage::USAGE_ABI.filters.len(), 1, "the child is the shim's only oracle");
    for f in usage::USAGE_ABI.filters {
        assert!(has(&child, f), "shim filter {f:?} matches no test in abi_interpose_sam.rs");
        assert!(
            !has(&facade, f),
            "shim filter {f:?} also matches a facade unit test, so cargo would stop at the lib target and the \
             child binary never run"
        );
    }
    // The child must really preload the artifact, or the shim round has no live oracle at all.
    assert!(
        child.contains("LD_PRELOAD") && child.contains("fibmalloc-abi"),
        "the ABI witness no longer preloads a built artifact from the ambient sources, so the shim edits would be \
         swept against a stale cdylib"
    );
    // And no filter here may point at an `#[ignore]`d witness, which reports as a pass.
    for (label, text) in [
        ("arena_test", &unit),
        ("uc06_usage_sam", &scenario),
        ("uc06_usage_matrix_sam", &matrix),
    ] {
        assert!(
            !text.contains("#[ignore]"),
            "{label} carries an #[ignore], so a filter match there may not actually run"
        );
    }
}

/// The witnesses the row's five claims rest on, checked by name *and* by the assertion each one is cited for. A
/// renamed witness is caught by the filter test above; a witness whose load-bearing line was deleted is not, and
/// that is the failure that would turn a real sweep into a report of kills from tests that no longer assert.
#[test]
fn usage_witnesses_still_assert_what_the_claims_need_sam() {
    let root = repo_root();
    let read = |p: &str| std::fs::read_to_string(root.join(p)).expect("source readable");
    let unit = read("fibmalloc-core/src/arena_test.rs");
    let scenario = read("fibmalloc-core/tests/uc06_usage_sam.rs");
    let matrix = read("fibmalloc-core/tests/uc06_usage_matrix_sam.rs");
    let facade = read("fibmalloc/src/lib.rs");
    let child = read("fibmalloc/tests/abi_interpose_sam.rs");
    let body = |text: &str, name: &str| -> String {
        let at = text
            .find(&format!("fn {name}"))
            .unwrap_or_else(|| panic!("witness {name} is gone"));
        let rest = &text[at..];
        // The opening brace is on the signature line for every witness here, so the search starts at the name
        // rather than at the next line. The close comes from the engine's own brace balance, because a witness
        // inside the facade's `mod tests` closes at an indented brace: a column-0 search overshoots a nested fn
        // and stops at the next top-level one, which is a different body.
        let open = rest.find('{').expect("witness has a body");
        let n = mutate::block_len(&rest[open..]);
        assert!(n > 0, "witness {name} has an unbalanced body");
        rest[..open + n].to_string()
    };

    // Claim 1: the footprint is the committed total, and the buffer is separately scaled in bytes.
    let tu = body(&unit, "total_usage_reads_the_mapped_bytes_of_this_arena");
    assert!(
        tu.contains("total_usage(), mapped") && tu.contains("mapped_bytes"),
        "the footprint witness no longer pins the report to `mapped_bytes`"
    );
    let ab = body(&unit, "available_buffer_is_free_pages_scaled_to_bytes");
    assert!(
        ab.contains("available_buffer(), pages * FIB_UNIT")
            && ab.contains("assert_ne!(a.state.available_buffer(), pages")
            && ab.contains("available_buffer(), 3 * FIB_UNIT"),
        "the scaling witness no longer pins the byte-vs-page identity at two distinct page counts, so a scaling \
         replaced by any function matching at one value would survive it"
    );
    assert!(
        scenario.contains("61_440") && scenario.contains("57_344"),
        "the scenario no longer separates footprint (61,440) from buffer (57,344) after a grant, which is the only \
         place the two counters are distinguished by amount"
    );
    assert!(
        matrix.contains("available_buffer() < a.state.total_usage()"),
        "the matrix no longer asserts buffer below footprint after a grant"
    );
    // Claim 2: positional class slots.
    let cl = body(&unit, "total_usage_of_class_matches_the_position_in_upstream_s_table");
    assert!(
        cl.contains("11") && cl.contains("22") && cl.contains("33") && cl.contains("44") && cl.contains("55"),
        "the class witness no longer fills all five slots with distinct values, so a table swap could survive it"
    );
    // Claim 3: the queries separate owners, and an interior byte is not a boundary.
    let two = body(&unit, "size_of_alloc_refuses_a_pointer_that_is_not_this_arena_s");
    assert!(
        two.contains("b.state.size_of_alloc(ca.ptr)") && two.contains("0"),
        "the two-arena witness no longer asks the *other* arena about a live block"
    );
    let ext = body(&unit, "extent_matches_a_published_small_grant");
    assert!(
        ext.contains("wrapping_add(1)") && ext.contains("0"),
        "the extent witness no longer asks about an interior byte, which is the only measured zero for the \
         page-aligned-address confusion"
    );
    let grid = body(&matrix, "uc06_pointer_queries_separate_every_answer_a_caller_can_ask");
    assert!(
        grid.contains("shared_size_of_alloc") && grid.contains("is_valid_block")
            && grid.contains("has_provenance"),
        "the grid no longer compares all five pointer queries, so the forwarding arms lose their oracle"
    );
    // Claim 4: write and release side of each counter.
    let ns = body(&unit, "new_small_credits_tier_bytes_by_the_whole_extent");
    assert!(
        ns.contains("12288") && ns.contains("tier_bytes[1]"),
        "the small-grant charge is no longer pinned to slot 1 by amount, so `small-grant tier charge skipped` and \
         the slot edits lose their oracle"
    );
    let wh = body(&unit, "whole_credits_tier_bytes_by_the_extent_not_the_size");
    assert!(
        wh.contains("20480") && wh.contains("tier {i} untouched"),
        "the whole-grant charge is no longer pinned to slot 4 by amount with every other slot held at 0, so \
         `whole-grant tier charge uses slot one` survives for want of an assertion"
    );
    let de = body(&unit, "dedicated_grants_a_region_of_its_own_and_accounts_the_rounded_length");
    assert!(
        de.contains("mapped_bytes.load(Ordering::Relaxed)")
            && de.contains("tier_bytes[4].load(Ordering::Relaxed)"),
        "the dedicated witness no longer reads both counters, so the double-charge and slot edits lose their oracle"
    );
    let dd = body(&unit, "drop_direct_unlinks_accounts_and_recycles");
    assert!(
        dd.contains("both charges are gone") && dd.contains("st.tier_bytes[4]"),
        "the release-side witness no longer pins both counters back to zero, so the release edits lose their oracle"
    );
    // Claim 5: payload not grant, and the C conventions.
    let pay = body(&facade, "heap_introspection_reports_the_payload_not_the_grant");
    assert!(
        pay.contains("extent - offset"),
        "the payload witness no longer asserts the exact difference, which is the only equality that sees the \
         offset subtraction"
    );
    assert!(
        child.contains("pv_us > v_us"),
        "the child no longer separates the page-family answers, which is the C-side payload oracle"
    );
    assert!(
        child.contains("assert_eq!(malloc_trim(0), 1"),
        "the child no longer pins the trim convention"
    );
    // The null convention through the *exported symbol*: the facade's null cell tests the Rust entry, so without
    // this line the shim's null-guard edit is unobservable through the ABI and the honest result is a survivor.
    assert!(
        child.contains("malloc_usable_size at null answers 0"),
        "the child no longer pins malloc_usable_size(null) == 0 through the exported symbol, which is the only \
         oracle `ABI entry null guard answers a page` has"
    );
}

/// Two candidate edits are deliberately not in the table, each for a reason written on the rounds. An omission is
/// indistinguishable from an oversight unless it is pinned to the source fact that justifies it.
#[test]
fn usage_omissions_stay_true_sam() {
    let root = repo_root();
    let arena = std::fs::read_to_string(root.join("fibmalloc-core/src/arena.rs")).expect("core readable");

    // (a) `extent`'s direct-arm `live` test cannot be attacked, because the release path unpublishes the region from
    // the flat table before the byte could matter. If the port ever stops unsetting the entry, the arm becomes
    // observable through the public queries and this round is missing an edit.
    let view = usage::USAGE_CORE.select_targets(&["drop_direct"]);
    let text = arena.clone();
    let m = usage::USAGE_CORE
        .mutants
        .iter()
        .find(|m| m.name == "footprint never released")
        .expect("release-side edit");
    let a = apply_mutant(&view, &text, m).expect("release edit applies");
    assert!(
        !a.text.contains("mapped.saturating_sub(bytes)"),
        "the release edit must remove the subtraction, not merely rewrite it: {:?}",
        a.before
    );
    assert!(
        arena.contains("d.live.load(Ordering::Acquire)"),
        "extent's direct arm no longer tests `live`, so the omission's rationale describes code that is gone"
    );
    assert!(
        !arena.contains("released direct answers like a live one"),
        "the unobservable arm must stay out of the tables, not be labelled"
    );

    // (b) The C-signature edit is out of scope because `Target::body` has no scope for a type. Pinning the
    // signature means a real change to the C contract fails here instead of passing unobserved.
    let abi = std::fs::read_to_string(root.join("fibmalloc-abi/src/lib.rs")).expect("abi readable");
    assert!(
        abi.contains("pub unsafe extern \"C\" fn malloc_usable_size(p: *const c_void) -> usize {"),
        "malloc_usable_size's exported signature changed; the out-of-scope note needs re-reading"
    );
}

/// The engine's own loop, exercised on these tables against canned output: every edit seen failing is a runtime
/// kill, a labelled compile edit is a compile kill, a labelled equivalence survives as asserted, and a battery that
/// runs zero tests is vacuous rather than a kill. This is the cheap half of "the harness measures what the report
/// says it measured".
#[test]
fn usage_sweep_loop_classifies_canned_output_sam() {
    let root = repo_root();
    for r in usage::all() {
        let view = r.select_targets(&[]);
        let mut outs: Vec<String> = Vec::new();
        for m in r.mutants {
            outs.push(if m.labels.compile {
                "error[E0308]: mismatched types\n  --> fibmalloc-core/src/arena.rs:681:17\nerror: could not \
                 compile `fibmalloc-core` (lib test) due to 1 previous error\n"
                    .to_string()
            } else if m.labels.equiv {
                "running 12 tests\ntest result: ok. 12 passed; 0 failed; 0 ignored; measured\n".to_string()
            } else {
                "running 12 tests\ntest alpha ... FAILED\ntest result: FAILED. 9 passed; 3 failed\n".to_string()
            });
        }
        let expected_kills = r
            .mutants
            .iter()
            .filter(|m| !m.labels.equiv)
            .count();
        let expected_equiv = Mutant::count_equiv(r.mutants);
        let expected_compile = Mutant::count_compile(r.mutants);
        let mut backend = Scripted::new(
            &outs.iter().map(|s| s.as_str()).collect::<Vec<_>>(),
        );
        let rep: Report = sweep(&view, &root, &Default::default(), &mut backend);
        assert_eq!(rep.total, r.mutants.len(), "round {}", r.name);
        assert_eq!(
            rep.killed, expected_kills,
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
        assert_eq!(rep.unexpected_kills, Vec::<String>::new(), "round {}", r.name);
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
        let rep = sweep(&view, &root, &Default::default(), &mut backend);
        assert_eq!(rep.killed, 0, "round {}: a zero-test run is not a kill", r.name);
        assert!(
            rep.invalid > 0 || rep.gaps.len() + rep.equivalences.len() == r.mutants.len(),
            "round {}: a vacuous sweep must be visible as invalid or as an asserted equivalence, not as a clean \
             result: {}",
            r.name,
            rep.summary_line()
        );
        assert!(!rep.passes(), "a vacuous sweep cannot pass: {}", r.name);
    }
}

/// Shared sweep body: lease, preconditions, one round, byte-exact restore asserted whatever it measured. Same
/// discipline as `mutate_align_sam.rs`, including the shared lease file, so two whole-tree sweeps cannot interleave.
fn sweep_round(r: &'static mutate::Round, runner: &mut mutate::Runner, label: &str) {
    if !full_sweeps_enabled() {
        eprintln!(
            "skipped: set FIBMALLOC_MUTATE_FULL=1 to sweep the {label} round ({} mutants, one rebuild each).",
            r.mutants.len()
        );
        return;
    }
    if !round_selected(r.name) {
        eprintln!("skipped: FIBMALLOC_MUTATE_ROUND does not select {:?}", r.name);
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
                !before.windows(b"// mutated:".len()).any(|w| w == b"// mutated:"),
                "{} already carries a mutation marker; another sweep owns this tree",
                f.path
            );
            (path, before)
        })
        .collect();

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
    // The row-7 claim is that nothing *unlabelled* survived. A gap, a masked run, or an unexpected kill is not a
    // pass for this row, and the dashboard number does not move until the report says otherwise.
    assert!(
        report.gaps.is_empty(),
        "{label}: unlabelled survivors (real gaps in the battery): {:?}",
        report.gaps
    );
    assert_eq!(report.masked, 0, "{label}: masked rows were not measured");
    assert_eq!(report.invalid, 0, "{label}: invalid rows: {}", report.text());
    assert!(report.restored, "{label}: source not restored");
}

/// The core sweep: the twenty-seven edits, judged by the arena unit tests. `--lib` is the battery, and no target is
/// named, so cargo runs the unit module the witnesses live in.
#[test]
fn usage_core_full_sweep_sam() {
    let mut runner = mutate::Runner {
        pkg: "fibmalloc-core".to_string(),
        lib: true,
        ..Default::default()
    };
    sweep_round(&usage::USAGE_CORE, &mut runner.clone(), "usage core");
}

/// The level-0 sweep: the same twenty-seven edits, judged by the integration scenario. The target is named because
/// `lib = false` alone would run every target in the package, cargo would stop at the first failure, and the
/// classifier would sum whatever summaries it saw, crediting the scenario with kills another binary produced.
#[test]
fn usage_scenario_full_sweep_sam() {
    let mut runner = mutate::Runner {
        pkg: "fibmalloc-core".to_string(),
        lib: false,
        ..Default::default()
    }
    .with_target("uc06_usage_sam");
    sweep_round(&usage::USAGE_SCENARIO, &mut runner, "usage scenario");
}

/// The level-1 breadth sweep: the same edits, judged by the matrix.
#[test]
fn usage_matrix_full_sweep_sam() {
    let mut runner = mutate::Runner {
        pkg: "fibmalloc-core".to_string(),
        lib: false,
        ..Default::default()
    }
    .with_target("uc06_usage_matrix_sam");
    sweep_round(&usage::USAGE_MATRIX, &mut runner, "usage matrix");
}

/// The facade sweep: `--lib` *and* the surface target in one runner, because the two batteries hold different
/// witnesses - `interior_pointers_are_not_blocks` and the new payload cell are in the inline module, and
/// `is_ours_refuses_wild_pointers_without_reading_them` is in the integration file and is the only test that calls
/// `fibmalloc::is_ours` at all.
#[test]
fn usage_facade_full_sweep_sam() {
    let mut runner = mutate::Runner {
        pkg: "fibmalloc".to_string(),
        lib: true,
        ..Default::default()
    }
    .with_target("facade_surface_sam");
    sweep_round(&usage::USAGE_FACADE, &mut runner, "usage facade");
}

/// The route sweep: the seven facade edits, judged through the C entry points in a real preloaded child and through
/// the process-wide allocator. The child is what sees a payload reported as a whole extent through the exported
/// symbol; `release_spare_keeps_what_is_live` is the live-process witness for the static trim entry, so both
/// integration targets are named.
#[test]
fn usage_route_full_sweep_sam() {
    let mut runner = mutate::Runner {
        pkg: "fibmalloc".to_string(),
        lib: false,
        ..Default::default()
    }
    .with_target("abi_interpose_sam")
    .with_target("global_allocator_sam");
    sweep_round(&usage::USAGE_ROUTE, &mut runner, "usage route");
}

/// The shim sweep: the four entry-point edits, judged by the child. Separate from the route round because it edits
/// a different crate; the two share an oracle but not a source file, and keeping them apart is what makes a survivor
/// attributable. The witness rebuilds the cdylib from the ambient sources inside the step, so the mutated source is
/// the one the child loads.
#[test]
fn usage_abi_full_sweep_sam() {
    let mut runner = mutate::Runner {
        pkg: "fibmalloc".to_string(),
        lib: false,
        ..Default::default()
    }
    .with_target("abi_interpose_sam");
    sweep_round(&usage::USAGE_ABI, &mut runner, "usage abi");
}

/// The parity contract: the row 7 rounds must not disturb the generated catalogue's numbers.
#[test]
fn usage_rounds_are_not_counted_in_the_generated_catalogue_sam() {
    let names: Vec<&str> = fibmalloc_sam_tools::mutate_rounds::all()
        .iter()
        .map(|r| r.name)
        .collect();
    for n in [
        "usage-core",
        "usage-scenario",
        "usage-matrix",
        "usage-facade",
        "usage-route",
        "usage-abi",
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
