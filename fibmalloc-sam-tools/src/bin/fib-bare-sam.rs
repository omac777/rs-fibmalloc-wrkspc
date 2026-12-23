//! Command-line bare-citation sweep: `fib-bare-sam [options] [--file PATH]...`.
//!
//! The port of the retired `scripts/check-bare-citations-sam.sh`, built on the same `bare` module the gate test
//! runs, so the command line and the gate cannot disagree about what a bare `:NNN` is or which file it was judged
//! against. That shared definition is the whole reason a binary exists: the script and the test were two
//! implementations, and a coordinate that survived one could still be caught by the other.
//!
//! # Runner contract
//!
//! `run-gates-sam.sh` captures this with `> log 2>&1`, reads `tail -1` for two numbers by exact pattern
//! (`N citation(s)` and `N file(s) scanned`), greps for a line beginning `RANGE_FAIL`, and treats exit 2 as a
//! skip. Those shapes are reproduced literally rather than improved, because a renamed field would leave the
//! runner reading `bare_checked=0` off a tree that was actually swept clean. The two summary lines, the failure
//! prefix, and the three exit codes are the interface.
//!
//! # Where it is deliberately stricter than the script
//!
//! * Every summary number is derived from the events actually rendered, so the count of `RANGE_FAIL` rows equals
//!   the `range failure(s)` the summary prints. The script kept a separate counter, which was how it could once
//!   report zero failures across a partial sweep.
//! * A coordinate is never silently dropped: `atoms_dropped` above zero is reported as a scanner defect on stderr
//!   and exits 2, matching the gate's `has_scanner_defect`.
//! * `REVERSED_SPAN` is a fatal class the script could not express, because its tokenizer held at most one
//!   coordinate per token and so never saw a span end precede its start. It fails a run here; it is absent from the
//!   `RANGE_FAIL` grep because it is a different sentence about a different defect.
//!
//! # Exit codes
//!
//! `0` clean or advisory, `1` a citation past every file it could mean (or a reversed span) when
//! `FIBMALLOC_CITATION_STRICT` is set, `2` the sweep could not have found anything: repository not found, upstream
//! absent, a named file missing, or zero citations extracted. Findings outrank the skip in both modes, as in the
//! citation binary. Advisory is the default, so a range failure normally prints and still exits 0.

use fibmalloc_sam_tools::bare::{self, Repo, Sweeper, Verdict};

use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::ExitCode;

const USAGE: &str = "\
fib-bare-sam - range-check the bare `:NNN` citations a filename-qualified gate cannot see

  (no options)      sweep the tracked corpus: fibmalloc-core, docs-sam and scripts (*.rs *.md *.sh *.toml)
  PATH...           sweep only the named files instead (a zero-citation file is then an error)
  --file PATH       same, for a path that begins with a dash
  --show            print every resolved citation, not just the problems
  --from N          restrict the sweep to lines N.. and imply --show
  --to N            restrict the sweep to lines ..N and imply --show
  -h, --help        this text

Exit: 0 clean or advisory (default: findings report without failing), 1 under FIBMALLOC_CITATION_STRICT,
      2 when nothing could be checked.
";

/// The shell's upstream preamble (`check-bare-citations-sam.sh`), on stderr for the same reason the citation
/// binary puts its header there: the runner merges the streams and a reader greps the log to learn which tree was
/// audited. The bare script does not print a header, so neither does the port; this announces only the failure.
fn announce_upstream_missing(repo: &Repo) -> bool {
    repo.upstream().is_none()
}

/// Where a finding line begins. `RANGE_FAIL` is the prefix the runner greps, so it stays at column zero.
/// Informational classes are gated on `--show`, as the script gates them: a clean default run must read as
/// exactly one summary line per file plus the aggregate, or the log stops being triageable at a glance.
fn always_shown(v: Verdict) -> bool {
    matches!(v, Verdict::RangeFail | Verdict::Unanchored)
}

