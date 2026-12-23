// Rust replacement for the decision logic in `scripts/run-gates-sam.sh`.
//
// The engine lives in `src/runner.rs`. This gate is the parity proof for the port, and it is built on the original
// rule for this work: a shell stage may be deleted only once a Rust test proves the same input yields the same
// verdict. Totals are not proof, so every assertion here names a specific number the shell itself recorded.
//
// # Why the fixtures are real logs rather than invented ones
//
// `tests/data/doc-warnings-sam.log` and `tests/data/features-results-sam.log` are the `^warning` and `^test result:`
// lines scraped verbatim out of `$SCRATCH/fib-doc-sam.log` and `$SCRATCH/fib-features-sam.log` from a real
// `scripts/run-gates-sam.sh` run on 2026-12-18. The run's own assertions line recorded the shell's verdicts, and
// those are the expected values asserted below. A fixture written by hand would only prove the Rust code agrees with
// itself; these prove it agrees with the shell, which is the thing that has to be true before deletion.
//
// Run it with:
//
//     mitts test -p fibmalloc-sam-tools --test runner_gate_sam --release

use fibmalloc_sam_tools::runner::{
    FeatureRun, Pins, Verdicts, aborted_by_signal, count_doc_warnings, count_source_doc_warnings,
    doc_warning_line, find_orphans, is_rustdoc_rollup, parse_feature_run,
};
use std::path::{Path, PathBuf};

fn fixture(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join(name)
}

fn read(name: &str) -> String {
    std::fs::read_to_string(fixture(name))
        .unwrap_or_else(|e| panic!("fixture {name} unreadable: {e}"))
}

