//! Row 6 candidate: the ALIGN rounds. Hand-authored, and deliberately **not** registered in
//! `mutate_rounds::all()`, for the same reasons as `mutate_rounds_zeroed.rs`.
//!
//! # Why this round, and what gap it closes
//!
//! Row 6 was scored 75 with `B` at half because the aligned-allocation claim had witnesses but no sweep
//! behind it. `mutate_rounds.rs`, `..._alloc`, `..._free`, `..._resize` and `..._zeroed` edit only
//! `arena.rs`, `arena_test.rs` and `fibmalloc/src/lib.rs`, and none has a scope whose signature is `tag`,
//! `grant_bytes`, `header_of`, `dangling`, or any ABI entry point. So "the usable pointer is `round_up(base
//! + TAG_SIZE, align)`, inside a grant of `size + TAG_SIZE + align`" was asserted by tests and never attacked.
//!
//! # Five rounds: one per (oracle, crate), and a round never edits a file its oracle cannot see
//!
//! That rule shaped this file, and it cost a draft. An earlier version put ABI edits (`posix_memalign`'s
//! rejection arms, `pvalloc`'s round-up) into a round whose battery named the UC-11 *facade* matrix. The
//! matrix calls `Heap::alloc` directly and never links the ABI crate, so every one of those mutants would run
//! against a binary that cannot observe them and come back SURVIVED - gaps invented by the harness, not found
//! in the code. A later draft then merged the facade and ABI edits into one round, which is a shape the
//! engine can carry (it resolves a mutant's file through its target) but which the const rules do not let a
//! `static` build without `concat`, and `concat` needs a `Vec`. Two single-file rounds judged by the same
//! child are more direct: each round names exactly one crate, and that is the invariant worth keeping.
//!
//! * [`ALIGN_FACADE`] - edits the facade. Battery: `-p fibmalloc --lib`.
//! * [`ALIGN_SCENARIO`] - same facade edits, judged by the level-0 scenario (`--test uc11_aligned_sam`).
//! * [`ALIGN_MATRIX`] - same facade edits, judged by the level-1 matrix (`--test uc11_aligned_matrix_sam`).
//! * [`ALIGN_ROUTE`] - same facade edits, judged by the preloaded child (`--test abi_interpose_sam`). The
//!   child calls `posix_memalign` and `aligned_alloc` (ABI), which call `Allocator::alloc` (facade), which
//!   reaches the arena (core), so the shift machinery is visible through this oracle too. Measured: it kills
//!   eight of the ten, and the one edit no in-process battery kills (`grant does not reserve a tag`) dies
//!   here.
//! * [`ALIGN_ABI`] - edits only the ABI crate, judged by the same child witness. The ABI crate has no test
//!   harness and cannot have one, because building its source as a test binary would define strong
//!   `malloc`/`free` inside the process running the suite (`fibmalloc-abi/Cargo.toml`), so the child is the
//!   only route by which these entry points can be swept at all. The witness preloads the built cdylib and a
//!   nested `cargo build -p fibmalloc-abi` runs inside the step, inheriting the ambient `RUSTFLAGS`, so the
//!   mutated source is the one the child loads. Measured before this round was written: with `pvalloc`'s
//!   round-up mutated from `& !(page - 1)` to `& (page - 1)`, the child failed the "the two entry points are
//!   the same function" assertion.
//!
//! `Round::files` is indexed by `Target::file`, and each round here has one file (index 0). Splitting the
//! facade and ABI edits into two rounds instead of one mixed round keeps that shape and the crate-per-round
//! invariant both simple.
//!
//! # Anchor discipline
//!
//! Each `old` was measured to occur exactly once inside the body of its own scope before being written
//! (`fibmalloc/src/lib.rs`: `grant_bytes` 133-135, `tag` 138-149, `header_of` 216-222, `dangling` 268-273,
//! `alloc_in` 280-307; `fibmalloc-abi/src/lib.rs`: `allocate_aligned` 127-137, `aligned_alloc` 260-266,
//! `memalign` 271-278, `pvalloc` 298-307, `posix_memalign` 323-341), and
//! `align_anchors_are_unique_within_scope_sam` re-checks it against the current source. Several anchors are
//! shared *file-wide* and only the scope separates them:
//!
//! * `        set_errno(ENOMEM);` occurs **six times** in the ABI file, once in `allocate_aligned`'s body.
//! * `!alignment.is_power_of_two()` and `!alignment.is_multiple_of(word)` are shared across entry points;
//!   the multiple-of rule appears only in `posix_memalign`, which is why that mutant is scoped there.
//! * `return core::ptr::null_mut();` occurs twice in the `alloc_in` body (the overflow arm and the null-grant
//!   arm), so the null-grant edit uses the two-line block anchor `    if c.ptr.is_null() {\n        return
//!   core::ptr::null_mut();`, which occurs once. A block anchor has to carry the first line's indentation,
//!   because `apply_in_span` only accepts a multi-line match that starts exactly at a line offset.
//! * `if p.is_null() { ENOMEM } else { OK }` occurs once, in `posix_memalign`'s tail.
//! * The `size.checked_add(TAG_SIZE).and_then(|x| x.checked_add(align))` line carries two different mutants
//!   (`grant does not reserve a tag` replaces the whole expression, `grant does not reserve the alignment`
//!   deletes the trailing `.and_then(|x| x.checked_add(align))`). The second is written as a deletion rather than
//!   a rewrite of `x.checked_add(align))` to `x)`, because the latter changes `and_then`'s closure return type
//!   from `Option<usize>` to `usize` and dies on a type error before the battery can say anything about the
//!   missing slack. Both anchors resolve to one match within the scope.
//!
//! No anchor in this file contains a `//`.
//!
//! # Predictions, read off the named witnesses before any sweep ran
//!
//! Several say "the matrix's cell size=X align=Y" rather than "a test fails", because a breadth battery's
//! value is that it names the input that discriminates.
//!
//! * `floor not raised to a tag word` - drops `+ TAG_SIZE` from `tag`'s rounding, so `aligned` becomes
//!   `round_up(base, align)`. The failure is *not* the payload alignment (for a base already on the request's
//!   grid the payload lands identically) but the header: it is written to `aligned - TAG_SIZE`, which is now
//!   at or below `base`, off the front of the grant. So `usable_size`/`pointer_to_grant` decode a header
//!   outside the block and report 0. Expected KILLED by `grant_alignment_matches_the_layout` (size 40, the
//!   `align = 1..=65536` ladder, which asserts `usable >= 40`) and by the matrix's grid, whose every cell
//!   decodes the header and asserts `usable >= size`.
//! * `grant misaligned by one` - mask complement removed, so `aligned = addr + 8 + 2*align - 1`, a non-multiple
//!   of `align` for `align > 1`. Expected KILLED by the same ladder's `p % align == 0`.
//! * `header written to the payload address` - the tag names `aligned` instead of `base`, so
//!   `pointer_to_grant` returns the payload and the header is inside it. Expected KILLED by
//!   `grant_round_trips_through_pointer_to_grant`, which asserts `(base as usize) < (p as usize)`.
//! * `header stored one word too low` - writes the tag one word below where the reader looks: a silent
//!   corruption rather than a fault, and the only witness that can see it is one that decodes. Expected
//!   KILLED by the same trip test and by the scenario's grid check.
//! * `grant does not reserve a tag` - removes `+ TAG_SIZE` from the request, so a payload at the worst-case
//!   shift runs `TAG_SIZE` past the grant. Predicted KILLED at a cell where the size lands on an exact rung,
//!   with `uc11_shift_respects_the_next_live_block` as the second witness if the shortfall lands in a
//!   neighbour. Whether some rung granularity absorbs eight bytes is an argument about inputs, not a
//!   constant, so the mutant is **unlabelled** and the sweep decides - exactly as row 5 left `null guard
//!   dropped` to be measured rather than asserted.
//! * `grant does not reserve the alignment` - deletes `.and_then(|x| x.checked_add(align))`, so the grant is the
//!   request plus a tag with no room for the worst-case shift (`lib.rs:131`). Expected KILLED at
//!   `uc11_every_cell_of_the_grid`, `size = 65536`, `align = 65536`, where the grant is short by a whole
//!   alignment and the committed-extent write runs into the next block; the neighbour cell says so.
//! * `grant overflows instead of refusing` - `checked_add` to `wrapping_add`, whose result is `usize` where the
//!   body returns `Option<usize>`. The engine splices the replacement into the matched line, so the step fails
//!   to build. Labelled `compile`, which is the honest bucket: the port cannot express this mistake line-
//!   locally, and the single-statement `size.checked_add(TAG_SIZE)?.checked_add(align)?` was not used because a
//!   `?` in an `Option`-returning body is a different function, not the mistake being modelled.
//! * `null grant answered as a block` - the null arm hands back `tag(c.ptr, layout)` with a null base, and
//!   `tag` dereferences `aligned - TAG_SIZE` near address 0. Expected KILLED, and expected to reach the
//!   classify crash path: the matrix's refusal cell (`uc11_impossible_requests_refuse_rather_than_shrink`)
//!   asserts `is_err()` for the inputs this port refuses (measured: `(64, 1 TiB)` and a size at the top of the
//!   range), but the near-null store faults before that assertion runs.
//! * `zero-size grant asks the arena` - Expected KILLED by
//!   `zero_size_block_round_trips_without_touching_memory`, which asserts `usable_size(p) == 0`,
//!   `!owns(p)`, and `pointer_to_grant(p).is_null()` for a zero layout at align 1, 8, 32, 4096. A real
//!   zero-byte grant decodes to a live block and breaks all three.
//! * `dangling answer not the alignment` - `align.get()` to `1`, so an empty layout reports address 1.
//!   Expected KILLED by the same zero-size test's `p % align == 0` for align 8, 32, 4096.
//!
//! Two edits were *considered and rejected as equivalents*, recorded in [`ALIGN_EQUIV_NOTES`] and argued in
//! the ABI bullets below rather than swept, because shipping them would fabricate a gap:
//!
//! * `header_of`'s `offset < TAG_SIZE` lower bound (`offset < TAG_SIZE` to `offset < 1`). A forged header
//!   naming `base + k` for `0 < k < TAG_SIZE` is rejected upstream by `grant_extent`'s ownership test
//!   (`size_of_alloc` returns 0 for a base that is not a live grant), and the smallest offset for a block this
//!   facade really produced is exactly `TAG_SIZE`. Measured: with both bounds temporarily relaxed
//!   (`offset < 1 || offset > extent`), a forgery probe gave byte-identical `usable_size` and `owns` answers at
//!   every forged offset. Defense-in-depth, no witness, so it is a note and not a mutant.
//!
//! The ABI entry-point edits, judged by the preloaded child (`ALIGN_ABI`):
//!
//! * `alignment floor clamp removed` - `align.max(C_ALIGN)` to `align`, so `memalign(4, 64)` keeps a 4-byte
//!   layout and the facade, honouring the request exactly, delivers a pointer that is 4-aligned but not
//!   16-aligned. The child's existing 8b check (`sub % 4 == 0`) does not see it; the floor assertion added to
//!   8b this round (`sub % C_ALIGN == 0`) does. Expected KILLED there.
//! * `size clamp removed` - `size.max(1)` to `size`, so `aligned_alloc(64, 0)` reaches `alloc_in` with size 0
//!   and returns a dangling address. The new 7c check asserts `malloc_usable_size(p) >= 1`, which a dangling
//!   pointer (reported 0 by `usable_size`) fails. Expected KILLED there.
//! * `failed grant reports no errno` - removes `set_errno(ENOMEM)` from `allocate_aligned`'s null arm. The
//!   new 16 section reads `errno` after a `Layout`-valid request the arena cannot grant (`size = isize::MAX -
//!   19`, whose 16-rounded layout is legal but whose grant of `size + 24` crosses `Arena::allocate`'s
//!   `usize::MAX >> 1` ceiling, so the refusal is by address-space arithmetic and not installed RAM), asserts
//!   `errno` is poisoned to 0 first, and expects 12. Expected KILLED there.
//! * `C11 size rule dropped` - `!size.is_multiple_of(alignment)` to `false`, so `aligned_alloc(64, 196)` is no
//!   longer refused on the size rule and returns a block. Expected KILLED by section 7's
//!   `aligned_alloc(64, 196).is_null()`. (`true` was not used: inverting the clause to always-refuse would
//!   also refuse the conforming `aligned_alloc(64, 192)` next to it, which is a different, coarser mutation
//!   than the one being modelled.)
//! * `power-of-two rule dropped` - **labelled `equiv`, measured.** Deleting `!alignment.is_power_of_two()`
//!   from `aligned_alloc`/`memalign` does not make a non-power-of-two alignment succeed: the fall-through
//!   reaches `allocate_aligned`, whose `Layout::from_size_align` rejects every non-power-of-two alignment and
//!   reports the same null plus `EINVAL`. Measured: `from_size_align(48, 24)` is an error. No return-value or
//!   errno probe separates the two arms, so this is a real redundancy the code documents at section 8, and it
//!   is recorded as `equiv` rather than run as if it could die.
//! * `sub-word alignment accepted` - `!alignment.is_multiple_of(word)` to `is_multiple_of(1)` (always true),
//!   so `posix_memalign(&out, 4, 64)` returns 0 instead of `EINVAL`. This one is NOT equivalent to the floor
//!   clamp: `allocate_aligned` raises 4 to 16 and *succeeds*, so the word rule is the only thing that makes
//!   `posix_memalign` reject 4. Expected KILLED by section 11's `rc == 22`.
//! * `posix EINVAL reported as exhaustion` - the code a C caller switches on. Expected KILLED by section 11's
//!   `rc == 22`.
//! * `posix out parameter left holding the caller's value` - the null-on-EINVAL rule. Expected KILLED by the
//!   three "left a junk out-parameter" assertions in section 11.
//! * `posix code reported for a failed grant` - `if p.is_null() { ENOMEM } else { OK }` to `OK`. Expected
//!   KILLED by the new 16b: `posix_memalign` with the too-large-to-map request, asserting `rc == ENOMEM`.
//! * `pvalloc rounds down instead of up` - the exact edit used to prove the route live. Expected KILLED by
//!   section 9's `pv_us > v_us`.
//! * `pvalloc overflow served as a page` - the `checked_add` `None` arm served a block instead of refusing.
//!   Reachable because `pvalloc` rounds the *raw* `usize` before any `Layout` is built, so `usize::MAX - 1`
//!   overflows the addend. Expected KILLED by section 10's `pvalloc(usize::MAX - 1).is_null()`.
//!
//! `Mutant::count_equiv` is 1 across the five rounds (`power-of-two rule dropped`, only in [`ALIGN_ABI`]),
//! *measured*, not assumed;
//! the second equivalence (`header_of`'s lower bound) is a note rather than a mutant, because no witness can
//! reach it. Everything else is predicted KILLED with a named witness. The one honest compile case
//! (`grant overflows instead of refusing`) is labelled `compile`. A survivor among the rest is a gap in the
//! battery that gets a witness, not a label.
//!
//! # Measured results, 2026-12-25
//!
//! Each round swept once, `bad=0`, `skipped=0`, `restored=yes` in all five reports. Per-round kills of the ten
//! facade shift edits: `align-facade` 8, `align-matrix` 9, `align-scenario` 6, `align-route` 8; the union is
//! **10 of 10**, and the `align-abi` crust is 10 runtime kills plus its one labelled equivalence, i.e. 11 of
//! 11 as designed. Three predictions need correcting against what was measured:
//!
//! * `grant does not reserve a tag` survived all three in-process facade batteries and died only in the
//!   child-process round (`abi_child_body_refuses_what_it_cannot_prove` plus its parent). That is what the
//!   `+ align` slack does: the arena's rung granularity absorbs the missing eight bytes for every input the
//!   facade batteries happen to use, while the C floor assertion `sub as usize % 16 == 0` in section 8b asks a
//!   question about the *reservation*, so the shortfall shows. Not an equivalence, and not labelled as one.
//! * `null grant answered as a block` survived `align-facade` and `align-scenario` and was killed by the matrix
//!   (abort, as predicted) and by the route. The facade unit tests and the level-0 scenario never ask for a
//!   grant the arena refuses, so the null arm is only reachable at breadth.
//! * `zero-size grant asks the arena` and `dangling answer not the alignment` survived `align-route`, and that
//!   is reachability rather than a missing witness: `allocate_aligned` clamps with `size.max(1)` before
//!   `alloc_in` is called, so a C entry point cannot hand it a zero-sized layout. Both are killed by
//!   `align-facade` and `align-matrix`, so they are left unlabelled - `equiv` would claim they are invisible
//!   everywhere, which those two rounds disprove.
//!
//! The route round also exposed a false green in its own harness, fixed in `abi_interpose_sam.rs`: the
//! staleness gate compared the built `.so` only against `fibmalloc-abi/src/lib.rs`, so a mutation of the
//! facade - which the artifact links statically - left a stale artifact looking current and the child measured
//! the unmutated allocator. Every shift edit came back SURVIVED, and the same edit killed the child when run
//! by hand one test earlier in the file. The gate now walks the whole `src` tree of the three crates in the
//! link closure. Worth remembering for any future round judged by a preloaded artifact: an oracle that builds
//! its own subject has to decide *what counts as its subject*, and getting that wrong is silent.

