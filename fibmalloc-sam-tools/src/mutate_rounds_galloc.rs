//! Row 11 (spec UC-15): the process-allocator crust.
//!
//! UC-15 promises that `fibmalloc` *is* the process allocator: that `#[global_allocator] static A: Allocator`
//! makes every allocation in the process, including std's and the harness's own, resolve to one arena and that
//! the deallocation reaches it. The crust is the small band of code that exists solely because of that promise:
//! the four `impl GlobalAlloc for Allocator` methods (`fibmalloc/src/lib.rs:710`-`:742`), `with_arena` (`:577`)
//! which is the only route to the process arena, and the inherent `Allocator` methods (`:597`-`:704`) that the
//! trait methods forward to.
//!
//! # The hole this table exists to close
//!
//! The hole this table exists to close, restated at its true size, because the first version of this header
//! over-described it. It is not that the inherited battery "does not see the crust": it calls the trait methods
//! and edits to three of the four do break it. Measured 2026-12-26 between 04:10Z and 04:15Z, lease held, one edit
//! at a time, `cargo test -p fibmalloc --test global_allocator_sam`, restored byte-exact after each (tree
//! re-checked clean, sha unchanged):
//!
//! * trait `alloc` -> `null_mut()`: the binary dies with SIGABRT (signal 6) before any summary line, because std
//!   aborts on a failed allocation in its own start-up. Same bucket as the `realloc` case below: a kill whose
//!   cause is the allocator, with no cell attributable.
//! * trait `alloc_zeroed` -> plain `alloc`: `the_trait_alloc_zeroed_delivers_zeros` panics at
//!   `global_allocator_sam.rs:299`, and the summary reads `8 passed; 1 failed`. The only one of the three that
//!   names its cell.
//! * trait `realloc` -> `ptr` (no-op): exit 101 with a panic inside libtest's own terminfo parser
//!   (`library/test/src/term/terminfo/parser/compiled.rs:303`) and no `test result:` line at all. A no-op
//!   `realloc` returns the original pointer for a larger size, which is consistent with the caller then writing
//!   past the end of the grant; the mechanism is inferred from that shape, not traced. The engine already has the
//!   right bucket for this: `classify_output` at `fibmalloc-sam-tools/src/mutate.rs:1777`-`:1783` reports a binary
//!   that died mid-run as `KILLED-RUNTIME` with the detail "a test binary failed without a summary", precisely so
//!   `failed == 0` over the summaries that do exist cannot be read as a pass.
//! * trait `dealloc` -> `let _ = (ptr,);`: **9 passed, 0 failed**. The battery is blind to this one only.
//!
//! So the hole is specifically the *free path* at the trait seam, the single `GlobalAlloc` method no cell of the
//! inherited battery asserts anything about. It is also the method UC-15's promise turns on: a process allocator
//! that allocates correctly and never returns memory is still not a working process allocator. The new battery is
//! named `galloc_release_sam.rs` for that reason, and it is a separate integration binary rather than an edit to
//! the inherited one, because `#[global_allocator]` is one per binary and the existing file's nine cells are the
//! row's level-0 evidence as committed. Two of the witness's own cells are premise cells that no mutant targets
//! (`allocator_is_a_zero_sized_type`, `trait_and_inherent_entry_points_agree_on_layout`); they exist to make the
//! equivalence argument below a measurement rather than a reading of the source.
//!
//! The delta this row uses is **per-block liveness across the free**. Two candidate instruments were rejected
//! first. `Allocator::total_usage` is the wrong one outright: it is `mapped_bytes`, which never decreases (a
//! granule is unmapped only on a full window drain), and the row's own inherited battery records the consequence
//! in the doc comment of `the_global_allocator_is_actually_ours` at `global_allocator_sam.rs:231`-`:236` - a
//! `Vec` growth fully served from already-mapped pages reads `5550080 -> 5550080`.
//!
//! The instrument that works is `Allocator::owns`, which reports whether the arena recognises a pointer as a live
//! block, and the crust's own unit test already asserts it goes false on release (`fibmalloc/src/lib.rs:1207`).
//! That test reaches the state through the inherent method; nothing reached it through the trait, which is exactly
//! the hole. Free through `GlobalAlloc::dealloc` and read `owns` back: a working crust answers false, a no-op free
//! leaves the block live and answers true. This was assumed to be impossible at first - an earlier draft of this
//! header argued that a live block and its recycled replacement are both live to `usable_size`, so no ownership
//! query could see the free - and that argument was wrong in a way worth keeping on the record, because it nearly
//! caused a much more complicated exhaustion harness to be built. What makes the simple oracle sound is *scope*:
//! `owns` on the freed pointer, read with nothing allocated in between, cannot be confused by recycling, because
//! recycling only ever hands the grant to a *later* request. The control probe at 04:10:46Z measures it: with the
//! trait `dealloc` stubbed to a no-op, 8 of the 10 witness cells fail and the battery reports
//! `2 passed; 8 failed`, the load-bearing one saying "a block freed through `GlobalAlloc::dealloc` is still live,
//! so the trait free never reached the arena". The note at `fibmalloc/src/lib.rs:1205`-`:1206` (do not allocate
//! between the free and the read) is the one constraint the witnesses obey, and the multithreaded cell satisfies
//! it structurally by giving each worker a private size band so no other worker can be handed its grant.
//!
//! `usable_size(p) == 0` is asserted alongside `!owns(p)` rather than instead of it, so a free that released the
//! run but left the tag behind fails too. Both are per-block, so neither races libtest's own traffic.
//!
//! Hence the acceptance bar for this row, stated as the owner stated it: **a no-op `dealloc` must fail the row 11
//! battery.** It is swept as a mutant here (`galloc-trait-dealloc-noop`) and the witness that meets it is
//! `a_trait_free_ends_the_blocks_liveness`, so the bar is measured by this table rather than asserted in prose.
//!
//! # Scope and overlap, registered rather than quietly doubled
//!
//! Rows are separated by *edit*, not by file. Several scopes below are code other rows already judge, and where a
//! mutant's edit is one an existing round already makes, it is not repeated here:
//!
//! * `mutate_rounds_usage.rs` (row 7) owns `Allocator::release_spare` as its `spare` target - the trait of it is
//!   `usage-facade` line `static trim reclaims live blocks`, and `usage-route` judges the same edit through
//!   `release_spare_keeps_what_is_live` in the very battery that left the dealloc leak invisible. `release_spare`
//!   is therefore *not* a target of this table.
//! * Row 7 also owns the query arithmetic the crust forwards to: `usable_size` (`usable`, `heapusable`),
//!   `grant_extent`, `is_ours`. `Allocator::usable_size` and `Allocator::owns` are swept here only for edits to
//!   the *forwarding*, which no row 7 edit can express.
//! * `mutate_rounds_zeroed.rs` (row 5) owns `alloc_zeroed_in`, `mutate_rounds_free.rs` (row 4) owns `pop` /
//!   `release`, `mutate_rounds_batch.rs` (row 13) owns `push` / `balloc_in` / `fetch_in` / `retire_in` /
//!   `pointer_to_grant`, `mutate_rounds_align.rs` (row 6) owns `alloc_in` / `grant_bytes` / `tag` / `dangling`.
//!   Nothing here edits inside those core or helper bodies; the crust is swept at the seam where it hands over.
//! * `mutate_rounds_libc.rs` (row 12) owns the eight `extern "C"` names in `fibmalloc-abi/src/lib.rs`. UC-15
//!   explicitly refuses the claim that row 11 covers that drop-in surface, so this table does not touch it.
//!
//! # Equivalences, and why they are cheap here
//!
//! The crust is delegation, so some wrong-looking edits are not wrong. `Allocator` is a zero-sized type
//! (`fibmalloc/src/lib.rs:542`, `pub struct Allocator;`) and every inherent method is an associated function
//! taking no `self` (`:597`-`:704`), so `Self::x()` and `Allocator::x()` inside `impl GlobalAlloc for Allocator`
//! are the same call. That is a claim about the source, and the witness pins it so a survivor can rest on a
//! measurement: `allocator_is_a_zero_sized_type` asserts the type's size is zero, and
//! `trait_and_inherent_entry_points_agree_on_layout` asserts both routes answer the same layout question
//! identically. Neither cell is a mutant target; they are premises.
//!
//! No mutant is labelled `[equiv]` from that argument alone. The label is applied only to survivors the sweeps
//! actually measure, and each is then tied to the premise that justifies it. The measured equivalences are the
//! two zeroed-route swaps (same grant and pointer, only extra clearing of memory whose contents plain `alloc`
//! leaves unspecified) and the two `with_arena` boot-order edits (both reads and stores sit inside the same
//! `Guard`, so Acquire and the store-before-write order add no edge any reader can observe).
//!
//! `galloc-wa-heap` is the one crust edit that changes which arena a request resolves to, and it is deliberately
//! *not* labelled: `heap_is_independent_of_the_process_arena` is the committed unit test that states the
//! separation, so the expectation is a kill, and a survival there would be a finding about the witnesses rather
//! than an equivalence to file away.

