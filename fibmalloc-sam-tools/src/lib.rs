//! Mutation-testing tools for the `rs-fibmalloc` port, as a library crate.
//!
//! # Scope
//!
//! This crate exists to run the mutation batteries: seed a mutant into the library source, run the test
//! batteries against it in the instrumented dev build (and through Miri where a round says so), classify the
//! outcome, and restore the file. The behavioral evidence for the dashboard rows comes from those runs.
//!
//! Documentation checking is out of scope permanently: nothing in this crate inspects prose, and no check
//! may block compiling, testing, committing, or pushing. The tests are the evidence.
//!
//! # Why the split keeps the library clean
//!
//! `fibmalloc-core` depends on `libc` and nothing else, and that is the property worth protecting: an
//! allocator that drags a regex engine into a production build is an allocator nobody can ship. The mutation
//! engine needs `regex` and `nom` for source rewriting and grammar matching, so it lives in this crate and
//! the walk never appears in the allocator's dependency graph.
//!
//! # What each module is
//!
//! * [`mutate`] - the mutation engine: signature parsing, `fn_span`, seeding, restoration, and run
//!   classification.
//! * [`mutate_rounds`] - the catalogue of rounds ported from the retired scripted sweeps.
//! * [`mutate_rounds_resize`], [`mutate_rounds_alloc`], [`mutate_rounds_free`], [`mutate_rounds_zeroed`] -
//!   hand-authored rounds covering capabilities the retired sweeps never reached, kept in their own
//!   modules so the ported catalogue stays pinned one round per retired harness.
//!

