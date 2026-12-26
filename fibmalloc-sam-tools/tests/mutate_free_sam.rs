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
///
/// The body lives in [`sweep_round`] so this tier matches the shape of the zeroed and align tiers and gets their
/// evidence write for free: until now the report went to stderr and died with the run, which is why row 2's
/// mutation column could not be re-derived from any committed file.
#[test]
fn free_full_sweep_sam() {
    let mut runner = runner_for(free::FREE.name);
    let Some(report) = sweep_round(&free::FREE, &mut runner, free::FREE.name) else {
        // Nothing was measured, so there is nothing to assert about the tally. Returning here rather than falling
        // through with a default report keeps a skipped run from reading as a failed measurement.
        return;
    };
    // Kept from the inline version: the round's own total must match what the sweep counted, so a table that grew
    // without the sweep noticing shows up here rather than in the dashboard. `sweep_round` already checked
    // `report.total == r.mutants.len()`, and `free_expectations_are_recorded_and_stated_sam` pins TOTAL to that.
    assert_eq!(report.total, free::TOTAL);
}

/// The runner this round is swept with, in one place.
///
/// A gate that retypes the shape it expects, instead of asking the sweep what it used, is how row 5's gate ended
/// up expecting `--lib` where the sweep had recorded `--test uc10_zeroed_test`: two descriptions of one run,
/// drift, and a green that was really a bug in the check. Both the sweep and the gate call this, so a round can
/// only be run one way. The core rounds take the default runner (the package under mutation, `--lib`); the
/// parameter is here so a tier that grows a second shape states it once.
fn runner_for(_name: &str) -> mutate::Runner {
    mutate::Runner::default()
}

/// Shared sweep body: label/name agreement, lease, preconditions, one round, evidence on disk, and byte-exact
/// restore asserted whatever it measured. `None` when the sweep was opt-in-skipped, `Some(report)` once it ran.
fn sweep_round(
    r: &'static mutate::Round,
    runner: &mut mutate::Runner,
    label: &str,
) -> Option<Report> {
    if !full_sweeps_enabled() {
        eprintln!(
            "skipped: set FIBMALLOC_MUTATE_FULL=1 to sweep the {label} round ({} mutants, one rebuild each).",
            r.mutants.len()
        );
        return None;
    }
    if !round_selected(r.name) {
        eprintln!(
            "skipped: FIBMALLOC_MUTATE_ROUND does not select {:?}",
            r.name
        );
        return None;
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
    // Evidence before the checks and before the file is re-read, so it lands while the lease is still held. A
    // sweep that measured something awkward has to leave its report behind: discarding the evidence of a failure
    // is how a row ends up argued instead of measured.
    let text = evidence_text(r, runner, &report);
    let ev_path = fibmalloc_sam_tools::evidence::write_unique(r.name, &text);
    assert_eq!(
        ev_path.parent().map(|p| p.to_path_buf()),
        Some(fibmalloc_sam_tools::evidence::evidence_dir()),
        "reports must land beside the battery, not under repo_root()"
    );
    eprintln!("evidence: {}", ev_path.display());

    let after = std::fs::read(&file).expect("round file readable");
    assert_eq!(
        after, before,
        "the sweep must restore {} byte-for-byte, whatever it measured",
        r.files[0].path
    );
    assert_eq!(report.total, r.mutants.len(), "the report saw every mutant");
    Some(report)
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
/// TODO(free-evidence-union): once `FIBMALLOC_MUTATE_FULL=1 cargo test -p fibmalloc-sam-tools --test
/// mutate_free_sam` has been run, a union gate may read `evidence::resolve_report` and check the tallies
/// against the tables. It must fail, not skip, when the file is absent.
#[test]
fn free_evidence_naming_matches_round_labels_sam() {
    let stamp = "20260101-000000";
    let rounds = free::all();
    // A floor, not an exact count: a lane that adds a round must not read its own addition as a failure here.
    assert!(
        !rounds.is_empty(),
        "expected at least one round in the free table, got {}",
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
        // `matches_report_name` is the shared decomposition of the name `report_name` builds, so this
        // cell asks the same question the picker asks instead of re-spelling the prefix strip, the
        // `.txt` strip and the digit test. Hand-rolled copies of that decomposition are how three
        // tiers ended up disagreeing about which files count as reports at all.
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
            .strip_prefix("free::")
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
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/mutate_free_sam.rs");
    std::fs::read_to_string(path).expect("this test file is readable")
}

/// The third argument of every `sweep_round` call site, taken from the file's own text.
///
/// Comments are dropped and string contents are blanked first, then arguments are split on balanced parentheses.
/// Each of those choices removes a way the scan could lie: a line-based grep reads a call rustfmt wrapped across
/// lines as absent; an unstripped scan matches the `sweep_round(` that appears in this file's prose and in the
/// scanner's own comparison literal; and blanking string contents is what turns a prose label such as
/// "free core" into the empty literal the caller rejects. Lifetimes are not char literals, so a `'` followed by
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

/// Row 2's closure gate: the committed `free` report must close the row, or it does not close.
///
/// Same contract as row 1's: command and round must match what this tier runs, identity must cover
/// `arena.rs` and the witness file that judged it, and the four survivors must be the four labelled
/// equivalences rather than holes. See `alloc_evidence_closes_row_1_sam` for why an absent report is a failure
/// and not a skip.
#[test]
fn free_evidence_closes_row_2_sam() {
    let runner = runner_for(free::FREE.name);
    let ev = fibmalloc_sam_tools::evidence::gate(&free::FREE, &runner, &[], &repo_root(), &[]);
    if ev.round.is_empty() {
        return;
    }
    // 31 of 35 killed; the survivors are `size source flipped`, `scrub value dropped`, `huge tombstone dropped`
    // and `ts_pop null guard dropped`, each labelled equivalent in the table by a precondition argument.
    assert_eq!((ev.killed, ev.survived, ev.invalid, ev.equivalences), (31, 4, 0, 4));
}
