//! Hand-authored row 8 PRE-WARM rounds: `Arena::boot`, `Arena::allocate`'s auto-boot call site,
//! `Arena::reserve_run`'s `provisioned`-gated `advance_window` arm, the byte-budget curve `initial_windows`,
//! and the `Heap::boot` facade route.
//!
//! Scope: the surfaces through which UC-13's "pre-warm a worker before a hot loop" promise is actually
//! delivered on the shipped riscv64 profile. No other function is edited here.
//!
//! ## Rounds
//!
//! Five rounds. Three of them (`prewarm-core`, `prewarm-scenario`, `prewarm-matrix`) sweep the same twelve
//! core edits (nine inside `boot`, one at `reserve_run`'s advance-window arm, two at `allocate`'s auto-boot
//! call site) against three different batteries: the arena unit tests (`prewarm-core`), the level-0 scenario
//! `uc13_boot_prewarms_the_first_window_so_the_hot_loop_maps_nothing` (`prewarm-scenario`), and the six
//! non-ignored cells of `uc13_prewarm_matrix_sam.rs` (`prewarm-matrix`). A fourth round (`prewarm-budget`)
//! sweeps six edits inside the pure byte-budget curve `initial_windows(bytes)` against the three
//! `initial_windows_*` config tests plus the provisioning profile assert. A fifth (`prewarm-facade`) sweeps
//! the two `Heap::boot` route edits against the facade's inline `mod tests`.
//!
//! That is 12 core edits run through 3 batteries (36 sweeps) plus 6 budget plus 2 facade: 44 sweeps over 20
//! distinct edits.
//!
//! ## Why three batteries for one set of edits, and which edit each one is the sole witness for
//!
//! The batteries overlap but are not interchangeable, and the row's claim rests on each having a mutant only
//! it kills:
//!
//! * `boot_provisions_one_window_and_leaves_the_demand_loop_at_the_end` reads `provisioned`, `window_count`,
//!   `hint_class` (asserting it lands on `FIB_CLASSES`), `hint_filled` and `mapped_bytes`, so it is the load-
//!   bearing witness for the two provisioning-bound and two demand-bound edits and the `provisioned = true`
//!   write. Its own comment records that "deleting the loop was confirmed to fail this test".
//! * `uc13_boot_prewarms_the_first_window_so_the_hot_loop_maps_nothing` (the scenario) reads `provisioned`,
//!   `window_count`, `mapped_bytes` and second-boot idempotence, but it never reads `hint_class` or `standby`.
//!   So it is the witness for `allocate`'s auto-boot edits (its control half allocates on a fresh arena and
//!   asserts the block is served and `provisioned` became true) but it cannot see the memo being ignored.
//! * `c03_the_per_class_reset_leaves_hint_filled_at_zero` is the **only** cell that hand-sets
//!   `hint_class = 1` / `hint_filled = 7` and then calls `boot()` a second time asserting the cursor pair is
//!   untouched. The `boot_ignores_the_memo_flag` mutant ("the memo early-return is removed, so a second call
//!   re-runs the loops") is invisible to the other two batteries after a first successful boot (both loops
//!   are already at their bounds, so re-entry changes nothing they read) and is killed **only** here. That is
//!   the single most important reason this row ships a level-1 matrix rather than trusting the level-0 test.
//! * `c04_boot_arms_reserve_run_to_pre_touch_a_standby` reaches `provisioned` through `boot()` (not a hand
//!   set, which is what the unit test `reserve_run_advances_the_window_only_when_provisioned` does) and reads
//!   the resulting standby, so it witnesses the downstream pre-warm effect that `boot_ignores_the_memo_flag`
//!   leaves set anyway but `boot_forgets_to_set_the_memo` and `advance_window_arm_dropped` both break.
//!
//! ## Four measured equivalences
//!
//! * **`boot skips the owner gate`** (`Arena::boot`, `[arena-boot-1]`). `Arena` is not `Send` (its `Region`
//!   carries `NonNull`), so there is no second thread to exclude and a single-threaded witness cannot tell an
//!   `acquire()` that runs from a no-op. This rests on the same premise row 9's `teardown_labels_rest_on_what_
//!   the_source_says_sam` re-reads.
//!
//! * **`demand loop skips the per-class hint_filled reset`** (`Arena::boot`, `[arena-boot-9]`). On the shipped
//!   profile `CLASS_DEMAND` is all-zero (const-asserted at `[c305]`), so the inner `while` never enters and
//!   `hint_filled` is never incremented: the reset writes 0 to a field that is already 0, once per class. The
//!   premise the battery re-reads is `CLASS_DEMAND.iter().all(|&d| d == 0)`. On a profile that ships a
//!   non-zero demand row this becomes a real gap (a class that overshoots its demand would credit the next),
//!   not an equivalence, and the battery would then report an unexpected kill.
//!
//! * **`demand read indexes the wrong class`** (`Arena::boot`, `[arena-boot-5]`). `CLASS_DEMAND[hint_class]` →
//!   `CLASS_DEMAND[0]`. Same all-zero premise: the inner loop reads `demand` only to compare against
//!   `hint_filled` (0), so it exits either way and no observable field differs.
//!
//! * **`zero-budget guard replaced with a value-equal form`** (`initial_windows`, `bytes != 0` → `bytes > 0`).
//!   `bytes: usize` is unsigned, so the two predicates are identical for every input. The premise is the
//!   `usize` type in the signature; a signed `bytes` would make `!= 0` and `> 0` differ at negatives.
//!
//! ## What is NOT a mutant, and why (each with a measured reason)
//!
//! * **`self.state.hint_class += 1;` deletion** (`[arena-boot-8]`). At all-zero demand this is the *only*
//!   statement that advances the outer loop's termination variable, so deleting it spins `boot()` forever.
//!   `Runner::run` (mutate.rs) uses `Command::output()` with no timeout and no `kill`; an infinite-loop mutant
//!   would hang the sweep. Measured: mutate.rs has no `Duration`/`wait_timeout`/`kill` on the child. The
//!   outer loop is attacked instead through its two *bounds* (mutants "one too high" and "one too low"), which
//!   terminate - the too-high bound panics on `CLASS_DEMAND[FIB_CLASSES]` and the too-low bound leaves
//!   `hint_class` at `FIB_CLASSES - 1`, both of which `boot_provisions_one_window` detects via its
//!   `hint_class == FIB_CLASSES` assertion.
//!
//! * **`hint_class: 1` init at `ArenaState::new`** (`[c244]`, arena.rs:1012). Cannot be scoped cleanly:
//!   `Target::body`/`chain` resolve through `fn_span`, which errors when a signature occurs more than once, and
//!   `pub fn new() -> Self {` occurs twice in arena.rs (984 `ArenaState::new`, 6388 `Arena::new`). Its value is
//!   nevertheless covered: the `hint_class == 1` *pre-condition* is asserted in `boot_provisions_one_window`
//!   and in `c02`, and the `hint_class == 0` bug is a different mutant than the init site, so this omission
//!   loses no behaviour the row depends on. Recorded as a scope limitation, not claimed as an `[equiv]`.
//!
//! * **The demand-loop body** (`new_small`, the `slots` read, the `min(slots)` credit, and `return false` on
//!   `new_small → None`). Never entered at zero demand, and forcing a non-zero demand row needs a runtime
//!   override of a `pub const`, which the project's verification rules do not permit. Three edits adjacent to
//!   the body (the cursor reset and the class index) are carried as `[equiv]`s sharing the all-zero premise.
//!
//! ## Anchors (each verified unique inside its scope against the current source)
//!
//! The four scope signatures (`pub fn boot(&mut self) -> bool {`, `pub fn allocate(&mut self, n: usize) ->
//! Chunk {`, `pub fn reserve_run(&mut self, rank: u8) -> Option<NonNull<Run>> {` in arena.rs; the single-line
//! `pub const fn initial_windows(bytes: usize) -> usize {` in config.rs; and the one `pub fn boot(&mut self) ->
//! bool {` in fibmalloc/src/lib.rs) are each unique in their file. The gate anchor `let _access =
//! self.gate.acquire();` occurs 5 times file-wide but once inside `boot`; the advance-window guard
//! `if !PERSISTENT_MODE && self.provisioned {`, the `provisioned = true` write, the `hint_filled = 0` reset,
//! and the auto-boot call `if !self.state.provisioned && !self.boot() {` each occur exactly once file-wide.

