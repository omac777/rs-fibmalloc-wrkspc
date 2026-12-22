//! U11 candidate: the FREE round. Hand-authored, and deliberately **not** registered in
//! `mutate_rounds::all()`, for the same reasons as `mutate_rounds_resize.rs` and `mutate_rounds_alloc.rs`:
//! the generated catalogue is a build artefact (`scripts/gen-mutate-rounds-sam.py`), pinned at one row per
//! retired harness by `gate_catalogue_covers_every_retired_round_sam`, so a hand-authored round joins it only
//! if the parity gate is rewritten, and the parity gate's job is to stay a check on the port and nothing else.
//!
//! # Why this round, and what gap it closes
//!
//! The README's row 2 (`free`) said "no mutation sweep". For the *central dispatch* that is exactly right and
//! for a structural reason worth recording: `ArenaState::release` (`arena.rs:5167`-`:5521`) is the function
//! every free path funnels through, and until the `fn_span` widening it could not be scoped at all. Its
//! signature is **wrapped** - `pub fn release(` on 5167, five parameters, `) -> bool {` on 5173 - and the
//! old `fn_span` required the opening brace on the signature line. `parse_fn_sig` is written to reject a
//! prototype (`fn foo(&self);`) precisely so prose and declaration-only lines cannot invent a scope, which is
//! the right behaviour but had the side effect of making the free dispatch unreachable for a `Body` target.
//!
//! The generated catalogue touches the free-adjacent helpers but never the dispatch arms. Measured by
//! grepping the signature strings against `mutate_rounds.rs`, not by assuming a substring match implies a
//! scope: `pub fn pop(`, `pub fn ts_pop(`, `pub fn release(`, `pub fn release_run(`, `fn hot_pop(` each have
//! zero `Body`/`Chain` targets. `fn release_run_for(`, `pub fn can_reclaim`, `pub fn park` and `run_at` *are*
//! covered, in other rounds; that is why row 2 was scored half rather than zero.
//!
//! # Scope decision: release, not the wrappers
//!
//! `pop` and `ts_pop` (`arena.rs:6960`, `:7009`) are three lines each: an owner scope, a null short-circuit,
//! and the call into `release`. `release_run` and `hot_pop` are similarly thin. A round that only swept the
//! wrappers would report coverage of `free` while leaving every branch that actually decides where a returned
//! block goes (vacant set, park list, quarantine, direct cache, release-to-tree) unswept. That is the kind of
//! claim the RESIZE lane learned to refuse. So this round edits the dispatch itself, and takes the two
//! wrappers only for the one decision that lives in them: the documented null-polarity deviation, which is
//! *not* reachable from `release` at all because both short-circuit before the call.
//!
//! # Battery
//!
//! The runner is `--lib` (see `Runner::default`), so the oracles are unit tests.
//! `release_` now selects 47 tests and `pop_` (a substring, so it also matches every `ts_pop_` case) 58 in
//! total; libtest ORs the filters, so the union is the battery. One correction to a prior note here: an earlier
//! draft claimed the free path had *no* integration-level coverage, and a revision of it then called
//! `tests/uc_slice_test.rs` a *level-1* matrix. Both framings were imprecise. Measured: `uc_slice_test.rs`
//! (commit `4a3306c`) describes itself as "thin and tall", one scenario per capability, and is the **level-0**
//! case; it carries 13 `pop`/`ts_pop` assertions across 8 UC tests (double-free, foreign-free, null polarity,
//! churn), which is real coverage but not a level-1 drill-down. There is no free-specific level-1 matrix file
//! (unlike allocate's `uc01_sizes_test.rs` and resize's `uc02_realloc_test.rs`), so the README's "no level-1
//! matrix" claim stands and row 2 clears breadth on the sweep plus unit tests instead, the basis row 4 used.
//!
//! # Design rules (inherited from RESIZE and ALLOC)
//!
//! Every mutant is behavioural. An unlabelled survivor is a GAP that names a missing input. An equivalence is
//! claimed only where it is provable from the source, never from "it survived a first run": RESIZE labelled two
//! survivors `equiv` on "no input can kill this" arguments and both had killing inputs.
//!
//! Four survivors of the first live sweep turned out to be provable equivalences. Each rests on a structural
//! fact about the source, not on an input-space argument:
//!
//! 1. `scrub value dropped` - dead binding. `_scrub` is assigned at `arena.rs:5265` and never read anywhere in
//!    the file (`rg -n '_scrub' arena.rs` returns that single line). A dead binding's value is unobservable.
//! 2. `size source flipped` - both arms are the same expression. `Lengths::get` returns its `capacity` argument
//!    unconditionally (`runs.rs:221`, the `__default_redzone == false` erasure), so `r.lengths.get(slot,
//!    r.capacity as usize)` *is* `r.capacity as usize`. Flipping the `cls` test swaps two textually equal
//!    values. The only later reader of `size`, the `128 << 20` cap at `:5303`, is inside the `if direct` arm and
//!    so is unreachable on the window path where `size` is set here.
//! 3. `ts_pop null guard dropped` - the dropped guard routes `ts_pop(null)` into `release(null)`, which returns
//!    `false` at `:5182` (`lookup(null)` yields null) and writes no `ArenaState` field before doing so, which is
//!    exactly what the guard's `return false` did. The sibling `pop null guard dropped` was *killed* for the
//!    mirror reason: `pop`'s guard returns `true`, so dropping it flips `true` to `release(null)`'s `false` in
//!    the observable return value. The asymmetry is in the two guards' constants (`:1095` true, `:1115` false),
//!    not in an input. The sole divergence the flip leaves is the process-global `VA_BASE` mmap that `release`'
//!    lookup performs, which is idempotent, already forced by any prior allocation, and not an `ArenaState`
//!    observable; no test can attribute it to this call without assuming a cold process no allocation battery
//!    can hold.
//! 4. `huge tombstone dropped` - dominated clause. `quarantine = retire || (tier == 3 && TOMBSTONE_LARGE) ||
//!    (tier == 4 && TOMBSTONE_HUGE)`. Dropping the tier-3 conjunct only matters for an input with `tier == 3`
//!    and `!retire`; but such an input (`!retire`, `!frozen`, `PER_CLASS_FREE_CACHE` true, `!LAUNDER` true,
//!    `tier <= 3`) is taken by the `:807` park branch before `:815` is ever evaluated, and a *frozen* one is
//!    nullified by the `&& !frozen` action gate at `:814`. Every path where the dropped conjunct could differ
//!    is blocked by a runtime conjunction the source fixes for this profile.
//!
//! The other compile-false-looking arms stay unlabelled on purpose (`if PERSISTENT_MODE` at `:5286`/`:5460`).
//! `PERSISTENT_MODE` is `false` (`config.rs:265`), so a flipped guard there is constant-folded, but whether any
//! survivor is an equivalence still runs through what the surrounding runtime conjunctions allow, which is the
//! claim shape that was wrong twice before. Those are decided by the sweep. The `if PERSISTENT_MODE` pair at
//! `:5286`/`:5460` were killed (they gate early-returns on live paths), which is the honest outcome the sweep
//! records rather than this note. Here is what the first sweep measured, re-run after the relabels and the gap
//! tests:
//!
//! Predictions read off the code before the sweep ran (the sweep is what records the verdict):
//!
//! - `owner guard dropped` - a region with no owner (`release_refuses_a_region_with_no_owner`) or another
//!   arena's owner (`release_refuses_a_region_owned_by_another_arena`) would be accepted. Expected KILLED.
//! - `direct liveness dropped` - `release_on_a_direct_grant_caches_it_and_refuses_a_second_free` frees twice;
//!   the second free must be refused by the `live` test. Expected KILLED.
//! - `run_at refusal panics` - an interior pointer must not reach the slot arithmetic;
//!   `release_refuses_an_interior_pointer_into_a_direct` is the nearest witness, but it takes the direct arm,
//!   so this one is a live question for the sweep rather than a settled prediction.
//! - `slot liveness dropped` - `has(i)` is the liveness byte; dropping it is the double-free-of-a-run path.
//! - `size source flipped` - the whole-run branch replaced by the classed branch reads
//!   `r.lengths.get(slot, r.capacity)`, which returns `capacity` unconditionally in the erased form
//!   (`runs.rs:221`), so *this* pair may collapse to an equivalence on inspection. Left unlabelled: the two
//!   branches are equal for the `cls == 0` runs that take the else arm, but a classed run that reaches the
//!   mutated arm reads a recorded length, and whether any test exercises that is a question about inputs.
//! - `hot hint kept` - `release_of_a_whole_grant_parks_the_run_and_invalidates_the_hot_slot` pins the clear.
//! - `scrub value dropped` - dead binding, labelled equivalent, see above.
//! - `retire arm dropped` / `frozen drop dropped` / `bin guard dropped` - the direct-cache arms, each with a
//!   dedicated test name in the battery.
//! - `temporal key always class` - `release_clears_the_temporal_memo_only_for_the_pointer_it_records` keys an
//!   unclassed run's memo in the rank band; forcing `cls` moves the lookup for those runs.
//! - `vacant overlap released` - `release_releases_a_classed_run_that_duplicates_its_class_vacant_entry` and
//!   `release_makes_an_idle_classed_run_the_vacant_entry_for_its_class` test opposite sides of the `v != rp`
//!   conjunct, so dropping it should be caught by whichever side is currently satisfied.
//! - `park limit off by one` / `park refusal released` / `huge tombstone dropped` - the whole-grant arms.
//! - `pop null is failure` / `ts_pop null is success` / `pop retire flag flipped` / `ts_pop retire flag flipped`
//!   - the wrappers. `pop_and_ts_pop_disagree_on_null_in_the_upstream_direction` asserts both polarities *and*
//!   that neither boots the arena; `ts_pop_retires_an_owned_grant_and_rejects_a_foreign_pointer` covers the
//!   retire flag. The retire-flag pair is the `:807`-vs-`:815` fork, which decides park-or-quarantine.
//!
//! # Measured outcome
//!
//! First live sweep (`killed=24, survived=11, bad=0`): the eleven survivors were `scrub value dropped`,
//! `size source flipped`, `ts_pop null guard dropped`, `huge tombstone dropped` (all four proved
//! equivalences, labelled with the source arguments above), and seven real gaps: `slot index sign dropped`,
//! `retire arm ignores frozen`, `cap bound dropped`, `temporal key always class`, `quarantine frozen gate
//! dropped`, `pop retire flag flipped`, `ts_pop retire flag flipped`. Each gap now has a dedicated killing
//! test in `arena_test.rs` (seven tests, named in the doc comment above each): interior-offset refusal,
//! frozen-retiring-direct drop, over-128-MiB direct drop, unclassed
//! temporal memo keyed by rank, frozen retiring whole grant kept out of quarantine, and the mirrored
//! park-versus-quarantine witnesses for the two wrapper retire flags. Re-sweep after the relabels and the
//! gap tests: **killed=31, survived=4, bad=0, skipped=0, restored=yes** over a 58-test battery, and the four
//! survivors are exactly the four labelled equivalences (`scrub value dropped`, `size source flipped`,
//! `ts_pop null guard dropped`, `huge tombstone dropped`), no unlabelled survivor. Each gap kill was witnessed
//! by its dedicated test and no other: interior offset -> `release_refuses_an_interior_offset_within_a_classed_run`
//! (KILLED-RUNTIME, the mutant reaches `live[usize::MAX]` and aborts on the array bounds check), frozen retiring direct ->
//! `release_drops_a_frozen_retiring_direct_rather_than_parking_it`, over-cap direct ->
//! `release_drops_an_over_cap_direct_instead_of_caching_it`, temporal key ->
//! `release_clears_an_unclassed_temporal_memo_by_its_rank_key`, quarantine gate ->
//! `release_does_not_quarantine_a_frozen_retiring_whole_grant`, and the wrapper flags ->
//! `pop_parks_a_whole_grant_rather_than_quarantining_it` / `ts_pop_quarantines_a_whole_grant_rather_than_parking_it`.
//! The re-sweep was the last gate; see STATE 11.15.
//!
//! # The same sweep under release
//!
//! Both recorded numbers above were measured in the default `test` profile, and the table had just been written
//! when `FIBMALLOC_MUTATE_PROFILE=release` became available, so the whole round was re-run through it. Result:
//! **`killed=31, survived=4, bad=0, skipped=0, restored=yes`**, `equivalences asserted: 4`, baseline 58 ok,
//! identical to the table above **mutant for mutant across all 35 rows** (verified by parsing both logs and
//! comparing status per name, not by eyeballing the totals), and `arena.rs` restored byte-for-byte against a
//! saved md5.
//!
//! That run falsified the one annotation in this file that leaned on profile behaviour. An earlier draft said the
//! interior-offset kill was a *dev-profile OOB panic*. It is not, and the reason is worth keeping: `has` reads
//! `self.live[slot]` where `live` is `[AtomicU8; RUN_SLOTS]` (`runs.rs:301`), and a Rust array bounds check is
//! **not** a `debug_assert!`. It is emitted in every profile unless `-C bounds-checks=off` is passed, which this
//! tree does nowhere. Confirmed directly rather than from the language rule: the release test artifact carries
//! the `index out of bounds` panic strings, and the release sweep names
//! `release_refuses_an_interior_offset_within_a_classed_run` as the killing test instead of reporting an
//! aborted process. Dropping `i < 0 ||` therefore turns -1 into `usize::MAX` and aborts in both profiles.
//!
//! Two rows differ in *evidence*, not verdict, and the cause is now pinned inside the harness itself. For
//! `owner guard always refuses` and `persistent early return`, the dev row claims one more failing test than it
//! lists names for (30 claimed / 29 listed, 9 claimed / 8 listed) while the release row's claim matches its list
//! exactly (29/29, 8/8). Neither reader was wrong about its own input: the count comes from summing `test result:`
//! summaries, the names come from per-test lines, and the per-test reader was anchored on
//! `^test NAME ... FAILED`. libtest puts an annotation between the name and the dots for a `#[should_panic]` test,
//! so it prints `test NAME - should panic ... FAILED` and the anchor skipped it. Reproduced by hand: the library
//! board was taken, each mutant's exact one-byte change applied to the real `arena.rs`, and the same dev battery
//! run: the summary said `30 failed`, the old pattern found 29, and the line it dropped was
//! `release_refuses_a_cache_bin_outside_the_array - should panic ... FAILED`. `arena.rs` was then restored and
//! md5-confirmed at `20312f1539cb925456081d5e426caa45`. The capture is tracked, at
//! `tests/data/mutate-ownerguard-dev-sam.log` and `tests/data/mutate-persistent-dev-sam.log`, and
//! `captured_dev_logs_now_name_every_test_they_count_sam` reads them, so the 29-versus-30 split stays checkable
//! after scratch is wiped. The test it dropped carries
//! `#[cfg_attr(debug_assertions, should_panic)]`, so it passes under release and the annotated FAILED line never
//! appears there, which is exactly why dev disagreed with itself and release agreed. Fixed in `failed_line_re`
//! by tolerating the annotation slot, with a gate test; the recorded verdicts were never at risk, because both
//! sweeps ran against a clean baseline (`baseline: SURVIVED (tests ran, 58 ok)`, zero pre-existing failures) and
//! masking is inert on an empty baseline, so no row could have been graded MASKED at all. What the
//! bug did was hide a killing test from the detail string, and in any future run with a pre-existing failure it
//! would have under-credited a verdict: `Masked` is printed and tallied, so the row is visible, but `is_kill`
//! does not count it, so a mutant caught only by an annotated test would read BASELINE where the honest answer
//! is KILLED. Harness bug, not a finding about the allocator: the mutant was
//! killed either way, and the list of tests that caught it is the same in both profiles.
//!
//! The four `[equiv]` labels also hold under release: all four survive there too, so none of them was a
//! dev-only survival. They are equivalences by construction (the source arguments are in the notes above each
//! mutant), which is the stronger claim, and the release run is consistent with it. See STATE 11.17.

