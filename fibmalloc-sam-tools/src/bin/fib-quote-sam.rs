//! Command-line quote screen: `fib-quote-sam [options] [DOC...]`.
//!
//! The shell's `check-citations-sam.sh` reached from a command line, using the same module the gate test runs,
//! so the two cannot disagree about what a citation is or which span counts as a claim. That shared definition
//! is the point: the retired shell gates existed in several variants whose verdicts disagreed, which is how a
//! stale coordinate survived a run that reported the tree clean.
//!
//! # Why a binary rather than only a test
//!
//! A gate asserts, which is the right shape for CI. Triaging a mismatch needs different output: which document,
//! which line, which citation, which symbol, and whether the symbol exists elsewhere in the file. `--show` prints
//! the cited line itself, which is the shell's `SHOW=1`, because most reported mismatches are stale coordinates
//! rather than fabricated symbols and the only way to tell them apart is to read the line.
//!
//! # Exit codes
//!
//! `0` clean or advisory, `1` out-of-range citations (and quote mismatches with `--fatal`) when enforcement was
//! asked for, `2` the screen could not have found anything (repository not found, or a corpus with no citations and
//! no spans). Findings report and do not fail unless `FIBMALLOC_CITATION_STRICT` is set non-empty, so the ordinary
//! exit for a stale citation is 0 with the finding printed. The distinction between "checked and clean" and "did not
//! check" holds in both modes, because a `quote_spans=0` reading of "all good" is exactly how this check once went
//!
//! A finding outranks the skip. That ordering is load-bearing and was a defect in the first version of this
//! binary: `run-gates-sam.sh` reads exit 2 as "SKIPPED, NO citation was checked" and clears it, so if vacuity is
//! consulted first, a run that actually found an out-of-range citation alongside no quote spans is reported to the
//! caller as a harmless skip. Exit 1 also prints the shell's `check-citations: FAILED` line verbatim, on stderr,
//! because the runner's log is captured with `2>&1` and a reader greps that text.
//!
//! # Selftest
//!
//! `--selftest` screens the checked-in fixture and asserts the exact verdicts it must produce, reproducing
//! `check-citations-sam.sh`'s `SELFTEST=1` branch. It exists because a screen that silently stopped matching
//! anything would report a clean tree, and the counters alone cannot tell that apart from a corpus that simply has
//! no faults left. The expected numbers are properties of the fixture's text, worked out by reading it, so a drift
//! means either the screen changed what it accepts or upstream moved under the fixture. `--selftest` ignores the
//! other flags and any `DOC` argument, and exits before the normal corpus is considered.

use fibmalloc_sam_tools::citation::Repo;
use fibmalloc_sam_tools::citation_advisory;
use fibmalloc_sam_tools::quote;

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "\
fib-quote-sam - check that backticked quotations appear where their citations point

  (no options)      screen the shell's default corpus: docs-sam/**.md and fibmalloc-core/src/**.rs
  DOC...            screen the named documents instead
  --show            print the cited line for every citation, for triaging a report
  --triage          after each mismatch, print where the identifier actually is and what to change
  --diff PATH       compare the verdict set against a captured log and name what moved
  --rule            print the screen's accept rule and the three ways to satisfy it, then exit
  --fatal           exit 1 when any quote mismatch is found (default: report and exit 0)
  --full            emit every verdict line, not just the summary
  --selftest        assert the fixture's expected verdicts; takes no other arguments
  -h, --help        this text

Exit: 0 clean, or advisory when a citation finding is reported without failing the caller, which is
      the default. 1 under FIBMALLOC_CITATION_STRICT, with --fatal, or for a --selftest failure. 2 nothing screened.

Triage rows are prefixed QUOTE_TRIAGE and printed after the verdicts, never among them: the shell's log is
byte-diffed against a capture, so an explanation must not be able to look like a finding.

A `quote_mismatch` count that moves says the tree changed and nothing about how. `--diff` answers that: it
reports verdict identities added and removed, keyed on document, line, citation and identifier, so a coordinate
that drifted reads as one removal plus one addition on the same prose line rather than a net zero.
";

