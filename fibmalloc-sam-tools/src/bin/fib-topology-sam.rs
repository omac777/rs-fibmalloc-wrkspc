//! Command-line topology footprint gate: `fib-topology-sam [path-to-rlib]`.
//!
//! The port of the retired `scripts/check-topology-footprint-sam.sh`, built on the same `topology` module the
//! gate test runs, so the command line and the gate cannot disagree about which tables are pinned, how large each
//! must be, or how a mangled `.rodata` name maps to a table. That shared definition is the reason a binary
//! exists at all: the script kept its own `WANT` map and its own `grep`/`awk` reading of `llvm-objdump` text, and
//! a change on one side did not reach the other.
//!
//! # Runner contract
//!
//! `run-gates-sam.sh` runs this as `BIN [log redirection]` and branches on the exit code alone: zero means the
//! footprint is clean, nonzero means a violation. Unlike the bare and citation stages it parses no summary line
//! and greps for no failure prefix, so the output is free to be the full table. It reproduces the script's column
//! layout anyway, because a recorded run should read line for line against a new one and against the gate test.
//!
//! # Where it is stricter than the script
//!
//! * It scans **every** object member of the archive, not one. The script extracted the rlib and then looked only
//!   at the first `*-cgu.0.rcgu.o`; because the four tables are in this build emitted into the *other* codegen
//!   unit, the script saw none of them and reported a false footprint failure. A per-object scan of a whole
//!   archive is the only correct reading: a table duplicated across codegen units (the `const` behaviour the
//!   `static` choice avoids) can only be found by looking in all of them, so scanning one both misses tables that
//!   are present and misses a duplication that is not.
//! * No external tool. The script shelled out to `ar` and `llvm-objdump` and took field 3 of a section-header line;
//!   a binutils column change turns a measurement into a silent pass. This reads the archive framing and the ELF
//!   section header table in place, so the numbers come from the file structure.
//! * A scan that found nothing is an error, never a success. The engine's `is_vacuous` is checked here, so a
//!   mis-parsed archive reports "the scan proved nothing" instead of "zero copies, looks fine".
//!
//! # Exit codes
//!
//! `0` every pinned table emitted once at the expected size; `1` a violation: a table missing, duplicated, or the
//! wrong size; `2` the gate could not run: no workspace root, no readable rlib, or a scan that proved nothing.
//! "Did not check" is kept distinct from "checked and clean" for the same reason the citation binary does: a
//! footprint gate that reports success having read nothing is worthless.

use fibmalloc_sam_tools::topology::{self, Expect, Report};

use std::io::Write;
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str = "\
fib-topology-sam - prove the topology tables are emitted once, at the expected size

  (no options)    scan the workspace's built rlib (release preferred, debug accepted)
  PATH            scan a named rlib instead; a missing PATH is an error, not a fallback
  --rlib PATH     same, for a path that begins with a dash
  -h, --help      this text

The four pinned tables and their byte sizes are fixed in the engine (default_expects), each derived from a
repr(C) structure the gate test independently cross-checks with size_of. A changed size fails this gate rather
than silently moving the number.

Exit: 0 clean, 1 for a missing/duplicated/mis-sized table, 2 when nothing could be checked.
";

/// The verdict column for one table, spelled the way the retired script's table read: a single word at the end of
/// the row. `describe` already renders these; this only folds them into the one-line summary.
fn summarise(report: &Report, expects: &[Expect]) -> String {
    let mut problems: Vec<String> = Vec::new();
    for name in report.missing() {
        problems.push(format!("{name} MISSING"));
    }
    for (name, n) in report.duplicated() {
        problems.push(format!("{name} DUPLICATED x{n}"));
    }
    for (name, got, want) in report.mismatched(expects) {
        problems.push(format!("{name} SIZE {got}!={want}"));
    }
    let tables = expects.len();
    if problems.is_empty() {
        format!("topology-footprint: {tables}/{tables} tables emitted once at expected size; ok")
    } else {
        format!(
            "topology-footprint: {tables} tables, {} problem(s): {}",
            problems.len(),
            problems.join(", ")
        )
    }
}

/// Decide the exit code from the report, keeping "nothing checked" separate from "checked and clean" and from an
/// actual footprint violation. Returns the printed severity too so main can pick the stream.
fn verdict(report: &Report, expects: &[Expect]) -> (ExitCode, bool) {
    if report.is_vacuous() {
        // The scanner opened the archive but read no objects or found no tables at all. That is a tool defect, not
        // a footprint verdict: it must not be a clean exit, and it is reported as could-not-run (2) rather than as
        // a violation (1) so a reader does not hunt for a code change that a mis-parse would also produce.
        return (ExitCode::from(2), false);
    }
    if report.is_clean(expects) {
        return (ExitCode::SUCCESS, true);
    }
    (ExitCode::FAILURE, false)
}

fn main() -> ExitCode {
    let mut explicit: Option<PathBuf> = None;
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "-h" | "--help" => {
                print!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "--rlib" => {
                i += 1;
                match args.get(i) {
                    Some(v) => explicit = Some(PathBuf::from(v)),
                    None => {
                        eprintln!("fib-topology-sam: --rlib needs a path");
                        return ExitCode::from(2);
                    }
                }
            }
            other if other.starts_with('-') && other != "-" => {
                eprintln!("fib-topology-sam: unknown option: {other}");
                eprint!("{USAGE}");
                return ExitCode::from(2);
            }
            other => {
                if explicit.is_some() {
                    eprintln!("fib-topology-sam: a second artefact path was given: {other}");
                    return ExitCode::from(2);
                }
                explicit = Some(PathBuf::from(other));
            }
        }
        i += 1;
    }

    let expects = topology::default_expects();
    // Resolve the artefact and scan in one step, through the same entry point the gate test uses, so the command
    // line cannot pass on a path it picked itself while the real resolution is broken. A named-but-missing rlib is
    // an error (default_rlib refuses to fall back) and surfaces here as exit 2.
    let report = match topology::scan_default_rlib(explicit.as_deref(), &expects) {
        Ok(r) => r,
        Err(e) => {
            eprintln!("fib-topology-sam: {e}");
            return ExitCode::from(2);
        }
    };

    let table = report.describe(&expects);
    let summary = summarise(&report, &expects);
    // One stdout buffer, written once, so a run killed part way leaves a log that is either complete or absent
    // rather than a table with no summary under it.
    let mut out = String::new();
    out.push_str(&table);
    out.push('\n');
    out.push_str(&summary);
    out.push('\n');

    let (code, clean) = verdict(&report, &expects);
    print!("{out}");
    let _ = std::io::stdout().flush();

    if clean {
        return ExitCode::SUCCESS;
    }
    // A violation or a vacuous scan: echo the reason on stderr too, because the runner redirects 2>&1 into a log
    // that a reader greps, and a failing stage should name its failure at the point of exit, not only in a table
    // they have to scroll up to find.
    if report.is_vacuous() {
        eprintln!("fib-topology-sam: {summary} (the scan proved nothing, so this is not a pass)");
    } else {
        eprintln!("fib-topology-sam: {summary}");
    }
    code
}