use crate::mutate::{Classify, FileSpec, Mutant, Round, Target};

/// The core arena: `boot`, `reserve_run`'s provisioned-gated arm, and `allocate`'s auto-boot call site.
pub const CORE: FileSpec = FileSpec {
    key: "core",
    path: "fibmalloc-core/src/arena.rs",
};

/// The shipped config, where the byte-budget curve lives.
pub const CONFIG: FileSpec = FileSpec {
    key: "config",
    path: "fibmalloc-core/src/config.rs",
};

/// The facade, where `Heap::boot` forwards to the arena.
pub const FACADE: FileSpec = FileSpec {
    key: "facade",
    path: "fibmalloc/src/lib.rs",
};

/// The three core scopes. `boot` is the pre-warm body, `reserve` is the downstream arm `provisioned` arms, and
/// `alloc` is the auto-boot call site (the only part of `allocate` this row attacks; its tier dispatch is rows
/// 1-5).
pub const PREWARM_CORE_TARGETS: &[Target] = &[
    Target::body("boot", 0, "pub fn boot(&mut self) -> bool {"),
    Target::body(
        "reserve",
        0,
        "pub fn reserve_run(&mut self, rank: u8) -> Option<NonNull<Run>> {",
    ),
    Target::body(
        "alloc",
        0,
        "pub fn allocate(&mut self, n: usize) -> Chunk {",
    ),
];