use super::mutate::{Classify, FileSpec, Mutant, Round, Target};

const FACADE: FileSpec = FileSpec {
    key: "facade",
    path: "fibmalloc/src/lib.rs",
};

const ABI: FileSpec = FileSpec {
    key: "abi",
    path: "fibmalloc-abi/src/lib.rs",
};

/// The facade's aligned machinery: the shift, the slack, the header slot, and the answers for the
/// impossible cases. Shared by the four facade-edit rounds; `file` is 0 throughout.
pub const ALIGN_FACADE_TARGETS: &[Target] = &[
    Target::body(
        "tag",
        0,
        "fn tag(base: *mut u8, layout: Layout) -> *mut u8 {",
    ),
    Target::body(
        "grant_bytes",
        0,
        "fn grant_bytes(size: usize, align: usize) -> Option<usize> {",
    ),
    Target::body(
        "alloc_in",
        0,
        "pub fn alloc_in(arena: &mut Arena, layout: Layout) -> *mut u8 {",
    ),
    Target::body("dangling", 0, "fn dangling(layout: Layout) -> *mut u8 {"),
];

/// The ABI entry points that carry an alignment or errno contract. `memalign` is reached through
/// `allocate_aligned` (the floor/size/errno mutants) and its own guard is covered by the shared `power-of-two`
/// reasoning, so it needs no separate scope here. `file` is 0, resolving to the ABI crate through [`ALIGN_ABI`]'s
/// single-file list.
pub const ALIGN_ABI_TARGETS: &[Target] = &[
    Target::body(
        "aligned_alloc",
        0,
        "pub unsafe extern \"C\" fn aligned_alloc(alignment: usize, size: usize) -> *mut c_void {",
    ),
    Target::body(
        "posix_memalign",
        0,
        "pub unsafe extern \"C\" fn posix_memalign(",
    ),
    Target::body(
        "pvalloc",
        0,
        "pub unsafe extern \"C\" fn pvalloc(size: usize) -> *mut c_void {",
    ),
    Target::body(
        "allocate_aligned",
        0,
        "fn allocate_aligned(size: usize, align: usize) -> *mut c_void {",
    ),
];

