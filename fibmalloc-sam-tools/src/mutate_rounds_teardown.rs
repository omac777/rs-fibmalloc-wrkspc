//! Hand-authored row 9 TEARDOWN rounds: the four core teardown entries, their logic edits, and their batteries.
//!
//! Scope: `Arena::teardown`, `Arena::release_spare`, `ArenaState::drop_spare`, `impl Drop for Arena`, and the
//! `Heap::release_spare` facade route. No other function is edited here. `Allocator::release_spare` (static,
//! no-arg) and `ArenaState::drop_direct` are row 7's scopes, so both are excluded even though they appear in
//! teardown's call chain: row 7 already sweeps those exact edits against its own batteries.
//!
//! ## Rounds
//!
//! Three rounds sweep the same eighteen core edits against three different batteries: `teardown-core` (the arena
//! unit tests that call `release_spare` / `drop_spare`), `teardown-scenario` (the level-0
//! `uc09_arena_teardown_returns_its_memory`), and `teardown-matrix` (18 of the 21 cells in
//! `uc09_teardown_matrix_sam` - the three RSS-backed cells are `#[ignore]`d and excluded from the filter list, since
//! every edit they cover has a deterministic non-ignored kill). A
//! fourth round sweeps the two `Heap::release_spare` edits against the
//! facade's inline `mod tests`. Row 9 has no ABI round: its C entry point is `malloc_trim` which forwards to
//! `Allocator::release_spare`, a row 7 scope, not a distinct `Heap` route through the shim.
//!
//! ## The oracle this row adds over row 7: the VA-reuse witness
//!
//! The load-bearing mutant is "the release leg clears `spare` but never hands the pages back"
//! (`drop_spare_skip_unback_keeps_the_address`): it replaces `region::unback(&self.spare)` with a no-op while the
//! very next line still runs `self.spare = Region::new()`. The field reads null, so the unit test
//! `release_spare_drops_the_retained_mapping` and the field cells pass, and an RSS control that runs on an
//! already-empty spare is silent - but the region never returns to `va`'s LIFO free stack, so a following
//! `va::carve(FIB_UNIT)` does not reproduce the address. Only `uc09_teardown_matrix_sam`'s VA-reuse cells (and the
//! RSS cells, which need `--test-threads=1`) can see the difference, and they are why the matrix round is a
//! distinct battery rather than a re-run of the unit one.
//!
//! ## Three measured equivalences
//!
//! * **`gate acquire skipped`** (`Arena::release_spare`). `Arena` is not `Send` (`arena.rs`'s `Region` carries
//!   `NonNull` and the compiler rejects a thread-crossing borrower witness without new machinery), so there is no
//!   concurrent competitor to exclude and a single-threaded witness cannot see the difference between an acquire
//!   that runs and a no-op. The unit test `release_spare_drops_the_retained_mapping` itself documents: "deleting
//!   the `acquire` was confirmed to leave all U7a tests passing." The premise the battery re-reads is that no
//!   second `Arena` handle (and hence no gate competitor) is constructible in the same process.
//!
//! * **`HOT guard as literal true`** (`Arena::release_spare`). `if const { HOT_ENABLED }` → `if true`. The premise
//!   is `HOT_ENABLED == true` in `config.rs`; `teardown_labels_rest_on_what_the_source_says_sam` re-reads that
//!   const and fails if the profile moves under it.
//!
//! * **`empty-spare guard removed`** (`ArenaState::drop_spare`). `if !self.spare.base.is_null()` → `if true`. For a
//!   parked spare the condition is true either way (measured: `spare.base != null`). For an empty spare, `if true`
//!   runs `unback(&Region::new())` → `va::release(null, _)`, which returns immediately at `va.rs` (`if
//!   slot.is_null() { return; }`), then rewrites `spare` to `Region::new()` (already so), so the state is identical
//!   and only a no-op `va::release` call is skipped. The premise the battery re-reads is `va::release`'s null-slot
//!   early return in `va.rs`. (This is a fast-path optimisation, not a correctness boundary, and an unback of the
//!   *empty* region reaches the same end state as not running it.)
//!
//! ## Gate note (not a mutant)
//!
//! The `teardown` body reaches the gate only through its `self.release_spare()` call, whose acquire is the
//! `[equiv]` above. The `release_spare` leg itself is a live mutant (`teardown_drops_the_release_leg`); the
//! acquire it performs is not attacked from `teardown` because the `[equiv]` already disposes of it from its own
//! scope.
//!
//! ## The over-map mutant left off the table (with reason)
//!
//! Replacing `size_of::<Direct>()` (136) with `size_of::<Window>()` (149,552) in the idle_direct unmap
//! *over*-unmaps: `region::unmap` is a single `munmap(addr, len)`, so a too-long `munmap` fails (EINVAL on a
//! partial hole) and the descriptor stays mapped, or it unmaps an adjacent live mapping depending on the kernel's
//! ordering. No in-process cell distinguishes those outcomes safely. The corresponding *under-map* swap (the
//! idle_window arm using `size_of::<Direct>()`, freeing one head page and leaving the tail mapped) is the
//! deterministic mutant and is included (`idle_window_descriptor_under_unmapped`); its oracle is the tail page.
//!
//! ## Anchors
//!
//! Each anchor is unique inside the `Target::body` scope it names against the current source, and the battery's
//! `teardown_anchors_are_unique_within_scope_sam` re-checks that count mechanically. All four core signatures are
//! unique file-wide. The anchors that repeat *file-wide* are separated by scope:
//!
//! * `crate::region::unmap(ptr, size_of::<Window>());` and `crate::region::unmap(ptr, size_of::<Direct>());`
//!   share the `ptr, size_of::<...>` shape; the scope key separates them from the standby unmap's
//!   `unmap(s.as_ptr().cast(), size_of::<Window>());` form.
//! * `self.spare = Region::new();` occurs twice in `arena.rs` (1337 and 6043); only 6043 lies inside
//!   `pub fn drop_spare(&mut self)`, which is the scope this edit names.
//!
//! Every replacement is chosen to compile cleanly with no `unused` warning: statement deletions become `;` or a
//! `let _ = &..;` borrow-preservation, not a dropped binding, so an unlabelled mutant can never be mis-reported as
//! a compile failure.