use crate::mutate::{Classify, FileSpec, Mutant, Round, Target};

/// The facade: the process allocator's own code. Paths are repository-relative to the `rs-fibmalloc` submodule,
/// which is what `mutate::repo_root` resolves to.
pub const FACADE: FileSpec = FileSpec {
    key: "facade",
    path: "fibmalloc/src/lib.rs",
};

// --------------------------------------------------------------------------------------- targets
// Every signature is unique file-wide against the current source; the static tier of
// `fibmalloc-sam-tools/tests/mutate_galloc_sam.rs` re-resolves each scope and each mutant anchor on every run,
// so a drifted name fails there instead of reporting a clean round. Leading whitespace is trimmed by the engine
// before comparison; it is kept in the literals below to match how the source reads.

/// The crust half of the scopes: the four trait methods plus `with_arena`, the code `#[global_allocator]` runs.
///
/// Two lists rather than slices of one, because range indexing is unavailable in const context on stable (`Index`
/// is not a const trait). The static tier in `fibmalloc-sam-tools/tests/mutate_galloc_sam.rs` is what makes the
/// split safe to rely on: it asserts every scope and every mutant appears in exactly one of the two lists, so a
/// new entry added to the wrong half or to neither fails there, not silently in a sweep report.
pub const GALLOC_CRUST_TARGETS: &[Target] = &[
    // The four trait methods: the whole of what `#[global_allocator]` installs.
    Target::body(
        "ga_alloc",
        0,
        "    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {",
    ),
    Target::body(
        "ga_dealloc",
        0,
        "    unsafe fn dealloc(&self, ptr: *mut u8, _layout: Layout) {",
    ),
    Target::body(
        "ga_realloc",
        0,
        "    unsafe fn realloc(&self, ptr: *mut u8, old: Layout, new_size: usize) -> *mut u8 {",
    ),
    Target::body(
        "ga_zeroed",
        0,
        "    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {",
    ),
    // The single route to the process arena.
    Target::body(
        "with_arena",
        0,
        "    fn with_arena<R>(f: impl FnOnce(&mut Arena) -> R) -> R {",
    ),
];

