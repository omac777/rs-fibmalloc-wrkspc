//! Row 7 candidate: the USAGE rounds, over the `musage`-style introspection surface.
//!
//! Hand-authored, and deliberately **not** registered in `mutate_rounds::all()`, for the same reason
//! `mutate_rounds_align.rs` is not: the catalogue's numbers are a contract with the battery, and a round that has
//! not been swept yet does not belong in them.
//!
//! # What gap this closes
//!
//! Row 7 was scored 75 because the level-0 scenario and the level-1 matrix pass while nothing had attacked the six
//! const queries at the source: `total_usage`, `available_buffer`, `total_usage_of_class`, `size_of_alloc`,
//! `present`, `has_provenance`, or the facade and shim entries that forward them. No existing round has a scope
//! whose signature is any of those lines. "The reported footprint is the committed total, the class slots are
//! positional, and the pointer queries separate live from interior from foreign" was asserted by tests and never
//! attacked, and a counter that reads the wrong atomic or scales by the wrong constant passes every "is it inert"
//! assertion, because inertness is a statement about repeatability, not correctness.
//!
//! # Rounds, and the rule that shaped them
//!
//! A round never edits a file its oracle cannot see, it carries one battery, and it edits one crate, so a survivor
//! is attributable. Two earlier drafts of this file broke that rule and were thrown out: one carried
//! `Target { file: 1 }` shim scopes in a round whose only `FileSpec` was the facade (the engine rejects the
//! out-of-range index before it reaches a test), and its `mutants:` lines called `[A, B].concat()`, which yields
//! `&[Mutant; _]` against a `&'static [Mutant]` field. Every round below names one file, one target list, one
//! mutant list.
//!
//! * [`USAGE_CORE`] - the const-query block, `extent`, the counter writers and the release site in
//!   `fibmalloc-core`, judged by the arena unit tests (`-p fibmalloc-core --lib`).
//! * [`USAGE_SCENARIO`] - the same core edits, judged by the level-0 scenario (`--test uc06_usage_sam`).
//! * [`USAGE_MATRIX`] - the same core edits, judged by the level-1 matrix (`--test uc06_usage_matrix_sam`).
//! * [`USAGE_FACADE`] - the facade's usable-pointer arithmetic (`usable_size`, `grant_extent`, `is_ours`) and the
//!   static trim entry, judged by the facade batteries: its own `mod tests` and `facade_surface_sam`, the only
//!   battery that calls `fibmalloc::is_ours` directly.
//! * [`USAGE_ROUTE`] - the facade edits again, judged through the C entry points in a real preloaded child
//!   (`--test abi_interpose_sam`) and through the process-wide allocator (`--test global_allocator_sam`). The child
//!   asks `malloc_usable_size`, which reaches the function under attack through the shim, so the same edits are
//!   seen through an oracle that also exercises the exported symbol.
//! * [`USAGE_ABI`] - edits inside the shim itself, judged by the same child. `fibmalloc-abi` has no test harness
//!   and cannot have one, because building its source as a test binary would define strong `malloc`/`free` inside
//!   the process running the suite (`fibmalloc-abi/Cargo.toml`), so the child is the only route by which these
//!   entry points can be swept at all. The witness rebuilds the cdylib from the ambient sources inside the step, so
//!   the mutated source is the one the child loads (the mechanism row 6 measured).
//!
//! The facade round needs `--lib` *and* `--test facade_surface_sam` in one runner because the two batteries hold
//! different witnesses: `interior_pointers_are_not_blocks` is in the inline module,
//! `is_ours_refuses_wild_pointers_without_reading_them` is in the integration file, and the edits to `is_ours` are
//! only observable through the second. Naming a target is what `mutate::Runner::with_target` is for; pushing onto
//! `extra` by hand is the same thing with more room to drop a profile flag.
//!
//! # Anchor discipline
//!
//! Each `old` occurs exactly once inside the body of its own scope against the current source, and
//! `usage_anchors_are_unique_within_scope_sam` re-checks that count mechanically, which is the check the first
//! draft of this file skipped. Several anchors are shared *file-wide* and only the scope separates them:
//!
//! * `Self::account(&self.mapped_bytes, mapped.saturating_add(bytes));` - the `saturating_sub` twin sits in
//!   `drop_direct`; each edit names its own scope and `apply_in_span` refuses a match outside it.
//! * `Self::account(&self.tier_bytes[tier], charged.saturating_add(bytes));` - twice, in `new_small` (:3666) and
//!   `whole` (:4059). The scope separates them, and they are not interchangeable evidence: the two named witnesses
//!   charge different slots (12,288 to slot 1; 20,480 to slot 4), so an edit that landed on the wrong one would
//!   leave the other witness untouched and read as a survivor.
//! * `if let Some(tier4) = self.tier_bytes.get_mut(4) {` - twice (`dedicated`, `drop_direct`); only the
//!   `dedicated`-scoped edit uses it. The release side is addressed by
//!   `Self::account(tier4, t.saturating_sub(bytes));`, which is unique file-wide.
//! * `if p.is_null() {` in the shim - six times file-wide; the anchor carries its `return 0;` line and the scope
//!   resolves the rest, the way row 6's ABI round addresses `set_errno(ENOMEM);` six times over.
//! * `        None => 0,` in the facade - twice (:221, :264), so it is *not* used: the null-answer edit spells
//!   `usable_size`'s own `let Some(..) = grant_extent(..)` line instead, which is unique.
//!
//! No anchor contains a `//`, and none is a free identifier. The first draft shipped two edits that failed on
//! that count and would each have been recorded as something they are not: an ABI replacement ending in `size`,
//! which is not a local in `malloc_trim`'s body (so the edit could only fail to compile, and it was labelled
//! `[compile]`, booking a guaranteed non-observation as a kill), and a facade replacement naming `FIB_UNIT`,
//! which the facade crate does not import (measured: `error[E0425]: cannot find value \`FIB_UNIT\` in this
//! scope`), while `TAG_SIZE` is a facade-local const and so is in scope there.
//!
//! # Predictions, read off the named witnesses, then measured
//!
//! No edit in this row carries a `[compile]` label. The first draft labelled eight edits that way (six core, two
//! facade) on the reasoning that a `true` behind a comparison or a pointer where a `usize` is returned cannot
//! build. That reasoning was wrong on all eight, and `usage_compile_labels_measured_sam` measured it: every one of
//! those replacements type-checks where it lands, because the fields and arms being overwritten are already
//! `bool`-typed (`let owned = ... == self.const_owner();` binds a bool, not an `Option<Owner>`, and
//! `self.size_of_alloc(p) != 0` is a bool expression, so `true` substitutes for the whole comparison). A
//! `[compile]` label on an edit the compiler accepts books a guaranteed kill for a mutant the battery never
//! refused to build, so the label is gone and the claim is a runtime claim the witnesses below carry. The
//! compile bucket is measured in both directions: a labelled edit must fail to build and an unlabelled one must
//! build, so the label set is empty only because the compiler agreed with every runtime claim.
//!
//! * `report returns pages, not bytes` - the boot footprint (61,440 measured) becomes 15.
//!   `total_usage_reads_the_mapped_bytes_of_this_arena` pins the report to `mapped_bytes`; the scenario's first
//!   assertion is the same edit seen live. Expected KILLED by all three batteries.
//! * `report answers the buffer` - invisible at boot, where buffer and footprint are equal by construction, and
//!   visible one line later, where the scenario pins 61,440 against a 57,344 buffer. KILLED.
//! * `class table swaps two slots` - compiles, and the positional witness fills all five slots with
//!   11/22/33/44/55 and reads each one back, so the swap answers 33 for `medium` and 44 for `large`. KILLED by the
//!   unit battery and by the matrix's class-slot case. The scenario reaches the query once (the `CLASS_HUGE` slot
//!   after a dedicated grant) and the swap leaves slot 4 alone, so this edit is *expected to survive the scenario
//!   round*, which is a measured attribution rather than a gap: level 0 and level 1 are different widths.
//! * `class report answers every request` - the position test's last line asks for `0` with the slots full and
//!   expects `0`; the edit answers slot 0's 11. Runtime kill, expected.
//! * `class report ignores position and reads tier zero` / `class report returns the footprint for a listed class`
//!   - the two confusions the table's own comment calls upstream's trap (positional index vs `runs::tier`). The
//!   positional witness's 22/33/44/55 rows kill both in the unit battery; the matrix's class-slot case kills the
//!   first (the `CLASS_SMALL` cell must stay 0 while `CLASS_PRECISE` holds two pages) and the second (after the
//!   dedicated grant the huge slot must be the footprint *minus* the window's 61,440).
//! * `buffer answers in pages, not bytes` / `buffer answers the footprint` - the scaling witness pins the identity
//!   `available_buffer() == free_pages * FIB_UNIT` at two distinct page counts (boot's, then a synthetic 3) and
//!   asserts the answer is not the raw page count, so the first edit fails the inequality and the second fails both
//!   equalities. The matrix's buffer case pins `buffer == footprint` only at boot and `buffer < footprint` after a
//!   grant, which the swap breaks in both directions.
//! * `every pointer reads as ours` / `provenance skips the owner test` - the owner comparison made constant. The
//!   first draft had these in the compile bucket; measured, they build, so they are runtime claims. `owned` is a
//!   bool and `has_provenance`'s arm is a boolean conjunction, so `true` is a well-typed substitution in both.
//!   `uc06_reported_usage_is_the_published_capacity` asserts `has_provenance` on a foreign block (`!` on
//!   `foreign.ptr`) and the matrix's pointer-identity cell does the same through the grid, so a conjunction
//!   replaced by `true` fails an inequality the witness states. For the `size_of_alloc` field confusion the
//!   witness is `size_of_alloc_refuses_a_pointer_that_is_not_this_arena_s`, and it survives only if the
//!   directory's owner test is what refuses the foreign region; if it is not, that is the honest answer about what
//!   `size_of_alloc` guarantees and the fix is a witness, not a label.
//! * `size_of_alloc answers any region` - the surviving form of the same confusion: the guard, not the field.
//!   `size_of_alloc_refuses_a_pointer_that_is_not_this_arena_s` is the witness, and its `b`-side block assertion is
//!   the only input on this battery that reaches a region which resolves but is not ours (two arenas boot inside the
//!   one process-wide reservation, so `lookup` finds `a`'s block from `b`). `extent` re-tests identity through the
//!   window's and the direct's own back-link, so the edit is expected to die on the refusal assertion rather than
//!   leak an extent; if it survives everywhere, that is the honest answer about what `extent` guarantees, and the
//!   fix is a witness, not a label.
//! * `interior answers like a boundary` - `index` fed the page-aligned address instead of `p`. Four witnesses give
//!   a *measured* zero for an interior byte: `extent_matches_a_published_small_grant` (through `extent` itself),
//!   `resize_interior_pointer_is_refused_rather_than_freed`, the matrix's grid (`mid` is pinned
//!   `(0, false, false, true, 0)`), and the child's interior-offset line through the C entry. The edit compiles, so
//!   it rides the runtime buckets. Expected KILLED.
//! * `wrapper is not a forward` - the matrix pins `shared_size_of_alloc == size_of_alloc` per pointer kind and the
//!   unit battery pins the same on a live block, so answering 0 fails an equality, not an inequality.
//! * `present follows extent` / `valid answers present` - `true` substituted for a bool query builds (measured),
//!   so these are runtime claims, not compile kills. `uc06_reported_usage_is_the_published_capacity` is where
//!   they die: it pins `present` false for an interior byte, for a released block, and for a wild address, and
//!   `is_valid_block` to the same answer through `present`. A `true` fails each of those inequalities. The
//!   matrix's grid pins the pair per pointer kind, so the same claim is measured at both levels.
//! * `small-grant tier charge skipped` - the amount, not the slot:
//!   `new_small_credits_tier_bytes_by_the_whole_extent` pins slot 1 to 12,288 and every other slot to 0.
//! * `whole-grant tier charge uses slot one` - `whole_credits_tier_bytes_by_the_extent_not_the_size` pins slot 4 to
//!   20,480 and asserts every other slot, slot 0 *and* slot 1, stays 0, so a charge moved to slot 1 fails on that
//!   loop. `reserve_run` does not touch `tier_bytes`, so nothing else could have moved it.
//! * `footprint double-charged on a dedicated grant` -
//!   `dedicated_grants_a_region_of_its_own_and_accounts_the_rounded_length` pins `mapped_bytes` to exactly `c.len`
//!   (720,896 for a 700,000-byte request).
//! * `dedicated grant skipped the tier-4 slot` - the same test pins `tier_bytes[4]` to `c.len`, and `dedicated`
//!   touches no other counter, so a charge moved to slot 1 leaves slot 4 at 0. The scenario's dedicated cell
//!   (`huge == total_usage() - 61_440`, with `CLASS_LARGE` pinned to 0) is the level-0/1 witness.
//! * `footprint never released` - `drop_direct_unlinks_accounts_and_recycles` pins `mapped_bytes` back to the
//!   surviving grant's bytes and then to 0.
//! * `tier-4 slot never released` - the same test pins `tier_bytes[4]` to `a_bytes` after the first drop and to 0
//!   after the second. This is the case the earlier draft predicted would need a new witness and does not: the
//!   witness already exists, which is exactly why the anchor discipline matters - the draft's edit addressed
//!   `Self::account(tier4, t)`, a string that is not in the source, so it would have reported a survivor for an
//!   edit that never happened.
//! * `release subtracted the reservation` - `region::back` rounds `reservation` up to a 2 MiB sheet granule while
//!   `bytes` is the request, and the dedicated witnesses ask for 700,000 and 3,000,000 bytes: 720,896 against
//!   2,097,152. That is a visible difference, so this is *not* an equivalence and the first draft's `[equiv]` label
//!   on it was wrong; the same two accounting tests, which read `mapped_bytes` after the grant and after the drop,
//!   are expected to kill it.
//!
//! The note on `extent`'s direct `live` arm was wrong, and the tables contradict it: the arm was in the table
//! (`direct extent answers the mapping, not the grant`) while the note claimed it could not be reached with a
//! released direct, because retiring goes through `drop_direct`, which unpublishes the region from the flat table
//! `lookup` reads first. Measurement says otherwise: `release` on a direct *caches* it (`[arena-release-18]`) rather
//! than dropping it, so the mapping stays published, `lookup` still resolves the pointer, and the `live` arm is
//! reached. The sweep result was the symptom, not the claim - the edit SURVIVED all three core batteries - and the
//! cause was that no battery re-asked a pointer query after freeing a dedicated grant. The level-0 scenario and the
//! level-1 grid now both take a 3 MiB grant, free it, and ask all five queries (live 3,145,728 / freed 0, both
//! measured), which kills it. So the honest reading was a missing witness, which is what the fix was, rather than
//! an equivalence and rather than the unobservability the old note asserted.
//!
//! The facade edits:
//!
//! * `usable keeps the header` / `usable halves the offset` - the two shapes of "the payload is the extent less
//!   where it starts". Neither survives without an exact witness, which is why this row's evidence includes one:
//!   `heap_introspection_reports_the_payload_not_the_grant` (added to the facade's `mod tests`) pins `usable_size`
//!   to `extent - offset` for a block the caller placed on purpose inside its own grant, so the first edit (which
//!   answers the extent) and the second (which answers 4080 for a 4120-byte payload) each fail an equality rather
//!   than an inequality. The child's `memalign(65536, 65536)` line supplies the same shape through the exported
//!   symbol, where `usable >= size` cells cannot see it and `usable < extent` can.
//! * `usable answers a granule for a pointer it refuses` - the early refusal is what makes the function total, so
//!   the edit answers `TAG_SIZE` instead of `0` on the refusal arm. It builds (the function returns `usize`, and
//!   `TAG_SIZE` is a facade-local const), and it is killed by a stated equality rather than an inequality:
//!   `null_and_foreign_pointers_are_refused` asserts `usable_size(null) == 0` and `usable_size(stack) == 0`, and
//!   the freed-block cell asserts `usable_size(p) == 0`. The first draft's version of this edit returned
//!   `FIB_UNIT` where a grant was asked for; that does not compile for a scope reason, which would have booked a
//!   kill that says nothing about the refusal, so it was rewritten rather than relabelled.
//! * `ownership test skipped for the extent` - a decoded base is accepted whenever the arena has committed
//!   anything. `is_ours_refuses_wild_pointers_without_reading_them` is the witness that reaches a region whose tag
//!   word does not decode (its aligned probe); `null_and_foreign_pointers_are_refused`'s stack address does *not*
//!   reach `grant_extent` at all, because `tag_word` refuses it on the region lookup. So the runtime bucket here is
//!   the surface file, and the facade-lib filters alone are expected to survive this edit: the payload witness is
//!   written in the same style as `interior_pointers_are_not_blocks` (zero the payload, then ask), so a forged
//!   header reads 0 and is refused by `header_of`, and no test on either battery can forge a live extent. That is a
//!   measured attribution of which battery carries the edit, and it is the row's honest limit. The first draft
//!   labelled this one `[compile]`; measured, it builds.
//! * `owns answers for every pointer` - measured to build: `is_ours` returns `bool`, so `true` substitutes for the
//!   whole comparison cleanly. `is_ours_tracks_whether_the_block_is_still_live` asserts `!is_ours(...)` after the
//!   free and `ownership_queries_agree_across_a_free` pins the pair, so the edit dies in the surface battery.
//! * `static trim reclaims live blocks` - the entry releases everything the arena holds, including the blocks the
//!   test binary is still using, which `release_spare_keeps_what_is_live` in the global-allocator battery is the
//!   witness for. `heap_release_spare_leaves_live_blocks_alone` is the same shape on the static entry. Expected
//!   KILLED, most likely as a crash, which the engine counts as a runtime kill.
//!
//! The shim edits, visible only through the child (`interposed_symbols_serve_a_real_process`):
//!
//! * `ABI entry answers 0 for everything` - the child's `usable >= 48` line on a live 48-byte block is the first
//!   usable-size assertion in its body. KILLED.
//! * `ABI entry null guard answers a page` - the child never asked about null before this row, which is why the
//!   refusal section now pins `malloc_usable_size(null) == 0`: the facade's own null cell tests the Rust entry, not
//!   the exported symbol, so without that line this edit is unobservable through the ABI and the honest report is a
//!   survivor. With it, KILLED.
//! * `ABI trim reports the other convention` - `assert_eq!(malloc_trim(0), 1, "malloc_trim did not report the
//!   documented convention")`. KILLED.
//! * `trim body emptied` - the entry still returns 1, the port's spare list has no watermark, and no battery reads
//!   RSS; the entry's own doc says a caller that inspects RSS is measuring, not being promised. Nothing on either
//!   crate can see the difference, so it is labelled `[equiv]` on that basis, and
//!   `usage_labels_rest_on_what_the_source_says_sam` checks that wording is still on the entry the mutant edits.
//! * The C-signature edit is not in the table: the shim's exported `malloc_usable_size` has the signature the C
//!   header declares, and `Target::body` has no scope for a type, so a change to it is not something this round can
//!   express. Recorded as an out-of-scope note, not as a mutant.
//!
//! # Measured results, 2026-12-25
//!
//! All six rounds swept once each, `bad=0`, `skipped=0`, `restored=yes`, `masked=0` in every report, dev profile.
//! The reports are on file under `evidence-sam/` next to the battery, and `usage_union_closes_the_row_sam` reads
//! them back: per-round kills are `usage-core` 24/27, `usage-scenario` 19/27, `usage-matrix` 23/27, `usage-facade`
//! 6/7, `usage-route` 3/7, `usage-abi` 3/4. Over the union, **36 of the 38 distinct edits are killed by at least
//! one battery and the remaining two are measured equivalences** (`window lookup rounds the address down a page`,
//! `trim body emptied`), so the row has no unlabelled survivor. Per-round survivors are reachability, not gaps: a
//! level-0 scenario that never fills five class slots cannot kill a slot swap, and a same-process facade test
//! cannot see what only the preloaded child asserts. Two predictions need correcting against what was measured:
//!
//! * `report answers the buffer` was predicted KILLED outright. It survived `usage-core` - the unit battery reads
//!   the footprint before any allocation, where `free_pages * FIB_UNIT` equals `mapped_bytes` by construction -
//!   and died in `usage-scenario` and `usage-matrix`, where the two numbers have separated (61,440 against
//!   57,344). Left unlabelled: `[equiv]` would claim no battery can tell the forms apart, which the scenario and
//!   the matrix both disprove.
//! * `direct extent answers the mapping, not the grant` survived `usage-core` until the freed-direct witnesses
//!   were added; the scenario and matrix now kill it, as described above. `static trim reclaims live blocks` is
//!   the mirror case: survived `usage-facade`, killed by the route's live-process witness.
//!
//! The facade/route pair and the core trio each re-see the same edits through different oracles, which is what
//! makes the union meaningful rather than a bigger number: `usage-route` kills the trim edit no facade test
//! reaches, and `usage-core` kills `class report answers every request` and the two release-side accounting edits,
//! which no scenario or matrix cell measures. That is the row's B column filled at the altitude the promise lives.

