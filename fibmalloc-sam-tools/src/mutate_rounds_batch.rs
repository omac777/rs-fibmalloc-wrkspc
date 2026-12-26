//! Hand-authored row 13 (UC-14) BATCH rounds: `Arena::push` (the batch mechanism) and the facade entry points
//! `balloc_in` / `fetch_in` / `retire_in` / `pointer_to_grant`. Structured like [`crate::mutate_rounds_prewarm`]
//! (row 8): one table per battery, and every claim below is either a source fact with a line reference or a
//! measurement written into `evidence-sam/batch-*.txt` by the live sweeps this module drives.
//!
//! # Scope
//!
//! Row 1/alloc owns `Arena::allocate`, row 2/free owns `Arena::pop` / `Arena::ts_pop` / `Arena::release`, row
//! 6/zeroed owns `Arena::push_zeroed`. Nothing here edits those bodies. Every core/scenario/matrix edit sits
//! inside `Arena::push` (arena.rs 6751-6907); the facade edits sit inside the four entry points the row names,
//! including `pointer_to_grant`'s own body (lib.rs 231-233, which forwards to `tag_word`) - row 13's pointer
//! route, not row 2's release path.
//!
//! # Why the row needs a table per battery
//!
//! Row 8 rode one edit list through three batteries. Row 13 cannot, because its batteries are not nested by
//! reach, and which edits are live is not the same question at each. All of the following were measured by
//! hand-applying the edit and running the battery (each round's live sweep re-measures them and writes the
//! report next to this file):
//!
//! * the armed hot slot (`if self.state.hot.available`, arena.rs 6770) is entered only when `hot_pop` has armed
//!   it, and `hot_pop` is test-only with exactly two committed callers, both in arena_test. In the scenario and
//!   matrix batteries `hot.available` is therefore false at every `push`, so the *body* of the hot arm (the reuse
//!   predicate, the release write, the spill call) is unreachable there while the arm's *entry test* is live: the
//!   same arm's statements are kills in the unit battery and equivalences at the integration batteries, and
//!   inverting the entry test is a kill everywhere. `hot availability test inverted` was measured failing the
//!   scenario battery and four matrix cells.
//! * the hot magazine route (arena.rs 6835) is never filled in an integration battery: with the whole route
//!   deleted (`if false {`), the scenario passed (1 test) and the matrix passed (9 tests) while the unit battery's
//!   `push_reuses_the_hot_slot_then_spills_to_the_magazine` failed on `the spilled slot came back from the
//!   magazine`. Dropping the companion `!empty()` guard is the opposite shape and was measured *killing* both
//!   integration batteries (`Magazine::take`'s `assert_ne!(self.bits, 0, "take() on an empty batch magazine")`,
//!   runs.rs 773). The pair is what the row's honest integration claim rests on: the route has a witness at both
//!   levels, and it is not the same witness.
//! * the class-table index (arena.rs 6830) is killed at the unit battery and the matrix (c02's 1..400 overshoot
//!   census moves off (387, 399), c03's whole-span grid rule, and the unit battery's own `push_reuses_the_hot_slot...`
//!   on the `mag` half of the entry), and is an equivalence only at the scenario (whose four requests answer the
//!   same either way).
//! * the whole-tier bound is a profile-wide equivalence in every battery: measured survivor at the unit battery
//!   (no test there asks exactly `FIB_DIRECT_LIMIT`) *and* at both integration batteries (measured in this row's
//!   evidence files). The premise is the shipped `FIB_DIAGNOSTIC == 0`: `push`'s whole-tier arm and `allocate`'s
//!   direct-limit arm meet at the same bound (`FIB_DIRECT_LIMIT - FIB_DIAGNOSTIC == FIB_DIRECT_LIMIT`) and both
//!   drain the same `parked[ri]` list, so `n == FIB_DIRECT_LIMIT` produces the same chunk whether the tier arm is
//!   entered at push or falls through to allocate. A `DOCTOR` profile would separate them; the shipped profile
//!   does not, so this is an honest equivalence, not a battery blind spot.
//!
//! # Verdict policy
//!
//! An `[equiv]` is recorded only where the equivalence is *why* the edit belongs to that battery, and each one
//! names its premise: a hand-measured survivor (the round's own evidence file records the SURVIVED verdict), or
//! a source fact `batch_equiv_premises_stay_true_sam` re-reads (the rank table's end, the absence of a `hot_pop`
//! caller in an integration battery). Nothing in this module carries a `[compile]` label. `Classify::WithCompile`
//! is set for uniformity with rows 7/8/9 and for the classifier's build-failure hygiene (a mutant that stops the
//! battery building is reported, not counted as a kill); `batch_no_compile_claims_sam` asserts the count stays zero
//! so a future unverified compile claim fails the static tier instead of inflating the row. The laundering
//! arm's const-falseness is carried as a *runtime* witness: forcing the test live makes every `push` hit the
//! `debug_assert!(false, ...)` inside the block, and the pin is asserted by the committed
//! `batch_matrix_shipped_profile_sam`.
//!
//! # Sweeps
//!
//! 52 live sweeps: 14 core + 14 scenario + 14 matrix + 10 facade. Distinct edits are twenty-four (14 push edits
//! + 10 facade edits) because an edit whose verdict differs by battery is deliberately re-run at each reach that
//! decides it; that re-run is the row's cross-level evidence, not padding. Twenty sweeps across the row record
//! equivalences and thirty-two record runtime kills; the split is asserted from the tables in
//! `batch_expectations_are_recorded_sam`, and each equivalence names a premise that
//! `batch_equiv_premises_stay_true_sam` re-reads from the current sources.