/// The inherent half: the entry points a direct `fibmalloc` caller uses and std never sees directly.
pub const GALLOC_INHERENT_TARGETS: &[Target] = &[
    Target::body(
        "fa_alloc",
        0,
        "    pub fn alloc(layout: Layout) -> *mut u8 {",
    ),
    Target::body(
        "fa_alloc_zeroed",
        0,
        "    pub fn alloc_zeroed(layout: Layout) -> *mut u8 {",
    ),
    Target::body("fa_dealloc", 0, "    pub unsafe fn dealloc(ptr: *mut u8) {"),
    Target::body(
        "fa_realloc_ptr",
        0,
        "    pub unsafe fn realloc_ptr(ptr: *mut u8, new: Layout) -> *mut u8 {",
    ),
    Target::body(
        "fa_realloc",
        0,
        "    pub unsafe fn realloc(ptr: *mut u8, old: Layout, new: Layout) -> *mut u8 {",
    ),
    Target::body(
        "fa_try_alloc",
        0,
        "    pub fn try_alloc(layout: Layout) -> Result<NonNull<u8>, AllocationError> {",
    ),
    Target::body(
        "fa_try_alloc_zeroed",
        0,
        "    pub fn try_alloc_zeroed(layout: Layout) -> Result<NonNull<u8>, AllocationError> {",
    ),
    Target::body("fa_try_realloc", 0, "    pub unsafe fn try_realloc("),
    Target::body("fa_owns", 0, "    pub fn owns(ptr: *const u8) -> bool {"),
];

