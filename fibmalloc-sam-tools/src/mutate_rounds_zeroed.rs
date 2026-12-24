//! Row 5 candidate: the ZEROED rounds. Hand-authored, and deliberately **not** registered in
//! `mutate_rounds::all()`, for the same reasons as `mutate_rounds_alloc.rs` (that module is the ported
//! 377-mutant catalogue, pinned at one round per retired harness by
//! `check_catalogue_covers_every_retired_round_sam`).
//!
//! # Why this round, and what gap it closes
//!
//! The dashboard scored row 5 at 50 because zeroing existed only at the facade: the requested layout size was
//! cleared, while upstream's `salloc` clears the whole granted chunk (`malloc.hpp:220`, `bzero(mem.ptr,
//! mem.len)`). The fix added the core mechanism `Arena::push_zeroed` (`arena.rs:7516`, body `:7516`-`:7545`,
//! keys `[arena-push-zeroed-1..6]`) and routed `alloc_zeroed` through `alloc_zeroed_in`
//! (`fibmalloc/src/lib.rs:325`-`:356`). No existing round touches either: `mutate_rounds.rs`, `..._alloc`,
//! `..._free` and `..._resize` declare only `arena.rs` and `arena_test.rs` as their files, and none has a target
//! whose signature is `push_zeroed` or `alloc_zeroed_in`. So the claim "the grant is zeroed, not the request" had
//! witnesses but no sweep behind it.
//!
//! # Two rounds, because the battery is two packages
//!
//! `Runner::default` runs `cargo test -p fibmalloc-core --lib` (`mutate.rs`). The core witness lives
//! in `arena_test.rs`, so that battery is right for `ZEROED`. The facade witnesses are the `fibmalloc` lib tests
//! and the two UC-10 integration binaries, which are a different package and a different target, so they get
//! `ZEROED_FACADE` and its own `Runner` in the battery. `Round` carries no package field, so this split is the only
//! shape in which both halves can be swept honestly; one filter list cannot see both, and a run that matches
//! nothing is reported invalid by the classifier (`mutate.rs`), which is the outcome a merged round
//! would produce for half its mutants.
//!
//! # Anchor discipline
//!
//! Every `old` below was measured to occur exactly once inside its target's body before being written
//! (`arena.rs:7516`-`:7545`; `fibmalloc/src/lib.rs:325`-`:356`), and `zeroed_anchors_are_unique_within_scope_sam`
//! re-checks that against the current source. The rule exists because an earlier draft of this sweep keyed its
//! core anchor on `fn push_zeroed` and matched nothing: the method is `pub fn push_zeroed`, so every core mutant
//! would have been skipped and the tally would have printed `killed=0 survived=0` as if the sweep had run.
//!
//! Two anchors are unique only *within* a scope, which is what `apply_mutant` respects - it resolves
//! `Mutant::target` and applies inside that span (`mutate.rs`):
//!
//! - `return Chunk::EMPTY;` occurs 13 times in `arena.rs`, once in the `push_zeroed` body.
//! - `if c.ptr.is_null() {` occurs once in the `push_zeroed` body and twice in `lib.rs`, once in
//!   `alloc_zeroed_in`.
//! - `c.len >= need,` occurs twice in `lib.rs` (`:297` in `alloc_in`, `:345` here), once in the body.
//!
//! # Predictions, and why nothing is labelled `equiv`
//!
//! Read off the witnesses before any sweep ran; each names the check expected to fire:
//!
//! - `grant not cleared`, `clear the request not the grant` - the core witness asserts
//!   `whole.iter().all(|&b| b == 0)` over `g.len` and was already measured failing with 16 dirty bytes behind a
//!   48-byte request into a 64-byte grant. Expected KILLED.
//! - `clear half the grant`, `clear one page of the grant`, `clear one byte past the grant` - each leaves a dirty
//!   tail inside the committed extent, which the core witness and the matrix's
//!   `every_rung_clears_the_committed_extent_after_reuse` both count. The `+ 1` case is the genuinely uncertain
//!   one: whether the byte past a grant belongs to a *live* block depends on run layout, which is an argument
//!   about inputs rather than about a constant, so it stays unlabelled and the sweep decides.
//!   `zeroing_a_grant_leaves_its_live_neighbours_intact` is the witness written for that case.
//! - `grant source returns empty` - makes every zeroed request answer `Chunk::EMPTY`, so
//!   `assert_eq!(g.ptr, c.ptr, "the reuse arm returns the same block")` fails. Expected KILLED.
//! - `null guard dropped` - writes through a null pointer, which is a crash rather than a failed assert. Under
//!   `Classify::Runtime` a mid-run crash counts as a kill, but whether libtest reports a `test result:` line
//!   after it is a property of the runner, not of the code, so it is left unlabelled.
//! - `route to the unzeroed push` (facade) - the facade witness
//!   `alloc_zeroed_clears_the_whole_grant_not_just_the_request` reuses an 8184-byte block for a 5500-byte request
//!   and expects the 2684 committed bytes past the request to be zero; it was measured failing with 2684 dirty
//!   bytes against the pre-fix code, which is this same edit made at the facade.
//! - `zero-size guard removed`, `empty layout answers null`, `null grant reported as a block`,
//!   `grant extent assertion reversed` - each breaks a documented answer that
//!   `oversized_and_zero_requests_keep_their_documented_answers`, `zero_size_block_round_trips_without_touching_memory`,
//!   or the `debug_assert!` itself already states. The last is included because an assertion that never fires is
//!   not evidence: reversing it has to be visible.
//!
//! No mutant is claimed unkillable by any input, so `Mutant::count_equiv` is 0 across both rounds. A survivor is
//! a gap in the battery and gets a witness, not a label.

