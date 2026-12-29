//! Row 10 wiring rounds: the cross-thread free path over `Arena` and the facade `Heap` route.
//!
//! `mpsc-cross-thread` sweeps the queue itself in `fibmalloc-core/src/mpsc.rs`. This module sweeps
//! the code that makes the queue a capability: `RemoteFree` (`owns`, `free`), the owner drain
//! (`drain_remote_pass`, `drain_remote`), `Arena::teardown`'s remote-drain call, and
//! `Heap::reclaim_remote` in the facade.
//!
//! * `remote-core` - eleven core edits judged by the level-0 scenario and the level-1 matrix together
//!   (`--test uc12_remote_free_scenario_sam --test uc12_remote_free_matrix_sam`).
//! * `remote-facade` - one facade edit judged by the entry-point battery (`--test uc12_remote_free_sam`).
//!
//! Every edit is unlabelled and expected to be killed at runtime; a survivor is a real coverage
//! gap that the union gate reports rather than excuses.

use super::mutate::{Classify, FileSpec, Mutant, Round, Target};

/// The core arena: the remote handle, owner drain, and teardown drain.
pub const CORE: FileSpec = FileSpec {
    key: "core",
    path: "fibmalloc-core/src/arena.rs",
};

/// The facade: `Heap::reclaim_remote` forwarding to the arena drain.
pub const FACADE: FileSpec = FileSpec {
    key: "facade",
    path: "fibmalloc/src/lib.rs",
};

/// Core scopes for the cross-thread path. Each signature is unique file-wide.
pub const REMOTE_CORE_TARGETS: &[Target] = &[
    Target::body("owns", 0, "pub fn owns(&self, p: *const u8) -> bool {"),
    Target::body(
        "free",
        0,
        "pub fn free(&self, p: *mut u8, size: usize) -> bool {",
    ),
    Target::body("drain_pass", 0, "fn drain_remote_pass(&mut self) -> u32 {"),
    Target::body("drain_remote", 0, "pub fn drain_remote(&mut self) -> u32 {"),
    Target::body("teardown", 0, "pub fn teardown(&mut self) {"),
    Target::body(
        "reclaim_remote",
        0,
        "pub fn reclaim_remote(&mut self) -> u32 {",
    ),
];