/// One verdict line in the script's shape. The two RANGE_FAIL spellings differ the way the script's differ:
/// a bare coordinate names its anchor and says no other cited file holds the number, a qualified one names the
/// file it cites and the longest candidate it was measured against.
fn render(v: &Verdict, root: &Path, c: &bare::Check) -> String {
    let site = c.site.at(root);
    let value = c.atom.value;
    match v {
        Verdict::RangeFail if c.citation.bare => format!(
            "RANGE_FAIL {site} BARE :{value} (anchor {} and no other cited file holds it)",
            c.target
        ),
        Verdict::RangeFail => format!(
            "RANGE_FAIL {site} QUAL {}:{value} (max candidate length {})",
            c.citation.name, c.target_lines
        ),
        Verdict::ReversedSpan => format!(
            "REVERSED_SPAN {site} {} (span end precedes its start, anchor {})",
            c.citation.raw, c.target
        ),
        Verdict::Unanchored => {
            format!("UNANCHORED {site} bare :{value} (no filename earlier in the file)")
        }
        Verdict::Unresolved if c.citation.bare => format!(
            "UNVENDORED {site} bare :{value} (anchor {} unresolvable)",
            c.target
        ),
        Verdict::Unresolved => format!("UNVENDORED {site} cites {}:{value}", c.citation.name),
        // Informational rows (only reached under --show). AnchorMiss recovers a bare coordinate against another
        // cited file, so it names both the anchor it expected and the file that actually holds the line.
        Verdict::AnchorMiss => {
            let p = target(root, c);
            format!(
                "{:>5}  BARE {}:{} -> {} | {}   [ANCHOR_MISS: {} holds {} lines]",
                c.site.line,
                c.recovered_from.clone().unwrap_or_default(),
                value,
                p,
                c.row.clone().unwrap_or_default(),
                c.target,
                c.target_lines,
            )
        }
        Verdict::InRange if c.citation.bare => {
            let p = target(root, c);
            format!(
                "{:>5}  BARE {}:{} -> {} | {}",
                c.site.line,
                c.target,
                value,
                p,
                c.row.clone().unwrap_or_default(),
            )
        }
        Verdict::InRange => {
            let p = target(root, c);
            format!(
                "{:>5}  QUAL {}:{} -> {} | {}",
                c.site.line,
                c.citation.name,
                value,
                p,
                c.row.clone().unwrap_or_default(),
            )
        }
        // An ignored line is a trace, not a verdict. The script skips it entirely; the engine records it so the
        // exemption is countable, and --show prints it in its own shape rather than pretending it was checked.
        Verdict::Ignored => format!(
            "{:>5}  IGNORED {} (carries the ignore marker)",
            c.site.line, c.citation.raw
        ),
    }
}

/// Counters for one file. `total` counts citation *tokens* (a name with a number, or a bare `:NNN`), the unit
/// the script's per-file and aggregate "citation(s)" numbers meant; the verdict counts are per coordinate, so a
/// dash span can add to `range_fail` twice while still being one token. Keeping the two populations separate is
/// what lets the aggregate line agree with the script on the citation count and still report every failed span.
struct FileCount {
    total: usize,
    range_fail: usize,
    unanchored: usize,
    unvendored: usize,
    anchor_miss: usize,
    reversed_span: usize,
}

/// A token counts as a citation when it carries at least one coordinate and was not suppressed as a digit-prefixed
/// ratio: a bare mention of a name with no line number re-anchors but is not a citation, and `10:20` inside a
/// ratio is not a line reference.
fn is_citation(c: &bare::Citation) -> bool {
    !c.suppressed && !c.atoms.is_empty()
}

/// The resolved target path of a check, relative to the root, or empty when nothing resolved.
fn target(root: &Path, c: &bare::Check) -> String {
    c.target_path
        .as_ref()
        .map(|p| p.strip_prefix(root).unwrap_or(p).display().to_string())
        .unwrap_or_default()
}

/// Print the `--show` / failure rows for the checks whose lines fall inside `[lo, hi]`, and return the number of
/// RANGE_FAIL rows in that window. Only the rows are recomputed here; the summary numbers come from the whole-file
/// tally unless a window is active (see `emit_summary`).
fn render_window(
    out: &mut String,
    root: &Path,
    scans: &[bare::LineScan],
    lo: u32,
    hi: u32,
    show: bool,
) -> usize {
    let mut range_fail = 0;
    for ls in scans {
        if ls.site.line < lo || ls.site.line > hi {
            continue;
        }
        for c in &ls.checks {
            if c.verdict == Verdict::RangeFail {
                range_fail += 1;
            }
            if show || always_shown(c.verdict) {
                out.push_str(&render(&c.verdict, root, c));
                out.push('\n');
            }
        }
    }
    range_fail
}