/// The ten facade alignment edits, reused by every round that judges the facade machinery.
pub const ALIGN_SHIFT_MUTANTS: &[Mutant] = &[
    // ------------------------------------------------------ the rounding, `lib.rs:141`
    Mutant::new(
        "floor not raised to a tag word",
        "tag",
        "let aligned = (addr + TAG_SIZE + layout.align() - 1) & !(layout.align() - 1);",
        "let aligned = (addr + layout.align() - 1) & !(layout.align() - 1);",
    ),
    Mutant::new(
        "grant misaligned by one",
        "tag",
        "& !(layout.align() - 1);",
        "+ layout.align() - 1;",
    ),
    // ------------------------------------------------------ the header slot, `lib.rs:148`
    Mutant::new(
        "header written to the payload address",
        "tag",
        "core::ptr::write((aligned - TAG_SIZE) as *mut usize, addr) };",
        "core::ptr::write((aligned - TAG_SIZE) as *mut usize, aligned) };",
    ),
    Mutant::new(
        "header stored one word too low",
        "tag",
        "core::ptr::write((aligned - TAG_SIZE) as *mut usize, addr) };",
        "core::ptr::write((aligned - 2 * TAG_SIZE) as *mut usize, addr) };",
    ),
    // ------------------------------------------------------ the slack, `lib.rs:135`
    Mutant::new(
        "grant does not reserve a tag",
        "grant_bytes",
        "size.checked_add(TAG_SIZE).and_then(|x| x.checked_add(align))",
        "size.checked_add(align)",
    ),
    Mutant::new(
        "grant does not reserve the alignment",
        "grant_bytes",
        ".and_then(|x| x.checked_add(align))",
        "",
    ),
    // ------------------------------------------------------ the impossible request, `lib.rs:135`
    Mutant::new(
        "grant overflows instead of refusing",
        "grant_bytes",
        "size.checked_add(TAG_SIZE).and_then(|x| x.checked_add(align))",
        "size.wrapping_add(TAG_SIZE).wrapping_add(align)",
    )
    .compile(),
    // ------------------------------------------------------ the grant answers, `lib.rs:289`-`:292`
    Mutant::new(
        "null grant answered as a block",
        "alloc_in",
        "    if c.ptr.is_null() {\n        return core::ptr::null_mut();",
        "    if c.ptr.is_null() {\n        return tag(c.ptr, layout);",
    ),
    Mutant::new(
        "zero-size grant asks the arena",
        "alloc_in",
        "return dangling(layout);",
        "return arena.push(0).ptr;",
    ),
    // ------------------------------------------------------ the empty-layout answer, `lib.rs:272`
    Mutant::new(
        "dangling answer not the alignment",
        "dangling",
        "align.get() as *mut u8",
        "1 as *mut u8",
    ),
];

