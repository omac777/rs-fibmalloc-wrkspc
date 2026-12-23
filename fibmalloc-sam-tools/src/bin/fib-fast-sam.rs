//! `fib-fast-sam`: one command for the inner edit/build/test loop.
//!
//! Written because the project's full gate runner is a several-minute affair and the user asked, on
//! 23 Dec 2026, to "make it go faster, make it iterate faster". This is not a gate and it enforces
//! nothing: it compiles and runs the narrowest slice of tests that answers "did my change work", and it
//! reports the per-binary tallies so a cached no-run cannot be mistaken for a pass.
//!
//! Why a binary rather than a shell function or another script: the repo rule is that gate and harness
//! logic lives in this crate so it can be tested and so it parses instead of munging text. A new file
//! under `src/bin` needs no manifest edit and no `lib.rs` declaration, which keeps the blast radius zero.
//!
//! ```text
//! cargo run -q -p fibmalloc-sam-tools --bin fib-fast-sam --                 # everything, parallel
//! cargo run -q -p fibmalloc-sam-tools --bin fib-fast-sam -- --lib           # library unit tests only
//! cargo run -q -p fibmalloc-sam-tools --bin fib-fast-sam -- alloc_ free_    # named test families
//! cargo run -q -p fibmalloc-sam-tools --bin fib-fast-sam -- --check         # compile only
//! FIBMALLOC_CITATION_STRICT=1 cargo run -q -p fibmalloc-sam-tools --bin fib-fast-sam -- --strict
//! ```
//!
//! Citations never appear in this path on purpose. `citation_advisory()` in the library already makes a
//! citation assertion print instead of fail, so a fast run cannot be blocked by documentation drift; the
//! `--strict` flag exists only to let a traceability lane reproduce the enforced behaviour deliberately.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// Which crate the run targets, and therefore where cargo is invoked from.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Tree {
    /// The library submodule, which is the canonical `fibmalloc-core` home.
    Library,
    /// The tooling crate in the workspace root.
    Tools,
}

impl Tree {
    fn label(self) -> &'static str {
        match self {
            Tree::Library => "rs-fibmalloc (fibmalloc-core)",
            Tree::Tools => "workspace (fibmalloc-sam-tools)",
        }
    }

    fn manifest_dir(self) -> &'static str {
        match self {
            Tree::Library => "rs-fibmalloc",
            Tree::Tools => ".",
        }
    }
}

/// A single `cargo` invocation and the tallies scraped out of its output.
struct Run {
    tree: Tree,
    /// True for a `cargo check`, which emits no libtest summary at all. Without this flag the absence of
    /// a `test result:` line would be read as a build failure on every green check, which is the false red
    /// this field exists to prevent.
    check_only: bool,
    /// `None` when cargo could not be started at all.
    status: Option<i32>,
    passed: usize,
    failed: usize,
    ignored: usize,
    /// `test result:` lines seen. More than one means more than one test binary actually ran, which is
    /// the difference between a measured pass and a filter that matched nothing.
    results: usize,
    failures: Vec<String>,
}

impl Run {
    fn desc(&self) -> &'static str {
        match self.tree {
            Tree::Library => "fibmalloc-core",
            Tree::Tools => "fibmalloc-sam-tools",
        }
    }
}