use crate::mutate::{Classify, FileSpec, Mutant, Round, Target};

/// The core arena. Every core/scenario/matrix edit lands inside `Arena::push`.
pub const CORE: FileSpec = FileSpec {
    key: "core",
    path: "fibmalloc-core/src/arena.rs",
};

/// The facade, where the batch entry points live.
pub const FACADE: FileSpec = FileSpec {
    key: "facade",
    path: "fibmalloc/src/lib.rs",
};

/// The one core scope. `pub fn push(&mut self, n: usize) -> Chunk {` is file-unique (measured once, arena.rs
/// 6751), unlike the `push_zeroed` signature and `push` doc near-misses row 6 had to scope around.
pub const BATCH_PUSH_TARGETS: &[Target] = &[Target::body(
    "push",
    0,
    "pub fn push(&mut self, n: usize) -> Chunk {",
)];

/// The four facade scopes. Every anchor below is unique *within its scope* (asserted by
/// `batch_anchors_are_unique_within_scope_sam`); two of them are not unique file-wide (`if size == 0 {` appears
/// once but `if p.is_null() {` appears three times in lib.rs, in `dealloc_in`, in `usable_size`-adjacent code and
/// in `retire_in`), which is exactly what the scope is for.
pub const BATCH_FACADE_TARGETS: &[Target] = &[
    Target::body(
        "balloc",
        0,
        "pub fn balloc_in(arena: &mut Arena, size: usize) -> Chunk {",
    ),
    Target::body(
        "fetch",
        0,
        "pub fn fetch_in(arena: &mut Arena, size: usize) -> Chunk {",
    ),
    Target::body(
        "retire",
        0,
        "pub unsafe fn retire_in(arena: &mut Arena, p: *mut u8) -> bool {",
    ),
    Target::body(
        "p2g",
        0,
        "pub fn pointer_to_grant(p: *const u8) -> *mut u8 {",
    ),
];