// --------------------------------------------------------------------------------------- mutants
// `ga_*` edits are the delegation seam `#[global_allocator]` actually calls; `fa_*` edits are the inherent
// entry points a caller uses directly; `wa_*` edits are the one-arena resolution itself.

pub const GALLOC_CRUST_MUTANTS: &[Mutant] = &[
    // ------------------------------------------------------------------------ trait dealloc: the row's bar
    // The owner's hand probe, made a permanent mutant. This is the acceptance criterion for row 11: if this
    // edit survives, nothing in the row's evidence has closed the gap it was written for.
    Mutant::new(
        "galloc-trait-dealloc-noop",
        "ga_dealloc",
        "        unsafe { Allocator::dealloc(ptr) };",
        "        let _ = (ptr,);",
    ),
    // The other shape of the same fault: the call is made against a different receiver, so a mutation that
    // reads the receiver instead of ignoring it would be caught here.
    Mutant::new(
        "galloc-trait-dealloc-forwards-usable-not-payload",
        "ga_dealloc",
        "        unsafe { Allocator::dealloc(ptr) };",
        "        unsafe { Allocator::dealloc(pointer_to_grant(ptr as *const u8) as *mut u8) };",
    ),
    // ------------------------------------------------------------------------ trait alloc: the grant seam
    Mutant::new(
        "galloc-trait-alloc-null",
        "ga_alloc",
        "        Self::alloc(layout)",
        "        core::ptr::null_mut()",
    ),
    Mutant::new(
        "galloc-trait-alloc-zeroed-route",
        "ga_alloc",
        "        Self::alloc(layout)",
        "        Self::alloc_zeroed(layout)",
    )
    .equiv(),
    Mutant::new(
        "galloc-trait-alloc-forgets-alignment",
        "ga_alloc",
        "        Self::alloc(layout)",
        "        Self::alloc(Layout::from_size_align(layout.size(), 8).unwrap())",
    ),
    Mutant::new(
        "galloc-trait-alloc-forgets-size",
        "ga_alloc",
        "        Self::alloc(layout)",
        "        Self::alloc(Layout::from_size_align(8, layout.align()).unwrap())",
    ),
    // ------------------------------------------------------------------------ trait realloc: the resize seam
    Mutant::new(
        "galloc-trait-realloc-noop",
        "ga_realloc",
        "        unsafe { Allocator::realloc(ptr, old, new) }",
        "        ptr",
    ),
    Mutant::new(
        "galloc-trait-realloc-drops-alignment",
        "ga_realloc",
        "        let Ok(new) = Layout::from_size_align(new_size, old.align()) else {",
        "        let Ok(new) = Layout::from_size_align(new_size, 8) else {",
    ),
    Mutant::new(
        "galloc-trait-realloc-frees-on-refusal",
        "ga_realloc",
        "            return core::ptr::null_mut();",
        "            unsafe { Allocator::dealloc(ptr) };\n            return core::ptr::null_mut();",
    ),
    Mutant::new(
        "galloc-trait-realloc-refuses-everything",
        "ga_realloc",
        "        unsafe { Allocator::realloc(ptr, old, new) }",
        "        let _ = new;\n        core::ptr::null_mut()",
    ),
    // ------------------------------------------------------------------------ trait alloc_zeroed
    Mutant::new(
        "galloc-trait-zeroed-forgets-clearing",
        "ga_zeroed",
        "        Self::alloc_zeroed(layout)",
        "        Self::alloc(layout)",
    ),
    Mutant::new(
        "galloc-trait-zeroed-answers-null",
        "ga_zeroed",
        "        Self::alloc_zeroed(layout)",
        "        core::ptr::null_mut()",
    ),
    // ------------------------------------------------------------------------ with_arena: the one-arena route
    Mutant::new(
        "galloc-wa-rebuilds-every-entry",
        "with_arena",
        "        if !GLOBAL_ARENA.built.load(Ordering::Acquire) {",
        "        if true {",
    ),
    // The boot guard has three separate failure modes, and the first draft of this table collapsed two of them
    // into one entry named for the third. The original edit replaced the whole condition, which drops the `!` as
    // well as the ordering, so it never booted the arena at all; it was recorded as SURVIVED and I nearly
    // registered that as a blind spot in the publish order. It is not: it is a blind spot in *booting*, which is
    // a different claim. Split into the three a reader would expect the name to cover.
    Mutant::new(
        "galloc-wa-never-boots",
        "with_arena",
        "        if !GLOBAL_ARENA.built.load(Ordering::Acquire) {",
        "        if GLOBAL_ARENA.built.load(Ordering::Relaxed) {",
    ),
    // The publish-order defect the name above was carrying: write the arena, then announce it. Here the announce
    // happens first, so a reader that could see the flag without the lock would take an uninitialised cell.
    Mutant::new(
        "galloc-wa-publishes-before-writing",
        "with_arena",
        "            unsafe { GLOBAL_ARENA.arena.get().write(MaybeUninit::new(Arena::new())) };\n            GLOBAL_ARENA.built.store(true, Ordering::Release);",
        "            GLOBAL_ARENA.built.store(true, Ordering::Release);\n            unsafe { GLOBAL_ARENA.arena.get().write(MaybeUninit::new(Arena::new())) };",
    )
    .equiv(),
    // The load half on its own: the guard keeps its shape and only the acquire is dropped, which is the change a
    // reviewer is most likely to make by accident while touching the line.
    Mutant::new(
        "galloc-wa-acquire-dropped",
        "with_arena",
        "        if !GLOBAL_ARENA.built.load(Ordering::Acquire) {",
        "        if !GLOBAL_ARENA.built.load(Ordering::Relaxed) {",
    )
    .equiv(),
    // `Heap`'s field is private but `impl GlobalAlloc for Allocator` is in the same module, so this edit
    // compiles, and `Heap::new` maps nothing so building one inside the crust cannot re-enter the allocator.
    // The edit has to replace the trailing `f(arena)` as well as the binding: the first sweep's version left
    // that line dangling and the engine correctly recorded BAD-MUT `error[E0423]: cannot find value `arena``,
    // which was my bug and not a transient build failure.
    Mutant::new(
        "galloc-wa-heap",
        "with_arena",
        "        let arena = unsafe { (*GLOBAL_ARENA.arena.get()).assume_init_mut() };\n        f(arena)",
        "        let mut heap = crate::Heap::new();\n        f(&mut heap.arena)",
    ),
    Mutant::new(
        "galloc-wa-skips-guard",
        "with_arena",
        "        let _guard: Guard<'_> = Guard::new(&GLOBAL_ARENA.lock);",
        "        let _guard: Guard<'_> = Guard::new(&GLOBAL_ARENA.lock);\n        drop(_guard);",
    ),
];