use super::mutate::{Classify, FileSpec, Mutant, Round, Target};

const ARENA: FileSpec = FileSpec {
    key: "arena",
    path: "fibmalloc-core/src/arena.rs",
};

const FACADE: FileSpec = FileSpec {
    key: "facade",
    path: "fibmalloc/src/lib.rs",
};

/// The core mechanism: the zeroing pass and the grant it is handed. Scoped by signature, never by line number, so
/// the round survives `arena.rs` growing. The trailing ` {` is load-bearing: `fn_span` compares the trimmed line
/// for equality and then seeks the brace on it.
pub const ZEROED_CORE_TARGETS: &[Target] = &[Target::body(
    "push_zeroed",
    0,
    "pub fn push_zeroed(&mut self, n: usize) -> Chunk {",
)];

/// The core battery: `Arena::push_zeroed`'s own witness in `arena_test.rs:11095`.
pub static ZEROED: Round = Round {
    name: "zeroed",
    files: &[ARENA],
    targets: ZEROED_CORE_TARGETS,
    filters: &["push_zeroed_"],
    classify: Classify::Runtime,
    neuter: None,
    mutants: ZEROED_CORE_MUTANTS,
};

pub const ZEROED_CORE_MUTANTS: &[Mutant] = &[
    // ------------------------------------------------------ the zeroing pass, `arena.rs:7547`
    Mutant::new(
        "grant not cleared",
        "push_zeroed",
        "unsafe { core::slice::from_raw_parts_mut(c.ptr, c.len) }.fill(0);",
        "",
    ),
    Mutant::new(
        "clear the request not the grant",
        "push_zeroed",
        "core::slice::from_raw_parts_mut(c.ptr, c.len)",
        "core::slice::from_raw_parts_mut(c.ptr, n)",
    ),
    Mutant::new(
        "clear half the grant",
        "push_zeroed",
        "core::slice::from_raw_parts_mut(c.ptr, c.len)",
        "core::slice::from_raw_parts_mut(c.ptr, c.len / 2)",
    ),
    // ------------------------------------------------------ the grant source, `arena.rs:7520`
    Mutant::new(
        "grant source returns empty",
        "push_zeroed",
        "let c = self.push(n);",
        "let c = Chunk::EMPTY;",
    ),
    // ------------------------------------------------------ the write guard, `arena.rs:7530`
    Mutant::new(
        "null guard dropped",
        "push_zeroed",
        "if c.ptr.is_null() {",
        "if false {",
    ),
];

/// The facade route: the promise is delivered only if `alloc_zeroed_in` asks the core for a zeroed grant and
/// hands back what the core committed.
const ZEROED_FACADE_TARGETS: &[Target] = &[Target::body(
    "alloc_zeroed_in",
    0,
    "pub fn alloc_zeroed_in(arena: &mut Arena, layout: Layout) -> *mut u8 {",
)];