/// The fourteen edits inside `Arena::push`, judged by the core unit battery (the nine committed `push_*` /
/// `hot_pop_*` / `spill_hot_*` / `pop_after_*` tests named in `BATCH_CORE_FILTERS`). Twelve runtime kills, two
/// measured equivalences: the rank bound beyond the table's end, and the whole-tier bound (a shipped-profile
/// equivalence, since `FIB_DIAGNOSTIC == 0` makes `allocate`'s direct bound coincide with this arm's and both
/// drain the same parked list). The hot-arm statements and the class-table index *are* live here, which is the
/// row's asymmetry: the hot statements are labelled equivalences at the two integration batteries, and the
/// class index is an equivalence only at the scenario.
pub const BATCH_CORE_MUTANTS: &[Mutant] = &[
    // The small-tier gate. `push_refuses_zero_and_falls_through_on_a_queue_miss` asserts the zero answer, and
    // `push_reenters_the_gate_it_narrowed` asserts a 48-byte request answers 48 from the shortened class slot.
    Mutant::new(
        "small-tier zero guard dropped",
        "push",
        "if n != 0 && n < FIB_UNIT {",
        "if n < FIB_UNIT {",
    ),
    Mutant::new(
        "small-tier bound widened to every size",
        "push",
        "if n != 0 && n < FIB_UNIT {",
        "if n != 0 {",
    ),
    // The hot arm. This entry test was hand-applied and run against the unit battery before the table was
    // written: `push_reuses_the_hot_slot_then_spills_to_the_magazine` died on the debug assertion inside the arm.
    Mutant::new(
        "hot availability test inverted",
        "push",
        "if self.state.hot.available {",
        "if !self.state.hot.available {",
    ),
    Mutant::new(
        "reuse window flipped",
        "push",
        "cap.wrapping_sub(n) <= n / 2 + 31",
        "cap.wrapping_sub(n) >= n / 2 + 31",
    ),
    Mutant::new(
        "reuse arm forgets to release the slot",
        "push",
        "self.state.hot.available = false;",
        ";",
    ),
    // Hand-measured: deleting the spill call fails `push's [arena-push-8] spill parked c in its magazine` in
    // `push_spills_a_too_big_hot_block_before_serving_a_cached_slot`. This kill was not free: the original
    // eight-test filter let the edit survive even the *whole* 425-test unit battery, because a too-big request
    // that falls through to `allocate` gets its hot slot spilled by the redundant flush inside `take_slot`/
    // `whole` anyway. The witness isolates push's own call by serving the request from the cached-slot route,
    // the only branch that returns without touching `take_slot`.
    Mutant::new(
        "spill on the too-big request dropped",
        "push",
        "self.state.spill_hot();",
        ";",
    ),
    // The route itself is *live* here: `push_reuses_the_hot_slot_then_spills_to_the_magazine` asserts `the spilled
    // slot came back from the magazine`, so a deleted route is a unit kill, while the same edit is an `[equiv]` at
    // both integration batteries (a hand-measured survivor there).
    Mutant::new(
        "cached-slot route removed",
        "push",
        "if mag < self.state.recent.len() && !self.state.recent[mag].empty() {",
        "if false {",
    ),
    Mutant::new(
        "empty-magazine guard dropped",
        "push",
        "if mag < self.state.recent.len() && !self.state.recent[mag].empty() {",
        "if mag < self.state.recent.len() {",
    ),
    // Hand-measured: deleting the rank arm fails `push took the parked run` in
    // `push_takes_a_parked_whole_run_for_a_rank_request`.
    Mutant::new(
        "parked-run re-serve guard never taken",
        "push",
        "if ri < RANK_COUNT {",
        "if false {",
    ),
    Mutant::new(
        "parked-run re-serve bound test deleted",
        "push",
        "if ri < RANK_COUNT {",
        "if true {",
    )
    .equiv(),
    // A profile-wide equivalence, measured survivor in the unit battery. Same edit, same answer at every
    // battery (scenario and matrix carry it as an equivalence too): with `FIB_DIAGNOSTIC == 0` the tier arm
    // this edit narrows and `allocate`'s direct-limit arm coincide at `FIB_DIRECT_LIMIT`, both consulting the
    // same `parked[ri]` list, so dropping the boundary from the arm only changes *which* function serves the
    // request, never the answer. `batch_equiv_premises_stay_true_sam` re-reads that coincidence from config.
    Mutant::new(
        "whole-tier bound one rung short",
        "push",
        "} else if (FIB_UNIT..=crate::config::FIB_DIRECT_LIMIT).contains(&n) {",
        "} else if (FIB_UNIT..=(crate::config::FIB_DIRECT_LIMIT - 1)).contains(&n) {",
    )
    .equiv(),
    Mutant::new(
        "fall-through tail answers nothing",
        "push",
        "self.allocate(n)",
        "Chunk::EMPTY",
    ),
    // Measured kill in the unit battery, contrary to the original pre-registration (which labelled this
    // `[equiv]` after hand work that checked only the scenario). The live sweep killed it: with the index
    // halved, `push_reuses_the_hot_slot_then_spills_to_the_magazine` fails `the spilled slot came back from
    // the magazine`, because the magazine the spill stores into and the one the re-serve reads are keyed by
    // the shifted entry. The matrix kills it too (c02's census); the scenario still survives (its requests
    // are `1` and unit-and-above sizes, where the shifted index is never consulted or lands on one entry).
    Mutant::new(
        "class table index granularity halved",
        "push",
        "let entry_meta = crate::runs::CLASSES_BY_SIZE[(n - 1) / 32];",
        "let entry_meta = crate::runs::CLASSES_BY_SIZE[(n - 1) / 16];",
    ),
    Mutant::new(
        "laundering arm forced live",
        "push",
        "if const { crate::config::LAUNDER } {",
        "if true {",
    ),
];