/// The eleven ABI entry-point edits. `file` 0 in [`ALIGN_ABI`] resolves to the ABI crate.
pub const ALIGN_ENTRY_MUTANTS: &[Mutant] = &[
    // ---- the entry-point contracts, judged only through a real process. These ride `ALIGN_ABI`, the only round
    // whose oracle links the ABI crate; the facade batteries run against a binary that cannot see them.
    Mutant::new(
        "alignment floor clamp removed",
        "allocate_aligned",
        "align.max(C_ALIGN)",
        "align",
    ),
    Mutant::new(
        "size clamp removed",
        "allocate_aligned",
        "Layout::from_size_align(size.max(1), align.max(C_ALIGN))",
        "Layout::from_size_align(size, align.max(C_ALIGN))",
    ),
    Mutant::new(
        "failed grant reports no errno",
        "allocate_aligned",
        "        set_errno(ENOMEM);",
        "",
    ),
    Mutant::new(
        "C11 size rule dropped",
        "aligned_alloc",
        "!size.is_multiple_of(alignment)",
        "false",
    ),
    Mutant::new(
        "power-of-two rule dropped",
        "aligned_alloc",
        "!alignment.is_power_of_two() ||",
        "false ||",
    )
    .equiv(),
    Mutant::new(
        "sub-word alignment accepted",
        "posix_memalign",
        " || !alignment.is_multiple_of(word)",
        "",
    ),
    Mutant::new(
        "posix EINVAL reported as exhaustion",
        "posix_memalign",
        "        unsafe { *memptr = core::ptr::null_mut() };\n        return EINVAL;",
        "        unsafe { *memptr = core::ptr::null_mut() };\n        return ENOMEM;",
    ),
    Mutant::new(
        "posix out parameter left holding the caller's value",
        "posix_memalign",
        "        unsafe { *memptr = core::ptr::null_mut() };",
        "        let _ = memptr;",
    ),
    Mutant::new(
        "posix code reported for a failed grant",
        "posix_memalign",
        "if p.is_null() { ENOMEM } else { OK }",
        "OK",
    ),
    Mutant::new(
        "pvalloc rounds down instead of up",
        "pvalloc",
        "x & !(page - 1)",
        "x & (page - 1)",
    ),
    Mutant::new(
        "pvalloc overflow served as a page",
        "pvalloc",
        "            set_errno(EINVAL);\n            core::ptr::null_mut()",
        "            set_errno(EINVAL);\n            allocate_aligned(1, page)",
    ),
];

