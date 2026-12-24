//! Mutation battery: the hand-authored FREE round over `ArenaState::release` and the `pop`/`ts_pop` wrappers.
//!
//! Same two-tier split as `mutate_alloc_sam.rs` and `mutate_resize_sam.rs`: the static tier only reads files
//! and runs no `cargo`, the live sweep is opt-in and takes the shared whole-tree lease.
//!
//! This round carries one check the other two do not. `release` is the first target in the workspace whose
//! signature is *wrapped*, so the scope only resolves if `fn_span` walks the declaration to its brace. If that
//! widening ever regresses, the failure mode is not a wrong verdict but a silent one: an unresolvable scope
//! yields no span, every anchor then misses, and `invalid` would read as the whole round being broken rather
//! than as one function drifting out of reach. So the span is asserted explicitly, including that the
//! signature line is the `pub fn release(` line and not the brace line.

use fibmalloc_sam_tools::mutate;
use fibmalloc_sam_tools::mutate_rounds_free as free;

use mutate::{
    Mutant, Report, Span, Status, apply_mutant, dry_run, full_sweeps_enabled, options_from_env,
    repo_root, round_selected, sweep,
};

/// Span of the target a mutant is scoped to, looked up by key rather than by index.
fn span_of(round: &mutate::Round, text: &str, key: &str) -> Span {
    round
        .targets
        .iter()
        .find(|t| t.key == key)
        .unwrap_or_else(|| panic!("no target named {key:?}"))
        .span(text)
        .unwrap_or_else(|e| panic!("scope {key:?} must resolve: {e}"))
}