/// The core unit battery: the `push` family, the two tests that arm the hot slot, and the two spill tests. Every
/// name is a committed test in `fibmalloc-core/src/arena_test.rs` (module-anchored, as the other rows anchor
/// theirs), and each round's live sweep runs exactly these nine.
pub const BATCH_CORE_FILTERS: &[&str] = &[
    "arena_test::push_reuses_the_hot_slot_then_spills_to_the_magazine",
    "arena_test::push_spills_a_too_big_hot_block_before_serving_a_cached_slot",
    "arena_test::push_takes_a_parked_whole_run_for_a_rank_request",
    "arena_test::push_refuses_zero_and_falls_through_on_a_queue_miss",
    "arena_test::push_reenters_the_gate_it_narrowed",
    "arena_test::hot_pop_accepts_only_the_outstanding_slot",
    "arena_test::pop_after_hot_pop_is_refused_before_the_hot_clear",
    "arena_test::spill_hot_empties_the_slot_and_clears_hot",
    "arena_test::spill_hot_on_an_empty_slot_is_a_no_op",
];

/// `batch-core`.
pub static BATCH_CORE: Round = Round {
    name: "batch-core",
    files: &[CORE],
    targets: BATCH_PUSH_TARGETS,
    filters: BATCH_CORE_FILTERS,
    classify: Classify::WithCompile,
    neuter: None,
    mutants: BATCH_CORE_MUTANTS,
};