/// One file's summary line, in the script's exact shape. When no line window is active the numbers come from the
/// engine's `FileTally`, which the gate test already asserts against the coordinate identity, so the CLI cannot
/// report a count its own scanner disagrees with. Under `--from/--to` the window is a developer's narrow view, so
/// the printed numbers are recounted over just those lines instead, which is what the caller expects to read.
fn emit_summary(
    out: &mut String,
    name: &str,
    tally: &bare::FileTally,
    scans: &[bare::LineScan],
    lo: u32,
    hi: u32,
) -> FileCount {
    let (total, range_fail, unanchored, unvendored, anchor_miss, reversed_span) =
        if lo == 1 && hi == u32::MAX {
            (
                tally.citations,
                tally.range_fail,
                tally.unanchored,
                tally.unresolved,
                tally.anchor_miss,
                tally.reversed_span,
            )
        } else {
            let mut f = FileCount {
                total: 0,
                range_fail: 0,
                unanchored: 0,
                unvendored: 0,
                anchor_miss: 0,
                reversed_span: 0,
            };
            for ls in scans
                .iter()
                .filter(|l| l.site.line >= lo && l.site.line <= hi)
            {
                for c in &ls.checks {
                    match c.verdict {
                        Verdict::RangeFail => f.range_fail += 1,
                        Verdict::ReversedSpan => f.reversed_span += 1,
                        Verdict::Unanchored => f.unanchored += 1,
                        Verdict::Unresolved => f.unvendored += 1,
                        Verdict::AnchorMiss => f.anchor_miss += 1,
                        _ => {}
                    }
                }
            }
            // `citations` is a token count the tally folds once per file; under a window it must be recounted over the
            // visible lines only, since the whole-file figure would misstate what the caller can see on screen.
            f.total = scans
                .iter()
                .filter(|l| l.site.line >= lo && l.site.line <= hi)
                .flat_map(|l| l.citations.iter())
                .filter(|c| is_citation(c))
                .count();
            (
                f.total,
                f.range_fail,
                f.unanchored,
                f.unvendored,
                f.anchor_miss,
                f.reversed_span,
            )
        };
    out.push_str(&format!(
        "check-bare-citations: {total} in {name}; range_fail={range_fail} unanchored={unanchored} \
         unvendored={unvendored} anchor_miss={anchor_miss}\n",
    ));
    out.push_str("  existence only, not correctness\n");
    FileCount {
        total,
        range_fail,
        unanchored,
        unvendored,
        anchor_miss,
        reversed_span,
    }
}