use crate::mutate::{Classify, FileSpec, Mutant, Round, Target};

/// The core arena: the const-query block, `extent`, the counter writers, and the release site.
pub const CORE: FileSpec = FileSpec {
    key: "core",
    path: "fibmalloc-core/src/arena.rs",
};

/// The facade, where the usable-pointer arithmetic lives.
pub const FACADE: FileSpec = FileSpec {
    key: "facade",
    path: "fibmalloc/src/lib.rs",
};

/// The shim, where the C entry-point conventions live.
pub const ABI: FileSpec = FileSpec {
    key: "abi",
    path: "fibmalloc-abi/src/lib.rs",
};

/// The core scopes. Every signature is unique file-wide against the current source, which the dry tier re-reads,
/// so a drifted name fails there instead of reporting a clean round.
pub const USAGE_CORE_TARGETS: &[Target] = &[
    Target::body("total_usage", 0, "pub fn total_usage(&self) -> usize {"),
    Target::body(
        "tuoc",
        0,
        "pub fn total_usage_of_class(&self, sz: usize) -> usize {",
    ),
    Target::body("avail", 0, "pub fn available_buffer(&self) -> usize {"),
    Target::body(
        "soa",
        0,
        "pub fn size_of_alloc(&self, p: *const u8) -> usize {",
    ),
    Target::body(
        "ext",
        0,
        "pub unsafe fn extent(region: *const Region, p: *const u8) -> usize {",
    ),
    Target::body(
        "shared",
        0,
        "pub fn shared_size_of_alloc(&self, p: *const u8) -> usize {",
    ),
    Target::body(
        "run_at",
        0,
        "pub fn run_at_shared(w: &Window, p: *const u8) -> Option<&Run> {",
    ),
    Target::body(
        "present",
        0,
        "pub fn present(&self, p: *const u8) -> bool {",
    ),
    Target::body(
        "isvalid",
        0,
        "pub fn is_valid_block(&self, p: *const u8) -> bool {",
    ),
    Target::body(
        "prov",
        0,
        "pub fn has_provenance(&self, p: *const u8) -> bool {",
    ),
    Target::body(
        "dedicated",
        0,
        "pub fn dedicated(&mut self, size: usize) -> Chunk {",
    ),
    Target::body(
        "drop_direct",
        0,
        "pub fn drop_direct(&mut self, mut d: NonNull<Direct>) {",
    ),
    Target::body(
        "new_small",
        0,
        "pub fn new_small(&mut self, cls: u8) -> Option<NonNull<Run>> {",
    ),
    Target::body(
        "whole",
        0,
        "pub fn whole(&mut self, rank: u8, size: usize) -> Chunk {",
    ),
];

