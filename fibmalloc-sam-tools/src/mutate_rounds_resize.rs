//! U10b: the RESIZE round. Hand-authored, and deliberately **not** registered in `mutate_rounds::all()`.
//!
//! # Why this file is separate
//!
//! `mutate_rounds.rs` is the ported catalogue: it came from twelve retired scripted harnesses and an edit
//! made there has to survive the parity check, so new rounds start in their own module. This round has no
//! scripted ancestor - `resize` landed after the port - so there is nothing to merge it into.
//!
//! It is also kept out of [`all`]/[`TOTAL`] so the parity check stays exactly what it was pinning: one row per
//! retired harness, 377 mutants. `check_catalogue_covers_every_retired_round_sam` asserts
//! `RETIRED.len() == all().len()`, and adding a thirteenth round with no retired ancestor would fail a check
//! that exists to detect *losses*. The RESIZE round is validated by `tests/mutate_resize_sam.rs` instead,
//! which reuses the same engine entry points.
//!
//! # Design rules
//!
//! Every mutant here is a *behavioural* change. The engine reads a test binary's exit status, so a mutant that
//! compiles and is never distinguished by an assertion is a survivor, and an unlabelled survivor is reported as
//! a gap (`mutate.rs`, `report.gaps`). That is the intended reading: a survivor names the input the battery
//! does not take.
//!
//! One thing is deliberately absent: the redzone fill variant. `REDZONE` is a compile-time constant that is
//! false on this profile, so `redzone` is `None`, `fill_redzones` returns false, and the predicate's second
//! conjunct cannot be satisfied. The generated rounds carry exactly such a mutant and it survives for a reason
//! no test can change; claiming it here would inflate apparent coverage, so §9.7.3 stays a documented gap.
//! The guard-ordering claim is expressed as a `[compile]` mutant, which is how the catalogue already states
//! "the type system refuses this edit": holding the token across `push` is a second mutable borrow of the
//! arena, so the compiler rejects it and no deadlock is ever reachable. `let _ = _access;` is *not* such a
//! mutant - it binds and drops immediately, so it is a disguised no-op - which is why it does not appear here.
//!
//! # Measured outcome, and the re-run that closed both GAPs
//!
//! `FIBMALLOC_MUTATE_FULL=1 FIBMALLOC_MUTATE_ROUND=resize` re-run 2026-12-21 at 13:36Z, after
//! `resize_grow_past_the_harden_ceiling_...`, `resize_grow_by_one_past_a_full_grant_...`, and
//! `resize_leaves_no_owner_on_any_arm_and_reenters_cleanly` landed: `killed=9 survived=3 bad=0 skipped=0
//! restored=yes`, baseline 16 ok, kill paths `KILLED-RUNTIME=8 KILLED-COMPILE=1`, `equivalences asserted: 3`.
//! That is the **dev** profile, which is what the runner selects by default. The same round re-run under **release** at
//! 14:21Z gives the same twelve verdicts; see the next section. Earlier runs for provenance: the first sweep
//! measured `killed=4 survived=7 bad=1` against an 11-test baseline; after the engine fix `killed=5 survived=7
//! bad=0`; after `resize_at_exact_old_...` and `resize_grow_with_default_keep_clamps_...` (11:31Z)
//! `killed=7 survived=5 bad=0`.
//!
//! | mutant | predicted | measured |
//! |---|---|---|
//! | null arm: wrong size requested | kill | KILLED-RUNTIME via `resize_null_is_a_plain_allocation_...` |
//! | foreign arm: guard dropped | kill | KILLED-RUNTIME via the foreign and interior tests |
//! | zero-size arm: guard dropped | kill | KILLED-RUNTIME via `resize_to_zero_...` and the no-owner test |
//! | shrink arm: no return | kill | KILLED-RUNTIME via both shrink tests and the exact-`old` test |
//! | zero-size arm: extent is n not 0 | equivalent | SURVIVED, as claimed |
//! | copy: bound ignores the new size | equivalent | SURVIVED, as claimed |
//! | grow: original released at n | equivalent | SURVIVED, as claimed |
//! | copy: bound is keep alone | **kill** | KILLED-RUNTIME, the process aborts; the default-`keep` grow is the input |
//! | shrink: n < old | **kill** | KILLED-RUNTIME via `resize_at_exact_old_...`, which is the `n == old` input |
//! | outer: guard held across push | compile-kill | KILLED-COMPILE, `error[E0499]`; was BAD-MUT, see below |
//! | grow: null fresh unchecked | ~~equivalent~~ | **KILLED-RUNTIME** via `resize_grow_past_the_harden_ceiling_...` |
//! | grow: off-by-one request | ~~equivalent~~ | **KILLED-RUNTIME** via `resize_grow_by_one_past_a_full_grant_...` |
//!
//! Three conclusions, none of them flattering to the first draft. Four survivors had been labelled `equiv`,
//! which asserts no input can kill them, when each in fact had a known killing input; they were unlabelled so
//! the engine would report them as GAPs, and two of the four are now kills. The `copy: bound is keep alone`
//! kill is an **abort**, not an assertion failure: `bytes = keep = usize::MAX` makes the copy run off the end of
//! the grant, so the mutant is caught by crashing rather than by a predicate. That is still a kill and it is the
//! strongest available evidence that the clamp is load-bearing, but it is recorded here as a crash because a
//! future reader should not mistake it for a clean assertion. And the BAD-MUT row was never a bad mutant:
//! `compile_re` and `error_code_re` matched cargo's wording while `Runner::default` still ran the build wrapper
//! the repo has since dropped, whose output said `rustc::E0499` and `Failed to compile` instead. It was a
//! genuine compile kill the harness could not see, widened in
//! `mutate.rs` at `bb76ad0`, and the re-run is the proof: same mutant, same source, now KILLED-COMPILE and
//! `bad` drops to 0. A harness that cannot see a compile failure reports it as neither kill nor survive, which
//! is how a real guarantee about the type system sat invisible for a whole sweep.
//!
//! Zero GAPs remain, and the two survivors that were still open as of the 11:31Z run closed for a reason worth
//! keeping: the harness had recorded *what the tests could not do* instead of *what the inputs could not do*.
//! `grow: null fresh unchecked` was annotated "the arena is never driven to exhaustion mid-grow, so
//! `fresh.ptr` is never null", and `grow: off-by-one request` was annotated as needing a bin-straddling request
//! the tier's rounding would hide. Both annotations were false, and both kills needed no fixture at all. A
//! request above the harden ceiling (`arena.rs:6566`, the port of `harden.hpp:73`, i.e. `n > usize::MAX >> 1`)
//! makes `push` -> `allocate` return `Chunk::EMPTY` on its second line: null `fresh.ptr` through the public
//! API, with no exhaustion and no boot. A request of `FIB_UNIT + 1` makes `push(n)` round a grant up to
//! `2 * FIB_UNIT` while `push(n - 1)` returns the exact `FIB_UNIT` grant, i.e. shorter than the request, which
//! trips the copy-bound contract at `:7201`. Both were measured in a scratch probe before being written down.
//! The lesson is not that the earlier author was careless: an unreachable-looking arm is a claim about the
//! *input* space, and the input space of a public API that takes a `usize` includes every `usize`. Probing the
//! ceiling cases costs one test binary and would have closed both rows in the first draft.
//!
//! # The same sweep under release, which disproved a claim this file used to make
//!
//! The same round re-run through `FIBMALLOC_MUTATE_CMD=<wrapper adding --release>` at 14:21Z gives
//! **`killed=9 survived=3 bad=0 skipped=0 restored=yes`**, baseline 16 ok, `KILLED-RUNTIME=8 KILLED-COMPILE=1`,
//! `equivalences asserted: 3`. Identical to the dev table, mutant for mutant, and the release run also restores
//! `arena.rs` byte-for-byte (`restored=yes`, re-verified by md5 against the saved original before this edit).
//! One wording differs and only one: `grow: null fresh unchecked` reads `test process aborted` under release,
//! because the process dies by signal mid-run and the summary line the harness parses never gets printed, while
//! dev named the failing test. Same verdict, different evidence, correctly separated.
//!
//! That run falsified two annotations below, which had both said the kill was a *dev-profile fact* resting on
//! `debug_assert!(fresh.len >= n)` at `:7201` and that release would let the mutant through. It does not:
//!
//! - `grow: off-by-one request` dies in release at the test's own
//!   `assert_eq!(granted, 2 * FIB_UNIT)` inside
//!   `resize_grow_by_one_past_a_full_grant_rounds_up_not_down` (`arena_test.rs`), failing left 4096 /
//!   right 8192. That is the test's assertion, not a debug-only check.
//! - `grow: null fresh unchecked` dies in release with SIGSEGV (cargo: `signal: 11`) at the copy, and dev at
//!   `:7201`.
//!
//! The off-by-one case is the one worth keeping. The kill is profile-independent **only because the assertion
//! pins the exact grant**; had it been written `assert!(granted >= n)` the mutant would pass in release, since
//! serving 4096 bytes for a 4097-byte request is precisely what an equality excludes and an inequality allows.
//! Attributing the kill to the library's `debug_assert!` was a guess about my own test that a five-minute run
//! would have checked. Rows stay unlabelled rather than `equiv`, which now means something better than it did:
//! not "expected to survive somewhere" but "killed in both profiles we can measure".

