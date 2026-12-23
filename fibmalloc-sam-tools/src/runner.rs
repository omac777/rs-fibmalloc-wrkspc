//! Gate runner: the decisions `scripts/run-gates-sam.sh` makes, expressed as functions over the logs it writes.
//!
//! # Why this module takes text and returns verdicts
//!
//! The retired runner decided pass or fail by piping a log through `grep -c` and comparing a count to zero. Those
//! decisions are the capability worth keeping, and they are separable from the part that spawns `cargo`. This module
//! is only the decisions: every function here is pure over bytes that already exist, so a gate can feed it the log a
//! real shell run left on disk and assert the Rust verdict equals the count the shell printed from the same file.
//! That is a parity proof rather than a claim, and it is the reason this module exists before any stage got ported.
//!
//! # Why an exit code is never evidence on its own
//!
//! `cargo doc` exits 0 while emitting warnings, and `cargo test` exits 0 when it compiled and ran nothing. The
//! original runner's comment says the first outright. Both cases are handled by looking at output rather than status,
//! and the two counters are reported separately so a reader can tell "nothing failed" from "nothing ran".
//!
//! # Signal versus failure
//!
//! The board this runs on has 8 GB and shares itself with a web server, so a stage gets killed often enough to
//! matter. A killed stage is not a passing stage and not a failing stage either: it measured nothing. Bash reports a
//! signal as 128 plus the signal number, and [`aborted_by_signal`] turns that back into the signal so the runner can
//! say which it had. Collapsing the two is how an OOM comes to be reported as a defect in the code under test.

use std::path::{Path, PathBuf};

/// A stage's outcome, in the form the runner records: a status, the wall time, and where its output went.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Stage {
    /// The stage name as it appears in the assertions line.
    pub name: &'static str,
    /// The recorded status: 0 for pass, 1 for violation, or the raw exit code when the stage itself failed.
    pub rc: i32,
    /// Seconds the stage took, for the per-stage line.
    pub secs: u64,
    /// The log the decision was made from, so a violation names a file rather than just a word.
    pub log: PathBuf,
}

/// The signal a killed stage died on, or `None` for a normal exit.
///
/// `rc` is what bash leaves in `$?`, which is 128 plus the signal number. Returning the signal rather than a bool
/// lets the report name it: exit 137 and exit 143 mean different things to whoever reads the log.
pub fn aborted_by_signal(rc: i32) -> Option<i32> {
    if (128..=143).contains(&rc) {
        Some(rc - 128)
    } else {
        None
    }
}

/// How many lines of `log` begin with `warning`.
///
/// This is the whole of the doc stage's decision, and it deliberately counts rather than tests for non-empty: the
/// original used `grep -cE "^warning"`, so a log that mentions a warning mid-sentence must not add to the total.
/// Anchoring at the start of a line is what keeps manifest complaints and cargo's own framing out of the count.
pub fn count_doc_warnings(log: &str) -> usize {
    log.lines()
        .filter(|line| line.starts_with("warning"))
        .count()
}

/// Whether a line is rustdoc's own summary rather than a warning about the source.
///
/// rustdoc ends a run with ``warning: `fibmalloc-core` (lib doc) generated 9 warnings``, and that line starts
/// with `warning` like every real one. It is a count *of* the others, not another defect, so a stage that
/// includes it can never report zero on a log that had at least one warning, and reports one on a build that
/// had none but printed a zero-count roll-up. The retired shell made exactly that mistake, which is why it
/// recorded `source_warnings=10` for nine warnings; this is the divergence clause of section 2.3 applied to
/// that count.
pub fn is_rustdoc_rollup(line: &str) -> bool {
    // `generated N warnings` with the plural, and `warning` as the last field, so a source warning that merely
    // mentions the phrase mid-sentence is not mistaken for the summary.
    let Some(rest) = line.strip_prefix("warning:") else {
        return false;
    };
    let Some(pos) = rest.find(" generated ") else {
        return false;
    };
    let tail = rest[pos + " generated ".len()..].trim();
    let Some(count) = tail.strip_suffix(" warnings") else {
        return false;
    };
    !count.is_empty() && count.bytes().all(|b| b.is_ascii_digit())
}