/// The pure byte-budget curve, extracted from the shipped `INITIAL_WINDOWS` const.
pub const PREWARM_BUDGET_TARGETS: &[Target] = &[Target::body(
    "iw",
    0,
    "pub const fn initial_windows(bytes: usize) -> usize {",
)];

/// The facade route; its body is the single forward `self.arena.boot()`.
pub const PREWARM_FACADE_TARGETS: &[Target] = &[Target::body(
    "heapboot",
    0,
    "pub fn boot(&mut self) -> bool {",
)];

/// The ten edits inside `boot` and `reserve_run`, plus the two at `allocate`'s auto-boot call site.
pub const PREWARM_CORE_MUTANTS: &[Mutant] = &[
    // ---------------------------------------------------------------- boot: the gate and the memo
    Mutant::new(
        "boot skips the owner gate",
        "boot",
        "let _access = self.gate.acquire();",
        ";",
    )
    .equiv(),
    Mutant::new(
        "boot ignores the memo flag",
        "boot",
        "if self.state.provisioned {",
        "if false {",
    ),
    Mutant::new(
        "boot forgets to set the memo",
        "boot",
        "self.state.provisioned = true;",
        ";",
    ),
    // ---------------------------------------------------------------- boot: the provisioning loop bound
    Mutant::new(
        "provisioning loop bound is one too high",
        "boot",
        "while self.state.window_count < INITIAL_WINDOWS {",
        "while self.state.window_count <= INITIAL_WINDOWS {",
    ),
    Mutant::new(
        "provisioning loop never runs",
        "boot",
        "while self.state.window_count < INITIAL_WINDOWS {",
        "while false {",
    ),
    // ---------------------------------------------------------------- boot: the per-class demand loop bound
    Mutant::new(
        "demand loop bound is one too high",
        "boot",
        "while (self.state.hint_class as usize) < FIB_CLASSES {",
        "while (self.state.hint_class as usize) <= FIB_CLASSES {",
    ),
    Mutant::new(
        "demand loop bound is one too low",
        "boot",
        "while (self.state.hint_class as usize) < FIB_CLASSES {",
        "while (self.state.hint_class as usize) < FIB_CLASSES - 1 {",
    ),
    // ---------------------------------------------------------------- boot: the demand-loop tail (equiv)
    Mutant::new(
        "demand loop skips the per-class hint_filled reset",
        "boot",
        "self.state.hint_filled = 0;",
        ";",
    )
    .equiv(),
    Mutant::new(
        "demand read indexes the wrong class",
        "boot",
        "crate::config::CLASS_DEMAND[self.state.hint_class as usize]",
        "crate::config::CLASS_DEMAND[0]",
    )
    .equiv(),
    // ---------------------------------------------------------------- reserve_run: the downstream arm
    Mutant::new(
        "advance_window arm dropped",
        "reserve",
        "if !PERSISTENT_MODE && self.provisioned {",
        "if false {",
    ),
    // ---------------------------------------------------------------- allocate: the auto-boot leg
    Mutant::new(
        "allocate skips the auto-boot call",
        "alloc",
        "if !self.state.provisioned && !self.boot() {",
        "if false {",
    ),
    Mutant::new(
        "allocate boots only when already provisioned",
        "alloc",
        "if !self.state.provisioned && !self.boot() {",
        "if self.state.provisioned && !self.boot() {",
    ),
];