/// The facade battery: the `fibmalloc` lib tests plus the UC-10 integration witnesses. The battery sets
/// `Runner::pkg = "fibmalloc"` and `Runner::lib = false` for this round, and the `lib = false` part is the whole
/// point: a first sweep ran `--lib` only, which excludes `fibmalloc/tests/` entirely, so the matrix never saw a
/// single mutant and three facade mutants survived on a battery that had not looked at them.
pub static ZEROED_FACADE: Round = Round {
    name: "zeroed-facade",
    files: &[FACADE],
    targets: ZEROED_FACADE_TARGETS,
    filters: &[
        "alloc_zeroed",
        "zero_size",
        "oversized_and_zero",
        "object_array",
        "mass_calloc",
        "every_rung",
        "an_aligned_zeroed",
        "zeroing_a_grant",
        "uc10_calloc",
    ],
    classify: Classify::Runtime,
    neuter: None,
    mutants: ZEROED_FACADE_MUTANTS,
};

const ZEROED_FACADE_MUTANTS: &[Mutant] = &[
    // ------------------------------------------------------ the route, `lib.rs:338`
    Mutant::new(
        "route to the unzeroed push",
        "alloc_zeroed_in",
        "let c: Chunk = arena.push_zeroed(need);",
        "let c: Chunk = arena.push(need);",
    ),
    // ------------------------------------------------------ the empty-layout answer, `lib.rs:326`-`:331`
    Mutant::new(
        "zero-size guard removed",
        "alloc_zeroed_in",
        "if layout.size() == 0 {",
        "if false {",
    ),
    Mutant::new(
        "empty layout answers null",
        "alloc_zeroed_in",
        "return dangling(layout);",
        "return core::ptr::null_mut();",
    ),
    // ------------------------------------------------------ the failed-grant answer, `lib.rs:339`
    Mutant::new(
        "null grant reported as a block",
        "alloc_zeroed_in",
        "if c.ptr.is_null() {",
        "if false {",
    ),
    // ------------------------------------------------------ the invariant check, `lib.rs:345`
    Mutant::new(
        "grant extent assertion reversed",
        "alloc_zeroed_in",
        "c.len >= need,",
        "c.len <= need,",
    ),
];

/// Mutant width claims, judged by the *breadth* battery instead of the core unit witness.
///
/// The core witness cannot decide these two, and the reason is arithmetic rather than a matter of luck: its grant
/// is 64 bytes (`assert_eq!(g.len, 64)`), so `4096usize.min(c.len)` evaluates to `c.len` and the one-page mutant is
/// the identity at that input; and a `c.len + 1` clear writes one byte that the witness never reads, because it
/// asserts over `g.len` only. What can see them is a battery holding grants wider than a page next to live
/// neighbours, which is what the UC-10 matrix measures (a 65536-byte request grants 86008 bytes; 8192 grants
/// 12280), so this round edits the core file and runs the matrix.
pub static ZEROED_EDGE: Round = Round {
    name: "zeroed-edge",
    files: &[ARENA],
    targets: ZEROED_EDGE_TARGETS,
    filters: &[
        "every_rung",
        "zeroing_a_grant",
        "object_array",
        "mass_calloc",
        "an_aligned_zeroed",
        "uc10_calloc",
        "alloc_zeroed",
    ],
    classify: Classify::Runtime,
    neuter: None,
    mutants: ZEROED_EDGE_MUTANTS,
};

const ZEROED_EDGE_TARGETS: &[Target] = &[Target::body(
    "push_zeroed",
    0,
    "pub fn push_zeroed(&mut self, n: usize) -> Chunk {",
)];

const ZEROED_EDGE_MUTANTS: &[Mutant] = &[
    Mutant::new(
        "clear one page of the grant",
        "push_zeroed",
        "core::slice::from_raw_parts_mut(c.ptr, c.len)",
        "core::slice::from_raw_parts_mut(c.ptr, 4096usize.min(c.len))",
    ),
    Mutant::new(
        "clear one byte past the grant",
        "push_zeroed",
        "core::slice::from_raw_parts_mut(c.ptr, c.len)",
        "core::slice::from_raw_parts_mut(c.ptr, c.len + 1)",
    ),
];

