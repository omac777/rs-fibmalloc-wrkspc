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
    FeatureRun, Pins, Verdicts, aborted_by_signal, count_doc_warnings, doc_warning_line,
    find_orphans, parse_feature_run,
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
    // Eighteen top-level files under fibmalloc-core/src, and the shell reported `orphan-modules -> ok`.
    assert_eq!(
        report.files, 18,
        "fibmalloc-core/src has 18 top-level .rs files"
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
/// The exact expected string is the one the real run printed, taken from
/// `target/.harness-baseline-sam/runner.txt`. Field order and spelling are the contract, because that line is parsed
/// downstream and because the original success line once omitted two stages, which made a green log unable to prove
/// those stages had run.
#[test]
fn assertions_line_is_byte_for_byte_the_shell_form_sam() {
    let v = measured_verdicts();
    let expected = "=== assertions: no-gcc/wild=0 clippy-cold=0 doc=1 features=1 fmt=0 footprint=1 banner=0 \
                    citations=0 citations_checked=3270 cite_selftest=0 cite_selftest_ran=1 bare_citations=0 \
                    bare_checked=6251 bare_files=44 orphan=0 pins=0 coordination=0 coordination_ran=1 \
                    collisions=0 stale_lanes=2 ===";
    assert_eq!(v.assertions_line(), expected);
}

/// The `PIPELINE_COMPLETE ...` line, reproduced byte for byte including `assertions=FAILED`.
///
/// Exact rather than prefix-matched, because the one defect this stage was documented for was a success line that
/// omitted fields. A `starts_with` assertion would pass on exactly that bug.
#[test]
fn pipeline_line_is_byte_for_byte_the_shell_form_sam() {
    let v = measured_verdicts();
    assert!(!v.all_passed(), "the real run was GATES: FAILED");
    let expected = "PIPELINE_COMPLETE test=0 clippy=0 release=0 linker=0 clippy_cold=0 doc=1 features=1 fmt=0 \
                    footprint=1 banner=0 citations=0 citations_checked=3270 cite_selftest=0 cite_selftest_ran=1 \
                    bare_citations=0 bare_checked=6251 bare_files=44 orphan=0 pins=0 coordination=0 \
                    coordination_ran=1 collisions=0 stale_lanes=2 assertions=FAILED";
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

/// Every fatal status gates the run, and only the fatal ones.
///
/// Set field by field rather than comparing by value: with most fields at 0, `contains(&0)` says nothing. Each fatal
/// field is moved to 1 in isolation and must flip the verdict, and `fmt` must not.
#[test]
fn only_fatal_statuses_gate_the_run_sam() {
    let v = measured_verdicts();
    assert_eq!(
        v.fatal().len(),
        15,
        "the original loop tested fifteen statuses"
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
    let fatal: [FieldPerturbation; 15] = [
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
    ];
    for (name, set) in fatal {
        let mut v = clean(measured_verdicts());
        set(&mut v, 1);
        assert!(!v.all_passed(), "{name}=1 must fail the run");
    }

    // fmt is reported and never fatal.
    let mut v = clean(measured_verdicts());
    v.fmt = 1;
    assert!(v.all_passed(), "fmt drift is a report, not a gate");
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