/// The six edits inside the pure byte-budget curve. The divisor at [c47] is `FIB_UNITS * FIB_UNIT` (the usable
/// span, 2_093_056), not `SHEET_ALIGN` (2_097_152): they first part company at `bytes = span + 1`, asserted at
/// level 0 in `initial_windows_divisor_is_the_usable_span_not_sheet_align`. The `1 +` is the base window. The
/// curve's shipped point is still `INITIAL_WINDOWS == initial_windows(0)`, and the `const _: () = assert!(
/// INITIAL_WINDOWS == 1, "[c300]")` at config.rs:493 pins it, so a broken guard or else-arm surfaces as a
/// compile-time const-eval failure (Classify::ConstAware) rather than a silent value change.
pub const PREWARM_BUDGET_MUTANTS: &[Mutant] = &[
    Mutant::new(
        "divisor is sheet_align, not the usable span",
        "iw",
        "1 + (bytes - 1) / (FIB_UNITS * FIB_UNIT)",
        "1 + (bytes - 1) / SHEET_ALIGN",
    ),
    Mutant::new(
        "off-by-one bias removed from the byte count",
        "iw",
        "1 + (bytes - 1) / (FIB_UNITS * FIB_UNIT)",
        "1 + bytes / (FIB_UNITS * FIB_UNIT)",
    ),
    Mutant::new(
        "base window dropped (1 + becomes 0 +)",
        "iw",
        "1 + (bytes - 1) / (FIB_UNITS * FIB_UNIT)",
        "0 + (bytes - 1) / (FIB_UNITS * FIB_UNIT)",
    ),
    Mutant::new(
        "zero-budget else arm returns 0",
        "iw",
        "if bytes != 0 { 1 + (bytes - 1) / (FIB_UNITS * FIB_UNIT) } else { 1 }",
        "if bytes != 0 { 1 + (bytes - 1) / (FIB_UNITS * FIB_UNIT) } else { 0 }",
    )
    .compile(),
    Mutant::new(
        "zero-budget guard inverted",
        "iw",
        "if bytes != 0 {",
        "if bytes == 0 {",
    ),
    Mutant::new(
        "zero-budget guard replaced with a value-equal form",
        "iw",
        "if bytes != 0 {",
        "if bytes > 0 {",
    )
    .equiv(),
];

/// The two facade edits: skip the forward, and flip the answer it returns. Both change what
/// `heap_release_spare_routes_to_the_arena_release` reads: it asserts `heap.boot()` and then
/// `heap.arena.state.window_count == 1` as the witness, so a skipped boot leaves the count 0, and a flipped
/// one fails the `assert!(heap.boot())` before it.
pub const PREWARM_FACADE_MUTANTS: &[Mutant] = &[
    Mutant::new(
        "heap route skips the arena",
        "heapboot",
        "self.arena.boot()",
        "true",
    ),
    Mutant::new(
        "heap route inverts the arena's answer",
        "heapboot",
        "self.arena.boot()",
        "!self.arena.boot()",
    ),
];

/// The twelve core edits, judged by the arena unit tests. The filters are the load-bearing witnesses:
/// `boot_provisions_one_window_and_leaves_the_demand_loop_at_the_end` for the nine `boot` edits (its
/// `hint_class == FIB_CLASSES`, `window_count == 1`, `provisioned` and second-boot assertions),
/// `reserve_run_advances_the_window_only_when_provisioned` for the `reserve` edit (hand-set `provisioned`, then
/// the standby must appear), and the two `allocate` tests for the `alloc` edits (they allocate on a fresh
/// arena and depend on the auto-boot side effect).
pub static PREWARM_CORE: Round = Round {
    name: "prewarm-core",
    files: &[CORE],
    targets: PREWARM_CORE_TARGETS,
    filters: &[
        "boot_provisions_one_window_and_leaves_the_demand_loop_at_the_end",
        "reserve_run_advances_the_window_only_when_provisioned",
        "allocate_refuses_zero_and_oversize_before_it_boots",
        "allocate_tier_boundaries_are_exclusive_then_inclusive",
    ],
    classify: Classify::WithCompile,
    neuter: None,
    mutants: PREWARM_CORE_MUTANTS,
};

/// The same twelve core edits, judged by the level-0 scenario. The scenario is the sole battery here that
/// allocates on a *fresh* arena and asserts the auto-boot reached `provisioned`, so it carries the two `alloc`
/// kills independently of the unit tests; it cannot see the memo being ignored (it does not read `hint_class`).
pub static PREWARM_SCENARIO: Round = Round {
    name: "prewarm-scenario",
    files: &[CORE],
    targets: PREWARM_CORE_TARGETS,
    filters: &["uc13_boot_prewarms_the_first_window_so_the_hot_loop_maps_nothing"],
    classify: Classify::WithCompile,
    neuter: None,
    mutants: PREWARM_CORE_MUTANTS,
};