/// The always-run tier: all three scopes resolve against the current `arena.rs`, every anchor applies, and the
/// wrapped-signature target is pinned to the shape that makes it resolvable.
#[test]
fn free_round_resolves_against_the_current_source_sam() {
    let root = repo_root();
    let arena = root.join("fibmalloc-core/src/arena.rs");
    let before = std::fs::read(&arena).expect("arena.rs readable");
    let text = std::str::from_utf8(&before)
        .expect("arena.rs is utf-8")
        .to_string();

    let r = &free::FREE;
    for t in r.targets {
        assert!(
            t.sig.contains("fn "),
            "scope {:?} is not signature-shaped: {:?}",
            t.key,
            t.sig
        );
    }
    assert!(
        !r.filters.is_empty(),
        "round {} has no test filter, so a sweep would run the whole suite per mutant",
        r.name
    );

    // The release scope is the wrapped one: signature line is `pub fn release(`, and the span must reach well
    // past the brace line at 5173 to cover the dispatch.
    let rel = span_of(r, &text, "release");
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines[rel.start_line - 1].trim(),
        "pub fn release(",
        "the release scope must start at the declaration line, not the brace line"
    );
    assert!(
        rel.end_line > 5500,
        "the release scope must cover the whole dispatch body, got end {}",
        rel.end_line
    );
    assert!(
        lines[rel.end_line - 1].trim_start().starts_with('}'),
        "release span ends on line {} reading {:?}",
        rel.end_line,
        lines[rel.end_line - 1]
    );

    let view = r.select_targets(&[]);
    assert_eq!(
        view.mutants.len(),
        r.mutants.len(),
        "selecting all scopes keeps every mutant"
    );

    let rep =
        dry_run(&view, &root).unwrap_or_else(|e| panic!("round {} dry run failed: {e}", r.name));
    assert_eq!(
        rep.total,
        r.mutants.len(),
        "the dry run saw a different number of mutants than the table"
    );
    assert_eq!(
        rep.invalid,
        0,
        "{} mutant(s) are not applicable against the current source (an edit to `release` moved an anchor):\n{}",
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

/// Label counts are the substance of the round. Four equivalences are claimed, and each is claimed on a
/// structural fact about the source (`scrub_binding_is_still_dead_sam` and the three proof tests below), not on
/// a reading of one sweep's output. Everything else asserts no equivalence and is decided by the sweep.
#[test]
fn free_expectations_are_recorded_and_stated_sam() {
    let r = &free::FREE;
    assert_eq!(free::TOTAL, r.mutants.len(), "TOTAL must track the table");
    assert_eq!(
        Mutant::count_equiv(r.mutants),
        4,
        "four mutants are claimed unkillable-by-any-input: the dead `_scrub` binding, the size source whose two \
         arms are one expression, the ts_pop null guard whose fallthrough also returns false, and the dominated \
         tier-3 tombstone clause. Each has a proof test below; each proof is a fact about the source"
    );
    assert_eq!(
        Mutant::count_compile(r.mutants),
        0,
        "no edit is claimed unrepresentable in the type system"
    );
    let unlabelled =
        r.mutants.len() - Mutant::count_equiv(r.mutants) - Mutant::count_compile(r.mutants);
    assert_eq!(
        unlabelled, 31,
        "everything else asserts no equivalence and must be decided by the sweep, not by this note"
    );
    assert_eq!(r.classify, mutate::Classify::Runtime);
    assert!(
        r.neuter.is_none(),
        "no confirming pass is defined for this round"
    );
}

#[test]
fn free_mutant_names_are_unique_sam() {
    let names: Vec<&str> = free::FREE.mutants.iter().map(|m| m.name).collect();
    let uniq: std::collections::BTreeSet<&str> = names.iter().copied().collect();
    assert_eq!(
        uniq.len(),
        names.len(),
        "duplicate mutant name in the free round"
    );
}

/// The equivalence claim is checkable rather than asserted: if `_scrub` ever gains a reader, the claim becomes
/// false and this test must fail. A labelled equivalence that no longer holds is worse than no label, because
/// the round would then be reporting a survivor as a pass.
#[test]
fn scrub_binding_is_still_dead_sam() {
    let root = repo_root();
    let text = std::fs::read_to_string(root.join(free::FREE.files[0].path)).expect("readable");
    let uses: Vec<&str> = text
        .lines()
        .filter(|l| l.contains("_scrub") && !l.trim_start().starts_with("//"))
        .filter(|l| !l.contains("_scrub ="))
        .collect();
    assert!(
        uses.is_empty(),
        "`_scrub` is read somewhere, so labelling its value an equivalence is no longer provable: {:?}",
        uses
    );
}

/// Proof 2: `size source flipped` is equivalent only because `Lengths::get` returns its `capacity` argument
/// unconditionally, which makes the two arms of the mutated `if` denote the same expression. If the erased
/// `Lengths` ever grows a real per-slot table (redzones enabled), the flip stops being an equivalence and this
/// test must fail so the label can be withdrawn.
#[test]
fn size_source_flip_is_equal_by_the_lengths_erasure_sam() {
    let root = repo_root();
    let text = std::fs::read_to_string(root.join("fibmalloc-core/src/runs.rs")).expect("readable");
    // The body must be exactly `capacity` with no branch on `_slot`, and the parameter must still be the
    // underscored (unused) form. That is what makes `r.lengths.get(slot, r.capacity)` equal `r.capacity`.
    assert!(
        text.contains(
            "pub fn get(&self, _slot: usize, capacity: usize) -> usize {\n        capacity\n    }"
        ),
        "`Lengths::get` no longer returns `capacity` unconditionally, so the `size source flipped` mutant is \
         not provably an equivalence; drop the `.equiv()` label"
    );
}

/// Proof 3: `ts_pop null guard dropped` is equivalent because `release(null, ..)` returns false, the same value
/// the guard returned, and writes no ArenaState field first. It is *not* equivalent for `pop`, whose guard
/// returns true, so dropping it flips the answer; that mutant stays unlabelled and was killed. The asymmetry is
/// pinned from the two mutants' own anchor strings (already proven present and unique by
/// `free_anchors_are_unique_within_their_own_body_sam`), so this needs no line numbers.
#[test]
fn ts_pop_null_fallthrough_returns_false_but_pop_true_sam() {
    let root = repo_root();
    let text = std::fs::read_to_string(root.join(free::FREE.files[0].path)).expect("readable");
    // `release`'s lookup arm refuses an unresolvable (null) pointer with a bare `return false`, which is the
    // fallthrough the dropped ts_pop guard reaches and the value the guard itself returned.
    assert!(
        text.contains("None => return false,"),
        "`release` no longer short-circuits an unresolvable (null) pointer to `false`, so the ts_pop guard \
         equivalence needs re-deriving"
    );
    // The two guards return opposite constants: pop true, ts_pop false. Those exact two-line anchors are what
    // the mutants edit, so their presence here is the asymmetry that makes one killable and one an equivalence.
    assert!(
        text.contains("if p.is_null() {\n            return true;"),
        "pop's null guard must return true for `pop null guard dropped` to stay a killable GAP"
    );
    assert!(
        text.contains("if p.is_null() {\n            return false;"),
        "ts_pop's null guard must return false for the ts_pop equivalence to hold"
    );
}

/// Proof 4: `huge tombstone dropped` is equivalent because the tier-3 clause it removes is dominated. A run
/// that could reach `:815` with `tier == 3` and no retire is taken earlier by the park branch (`tier <= 3`), and
/// the quarantine *action* is conditioned on `!frozen`. This pins the three source facts and their order (park before
/// quarantine), so a reordering that breaks the domination fails here rather than yielding a false pass.
#[test]
fn huge_tombstone_clause_is_dominated_by_park_and_frozen_guard_sam() {
    let root = repo_root();
    let text = std::fs::read_to_string(root.join(free::FREE.files[0].path)).expect("readable");
    let at = |needle: &str| -> usize {
        text.find(needle).unwrap_or_else(|| {
            panic!("{needle:?} is not in release; the dominance argument needs re-deriving")
        })
    };
    // The park branch (guarded by the tier-3-inclusive bound and entered by `self.park(r)`) and the quarantine
    // computation/action must sit in this order, so that a tier-3 run reaches parking before quarantine is ever
    // evaluated when it is not retiring and not frozen.
    let park_bound = at("&& tier <= 3");
    let park_call = at("if !self.park(r) {");
    let quarantine = at("let quarantine = retire");
    let tier3_clause = at("|| (tier == 3 && crate::config::TOMBSTONE_LARGE)");
    let action_guard = at("if quarantine && !frozen {");
    assert!(
        park_bound < park_call && park_call < quarantine,
        "park branch must precede quarantine"
    );
    assert!(
        quarantine < tier3_clause && tier3_clause < action_guard,
        "the tier-3 clause feeds the guarded action"
    );
    // The dominance relies on the park branch's other conjuncts being compile-true on this profile.
    let cfg = std::fs::read_to_string(root.join("fibmalloc-core/src/config.rs")).expect("readable");
    assert!(cfg.contains("pub const PER_CLASS_FREE_CACHE: bool = !PERSISTENT_MODE;"));
    assert!(
        cfg.contains("pub const PERSISTENT_MODE: bool = false;"),
        "so PER_CLASS_FREE_CACHE is true"
    );
    assert!(
        cfg.contains("pub const LAUNDER: bool = false;"),
        "so the park branch's !LAUNDER holds"
    );
    assert!(
        cfg.contains("pub const TOMBSTONE_LARGE: bool = true;"),
        "so the tier-3 clause is the live half"
    );
}

/// Anchors are checked against their own body. `release` has three sibling functions in play here, and the
/// wrapper bodies are three lines long, so a global count would not prove anything about scope.
#[test]
fn free_anchors_are_unique_within_their_own_body_sam() {
    let root = repo_root();
    let text = std::fs::read_to_string(root.join(free::FREE.files[0].path)).expect("readable");
    for m in free::FREE.mutants {
        let span = span_of(&free::FREE, &text, m.target);
        let body: String = text
            .lines()
            .skip(span.start_line - 1)
            .take(span.lines())
            .collect::<Vec<_>>()
            .join("\n");
        let hits = body.matches(m.old).count();
        // `occ` exists precisely because some anchors repeat; where it is used, the count must be large enough
        // to have the occurrence they name, and the mutant must say so.
        if m.occ == 0 {
            assert_eq!(
                hits, 1,
                "anchor {:?} appears {hits} times in the {} body with occ=0, so it could land on the wrong arm",
                m.old, m.target
            );
        } else {
            assert!(
                hits > m.occ,
                "anchor {:?} appears {hits} times in the {} body but wants occurrence {}",
                m.old,
                m.target,
                m.occ
            );
        }
    }
}

/// Every mutant is a real change of text applied through the sweep's own path, landing inside its target's body.
#[test]
fn free_mutants_all_apply_and_are_not_no_ops_sam() {
    let root = repo_root();
    let text = std::fs::read_to_string(root.join(free::FREE.files[0].path)).expect("readable");
    let view = free::FREE.select_targets(&[]);
    for m in &view.mutants {
        let span = span_of(&free::FREE, &text, m.target);
        let a = apply_mutant(&view, &text, m)
            .unwrap_or_else(|e| panic!("{:?} must apply: {e}", m.name));
        assert_ne!(a.text, text, "{:?} changed nothing", m.name);
        assert!(
            a.line >= span.start_line && a.line <= span.end_line,
            "{:?} landed on line {}, outside the {} body ({}-{})",
            m.name,
            a.line,
            m.target,
            span.start_line,
            span.end_line
        );
    }
}

/// The parity contract: the hand-authored round must not disturb the generated catalogue's numbers.
#[test]
fn free_round_is_not_counted_in_the_generated_catalogue_sam() {
    let names: Vec<&str> = fibmalloc_sam_tools::mutate_rounds::all()
        .iter()
        .map(|r| r.name)
        .collect();
    assert!(
        !names.contains(&"free"),
        "FREE leaked into the generated catalogue"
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
fn free_full_sweep_sam() {
    if !full_sweeps_enabled() {
        eprintln!(
            "skipped: set FIBMALLOC_MUTATE_FULL=1 to sweep the free round ({} mutants, one rebuild each).",
            free::TOTAL
        );
        return;
    }
    if !round_selected(free::FREE.name) {
        eprintln!(
            "skipped: FIBMALLOC_MUTATE_ROUND does not select {:?}",
            free::FREE.name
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
    // Same lease file as the alloc, resize and generated sweeps, so all whole-tree sweeps serialise.
    let lease = root.join("target/mutate-sweep-sam.lock");
    let _ = std::fs::create_dir_all(lease.parent().expect("target exists"));
    let handle = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&lease)
        .expect("another mutation sweep holds the lease; wait for it");
    std::io::Write::write_all(
        &mut std::io::BufWriter::new(&handle),
        format!("pid {} free sweep\n", std::process::id()).as_bytes(),
    )
    .ok();
    drop(handle);

    let opts = options_from_env();
    let mut runner = mutate::Runner::default();
    let view =
        free::FREE.select_targets(&opts.targets.iter().map(|s| s.as_str()).collect::<Vec<_>>());
    let report: Report = sweep(&view, &root, &opts, &mut runner);
    eprint!("{}", report.text());

    let after = std::fs::read(&arena).expect("arena.rs readable");
    let _ = std::fs::remove_file(&lease);
    assert_eq!(
        after, before,
        "the sweep must restore arena.rs byte-for-byte, whatever it measured"
    );
    assert_eq!(report.total, free::TOTAL);
}