use super::mutate::{Classify, FileSpec, Mutant, Round, Target};

/// The one file this round edits, using the same key the generated rounds use.
const ARENA: FileSpec = FileSpec {
    key: "arena",
    path: "fibmalloc-core/src/arena.rs",
};

const RESIZE_FILES: &[FileSpec] = &[ARENA];

/// Scoped by signature, never by line number, so the round survives `arena.rs` growing. The trailing ` {` is
/// load-bearing: `fn_span` compares the trimmed line for equality and then seeks the brace on it, so a
/// signature without it resolves to "signature not found".
const RESIZE_TARGETS: &[Target] = &[Target::body(
    "resize",
    0,
    "pub fn resize(&mut self, p: *mut u8, n: usize, keep: usize) -> *mut u8 {",
)];

/// The RESIZE round: the four documented arms of `Arena::resize`, its copy bound, and the two releases that
/// keep the ledger balanced.
///
/// `doc` equivalent lives here as a comment because `Round` has no doc field: the expectations were registered
/// from the assertions in the eleven §9.7 test bodies *before* the sweep ran. Where measurement disagreed with
/// a prediction, the disagreement is recorded in the commit, not quietly re-labelled afterwards.
pub static RESIZE: Round = Round {
    name: "resize",
    files: RESIZE_FILES,
    targets: RESIZE_TARGETS,
    // Sixteen tests match this filter: U10b's eleven, the two GAP-closing cases from the 13:36Z re-run, and
    // the no-owner pin. All are `resize_`-prefixed and unique to this battery.
    filters: &["resize_"],
    classify: Classify::Runtime,
    neuter: None,
    mutants: RESIZE_MUTANTS,
};