/// The same twelve core edits again, judged by the level-1 matrix. `c03` is the *only* cell that hand-sets the
/// cursor pair before a second boot, so it is the sole witness for `boot ignores the memo flag`; `c04` reaches
/// `provisioned` through `boot()` (not a hand set) and reads the standby, so it witnesses the downstream
/// pre-warm effect for `boot_forgets_to_set_the_memo` and `advance_window arm dropped`. Every filter here names
/// a non-ignored `#[test]` cell, so no filter reports a vacuous pass.
pub static PREWARM_MATRIX: Round = Round {
    name: "prewarm-matrix",
    files: &[CORE],
    targets: PREWARM_CORE_TARGETS,
    filters: &[
        "c01_boot_provisions_initial_windows_and_the_memo_is_idempotent",
        "c02_the_demand_loop_advances_the_cursor_to_classes_even_at_zero_demand",
        "c03_the_per_class_reset_leaves_hint_filled_at_zero",
        "c04_boot_arms_reserve_run_to_pre_touch_a_standby",
        "c05_allocate_boots_on_demand_and_the_arena_reaches_the_same_state",
        "c06_boot_returns_true_and_provisions_exactly_the_bound",
    ],
    classify: Classify::WithCompile,
    neuter: None,
    mutants: PREWARM_CORE_MUTANTS,
};

/// The six byte-budget edits, judged by the three `initial_windows_*` config tests plus the provisioning profile
/// assert. These tests are the only in-process surface for the [c47] curve at non-shipped budgets; the boot
/// batteries see the folded `INITIAL_WINDOWS == 1`, which every curve mutant still produces at `bytes = 0`, so
/// this round is not a re-run of them. `Classify::ConstAware` splits the `zero-budget else arm` compile failure
/// (it breaks `[c300]`'s `assert!(INITIAL_WINDOWS == 1)`) from a runtime curve-test kill.
pub static PREWARM_BUDGET: Round = Round {
    name: "prewarm-budget",
    files: &[CONFIG],
    targets: PREWARM_BUDGET_TARGETS,
    filters: &[
        "initial_windows_is_the_byte_budget_curve",
        "initial_windows_divisor_is_the_usable_span_not_sheet_align",
        "initial_windows_shipped_point_matches_the_folded_const",
        "provisioning_is_off_in_the_default_profile",
    ],
    classify: Classify::ConstAware,
    neuter: None,
    mutants: PREWARM_BUDGET_MUTANTS,
};

/// The two facade edits, judged by the facade's inline `mod tests`. `heap_release_spare_routes_to_the_arena_
/// release` boots a `Heap` and asserts `window_count == 1` as the drain witness, so both a skipped forward
/// (count stays 0) and a flipped answer (`assert!(heap.boot())` fails first) are killed there.
pub static PREWARM_FACADE: Round = Round {
    name: "prewarm-facade",
    files: &[FACADE],
    targets: PREWARM_FACADE_TARGETS,
    filters: &["heap_release_spare_routes_to_the_arena_release"],
    classify: Classify::WithCompile,
    neuter: None,
    mutants: PREWARM_FACADE_MUTANTS,
};

/// The five row 8 rounds, kept out of the generated catalogue for the same reason as the other hand-authored
/// rows: `mutate_rounds::TOTAL` is a contract with that module's own battery and a hand row would silently
/// invalidate it. `prewarm_rounds_are_not_counted_in_the_generated_catalogue_sam` checks both directions.
pub fn all() -> Vec<&'static Round> {
    vec![
        &PREWARM_CORE,
        &PREWARM_SCENARIO,
        &PREWARM_MATRIX,
        &PREWARM_BUDGET,
        &PREWARM_FACADE,
    ]
}

/// Distinct edits across the row: twelve core + six budget + two facade = 20.
pub const TOTAL: usize =
    PREWARM_CORE_MUTANTS.len() + PREWARM_BUDGET_MUTANTS.len() + PREWARM_FACADE_MUTANTS.len();

/// Total sweeps: the twelve core edits run through three batteries, the six budget and two facade through one
/// each. 12*3 + 6 + 2 = 44. Used by the expectations test.
pub const fn expected_sweeps() -> usize {
    PREWARM_CORE_MUTANTS.len() * 3 + PREWARM_BUDGET_MUTANTS.len() + PREWARM_FACADE_MUTANTS.len()
}