/// The shell's preamble (`check-citations-sam.sh`), written to stderr.
///
/// It belongs on stderr because that is where the shell puts it, and the shell puts it there because a run is
/// expected to be captured with `> log 2>&1`: `run-gates-sam.sh:514` does exactly that. Moving a line between
/// streams therefore changes the merged log while leaving stdout identical, which is a real divergence for any
/// consumer that greps the log to learn which tree was audited. The value is canonicalised because the shell's
/// own search does `readlink -f`, so it prints the resolved directory rather than whatever relative spelling the
/// walk happened to produce.
fn announce_upstream(repo: &Repo) -> Result<(), String> {
    match repo.upstream() {
        Some(up) => {
            let shown = fs::canonicalize(up).unwrap_or_else(|_| up.to_path_buf());
            eprintln!("check-citations: upstream {}", shown.display());
            Ok(())
        }
        None => Err(format!(
            "check-citations: upstream tree not found from {} (set UPSTREAM=...)",
            repo.root().display()
        )),
    }
}

/// The fixture the selftest screens, relative to the repository root. Same path the shell hard-codes
/// (`check-citations-sam.sh`), because the two must agree on what is being tested.
const SELFTEST_FIXTURE: &str = "scripts/quote-selftest-sam.md";

/// The success line, copied from `check-citations-sam.sh`. It is the whole of the selftest's stdout, and
/// `run-gates-sam.sh:481` prints `tail -1` of the merged log, so this text is what a reader of the gate log reads.
const SELFTEST_OK: &str = "selftest: ok, QUOTE_MISMATCH reports fabrications (bare and inside expressions), \
                           tolerates correct, nearby, and real macros";

/// Counters the fixture must produce: six quote spans, of which exactly three mismatch. Derived from the fixture's
/// text before running it, and recorded at `check-citations-sam.sh`.
const EXPECT_SPANS: usize = 6;
const EXPECT_MISMATCH: usize = 3;

/// Report one failed assertion in the shell's wording and stop, which is what its `|| { ...; exit 1; }` arms do.
/// The verdict lines are included because a selftest that only says "FAILED" cannot be triaged from the log.
fn selftest_fail(why: &str, summary: &str, verdicts: &[String]) -> ExitCode {
    eprintln!("selftest: FAILED, {why}");
    eprintln!("  got: {summary}");
    for v in verdicts {
        if v.starts_with("QUOTE_MISMATCH") {
            eprintln!("  {v}");
        }
    }
    ExitCode::FAILURE
}

/// The port's `SELFTEST=1`: screen the fixture and assert the six documented expectations, so a regression that
/// makes the screen match nothing is caught rather than celebrated.
///
/// Asserted over the rendered `--full` verdict stream rather than the counters alone, because four of the six
/// checks are about *which* symbols were reported. A screen that mismatched three unrelated identifiers on other
/// lines would hit the same counts, which is exactly the case the retired shell's own comment calls out.
fn selftest(repo: &Repo) -> ExitCode {
    let fixture = repo.root().join(SELFTEST_FIXTURE);
    if !fixture.is_file() {
        // The shell exits 2 for this (`check-citations-sam.sh`): a missing fixture means the stage did not
        // run, which is a skip, not a pass.
        eprintln!("selftest: missing fixture {}", fixture.display());
        return ExitCode::from(2);
    }
    let rep = quote::screen_with(repo, std::slice::from_ref(&fixture), false);
    let verdicts: Vec<String> = rep.events.iter().map(quote::Event::render).collect();
    let summary = rep.summary();
    let mismatch_lines: Vec<&str> = verdicts
        .iter()
        .map(String::as_str)
        .filter(|l| l.starts_with("QUOTE_MISMATCH"))
        .collect();
    let reported = |sym: &str| mismatch_lines.iter().any(|l| l.contains(sym));

    if rep.spans != EXPECT_SPANS || rep.mismatch != EXPECT_MISMATCH {
        return selftest_fail(
            &format!(
                "expected quote_spans={EXPECT_SPANS} quote_mismatch={EXPECT_MISMATCH} \
                 from {SELFTEST_FIXTURE}"
            ),
            &summary,
            &verdicts,
        );
    }
    // The specific names, so a count that happens to add up from the wrong lines still fails. Three must be
    // reported: the fabricated symbol, the fabricated macro inside an expression, and nothing else carries them.
    for sym in ["__fib_totally_made_up", "MADV_POPULATE_WRITE"] {
        if !reported(sym) {
            return selftest_fail(
                &match sym {
                    "MADV_POPULATE_WRITE" => {
                        "fabricated macro inside an expression was not compared".to_string()
                    }
                    _ => "fabricated symbol was not reported".to_string(),
                },
                &summary,
                &verdicts,
            );
        }
    }
    // And three must not be: a correct citation, one allowed by proximity, and a real macro that genuinely sits
    // on the cited line. Reporting any of these means the screen has stopped tolerating what it used to.
    for sym in ["__fib_class_demand", "__fib_radix", "ABC_DOCTOR"] {
        if reported(sym) {
            let why = match sym {
                "__fib_class_demand" => "a correct citation was reported",
                "__fib_radix" => "the proximity allowance did not apply",
                _ => "a real macro inside an expression was reported",
            };
            return selftest_fail(why, &summary, &verdicts);
        }
    }
    println!("{SELFTEST_OK}");
    ExitCode::SUCCESS
}