/// The `header_of` lower bound, kept out of the runtime rounds and recorded here as a measured equivalence:
/// it never fires on an input the ownership gate has not already refused, so no witness can kill it. The
/// battery asserts it survives rather than sweeping it.
pub const ALIGN_EQUIV_NOTES: &[&str] = &[
    "header_of offset < TAG_SIZE is defense-in-depth: a forged base is rejected by grant_extent's ownership test first",
    "aligned_alloc's !is_power_of_two guard is redundant with Layout::from_size_align inside allocate_aligned",
];

/// The facade machinery, judged by the crate's own unit tests.
pub static ALIGN_FACADE: Round = Round {
    name: "align-facade",
    files: &[FACADE],
    targets: ALIGN_FACADE_TARGETS,
    filters: &[
        "grant_alignment_matches_the_layout",
        "grant_round_trips_through_pointer_to_grant",
        "zero_size_block_round_trips_without_touching_memory",
        "owns_tracks_the_lifetime_of_a_block",
    ],
    classify: Classify::Runtime,
    neuter: None,
    mutants: ALIGN_SHIFT_MUTANTS,
};

/// The same ten edits, judged by the level-0 scenario rather than by the unit tests. Separate rounds and
/// separate runners, so a claim that the scenario covers the shift is measured and not assumed: cargo stops
/// at the first failing target, the trap `zeroed_scenario_filters_reach_the_integration_target_sam` records
/// for row 5.
pub static ALIGN_SCENARIO: Round = Round {
    name: "align-scenario",
    files: &[FACADE],
    targets: ALIGN_FACADE_TARGETS,
    filters: &[
        "uc11_aligned_grants_are_aligned_and_do_not_eat_their_neighbours",
        "uc11_page_floor_grants_keep_the_start_on_the_grid_and_the_payload_on_request",
        "uc11_alignment_survives_a_dirty_reuse",
    ],
    classify: Classify::Runtime,
    neuter: None,
    mutants: ALIGN_SHIFT_MUTANTS,
};