/// The facade scopes: the usable-pointer arithmetic and the static trim entry.
pub const USAGE_FACADE_TARGETS: &[Target] = &[
    Target::body(
        "usable",
        0,
        "pub fn usable_size(state: &ArenaState, p: *const u8) -> usize {",
    ),
    Target::body(
        "grant_extent",
        0,
        "fn grant_extent(state: &ArenaState, p: *const u8) -> Option<(*mut u8, usize)> {",
    ),
    Target::body(
        "isours",
        0,
        "pub fn is_ours(state: &ArenaState, p: *const u8) -> bool {",
    ),
    Target::body(
        "heapusable",
        0,
        "    pub fn usable_size(&self, ptr: *const u8) -> usize {",
    ),
    Target::body("spare", 0, "pub fn release_spare() {"),
];

/// The two shim entry points whose return conventions the C contract pins. File 0, because [`USAGE_ABI`] is the
/// only round that carries them and its only file is the shim.
pub const USAGE_ABI_TARGETS: &[Target] = &[
    Target::body(
        "cusable",
        0,
        "pub unsafe extern \"C\" fn malloc_usable_size(p: *const c_void) -> usize {",
    ),
    Target::body(
        "ctrim",
        0,
        "pub unsafe extern \"C\" fn malloc_trim(_pad: usize) -> c_int {",
    ),
];