use super::mutate::{Classify, FileSpec, Mutant, Round, Target};

/// The one file this round edits, using the same key the generated rounds use.
const ARENA: FileSpec = FileSpec {
    key: "arena",
    path: "fibmalloc-core/src/arena.rs",
};

/// Scoped by signature. `release`'s signature is wrapped, so its string stops before the parameters and the
/// brace lands on a later line than the `fn`: that is the shape the `fn_span` widening exists for, and the
/// round's first static test is what pins that it resolves. `pop` and `ts_pop` are single-line.
const FREE_TARGETS: &[Target] = &[
    Target::body("release", 0, "pub fn release("),
    Target::body(
        "pop",
        0,
        "pub fn pop(&mut self, p: *mut u8, claimed: usize) -> bool {",
    ),
    Target::body(
        "ts_pop",
        0,
        "pub fn ts_pop(&mut self, p: *mut u8, claimed: usize) -> bool {",
    ),
];

/// Every anchor below was measured unique inside its own body before it was written (count = 1 over
/// `arena.rs:5167`-`:5521` for the release set, and over the three-line bodies for the wrapper set), so none
/// needs an `occ`. The two exceptions are noted inline: `if r.cls != 0 {` occurs twice in the span (the
/// `size = if` arm and the classed-recycling arm), and `if PERSISTENT_MODE {` twice at different depths.
const FREE_MUTANTS: &[Mutant] = &[
    // --------------------------------------------- the region identity gate, `arena.rs:5196`-`:5198`
    Mutant::new(
        "owner guard dropped",
        "release",
        "if region.owner != self.owner_token() {",
        "if false {",
    ),
    Mutant::new(
        "owner guard always refuses",
        "release",
        "if region.owner != self.owner_token() {",
        "if true {",
    ),
    // --------------------------------------------- the direct grant validation, `arena.rs:5223`-`:5225`
    Mutant::new(
        "direct liveness dropped",
        "release",
        "if d.region.base != p || !d.live.load(Ordering::Acquire) {",
        "if d.region.base != p {",
    ),
    Mutant::new(
        "direct base check dropped",
        "release",
        "if d.region.base != p || !d.live.load(Ordering::Acquire) {",
        "if !d.live.load(Ordering::Acquire) {",
    ),
    // --------------------------------------------- the run location gate, `arena.rs:5231`-`:5238`
    // A let-else's `else` block must diverge, so "guard dropped" cannot be `if false`. Replacing the whole
    // statement with an `expect` turns the refusal into a panic instead, which the Runtime classifier counts as
    // a kill if any input reaches it, and says nothing if none does - the honest shape for this arm. The anchor
    // carries the closing `};` line for the same reason: without it the replacement leaves a dangling brace.
    Mutant::new(
        "run_at refusal panics",
        "release",
        "            let Some(rp) = Self::run_at(unsafe { vw.as_mut() }, p) else {\n                return false;\n            };",
        "            let rp = Self::run_at(unsafe { vw.as_mut() }, p).expect(\"mutant: run_at refused\");",
    ),
    Mutant::new(
        "slot liveness dropped",
        "release",
        "if i < 0 || !unsafe { rp.as_ref() }.has(i as usize) {",
        "if i < 0 {",
    ),
    Mutant::new(
        "slot index sign dropped",
        "release",
        "if i < 0 || !unsafe { rp.as_ref() }.has(i as usize) {",
        "if !unsafe { rp.as_ref() }.has(i as usize) {",
    ),
    // --------------------------------------------- the size derivation, `arena.rs:5245`-`:5249`
    // Equivalence by construction: `Lengths::get` returns its `capacity` argument unconditionally
    // (`runs.rs:221`), so the taken and untaken arms of this `if` denote the same expression, and the only
    // later reader of `size` (`:5303`) sits in the `if direct` arm, unreachable from here. See header proof 2.
    Mutant::new(
        "size source flipped",
        "release",
        "size = if r.cls != 0 {",
        "size = if r.cls == 0 {",
    )
    .equiv(),
    // --------------------------------------------- the hot hint, `arena.rs:5256`-`:5258`
    Mutant::new(
        "hot hint kept",
        "release",
        "if self.hot.ptr == p {",
        "if false {",
    ),
    // --------------------------------------------- the scrub width, `arena.rs:5265`
    // Dead binding: `_scrub` is assigned and never read (`rg -n '_scrub' arena.rs` returns this one line), so
    // no input can observe the difference. The equivalence is a fact about the source, which is the only kind
    // this round is allowed to claim up front.
    Mutant::new(
        "scrub value dropped",
        "release",
        "let _scrub = if claimed != 0 && claimed < size { claimed } else { size };",
        "let _scrub = size;",
    )
    .equiv(),
    // --------------------------------------------- the direct-cache arms, `arena.rs:5286`-`:5322`
    // Left unlabelled: PERSISTENT_MODE is `false` (config.rs:265) so this guard is compile-false and the flip
    // is *probably* an equivalence, but the argument runs through the runtime conjunctions around it, which is
    // the shape of claim RESIZE got wrong twice. The sweep decides.
    Mutant::new(
        "persistent early return",
        "release",
        "            if PERSISTENT_MODE {",
        "            if !PERSISTENT_MODE {",
    ),
    Mutant::new(
        "retire arm dropped",
        "release",
        "if retire && !d.region.frozen.load(Ordering::Relaxed) {",
        "if false {",
    ),
    Mutant::new(
        "retire arm ignores frozen",
        "release",
        "if retire && !d.region.frozen.load(Ordering::Relaxed) {",
        "if retire {",
    ),
    Mutant::new(
        "frozen drop dropped",
        "release",
        "if d.region.frozen.load(Ordering::Relaxed) || size > (128 << 20) {",
        "if size > (128 << 20) {",
    ),
    Mutant::new(
        "cap bound dropped",
        "release",
        "if d.region.frozen.load(Ordering::Relaxed) || size > (128 << 20) {",
        "if d.region.frozen.load(Ordering::Relaxed) {",
    ),
    Mutant::new(
        "bin guard dropped",
        "release",
        "if bin >= DIRECT_CACHE_BINS {",
        "if false {",
    ),
    Mutant::new(
        "bin guard off by one",
        "release",
        "if bin >= DIRECT_CACHE_BINS {",
        "if bin > DIRECT_CACHE_BINS {",
    ),
    // --------------------------------------------- the window bookkeeping, `arena.rs:5370`-`:5451`
    Mutant::new(
        "temporal key always class",
        "release",
        "let key = if cls != 0 { cls } else { FIB_CLASSES + usize::from(node.rank) };",
        "let key = cls;",
    ),
    Mutant::new(
        "purge trigger inverted",
        "release",
        "if unsafe { rp.as_ref() }.set(slot, false, unsafe { wp.as_ref() }) {",
        "if !unsafe { rp.as_ref() }.set(slot, false, unsafe { wp.as_ref() }) {",
    ),
    // `if r.cls != 0 {` on :5395 is the second occurrence in the span; :5245 is the first, inside `size = if`.
    Mutant::new(
        "classed arm taken for whole runs",
        "release",
        "if r.cls != 0 {",
        "if true {",
    )
    .occ(1),
    Mutant::new(
        "vacant set skipped",
        "release",
        "if r.used == 0 && r.retired == 0 && cls < FIB_CLASSES {",
        "if false {",
    ),
    Mutant::new(
        "vacant overlap released",
        "release",
        "self.vacant[cls].is_some_and(|v| v != rp)",
        "self.vacant[cls].is_some_and(|v| v == rp)",
    ),
    Mutant::new(
        "relist guard dropped",
        "release",
        "if !r.listed",
        "if false",
    ),
    Mutant::new(
        "full-quarantine trigger dropped",
        "release",
        "if r.retired == r.slots",
        "if false",
    ),
    // --------------------------------------------- the whole-grant arms, `arena.rs:5471`-`:5519`
    Mutant::new("park tier bound", "release", "&& tier <= 3", "&& tier < 3"),
    Mutant::new(
        "park limit off by one",
        "release",
        "if self.parked_count[usize::from(node.rank)] as usize == PARKED_LIMIT {",
        "if self.parked_count[usize::from(node.rank)] as usize > PARKED_LIMIT {",
    ),
    Mutant::new(
        "park refusal released",
        "release",
        "if !self.park(r) {",
        "if false {",
    ),
    // Dominated clause: any tier-3 whole grant that could notice the drop is already taken by the `:807` park
    // branch (retire false) or nullified by the `&& !frozen` action gate (retire true, frozen). See header
    // proof 4; the case analysis is exhaustive over retire x frozen x tier.
    Mutant::new(
        "huge tombstone dropped",
        "release",
        "|| (tier == 3 && crate::config::TOMBSTONE_LARGE)",
        "|| false",
    )
    .equiv(),
    Mutant::new(
        "quarantine frozen gate dropped",
        "release",
        "if quarantine && !frozen {",
        "if quarantine {",
    ),
    // --------------------------------------------- the public wrappers, `arena.rs:6960`/`:7009`
    // The polarity flip is documented on both methods (deviation 2) and pinned by
    // `pop_and_ts_pop_disagree_on_null_in_the_upstream_direction`, which asserts each null result *and* that
    // neither boots the arena. Swapping either return value makes the two agree, which is what the deviation
    // says must not happen.
    Mutant::new(
        "pop null is failure",
        "pop",
        "        if p.is_null() {\n            return true;",
        "        if p.is_null() {\n            return false;",
    ),
    Mutant::new(
        "ts_pop null is success",
        "ts_pop",
        "        if p.is_null() {\n            return false;",
        "        if p.is_null() {\n            return true;",
    ),
    Mutant::new(
        "pop null guard dropped",
        "pop",
        "        if p.is_null() {\n            return true;",
        "        if false {\n            return true;",
    ),
    // Equivalence: `ts_pop`'s guard returns false and `release(null)` also returns false (`:5182`) without
    // writing any ArenaState field, so dropping the guard preserves the observable result. The sibling
    // `pop null guard dropped` below is *not* an equivalence because pop's guard returns true. Header proof 3.
    Mutant::new(
        "ts_pop null guard dropped",
        "ts_pop",
        "        if p.is_null() {\n            return false;",
        "        if false {\n            return false;",
    )
    .equiv(),
    // `retire` is the only difference between the two wrappers (`:1095` false, `:1115` true) and it decides
    // the `:807` park branch against the `:815` quarantine branch inside release.
    Mutant::new(
        "pop retire flag flipped",
        "pop",
        "self.state.release(p, claimed, false, None)",
        "self.state.release(p, claimed, true, None)",
    ),
    Mutant::new(
        "ts_pop retire flag flipped",
        "ts_pop",
        "self.state.release(p, claimed, true, None)",
        "self.state.release(p, claimed, false, None)",
    ),
];

/// The hand-authored rounds, kept apart from the generated catalogue on purpose.
pub fn all() -> Vec<&'static Round> {
    vec![&FREE]
}

pub static FREE: Round = Round {
    name: "free",
    files: &[ARENA],
    targets: FREE_TARGETS,
    // `release_` matches 42 tests, `pop_` the wrapper battery; libtest ORs them. Counts verified against
    // `cargo test --lib -- --list`.
    filters: &["release_", "pop_"],
    classify: Classify::Runtime,
    neuter: None,
    mutants: FREE_MUTANTS,
};

/// Mutants in the hand-authored rounds. Kept separate from the generated `TOTAL` so the parity gate stays a
/// check on the port and nothing else.
pub const TOTAL: usize = FREE_MUTANTS.len();