/// The two width edits, judged by the level-0 scenario rather than the facade matrix.
///
/// This is the core-altitude half of the width claim, and it existed as a gap first: `ZEROED_EDGE` judges
/// "clear one page" and "clear one byte past the grant" through `fibmalloc/tests/uc10_calloc_matrix_sam.rs`, so
/// the evidence that the *core* clears its whole grant came from a battery in another crate. The scenario now in
/// `fibmalloc-core/tests/uc_slice_test.rs` asks for 5000 bytes, which is not a rung, so the committed extent
/// measures above a page and wider than the request: a one-page clear leaves bytes the scenario reads, in the
/// core's own test file, with no facade between the two.
///
/// Single oracle for the same reason as `ZEROED_SCENARIO`: the filter names only the scenario, because cargo stops
/// at the first failing test target and a lib-target match would mask it.
pub static ZEROED_WIDTH_CORE: Round = Round {
    name: "zeroed-width-core",
    files: &[ARENA],
    targets: ZEROED_EDGE_TARGETS,
    filters: &["uc10_zeroed"],
    classify: Classify::Runtime,
    neuter: None,
    mutants: ZEROED_EDGE_MUTANTS,
};

/// The same five core edits, judged by the level-1 core matrix rather than by the level-0 scenario.
///
/// This round exists because the row's breadth evidence was all at the crust before it: `ZEROED_EDGE` judges
/// width through `fibmalloc/tests/uc10_calloc_matrix_sam.rs`, so nothing measured how the *core* battery
/// discriminates. The oracle is `fibmalloc-core/tests/uc10_zeroed_test.rs` (7 cases), entered with
/// `--test uc10_zeroed_test` so the matrix binary is the only target cargo can fail on.
///
/// The filters name the cases individually instead of sharing one prefix, and that is deliberate: a
/// broad substring like `uc10` would also reach the level-0 scenario in a different target, which is the
/// masking already got wrong twice. `zeroed_matrix_filters_reach_only_the_matrix_sam` pins both
/// halves of the requirement - every filter matches a case in the matrix file, and none matches anything
/// under `src/`.
///
/// The last filter is here for a different reason than the other six. `no_grant_is_a_null_pointer_with_a_nonzero_length`
/// does not kill anything - it pins the premise that makes the surviving `null guard dropped` mutant harmless to
/// behaviour: no reachable grant is ever (null, length > 0), so the only write the mutant can reach is
/// `write_bytes(null, 0, 0)`. Measured 2026-12-24: the mutant survives every runtime battery *and* miri. That is
/// not an equivalence, because rustc states a null pointer is an invalid argument to `write_bytes` even when no
/// bytes are written, so the mutant is unsound while being behaviour-indistinguishable. It stays a gap, and
/// `docs-sam/fibmalloc-test-harness-sam.md` ("Row 5 breadth at core altitude") carries the measurement.
pub static ZEROED_CORE_MATRIX: Round = Round {
    name: "zeroed-core-matrix",
    files: &[ARENA],
    targets: ZEROED_CORE_TARGETS,
    filters: &[
        "every_rung_clears_its_committed_extent",
        "zeroed_grant_width_matches",
        "object_array_totals_clear",
        "mass_zeroed_grants_stay_zero",
        "zeroing_a_grant_leaves_live_neighbour",
        "degenerate_zeroed_requests_answer",
        "no_grant_is_a_null_pointer_with_a_nonzero",
    ],
    classify: Classify::Runtime,
    neuter: None,
    mutants: ZEROED_CORE_MUTANTS,
};

