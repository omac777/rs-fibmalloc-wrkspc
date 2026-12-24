//! U11 candidate: the ALLOC round. Hand-authored, and deliberately **not** registered in
//! `mutate_rounds::all()`, for the same reasons as `mutate_rounds_resize.rs` (that module is the ported
//! 377-mutant catalogue, pinned at one round per retired harness by
//! `check_catalogue_covers_every_retired_round_sam`).
//!
//! # Why this round, and what gap it closes
//!
//! `Arena::allocate` (`arena.rs:6560`-`:6608`) is the entry every other capability routes through, yet no
//! round mutates its **dispatch body**. Its own guards and tier calls appear in no existing catalogue:
//! `if n == 0 {`, `if n > (usize::MAX >> 1)`, `!self.boot()`, `self.state.small/whole/dedicated(n)` each match
//! zero anchors in `mutate_rounds.rs`. The `if n < FIB_UNIT` and `FIB_DIRECT_LIMIT - FIB_DIAGNOSTIC` strings
//! *do* appear there, but inside `temporal_key` (`mutate_rounds.rs`), a different function with
//! similar-looking code. Grepping for the token and reading the enclosing function is what separated the two;
//! a substring match alone would have claimed coverage that does not exist. The README's rows 1-2 say "no
//! mutation sweep", and for the dispatch body that is exactly right.
//!
//! The battery is `--lib` (see `Runner::default`), so the oracles are the four unit
//! tests whose filters are below, not the `uc01_sizes_test.rs` integration matrix (invisible to `--lib`).
//! That is a real limit of this round, recorded rather than hidden: it sweeps the *decision arms* of
//! `allocate` against unit-altitude witnesses that call `allocate` directly.
//!
//! # Design rules (inherited from the RESIZE round)
//!
//! Every mutant is behavioural; an unlabelled survivor is a GAP that names a missing input, and the only
//! equivalence claim below is the one that is *provable from a `const`*, not the one that merely survived a
//! first run. The resize battery learned that the hard way (see its header): two survivors were labelled `equiv`
//! on the claim "no input can kill this", and both had killing inputs the draft had not thought of. So
//! anything that is an input-space argument, not a compile-time constant, stays unlabelled and lets the sweep
//! say what it is.
//!
//! Predictions were read off the four test bodies *before* the sweep ran, and each names the assertion that
//! fires:
//!
//! - `zero guard dropped` - `n == 0` falls through to `(n - 1) / 32` (`arena.rs:6591`), which underflows.
//!   Expected KILLED (dev: arithmetic overflow panic; release: an out-of-bounds class index).
//! - `zero arm extent` - the zero arm's `Chunk::EMPTY` replaced by `Chunk { ptr: null, len: n }`. The test
//!   asserts `c.ptr.is_null() && c.len == 0` at `arena_test.rs:9318`, and on this arm `n == 0`, so `len: n` is
//!   `len: 0` and the two chunks are identical. Equivalent by the arm's own precondition, which is checkable
//!   from `arena.rs:6562`, not by a run that happened to agree.
//! - `overflow guard dropped` - `allocate(usize::MAX)` reaches `:6575`, boots, and the test asserts
//!   `!a.state.provisioned` and `window_count == 0` (`arena_test.rs:9319`-`:9320`). The test's own header says
//!   the side effect "is the only thing that distinguishes the two orderings" - so this is the mutant it was
//!   built for. Expected KILLED.
//! - `overflow guard off-by-one` - `>` -> `>=` refuses `usize::MAX >> 1`, which the test says "gets through the
//!   guard and boots the arena" (`arena_test.rs:9322`-`:9327`). Expected KILLED.
//! - `boot guard dropped` - same fresh-arena witness: `usize::MAX >> 1` no longer boots, so
//!   `assert!(a.state.provisioned)` at `:9327` fails. Expected KILLED.
//! - `boot guard polarity` - `!self.state.provisioned` -> `self.state.provisioned` short-circuits on a fresh
//!   arena, so `boot` is never called and the three tiers are entered *unprovisioned*. That is probably a
//!   visible difference (a grant from an arena with no window), but the argument runs through what `small`,
//!   `whole` and `dedicated` each do on a zero-window arena, which is an input-space claim of exactly the kind
//!   the RESIZE draft got wrong twice. Left unlabelled so the sweep, not this note, decides.
//! - `oom guard inverted` - `OOM_ENABLE` is `false` (`config.rs:312`), so the arm at `:6570` is dead; flipping
//!   the `const` to `!OOM_ENABLE` makes every allocate hit `unreachable!`. Expected KILLED, and the kill is the
//!   proof that the arm is genuinely dead rather than genuinely absent.
//! - `standby guard dropped` - cadence stops advancing while a standby is alive, which is the measured
//!   `5 -> 75` witness at `arena_test.rs:9412`+. Expected KILLED.
//! - `standby guard inverted` - cadence advances with no standby, contradicting `assert_eq!(a.state.cadence, 0)`
//!   ("no standby, so no increment"). Expected KILLED.
//! - `cadence boundary` - `& 31 == 0` -> `& 31 == 31` moves the `prepare_window` fire by one request, which is
//!   what `cadence_fires_prepare_window_at_the_thirty_two_boundary` pins. Expected KILLED.
//! - `tier 1 boundary inclusive` - `n < FIB_UNIT` -> `n <= FIB_UNIT` sends `n == FIB_UNIT` to `small`. The
//!   differential at `arena_test.rs:9386`-`:9390` asserts `mapped_bytes == 61_440` for exactly that input,
//!   which is `whole`, not `small`. Expected KILLED.
//! - `class index floor` - `(n - 1) / 32` -> `n / 32` shifts every exact multiple of 32 up one class. Expected
//!   KILLED at `assert_eq!(c.len, len)` for the `(32, 32)` row at `arena_test.rs:9350` (class 1's stride is
//!   64, so the grant comes back 64 for a request of 32).
//! - `tier 2 boundary exclusive` - `n <= FIB_DIRECT_LIMIT - FIB_DIAGNOSTIC` -> `n < ...` sends
//!   `n == FIB_DIRECT_LIMIT` to `dedicated`. The test measured `whole` -> 364544 vs `dedicated` -> 262144 at
//!   that very input (`arena_test.rs:9342`-`:9344`). Expected KILLED.
//! - `rank truncates instead of rounding up` - `div_ceil(FIB_UNIT)` -> `/ FIB_UNIT` agrees at exact multiples
//!   (4096 -> 1 both ways) and differs one unit above, which is the `(FIB_UNIT + 1, 8192)` row the test already
//!   carries: truncation asks `whole` for one rank lower than rounding-up does. Whether that lowers the grant
//!   depends on `RANKS[1]`, which was not re-measured for this note, so the verdict is left to the sweep.
//!
//! # Measured outcome
//!
//! First live sweep (`FIBMALLOC_MUTATE_FULL=1 FIBMALLOC_MUTATE_ROUND=alloc`, debug runner, 100.7s):
//! `killed=13 survived=1 bad=0 skipped=0 restored=yes`, baseline 4 ok. The one survivor is `zero arm extent`,
//! the single mutant labelled `equiv`, and it survived exactly as claimed: `n == 0` on the arm it edits, so
//! `Chunk { len: n }` and `Chunk::EMPTY` are the same value and no input distinguishes them. There are
//! **no unlabelled survivors**, so no GAP and no new test input is required - every non-equivalent dispatch
//! decision in the body is caught by a test that already exists.
//!
//! The predictions that mattered, and what actually fired:
//!
//! - `zero guard dropped` - KILLED by `allocate_refuses_zero_and_oversize_before_it_boots` (the `n - 1`
//!   underflow, debug arithmetic panic, as predicted).
//! - `boot guard polarity` - KILLED, not the equivalence the header worried about. This is the RESIZE lesson
//!   honoured: whether it survives is a question about inputs, so it stayed unlabelled and the sweep
//!   answered - entering the tiers unprovisioned is observable, and `allocate_refuses_zero_and_oversize`
//!   catches it. A pre-emptive `equiv` would have hidden a real kill.
//! - `rank truncates instead of rounding up` - KILLED by the tier-boundary test, as its own note allowed for.
//!   Same reasoning: unlabelled, decided by measurement.
//! - `oom guard inverted` - KILLED all four tests at once, which is the expected signature of a genuinely
//!   dead `if const { OOM_ENABLE }` arm (flip it and every request hits `unreachable!`). The breadth of that
//!   kill is the proof the arm is dead rather than absent.
//! - `tier 1 boundary`, `class index floor`, `tier 2 boundary`, `cadence boundary` - each killed by the
//!   single unit test named for it, confirming that test is the arm's dedicated witness.