/// Print one usage error with the help text, on the two streams the existing arms already use: the complaint
/// to stderr so it survives a `> log` redirect, the usage after it. Returns the shell's exit-2 skip code,
/// which is what `run-gates-sam.sh` treats as "the stage did not run".
fn usage_error(why: &str) -> ExitCode {
    eprintln!("{why}");
    eprint!("{USAGE}");
    ExitCode::from(2)
}

fn main() -> ExitCode {
    let mut show = false;
    let mut fatal = false;
    let mut full = false;
    let mut selftest_mode = false;
    let mut triage = false;
    let mut diff: Option<PathBuf> = None;
    let mut docs: Vec<PathBuf> = Vec::new();
    // `peekable` so `--diff PATH` takes its argument from the same walk, and a trailing `--diff` with no path
    // is a usage error rather than a silently ignored flag that screens the default corpus anyway.
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "-h" | "--help" => {
                print!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "--show" => show = true,
            "--fatal" => fatal = true,
            "--full" => full = true,
            "--selftest" => selftest_mode = true,
            "--triage" => triage = true,
            "--diff" => match args.next() {
                Some(p) => diff = Some(PathBuf::from(p)),
                None => return usage_error("fib-quote-sam: --diff needs a captured log path"),
            },
            "--rule" => {
                // Answers the question a first triage run always asks, and the module source was the only place
                // the answer was written, spread over the prose of five functions. Handled before the
                // repository is discovered so it works from anywhere, including a tree the tool cannot audit.
                println!("{}", quote::RULE);
                return ExitCode::SUCCESS;
            }
            other if other.starts_with('-') => {
                return usage_error(&format!("unknown option: {other}"));
            }
            other => docs.push(PathBuf::from(other)),
        }
    }

    let Some(repo) = Repo::discover() else {
        eprintln!("fib-quote-sam: repository not found; set FIBMALLOC_REPO");
        return ExitCode::from(2);
    };
    // Announced before anything is read, as the shell does, so a run that dies part way through still leaves the
    // tree it was checking in the log. A missing upstream is exit 2 for the shell too: the audit resolves C++
    // coordinates against it, so without it every such citation would read as unvendored, which is a wrong
    // answer rather than a partial one.
    if let Err(msg) = announce_upstream(&repo) {
        eprintln!("{msg}");
        return ExitCode::from(2);
    }
    // Before the corpus is chosen, and ignoring `docs`: the shell's selftest branch also runs first and exits, and
    // the merged log it leaves is exactly the header plus its one verdict line.
    if selftest_mode {
        return selftest(&repo);
    }
    if docs.is_empty() {
        docs = quote::default_docs(&repo);
    }
    if docs.is_empty() {
        // The shell exits 2 here for the same reason: a tree with no citing documents is a skip, not a pass.
        eprintln!(
            "fib-quote-sam: no citing documents found under {}; nothing to check \
             (this is a skip, not a pass)",
            repo.root().display()
        );
        return ExitCode::from(2);
    }

    // `show` has to reach the screen, not just the printer: the cited line is fetched during the same pass that
    // produces the verdicts, and it is the interleaving of SHOW lines with QUOTE_MISMATCH lines that makes a
    // captured log readable. Passing `screen` here instead made `--show` print the ordinary verdicts and silently
    // omit every SHOW line, which is indistinguishable from a clean run in a counts-only comparison.
    let rep = quote::screen_with(&repo, &docs, show);
    if full || show {
        for e in &rep.events {
            println!("{}", e.render());
        }
    }
    // Explanations before the summary, and after every verdict. Both halves of that placement are load-bearing:
    // printing inside the event loop would interleave explanations with the shell's output and break the byte
    // diff the parity gate performs, while printing after the summary would push it off the last line, which is
    // what `run-gates-sam.sh:517` reads with `tail -1`. Asserted in `tests/quote_gate_sam.rs` rather than left
    // to taste, because each mistake fails a different gate silently.
    if triage {
        for t in quote::triage_all(&repo, &rep) {
            println!("{}", t.render());
        }
    }
    // The diff is computed from the rendered verdicts rather than from the structured mismatches, so the same
    // code path answers for a capture the shell wrote and a capture this port wrote: whatever prints a
    // QUOTE_MISMATCH line is what `--diff` can consume. Placed before the summary for the same reason the
    // triage rows are, and reported on stdout because it is a finding the log should carry.
    if let Some(path) = &diff {
        let Ok(base) = fs::read_to_string(path) else {
            eprintln!("fib-quote-sam: cannot read {path:?}");
            return ExitCode::from(2);
        };
        let now: Vec<String> = rep.mismatches().iter().map(|m| m.render()).collect();
        let d = quote::diff_verdicts(&base, &now);
        if d.is_empty() {
            println!(
                "QUOTE_DIFF vs {}: {}",
                path.display(),
                d.render(quote::DIFF_LIMIT)
            );
        } else {
            println!("QUOTE_DIFF vs {}:", path.display());
            print!("{}", d.render(quote::DIFF_LIMIT));
        }
    }
    println!("{}", rep.summary());

    // Findings first, in the shell's order, and with the shell's exact wording: the caller merges the streams and
    // greps this text. Both lines can appear, as they can in the shell when out_of_range and FATAL_QUOTES are both
    // live, so neither arm returns early.
    //
    // Advisory is the default, so every finding below is printed exactly as written and only the FAILURE return is
    // withheld, because the point of the default is that a lane reads the drift from its own log without a
    // documentation repair standing between it and a build result. `FIBMALLOC_CITATION_STRICT` restores the failure.
    // The vacuous check at the bottom is NOT covered by either mode: an empty corpus is a statement about the checker.
    let advisory = citation_advisory();
    let mut violation = false;
    if rep.out_of_range > 0 {
        violation = true;
        eprintln!(
            "check-citations: FAILED ({} citation(s) point past the end of an existing file)",
            rep.out_of_range
        );
    }
    // Out-of-range is the one finding the shell fails a build on without an opt-in flag, so the port keeps that
    // severity rather than folding it under --fatal; --fatal is the port of FATAL_QUOTES.
    if fatal && rep.mismatch > 0 {
        violation = true;
        eprintln!(
            "check-citations: FAILED ({} quote(s) not matching the cited line)",
            rep.mismatch
        );
    }
    if violation {
        if advisory {
            eprintln!(
                "check-citations: ADVISORY, findings are reported and not enforced (advisory is the default), so the \
                 findings above stand; set FIBMALLOC_CITATION_STRICT=1 to make them fail the caller"
            );
        } else {
            return ExitCode::FAILURE;
        }
    }
    // Only a run with nothing to report gets to be judged vacuous, and then exit 2 outranks a clean 0. Checked
    // after the findings, never before: see the module header.
    if let Some(why) = quote::is_vacuous(&rep) {
        eprintln!("fib-quote-sam: {why}");
        return ExitCode::from(2);
    }
    ExitCode::SUCCESS
}
