//! Gating tools for the `rs-fibmalloc` port, as a library crate.
//!
//! # Why these are modules here and not `#[path]` includes there
//!
//! Each engine used to live in `fibmalloc-core/src/tools/` and be pulled into its gate test with `#[path]`,
//! because `fibmalloc-core` is `no_std` for everything that ships and a tool needs `std`, `process`, and a
//! regex engine. That constraint was real; the arrangement it forced was not the only way to satisfy it. The
//! cost of `#[path]` was that one engine source was compiled into two separate crate roots (the gate test and
//! the CLI binary), so neither root could see what the other used, `dead_code` had to be silenced wholesale or
//! genuine dead code hid among the allows, and a signature change could compile in one includer and not the
//! other. Declaring the engines as modules of this crate removes all three: one compilation, one set of
//! `pub` boundaries, and a lint that reports the truth.
//!
//! # Why the split keeps the library clean
//!
//! `fibmalloc-core` depends on `libc` and nothing else, and that is the property worth protecting: an
//! allocator that drags a regex engine into a production build is an allocator nobody can ship. The tools need
//! `regex`, `nom`, and `walkdir`. Those dependencies now belong to this crate, so the audit can walk the tree
//! without the walk ever appearing in the allocator's dependency graph.
//!
//! # What each module is
//!
//! * [`citation`] - the audit engine: parse coordinates from the corpus, resolve them to files, range-check
//!   them, and diff line content against a git baseline.
//! * [`quote`] - the quote screen: the content check that the range check cannot make, verifying that a
//!   backticked identifier beside a single-line citation actually appears on or near that line.
//! * [`bare`] - the bare-citation sweep: what a citation written without a path qualifier could mean, and how
//!   often the answer is ambiguous.
//! * [`disasm`] - disassembly reading: fence decoding and the ordering census the gate asserts against.
//! * [`mutate`] and [`mutate_rounds`] - the mutation harness and its catalogue of rounds.
//! * [`mutate_rounds_resize`] - a hand-authored round that has no retired Python ancestor and so is not
//!   part of that generated catalogue.
//! * [`mutate_rounds_alloc`] - the other hand-authored round, over `Arena::allocate`'s dispatch arms, likewise
//!   outside the generated catalogue.
//! * [`mutate_rounds_free`] - the third, over `ArenaState::release` and the `pop`/`ts_pop` wrappers: the first
//!   round whose target has a wrapped signature, which is what the `fn_span` widening was added for.
//! * [`topology`] - ELF and archive inspection for the published topology tables.
//! * [`repo`] - where the tree under audit is, and where its build artefacts are. The engines use this rather
//!   than each walking upwards from the working directory, because the repository is now a sibling of this
//!   crate instead of an ancestor, and four copies of that rule is four ways to get it wrong.
//! * [`runner`] - the gate runner's decisions, as pure functions over the text a stage writes. Split out because
//!   the decisions are the capability being ported from `scripts/run-gates-sam.sh`, and they can be checked
//!   against the logs a real shell run left behind without running a build.
//!
//! The gate tests in `tests/` are the assertions. This crate is the machinery they assert about, so that the
//! CLI binary and the gates cannot disagree about what a citation is.

pub mod bare;
pub mod citation;
pub mod disasm;
pub mod mutate;
pub mod mutate_rounds;
/// The hand-authored ALLOC round over `Arena::allocate`, kept out of the generated catalogue for the same
/// reason as `mutate_rounds_resize`. See the module docs.
pub mod mutate_rounds_alloc;
/// The hand-authored FREE round over `ArenaState::release`, `pop` and `ts_pop`, kept out of the generated
/// catalogue for the same reason as the other two. See the module docs.
pub mod mutate_rounds_free;
/// U10b: the hand-authored RESIZE round, kept out of the generated catalogue so the parity gate
/// stays a check on the port. See the module docs.
pub mod mutate_rounds_resize;
/// Row 5: the hand-authored ZEROED rounds over `Arena::push_zeroed` and `alloc_zeroed_in`, kept out of the
/// generated catalogue for the same reason as the other three. See the module docs.
pub mod mutate_rounds_zeroed;
pub mod quote;
/// Citation register: migration engine, register format, and the generated test-only macro surface.
pub mod register;
pub mod repo;
pub mod runner;
pub mod topology;

