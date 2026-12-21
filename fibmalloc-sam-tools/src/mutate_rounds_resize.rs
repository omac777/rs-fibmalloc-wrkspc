//! U10b: the RESIZE round. Hand-authored, and deliberately **not** registered in `mutate_rounds::all()`.
//!
//! # Why this file is separate
//!
//! `mutate_rounds.rs` is a build artefact: `scripts/gen-mutate-rounds-sam.py` regenerates it from twelve
//! retired Python harnesses, and an edit made there is destroyed by the next regeneration. This round has no
//! Python ancestor - `resize` landed after the harnesses were ported - so there is nothing to generate it
//! from.
//!
//! It is also kept out of [`all`]/[`TOTAL`] so the parity gate stays exactly what it was pinning: one row per
//! retired harness, 377 mutants. `gate_catalogue_covers_every_retired_round_sam` asserts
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
//! # Measured outcome, and the re-run that changed one row
//!
//! `FIBMALLOC_MUTATE_FULL=1 FIBMALLOC_MUTATE_ROUND=resize` re-run 2026-12-21 at 11:31Z, after the engine fix
//! and after `resize_at_exact_old_...` / `resize_grow_with_default_keep_clamps_...` landed: 78.7s,
//! `killed=7 survived=5 bad=0 skipped=0 restored=yes`, baseline 13 ok, kill paths
//! `KILLED-RUNTIME=6 KILLED-COMPILE=1`. The first sweep measured `killed=4 survived=7 bad=1` against an
//! 11-test baseline; the re-run after only the engine fix measured `killed=5 survived=7 bad=0`. The
//! interesting part is still where measurement disagreed with prediction:
//!
//! | mutant | predicted | measured |
//! |---|---|---|
//! | null arm: wrong size requested | kill | KILLED-RUNTIME via `resize_null_is_a_plain_allocation_...` |
//! | foreign arm: guard dropped | kill | KILLED-RUNTIME via the foreign and interior tests |
//! | zero-size arm: guard dropped | kill | KILLED-RUNTIME via `resize_to_zero_...` |
//! | shrink arm: no return | kill | KILLED-RUNTIME via both shrink tests and the exact-`old` test |
//! | zero-size arm: extent is n not 0 | equivalent | SURVIVED, as claimed |
//! | copy: bound ignores the new size | equivalent | SURVIVED, as claimed |
//! | grow: original released at n | equivalent | SURVIVED, as claimed |
//! | copy: bound is keep alone | **kill** | KILLED-RUNTIME, the process aborts; the default-`keep` grow is the input |
//! | shrink: n < old | **kill** | KILLED-RUNTIME via `resize_at_exact_old_...`, which is the `n == old` input |
//! | outer: guard held across push | compile-kill | KILLED-COMPILE, `error[E0499]`; was BAD-MUT, see below |
//! | grow: null fresh unchecked | equivalent | SURVIVED, *mislabelled*: the arm is never entered |
//! | grow: off-by-one request | equivalent | SURVIVED, *mislabelled*: bin rounding is unproven here |
//!
//! Three conclusions, none of them flattering to the first draft. Four survivors had been labelled `equiv`,
//! which asserts no input can kill them, when each in fact had a known killing input; they were unlabelled so
//! the engine would report them as GAPs, and two of the four are now kills. The `copy: bound is keep alone`
//! kill is an **abort**, not an assertion failure: `bytes = keep = usize::MAX` makes the copy run off the end of
//! the grant, so the mutant is caught by crashing rather than by a predicate. That is still a kill and it is the
//! strongest available evidence that the clamp is load-bearing, but it is recorded here as a crash because a
//! future reader should not mistake it for a clean assertion. And the BAD-MUT row was never a bad mutant:
//! `compile_re` and `error_code_re` matched cargo's wording while `Runner::default` runs mitts, which prints
//! `rustc::E0499` and `Failed to compile`. It was a genuine compile kill the harness could not see, fixed in
//! `mutate.rs` at `bb76ad0`, and the re-run is the proof: same mutant, same source, now KILLED-COMPILE and
//! `bad` drops to 0. A harness that cannot see a compile failure reports it as neither kill nor survive, which
//! is how a real guarantee about the type system sat invisible for a whole sweep.
//!
//! Two GAPs remain, and both need a condition the harness cannot arrange cheaply rather than a missing input:
//! `grow: null fresh unchecked` needs the arena driven to exhaustion mid-grow so `push` returns null, and
//! `grow: off-by-one request` needs a request that straddles a bin boundary, where the tier's rounding means no
//! ledger assertion distinguishes `push(n)` from `push(n - 1)`. They are left unlabelled rather than called
//! equivalent, so the engine keeps naming them.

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
    // The eleven tests of U10b, all `resize_`-prefixed and unique to this battery.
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
    // Unexercised rather than equivalent: nothing drives the arena to exhaustion mid-grow, so `fresh.ptr` is
    // never null and the arm's early return never runs. A near-full arena grown past its ceiling would kill it.
    Mutant::new(
        "grow: null fresh unchecked",
        "resize",
        "if fresh.ptr.is_null() {",
        "if false {",
    ),
    // Unexercised, and this one hides a possible real defect rather than merely a missing test: if the
    // dedicated tier rounds a request up to its bin, `push(n-1)` can still grant `>= n` bytes, so no ledger
    // assertion distinguishes it. §9.7's own bin-rounding case shows the tier does round. Killing it needs a
    // request straddling a bin boundary, which is why it stays a GAP and not a claim of equivalence.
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

/// Mutants in the hand-authored rounds. Kept separate from the generated `TOTAL` so the parity gate stays a
/// check on the port and nothing else.
pub const TOTAL: usize = RESIZE_MUTANTS.len();