/// The same ten edits again, judged by the level-1 breadth matrix.
pub static ALIGN_MATRIX: Round = Round {
    name: "align-matrix",
    files: &[FACADE],
    targets: ALIGN_FACADE_TARGETS,
    filters: &[
        "uc11_every_cell_of_the_grid",
        "uc11_shift_respects_the_next_live_block",
        "uc11_zeroed_aligned_grants",
        "uc11_resize_honours_both",
        "uc11_impossible_requests_refuse",
        "uc11_aligned_churn_recycles",
    ],
    classify: Classify::Runtime,
    neuter: None,
    mutants: ALIGN_SHIFT_MUTANTS,
};

/// The facade shift edits again, judged through the C entry points running in a real preloaded child process.
/// This is the same ten edits as [`ALIGN_FACADE`], seen through traffic the child sends: the child's
/// `posix_memalign`/`aligned_alloc` path reaches `Allocator::alloc` and so the same shift machinery. Whether the
/// child kills what the facade unit tests already kill is what the sweep measures; a mutant that dies here and
/// nowhere else would be the interesting case.
pub static ALIGN_ROUTE: Round = Round {
    name: "align-route",
    files: &[FACADE],
    targets: ALIGN_FACADE_TARGETS,
    filters: &["interposed_symbols_serve_a_real_process"],
    classify: Classify::Runtime,
    neuter: None,
    mutants: ALIGN_SHIFT_MUTANTS,
};