/// Committed sweep-report naming: unique timestamped names, and a selector that can only pick a real sweep.
/// Written for the row 11 and row 12 families, and available to the older tiers when their evidence is
/// backfilled. See the module docs for why the read side is the half that bites.
pub mod evidence;
pub mod mutate;
pub mod mutate_rounds;
/// Row 6: the hand-authored ALIGN rounds over the facade alignment machinery and the ABI aligned entry
/// points, kept out of the generated catalogue for the same reason as the other four. See the module docs.
pub mod mutate_rounds_align;
/// The hand-authored ALLOC round over `Arena::allocate`, kept out of the generated catalogue for the same
/// reason as `mutate_rounds_resize`. See the module docs.
pub mod mutate_rounds_alloc;
/// Row 13: the hand-authored BATCH rounds over `Arena::push` and the facade's `balloc_in` / `fetch_in` /
/// `retire_in` / `pointer_to_grant`, kept out of the generated catalogue for the same reason as the other hand
/// rows. See the module docs.
pub mod mutate_rounds_batch;
/// The hand-authored FREE round over `ArenaState::release`, `pop` and `ts_pop`, kept out of the generated
/// catalogue for the same reason as the other two. See the module docs.
pub mod mutate_rounds_free;
/// Row 11 (spec UC-15): the hand-authored GALLOC rounds over the process-allocator crust - `Allocator`'s
/// inherent surface, `with_arena`'s one-arena resolution, and `impl GlobalAlloc for Allocator`. Kept out of the
/// generated catalogue for the same reason as the other hand rows. See the module docs.
pub mod mutate_rounds_galloc;
/// Row 12 (spec UC-16): the hand-authored LIBC rounds over the `fibmalloc-abi` C entry points. Kept out of the
/// generated catalogue for the same reason as the other hand rows. See the module docs.
pub mod mutate_rounds_libc;
/// Row 10: the hand-authored MPSC round over `fibmalloc-core/src/mpsc.rs`, the cross-thread free inbox. Kept
/// out of the generated catalogue for the same reason as the other hand rows, and out of the live sweeps for
/// one reason of its own: it contains a mutant that genuinely hangs, so it must only be run under a bounded
/// backend. Its harness does not exist yet, which is part of why the module stays unregistered.
///
/// Not declared as a module yet. `src/mutate_rounds_mpsc.rs` is a draft that does not compile, and the reason is
/// not the one first recorded here. The earlier note said its anchors were written against an API that predates
/// the `KilledHang` / derived-bound work. Checked 2026-12-27, that is false. Its 32 compile errors are 23 `&Target`
/// passed where `Mutant::new` wants a `&'static str` key, 4 stale struct fields, and 5 misuses of removed items -
/// all mechanical, and all fixable in minutes.
///
/// What is not fixable is that the table does not describe this module. A complete census of all 23 rows, taken
/// with `ast-grep -p 'Mutant::new($NAME, $T, $OLD, $NEW)' --json` so the count is structural rather than a regex
/// guess, finds 0 of 23 `old` anchors present in `fibmalloc-core/src/mpsc.rs`. Seven of them are `pub const`
/// identifiers, so the census also resolves each through `pub const $N: &str = $V;` in the same file - skipping
/// that step would have reported 16 and left 7 unexamined, which is how a table like this survives an audit. Nine
/// of the ten scope signatures are likewise absent. And `MIN_CAPACITY`, `fn claim(&self, mut tail: usize, seq:
/// &AtomicUsize)`, and a `Pointer` type appear nowhere in the library.
///
/// The cause is visible in one pair of strings. The draft anchors on `tail.load(std::sync::atomic::Ordering::
/// Acquire)`; the module's real read is `self.tail.0.load(Ordering::Relaxed)`, because `tail` is a newtype
/// `Tail(AtomicU64)` field, not a bare atomic, and the ordering imports are short. So the table was not drifted
/// out of validity by a refactor - it was written against a shape the code never had. It also contradicts itself:
/// the header and a test both claim fifteen rows in a file that declares twenty-three, and its only label is a
/// single `.compile()` on a row its own gap note attributes to a different edit.
///
/// Checking the two stale worktree copies in `davidmarceau-projects-sam/` does not rescue it either: all three
/// `mpsc.rs` files are the same 596 lines and none contains those names, so this is not the look-alike-tree
/// failure `AGENTS.md` section 4 warns about.
///
/// The rule it exercises is `AGENTS.md` section 3 read back at the input side: a clean report is consistent with
/// the intended oracle never having started, and a clean-looking table is consistent with anchors that match
/// nothing. The file is kept on disk as a reference for the gates a round should carry - anchor resolution,
/// occurrence walking, witness-name existence, claim attribution - not as a starting point for the canonical
/// table, which has to be authored against the current source. This line goes back when that table exists.
// pub mod mutate_rounds_mpsc;
/// Row 8: the hand-authored PRE-WARM rounds over `Arena::boot`, its `provisioned`-gated downstream arm in
/// `Arena::reserve_run`, `Arena::allocate`'s auto-boot call site, the pure byte-budget curve
/// `initial_windows`, and the `Heap::boot` facade route, kept out of the generated catalogue for the same
/// reason as the other hand rows. See the module docs.
pub mod mutate_rounds_prewarm;
/// U10b: the hand-authored RESIZE round, kept out of the generated catalogue so parity checks stay a
/// check on the port. See the module docs.
pub mod mutate_rounds_resize;
/// Row 9: the hand-authored TEARDOWN rounds over `Arena::teardown` / `Arena::release_spare` /
/// `ArenaState::drop_spare` / `impl Drop for Arena` and the `Heap::release_spare` route, kept out of the
/// generated catalogue for the same reason as the other hand rows. See the module docs.
pub mod mutate_rounds_teardown;
/// Row 7: the hand-authored USAGE rounds over the `musage`-style introspection surface - the const queries,
/// the ledger writers, the facade's payload arithmetic, and the shim's C conventions - kept out of the
/// generated catalogue until the sweep has been measured. See the module docs.
pub mod mutate_rounds_usage;
/// Row 5: the hand-authored ZEROED rounds over `Arena::push_zeroed` and `alloc_zeroed_in`, kept out of the
/// generated catalogue for the same reason as the other hand rows. See the module docs.
pub mod mutate_rounds_zeroed;
/// The code witness: BLAKE3 fingerprints over the function bytes of the artifact a run executed. Identical scoped
/// bytes closes a survivor as machine-equivalent; differing scoped bytes is inconclusive rather than a finding,
/// because address-shift noise makes per-function attribution impossible on a linked PIE. See the module docs.
pub mod witness;