/// The fourteen edits judged by the level-0 scenario (`fibmalloc-core/tests/uc14_batch_scenario_sam.rs`, one
/// committed test). Eight runtime kills, six measured equivalences: the three statements of the hot arm the
/// battery never enters (plus its release write), the class index (a hand-measured survivor: the scenario's four
/// requests answer the same either way), and the rank bound beyond the table's end.
pub const BATCH_SCENARIO_MUTANTS: &[Mutant] = &[
    Mutant::new(
        "small-tier zero guard dropped",
        "push",
        "if n != 0 && n < FIB_UNIT {",
        "if n < FIB_UNIT {",
    ),
    Mutant::new(
        "small-tier bound widened to every size",
        "push",
        "if n != 0 && n < FIB_UNIT {",
        "if n != 0 {",
    ),
    Mutant::new(
        "hot availability test inverted",
        "push",
        "if self.state.hot.available {",
        "if !self.state.hot.available {",
    ),
    // Dead at this battery for the reachability reason in the module header: the integration batteries never arm
    // the hot slot, so the body of the arm - the reuse predicate, its release write, and the spill call - is
    // unreachable. Measured: `spill on the too-big request dropped` applied, scenario battery passed.
    Mutant::new(
        "reuse window flipped",
        "push",
        "cap.wrapping_sub(n) <= n / 2 + 31",
        "cap.wrapping_sub(n) >= n / 2 + 31",
    )
    .equiv(),
    Mutant::new(
        "reuse arm forgets to release the slot",
        "push",
        "self.state.hot.available = false;",
        ";",
    )
    .equiv(),
    Mutant::new(
        "spill on the too-big request dropped",
        "push",
        "self.state.spill_hot();",
        ";",
    )
    .equiv(),
    // Hand-measured survivor here (`test result: ok. 1 passed`), kill in the unit battery.
    Mutant::new(
        "cached-slot route removed",
        "push",
        "if mag < self.state.recent.len() && !self.state.recent[mag].empty() {",
        "if false {",
    )
    .equiv(),
    // Hand-measured kill here: `test UC-14: the small tier must answer`.
    Mutant::new(
        "empty-magazine guard dropped",
        "push",
        "if mag < self.state.recent.len() && !self.state.recent[mag].empty() {",
        "if mag < self.state.recent.len() {",
    ),
    Mutant::new(
        "parked-run re-serve guard never taken",
        "push",
        "if ri < RANK_COUNT {",
        "if false {",
    ),
    Mutant::new(
        "parked-run re-serve bound test deleted",
        "push",
        "if ri < RANK_COUNT {",
        "if true {",
    )
    .equiv(),
    // Measured survivor here (`test result: ok. 1 passed`). A profile-wide equivalence: with
    // `FIB_DIAGNOSTIC == 0` the whole-tier arm and `allocate`'s direct-limit arm coincide at `FIB_DIRECT_LIMIT`
    // and drain the same `parked[ri]`, so a `push(FIB_DIRECT_LIMIT)` that falls through to `allocate` still
    // answers 364_544. The scenario's `assert_eq!(big.len, 364_544)` therefore holds under the edit.
    Mutant::new(
        "whole-tier bound one rung short",
        "push",
        "} else if (FIB_UNIT..=crate::config::FIB_DIRECT_LIMIT).contains(&n) {",
        "} else if (FIB_UNIT..=(crate::config::FIB_DIRECT_LIMIT - 1)).contains(&n) {",
    )
    .equiv(),
    Mutant::new(
        "fall-through tail answers nothing",
        "push",
        "self.allocate(n)",
        "Chunk::EMPTY",
    ),
    // Hand-measured survivor here (c02's census is what sees it, in the matrix round).
    Mutant::new(
        "class table index granularity halved",
        "push",
        "let entry_meta = crate::runs::CLASSES_BY_SIZE[(n - 1) / 32];",
        "let entry_meta = crate::runs::CLASSES_BY_SIZE[(n - 1) / 16];",
    )
    .equiv(),
    Mutant::new(
        "laundering arm forced live",
        "push",
        "if const { crate::config::LAUNDER } {",
        "if true {",
    ),
];

/// `batch-scenario`: the row's level-0 story, judged by the scenario's one committed test.
pub const BATCH_SCENARIO_FILTERS: &[&str] =
    &["uc14_batch_family_grants_divides_and_returns_whole_spans"];

pub static BATCH_SCENARIO: Round = Round {
    name: "batch-scenario",
    files: &[CORE],
    targets: BATCH_PUSH_TARGETS,
    // The scenario battery is `uc14_batch_scenario_sam`, whose only test cell is the level-0 story.
    filters: BATCH_SCENARIO_FILTERS,
    classify: Classify::WithCompile,
    neuter: None,
    mutants: BATCH_SCENARIO_MUTANTS,
};

