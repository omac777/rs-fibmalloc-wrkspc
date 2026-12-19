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
//! `0` clean, `1` out-of-range citations, or quote mismatches when `--fatal` was asked for, `2` the screen could
//! not have found anything (repository not found, or a corpus holding no citations and no spans). The distinction
//! between "checked and clean" and "did not check" is enforced here rather than left to a summary line, because a
//! `quote_spans=0` reading of "0 mismatches, all good" is exactly how this check once went green while matching
//! nothing.
//!
//! A finding outranks the skip. That ordering is load-bearing and was a defect in the first version of this
//! binary: `run-gates-sam.sh` reads exit 2 as "SKIPPED, NO citation was checked" and clears it, so if vacuity is
//! consulted first, a run that actually found an out-of-range citation alongside no quote spans is reported to the
//! caller as a harmless skip. Exit 1 also prints the shell's `check-citations: FAILED` line verbatim, on stderr,
//! because the runner's log is captured with `2>&1` and a reader greps that text.

use fibmalloc_sam_tools::citation::Repo;
use fibmalloc_sam_tools::quote;

use std::fs;
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "\
fib-quote-sam - check that backticked quotations appear where their citations point

  (no options)      screen the shell's default corpus: docs-sam/**.md and fibmalloc-core/src/**.rs
  DOC...            screen the named documents instead
  --show            print the cited line for every citation, for triaging a report
  --fatal           exit 1 when any quote mismatch is found (default: report and exit 0)
  --full            emit every verdict line, not just the summary
  -h, --help        this text

Exit: 0 clean or informational, 1 for out-of-range citations (and for quote mismatches with --fatal),
      2 when nothing could be screened.
";

/// The shell's preamble (`check-citations-sam.sh:105-106`), written to stderr.
///
/// It belongs on stderr because that is where the shell puts it, and the shell puts it there because a run is
/// expected to be captured with `> log 2>&1`: `run-gates-sam.sh:289` does exactly that. Moving a line between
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

fn main() -> ExitCode {
    let mut show = false;
    let mut fatal = false;
    let mut full = false;
    let mut docs: Vec<PathBuf> = Vec::new();
    for a in std::env::args().skip(1) {
        match a.as_str() {
            "-h" | "--help" => {
                print!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "--show" => show = true,
            "--fatal" => fatal = true,
            "--full" => full = true,
            other if other.starts_with('-') => {
                eprintln!("unknown option: {other}");
                eprint!("{USAGE}");
                return ExitCode::from(2);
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
    println!("{}", rep.summary());

    // Findings first, in the shell's order, and with the shell's exact wording: the caller merges the streams and
    // greps this text. Both lines can appear, as they can in the shell when out_of_range and FATAL_QUOTES are both
    // live, so neither arm returns early.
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
        return ExitCode::FAILURE;
    }
    // Only a run with nothing to report gets to be judged vacuous, and then exit 2 outranks a clean 0. Checked
    // after the findings, never before: see the module header.
    if let Some(why) = quote::is_vacuous(&rep) {
        eprintln!("fib-quote-sam: {why}");
        return ExitCode::from(2);
    }
    ExitCode::SUCCESS
}