/// One fatal field and the setter that perturbs it, used to prove each field gates on its own.
///
/// Named rather than written inline because the function-pointer type otherwise trips
/// `clippy::type_complexity` for no gain.
type FieldPerturbation = (&'static str, fn(&mut Verdicts, i32));

/// The doc stage: the shell counted `grep -cE '^warning'` and called anything above zero a violation.
///
/// This is the check the five pre-existing gate suites did not have, and it caught a real defect on a tree where
/// every suite was green: `cargo doc` exits 0 while emitting warnings, so the exit code proves nothing.
#[test]
fn doc_warning_count_matches_the_shell_run_sam() {
    let log = read("doc-warnings-sam.log");
    // The shell printed `doc -> rc=0 source_warnings=10`, then overrode rc to 1 for the violation.
    assert_eq!(
        count_doc_warnings(&log),
        10,
        "the shell recorded source_warnings=10 for this log"
    );
    // Anchor matters, not substring. Every fixture line starts with the word, so a count of lines that merely
    // mention it would be 0 here, and a mid-line match would overcount in a log that quotes the word.
    let mentions_not_at_start =
        "cargo produced no warning at all\nnote: this warning line is not a cargo warning\n";
    assert_eq!(
        count_doc_warnings(mentions_not_at_start),
        0,
        "only line-initial warnings count"
    );
    assert_eq!(count_doc_warnings(""), 0);
}

/// A warning line is extracted with its text, because the runner prints the hits rather than just a count.
#[test]
fn doc_warning_lines_extract_their_text_sam() {
    let log = read("doc-warnings-sam.log");
    let warnings: Vec<&str> = log.lines().filter_map(doc_warning_line).collect();
    assert_eq!(warnings.len(), 10);
    // Real cargo output, so the shape is `warning: <text>` and the text survives trimming.
    assert!(
        warnings.iter().all(|w| !w.is_empty()),
        "extracted warning text is never blank"
    );
    assert!(
        warnings.iter().any(|w| w.contains("links to private item")),
        "private-item intra-doc links are the dominant case, per the runner comment"
    );
    assert_eq!(doc_warning_line("warning without colon"), None);
    assert_eq!(doc_warning_line("this warning is mid-line"), None);
}

/// rustdoc's roll-up is not a source warning, and the shell counted it as one.
///
/// The fixture is the real `fib-doc-sam.log` extract: nine source warnings plus the closing
/// ``warning: `fibmalloc-core` (lib doc) generated 9 warnings``. The retired stage reported
/// `source_warnings=10`, which is the number [`count_doc_warnings`] still returns for parity, and the
/// corrected stage uses [`count_source_doc_warnings`], which returns nine. Both are pinned here because the
/// divergence is the point: a stage whose counter cannot reach zero on a clean tree is not measuring the
/// invariant it claims to measure.
#[test]
fn doc_warning_rollup_is_excluded_from_the_source_count_sam() {
    let log = read("doc-warnings-sam.log");
    assert_eq!(
        count_source_doc_warnings(&log),
        9,
        "nine real rustdoc warnings on a ten-line `^warning` log"
    );
    // The gap is exactly the roll-up, and it is the last line of the fixture.
    let rollups: Vec<&str> = log.lines().filter(|l| is_rustdoc_rollup(l)).collect();
    assert_eq!(rollups.len(), 1, "one summary line, not one per warning");
    assert!(
        rollups[0].ends_with("generated 9 warnings"),
        "and it is rustdoc's own total: {}",
        rollups[0]
    );
    assert_eq!(
        count_doc_warnings(&log) - count_source_doc_warnings(&log),
        rollups.len(),
        "the shell-parity count exceeds the source count by exactly the roll-ups"
    );
}

/// A clean build still has a roll-up, and it must count as zero, not one.
///
/// This is the case the retired shell could not express: with no source warnings rustdoc prints
/// `generated 0 warnings` (or nothing, depending on version), and a counter that includes the summary would
/// report a violation on a tree with no defect. The `0` form is tested because the digit scan accepts any
/// count, and rejecting it would mean the exclusion only half worked.
#[test]
fn doc_warning_rollup_counts_zero_on_a_clean_log_sam() {
    let clean = "warning: `fibmalloc-core` (lib doc) generated 0 warnings\n";
    assert_eq!(
        count_source_doc_warnings(clean),
        0,
        "a summary of nothing is not a warning"
    );
    assert_eq!(
        count_doc_warnings(clean),
        1,
        "the shell-parity counter sees the roll-up line, which is the bug being fixed"
    );
    assert_eq!(count_source_doc_warnings(""), 0, "no lines, no warnings");
}

/// The roll-up test is on the *shape*, not on any line that merely mentions the phrase.
///
/// A source warning whose text contains `generated 3 warnings` is still a warning about the source, and a
/// rule keyed on the substring alone would silently delete real findings. The plural and the end anchor are
/// what keep this narrow, and both directions are pinned.
#[test]
fn doc_warning_rollup_does_not_swallow_a_real_warning_sam() {
    assert!(
        is_rustdoc_rollup("warning: `fibmalloc-core` (lib doc) generated 12 warnings"),
        "the canonical rustdoc summary"
    );
    assert!(
        !is_rustdoc_rollup("warning: unresolved link to `64`"),
        "a real warning is not a summary"
    );
    assert!(
        !is_rustdoc_rollup("warning: this note says it generated 3 warnings somewhere"),
        "the phrase must end the line, or a genuine finding could be filtered out"
    );
    assert!(
        !is_rustdoc_rollup("warning: generated 3 warning"),
        "singular is not the roll-up form"
    );
    assert!(
        !is_rustdoc_rollup("warning: generated many warnings"),
        "the count must be digits"
    );
    assert!(
        !is_rustdoc_rollup("error: `fibmalloc-core` (lib doc) generated 9 warnings"),
        "the prefix has to be `warning:`"
    );
    assert!(
        !is_rustdoc_rollup("note: it generated 9 warnings"),
        "and the line must start at column zero with the warning prefix"
    );
}

/// The `--all-features` stage, which selects the batch magazine type no other stage exercises.
#[test]
fn feature_run_matches_the_shell_run_sam() {
    let log = read("features-results-sam.log");
    let run = parse_feature_run(&log);
    // The shell's log line was `test result: FAILED. 370 passed; 5 failed; 0 ignored; ...` and the stage recorded
    // features=1. Default features pass 376, so these five failures are specific to the batch profile.
    assert_eq!(
        run,
        FeatureRun {
            binaries: 1,
            passed: 370,
            failed: 5,
            first_passed: Some(370)
        },
        "one binary, the exact counts the shell read"
    );
    assert!(run.violation(), "5 failed tests is a violation");
}

/// An empty result set is not a pass.
///
/// The retired stage decided from `cargo test`'s exit status alone, so a run that compiled and executed nothing would
/// have looked clean. Reporting `binaries` separately is what keeps that distinguishable in the new runner.
#[test]
fn feature_run_empty_is_a_violation_sam() {
    assert_eq!(parse_feature_run(""), FeatureRun::default());
    assert!(
        parse_feature_run("").violation(),
        "a profile that ran nothing is not a passing profile"
    );
    assert!(
        parse_feature_run("test result: ok. 0 passed; 0 failed").violation(),
        "zero tests is zero evidence"
    );
}

/// A partial sweep is a violation, whatever its totals look like.
///
/// `--no-fail-fast` lets a run reach every target, but a compile failure starts none and an interrupted run
/// starts some. The retired stage read cargo's exit code and the first `N passed` figure, so a profile that
/// never built produced no line and no complaint beyond the rc. `incomplete` is the guard that does not
/// depend on a test total: the bound is a binary count, which can only fall, so adding a suite cannot make a
/// clean run look guilty.
#[test]
fn feature_run_incomplete_guard_sam() {
    let full = parse_feature_run(
        "test result: ok. 371 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n\
         test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n\
         test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n\
         test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n",
    );
    assert_eq!(
        full.binaries, 4,
        "the workspace's three targets plus the doc-test"
    );
    assert!(
        !full.incomplete(4),
        "all four reported, so the sweep is whole"
    );

    // The fail-fast shape the retired stage could not tell apart from a clean run: the first target passed
    // and the rest never started.
    let masked = parse_feature_run(
        "test result: ok. 371 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n",
    );
    assert!(
        masked.incomplete(4),
        "one binary of four is a partial sweep even though nothing failed"
    );
    assert!(
        FeatureRun::default().incomplete(4),
        "and a run that compiled nothing is maximally incomplete"
    );
    // Raising the bound as suites are added never produces a false violation on a complete run.
    assert!(!full.incomplete(0), "a bound of zero is always satisfied");
    assert!(
        full.incomplete(5),
        "a fifth suite would show up as a missing binary"
    );
}

/// Tests that print the words `test result` must not be parsed as cargo's summary.
#[test]
fn feature_run_ignores_lines_the_tests_print_sam() {
    let noisy = "test result: not a real summary\n   test result: ok. 3 passed; 0 failed\n\
                 test result: ok. three passed; zero failed\n";
    let run = parse_feature_run(noisy);
    assert_eq!(
        run,
        FeatureRun::default(),
        "none of those are cargo's own summary line"
    );
}

/// Several test binaries sum, which a workspace run produces and the retired first-match extraction did not.
#[test]
fn feature_run_sums_across_binaries_sam() {
    let log = "test result: ok. 370 passed; 0 failed; 0 ignored\n\
               test result: FAILED. 12 passed; 3 failed; 0 ignored\n\
               test result: ok. 1 passed; 0 failed; 0 ignored\n";
    let run = parse_feature_run(log);
    assert_eq!((run.binaries, run.passed, run.failed), (3, 383, 3));
    assert_eq!(
        run.first_passed,
        Some(370),
        "first_passed keeps the shell's single-number meaning"
    );
    assert!(run.violation());
}

/// The pins stage: a cited file whose line count moved is fatal, because the citation stays in range while the text
/// it quotes is gone.
#[test]
fn pins_manifest_parses_and_drifts_sam() {
    // The real manifest, read from the repository the tools audit.
    let Some(root) = repo_root() else {
        eprintln!("skipping: rs-fibmalloc checkout not found");
        return;
    };
    let pins = read_pins_at(&root);
    assert!(
        !pins.absent,
        "scripts/pins-sam.txt is tracked and must be present"
    );
    // The shell reported `pins -> ok, 8 cited files match their pinned line counts`.
    assert_eq!(pins.declared, 8, "the manifest declares eight entries");
    assert_eq!(pins.pins.len(), 8, "every entry has a parseable count");
    assert!(
        pins.drifted.is_empty(),
        "no pin drifted: {:?}",
        pins.drifted
    );
    assert!(!pins.violation());
}

/// A missing file is reported with the count it used to have, matching `pfile(missing,was:pcount)`.
#[test]
fn pins_report_missing_and_moved_distinctly_sam() {
    let dir = temp_dir("pins-missing-sam");
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(
        dir.join("scripts").join("pins-sam.txt"),
        "probes-sam/gone.rs 823\nprobes-sam/moved.rs 10\n",
    )
    .unwrap();
    std::fs::create_dir_all(dir.join("probes-sam")).unwrap();
    std::fs::write(dir.join("probes-sam").join("moved.rs"), "line\nline\n").unwrap();
    let pins = read_pins_at(&dir);
    assert_eq!(
        pins.drifted,
        vec![
            "probes-sam/gone.rs(missing,was:823)",
            "probes-sam/moved.rs(10->2)"
        ]
    );
    assert!(pins.violation());
    // An absent manifest is ok rather than a violation, which is what the retired runner did.
    assert!(read_pins_at(&dir.join("nowhere")).absent);
    assert!(!read_pins_at(&dir.join("nowhere")).violation());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Comments and blank lines are not entries, and a trailing note on an entry line does not change its count.
#[test]
fn pins_comment_and_field_scoping_sam() {
    let dir = temp_dir("pins-comments-sam");
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    // The real manifest carries prose with parentheses and colons in comment lines, and the retired loop read only
    // the first two fields of an entry. A file whose count is right but whose line has a note must still pass.
    std::fs::write(
        dir.join("scripts").join("pins-sam.txt"),
        "# comment (with punctuation: yes)\n\nreal.rs 2 # trailing note (see §4)\n",
    )
    .unwrap();
    std::fs::write(dir.join("real.rs"), "a\nb\n").unwrap();
    let pins = read_pins_at(&dir);
    assert_eq!(
        pins.declared, 1,
        "the comment line and the blank line are not entries"
    );
    assert_eq!(pins.pins.len(), 1);
    assert!(
        pins.drifted.is_empty(),
        "the third field is ignored, as `read -r pfile pcount _` ignored it"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// `wc -l` counts newlines, so a file with no final newline is one short of its visual line count.
///
/// Matching this matters in the direction that breaks a green tree: if the port counted lines instead of newlines,
/// every pinned file lacking a trailing newline would report drift the shell never reported.
#[test]
fn pins_count_newlines_not_lines_sam() {
    let dir = temp_dir("pins-newline-sam");
    std::fs::create_dir_all(dir.join("scripts")).unwrap();
    std::fs::write(
        dir.join("scripts").join("pins-sam.txt"),
        "short.rs 2\nfull.rs 2\n",
    )
    .unwrap();
    std::fs::write(dir.join("short.rs"), "a\nb").unwrap(); // no trailing newline: wc -l says 1
    std::fs::write(dir.join("full.rs"), "a\nb\n").unwrap(); // wc -l says 2
    let pins = read_pins_at(&dir);
    assert_eq!(
        pins.drifted,
        vec!["short.rs(2->1)"],
        "the count is of newline characters"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// The orphan stage, which exists because a 976-line `arena.rs` nearly shipped with no `mod` declaration naming it.
#[test]
fn orphans_against_the_real_tree_sam() {
    let Some(root) = repo_root() else {
        eprintln!("skipping: rs-fibmalloc checkout not found");
        return;
    };
    let report = find_orphans(&root);
    // Nineteen top-level files under fibmalloc-core/src since the citation migration added the tracked,
    // mod-declared `citation_register_sam.rs`; before it the shell recorded eighteen with `orphan-modules -> ok`.
    // The load-bearing assertion is the next one (nothing undeclared); this count is the scan-scope canary.
    assert_eq!(
        report.files, 19,
        "fibmalloc-core/src has 19 top-level .rs files (18 pre-migration plus the generated register module)"
    );
    assert!(
        report.orphan.is_empty(),
        "every file is in the module graph, as the shell recorded: {:?}",
        report.orphan
    );
    assert!(!report.violation());
}

/// A file no declaration names is caught, and the two accepted declaration forms both count.
#[test]
fn orphans_detect_an_undeclared_file_sam() {
    let dir = temp_dir("orphans-detect-sam");
    let src = dir.join("fibmalloc-core").join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(
        src.join("lib.rs"),
        "pub mod declared;\nmod plain;\n#[path = \"attr_test.rs\"]\nmod tests;\n",
    )
    .unwrap();
    std::fs::write(src.join("declared.rs"), "").unwrap();
    std::fs::write(src.join("plain.rs"), "").unwrap();
    std::fs::write(src.join("attr_test.rs"), "").unwrap();
    std::fs::write(src.join("invisible.rs"), "fn nobody_compiles_this() {}\n").unwrap();
    let report = find_orphans(&dir);
    assert_eq!(
        report.orphan,
        vec!["invisible"],
        "only the undeclared file is reported"
    );
    assert!(report.violation());
    let _ = std::fs::remove_dir_all(&dir);
}

/// A visibility qualifier with a path, `pub(crate) mod x;`, is a declaration; the shell's pattern allowed it.
#[test]
fn orphans_accept_scoped_visibility_sam() {
    let dir = temp_dir("orphans-vis-sam");
    let src = dir.join("fibmalloc-core").join("src");
    std::fs::create_dir_all(&src).unwrap();
    std::fs::write(
        src.join("lib.rs"),
        "pub(crate) mod scoped;\npub(in crate::x) mod deeper;\n",
    )
    .unwrap();
    std::fs::write(src.join("scoped.rs"), "").unwrap();
    std::fs::write(src.join("deeper.rs"), "").unwrap();
    let report = find_orphans(&dir);
    assert!(
        report.orphan.is_empty(),
        "scoped pub(...) declarations must not read as orphans"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A killed stage is neither a pass nor a failure: it measured nothing, and the report has to say which signal.
#[test]
fn killed_stage_is_distinguished_sam() {
    assert_eq!(
        aborted_by_signal(137),
        Some(9),
        "SIGKILL, the common OOM on this board"
    );
    assert_eq!(aborted_by_signal(143), Some(15), "SIGTERM");
    assert_eq!(aborted_by_signal(128), Some(0));
    assert_eq!(
        aborted_by_signal(1),
        None,
        "an ordinary failure is not an abort"
    );
    assert_eq!(aborted_by_signal(0), None);
    assert_eq!(
        aborted_by_signal(144),
        None,
        "beyond the signal range is a normal exit code"
    );
}

/// The `=== assertions: ... ===` line, reproduced field for field.
///
/// Everything up to `stale_lanes=2` is the exact string printed by the run recorded in
/// `target/.harness-baseline-sam/runner.txt`. The three `gate_tests*` fields are from the first run that had the
/// stage, because the archived log predates it: the head of the line stays frozen to the original shell, and the
/// tail is appended in the order `common()` builds it. Field order and spelling are the contract, because that line
/// is parsed downstream and because the original success line once omitted two stages, which made a green log
/// unable to prove those stages had run.
#[test]
fn assertions_line_is_byte_for_byte_the_shell_form_sam() {
    let v = measured_verdicts();
    let expected = "=== assertions: no-gcc/wild=0 clippy-cold=0 doc=1 features=1 fmt=0 footprint=1 banner=0 \
                    citations=0 citations_checked=3270 cite_selftest=0 cite_selftest_ran=1 bare_citations=0 \
                    bare_checked=6251 bare_files=44 orphan=0 pins=0 coordination=0 coordination_ran=1 \
                    collisions=0 stale_lanes=2 gate_tests=0 gate_tests_ran=1 gate_tests_passed=245 \
                    gate_clippy=0 gate_clippy_ran=1 gate_fmt=1 ===";
    assert_eq!(v.assertions_line(), expected);
}

/// The `PIPELINE_COMPLETE ...` line, reproduced byte for byte including `assertions=FAILED`.
///
/// Exact rather than prefix-matched, because the one defect this stage was documented for was a success line that
/// omitted fields. A `starts_with` assertion would pass on exactly that bug. As with the assertions line, the tail
/// carries the `gate_tests*` fields measured from a run that had the stage; the rest is the archived log's line.
#[test]
fn pipeline_line_is_byte_for_byte_the_shell_form_sam() {
    let v = measured_verdicts();
    assert!(!v.all_passed(), "the real run was GATES: FAILED");
    let expected = "PIPELINE_COMPLETE test=0 clippy=0 release=0 linker=0 clippy_cold=0 doc=1 features=1 fmt=0 \
                    footprint=1 banner=0 citations=0 citations_checked=3270 cite_selftest=0 cite_selftest_ran=1 \
                    bare_citations=0 bare_checked=6251 bare_files=44 orphan=0 pins=0 coordination=0 \
                    coordination_ran=1 collisions=0 stale_lanes=2 gate_tests=0 gate_tests_ran=1 \
                    gate_tests_passed=245 gate_clippy=0 gate_clippy_ran=1 gate_fmt=1 assertions=FAILED";
    assert_eq!(v.pipeline_line(), expected);
}

/// The two summary lines spell the clippy-cold field differently, and the port reproduces that.
///
/// This is a defect in the original, not a choice: `run-gates-sam.sh` emits `clippy-cold=$COLD_RC` in its assertions
/// line and `clippy_cold=$COLD_RC` in both PIPELINE lines. Pinning the split here means the day it gets unified the
/// test fails loudly and someone decides it, instead of a port silently normalising a field name a downstream parser
/// keys on.
#[test]
fn summary_lines_keep_the_original_field_spelling_split_sam() {
    let v = measured_verdicts();
    assert!(
        v.assertions_line().contains("clippy-cold=0"),
        "assertions line uses a hyphen"
    );
    assert!(!v.assertions_line().contains("clippy_cold="));
    assert!(
        v.pipeline_line().contains("clippy_cold=0"),
        "PIPELINE line uses an underscore"
    );
    assert!(!v.pipeline_line().contains("clippy-cold="));
    // And the linker value is named differently in each, holding the same number.
    assert!(
        v.assertions_line()
            .starts_with("=== assertions: no-gcc/wild=0 ")
    );
    assert!(v.pipeline_line().contains(" linker=0 "));
}

/// A clean run drops the suffix and still carries both previously-omitted fields.
#[test]
fn passing_run_reports_fmt_and_banner_sam() {
    let mut v = measured_verdicts();
    v.doc = 0;
    v.features = 0;
    v.footprint = 0;
    assert!(
        v.all_passed(),
        "clearing the three real violations makes the run pass"
    );
    let line = v.pipeline_line();
    assert!(!line.contains("assertions=FAILED"));
    assert!(
        line.contains("fmt=0"),
        "the success line must still prove fmt ran"
    );
    assert!(line.contains("banner=0"), "and that banner ran");
}

/// `fmt` drift is reported but never fatal, so a reformat cannot fail the pipeline.
#[test]
fn fmt_drift_is_not_fatal_sam() {
    let mut v = measured_verdicts();
    v.doc = 0;
    v.features = 0;
    v.footprint = 0;
    assert!(v.all_passed());
    v.fmt = 1;
    assert!(v.all_passed(), "fmt drift is a report, not a gate");
    // Still visible in both lines, so a passing log proves the drift check ran.
    assert!(
        v.assertions_line().contains("fmt=1"),
        "drift is still reported"
    );
    assert!(v.pipeline_line().contains("fmt=1"));
}

/// A coordination stage that produced no board is a failure even with every status at zero.
///
/// The original enforced this with a separate check after the loop, and the comment is blunt about why: a
/// coordination field of 0 taken from a board that errored is the checked-nothing bug in a new coat.
#[test]
fn coordination_must_have_actually_measured_sam() {
    let mut v = measured_verdicts();
    v.doc = 0;
    v.features = 0;
    v.footprint = 0;
    assert!(v.all_passed());
    v.coordination_ran = 0;
    assert!(
        !v.all_passed(),
        "a board that never ran cannot certify the lane state"
    );
}

/// The field names on a summary line, in order.
///
/// A free function rather than a closure, because the closure form cannot name the borrow it returns: the
/// `filter(|k| ...)` predicate over `&&str` makes inference pick a lifetime shorter than the output's.
fn summary_keys(line: &str) -> Vec<&str> {
    line.split_whitespace()
        .filter_map(|t| t.split_once('='))
        .map(|(k, _)| k.trim_start_matches('"'))
        .filter(|k| !k.is_empty() && *k != "assertions:")
        .collect()
}

/// A tooling-crate run that never happened must not read as a pass.
///
/// This is the reason `gate_tests_ran` exists next to `gate_tests`. On a library-only worktree the crate is not
/// findable, the stage has nothing to run, and a bare `gate_tests=0` would report the same number as a full green
/// sweep. Same shape as `coordination_must_have_actually_measured_sam`: a stage that measured nothing is a finding
/// about the harness, not a clean result.
#[test]
fn gate_suites_must_have_actually_run_sam() {
    let mut v = measured_verdicts();
    v.doc = 0;
    v.features = 0;
    v.footprint = 0;
    assert!(
        v.all_passed(),
        "baseline minus its three real violations passes"
    );
    assert!(
        v.gate_tests_passed > 200,
        "the fixture must carry a real sweep count, not a placeholder: {}",
        v.gate_tests_passed
    );

    v.gate_tests_ran = 0;
    assert!(
        !v.all_passed(),
        "gate_tests=0 with the suites never executed is the checked-nothing bug"
    );
    // And it stays legible in both lines, so a green log can be audited after the fact.
    assert!(
        v.assertions_line().contains("gate_tests_ran=0"),
        "{}",
        v.assertions_line()
    );
    assert!(
        v.pipeline_line().contains("gate_tests_ran=0"),
        "{}",
        v.pipeline_line()
    );

    // A sweep that ran but found almost nothing is the other half of the same failure: the filter matched no
    // suite, so rc=0 means nothing was tested. The stage enforces this floor in shell; here it is the field
    // that makes the claim checkable at all.
    let mut v = measured_verdicts();
    v.doc = 0;
    v.features = 0;
    v.footprint = 0;
    v.gate_tests_passed = 0;
    assert!(
        !v.assertions_line().contains("gate_tests_passed=245"),
        "the reported count must track the field, not the literal"
    );
    assert!(v.assertions_line().contains("gate_tests_passed=0"));
}

/// The shell and the Rust port must agree on the summary line's field set.
///
/// Both sides grew the three `gate_tests*` fields in the same commit, and a field added to one and not the other
/// is invisible to every test above, because those build the string from the Rust struct alone. This reads the
/// live runner and compares the parsed key order against what `assertions_line()` emits, which is the only way to
/// catch a rename or a reordering on either side.
#[test]
fn shell_and_rust_agree_on_the_summary_field_set_sam() {
    let root = repo_root().expect("repository not found: set FIBMALLOC_REPO");
    let script = std::fs::read_to_string(root.join("scripts/run-gates-sam.sh"))
        .expect("the runner script must be readable for the contract check");
    let line = script
        .lines()
        .find(|l| l.starts_with("say \"=== assertions:"))
        .expect("the runner still emits an assertions line");
    // A field is `name=value`; the line's `===` fences also contain `=`, so a key that starts empty is a fence,
    // not a field. Stripping the leading quote is what makes the first field comparable to the Rust spelling.
    let shell_keys = summary_keys(line);
    let rust_line = measured_verdicts().assertions_line();
    let rust_keys = summary_keys(&rust_line);
    assert_eq!(
        shell_keys, rust_keys,
        "field names and order differ between the runner and its Rust port"
    );
    assert!(
        shell_keys.len() > 20,
        "parsed {} field(s), which is too few to be the real line: {shell_keys:?}",
        shell_keys.len()
    );
    for key in [
        "gate_tests",
        "gate_tests_ran",
        "gate_tests_passed",
        "gate_clippy",
        "gate_clippy_ran",
        "gate_fmt",
    ] {
        assert!(
            shell_keys.contains(&key),
            "{key} missing from the runner's assertions line"
        );
    }
}

/// Every fatal status gates the run, and only the fatal ones.
///
/// Set field by field rather than comparing by value: with most fields at 0, `contains(&0)` says nothing. Each fatal
/// field is moved to 1 in isolation and must flip the verdict, and `fmt` must not.
#[test]
fn only_fatal_statuses_gate_the_run_sam() {
    let v = measured_verdicts();
    assert_eq!(
        v.fatal().len(),
        17,
        "fifteen original statuses plus the tooling crate's gate suites and their lint"
    );

    let clean = |mut v: Verdicts| -> Verdicts {
        v.doc = 0;
        v.features = 0;
        v.footprint = 0;
        v
    };
    assert!(
        clean(v).all_passed(),
        "the baseline run minus its three real violations passes"
    );

    // Each fatal field, alone, must fail the run. Written as an explicit list so renaming or dropping a stage
    // breaks here rather than quietly removing a check from the gate.
    let fatal: [FieldPerturbation; 17] = [
        ("test", |v, n| v.test = n),
        ("clippy", |v, n| v.clippy = n),
        ("release", |v, n| v.release = n),
        ("linker", |v, n| v.linker = n),
        ("clippy-cold", |v, n| v.clippy_cold = n),
        ("doc", |v, n| v.doc = n),
        ("features", |v, n| v.features = n),
        ("footprint", |v, n| v.footprint = n),
        ("banner", |v, n| v.banner = n),
        ("citations", |v, n| v.citations = n),
        ("cite_selftest", |v, n| v.cite_selftest = n),
        ("bare_citations", |v, n| v.bare_citations = n),
        ("orphan", |v, n| v.orphan = n),
        ("pins", |v, n| v.pins = n),
        ("coordination", |v, n| v.coordination = n),
        ("gate_tests", |v, n| v.gate_tests = n),
        ("gate_clippy", |v, n| v.gate_clippy = n),
    ];
    for (name, set) in fatal {
        let mut v = clean(measured_verdicts());
        set(&mut v, 1);
        assert!(!v.all_passed(), "{name}=1 must fail the run");
    }

    // fmt and gate_fmt are reported and never fatal.
    let mut v = clean(measured_verdicts());
    v.fmt = 1;
    assert!(v.all_passed(), "fmt drift is a report, not a gate");
    let mut v = clean(measured_verdicts());
    v.gate_fmt = 0;
    assert!(
        v.all_passed(),
        "gate_fmt is not in the fatal list either way"
    );
}

/// The verdicts of the run the fixtures came from, so every expectation above is a measurement not a guess.
fn measured_verdicts() -> Verdicts {
    Verdicts {
        test: 0,
        clippy: 0,
        release: 0,
        linker: 0,
        clippy_cold: 0,
        doc: 1,
        features: 1,
        fmt: 0,
        footprint: 1,
        banner: 0,
        citations: 0,
        citations_checked: 3270,
        cite_selftest: 0,
        cite_selftest_ran: 1,
        bare_citations: 0,
        bare_checked: 6251,
        bare_files: 44,
        orphan: 0,
        pins: 0,
        coordination: 0,
        coordination_ran: 1,
        collisions: 0,
        stale_lanes: 2,
        gate_tests: 0,
        gate_tests_ran: 1,
        // Measured, not invented: sum of the seven `test result:` lines the stage produces when
        // `gate_drift_against_head_sam` is excluded. bare 38 + citation 26 + disasm 13 + mutate 82 + quote 47 +
        // runner 23 + topology 16 = 245. It moves when a suite gains or loses a test, and the two byte-for-byte
        // tests above fail loudly when it does, which is the point of pinning a count rather than a verdict. The
        // stage applies the same sum, so this number is also what its `gate_tests_passed=` field prints.
        gate_tests_passed: 245,
        // Cold clippy on this crate, measured at 31 units checked. It is fatal, so a baseline that otherwise
        // passes must carry a clean value: the drift this fixture is built from is doc/features/footprint only.
        gate_clippy: 0,
        gate_clippy_ran: 1,
        // Measured drift, not a placeholder: 14 hunks across src/repo.rs and src/runner.rs predate this work.
        // Reported and deliberately not fatal, and not tidied up here because a reformat belongs in its own
        // commit rather than riding inside a functional one, which is the same rule the core `fmt` stage follows.
        gate_fmt: 1,
    }
}

/// The repository the fixtures describe: `FIBMALLOC_REPO`, else the sibling of this crate.
fn repo_root() -> Option<PathBuf> {
    fibmalloc_sam_tools::repo::root().or_else(|| {
        let sibling = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("rs-fibmalloc");
        fibmalloc_sam_tools::repo::is_repo(&sibling)
            .then(|| sibling.canonicalize().unwrap_or(sibling))
    })
}

/// [`read_pins`](fibmalloc_sam_tools::runner::read_pins) against an explicit root.
///
/// The engine takes the root so this gate can point it at a synthetic tree; the production call resolves it from
/// `repo::root()`, which is what removes the working-directory dependence recorded in defect 4.3 of the harness doc.
fn read_pins_at(root: &Path) -> Pins {
    fibmalloc_sam_tools::runner::read_pins(root)
}

/// A scratch directory for synthetic trees, under this crate's target dir so it is cleaned by `cargo clean`.
fn temp_dir(tag: &str) -> PathBuf {
    let base = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("target")
        .join("gate-fixtures-sam")
        .join(tag);
    let _ = std::fs::remove_dir_all(&base);
    std::fs::create_dir_all(&base).expect("fixture dir creatable");
    base
}
