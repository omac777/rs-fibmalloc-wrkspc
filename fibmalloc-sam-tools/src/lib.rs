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
/// Row 10: the cross-thread free round over `MpscFreeQueue` and its two threaded witnesses. Kept out of the
/// generated catalogue for the same reason as the other hand rows, and out of the live sweeps for one reason of
/// its own: it contains a mutant that genuinely hangs, so it must only be run under a bounded backend.
///
/// The table that used to sit here is described in the git history at "Say the parked mpsc round is invented, not
/// stale, and prove it": 23 anchors, none of them present in `mpsc.rs` at any revision, and the file still
/// compiled because an anchor is a string. What is here now was authored against the current source, and the
/// module's own tests re-check every anchor through the engine's edit path (`apply_in_span` at the resolved span),
/// every filter against the battery, and every label against the source shape it claims, so the failure the audit
/// found cannot recur silently. A live sweep waits on its harness (`tests/mpsc_cross_thread.rs`), which carries
/// the bounded runner this round's hang-labelled row requires and writes the canonical evidence the row's gate
/// then reads.
pub mod mutate_rounds_mpsc;
pub mod mutate_rounds_prewarm;
/// Row 8: the hand-authored PRE-WARM rounds over `Arena::boot`, its `provisioned`-gated downstream arm in
/// `Arena::reserve_run`, `Arena::allocate`'s auto-boot call site, the pure byte-budget curve
/// `initial_windows`, and the `Heap::boot` facade route, kept out of the generated catalogue for the same
/// reason as the other hand rows. See the module docs.
pub mod mutate_rounds_remote;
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