/// The fourteen edits judged by the level-1 matrix (`fibmalloc-core/tests/uc14_batch_matrix_sam.rs`). Eight
/// runtime kills, six measured equivalences. The matrix is one of the two batteries that reaches the class table
/// (its c02 census over 1..400 and c03's whole-span rule were both measured failing under the edit, and so was
/// the unit battery's reuse test) and the only one whose c04 cell holds the parked-vs-quarantined premise the
/// facade round's route equivalence rests on.
pub const BATCH_MATRIX_MUTANTS: &[Mutant] = &[
    // Hand-measured kill: c02's census reports (387, 399) and the shifted grid moves it.
    Mutant::new(
        "class table index granularity halved",
        "push",
        "let entry_meta = crate::runs::CLASSES_BY_SIZE[(n - 1) / 32];",
        "let entry_meta = crate::runs::CLASSES_BY_SIZE[(n - 1) / 16];",
    ),
    Mutant::new(
        "small-tier zero guard dropped",
        "push",
        "if n != 0 && n < FIB_UNIT {",
        "if n < FIB_UNIT {",
    ),
    Mutant::new(
        "small-tier bound widened to every size",
        "push",
        "if n != 0 && n < FIB_UNIT {",
        "if n != 0 {",
    ),
    Mutant::new(
        "hot availability test inverted",
        "push",
        "if self.state.hot.available {",
        "if !self.state.hot.available {",
    ),
    Mutant::new(
        "reuse window flipped",
        "push",
        "cap.wrapping_sub(n) <= n / 2 + 31",
        "cap.wrapping_sub(n) >= n / 2 + 31",
    )
    .equiv(),
    Mutant::new(
        "reuse arm forgets to release the slot",
        "push",
        "self.state.hot.available = false;",
        ";",
    )
    .equiv(),
    Mutant::new(
        "spill on the too-big request dropped",
        "push",
        "self.state.spill_hot();",
        ";",
    )
    .equiv(),
    // Hand-measured survivor: all nine cells pass with the route deleted.
    Mutant::new(
        "cached-slot route removed",
        "push",
        "if mag < self.state.recent.len() && !self.state.recent[mag].empty() {",
        "if false {",
    )
    .equiv(),
    // Hand-measured kill: c02 fails on `take() on an empty batch magazine`.
    Mutant::new(
        "empty-magazine guard dropped",
        "push",
        "if mag < self.state.recent.len() && !self.state.recent[mag].empty() {",
        "if mag < self.state.recent.len() {",
    ),
    Mutant::new(
        "parked-run re-serve guard never taken",
        "push",
        "if ri < RANK_COUNT {",
        "if false {",
    ),
    Mutant::new(
        "parked-run re-serve bound test deleted",
        "push",
        "if ri < RANK_COUNT {",
        "if true {",
    )
    .equiv(),
    // Measured survivor: all nine cells pass with the bound narrowed by one rung. A profile-wide equivalence
    // (see the core and scenario notes): c01's ladder rung and c08's round trip still get 364_544 because
    // `allocate` serves `FIB_DIRECT_LIMIT` from the same parked list when the arm declines it.
    Mutant::new(
        "whole-tier bound one rung short",
        "push",
        "} else if (FIB_UNIT..=crate::config::FIB_DIRECT_LIMIT).contains(&n) {",
        "} else if (FIB_UNIT..=(crate::config::FIB_DIRECT_LIMIT - 1)).contains(&n) {",
    )
    .equiv(),
    Mutant::new(
        "fall-through tail answers nothing",
        "push",
        "self.allocate(n)",
        "Chunk::EMPTY",
    ),
    Mutant::new(
        "laundering arm forced live",
        "push",
        "if const { crate::config::LAUNDER } {",
        "if true {",
    ),
];