/// Eleven core edits: ownership, overflow, pending bookkeeping, both drain sources, release, and the
/// teardown and reclaim entry points.
pub const REMOTE_CORE_MUTANTS: &[Mutant] = &[
    // `owns` is the liveness/owner test the foreign caller asks before queuing. Replacing it with
    // `true` accepts a foreign arena's block; the matrix's refusal cell reads it directly and
    // through `free`.
    Mutant::new(
        "owns answers true for every pointer",
        "owns",
        "self.state.present(p)",
        "true",
    ),
    // `present` is the ownership check inside `free`. Dropping it lets a pointer from another
    // arena into this inbox; the owner's release later refuses it, but the queue and pending
    // counters have already moved, so the refusal cell sees the difference.
    Mutant::new(
        "foreign pointers are accepted without the ownership check",
        "free",
        "if p.is_null() || !self.state.present(p) {",
        "if p.is_null() {",
    ),
    // With the overflow ring gone, a push beyond the 64-slot inbox is refused instead of queued;
    // the overflow cell expects 128 accepted and sees 64.
    Mutant::new(
        "overflow is ignored when the inbox is full",
        "free",
        "let queued = self.state.inbox.push(p, claimed) || self.state.overflow.push(p, claimed);",
        "let queued = self.state.inbox.push(p, claimed);",
    ),
    // Dropping the increment leaves `pending` at zero while blocks are queued; every cell that
    // reads pending from the producer or the owner fails.
    Mutant::new(
        "pending is not incremented for queued blocks",
        "free",
        "self.state.pending.fetch_add(1, Ordering::Release);",
        ";",
    ),
    // Incrementing even on refusal makes a rejected push look pending forever; the refusal cell
    // asserts pending stays zero after a foreign pointer is refused.
    Mutant::new(
        "pending is incremented even for refused blocks",
        "free",
        "if queued {",
        "if true {",
    ),
    // Skip the inbox half of the owner drain; queued blocks never reach `release`.
    Mutant::new(
        "drain ignores the inbox",
        "drain_pass",
        "            let _ = self.inbox.drain_snapshot(|p, s| {\n                if n < batch.len() {\n                    batch[n] = Payload { ptr: p, size: s };\n                    n += 1;\n                }\n            });",
        "            let _ = ();",
    ),
    // Skip the overflow half; the overflow cell leaves its overflow payloads pending and its
    // counters unequal.
    Mutant::new(
        "drain ignores the overflow ring",
        "drain_pass",
        "            let _ = self.overflow.drain_snapshot(|p, s| {\n                if n < batch.len() {\n                    batch[n] = Payload { ptr: p, size: s };\n                    n += 1;\n                }\n            });",
        "            let _ = ();",
    ),
    // Dequeue without releasing: the counters clear but the block stays live. The unit and matrix
    // cells read `size_of_alloc` after the drain and expect zero.
    Mutant::new(
        "drain does not release the payload",
        "drain_pass",
        "let _accepted = self.release(payload.ptr, claimed, false, None);",
        "let _accepted = false;",
    ),
    // Dequeue without decrementing pending: the block is released but `pending` never returns to
    // zero, which the owner's counters check.
    Mutant::new(
        "drain leaves pending set",
        "drain_pass",
        "self.pending.fetch_sub(1, Ordering::Release);",
        ";",
    ),
    // Teardown without the remote drain leaves queued blocks in the inbox; the teardown cell's
    // counters and the debug assertions both fail.
    Mutant::new(
        "teardown skips the remote drain",
        "teardown",
        "let _ = self.reclaim_remote();",
        ";",
    ),
    // `reclaim_remote` returns zero and drains nothing.
    Mutant::new(
        "reclaim_remote drains nothing",
        "reclaim_remote",
        "self.state.drain_remote()",
        "0",
    ),
];

/// Facade scope: the route a `Heap` caller uses to reclaim a foreign free.
pub const REMOTE_FACADE_TARGETS: &[Target] = &[Target::body(
    "heap_reclaim",
    0,
    "pub fn reclaim_remote(&mut self) -> u32 {",
)];

/// One facade edit: the forward must run the arena drain and return its count.
pub const REMOTE_FACADE_MUTANTS: &[Mutant] = &[Mutant::new(
    "heap reclaim returns zero without draining",
    "heap_reclaim",
    "self.arena.reclaim_remote()",
    "0",
)];

/// The core wiring edits, judged by the UC-12 scenario and matrix targets together.
pub static REMOTE_CORE: Round = Round {
    name: "remote-core",
    files: &[CORE],
    targets: REMOTE_CORE_TARGETS,
    filters: &[],
    classify: Classify::Runtime,
    neuter: None,
    mutants: REMOTE_CORE_MUTANTS,
};

/// The facade route edit, judged by the UC-12 entry battery.
pub static REMOTE_FACADE: Round = Round {
    name: "remote-facade",
    files: &[FACADE],
    targets: REMOTE_FACADE_TARGETS,
    filters: &[],
    classify: Classify::Runtime,
    neuter: None,
    mutants: REMOTE_FACADE_MUTANTS,
};

/// The two wiring rounds, kept out of the generated catalogue like every other hand row.
pub fn all() -> Vec<&'static Round> {
    vec![&REMOTE_CORE, &REMOTE_FACADE]
}

/// Distinct wiring edits across the two rounds.
pub const TOTAL: usize = REMOTE_CORE_MUTANTS.len() + REMOTE_FACADE_MUTANTS.len();