/// Parse libtest's own summary lines rather than guessing from exit status.
///
/// `test result: ok. 45 passed; 0 failed; 1 ignored;` is the contract, and the field names are stable
/// across libtest versions. Only the summary lines are counted so that a test whose *name* contains
/// `test result:` cannot forge a tally, which is the same reason the citation screens anchor on the
/// summary rather than scanning the whole log.
fn scrape(text: &str) -> (usize, usize, usize, usize, Vec<String>) {
    let (mut passed, mut failed, mut ignored, mut results) = (0usize, 0usize, 0usize, 0usize);
    let mut failures = Vec::new();
    for line in text.lines() {
        let Some(rest) = line.strip_prefix("test result:") else {
            continue;
        };
        results += 1;
        for field in rest.split(';') {
            // The first field carries the verdict too: `ok. 45 passed`. So scan adjacent word pairs
            // instead of assuming a field is exactly `<count> <unit>`.
            let words: Vec<&str> = field.split_whitespace().collect();
            for pair in words.windows(2) {
                let Ok(n) = pair[0].parse::<usize>() else {
                    continue;
                };
                match pair[1] {
                    "passed" => passed += n,
                    "failed" => failed += n,
                    "ignored" => ignored += n,
                    _ => {}
                }
            }
        }
        // A summary line that is not `ok` means this binary had failures worth naming.
        if !rest.contains("ok.") {
            failures.push(line.trim().to_string());
        }
    }
    (passed, failed, ignored, results, failures)
}

/// Collect the names libtest reported as failures, for the short recap.
///
/// The recap block is `failures:` followed by names each on their own indented line, and it is closed by
/// the `test result:` summary. Names are matched on that exact shape (indent, no interior whitespace)
/// rather than on a fixed line count, so a block that grows does not truncate the list and the earlier
/// `---- name stdout ----` detail headers are not mistaken for names.
fn failure_names(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut inside = false;
    for line in text.lines() {
        if line.trim_end() == "failures:" {
            inside = true;
            continue;
        }
        if !inside {
            continue;
        }
        if line.starts_with("test result:") {
            inside = false;
            continue;
        }
        // A let-chain rather than a nested `if`, because clippy's `collapsible_if` rejects the nesting and
        // the project is on edition 2024 where chains are stable.
        if let Some(name) = line.strip_prefix("    ")
            && !name.is_empty()
            && !name.contains(char::is_whitespace)
            && !name.starts_with('-')
        {
            out.push(name.to_string());
        }
    }
    out
}

/// Where the repo root is, so the tool can be run from a subdirectory.
fn workspace_root(start: &Path) -> PathBuf {
    // `rs-fibmalloc` is a submodule of the workspace, and the tool lives inside it, so the marker we need
    // is a sibling crate directory rather than a `.git` file (which is a directory in the workspace and a
    // file in a worktree, i.e. exactly the kind of inconsistency not to branch on).
    let mut dir = Some(start);
    while let Some(d) = dir {
        if d.join("fibmalloc-sam-tools").is_dir() && d.join("rs-fibmalloc").is_dir() {
            return d.to_path_buf();
        }
        dir = d.parent();
    }
    PathBuf::from(".")
}