/// The matrix's nine committed cells. Every name is a `#[test]` in the file and none is `#[ignore]`d
/// (`batch_matrix_has_no_ignored_cells_sam` pins both directions, so a future RSS cell cannot enter a live filter
/// silently and a filter cannot go stale against a renamed cell).
pub const BATCH_MATRIX_FILTERS: &[&str] = &[
    "c01_batch_grants_follow_the_measured_tier_ladder_sam",
    "c02_most_small_requests_answer_as_a_larger_whole_span_sam",
    "c03_the_whole_returned_span_belongs_to_the_caller_sam",
    "c04_parked_and_quarantined_returns_differ_on_the_next_request_sam",
    "c05_the_unit_boundary_separates_runs_from_classes_sam",
    "c06_refusals_are_answers_that_keep_the_grant_live_sam",
    "c07_zero_and_oversize_take_no_grant_sam",
    "c08_the_direct_limit_grant_round_trips_whole_sam",
    "batch_matrix_shipped_profile_sam",
];

/// `batch-matrix`.
pub static BATCH_MATRIX: Round = Round {
    name: "batch-matrix",
    files: &[CORE],
    targets: BATCH_PUSH_TARGETS,
    filters: BATCH_MATRIX_FILTERS,
    classify: Classify::WithCompile,
    neuter: None,
    mutants: BATCH_MATRIX_MUTANTS,
};

/// The ten facade edits judged by `fibmalloc/tests/batch_family_sam.rs`, the row's committed API battery (its ten
/// test names are in `BATCH_FACADE_FILTERS`). The facade's inline `mod tests` is deliberately *not* the battery: no
/// inline test calls `balloc_in`, `fetch_in` or `retire_in` (measured: `balloc_in` occurs in lib.rs only at its
/// definition, its doc text, and `fetch_in`'s body), so crediting the inline module with batch kills would be
/// crediting it with calls it does not make.
pub const BATCH_FACADE_MUTANTS: &[Mutant] = &[
    // Kills measured against the named committed tests: `balloc_hands_back_the_whole_grant_not_the_request`
    // (refusal, and the off-grid truncation witness `balloc_in(1000).len == 1024`),
    // `every_byte_of_the_returned_span_is_writable` (refusal).
    // `zero request forced to the smallest grant` sits between them and is labelled `[equiv]` below for a
    // measured source reason, not a missing witness.
    Mutant::new(
        "whole grant refused",
        "balloc",
        "    if c.ptr.is_null() {\n        return Chunk::EMPTY;\n    }\n    c",
        "    Chunk::EMPTY",
    ),
    Mutant::new(
        "grant truncated to the request",
        "balloc",
        "    if c.ptr.is_null() {\n        return Chunk::EMPTY;\n    }\n    c",
        "    if c.ptr.is_null() {\n        return Chunk::EMPTY;\n    }\n    Chunk { ptr: c.ptr, len: size }",
    ),
    // Measured equivalence: `balloc_in` short-circuits `size == 0` *before* the mutated `arena.push(size)` line,
    // so forcing the size to 1 is unreachable for a zero request and identity for every other size. The guard's
    // own empty answer is what `a_zero_request_takes_no_grant` reads, and it is unchanged. (The live sweep
    // records the survivor; `batch_equiv_premises_stay_true_sam` re-reads the guard-before-push order.)
    Mutant::new(
        "zero request forced to the smallest grant",
        "balloc",
        "    let c = arena.push(size);",
        "    let c = arena.push(size.max(1));",
    )
    .equiv(),
    // Measured equivalence: dropping the guard still answers the empty chunk, because `push(0)` -> `allocate(0)`
    // returns `Chunk::EMPTY` (arena.rs 6906, allocate's zero arm). The guard is defence-in-depth on the arena
    // call, which this battery cannot observe.
    Mutant::new(
        "zero guard dropped",
        "balloc",
        "    if size == 0 {\n        return Chunk::EMPTY;\n    }",
        "    ;",
    )
    .equiv(),
    Mutant::new(
        "fetch answers nothing",
        "fetch",
        "    balloc_in(arena, size)",
        "    Chunk::EMPTY",
    ),
    // Measured equivalence: the battery calls `fetch_in` only for 4096 and 0, where the guards `balloc_in` adds
    // around `push` are pass-throughs (4096 -> 4096 exactly; 0 -> the empty chunk by the premise above).
    Mutant::new(
        "fetch bypasses the guards",
        "fetch",
        "    balloc_in(arena, size)",
        "    arena.push(size)",
    )
    .equiv(),
    Mutant::new(
        "retire answer inverted",
        "retire",
        "    arena.ts_pop(p, 0)",
        "    !arena.ts_pop(p, 0)",
    ),
    // Measured equivalence, two parts: the committed battery never passes a null pointer to `retire_in` except in
    // `retire_refuses_pointers_it_does_not_own`, and `tag_word`'s own null arm answers null, which `ts_pop`
    // refuses (lib.rs 166-169). Hand-applied, the suite passed.
    Mutant::new(
        "null grant guard dropped",
        "retire",
        "    if p.is_null() {\n        return false;\n    }",
        "    ;",
    )
    .equiv(),
    // The battery reads the accept/refuse answer only. `pop` and `ts_pop` agree on that answer for a grant this
    // arena holds (matrix c06 measures the agreement at core altitude), and the tombstone-vs-park difference lives
    // in the queue lists, which this battery never opens - that side is row 2's surface.
    Mutant::new(
        "retire route swapped for the queue",
        "retire",
        "    arena.ts_pop(p, 0)",
        "    arena.pop(p, 0)",
    )
    .equiv(),
    Mutant::new(
        "grant start answered as the argument",
        "p2g",
        "    tag_word(p)",
        "    p as *mut u8",
    ),
];