/// The interpreter tier: one edit, judged by Miri rather than by a hardware run.
///
/// This round is why `src/bin/fib-miri-sam.rs` exists. `Runner::args` hardcodes the leading `"test"`
/// (`mutate.rs`), so no `extra` value can put `miri` in front of it, and the build also
/// needs an empty `RUSTFLAGS` because the target-scoped flags in `.cargo/config.toml` carry
/// `-C instrument-coverage`, which Miri cannot build against.
///
/// Why the interpreter and not another runtime battery: `null guard dropped` was invisible to every
/// runtime oracle for most of this row's life, because the only write the mutant can reach has length
/// zero. Measured 2026-12-24 on the raw form (`write_bytes(c.ptr, 0, c.len)`), it survived the core
/// unit witness, the level-0 scenario, both breadth matrices, the facade matrix, and the Miri tier,
/// while rustc documents a null base as an invalid `write_bytes` argument regardless of length: the
/// mutant was unsound and undetected at once. Expressing the same write through
/// `core::slice::from_raw_parts_mut` moved it into a checked contract, and this round is the durable
/// half of that claim. A debug runtime run also catches it now, through std's own precondition check,
/// and a release run does not, because that check is compiled out - see the release rows in
/// `docs-sam/fibmalloc-progress-evidence-sam.md`. The interpreter is the detector that does not depend
/// on a profile, so it is the one recorded as the kill.
///
/// The filter names the tier's single test exactly rather than by prefix, for the reason already
/// pinned by `zeroed_matrix_filters_reach_only_the_matrix_sam`: the sweep reads one target's result,
/// and a filter that reaches a second target reads whichever fails first.
pub static ZEROED_MIRI: Round = Round {
    name: "zeroed-miri",
    files: &[ARENA],
    targets: ZEROED_CORE_TARGETS,
    filters: &["zeroed_null_answer_writes_through_no_pointer"],
    classify: Classify::Runtime,
    neuter: None,
    mutants: ZEROED_MIRI_MUTANTS,
};

/// The guard edit, by itself. A name shared with `ZEROED_CORE_MUTANTS` is deliberate: this is the
/// same edit judged by a different oracle, which is what makes it a second battery rather than a
/// second mutant.
const ZEROED_MIRI_MUTANTS: &[Mutant] = &[Mutant::new(
    "null guard dropped",
    "push_zeroed",
    "if c.ptr.is_null() {",
    "if false {",
)];

/// The hand-authored row 5 rounds, kept apart from the generated catalogue on purpose.
pub fn all() -> Vec<&'static Round> {
    vec![
        &ZEROED,
        &ZEROED_FACADE,
        &ZEROED_EDGE,
        &ZEROED_SCENARIO,
        &ZEROED_WIDTH_CORE,
        &ZEROED_CORE_MATRIX,
        &ZEROED_MIRI,
    ]
}

/// The same five core edits, judged by the level-0 scenario alone.
///
/// This round exists to answer one measured question, and it was written before knowing the answer: does
/// `uc10_zeroed_grant_is_cleared_across_its_committed_extent` (`fibmalloc-core/tests/uc_slice_test.rs`) kill what
/// the 64-byte core unit witness does not?
///
/// The filter names *only* the scenario, and that is the whole point of the round being separate. A first draft
/// filtered on `push_zeroed_` as well, which matches the unit witness in `src/arena_test.rs`; the harness runs one
/// `cargo test` per mutant and cargo stops at the first failing target, so the lib target failed, the integration
/// binary never ran, and the sweep reported the unit witness's four kills a second time while claiming to measure
/// the scenario. Same filter twice is not a second oracle. With the scenario alone, the lib target matches nothing,
/// passes vacuously, and `tests/uc_slice_test` is genuinely executed.
///
/// The scenario asks for 5000 bytes, which is not a Fibonacci rung, so the committed extent measures wider than the
/// request and above a page: a short clear leaves a byte it reads.
pub static ZEROED_SCENARIO: Round = Round {
    name: "zeroed-scenario",
    files: &[ARENA],
    targets: ZEROED_CORE_TARGETS,
    filters: &["uc10_zeroed"],
    classify: Classify::Runtime,
    neuter: None,
    mutants: ZEROED_CORE_MUTANTS,
};

/// Mutant sweeps across the row 5 rounds, kept separate from the generated `TOTAL` so the catalogue parity check stays a
/// check on the port. Rounds deliberately re-apply edits that another round also makes, each against a different
/// battery: `ZEROED_EDGE` re-applies two width edits judged by the facade matrix, `ZEROED_SCENARIO` re-applies all
/// five core edits judged by the level-0 scenario, `ZEROED_CORE_MATRIX` re-applies the same five judged by the
/// level-1 core matrix, and `ZEROED_MIRI` re-applies the guard edit judged by the interpreter. So this counts
/// *sweeps*, not distinct edits, and the check below pins the arithmetic so the overlap stays stated rather than
/// silent. Distinct edits are twelve: five core, five facade, two width.
pub const TOTAL: usize = ZEROED_CORE_MUTANTS.len() * 3
    + ZEROED_FACADE_MUTANTS.len()
    + ZEROED_EDGE_MUTANTS.len() * 2
    + ZEROED_MIRI_MUTANTS.len();