/// The twenty-seven core edits: the footprint, the class table, the buffer, the pointer-query arms, the counter
/// writers, and the release side.
pub const USAGE_CORE_MUTANTS: &[Mutant] = &[
    // ---------------------------------------------------------------- the footprint
    Mutant::new(
        "report returns pages, not bytes",
        "total_usage",
        "self.mapped_bytes.load(Ordering::Acquire)",
        "self.mapped_bytes.load(Ordering::Acquire) / FIB_UNIT",
    ),
    Mutant::new(
        "report answers the buffer",
        "total_usage",
        "self.mapped_bytes.load(Ordering::Acquire)",
        "self.available_buffer()",
    ),
    // ---------------------------------------------------------------- the class table
    Mutant::new(
        "class table swaps two slots",
        "tuoc",
        "[CLASS_PRECISE, CLASS_SMALL, CLASS_MEDIUM, CLASS_LARGE, CLASS_HUGE];",
        "[CLASS_PRECISE, CLASS_SMALL, CLASS_LARGE, CLASS_MEDIUM, CLASS_HUGE];",
    ),
    Mutant::new(
        "class report answers every request",
        "tuoc",
        ".position(|&c| c == sz)",
        ".position(|&c| c == sz || sz == 0)",
    ),
    Mutant::new(
        "class report ignores position and reads tier zero",
        "tuoc",
        ".map(|i| self.tier_bytes[i].load(Ordering::Acquire))",
        ".map(|_| self.tier_bytes[0].load(Ordering::Acquire))",
    ),
    Mutant::new(
        "class report returns the footprint for a listed class",
        "tuoc",
        ".map(|i| self.tier_bytes[i].load(Ordering::Acquire))",
        ".map(|_| self.mapped_bytes.load(Ordering::Acquire))",
    ),
    Mutant::new(
        "class report answers zero for every class",
        "tuoc",
        ".map(|i| self.tier_bytes[i].load(Ordering::Acquire))",
        ".map(|_i| 0)",
    ),
    Mutant::new(
        "class report clears the slot it named",
        "tuoc",
        ".map(|i| self.tier_bytes[i].load(Ordering::Acquire))",
        ".map(|i| {\n            let v = self.tier_bytes[i].load(Ordering::Acquire);\n            self.tier_bytes[i].store(0, Ordering::Release);\n            v\n        })",
    ),
    // ---------------------------------------------------------------- the buffer
    Mutant::new(
        "buffer answers in pages, not bytes",
        "avail",
        "self.free_pages.load(Ordering::Acquire) * FIB_UNIT",
        "self.free_pages.load(Ordering::Acquire)",
    ),
    Mutant::new(
        "buffer answers the footprint",
        "avail",
        "self.free_pages.load(Ordering::Acquire) * FIB_UNIT",
        "self.total_usage()",
    ),
    // ---------------------------------------------------------------- the pointer queries
    Mutant::new(
        "every pointer reads as ours",
        "soa",
        "let owned = unsafe { &*region }.owner == self.const_owner();",
        "let owned = true;",
    ),
    Mutant::new(
        "size_of_alloc answers any region",
        "soa",
        "if owned { unsafe { Self::extent(region, p) } } else { 0 }",
        "if true { unsafe { Self::extent(region, p) } } else { 0 }",
    ),
    Mutant::new(
        "interior answers like a boundary",
        "ext",
        "usize::try_from(r.index(p)) else {",
        "usize::try_from(r.index(p.wrapping_sub(p as usize % FIB_UNIT))) else {",
    ),
    Mutant::new(
        "window lookup rounds the address down a page",
        "run_at",
        "let page = (p as usize).wrapping_sub(w.region.base as usize) / FIB_UNIT;",
        "let page = ((p as usize) & !(FIB_UNIT - 1)).wrapping_sub(w.region.base as usize) / FIB_UNIT;",
    )
    // `.equiv()`, measured, not assumed. `FIB_UNIT == PAGE_SIZE` (`config.rs`: `pub const FIB_UNIT: usize =
    // PAGE_SIZE;`) and every region base is granule-aligned (`region.rs` rounds up to `SHEET_ALIGN`, which is a
    // whole multiple of `FIB_UNIT`), so `base ≡ 0 (mod FIB_UNIT)`. Then the offset `a = p - base` satisfies
    // `a mod FIB_UNIT == p mod FIB_UNIT`, and rounding `p` down by exactly `p mod FIB_UNIT` subtracts a whole
    // number of units from `a`, which floor division by `FIB_UNIT` cannot see. The two forms are the same
    // function on every input, including a `p` below `base` (the wrapping case), and the sweep confirms it:
    // SURVIVED in all three core batteries. `usage_labels_rest_on_what_the_source_says_sam` pins the two
    // premises so the claim fails loudly if the profile ever changes under it.
    .equiv(),
    Mutant::new(
        "direct extent answers the mapping, not the grant",
        "ext",
        "            if d.region.base.cast_const() == p && d.live.load(Ordering::Acquire) {",
        "            if d.region.base.cast_const() == p {",
    ),
    Mutant::new(
        "extent answers for an unclaimed slot",
        "ext",
        "            if r.has(slot) {",
        "            if true {",
    ),
    Mutant::new(
        "wrapper is not a forward",
        "shared",
        "self.size_of_alloc(p)",
        "0",
    ),
    Mutant::new(
        "present follows extent",
        "present",
        "self.size_of_alloc(p) != 0",
        "true",
    ),
    Mutant::new(
        "valid answers present",
        "isvalid",
        "self.present(p)",
        "true",
    ),
    Mutant::new(
        "provenance skips the owner test",
        "prov",
        "&& unsafe { &*region }.owner == self.const_owner()",
        "&& true",
    ),
    // ---------------------------------------------------------------- the counter writers
    Mutant::new(
        "small-grant tier charge skipped",
        "new_small",
        "Self::account(&self.tier_bytes[tier], charged.saturating_add(bytes));",
        "Self::account(&self.tier_bytes[tier], charged);",
    ),
    Mutant::new(
        "whole-grant tier charge uses slot one",
        "whole",
        "Self::account(&self.tier_bytes[tier], charged.saturating_add(bytes));",
        "Self::account(&self.tier_bytes[1], charged.saturating_add(bytes));",
    ),
    Mutant::new(
        "footprint double-charged on a dedicated grant",
        "dedicated",
        "Self::account(&self.mapped_bytes, mapped.saturating_add(bytes));",
        "Self::account(&self.mapped_bytes, mapped.saturating_add(bytes).saturating_add(bytes));",
    ),
    Mutant::new(
        "dedicated grant skipped the tier-4 slot",
        "dedicated",
        "if let Some(tier4) = self.tier_bytes.get_mut(4) {",
        "if let Some(tier4) = self.tier_bytes.get_mut(1) {",
    ),
    // ---------------------------------------------------------------- the release side
    Mutant::new(
        "footprint never released",
        "drop_direct",
        "Self::account(&self.mapped_bytes, mapped.saturating_sub(bytes));",
        "Self::account(&self.mapped_bytes, mapped);",
    ),
    Mutant::new(
        "tier-4 slot never released",
        "drop_direct",
        "Self::account(tier4, t.saturating_sub(bytes));",
        "Self::account(tier4, t);",
    ),
    Mutant::new(
        "release subtracted the reservation",
        "drop_direct",
        "let bytes = dr.region.bytes;",
        "let bytes = dr.region.reservation;",
    ),
];