/// How many real source doc warnings a log holds, excluding [`is_rustdoc_rollup`].
///
/// This is the doc stage's actual decision: the invariant is "the crate's own docs produced nothing to fix", and
/// [`count_doc_warnings`] cannot express it because it counts the roll-up too. Both are kept because they answer
/// different questions, the shell-parity number and the true one, and a reader of a recorded run needs the
/// second while a reader comparing tools needs the first.
pub fn count_source_doc_warnings(log: &str) -> usize {
    log.lines()
        .filter(|line| line.starts_with("warning") && !is_rustdoc_rollup(line))
        .count()
}

/// A line's warning text, when the line is one of cargo's `warning:` lines.
///
/// Separate from [`count_doc_warnings`] because the runner also prints the first few hits, and a count alone sends a
/// reader to open a log they were promised would not have to be opened.
pub fn doc_warning_line(line: &str) -> Option<&str> {
    line.strip_prefix("warning")
        .and_then(|rest| rest.strip_prefix(':'))
        .map(str::trim)
}

/// What a `--all-features` test run did, read out of its log.
///
/// `cargo test --workspace` prints one `test result:` line per test binary. `passed` and `failed` are the sums, and
/// `binaries` counts how many lines there were, because a run that produced no line at all ran nothing and must not
/// be scored as a pass. `first_passed` reproduces the single number the retired script printed, which was the first
/// match rather than the sum: it appeared only in an informational message, so keeping it exact costs nothing and
/// makes the two tools' output comparable line for line.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct FeatureRun {
    /// Test binaries whose result line was parsed.
    pub binaries: usize,
    /// Passed tests across all of them.
    pub passed: usize,
    /// Failed tests across all of them.
    pub failed: usize,
    /// The first `N passed` figure, as the shell reported it.
    pub first_passed: Option<usize>,
}

impl FeatureRun {
    /// Whether the run is a violation.
    ///
    /// The retired stage decided this from `cargo test`'s exit status, which is sound for failures and wrong for the
    /// empty case, so both counters are folded in: no test binary parsed, or no test executed at all, means the
    /// profile was never exercised. A stage that ran nothing cannot be a pass, and treating it as one is the
    /// checked-nothing bug the citation stage documents.
    pub fn violation(&self) -> bool {
        self.binaries == 0 || self.failed > 0 || self.passed == 0
    }

    /// Whether fewer test binaries reported than a profile is expected to have.
    ///
    /// `--no-fail-fast` makes a run complete, but a crate that does not compile still starts nothing, and a run
    /// that is cut short starts some. Counting result lines is the guard that does not depend on a test total,
    /// which is the property the `gate_tests` stage needed for the same reason: a floor sized to a passing-test
    /// count has to be re-tuned whenever a test is added, and degrades into a number chosen to pass. A binary
    /// count can only ever fall, so a lower bound catches masking without ever producing a false violation when a
    /// suite is added.
    pub fn incomplete(&self, expected_binaries: usize) -> bool {
        self.binaries < expected_binaries
    }
}

/// Parse the `test result:` lines of a cargo test log.
///
/// cargo writes these as `test result: ok. 370 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out`, so the
/// status word sits between the colon and the first count and must be skipped before anything is numeric. Only
/// column-0 lines match, which keeps a test that prints the words `test result` itself out of the totals: an
/// indented line fails the prefix, and a line whose field labels are not `passed;`/`failed;` fails the token check.
pub fn parse_feature_run(log: &str) -> FeatureRun {
    let mut run = FeatureRun::default();
    for line in log.lines() {
        let Some(rest) = line.strip_prefix("test result:") else {
            continue;
        };
        let mut it = rest.split_whitespace();
        let (Some(_status), Some(passed), Some("passed;"), Some(failed), Some("failed;")) =
            (it.next(), it.next(), it.next(), it.next(), it.next())
        else {
            continue;
        };
        let (Ok(passed), Ok(failed)) = (passed.parse::<usize>(), failed.parse::<usize>()) else {
            continue;
        };
        run.binaries += 1;
        run.passed += passed;
        run.failed += failed;
        if run.first_passed.is_none() {
            run.first_passed = Some(passed);
        }
    }
    run
}

/// One entry of `scripts/pins-sam.txt`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pin {
    /// Path relative to the repository root, as written.
    pub path: String,
    /// The pinned line count.
    pub count: usize,
}

/// The pins manifest, read and interpreted.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Pins {
    /// Entries the manifest declares, in file order.
    pub pins: Vec<Pin>,
    /// Lines counted as entries by the manifest's own convention.
    pub declared: usize,
    /// Files whose actual line count differs, or that vanished.
    pub drifted: Vec<String>,
    /// True when the manifest was absent, which the retired runner called ok rather than a violation.
    pub absent: bool,
}

