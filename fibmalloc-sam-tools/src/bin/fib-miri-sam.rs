//! Miri battery driver: the `Runner::program` target for a mutation round whose oracle is the
//! interpreter rather than a hardware run.
//!
//! # Why a program and not arguments
//!
//! `Runner::args` builds argv starting with the literal `"test"` (`mutate.rs:1486`-`:1497`), so no
//! value of `Runner::extra` can put `miri` between `cargo` and `test`. `Runner::run` also spawns
//! without touching the environment, and a Miri build needs two variables that are not inheritable
//! defaults:
//!
//! - `RUSTFLAGS=""`. `.cargo/config.toml` carries target-scoped `rustflags` ending in
//!   `-C instrument-coverage`, and Miri cannot build a profile-instrumented crate: `error[E0463]:
//!   can't find crate for the library `profiler_builtins``. Measured: neither `--config
//!   build.rustflags=[]` nor `--config target.<triple>.rustflags=[]` clears it, while an empty
//!   `RUSTFLAGS` does, because cargo ranks the variable above both config forms.
//! - `MIRIFLAGS`, here `-Zmiri-disable-isolation`, which `cargo miri` reads from the environment
//!   and no argv slot forwards.
//!
//! `cargo-miri` is a rustup shim and refuses to be run directly (`fatal error: cargo-miri called
//! without RUSTC set; please only invoke this binary through cargo miri`), so this driver invokes
//! `cargo +nightly miri` and lets cargo-miri do the rest. That keeps the round declarative: the
//! mutant table, the classifier, and the restore loop stay in `mutate.rs` unchanged.
//!
//! # Contract
//!
//! Called as `fib-miri-sam test -p <pkg> [--lib] [extra...] [-- filters...]`, i.e. exactly what
//! `Runner::args` produces. It rewrites that to `cargo +nightly miri test -p <pkg> ...`, runs it in
//! the caller's working directory (the harness sets that to the repo root), streams combined
//! output on stdout so `Runner::run` captures it in one buffer, and exits with cargo's code.
//!
//! The toolchain is overridable for a rerun against a pinned nightly: `FIBMALLOC_MIRI_TOOLCHAIN`.
//! The extra flags are overridable the same way through `FIBMALLOC_MIRI_FLAGS`, because a tier that
//! needs stacked borrows off, or a stricter `-Zmiri-*`, should not require a code change.
//!
//! # Output shape, and why the classifier already handles it
//!
//! A Miri UB abort prints no `test result:` line; it prints `error: Undefined Behavior: ...` and
//! `error: test failed`. `classify_output` reaches its crash branch in that case and reports a
//! runtime kill rather than `Invalid`, which `mutate_gate_sam.rs` pins with a captured transcript
//! instead of a hand-written one, so a change to the classifier that would silently discard a real
//! Miri kill fails a test.
//!
//! # Failure modes it deliberately does not paper over
//!
//! If `cargo +nightly miri` is absent, this exits 127 and prints the spawn error, which the harness
//! reads as a non-zero run. It does not fall back to a hardware run: a round that claims interpreter
//! evidence must not quietly become a runtime round when the interpreter is missing.

use std::process::{Command, exit};

/// The subcommand `Runner::args` always emits first. Anything else is a caller error, and saying so
/// beats invoking a tool with the argument vector we were handed.
const TEST_ARG: &str = "test";

fn main() {
    let argv: Vec<String> = std::env::args().skip(1).collect();
    if argv.first().map(String::as_str) != Some(TEST_ARG) {
        eprintln!(
            "fib-miri-sam: expected argv[1] to be `{TEST_ARG}` (Runner::args always starts there), got {:?}",
            argv.first()
        );
        exit(2);
    }

    let toolchain = match std::env::var("FIBMALLOC_MIRI_TOOLCHAIN") {
        Ok(v) if !v.trim().is_empty() => v.trim().to_string(),
        _ => "nightly".to_string(),
    };
    let miri_flags: Vec<String> = match std::env::var("FIBMALLOC_MIRI_FLAGS") {
        Ok(v) => v.split_whitespace().map(str::to_string).collect(),
        Err(_) => vec!["-Zmiri-disable-isolation".to_string()],
    };

    let mut cmd = Command::new("cargo");
    cmd.arg(format!("+{toolchain}")).arg("miri").args(&argv);
    // Empty, not absent: presence is what outranks the config-file rustflags, so removing the
    // variable would bring the coverage failure straight back.
    cmd.env("RUSTFLAGS", "");
    cmd.env("MIRIFLAGS", miri_flags.join(" "));

    let out = match cmd.output() {
        Ok(o) => o,
        Err(e) => {
            eprintln!("fib-miri-sam: cannot spawn cargo +{toolchain} miri: {e}");
            exit(127);
        }
    };

    // Combined, in the order `Runner::run` builds its buffer, so the classifier sees one text stream.
    std::io::Write::write_all(&mut std::io::stdout(), &out.stdout).ok();
    std::io::Write::write_all(&mut std::io::stdout(), &out.stderr).ok();
    let _ = std::io::Write::flush(&mut std::io::stdout());

    match out.status.code() {
        Some(c) => exit(c),
        // Killed by a signal: report a non-zero code so the sweep counts it as a run that did not
        // come back clean rather than treating it as a pass.
        None => exit(1),
    }
}
