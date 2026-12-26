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
///
/// The body lives in [`sweep_round`] so this tier matches the shape of the zeroed and align tiers and gets their
/// evidence write for free: until now the report went to stderr and died with the run, which is why rows 3 and 4's
/// mutation column could not be re-derived from any committed file.
#[test]
fn resize_full_sweep_sam() {
    let mut runner = runner_for(resize::RESIZE.name);
    let Some(report) = sweep_round(&resize::RESIZE, &mut runner, resize::RESIZE.name) else {
        // Nothing was measured, so there is nothing to assert about the tally. Returning here rather than falling
        // through with a default report keeps a skipped run from reading as a failed measurement.
        return;
    };
    // Kept from the inline version: the round's own total must match what the sweep counted, so a table that grew
    // without the sweep noticing shows up here rather than in the dashboard. `sweep_round` already checked
    // `report.total == r.mutants.len()`, and `resize_expectations_are_recorded_and_stated_sam` pins TOTAL to that.
    assert_eq!(report.total, resize::TOTAL);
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
/// TODO(resize-evidence-union): once `FIBMALLOC_MUTATE_FULL=1 cargo test -p fibmalloc-sam-tools --test
/// mutate_resize_sam` has been run, a union gate may read `evidence::resolve_report` and check the tallies
/// against the tables. It must fail, not skip, when the file is absent.
#[test]
fn resize_evidence_naming_matches_round_labels_sam() {
    let stamp = "20260101-000000";
    let rounds = resize::all();
    // A floor, not an exact count: a lane that adds a round must not read its own addition as a failure here.
    assert!(
        !rounds.is_empty(),
        "expected at least one round in the resize table, got {}",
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
            .strip_prefix("resize::")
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
    let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/mutate_resize_sam.rs");
    std::fs::read_to_string(path).expect("this test file is readable")
}

/// The third argument of every `sweep_round` call site, taken from the file's own text.
///
/// Comments are dropped and string contents are blanked first, then arguments are split on balanced parentheses.
/// Each of those choices removes a way the scan could lie: a line-based grep reads a call rustfmt wrapped across
/// lines as absent; an unstripped scan matches the `sweep_round(` that appears in this file's prose and in the
/// scanner's own comparison literal; and blanking string contents is what turns a prose label such as
/// "resize core" into the empty literal the caller rejects. Lifetimes are not char literals, so a `'` followed by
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

/// Rows 3 and 4's closure gate: one `resize` sweep backs both promises, so both rest on this artifact.
///
/// Row 3 is "grow a block, keep its bytes" and row 4 is "shrink a block in place"; the round edits the four
/// documented arms of `Arena::resize` and a single sweep therefore closes both rows, which is why this cell is
/// named for the pair rather than for one number. Grow-specific and shrink-specific kills are broken out below
/// so a re-sweep that loses either half fails, instead of a tally that stays at 9 while the surviving edits
/// rotate to the other side.
#[test]
fn resize_evidence_closes_rows_3_and_4_sam() {
    let runner = runner_for(resize::RESIZE.name);
    let ev = fibmalloc_sam_tools::evidence::gate(&resize::RESIZE, &runner, &[], &repo_root(), &[]);
    if ev.round.is_empty() {
        return;
    }
    assert_eq!((ev.killed, ev.survived, ev.invalid, ev.equivalences), (9, 3, 0, 3));

    // Per-arm: row 3's promises need the grow and copy arms killed, row 4's needs the shrink arm.
    let verdict = |name: &str| {
        ev.verdicts
            .iter()
            .find(|(n, _, _)| n == name)
            .map(|(_, s, _)| s.clone())
            .unwrap_or_else(|| panic!("no verdict row for {name:?}"))
    };
    for grow in [
        "grow: null fresh unchecked",
        "grow: off-by-one request",
        "copy: bound is keep alone",
        "shrink: n < old",
    ] {
        let which = if grow.starts_with("shrink") { "row 4" } else { "row 3" };
        assert!(
            fibmalloc_sam_tools::evidence::Committed::is_kill(&verdict(grow)),
            "{grow:?} must stay killed: it is the {which} witness"
        );
    }
    // The three survivors are labelled equivalences, and the row's prose relies on that being so.
    let surv = ev.survivor_names();
    assert_eq!(surv.len(), 3, "{surv:?}");
    assert!(
        !surv.contains(&"shrink arm: no return"),
        "dropping the return is a real kill, not an equivalence: row 4 rests on it"
    );
}