use crate::mutate::{Classify, FileSpec, Mutant, Round, Target};

/// The core arena: `teardown`, `release_spare`, `drop_spare`, and the `Drop` impl.
pub const CORE: FileSpec = FileSpec {
    key: "core",
    path: "fibmalloc-core/src/arena.rs",
};

/// The facade, where `Heap::release_spare` forwards to the arena's release.
pub const FACADE: FileSpec = FileSpec {
    key: "facade",
    path: "fibmalloc/src/lib.rs",
};

/// The four core teardown scopes. Each signature is unique file-wide against the current source, which the dry
/// tier re-reads, so a drifted name fails there instead of reporting a clean round.
pub const TEARDOWN_CORE_TARGETS: &[Target] = &[
    Target::body("teardown", 0, "pub fn teardown(&mut self) {"),
    Target::body("relspare", 0, "pub fn release_spare(&mut self) {"),
    Target::body("dropspare", 0, "pub fn drop_spare(&mut self) {"),
    Target::body("drop", 0, "fn drop(&mut self) {"),
];

/// The facade route. Its body is the single forward `self.arena.release_spare();`.
pub const TEARDOWN_FACADE_TARGETS: &[Target] = &[Target::body(
    "heapspare",
    0,
    "pub fn release_spare(&mut self) {",
)];