fn cargo_run(
    root: &Path,
    tree: Tree,
    args: &[String],
    strict: bool,
    check_only: bool,
) -> Option<Run> {
    let mut cmd = Command::new("cargo");
    cmd.args(args)
        .current_dir(root.join(tree.manifest_dir()))
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    if strict {
        cmd.env("FIBMALLOC_CITATION_STRICT", "1");
    } else {
        // Never inherit a lane's stray strictness: a fast loop must not be blocked by a doc assertion.
        cmd.env_remove("FIBMALLOC_CITATION_STRICT");
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("cannot spawn cargo for {}: {e}", tree.label());
            return None;
        }
    };
    let mut buf = String::new();
    if let Some(mut out) = child.stdout.take() {
        let _ = out.read_to_string(&mut buf);
    }
    let mut err = String::new();
    if let Some(mut e) = child.stderr.take() {
        let _ = e.read_to_string(&mut err);
    }
    let status = child.wait().ok().and_then(|s| s.code());
    // cargo writes compile diagnostics to stderr and libtest results to stdout; scrape both so a build
    // failure is visible even though it produces no `test result:` line at all.
    let text = format!("{buf}{err}");
    let (passed, failed, ignored, results, mut failures) = scrape(&text);
    failures.extend(failure_names(&text));
    Some(Run {
        tree,
        check_only,
        status,
        passed,
        failed,
        ignored,
        results,
        failures,
    })
}

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut check_only = false;
    let mut lib_only = false;
    let mut core_only = false;
    let mut tools_only = false;
    let mut strict = false;
    let mut release = false;
    let mut filters: Vec<String> = Vec::new();
    for a in &argv {
        match a.as_str() {
            "--check" => check_only = true,
            "--lib" => lib_only = true,
            "--core" => core_only = true,
            "--tools" => tools_only = true,
            "--strict" => strict = true,
            "--release" => release = true,
            "-h" | "--help" => {
                println!(
                    "fib-fast-sam: inner-loop build/test, no gates, citations cannot block\n\
                     \n  --check    cargo check only, no test run\n  \
                     --lib      add --lib to the library run (unit tests only)\n  \
                     --core     library crate only\n  \
                     --tools    tools crate only\n  \
                     --release  test the release profile\n  \
                     --strict   re-enforce citation assertions (default: advisory)\n  \
                     WORD       libtest name filter, repeatable (ORs within one binary)"
                );
                return;
            }
            _ if a.starts_with('-') => {
                eprintln!("unknown option {a} (try --help); ignoring");
            }
            _ => filters.push(a.clone()),
        }
    }

    let start = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    let root = workspace_root(&start);
    if !root.join("fibmalloc-sam-tools").is_dir() {
        eprintln!(
            "cannot find the workspace root above {}: expected a fibmalloc-sam-tools directory",
            start.display()
        );
        std::process::exit(2);
    }

    let jobs = std::env::var("FIBMALLOC_FAST_JOBS")
        .ok()
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| "4".to_string());

    // Both trees get `--all-targets` in the full gate; here the default is a plain test run, because
    // building every target (benches, examples, every integration binary) is most of the wall clock and
    // a filter rarely needs all of it. `--offline` and `-j` are shared; `--no-fail-fast` is added only on
    // the test path because `cargo check` does not accept it and would exit on an unknown flag.
    let mut base: Vec<String> = vec![
        // Offline by default: this box is I/O starved and the lockfile is committed, so a network probe on
        // every iteration is pure latency, and it never changes what gets compiled.
        "--offline".to_string(),
    ];
    if release {
        base.push("--release".into());
    }
    base.push(format!("-j{jobs}"));

    let want_core = !tools_only;
    let want_tools = !core_only;
    let mut runs: Vec<Run> = Vec::new();

    if check_only {
        for tree in [Tree::Library, Tree::Tools] {
            if (tree == Tree::Library && !want_core) || (tree == Tree::Tools && !want_tools) {
                continue;
            }
            let mut args = base.clone();
            args.insert(0, "check".into());
            args.push("--all-targets".into());
            println!("$ cargo {} ({})", args.join(" "), tree.label());
            if let Some(r) = cargo_run(&root, tree, &args, strict, true) {
                runs.push(r);
            }
        }
    } else {
        for tree in [Tree::Library, Tree::Tools] {
            if (tree == Tree::Library && !want_core) || (tree == Tree::Tools && !want_tools) {
                continue;
            }
            let mut args = base.clone();
            args.insert(0, "test".into());
            args.push("--no-fail-fast".into());
            if lib_only {
                args.push("--lib".into());
            }
            if !filters.is_empty() {
                args.push("--".into());
                args.extend(filters.iter().cloned());
            }
            println!("$ cargo {} ({})", args.join(" "), tree.label());
            if let Some(r) = cargo_run(&root, tree, &args, strict, false) {
                runs.push(r);
            }
        }
    }

    let mut total_fail = 0usize;
    let mut total_pass = 0usize;
    let mut binaries = 0usize;
    let mut build_errors = false;
    for r in &runs {
        binaries += r.results;
        total_pass += r.passed;
        total_fail += r.failed;
        let verdict = match r.status {
            Some(0) if r.failed == 0 && r.check_only => "ok (compile only)",
            Some(0) if r.failed == 0 => "ok",
            Some(0) => "FAILED",
            Some(_) => "nonzero exit",
            None => "did not run",
        };
        println!(
            "  {:<22} {} passed={} failed={} ignored={} binaries={}  {}",
            r.desc(),
            if r.check_only { "check" } else { "test " },
            r.passed,
            r.failed,
            r.ignored,
            r.results,
            verdict
        );
        for f in r.failures.iter().take(12) {
            println!("      {f}");
        }
        // A test run that produced no summary line never reached a test binary, so `failed=0` is not a
        // pass: report it as the build or filter problem it is. A check run is exempt, because it emits no
        // summary by design and its verdict is the exit status alone.
        if r.results == 0 && !r.check_only {
            build_errors = true;
            println!("      no test result line: build or filter problem, NOT a pass");
        }
    }
    if strict {
        println!("note: citation assertions were ENFORCED (--strict).");
    }
    if build_errors {
        println!(
            "FAST lane: {} passed, {} failed, but a run produced no test binary; see above.",
            total_pass, total_fail
        );
        std::process::exit(1);
    }
    println!(
        "FAST lane: passed={} failed={} across {} test binaries.",
        total_pass, total_fail, binaries
    );
    if total_fail > 0 {
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::{failure_names, scrape};

    /// The whole point of the tool is a tally that can be trusted, so the parser that produces it is
    /// tested against libtest's real summary shape rather than against a convenient imitation: the first
    /// field carries the verdict and the count together (`ok. 45 passed`), which is exactly the case a
    /// naive `<count> <unit>` split gets wrong by reporting zero passed and still calling it a pass.
    #[test]
    fn scrape_counts_across_the_verdict_prefix_sam() {
        let text = [
            "running 45 tests",
            "test result: ok. 45 passed; 0 failed; 1 ignored; 0 measured; 410 filtered out; finished in 0.30s",
            "running 2 tests",
            "test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s",
        ]
        .join("\n");
        let (passed, failed, ignored, results, failures) = scrape(&text);
        assert_eq!((passed, failed, ignored, results), (47, 0, 1, 2));
        assert!(
            failures.is_empty(),
            "an ok summary names no failure: {failures:?}"
        );
    }

    /// A `FAILED` summary must be reported as a failure even when the exit status is swallowed by a
    /// wrapper, and the name recap block must not be read as extra tallies.
    ///
    /// The fixture is joined from a vector rather than one escaped literal: a `\` string continuation eats
    /// the leading whitespace of the next source line, which silently removes the four-space indent this
    /// test exists to check. That is exactly the trap the recap parser is meant to survive.
    #[test]
    fn scrape_flags_failed_binaries_and_recap_is_names_only_sam() {
        let text = [
            "failures:",
            "",
            "---- resize_grow_by_one_sam stdout ----",
            "",
            "panic at arena.rs:7201",
            "",
            "failures:",
            "    resize_grow_by_one_sam",
            "    another_gate_sam",
            "",
            "test result: FAILED. 44 passed; 1 failed; 1 ignored; 0 measured; 0 filtered out; finished in 9.00s",
        ]
        .join("\n");
        let (passed, failed, ignored, results, sum_failures) = scrape(&text);
        assert_eq!((passed, failed, ignored, results), (44, 1, 1, 1));
        assert!(
            !sum_failures.is_empty(),
            "a FAILED summary must itself be surfaced"
        );
        assert_eq!(
            failure_names(&text),
            vec!["resize_grow_by_one_sam", "another_gate_sam"],
            "the recap names only, not the detail headers and not the panic text"
        );
    }

    /// A build failure emits no summary line. Reporting that as `failed=0` would be the false green this
    /// tool exists to avoid, so zero binaries is the signal, not the count.
    #[test]
    fn scrape_reports_no_binaries_on_a_build_failure_sam() {
        let text = [
            "error[E0308]: mismatched types",
            "  --> src/register.rs:10:5", // citation-check:ignore - illustrative build-error path, not a citation
        ]
        .join("\n");
        let (passed, failed, ignored, results, _) = scrape(&text);
        assert_eq!((passed, failed, ignored, results), (0, 0, 0, 0));
        assert!(failure_names(&text).is_empty());
    }
}