use super::mutate::{Classify, FileSpec, Mutant, Round, Target};

/// The one file this round edits, using the same key the generated rounds use.
const ARENA: FileSpec = FileSpec {
    key: "arena",
    path: "fibmalloc-core/src/arena.rs",
};

/// Scoped by signature, never by line number, so the round survives `arena.rs` growing. The trailing ` {` is
/// load-bearing: `fn_span` compares the trimmed line for equality and then seeks the brace on it.
const ALLOC_TARGETS: &[Target] = &[Target::body(
    "allocate",
    0,
    "pub fn allocate(&mut self, n: usize) -> Chunk {",
)];

/// Four unit tests match these filters: `allocate_refuses_zero_and_oversize_before_it_boots`,
/// `allocate_tier_boundaries_are_exclusive_then_inclusive`, `cadence_advances_only_while_a_standby_exists`,
/// and `cadence_fires_prepare_window_at_the_thirty_two_boundary`. Verified by `cargo test --lib -- --list`.
pub static ALLOC: Round = Round {
    name: "alloc",
    files: &[ARENA],
    targets: ALLOC_TARGETS,
    filters: &["allocate_", "cadence_"],
    classify: Classify::Runtime,
    neuter: None,
    mutants: ALLOC_MUTANTS,
};

/// Every anchor below was measured unique inside the `allocate` body before it was written (count = 1 over
/// `arena.rs:6560`-`:6608`), so no mutant needs an `occ` and none can silently retarget when the file changes.
const ALLOC_MUTANTS: &[Mutant] = &[
    // ------------------------------------------------------ the zero request arm, `arena.rs:6562`-`:6564`
    Mutant::new(
        "zero guard dropped",
        "allocate",
        "if n == 0 {",
        "if false {",
    ),
    // The equivalence is by the arm's precondition, not by a run: `n` is 0 wherever `:6562` is reachable, so
    // `len: n` denotes the same chunk as `Chunk::EMPTY`. The anchor spans two lines and starts at the line
    // boundary because `return Chunk::EMPTY;` alone occurs three times in the body (zero, overflow and boot
    // arms); `apply_in_span` only accepts a block anchor whose match begins at a line offset, hence the leading
    // indentation rather than a mid-line `if`.
    Mutant::new(
        "zero arm extent",
        "allocate",
        "        if n == 0 {\n            return Chunk::EMPTY;",
        "        if n == 0 {\n            return Chunk { ptr: core::ptr::null_mut(), len: n };",
    )
    .equiv(),
    // ------------------------------------------------------ the harden ceiling, `arena.rs:6566`-`:6568`
    Mutant::new(
        "overflow guard dropped",
        "allocate",
        "if n > (usize::MAX >> 1) {",
        "if false {",
    ),
    Mutant::new(
        "overflow guard off-by-one",
        "allocate",
        "if n > (usize::MAX >> 1) {",
        "if n >= (usize::MAX >> 1) {",
    ),
    // ------------------------------------------------------ the boot guard, `arena.rs:6575`-`:6577`
    Mutant::new(
        "boot guard dropped",
        "allocate",
        "if !self.state.provisioned && !self.boot() {",
        "if false {",
    ),
    // Left unlabelled: whether this is an equivalence is an argument about `boot` failing, i.e. about inputs,
    // and the resize battery's two false `equiv` claims were exactly that kind of argument.
    Mutant::new(
        "boot guard polarity",
        "allocate",
        "if !self.state.provisioned && !self.boot() {",
        "if self.state.provisioned && !self.boot() {",
    ),
    // ------------------------------------------------------ the dead OOM arm, `arena.rs:6570`
    Mutant::new(
        "oom guard inverted",
        "allocate",
        "if const { crate::config::OOM_ENABLE } {",
        "if const { !crate::config::OOM_ENABLE } {",
    ),
    // ------------------------------------------------------ the cadence arm, `arena.rs:6580`-`:6585`
    Mutant::new(
        "standby guard dropped",
        "allocate",
        "if self.state.standby.is_some() {",
        "if false {",
    ),
    Mutant::new(
        "standby guard inverted",
        "allocate",
        "if self.state.standby.is_some() {",
        "if self.state.standby.is_none() {",
    ),
    Mutant::new(
        "cadence boundary",
        "allocate",
        "if self.state.cadence & 31 == 0 {",
        "if self.state.cadence & 31 == 31 {",
    ),
    // ------------------------------------------------------ the three tiers, `arena.rs:6588`-`:6603`
    Mutant::new(
        "tier 1 boundary",
        "allocate",
        "if n < FIB_UNIT {",
        "if n <= FIB_UNIT {",
    ),
    Mutant::new(
        "class index floor",
        "allocate",
        "let cls = crate::runs::CLASSES_BY_SIZE[(n - 1) / 32].cls;",
        "let cls = crate::runs::CLASSES_BY_SIZE[n / 32].cls;",
    ),
    Mutant::new(
        "tier 2 boundary",
        "allocate",
        "} else if n <= crate::config::FIB_DIRECT_LIMIT - crate::config::FIB_DIAGNOSTIC {",
        "} else if n < crate::config::FIB_DIRECT_LIMIT - crate::config::FIB_DIAGNOSTIC {",
    ),
    Mutant::new(
        "rank truncates instead of rounding up",
        "allocate",
        "crate::topology::RANKS[(n + crate::config::FIB_DIAGNOSTIC).div_ceil(FIB_UNIT)];",
        "crate::topology::RANKS[(n + crate::config::FIB_DIAGNOSTIC) / FIB_UNIT];",
    ),
];

/// The hand-authored rounds, kept apart from the generated catalogue on purpose.
pub fn all() -> Vec<&'static Round> {
    vec![&ALLOC]
}

/// Mutants in the hand-authored rounds. Kept separate from the generated `TOTAL` so the parity check stays a
/// check on the port and nothing else.
pub const TOTAL: usize = ALLOC_MUTANTS.len();