impl Pins {
    /// Whether the stage fails. A missing manifest is not a failure; a drifted pin is.
    pub fn violation(&self) -> bool {
        !self.drifted.is_empty()
    }
}

/// Read `scripts/pins-sam.txt` and check every pinned file against the tree.
///
/// Three details carry over exactly, because each is a place where a plausible rewrite would change the verdict:
///
/// * A line is an entry when it is neither blank nor starts with `#` after optional whitespace, and a blank line
///   counts as neither, matching `case "$pfile" in ''|'#'*)`.
/// * Only the first two fields matter. The manifest's prose comments contain parentheses and colons, and the retired
///   loop read `pfile pcount _` and discarded the rest, so a trailing note on an entry line must not perturb it.
/// * A pinned count is a count of newlines, not of lines. `wc -l` counts newline characters, so a file with no
///   trailing newline reads as one line short. Matching that matters: a manifest written against `wc -l` is a
///   manifest of newline counts, and reporting a difference the shell did not report would fail a green tree.
pub fn read_pins(root: &Path) -> Pins {
    let manifest = root.join("scripts").join("pins-sam.txt");
    let Ok(text) = std::fs::read_to_string(&manifest) else {
        return Pins {
            absent: true,
            ..Pins::default()
        };
    };
    let mut out = Pins::default();
    for line in text.lines() {
        let trimmed = line.trim_start();
        if trimmed.is_empty() || trimmed.starts_with('#') {
            continue;
        }
        out.declared += 1;
        let mut fields = trimmed.split_whitespace();
        let (Some(path), Some(count)) = (fields.next(), fields.next()) else {
            continue;
        };
        let Ok(count) = count.parse::<usize>() else {
            continue;
        };
        out.pins.push(Pin {
            path: path.to_string(),
            count,
        });
        let actual = newline_count(&root.join(path));
        if actual != Some(count) {
            let shown = match actual {
                Some(n) => format!("{path}({count}->{n})"),
                None => format!("{path}(missing,was:{count})"),
            };
            out.drifted.push(shown);
        }
    }
    out
}

/// Newlines in a file, which is what `wc -l` reports, or `None` when the file cannot be read.
///
/// Counted over bytes rather than decoded lines: a file that is not valid UTF-8 still has a newline count, and
/// treating an undecodable file as missing would report drift for a pin that had not moved.
///
/// Crate-visible because the quote screen clamps its proximity window to this number, exactly as the shell
/// clamps `hi` to `wc -l`.
pub fn newline_count(path: &Path) -> Option<usize> {
    let bytes = std::fs::read(path).ok()?;
    Some(bytes.iter().filter(|b| **b == b'\n').count())
}

/// A module reachability report.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Orphans {
    /// Every `.rs` file considered, by stem.
    pub files: usize,
    /// Stems no `mod` declaration and no `#[path]` attribute names.
    pub orphan: Vec<String>,
}

impl Orphans {
    /// Whether the stage fails.
    pub fn violation(&self) -> bool {
        !self.orphan.is_empty()
    }
}

/// Which files under `fibmalloc-core/src` rustc never opens.
///
/// This is the check that nearly caught a 976-line `arena.rs` shipping uncompiled: every stage was green because
/// every stage was silent about a file no `mod` declaration named. Reachable means declared by stem (`mod x;` or
/// `pub mod x;`, with or without a visibility qualifier) or pointed at by a path attribute, which is this crate's
/// convention for test modules.
///
/// Only the top level is scanned, matching the `fibmalloc-core/src/*.rs` glob this replaces. That is a scope limit
/// rather than a simplification: a file in a subdirectory is found by rustc through its parent module, so the glob
/// and the semantics agree here. If the crate grows a directory module, this function needs the recursion, and a
/// test that passes for the wrong reason is the cost of not noticing.
pub fn find_orphans(root: &Path) -> Orphans {
    let src = root.join("fibmalloc-core").join("src");
    let Ok(entries) = std::fs::read_dir(&src) else {
        return Orphans::default();
    };
    let mut files: Vec<String> = Vec::new();
    let mut sources: Vec<(String, String)> = Vec::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if path.extension().and_then(|e| e.to_str()) != Some("rs") || !path.is_file() {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        files.push(stem.to_string());
        if let Ok(text) = std::fs::read_to_string(&path) {
            sources.push((path.to_string_lossy().into_owned(), text));
        }
    }
    files.sort();
    sources.sort();
    let mut report = Orphans {
        files: files.len(),
        orphan: Vec::new(),
    };
    for stem in files {
        if stem == "lib" {
            continue;
        }
        if declared_module(&stem, &sources) || declared_by_path(&stem, &sources) {
            continue;
        }
        report.orphan.push(stem);
    }
    report
}