/// The committed facade battery: all ten tests in `fibmalloc/tests/batch_family_sam.rs`. The static tier checks
/// each name exists, that the file carries no `#[ignore]`d cell, and that no name is also a test in the core
/// batteries (which would credit one level with another's kill).
pub const BATCH_FACADE_FILTERS: &[&str] = &[
    "balloc_hands_back_the_whole_grant_not_the_request",
    "every_byte_of_the_returned_span_is_writable",
    "one_grant_divides_into_many_slices_and_returns_as_one",
    "fetch_is_the_same_grant_as_balloc",
    "a_zero_request_takes_no_grant",
    "retire_answers_false_once_the_grant_is_already_gone",
    "retire_refuses_pointers_it_does_not_own",
    "a_batch_grant_is_not_a_tagged_block",
    "retired_memory_serves_again",
    "many_grants_hold_their_own_bytes",
];

/// `batch-facade`.
pub static BATCH_FACADE: Round = Round {
    name: "batch-facade",
    files: &[FACADE],
    targets: BATCH_FACADE_TARGETS,
    filters: BATCH_FACADE_FILTERS,
    classify: Classify::WithCompile,
    neuter: None,
    mutants: BATCH_FACADE_MUTANTS,
};

/// The four row-13 rounds. Kept out of the generated catalogue like every hand-authored row: the generated
/// `mutate_rounds::TOTAL` is a contract with that module's own battery.
pub fn all() -> Vec<&'static Round> {
    vec![&BATCH_CORE, &BATCH_SCENARIO, &BATCH_MATRIX, &BATCH_FACADE]
}

/// Sweeps across the row: fourteen + fourteen + fourteen + ten = fifty-two.
pub const TOTAL: usize = BATCH_CORE_MUTANTS.len()
    + BATCH_SCENARIO_MUTANTS.len()
    + BATCH_MATRIX_MUTANTS.len()
    + BATCH_FACADE_MUTANTS.len();

/// Distinct edits in the row: the fourteen `push` edits plus the ten facade edits (three on `balloc_in`, two on
/// `fetch_in`, three on `retire_in`, one on `pointer_to_grant`, and the `fetch_in` forward counted with its
/// guards) - an edit that rides several batteries is counted once here, which is why this is smaller than
/// `TOTAL`.
pub const fn distinct_edits() -> usize {
    BATCH_CORE_MUTANTS.len() + BATCH_FACADE_MUTANTS.len()
}