// ------------------------------------------------------------------------ inherent alloc / alloc_zeroed
/// The inherent entry points a direct caller uses.
pub const GALLOC_INHERENT_MUTANTS: &[Mutant] = &[
    Mutant::new(
        "galloc-fa-alloc-forgets-arena",
        "fa_alloc",
        "        Self::with_arena(|arena| alloc_in(arena, layout))",
        "        core::ptr::null_mut()",
    ),
    Mutant::new(
        "galloc-fa-alloc-zeroed-route",
        "fa_alloc",
        "        Self::with_arena(|arena| alloc_in(arena, layout))",
        "        Self::with_arena(|arena| alloc_zeroed_in(arena, layout))",
    )
    .equiv(),
    Mutant::new(
        "galloc-fa-zeroed-plain-route",
        "fa_alloc_zeroed",
        "        Self::with_arena(|arena| alloc_zeroed_in(arena, layout))",
        "        Self::with_arena(|arena| alloc_in(arena, layout))",
    ),
    // ------------------------------------------------------------------------ inherent dealloc
    Mutant::new(
        "galloc-fa-dealloc-noop",
        "fa_dealloc",
        "        Self::with_arena(|arena| unsafe { dealloc_in(arena, ptr) });",
        "        let _ = ptr;",
    ),
    Mutant::new(
        "galloc-fa-dealloc-allocs",
        "fa_dealloc",
        "        Self::with_arena(|arena| unsafe { dealloc_in(arena, ptr) });",
        "        Self::with_arena(|arena| unsafe { alloc_in(arena, Layout::from_size_align(8, 8).unwrap()); dealloc_in(arena, ptr) });",
    ),
    // ------------------------------------------------------------------------ inherent realloc / realloc_ptr
    Mutant::new(
        "galloc-fa-realloc-keeps-original",
        "fa_realloc",
        "        Self::with_arena(|arena| unsafe { realloc_in(arena, ptr, old, new) })",
        "        Self::with_arena(|arena| unsafe { let q = alloc_in(arena, new); if !q.is_null() && old.size().min(new.size()) != 0 { core::ptr::copy_nonoverlapping(ptr, q, old.size().min(new.size())); } q })",
    ),
    Mutant::new(
        "galloc-fa-realloc-forgets-arena",
        "fa_realloc",
        "        Self::with_arena(|arena| unsafe { realloc_in(arena, ptr, old, new) })",
        "        ptr",
    ),
    Mutant::new(
        "galloc-fa-realloc-ptr-answers-old",
        "fa_realloc_ptr",
        "        Self::with_arena(|arena| unsafe { realloc_from_ptr(arena, ptr, new) })",
        "        ptr",
    ),
    Mutant::new(
        "galloc-fa-realloc-ptr-answers-null",
        "fa_realloc_ptr",
        "        Self::with_arena(|arena| unsafe { realloc_from_ptr(arena, ptr, new) })",
        "        core::ptr::null_mut()",
    ),
    // ------------------------------------------------------------------------ fallible wrappers
    Mutant::new(
        "galloc-fa-try-alloc-answers-ok",
        "fa_try_alloc",
        "        NonNull::new(Self::alloc(layout)).ok_or(AllocationError { layout })",
        "        Ok(unsafe { NonNull::new_unchecked(dangling(layout)) })",
    ),
    Mutant::new(
        "galloc-fa-try-alloc-loses-layout",
        "fa_try_alloc",
        "        NonNull::new(Self::alloc(layout)).ok_or(AllocationError { layout })",
        "        NonNull::new(Self::alloc(layout)).ok_or(AllocationError { layout: Layout::new::<u8>() })",
    ),
    Mutant::new(
        "galloc-fa-try-zeroed-forgets-clearing",
        "fa_try_alloc_zeroed",
        "        NonNull::new(Self::alloc_zeroed(layout)).ok_or(AllocationError { layout })",
        "        NonNull::new(Self::alloc(layout)).ok_or(AllocationError { layout })",
    ),
    Mutant::new(
        "galloc-fa-try-realloc-reports-old-layout",
        "fa_try_realloc",
        "        NonNull::new(unsafe { Self::realloc(ptr, old, new) }).ok_or(AllocationError { layout: new })",
        "        NonNull::new(unsafe { Self::realloc(ptr, old, new) }).ok_or(AllocationError { layout: old })",
    ),
    // Forwards the request to the old size instead of the new one, so a growth is answered with the original
    // block. The distinct fault from `reports-old-layout`, which only changes what the error names.
    Mutant::new(
        "galloc-fa-try-realloc-ignores-new-size",
        "fa_try_realloc",
        "        NonNull::new(unsafe { Self::realloc(ptr, old, new) }).ok_or(AllocationError { layout: new })",
        "        NonNull::new(unsafe { Self::realloc(ptr, old, old) }).ok_or(AllocationError { layout: new })",
    ),
    // ------------------------------------------------------------------------ owns
    Mutant::new(
        "galloc-fa-owns-answers-for-any-pointer",
        "fa_owns",
        "        Self::usable_size(ptr) != 0",
        "        !ptr.is_null()",
    ),
];