/// Whether any source declares a module named `stem`.
///
/// Per line, because `grep -E` matches within a line, and a declaration split across lines would not have matched the
/// original either. The optional `(pub` … `)` group covers `pub(crate) mod` as well as plain `pub mod`.
fn declared_module(stem: &str, sources: &[(String, String)]) -> bool {
    let pattern = module_pattern(stem);
    let re = regex::Regex::new(&pattern).expect("module pattern is valid");
    sources
        .iter()
        .any(|(_, text)| text.lines().any(|line| re.is_match(line)))
}

/// The regex for a `mod <stem>;` declaration, built to mirror the shell's extended pattern.
///
/// The stem is escaped because it came from a filename. Rust module stems are identifier-shaped, so this is
/// defence against a file named something like `x(.rs`, not a live case.
fn module_pattern(stem: &str) -> String {
    format!(
        r###"^[[:space:]]*(pub(\([^)]*\))?[[:space:]]+)?mod[[:space:]]+{}[[:space:]]*;"###,
        regex::escape(stem)
    )
}

/// Whether any source attaches `stem.rs` with a path attribute.
fn declared_by_path(stem: &str, sources: &[(String, String)]) -> bool {
    let re = regex::Regex::new(r###"path[[:space:]]*=[[:space:]]*"[^"]*\.rs""###)
        .expect("path attribute pattern is valid");
    let needle = format!("{stem}.rs");
    sources.iter().any(|(_, text)| {
        text.lines()
            .any(|line| re.is_match(line) && line.contains(needle.as_str()))
    })
}

/// The `=== assertions: ... ===` line, with the field set and order the retired runner emitted.
///
/// Field order is part of the contract. `PIPELINE_COMPLETE` is parsed downstream, and the runner's own comment
/// records that the success line once omitted two stages, which made a passing log unable to prove those stages ran.
/// Both lines therefore carry identical fields, and this is the single place that shape is built.
#[derive(Clone, Copy, Debug, Default)]
pub struct Verdicts {
    /// Each stage's recorded status, 0 for pass. `fmt` is reported but never fatal.
    pub test: i32,
    pub clippy: i32,
    pub release: i32,
    pub linker: i32,
    pub clippy_cold: i32,
    pub doc: i32,
    pub features: i32,
    pub fmt: i32,
    pub footprint: i32,
    pub banner: i32,
    pub citations: i32,
    /// Citations actually checked, so a skip cannot read as a pass.
    pub citations_checked: usize,
    pub cite_selftest: i32,
    pub cite_selftest_ran: i32,
    pub bare_citations: i32,
    pub bare_checked: usize,
    pub bare_files: usize,
    pub orphan: i32,
    pub pins: i32,
    pub coordination: i32,
    pub coordination_ran: i32,
    pub collisions: usize,
    pub stale_lanes: usize,
    /// The tooling crate's own gate suites, which no earlier stage ran: `test --workspace` resolves the library
    /// workspace at `$PROJECT_DIR`, and `fibmalloc-sam-tools` is its sibling rather than a member of it.
    pub gate_tests: i32,
    /// Whether the suites actually executed. Absent tooling is the normal shape of a library-only worktree, so
    /// this separates "ran and passed" from "nothing was available to run".
    pub gate_tests_ran: i32,
    /// Tests passed, so a stage that silently matched no suite cannot read as a clean run.
    pub gate_tests_passed: usize,
    /// Cold clippy on the tooling crate. The library `clippy_cold` stage resolves the workspace at
    /// `$PROJECT_DIR`, which contains only `fibmalloc-core`, so the crate that holds every gate suite was
    /// never linted. Fatal, because a lint finding in the checker code is a defect in the checker.
    pub gate_clippy: i32,
    /// Whether the lint actually ran, mirroring `gate_tests_ran`. A warm cache can return rc=0 having checked
    /// nothing, which is why the stage uses a throwaway target dir and reports the unit count.
    pub gate_clippy_ran: i32,
    /// rustfmt drift on the tooling crate. Reported and not fatal, matching `fmt`: a reformat belongs in its
    /// own deliberate commit. Kept separate from `fmt` so that field keeps naming only the core crate.
    pub gate_fmt: i32,
}

impl Verdicts {
    /// The stage statuses that gate the result, in the order the retired loop tested them.
    ///
    /// `fmt` and `gate_fmt` are absent on purpose: a reformat is meant to be its own deliberate commit, so drift
    /// is reported and not fatal. Leaving them out is what keeps that decision visible instead of buried in a
    /// loop. The gate-suite stages join last; see the comment in the body for why they are not interleaved.
    pub fn fatal(&self) -> [i32; 17] {
        // `gate_tests` and `gate_clippy` are last because that is where the runner's loop tests them: the stages
        // were appended after the coordination block rather than interleaved, so every field a downstream parser
        // reads positionally keeps its offset.
        [
            self.test,
            self.clippy,
            self.release,
            self.linker,
            self.clippy_cold,
            self.doc,
            self.features,
            self.footprint,
            self.banner,
            self.citations,
            self.cite_selftest,
            self.bare_citations,
            self.orphan,
            self.pins,
            self.coordination,
            self.gate_tests,
            self.gate_clippy,
        ]
    }

    /// True when the run passes: no fatal status, and the stages that report a separate "did it measure anything"?
    /// flag have each produced one. A board that errored yields `coordination=0`, and a tooling crate that was
    /// never found yields `gate_tests=0` and `gate_clippy=0`, so neither field alone distinguishes a clean sweep
    /// from no sweep at all.
    pub fn all_passed(&self) -> bool {
        self.fatal().iter().all(|rc| *rc == 0)
            && self.coordination_ran == 1
            && self.gate_tests_ran == 1
            && self.gate_clippy_ran == 1
    }

    /// The fields both summary lines carry, from the clippy-cold field onward, spelled with `cold_key`.
    ///
    /// The two lines are not identical in the original and this reproduces the difference rather than tidying it.
    /// The assertions line writes `clippy-cold=` and the PIPELINE line writes `clippy_cold=` for the same value, and
    /// PIPELINE additionally leads with `test`/`clippy`/`release` while naming the linker value `linker=` instead of
    /// `no-gcc/wild=`. Since PIPELINE_COMPLETE is parsed downstream and the consumers are not enumerated in this
    /// tree, spelling is treated as interface. Recorded as a defect in the harness doc; unifying it is a deliberate
    /// change that needs those consumers checked first.
    fn common(&self, cold_key: &str) -> String {
        format!(
            "{cold_key}={} doc={} features={} fmt={} footprint={} banner={} citations={} citations_checked={} \
             cite_selftest={} cite_selftest_ran={} bare_citations={} bare_checked={} bare_files={} orphan={} \
             pins={} coordination={} coordination_ran={} collisions={} stale_lanes={} gate_tests={} \
             gate_tests_ran={} gate_tests_passed={} gate_clippy={} gate_clippy_ran={} gate_fmt={}",
            self.clippy_cold,
            self.doc,
            self.features,
            self.fmt,
            self.footprint,
            self.banner,
            self.citations,
            self.citations_checked,
            self.cite_selftest,
            self.cite_selftest_ran,
            self.bare_citations,
            self.bare_checked,
            self.bare_files,
            self.orphan,
            self.pins,
            self.coordination,
            self.coordination_ran,
            self.collisions,
            self.stale_lanes,
            self.gate_tests,
            self.gate_tests_ran,
            self.gate_tests_passed,
            self.gate_clippy,
            self.gate_clippy_ran,
            self.gate_fmt,
        )
    }

    /// The leading `=== assertions: ... ===` line.
    pub fn assertions_line(&self) -> String {
        format!(
            "=== assertions: no-gcc/wild={} {} ===",
            self.linker,
            self.common("clippy-cold")
        )
    }

    /// The `PIPELINE_COMPLETE ...` line, suffixed `assertions=FAILED` when the run failed.
    pub fn pipeline_line(&self) -> String {
        let tail = if self.all_passed() {
            ""
        } else {
            " assertions=FAILED"
        };
        format!(
            "PIPELINE_COMPLETE test={} clippy={} release={} linker={} {}{}",
            self.test,
            self.clippy,
            self.release,
            self.linker,
            self.common("clippy_cold"),
            tail
        )
    }
}