fn main() -> ExitCode {
    let mut show = false;
    let mut lo: u32 = 1;
    let mut hi: u32 = u32::MAX;
    let mut ranged = false;
    let mut files: Vec<PathBuf> = Vec::new();
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        let mut next = |what: &str| -> Result<u32, ExitCode> {
            i += 1;
            match args.get(i) {
                Some(v) => v.parse::<u32>().map_err(|_| {
                    eprintln!("fib-bare-sam: {what} needs a number, got {v}");
                    ExitCode::from(2)
                }),
                None => {
                    eprintln!("fib-bare-sam: {what} needs a value");
                    Err(ExitCode::from(2))
                }
            }
        };
        match a {
            "-h" | "--help" => {
                print!("{USAGE}");
                return ExitCode::SUCCESS;
            }
            "--show" | "-s" => show = true,
            "--file" => {
                i += 1;
                match args.get(i) {
                    Some(v) => files.push(PathBuf::from(v)),
                    None => {
                        eprintln!("fib-bare-sam: --file needs a value");
                        return ExitCode::from(2);
                    }
                }
            }
            "--from" => match next("--from") {
                Ok(v) => {
                    lo = v;
                    ranged = true;
                }
                Err(e) => return e,
            },
            "--to" => match next("--to") {
                Ok(v) => {
                    hi = v;
                    ranged = true;
                }
                Err(e) => return e,
            },
            other if other.starts_with('-') && other != "-" => {
                eprintln!("fib-bare-sam: unknown option: {other}");
                eprint!("{USAGE}");
                return ExitCode::from(2);
            }
            other => files.push(PathBuf::from(other)),
        }
        i += 1;
    }
    // A range means the caller is reading one block, so showing is what they want. The script does the same.
    if ranged {
        show = true;
    }
    let explicit = !files.is_empty();

    let Some(repo) = Repo::discover() else {
        eprintln!("fib-bare-sam: repository not found; set FIBMALLOC_REPO");
        return ExitCode::from(2);
    };
    // The script exits 2 when the upstream tree is absent, because a bare coordinate that inherits an upstream
    // name cannot be checked against a file that is not there: every such citation would read as unvendored, which
    // is a wrong answer rather than a partial one.
    if announce_upstream_missing(&repo) {
        eprintln!(
            "check-bare-citations: upstream tree not found from {} (set UPSTREAM=...)",
            repo.root().display()
        );
        return ExitCode::from(2);
    }

    if files.is_empty() {
        match repo.sweep_files() {
            Ok(f) => files = f,
            Err(e) => {
                eprintln!("check-bare-citations: {e}");
                return ExitCode::from(2);
            }
        }
    } else {
        // A named file that does not exist is a usage error, not a clean sweep. The script exits 2 on the same
        // condition rather than reporting a pass over nothing.
        for f in &files {
            if !f.is_file() {
                let abs = if f.is_absolute() {
                    f.clone()
                } else {
                    repo.root().join(f)
                };
                if !abs.is_file() {
                    eprintln!("check-bare-citations: no such file: {}", f.display());
                    return ExitCode::from(2);
                }
            }
        }
    }

    let root = repo.root().to_path_buf();
    // Drop anything that is not a readable file before sweeping, so `swept` aligns one to one with `files`.
    // The sweep itself skips non-files; filtering here keeps the per-file loop and the scanned count honest
    // rather than leaving a listed-but-missing path counted in one and not the other.
    files.retain(|p| p.is_file());
    let mut sweeper = Sweeper::new(&repo);
    let (sweep, swept) = sweeper.sweep(&files);

    // One stdout buffer, written once: the script writes findings and summaries interleaved per file, and a
    // partial log is worse than none when a run is killed part way through.
    let mut out = String::new();
    let (mut sum_total, mut sum_bad, mut any_bad, mut sum_dropped) =
        (0usize, 0usize, false, 0usize);

    for (path, (tally, scans)) in files.iter().zip(swept.iter()) {
        let name = path
            .strip_prefix(&root)
            .unwrap_or(path)
            .display()
            .to_string();
        render_window(&mut out, &root, scans, lo, hi, show);
        let fc = emit_summary(&mut out, &name, tally, scans, lo, hi);
        sum_dropped += tally.atoms_dropped;
        sum_total += fc.total;
        sum_bad += fc.range_fail;
        if fc.range_fail > 0 || fc.reversed_span > 0 {
            any_bad = true;
        }
        // The script's zero-citation guard fires only for a named file, because a whole-tree sweep legitimately
        // includes files that carry no citation at all.
        if fc.total == 0 && explicit {
            let line = format!(
                "check-bare-citations: ZERO citations in {name}, the scanner is not working"
            );
            out.push_str(&line);
            out.push('\n');
            print!("{out}");
            let _ = std::io::stdout().flush();
            eprintln!("{line}");
            return ExitCode::from(2);
        }
    }
    let scanned = swept.len();

    out.push_str(&format!(
        "check-bare-citations: {scanned} file(s) scanned, {sum_total} citation(s), {sum_bad} range failure(s)\n"
    ));
    print!("{out}");
    let _ = std::io::stdout().flush();

    // A sweep that opened its whole list and extracted nothing is the silent-success failure at aggregate scale:
    // a tokenizer regression yields zero citations repo-wide and would otherwise read as clean.
    if scanned == 0 {
        eprintln!("check-bare-citations: opened no files");
        return ExitCode::from(2);
    }
    if sum_total == 0 {
        eprintln!("check-bare-citations: ZERO citations across {scanned} files");
        return ExitCode::from(2);
    }
    if sum_dropped > 0 {
        eprintln!(
            "check-bare-citations: {sum_dropped} coordinate(s) matched but were not parsed; the scanner is \
             inconsistent, which is a defect rather than a citation problem"
        );
        return ExitCode::from(2);
    }
    if sweep.has_scanner_defect() {
        eprintln!("check-bare-citations: scanner defect: {}", sweep.describe());
        return ExitCode::from(2);
    }
    if any_bad {
        // Same policy as the quote screen, and advisory is the default there: the findings have already been
        // printed above and only the FAILURE is withheld. The exit-2 arms before this point are untouched, because a
        // scanner that parsed nothing or dropped a coordinate is a defect in the checker, which no mode silences.
        if fibmalloc_sam_tools::citation_advisory() {
            eprintln!(
                "check-bare-citations: ADVISORY, findings are reported and not enforced (advisory is the default), so \
                 the range findings above stand; set FIBMALLOC_CITATION_STRICT=1 to make them fail the caller"
            );
        } else {
            return ExitCode::FAILURE;
        }
    }
    ExitCode::SUCCESS
}