/// The seven facade edits.
pub const USAGE_FACADE_MUTANTS: &[Mutant] = &[
    Mutant::new(
        "usable keeps the header",
        "usable",
        "Some(offset) => extent - offset,",
        "Some(_offset) => extent,",
    ),
    Mutant::new(
        "usable halves the offset",
        "usable",
        "Some(offset) => extent - offset,",
        "Some(offset) => extent - offset / 2,",
    ),
    Mutant::new(
        "usable answers a granule for a pointer it refuses",
        "usable",
        "    let Some((base, extent)) = grant_extent(state, p) else {\n        return 0;",
        "    let Some((base, extent)) = grant_extent(state, p) else {\n        return TAG_SIZE;",
    ),
    Mutant::new(
        "heap accessor answers the grant, not the payload",
        "heapusable",
        "        usable_size(&self.arena.state, ptr)",
        "        self.size_of_alloc(ptr)",
    ),
    Mutant::new(
        "ownership test skipped for the extent",
        "grant_extent",
        "let extent = state.size_of_alloc(base as *const u8);",
        "let extent = state.total_usage();",
    ),
    Mutant::new(
        "owns answers for every pointer",
        "isours",
        "usable_size(state, p) != 0",
        "true",
    ),
    Mutant::new(
        "static trim reclaims live blocks",
        "spare",
        "Self::with_arena(|arena| arena.release_spare());",
        "Self::with_arena(|arena| arena.teardown());",
    ),
];