/// The trait seam and the one-arena route: the code `#[global_allocator]` itself invokes.
///
/// Judged through both batteries. The scenario cells are what std and libtest exercise implicitly (every `Vec`
/// growth in them goes through this seam), and the release cells add the per-block liveness oracle the scenario
/// battery lacks. Split from the inherent round so a survivor says *which seam* is unproven rather than only that
/// something in `lib.rs` is; that is the reason row 7 keeps `usage-facade` and `usage-route` apart.
///
/// Each filter is a cell that exists in one of the two batteries, and the static tier in
/// `fibmalloc-sam-tools/tests/mutate_galloc_sam.rs` asserts it: a filter that matches nothing makes the sweep run
/// an empty battery, which reports a clean sweep for mutants that were never executed. The 13 phantom names an
/// earlier draft of this table carried are exactly that failure, caught before the sweep rather than after.
pub static GALLOC_CRUST: Round = Round {
    name: "galloc-crust",
    files: &[FACADE],
    targets: GALLOC_CRUST_TARGETS,
    filters: &[
        // the release witnesses, including the one that exists for `galloc-trait-dealloc-noop`
        "a_trait_free_ends_the_blocks_liveness",
        "growing_through_the_trait_carries_the_alignment_too",
        "the_process_arena_keeps_its_counters_across_a_read",
        "cross_free_entry_points_agree_on_one_arena",
        "a_dropped_vec_stops_being_live_and_a_grown_one_releases_what_it_replaced",
        "a_refused_trait_growth_leaves_a_block_that_can_still_be_freed",
        "a_zero_sized_trait_growth_releases_the_original",
        "a_recycled_grant_comes_back_cleared_through_the_trait",
        "one_arena_answers_for_the_whole_process",
        "many_threads_release_through_the_trait_and_liveness_agrees",
        "foreign_and_ignored_pointers_do_not_disturb_what_is_live",
        "the_fallible_wrappers_answer_and_report_a_refused_layout",
        // the premise cells, kept in the selection so a drifted premise fails loudly in every sweep
        "allocator_is_a_zero_sized_type",
        "trait_and_inherent_entry_points_agree_on_layout",
        // the boot-invariant witness that closes `galloc-wa-never-boots`
        "process_arena_is_booted_with_new_state",
        // the inherited scenario cells that reach this seam
        "the_global_allocator_is_actually_ours",
        "the_trait_alloc_zeroed_delivers_zeros",
        "growing_through_the_trait_carries_the_payload_and_the_new_extent",
        "a_refused_growing_realloc_leaves_the_block_owned_by_the_caller",
        "std_containers_work_on_the_arena",
        "queries_on_std_owned_memory_are_consistent",
        "concurrent_allocation_is_serialised",
        "std_formatting_from_many_threads_survives",
        "release_spare_keeps_what_is_live",
    ],
    classify: Classify::WithCompile,
    neuter: None,
    mutants: GALLOC_CRUST_MUTANTS,
};