/// Whether citation findings should be reported without failing the caller.
///
/// Advisory is the DEFAULT, not an escape hatch a lane has to remember to ask for. A citation is a comment about
/// code, and a gate that turns "the prose moved" into a failure makes documentation the blocker for compiling, for
/// testing, for committing, and for pushing. The order of that list is the reason for the default: a check that can
/// stop any of those four is a check a lane learns to route around, and the routing is invisible in the log.
/// Enforcement still exists, but it is opt-in through a non-empty `FIBMALLOC_CITATION_STRICT`, which is what a
/// deliberate traceability repair pass sets. The screens keep printing every finding either way, and they still
/// exit 2 when the corpus yielded nothing to check, because a vacuous run is a statement about the checker and not
/// about the tree, so that stays loud in both modes.
///
/// The predicate is deliberately a non-empty test rather than `var_os().is_some()`, and the polarity of the empty
/// case is the opposite of the flag this replaced: an empty `FIBMALLOC_CITATION_STRICT` means *not enforced*, i.e.
/// advisory, because `VAR=` typed at a prompt reads as "off" and the safe reading of "off" for a strictness opt-in
/// is the default. The old `FIBMALLOC_CITATION_DEV` had the inverse problem: empty there meant "not advisory", which
/// enforced, so a variable a user believed they had cleared kept a stage fatal. Measured both ways in
/// `citation_strict_switch_is_honoured_sam`.
pub fn citation_advisory() -> bool {
    !std::env::var("FIBMALLOC_CITATION_STRICT").is_ok_and(|v| !v.is_empty())
}

/// Run a corpus-currency assertion, downgrading a failure to a printed line when [`citation_advisory`] holds.
///
/// With the default inverted this function declines by default and enforces only on request, which is the whole
/// point: a guard whose off state has to be typed is a guard somebody forgets to type. What it exempts is unchanged
/// by the inversion, only who asks for it.
///
/// This lives in the library rather than in one test file because two suites need it: the quote suite (parity,
/// output equivalence, the drift ceiling) and the citation suite (coordinates pointing past their targets). The
/// alternative was a copy in each, and this crate already documents why that is the wrong shape, namely that the
/// same rule written four times is four ways to get it wrong. One implementation means one definition of what
/// "advisory" exempts, and `citation_strict_switch_is_honoured_sam` in the quote suite proves the behaviour for both.
///
/// The body is the assertion itself, not a re-derivation of it, so the number an ADVISORY line reports is the
/// number the fatal path would have enforced. Nothing here restores or mutates global state, which is what makes
/// catching a panic from the body safe; the wrapped tests read the corpus and build local maps.
///
/// When `FIBMALLOC_CITATION_DEV_LOG` names a path, the same line is appended there as well. That variable keeps
/// its old name deliberately: it holds a sink path, not a mode, and the runner already points it at the advisory
/// accounting file, so renaming it would buy nothing and break the caller. It exists because libtest captures a
/// passing test's stdout and stderr and replays them only for a failure: a gate that counted declined assertions by
/// grepping a `cargo test` log would read zero on every advisory run and report the suite as plainly green, which is
/// the exact false green the accounting is meant to avoid. The file is the channel that survives
/// capture. A write failure panics rather than being ignored, so the accounting cannot go missing quietly; that
/// panic makes the test fail and the stage report a violation, which is correct because a declined-but-unrecorded
/// assertion is a defect in the harness and not a finding about the tree.
pub fn citation_guard(what: &str, body: impl FnOnce() + std::panic::UnwindSafe) {
    if !citation_advisory() {
        body();
        return;
    }
    let prev = std::panic::take_hook();
    std::panic::set_hook(Box::new(|_| {}));
    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(body));
    std::panic::set_hook(prev);
    if let Err(e) = outcome {
        let text = e
            .downcast_ref::<String>()
            .cloned()
            .or_else(|| e.downcast_ref::<&str>().map(|s| (*s).to_string()))
            .unwrap_or_else(|| "(no message)".to_string());
        // The suffix names the switch and which way it goes, because a reader of an ADVISORY line has to learn how
        // to make this failure fatal, and naming only the state would send them to the source for the variable.
        let advice = "advisory by default; \
                      FIBMALLOC_CITATION_STRICT=1 enforces";
        let line = format!("ADVISORY [{what}]: {text} [{advice}]");
        println!("{line}");
        record_declined(&line);
    }
}

/// Append a declined assertion to the advisory accounting file, if one was requested.
pub fn record_declined(line: &str) {
    let Some(path) = std::env::var_os("FIBMALLOC_CITATION_DEV_LOG") else {
        return;
    };
    if path.is_empty() {
        return;
    }
    use std::io::Write;
    let path = std::path::PathBuf::from(&path);
    let mut file = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .unwrap_or_else(|e| {
            panic!(
                "cannot append to FIBMALLOC_CITATION_DEV_LOG {}: {e}",
                path.display()
            )
        });
    writeln!(file, "{line}").unwrap_or_else(|e| {
        panic!(
            "cannot record declined assertion in {}: {e}",
            path.display()
        )
    });
}