/// The four shim edits. The last is the measured equivalence described above.
pub const USAGE_ABI_MUTANTS: &[Mutant] = &[
    Mutant::new(
        "ABI entry answers 0 for everything",
        "cusable",
        "    Allocator::usable_size(p.cast::<u8>())",
        "    0",
    ),
    Mutant::new(
        "ABI entry null guard answers a page",
        "cusable",
        "    if p.is_null() {\n        return 0;",
        "    if p.is_null() {\n        return 4096;",
    ),
    Mutant::new(
        "ABI trim reports the other convention",
        "ctrim",
        "    Allocator::release_spare();\n    1",
        "    Allocator::release_spare();\n    0",
    ),
    Mutant::new(
        "trim body emptied",
        "ctrim",
        "    Allocator::release_spare();\n    1",
        "    1",
    )
    .equiv(),
];

/// The core edits, judged by the arena unit tests. The `extent` fixture cell and the two resize cells are in this
/// battery because they are the witnesses that give the pointer queries an interior byte, a foreign block, and a
/// released one; the counter and class cells are the ones that read the same quantities back after a grant.
pub static USAGE_CORE: Round = Round {
    name: "usage-core",
    files: &[CORE],
    targets: USAGE_CORE_TARGETS,
    filters: &[
        "size_of_alloc_reports_the_grant_this_arena_made",
        "size_of_alloc_refuses_a_pointer_that_is_not_this_arena_s",
        "the_const_queries_read_a_null_and_an_unmapped_pointer_as_not_ours",
        "extent_matches_a_published_small_grant",
        "total_usage_reads_the_mapped_bytes_of_this_arena",
        "available_buffer_is_free_pages_scaled_to_bytes",
        "total_usage_of_class_matches_the_position_in_upstream_s_table",
        "new_small_credits_tier_bytes_by_the_whole_extent",
        "whole_credits_tier_bytes_by_the_extent_not_the_size",
        "dedicated_grants_a_region_of_its_own_and_accounts_the_rounded_length",
        "drop_direct_unlinks_accounts_and_recycles",
        "resize_interior_pointer_is_refused_rather_than_freed",
        "resize_foreign_pointer_is_refused_and_its_owner_is_untouched",
    ],
    classify: Classify::WithCompile,
    neuter: None,
    mutants: USAGE_CORE_MUTANTS,
};