/// The ABI entry-point contracts, judged by the same child. The crate has no test harness and cannot have one
/// (building its source as a test binary would define strong `malloc`/`free` inside the process running the
/// suite), so a preloaded child is the only witness that can see these edits. Each mutant touches only the ABI
/// crate: no facade-only round credits itself with a kill here could not produce.
pub static ALIGN_ABI: Round = Round {
    name: "align-abi",
    files: &[ABI],
    targets: ALIGN_ABI_TARGETS,
    filters: &["interposed_symbols_serve_a_real_process"],
    classify: Classify::Runtime,
    neuter: None,
    mutants: ALIGN_ENTRY_MUTANTS,
};

/// The hand-authored row 6 rounds, kept apart from the generated catalogue on purpose.
pub fn all() -> Vec<&'static Round> {
    vec![
        &ALIGN_FACADE,
        &ALIGN_SCENARIO,
        &ALIGN_MATRIX,
        &ALIGN_ROUTE,
        &ALIGN_ABI,
    ]
}

/// Sweeps, not distinct edits, for the same reason `mutate_rounds_zeroed::TOTAL` counts that way: the overlap
/// *is* the measurement, since the question is whether the scenario kills what the unit tests do not, whether the
/// matrix kills what the scenario does not, and whether the child process kills what neither facade battery can
/// see. The ten shift edits are swept four times (facade, scenario, matrix, route); the eleven ABI entry-point
/// edits are swept once, through [`ALIGN_ABI`]. Distinct edits: twenty-one (ten facade, eleven ABI). Pinned in
/// the battery so the overlap stays stated rather than silent.
pub const TOTAL: usize = ALIGN_SHIFT_MUTANTS.len() * 4 + ALIGN_ENTRY_MUTANTS.len();