/// The eighteen core edits: the eleven arms of `teardown` (release leg, window drain, dedicated drain, standby
/// release, the two idle drains and their unmaps), the `drop_spare` internals (unback, the field clear), the
/// `release_spare` wrapper (gate, HOT guard, the `drop_spare` call), and the `Drop` reach-through.
pub const TEARDOWN_CORE_MUTANTS: &[Mutant] = &[
    // ---------------------------------------------------------------- teardown: the six arms
    Mutant::new(
        "teardown drops the release leg",
        "teardown",
        "self.release_spare();",
        ";",
    ),
    Mutant::new(
        "teardown drains only the head window",
        "teardown",
        "while let Some(mut w) = self.state.windows {",
        "if let Some(mut w) = self.state.windows {",
    ),
    Mutant::new(
        "teardown drains only the head dedicated range",
        "teardown",
        "while let Some(d) = self.state.large {",
        "if let Some(d) = self.state.large {",
    ),
    Mutant::new(
        "teardown skips the standby arm",
        "teardown",
        "if let Some(s) = self.state.standby.take() {",
        "if let Some(s) = Option::<NonNull<Window>>::None {",
    ),
    Mutant::new(
        "standby backing is never unbacked",
        "teardown",
        "unsafe { crate::region::unback(&s.as_ref().region) };",
        ";",
    ),
    Mutant::new(
        "standby descriptor is never unmapped",
        "teardown",
        "crate::region::unmap(s.as_ptr().cast(), size_of::<Window>());",
        ";",
    ),
    Mutant::new(
        "idle_window drains only the head",
        "teardown",
        "while let Some(w) = self.state.idle_window.take() {",
        "if let Some(w) = self.state.idle_window.take() {",
    ),
    Mutant::new(
        "idle_window descriptor is never unmapped",
        "teardown",
        // NOT a `;`: `ptr` is bound above by `w.as_ptr().cast()`, whose cast target is inferred only from
        // `unmap`'s `p: *mut u8` parameter. Deleting the whole call (a `;` replacement) makes the file not compile
        // (measured E0282: type annotations needed), which the engine reports as an invalid edit, not a survivor.
        // `unmap(ptr, 0)` keeps `ptr` typed and hits unmap's own `bytes != 0` guard, so the munmap never runs and
        // the descriptor mapping survives teardown - the same fault `;` intended, expressed as a runtime no-op.
        "crate::region::unmap(ptr, size_of::<Window>());",
        "crate::region::unmap(ptr, 0);",
    ),
    Mutant::new(
        "idle_window unmap uses the Direct length",
        "teardown",
        "crate::region::unmap(ptr, size_of::<Window>());",
        "crate::region::unmap(ptr, size_of::<Direct>());",
    ),
    Mutant::new(
        "idle_direct drains only the head",
        "teardown",
        "while let Some(d) = self.state.idle_direct.take() {",
        "if let Some(d) = self.state.idle_direct.take() {",
    ),
    Mutant::new(
        "idle_direct descriptor is never unmapped",
        "teardown",
        // Same reason as the idle_window twin: a `;` here would orphan the `cast()` that binds `ptr` and stop the
        // build; `unmap(ptr, 0)` is the runtime no-op that keeps the file compiling while skipping the munmap.
        "crate::region::unmap(ptr, size_of::<Direct>());",
        "crate::region::unmap(ptr, 0);",
    ),
    // ---------------------------------------------------------------- release_spare: the gate wrapper
    Mutant::new(
        "release_spare skips the owner gate",
        "relspare",
        "let _access = self.gate.acquire();",
        "let _access = ();",
    )
    .equiv(),
    Mutant::new(
        "release_spare runs regardless of HOT",
        "relspare",
        "if const { HOT_ENABLED } {",
        "if true {",
    )
    .equiv(),
    Mutant::new(
        "release_spare never reaches drop_spare",
        "relspare",
        "self.state.drop_spare();",
        ";",
    ),
    // ---------------------------------------------------------------- drop_spare: the region release
    Mutant::new(
        "drop_spare clears the field but keeps the address",
        "dropspare",
        "unsafe { crate::region::unback(&self.spare) };",
        ";",
    ),
    Mutant::new(
        "drop_spare forgets to reset the field",
        "dropspare",
        "self.spare = Region::new();",
        ";",
    ),
    Mutant::new(
        "drop_spare releases an empty spare too",
        "dropspare",
        "if !self.spare.base.is_null() {",
        "if true {",
    )
    .equiv(),
    // ---------------------------------------------------------------- the destructor
    Mutant::new("Drop never calls teardown", "drop", "self.teardown();", ";"),
];

/// The two facade edits: the forward call, and the choice of what it forwards to.
pub const TEARDOWN_FACADE_MUTANTS: &[Mutant] = &[
    Mutant::new(
        "heap route skips the arena",
        "heapspare",
        "self.arena.release_spare();",
        ";",
    ),
    Mutant::new(
        "heap route tears the arena down, not just the spare",
        "heapspare",
        "self.arena.release_spare();",
        "self.arena.teardown();",
    ),
];

/// The core edits, judged by the arena unit tests. `release_spare_drops_the_retained_mapping` asserts `spare.base
/// .is_null()` and `spare.bytes == 0` and calls `drop_spare` both empty and parked; `account_stores_the_value_it_
/// is_given` and `purge_forwards_recycle_to_the_discard` reach `drop_spare` through the purge path. These unit
/// tests read the field, not the va stack, so the skip-unback mutant survives here - that gap is precisely what
/// `teardown-matrix` closes, and the union test proves the edit is killed somewhere.
pub static TEARDOWN_CORE: Round = Round {
    name: "teardown-core",
    files: &[CORE],
    targets: TEARDOWN_CORE_TARGETS,
    filters: &[
        "release_spare_drops_the_retained_mapping",
        "account_stores_the_value_it_is_given",
        "purge_forwards_recycle_to_the_discard",
    ],
    classify: Classify::WithCompile,
    neuter: None,
    mutants: TEARDOWN_CORE_MUTANTS,
};

/// The same core edits, judged by the level-0 scenario rather than the unit tests. Separate round, separate runner,
/// so a claim that the scenario closes the release leg is measured: the scenario now parks a spare and reads the
/// va stack, so it kills both `teardown_drops_the_release_leg` and `drop_spare_keeps_the_field` that a field-only
/// read cannot.
pub static TEARDOWN_SCENARIO: Round = Round {
    name: "teardown-scenario",
    files: &[CORE],
    targets: TEARDOWN_CORE_TARGETS,
    filters: &["uc09_arena_teardown_returns_its_memory"],
    classify: Classify::WithCompile,
    neuter: None,
    mutants: TEARDOWN_CORE_MUTANTS,
};