/// The same core edits, judged by the level-0 scenario rather than the unit tests. Separate rounds and separate
/// runners, so a claim that the scenario covers the queries is measured and not assumed: cargo stops at the first
/// failing target, which is the trap `zeroed_scenario_filters_reach_the_integration_target_sam` records.
pub static USAGE_SCENARIO: Round = Round {
    name: "usage-scenario",
    files: &[CORE],
    targets: USAGE_CORE_TARGETS,
    filters: &["uc06_reported_usage_is_the_published_capacity"],
    classify: Classify::WithCompile,
    neuter: None,
    mutants: USAGE_CORE_MUTANTS,
};

/// The same core edits again, judged by the level-1 breadth matrix.
pub static USAGE_MATRIX: Round = Round {
    name: "usage-matrix",
    files: &[CORE],
    targets: USAGE_CORE_TARGETS,
    filters: &[
        "uc06_footprint_equals_published_capacity_across_a_ladder",
        "uc06_class_slots_follow_the_positional_table_not_the_tier",
        "uc06_pointer_queries_separate_every_answer_a_caller_can_ask",
        "uc06_available_buffer_is_separately_scaled_and_bounded",
        "uc06_the_whole_grid_is_side_effect_free",
    ],
    classify: Classify::WithCompile,
    neuter: None,
    mutants: USAGE_CORE_MUTANTS,
};