/// The inherent entry points: the same arena, reached by a caller who uses `fibmalloc` directly instead of
/// through the allocator role.
///
/// These are the calls a direct `fibmalloc` user makes, which std never sees *as calls*. But the trait forwards
/// here, so a cell that allocates through the trait still executes the edited body; the release battery carries
/// every filter for that reason, including the trait-path cells, and no scenario cell is borrowed. Row 11's B
/// evidence is the release witnesses, so this round is judged by them alone: one binary, one rebuild per mutant,
/// and a survivor that names an oracle that actually reached the edited function.
pub static GALLOC_INHERENT: Round = Round {
    name: "galloc-inherent",
    files: &[FACADE],
    targets: GALLOC_INHERENT_TARGETS,
    filters: &[
        "a_trait_free_ends_the_blocks_liveness",
        "null_frees_do_not_let_the_arena_allocate",
        "cross_free_entry_points_agree_on_one_arena",
        "a_dropped_vec_stops_being_live_and_a_grown_one_releases_what_it_replaced",
        "a_refused_trait_growth_leaves_a_block_that_can_still_be_freed",
        "a_zero_sized_trait_growth_releases_the_original",
        "a_recycled_grant_comes_back_cleared_through_the_trait",
        "one_arena_answers_for_the_whole_process",
        "many_threads_release_through_the_trait_and_liveness_agrees",
        "foreign_and_ignored_pointers_do_not_disturb_what_is_live",
        "the_fallible_wrappers_answer_and_report_a_refused_layout",
        "the_fallible_zeroing_wrapper_clears_a_recycled_grant",
        "the_pointer_only_grow_moves_a_payload_it_cannot_hold",
        "allocator_is_a_zero_sized_type",
        "trait_and_inherent_entry_points_agree_on_layout",
    ],
    classify: Classify::WithCompile,
    neuter: None,
    mutants: GALLOC_INHERENT_MUTANTS,
};

/// The row's rounds, kept apart from the generated catalogue on purpose: the generated `TOTAL` is a contract
/// with that module's own battery and must not move when this row's table grows.
pub fn all() -> Vec<&'static Round> {
    vec![&GALLOC_CRUST, &GALLOC_INHERENT]
}