/// The same core edits again, judged by the level-1 matrix. The matrix's VA-reuse and tail-map cells are the only
/// battery that can see `drop_spare_clears_the_field_but_keeps_the_address` (unback skipped, field still cleared),
/// and the tail cell is the only one that sees the length-swap, so this round carries kills none of the others do.
/// The filters name the eighteen cells that run under the default parallel harness; the three RSS-backed cells
/// (`uc09_release_hands_the_pages_back`, `uc09_standby_backing_is_released`, `uc09_drop_releases_a_parked_spare`) are
/// deliberately left out because a filter that matches only an `#[ignore]`d cell reports a pass, which would credit
/// a mutant with a kill that never ran. Every edit those three RSS cells cover has a deterministic non-ignored kill
/// (the spare/standby-address VA cells and the maps cells), which the battery test asserts cell by cell.
pub static TEARDOWN_MATRIX: Round = Round {
    name: "teardown-matrix",
    files: &[CORE],
    targets: TEARDOWN_CORE_TARGETS,
    filters: &[
        "uc09_walk_drains_every_window_not_just_the_head",
        "uc09_release_clears_a_parked_spare",
        "uc09_release_of_an_empty_spare_moves_no_accounting",
        "uc09_teardown_drains_the_dedicated_list",
        "uc09_teardown_releases_a_half_prepared_standby",
        "uc09_teardown_unmaps_the_idle_window_descriptor",
        "uc09_teardown_unmaps_the_idle_direct_descriptor",
        "uc09_teardown_drains_both_idle_lists_together",
        "uc09_teardown_twice_is_safe_after_the_drain",
        "uc09_a_drop_does_not_reach_a_live_arena",
        "uc09_release_returns_the_spare_address_to_the_stack",
        "uc09_teardown_returns_the_spare_address",
        "uc09_drop_returns_the_spare_address",
        "uc09_teardown_returns_the_standby_address",
        "uc09_idle_window_descriptor_tail_is_unmapped",
        "uc09_teardown_drains_a_multi_node_idle_window_list",
        "uc09_teardown_drains_a_multi_node_idle_direct_list",
        "uc09_the_measured_layout_numbers_hold",
    ],
    classify: Classify::WithCompile,
    neuter: None,
    mutants: TEARDOWN_CORE_MUTANTS,
};

/// The facade edits, judged by the facade's own tests. Measured, `heap_release_spare_leaves_live_blocks_alone`
/// alone does NOT park a spare (its `Heap::new` + 64-byte grant never reaches the full trimmed window shape the
/// spare arm accepts), so it cannot see a skipped forward - the field was already null. That cell kills the
/// wrong-target mutant only (a teardown frees the live block). The park-and-check cell
/// `heap_release_spare_routes_to_the_arena_release` is the witness that makes the forward non-inert: it parks a
/// real spare through `heap.arena.state`, asserts `spare.base` is null after the call (a skipped forward leaves it
/// parked), and asserts `window_count == 1` (a teardown-instead-of-release drains the boot window). Both cells ride
/// the round because each kills a different mutant of the two.
pub static TEARDOWN_FACADE: Round = Round {
    name: "teardown-facade",
    files: &[FACADE],
    targets: TEARDOWN_FACADE_TARGETS,
    filters: &[
        "heap_release_spare_leaves_live_blocks_alone",
        "heap_release_spare_routes_to_the_arena_release",
    ],
    classify: Classify::WithCompile,
    neuter: None,
    mutants: TEARDOWN_FACADE_MUTANTS,
};

/// The hand-authored row 9 rounds, kept apart from the generated catalogue on purpose (the parity test in the
/// battery asserts `mutate_rounds::TOTAL` is untouched by them).
pub fn all() -> Vec<&'static Round> {
    vec![
        &TEARDOWN_CORE,
        &TEARDOWN_SCENARIO,
        &TEARDOWN_MATRIX,
        &TEARDOWN_FACADE,
    ]
}

/// The distinct core edits plus the distinct facade edits, each counted once. The core table rides three batteries
/// and the facade table rides one, so this counts *edits* (twenty); the number of sweeps the batteries record
/// (`18 * 3 + 2 * 1 = 56`) is asserted by name in the battery's expectation test, because the two numbers answer
/// different questions and conflating them is how a row claims breadth it did not measure.
pub const TOTAL: usize = TEARDOWN_CORE_MUTANTS.len() + TEARDOWN_FACADE_MUTANTS.len();