/// Every anchor below was measured unique inside the `resize` body before it was written, so no mutant needs
/// an `occ` and none can silently retarget when the file changes.
const RESIZE_MUTANTS: &[Mutant] = &[
    // ------------------------------------------------------ the null arm allocates through push
    // `FIB_UNIT` is imported at `arena.rs:111`, so this compiles; the null-arm test asserts the grant is
    // exactly `size_of_alloc(r) == FIB_UNIT`, which a doubled request contradicts.
    Mutant::new(
        "null arm: wrong size requested",
        "resize",
        "return self.push(n).ptr",
        "return self.push(n * 2).ptr",
    ),
    // ------------------------------------------------------ the foreign/dead arm is a membership test
    Mutant::new(
        "foreign arm: guard dropped",
        "resize",
        "if old == 0 {",
        "if false {",
    ),
    // ------------------------------------------------------ the zero-size arm frees before resizing
    Mutant::new(
        "zero-size arm: guard dropped",
        "resize",
        "if n == 0 {",
        "if false {",
    ),
    // Predicted equivalent, and the equivalence is itself the finding: `claimed` reaches only `_scrub`
    // (`arena.rs:5265`), which has no reader because `POISON_ON_FREE` is false (`config.rs:287`). The source
    // comment above that line says a short claim is "silently dropped on the floor", and mutation confirms it.
    Mutant::new(
        "zero-size arm: extent is n not 0",
        "resize",
        "let _accepted = state.release(p, 0, false, None);",
        "let _accepted = state.release(p, n, false, None);",
    )
    .equiv(),
    // ------------------------------------------------------ the in-place arm returns the same pointer
    Mutant::new("shrink arm: no return", "resize", "return p;", "let _ = p;"),
    // ------------------------------------------------------ the copy bound
    // Provable equivalence, and the proof is the point: reaching the copy means the `n <= old` arm did not
    // return, so `old < n`, so `keep.min(old) <= old < n` and the `.min(n)` cannot bind. Unlike the four gaps
    // below, no input can kill this one.
    Mutant::new(
        "copy: bound ignores the new size",
        "resize",
        "let bytes = keep.min(old).min(n);",
        "let bytes = keep.min(old);",
    )
    .equiv(),
    // ------------------------------------------------------ the grow releases the original
    // Equivalent by arithmetic, not by luck: on the grow path `n > old`, so `claimed = n` fails the
    // `claimed < size` test at `arena.rs:5265` and `_scrub` takes `size` exactly as it does for `claimed = 0`.
    // Independently confirmed by mouse's round 2d, where the same mutant survived at unit altitude.
    Mutant::new(
        "grow: original released at n",
        "resize",
        "let _accepted = self.pop(p, 0);",
        "let _accepted = self.pop(p, n);",
    )
    .equiv(),
    // ------------------------------------------------------ GAPs that became kills
    // Left unlabelled on purpose rather than called `equiv`, which would claim no input can kill them. Both now
    // have one, in `fibmalloc-core/src/arena_test.rs`. Every grow-path test originally used `keep <= old`, so
    // `min(keep, old)` reduced to `keep` and the clamp was never exercised; `resize_grow_with_default_keep_clamps_`
    // passes `usize::MAX`, which makes the mutant copy `usize::MAX` bytes and abort the process. Measured 11:31Z:
    // KILLED-RUNTIME.
    Mutant::new(
        "copy: bound is keep alone",
        "resize",
        "let bytes = keep.min(old).min(n);",
        "let bytes = keep;",
    ),
    // ------------------------------------------------------ the `n == old` boundary
    // NOT an equivalence, and I labelled it one first. `n == old` is a genuinely different behaviour: it takes the
    // in-place arm instead of the grow path. Mouse's `probe_resize_at_exact_old` makes the same point, but it
    // lives in `scripts/`, which no sweep runs, so the mutant survived while a probe said it should not. The
    // killing input is now a unit test, `resize_at_exact_old_takes_the_in_place_arm_and_does_not_move`, and the
    // label stays off so the report still has to earn its silence.
    Mutant::new("shrink: n < old", "resize", "if n <= old {", "if n < old {"),
    // The grow path re-borrows `self`, so the token must be released first. Shadowing instead of dropping keeps
    // the `gate` field borrow live (the destructuring at `arena.rs:7151` is what ties `Owner`'s lifetime to that
    // field), so `self.push` below is a second mutable borrow and the compiler refuses it. That is the strongest
    // form of the guarantee: the mistake cannot be written. `Owner` has no `Deref`/`DerefMut` impl, which is why
    // this is stated as a rebind and not as `&mut *_access`.
    Mutant::new(
        "outer: guard held across push",
        "resize",
        "drop(_access);",
        "let _access = _access;",
    )
    .compile(),
    // KILLED-RUNTIME, and the reason it used to survive is recorded in the module header: the arm needs no
    // exhaustion. `usize::MAX` is refused inside `allocate` (`arena.rs:6566`), so `fresh.ptr` is null through
    // the public API. Killed in BOTH profiles, measured 14:21Z: dev aborts on the copy-bound `debug_assert!`
    // (`:7201`) and release dies with SIGSEGV (`signal: 11`, cargo's wording) at the copy. No assertion in a
    // test can catch this one, because with the guard dropped `resize` is undefined before it returns; the
    // harness counts a crash as a kill, which is the only sound classification for it (`mutate.rs`, the
    // aborted-test arm that reports "test process aborted (null/UB dereference or panic)").
    Mutant::new(
        "grow: null fresh unchecked",
        "resize",
        "if fresh.ptr.is_null() {",
        "if false {",
    ),
    // KILLED-RUNTIME. The 11:31Z run had this as a GAP because the claim that bin rounding hides it was never
    // tested; `n = FIB_UNIT + 1` is the boundary where rounding does *not* hide it (`push(n - 1)` grants less
    // than `n`), so the mutant trips `:7201`. An earlier note here called that a dev-profile fact and said a
    // release build had no runtime check. Measured false at 14:21Z: release kills it too, at the test's own
    // `assert_eq!(granted, 2 * FIB_UNIT)` in `resize_grow_by_one_past_a_full_grant_rounds_up_not_down`
    // (`arena_test.rs`; left 4096 right 8192). The kill survives the
    // profile only because that assertion pins an exact size; rewrite it as `granted >= n` and the mutant
    // passes in release while still dying in dev. Worth remembering when a "robust" assertion is loosened.
    Mutant::new(
        "grow: off-by-one request",
        "resize",
        "let fresh = self.push(n);",
        "let fresh = self.push(n.saturating_sub(1));",
    ),
];

/// The hand-authored rounds, kept apart from the generated catalogue on purpose.
pub fn all() -> Vec<&'static Round> {
    vec![&RESIZE]
}

/// Mutants in the hand-authored rounds. Kept separate from the generated `TOTAL` so the parity check stays a
/// check on the port and nothing else.
pub const TOTAL: usize = RESIZE_MUTANTS.len();