/// The facade edits, judged by both facade batteries: the inline `mod tests` (which holds the new payload-vs-grant
/// witness, the interior cell, and the refusal cell) and `facade_surface_sam`, the only battery that calls
/// `fibmalloc::is_ours`.
pub static USAGE_FACADE: Round = Round {
    name: "usage-facade",
    files: &[FACADE],
    targets: USAGE_FACADE_TARGETS,
    filters: &[
        "heap_introspection_reports_the_payload_not_the_grant",
        "payload_and_extent_are_different_numbers",
        "usage_queries_do_not_consume_the_ledger",
        "interior_pointers_are_not_blocks",
        "null_and_foreign_pointers_are_refused",
        "owns_tracks_the_lifetime_of_a_block",
        "heap_release_spare_leaves_live_blocks_alone",
        "is_ours_tracks_whether_the_block_is_still_live",
        "is_ours_refuses_wild_pointers_without_reading_them",
        "ownership_queries_agree_across_a_free",
    ],
    classify: Classify::WithCompile,
    neuter: None,
    mutants: USAGE_FACADE_MUTANTS,
};

/// The facade edits, judged through the C entry points in a real preloaded child and through the process-wide
/// allocator. The child's `memalign` and `posix_memalign` cells are the ones that see a payload reported as a whole
/// extent, and `release_spare_keeps_what_is_live` is the live-process witness for the static trim entry, so both
/// files are in this battery.
pub static USAGE_ROUTE: Round = Round {
    name: "usage-route",
    files: &[FACADE],
    targets: USAGE_FACADE_TARGETS,
    filters: &[
        "interposed_symbols_serve_a_real_process",
        "release_spare_keeps_what_is_live",
        "queries_on_std_owned_memory_are_consistent",
    ],
    classify: Classify::WithCompile,
    neuter: None,
    mutants: USAGE_FACADE_MUTANTS,
};

/// The shim entry-point contracts, judged by the same child. The only route at all, for the reason in the header.
pub static USAGE_ABI: Round = Round {
    name: "usage-abi",
    files: &[ABI],
    targets: USAGE_ABI_TARGETS,
    filters: &["interposed_symbols_serve_a_real_process"],
    classify: Classify::WithCompile,
    neuter: None,
    mutants: USAGE_ABI_MUTANTS,
};

/// The hand-authored row 7 rounds, kept apart from the generated catalogue on purpose.
pub fn all() -> Vec<&'static Round> {
    vec![
        &USAGE_CORE,
        &USAGE_SCENARIO,
        &USAGE_MATRIX,
        &USAGE_FACADE,
        &USAGE_ROUTE,
        &USAGE_ABI,
    ]
}

/// Sweeps, not distinct edits, for the same reason `mutate_rounds_align::TOTAL` counts that way: the overlap *is*
/// the measurement. The twenty-seven core edits ride three batteries (unit, scenario, matrix), the seven facade
/// edits ride two (the facade batteries, and the child route), and the four shim edits ride one (their own round,
/// through the child). Distinct edits: thirty-eight. Pinned in the battery so the overlap stays stated rather than
/// silent.
pub const TOTAL: usize =
    USAGE_CORE_MUTANTS.len() * 3 + USAGE_FACADE_MUTANTS.len() * 2 + USAGE_ABI_MUTANTS.len();
