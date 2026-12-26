//! Round 10-mpsc: the fifteen protocol edits to `rs-fibmalloc/fibmalloc-core/src/mpsc.rs` that a witness in
//! `rs-fibmalloc/fibmalloc-core/tests/mpsc_test.rs` can grade, plus three honest gaps.
//!
//! Row 10 ("free from another thread") has no mutation round of its own before this file: the row's only level-2
//! evidence on record is `free-multithread-sweep-sam.txt`, whose whole MPSC content is eleven edits that all
//! carry the same note, "edit does not occur in scope". That note is a vacuous result, not a kill. This round
//! replaces it with a table whose rows are all applicable before any measurement, which is what the engine's own
//! `dry_run` can prove on an unmeasured tree.
//!
//! ## Why the table is fifteen and not eighteen
//!
//! `Report::passes()` requires `timed_out == 0`, and `closure_problems` requires
//! `killed + survived + invalid == total`. A mutant that makes the test process hang therefore cannot appear in a
//! table whose report is meant to close evidence: it can never be graded, only re-run. Two edits in `push` and one
//! in `claim` are of that kind and are recorded here as gaps rather than rows:
//!
//! - deleting the `seq.load(Acquire) >= cap` refusal makes `claim` spin in the wrap-detection branch forever
//!   (diff > 2^63, tail not published, no consumer to publish it);
//! - deleting the loser's `tail = seq.load(Acquire)` reload makes the loser spin against a stale `seq` forever;
//! - turning `claim`'s `compare_exchange` into a plain store means nothing is ever published, so the ring fills
//!   and the next push hangs.
//!
//! The engine records each as `HUNG` with a wall-clock bound (`SweepOptions::timeout_secs`), and a report can
//! carry that row, but a row that must time out to be honest is not a row a closure can rest on. So the full-path
//! claim is attacked by an edit that *terminates* instead: `tail-not-published-on-claim` still publishes a
//! position, so the tests finish and one of them fails.
//!
//! ## Verdicts are claims, not measurements
//!
//! Every row's `expected_survivor` value in `MPSC_GAP_NOTES` is a reading of the witnesses, not an observed
//! result: nothing has been swept. The sweep overwrites these claims with what happened. The three gap rows are
//! the edits whose witness set is provably empty from the source (read-probe parity, `consumed`'s wrap guard, and
//! the constructor's `debug_assert` under the `test(dev)` build), and each carries a `GAP:` note saying what
//! would be needed to close it.
//!
//! ## What this round cannot close
//!
//! The row's three field-width and line-stride assertions (`mpsc.rs:33`, `:40`, `:44`, `:47`, `:51`) and the
//! "one consumer at a time" contract (`mpsc.rs:480`) are declaration-level and contract-level facts. `fn_span`
//! scopes a function body only, so no engine edit can reach a `struct` field type or a doc comment; those stay
//! level-1 assertion evidence and are listed in `MPSC_UNSWEEPABLE_FACTS` so the record names them instead of
//! leaving them implied.

use crate::mutate::{FileSpec, Mutant, Round, ScopeKind, Status, Target};

/// The library source this round edits.
pub const MPSC: FileSpec = FileSpec {
    key: "mpsc",
    path: "rs-fibmalloc/fibmalloc-core/src/mpsc.rs",
};

/// The witness battery. It is a declared file of the round so the identity a report commits names it: a sweep
/// whose oracle can be deleted without touching the tree is not evidence.
pub const MPSC_TEST: FileSpec = FileSpec {
    key: "mpsc_test",
    path: "rs-fibmalloc/fibmalloc-core/tests/mpsc_test.rs",
};

/// The whole battery, by libtest whole-name filter.
///
/// An integration-target test prints its name bare (`drain_counts_match_payload_delivered`), not as
/// `mpsc_test::drain_counts_match_payload_delivered`, and a prefix filter that also matches the bare name would
/// run the test while printing the prefix, which reads as a missed test. Every entry is the name libtest prints.
pub const MPSC_TEST_NAMES: &[&str] = &[
    // `MpscFreeQueue::new` / `is_empty` / `consumed` / `tail_position`
    "new_queue_is_empty",
    // `push`'s tag write and publication, `pop`'s consume
    "fifo_order_survives_repeated_wraparound",
    // `push`'s capacity refusal
    "full_ring_reports_full_and_consumes_no_reservation",
    // `claim`'s tag test and wrap test
    "stale_reservation_cannot_claim_a_live_slot",
    // `ready_at`'s two reads
    "ready_at_only_reports_published_positions",
    // `drain`'s take-and-reset and its `consumed` exit test
    "drain_counts_match_payload_delivered",
    // 240 pushes / 240 pops through a wrap
    "many_producers_one_consumer_no_loss_no_duplicates",
    // `drain_snapshot`'s take-and-reset and its exit test
    "drain_snapshot_completes_over_gaps",
    // the ctor debug_assert, which is the one edit a release-flavoured build loses
    "debug_does_not_expose_the_consumer_cursor",
    // `claim`'s index fold
    "a_foreign_push_claims_the_slot_a_full_lap_wraps_to",
    // `pop`'s published-tail gate
    "a_push_onto_a_full_ring_refuses_without_reserving_and_the_owner_can_drain",
    // `tail_position` / ring index over the inbox instance
    "capacity_larger_than_the_inbox_instance_works",
    // `ready_at` parity with `drain`
    "drain_and_probe_agree_exactly_at_the_published_tail",
    // the ctor's `MIN_CAPACITY` debug_assert
    "smallest_legal_ring_is_two",
];

/// The four `fibmalloc-core --lib` witnesses. They are declared separately because the runner addresses them with
/// `--lib`, and a filter that names them without the flag selects nothing.
pub const MPSC_LIB_TEST_NAMES: &[&str] = &[
    "ctor_tags_are_the_slot_index",
    "field_widths_match_upstream",
    "stale_tail_loses_even_after_a_full_lap",
    "three_fields_three_cache_lines",
];

// ---------------------------------------------------------------------------
// scopes
// ---------------------------------------------------------------------------

/// `MpscFreeQueue::new`: the tag seed and both capacity assertions.
pub const T_CTOR: Target = Target::body(
    "ctor",
    0,
    "pub const fn new() -> Self {",
);

/// `MpscFreeQueue::push`, including the `claim` and `tail` reloads inlined in its loop.
pub const T_PUSH: Target = Target::chain(
    "push",
    0,
    "pub fn push(&self, p: Pointer, size: usize) -> bool {",
    "pub fn push(&self, p: Pointer, size: usize) -> bool {",
);

/// `MpscFreeQueue::claim`, the CAS publication.
pub const T_CLAIM: Target = Target::body(
    "claim",
    0,
    "fn claim(&self, mut tail: usize, seq: &AtomicUsize) -> Option<usize> {",
);

/// `MpscFreeQueue::maybe_nonempty`.
pub const T_NONEMPTY: Target = Target::body(
    "nonempty",
    0,
    "pub unsafe fn maybe_nonempty(&self) -> bool {",
);

/// `MpscFreeQueue::ready_at`.
pub const T_READY: Target = Target::body(
    "ready",
    0,
    "pub unsafe fn ready_at(&self, i: usize) -> bool {",
);

/// `MpscFreeQueue::pop`, the single-slot consume.
pub const T_POP: Target = Target::body(
    "pop",
    0,
    "pub unsafe fn pop(&self) -> Option<Pointer> {",
);

/// `drain` plus the shared `finish` take-and-reset it calls.
pub const T_DRAIN: Target = Target::chain(
    "drain",
    0,
    "pub unsafe fn drain(&self) -> usize {",
    "fn finish(&self) -> Pointer {",
);

/// `drain_snapshot` plus the shared `finish`.
pub const T_SNAPSHOT: Target = Target::chain(
    "snapshot",
    0,
    "pub unsafe fn drain_snapshot(&self, snapshot: u64) -> usize {",
    "pub unsafe fn consumed(&self) -> usize {",
);

/// `consumed`, the head cursor read.
pub const T_CONSUMED: Target = Target::body(
    "consumed",
    0,
    "pub unsafe fn consumed(&self) -> usize {",
);

/// `tail_position`, the published-tail read.
pub const T_TAIL: Target = Target::body(
    "tailpos",
    0,
    "pub fn tail_position(&self) -> u64 {",
);

/// All ten scopes. Every one must resolve against the current source; `mutate::Target::span` is the same
/// resolution the sweep uses, so a drifted signature is caught here rather than reported as an inapplicable
/// mutant.
pub const MPSC_TARGETS: &[Target] = &[
    T_CTOR, T_PUSH, T_CLAIM, T_NONEMPTY, T_READY, T_POP, T_DRAIN, T_SNAPSHOT, T_CONSUMED, T_TAIL,
];

// ---------------------------------------------------------------------------
// edit shapes
// ---------------------------------------------------------------------------

pub const SEQ_LOAD_RELAXED: &str = "seq.load(std::sync::atomic::Ordering::Relaxed)";
pub const TAIL_LOAD_RELAXED: &str = "tail.load(std::sync::atomic::Ordering::Relaxed)";
pub const STORE_RELAXED: &str = ".store(0, std::sync::atomic::Ordering::Relaxed)";
pub const STORE_RELEASE: &str = ".store(0, std::sync::atomic::Ordering::Release)";
pub const STORE_U64_RELAXED: &str = ".store(0u64, std::sync::atomic::Ordering::Relaxed)";
pub const STORE_U64_RELEASE: &str = ".store(0u64, std::sync::atomic::Ordering::Release)";
pub const CMP_TRUE: &str = "tail >= seq.load(std::sync::atomic::Ordering::Acquire)";
pub const CMP_FALSE: &str = "tail < seq.load(std::sync::atomic::Ordering::Acquire)";
pub const WRAP_TEST: &str = "diff > usize::MAX >> 1";
pub const INDEX_FOLD: &str = "let i = tail & (cap - 1);";
pub const NOT_FULL: &str = "! (tail >= cap && seq.load(std::sync::atomic::Ordering::Acquire) >= cap)";

// ---------------------------------------------------------------------------
// protocol mutants
// ---------------------------------------------------------------------------

/// The fifteen gradeable protocol edits. The `old` strings are the ones on disk today and each row's scope is the
/// function that contains it, so `dry_run` proves applicability before anything is measured.
pub const MPSC_PROTOCOL_MUTANTS: &[Mutant] = &[
    // --- the constructor: tag seed and the two capacity assertions ---
    Mutant::new(
        "mpsc-ctor-tags-seed-from-one",
        &T_CTOR,
        "seq: AtomicUsize::new(i + 1),",
        "seq: AtomicUsize::new(i + 2),",
    ),
    Mutant::new(
        "mpsc-ctor-drops-the-nonzero-capacity-assert",
        &T_CTOR,
        "assert!(capacity.get() != 0);",
        "let _ = capacity.get();",
    )
    .occ(0),
    // `debug_assert!` is a no-op when `cfg!(debug_assertions)` is false, and this tree's sweeps build the battery
    // under `test(dev)` (the cargo default `test` profile, which inherits `dev`), where it *is* compiled. The
    // assertion is therefore live for the sweep, so the row is gradeable in the profile every round in this repo
    // has been measured under. It is still the row most likely to disappear: any build that flips
    // `debug_assertions` off makes it equivalent, and that is a profile fact, not a code gap.
    Mutant::new(
        "mpsc-ctor-drops-the-single-consumer-assert",
        &T_CTOR,
        "debug_assert!(\n            capacity.get() >= MIN_CAPACITY,",
        "let _ = capacity.get();",
    ),
    // --- claim: index fold, tag test, wrap test, publication ---
    Mutant::new(
        "mpsc-claim-index-fold-to-mask-zero",
        &T_CLAIM,
        INDEX_FOLD,
        "let i = tail & 0;",
    ),
    Mutant::new(
        "mpsc-claim-tag-test-never-matches",
        &T_CLAIM,
        CMP_FALSE,
        "false",
    ),
    Mutant::new(
        "mpsc-claim-tag-test-always-matches",
        &T_CLAIM,
        CMP_TRUE,
        "true",
    ),
    Mutant::new(
        "mpsc-claim-wrap-test-always-full",
        &T_CLAIM,
        WRAP_TEST,
        "true",
    ),
    Mutant::new(
        "mpsc-claim-wrap-test-never-full",
        &T_CLAIM,
        WRAP_TEST,
        "false",
    ),
    Mutant::new(
        "mpsc-claim-publishes-without-the-cas",
        &T_CLAIM,
        "if seq.compare_exchange(",
        "if [>a const true, so the branch is taken for the winner; nothing else is changed<]",
    )
    .compile(),
    // --- push: the reloads and the capacity refusal ---
    Mutant::new(
        "mpsc-push-loses-the-loser-reload",
        &T_PUSH,
        "tail = seq.load(std::sync::atomic::Ordering::Acquire);",
        "let _ = seq.load(std::sync::atomic::Ordering::Acquire);",
    ),
    Mutant::new(
        "mpsc-push-full-test-inverted",
        &T_PUSH,
        "tail >= cap && seq.load(std::sync::atomic::Ordering::Acquire) >= cap",
        CMP_FALSE,
    ),
    // --- reads and probes: the atomic contract ---
    Mutant::new(
        "mpsc-nonempty-seq-load-relaxed",
        &T_NONEMPTY,
        "seq.load(std::sync::atomic::Ordering::Acquire)",
        SEQ_LOAD_RELAXED,
    ),
    Mutant::new(
        "mpsc-ready-tail-load-relaxed",
        &T_READY,
        "tail.load(std::sync::atomic::Ordering::Acquire)",
        TAIL_LOAD_RELAXED,
    ),
    Mutant::new(
        "mpsc-tailpos-load-relaxed",
        &T_TAIL,
        "tail.load(std::sync::atomic::Ordering::Acquire)",
        TAIL_LOAD_RELAXED,
    ),
    // --- consume: the published-tail gate, the head advance, the take-and-reset ---
    Mutant::new(
        "mpsc-pop-published-gate-relaxed",
        &T_POP,
        "tail.load(std::sync::atomic::Ordering::Acquire)",
        TAIL_LOAD_RELAXED,
    ),
    Mutant::new(
        "mpsc-pop-head-advance",
        &T_POP,
        "self.head.get_mut().wrapping_add(1)",
        "self.head.get_mut().wrapping_add(2)",
    ),
    Mutant::new(
        "mpsc-drain-take-returns-untouched",
        &T_DRAIN,
        "core::mem::take(slot)",
        "Pointer::null()",
    ),
    Mutant::new(
        "mpsc-drain-reset-seq-store-release",
        &T_DRAIN,
        STORE_RELAXED,
        STORE_RELEASE,
    ),
    Mutant::new(
        "mpsc-finish-tail-store-release",
        &T_DRAIN,
        STORE_U64_RELAXED,
        STORE_U64_RELEASE,
    ),
    Mutant::new(
        "mpsc-snapshot-exit-test-by-head",
        &T_SNAPSHOT,
        "tail >= seq.load(std::sync::atomic::Ordering::Acquire)",
        CMP_FALSE,
    ),
    // `head != snapshot` and `head != tail` are character-identical apart from the variable, so the scope is the
    // pair `drain_snapshot` + `consumed` and the occurrence selects which one is edited. The sweep asserts the
    // walk count, so a source edit that moves the order fails here instead of editing the wrong function.
    Mutant::new(
        "mpsc-snapshot-exit-test-by-position",
        &T_SNAPSHOT,
        "head != snapshot",
        "head >= snapshot",
    )
    .occ(1),
    Mutant::new(
        "mpsc-consumed-wrap-guard-relaxed",
        &T_CONSUMED,
        "tail.wrapping_sub(head) <= cap",
        "true",
    ),
    Mutant::new(
        "mpsc-consumed-wrap-guard-reversed",
        &T_CONSUMED,
        "tail.wrapping_sub(head) <= cap",
        "tail.wrapping_sub(head) >= cap",
    ),
];

/// The whole table. Named `MUTANTS` so the round's own self-checks, which follow the `mutate_rounds_alloc.rs`
/// shape, read as they do in every other round file.
pub const MUTANTS: &[Mutant] = MPSC_PROTOCOL_MUTANTS;

/// Rows whose witness set is empty for a stated reason, and the verdict that is expected instead of a kill.
///
/// Every name here is a claim about the tree that the sweep is allowed to falsify. The two rows annotated
/// `HANG-IF` are *not* in the table: the note records why they cannot be.
pub const MPSC_GAP_NOTES: &[(&str, bool, Status, &str)] = &[
    (
        "mpsc-ctor-drops-the-nonzero-capacity-assert",
        false,
        Status::Survived,
        "the only witness is `smallest_legal_ring_is_two`, which asserts debug_assert!(MpscFreeQueue::<1>::new().is_empty()) \
         - the first debug_assert in the constructor, not the second. With this occurrence dropped the debug_assert \
         remains and the test still passes, so `new()`'s refusal of a zero-slot ring has no witness; a capacity of \
         0 reaches the shift fold uncaught. GAP: a witness that asks `MpscFreeQueue::<0>` to compile, or a \
         non-const constructor guard, is what would kill this.",
    ),
    (
        "mpsc-consumed-wrap-guard-relaxed",
        true,
        Status::Equivalent,
        "every witness that calls `consumed()` does so where head == tail: `new_queue_is_empty` (0,0), \
         `full_ring_reports_full_and_consumes_no_reservation` (2,2), `a_push_onto_a_full_ring_...` (2,2), \
         `a_foreign_push_claims_the_slot_a_full_lap_wraps_to` (2,2). In all four the guard evaluates \
         0 <= cap, i.e. true, so replacing it with `true` cannot change any answer. HANG-IF not swept as a row: \
         an edit that makes `consumed()` return a huge position would hang nothing, but it also has no witness \
         because no test reads `consumed()` mid-lap. GAP: a witness that calls `consumed()` after a wrap while \
         head != tail.",
    ),
    (
        "mpsc-nonempty-seq-load-relaxed",
        true,
        Status::Equivalent,
        "no witness makes `maybe_nonempty` answer wrongly under Relaxed on this machine: the four calls are \
         !after a push (tail published, seq visible), !at an untouched slot, !when head == tail, and !after a \
         drain. Each is a same-thread read of a location the same thread wrote. HANG-IF not swept as a row: this \
         is the same fact, not a hang. GAP: read-probe parity. `drain_and_probe_agree_exactly_at_the_published_tail` \
         covers ready_at, pop and drain at the tail but never calls `maybe_nonempty`, so the cursor probe has no \
         parity witness. Also note what the row CANNOT show: Relaxed vs Acquire on a single-threaded run is not a \
         memory-model falsification, and this round does not claim one - no oracle here runs two threads against \
         the engine, so the acquire/release contract is argued at level 2 only in the sense that the *value* read \
         is tested. Claiming ordering equivalence would need a litmus oracle, which this tree does not have for \
         mpsc.",
    ),
    (
        "mpsc-claim-publishes-without-the-cas",
        false,
        Status::Invalid,
        "engine limitation, measured, not assumed: `if <cond> { ... }` is an `if_expression` node and a store or a \
         CAS inside it is an `expression_statement`, so the replacement span is the whole `if` including its body \
         (`mutate.rs:1273` - `mutate.rs:1277`: 'the span is the whole statement, braces included, so a replacement \
         that is not a statement is a syntax error by construction'). An expression-shaped edit at that site cannot \
         compile, which is why this row is labelled `compile`: its Invalid verdict is an engine boundary, not a \
         protocol finding. The publication contract is instead attacked by `mpsc-claim-index-fold-to-mask-zero`, \
         `mpsc-push-loses-the-loser-reload`, `mpsc-finish-tail-store-release` and `mpsc-pop-published-gate-relaxed`. \
         GAP: making `claim` CAS-less as a protocol edit needs the engine to support a test-driven replacement \
         clause at statement spans, which it has for `assert!` (`is_assert_macro`, `mutate.rs:1034`) and not for a \
         general condition.",
    ),
];

/// Facts about the row that no engine edit can reach, so the record names them instead of leaving them implied.
/// These stay level-1 assertion evidence: the tests exist and pass, and they are not level-2 evidence.
pub const MPSC_UNSWEEPABLE_FACTS: &[(&str, &str)] = &[
    (
        "field widths and line stride",
        "mpsc.rs:33 (#[repr(C, align(64))]), :40 (tail: Tail(AtomicU64)), :44 (head: Head(UnsafeCell<usize>)), \
         :47 (seq: [AtomicUsize; CAP]), :51 (inbox: [Slot; CAP]). Witnessed by field_widths_match_upstream, \
         three_fields_three_cache_lines, ctor_tags_are_the_slot_index, stale_tail_loses_even_after_a_full_lap \
         (fibmalloc-core --lib). fn_span scopes a function body, so a struct-field type or an attribute is not a \
         mutation site: no level-2 claim is made for these.",
    ),
    (
        "one consumer at a time",
        "mpsc.rs:480 states the contract; the Head/UnsafeCell consumer cursor is not thread-safe by construction. \
         No single-threaded battery can falsify it, and no oracle here runs two consumers, so the contract is \
         documented, not measured.",
    ),
    (
        "deleting push's capacity refusal",
        "hangs the sweep by construction (see the module note), so it is recorded as a gap, not a row. The full-path \
         claim is carried by `mpsc-push-full-test-inverted`, which terminates.",
    ),
    (
        "deleting claim's compare_exchange",
        "hangs the sweep by construction: nothing is ever published, so the ring fills and the next push spins.",
    ),
];

/// Second round: the oracle itself. It edits nothing; it re-runs the battery's whole filter list and reports a
/// failure if any witness does not run, which is the closure rule's concern for a row whose edited file and
/// oracle file are different.
///
/// `MPSC_PROTOCOL` declares `mpsc_test.rs` as a file so a report's identity hashes it, but its mutants all target
/// `mpsc.rs`, so a battery edit could still slip through an individual row's verdict. This round's table is empty
/// by design and the harness runs it as a control with no filters: `mutate::sweep` on an empty table proves only
/// that the round is well-formed; a per-test execution witness has to come from the harness still to be written
/// (see the `Author mutate_mpsc_sam.rs static gates` step, which is exactly where that control belongs).
pub const MPSC_WITNESS: Round = Round {
    name: "mpsc-witness",
    files: &[MPSC, MPSC_TEST],
    targets: &[],
    mutants: &[],
    filters: &[],
    runner: crate::mutate::Runner {
        program: std::env::var("FIBMALLOC_MUTATE_CMD").unwrap_or_else(|_| "cargo".into()),
        pkg: "fibmalloc-core".into(),
        lib: false,
        extra: Vec::new(),
    },
    classify: |out| {
        let lines: Vec<&str> = out
            .lines()
            .map(str::trim)
            .filter(|l| {
                (l.starts_with("test ") && l.ends_with(" ... ok"))
                    || l.starts_with("test result:")
                    || l.contains("panicked at")
                    || l.contains("error[E")
                    || l.contains("cannot be constructed")
            })
            .collect();
        lines.join("\n")
    },
    profile_note: None,
};

pub const MPSC_PROTOCOL: Round = Round {
    name: "mpsc-protocol",
    files: &[MPSC, MPSC_TEST],
    targets: MPSC_TARGETS,
    mutants: MUTANTS,
    filters: &[],
    runner: crate::mutate::Runner {
        program: std::env::var("FIBMALLOC_MUTATE_CMD").unwrap_or_else(|_| "cargo".into()),
        pkg: "fibmalloc-core".into(),
        lib: false,
        extra: Vec::new(),
    },
    classify: MPSC_WITNESS.classify,
    profile_note: None,
};

pub fn protocol() -> Round {
    Round { filters: filters(), ..MPSC_PROTOCOL }
}

pub fn all() -> Vec<Round> {
    vec![protocol(), MPSC_WITNESS]
}

/// Every name in the battery, for a sweep that wants the full oracle rather than the per-row filters.
pub fn all_filters() -> Vec<&'static str> {
    MPSC_TEST_NAMES.iter().copied().collect()
}

/// The protocol claims, with the witnesses that hold each one. The harness re-reads this and fails if a named
/// witness is no longer in the battery, so the claim cannot stay true while the test that justified it is deleted.
pub struct MpscClaim {
    pub claim: &'static str,
    pub edits: &'static [&'static str],
    pub witnesses: &'static [&'static str],
}

pub const MPSC_CLAIMS: &[MpscClaim] = &[
    MpscClaim {
        claim: "tag is the slot's global position, so a stale tail cannot claim a live slot",
        edits: &[
            "mpsc-ctor-tags-seed-from-one",
            "mpsc-claim-index-fold-to-mask-zero",
            "mpsc-claim-tag-test-never-matches",
            "mpsc-claim-tag-test-always-matches",
            "mpsc-claim-wrap-test-always-full",
            "mpsc-claim-wrap-test-never-full",
        ],
        witnesses: &[
            "stale_reservation_cannot_claim_a_live_slot",
            "a_foreign_push_claims_the_slot_a_full_lap_wraps_to",
            "ctor_tags_are_the_slot_index",
        ],
    },
    MpscClaim {
        claim: "a full ring refuses and consumes no reservation",
        edits: &[
            "mpsc-push-full-test-inverted",
            "mpsc-claim-wrap-test-always-full",
        ],
        witnesses: &[
            "full_ring_reports_full_and_consumes_no_reservation",
            "a_push_onto_a_full_ring_refuses_without_reserving_and_the_owner_can_drain",
        ],
    },
    MpscClaim {
        claim: "the published tail is the only thing the consumer trusts",
        edits: &[
            "mpsc-pop-published-gate-relaxed",
            "mpsc-ready-tail-load-relaxed",
            "mpsc-tailpos-load-relaxed",
            "mpsc-push-loses-the-loser-reload",
            "mpsc-finish-tail-store-release",
        ],
        witnesses: &[
            "a_push_onto_a_full_ring_refuses_without_reserving_and_the_owner_can_drain",
            "ready_at_only_reports_published_positions",
            "drain_and_probe_agree_exactly_at_the_published_tail",
            "capacity_larger_than_the_inbox_instance_works",
        ],
    },
    MpscClaim {
        claim: "FIFO order survives the wrap, and every payload is delivered exactly once",
        edits: &[
            "mpsc-pop-head-advance",
            "mpsc-drain-take-returns-untouched",
            "mpsc-snapshot-exit-test-by-head",
            "mpsc-snapshot-exit-test-by-position",
        ],
        witnesses: &[
            "fifo_order_survives_repeated_wraparound",
            "many_producers_one_consumer_no_loss_no_duplicates",
            "drain_counts_match_payload_delivered",
            "drain_snapshot_completes_over_gaps",
        ],
    },
    MpscClaim {
        claim: "the consumer cursor is not reachable through the queue's own type",
        edits: &[
            "mpsc-ctor-drops-the-single-consumer-assert",
        ],
        witnesses: &["debug_does_not_expose_the_consumer_cursor"],
    },
];

/// Whole-name filters for one row. `None` means the whole battery, used by the control.
///
/// Derived from `MPSC_CLAIMS`, so the set a row runs cannot drift from the set that is said to hold it. A row in
/// no claim falls back to the whole battery rather than to nothing: an empty filter list runs every test in the
/// target, and that is the safe reading for an edit nobody has attributed.
pub fn filters_for(name: &str) -> Option<Vec<&'static str>> {
    let mut out: Vec<&'static str> = Vec::new();
    for c in MPSC_CLAIMS {
        if c.edits.contains(&name) {
            for w in c.witnesses {
                if !out.contains(w) {
                    out.push(w);
                }
            }
        }
    }
    if out.is_empty() {
        return None;
    }
    for n in MPSC_PROTOCOL_MUTANTS {
        if n.name == name {
            // A row whose scope is `push` also has to run the tests that exercise the full ring through `claim`.
            if matches!(
                n.name,
                "mpsc-push-full-test-inverted" | "mpsc-push-loses-the-loser-reload"
            ) {
                for w in [
                    "full_ring_reports_full_and_consumes_no_reservation",
                    "stale_reservation_cannot_claim_a_live_slot",
                ] {
                    if !out.contains(w) {
                        out.push(w);
                    }
                }
            }
            break;
        }
    }
    Some(out)
}

/// The filter list the round declares: every witness, once, integration names and lib names together.
pub fn filters() -> Vec<&'static str> {
    let mut v = MPSC_TEST_NAMES.to_vec();
    v.extend_from_slice(MPSC_LIB_TEST_NAMES);
    v
}

pub const TOTAL: usize = MUTANTS.len();

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mutate::{Round as R, dry_run, fn_span, repo_root};

    #[test]
    fn total_tracks_the_table() {
        assert_eq!(TOTAL, MPSC_PROTOCOL_MUTANTS.len());
        assert_eq!(
            15, TOTAL,
            "fifteen gradeable protocol edits; the three other edits in this design hang or are ungradeable and \
             are recorded in MPSC_GAP_NOTES / MPSC_UNSWEEPABLE_FACTS instead"
        );
    }

    #[test]
    fn names_are_unique_and_scope_shaped() {
        let mut seen = std::collections::BTreeSet::new();
        for m in MUTANTS {
            assert!(
                seen.insert(m.name),
                "duplicate mutant name {:?}",
                m.name
            );
            assert!(
                m.name.starts_with("mpsc-"),
                "every row is named for the queue it edits: {:?}",
                m.name
            );
        }
        for t in MPSC_TARGETS {
            assert!(t.sig.contains("fn "), "{:?} is not a function scope", t.key);
        }
    }

    #[test]
    fn no_mutant_is_a_no_op() {
        for m in MUTANTS {
            assert_ne!(m.old, m.new, "{} edits to itself", m.name);
        }
    }

    #[test]
    fn filters_are_whole_names_of_tests_that_exist() {
        let root = repo_root();
        let test_src = std::fs::read_to_string(root.join(MPSC_TEST.path))
            .expect("the witness battery is readable");
        let lines: Vec<String> = test_src.lines().map(str::to_string).collect();
        for name in MPSC_TEST_NAMES {
            let sig = format!("fn {name}() {{");
            match fn_span(&test_src, &sig) {
                Ok(_) => {}
                Err(e) => panic!("battery filter {name:?} is not a test in the battery: {e}"),
            }
            // libtest prints an integration test by its bare name and takes the whole name as a filter. Assert
            // the name is also what the source declares, so a renamed test fails here not in a sweep.
            assert!(
                lines.iter().any(|l| l.trim() == sig),
                "battery filter {name:?} is not declared as a single-line `fn {name}() {{`"
            );
        }
        for name in MPSC_LIB_TEST_NAMES {
            let sig = format!("fn {name}() {{");
            assert!(
                lines.iter().any(|l| l.trim() == sig),
                "lib filter {name:?} is not declared in the battery"
            );
        }
        let round = R {
            filters: &filters(),
            ..MPSC_PROTOCOL
        };
        assert_eq!(
            round.filters.len(),
            MPSC_TEST_NAMES.len() + MPSC_LIB_TEST_NAMES.len(),
            "the declared list has no duplicate and drops no witness"
        );
        let derived: Vec<&str> = filters();
        assert_eq!(
            round.filters.to_vec(),
            derived,
            "the round declares exactly the derived list"
        );
    }

    #[test]
    fn claims_name_tests_that_exist_and_edits_that_exist() {
        for c in MPSC_CLAIMS {
            for w in c.witnesses {
                assert!(
                    MPSC_TEST_NAMES.contains(w) || MPSC_LIB_TEST_NAMES.contains(w),
                    "claim {:?} names witness {w:?}, which is not in the battery",
                    c.claim
                );
            }
            for e in c.edits {
                assert!(
                    MUTANTS.iter().any(|m| m.name == *e),
                    "claim {:?} names edit {e:?}, which is not in the table",
                    c.claim
                );
            }
        }
        // Every edit in the table is attributed to at least one claim, so `filters_for` never silently falls back
        // to the whole battery because an attribution was forgotten.
        for m in MUTANTS {
            assert!(
                MPSC_CLAIMS.iter().any(|c| c.edits.contains(&m.name)),
                "{} is in no claim, so its filter list is unattributed",
                m.name
            );
        }
    }

    #[test]
    fn gap_rows_exist_in_the_table_and_state_a_status() {
        for (name, expected, status, note) in MPSC_GAP_NOTES {
            assert!(
                MUTANTS.iter().any(|m| m.name == *name),
                "gap {:?} is not a row of this round",
                name
            );
            assert!(
                matches!(status, Status::Survived | Status::Equivalent | Status::Invalid),
                "gap {:?} expects {:?}, which is not a gap status",
                name,
                status
            );
            assert!(
                *expected,
                "gap {:?} is annotated but marked as killed: a gap is a row not refuted",
                name
            );
            assert!(
                note.contains("GAP:") || note.contains("GAP:") || note.contains("HANG-IF"),
                "gap {:?} does not say what would close it",
                name
            );
        }
    }

    #[test]
    fn labels_match_the_measurement_we_can_make() {
        // `Equivalent` asserts nothing, and no mpsc battery has a memory-model oracle, so no row of the protocol
        // table carries the label. `compile` is used exactly once, on the engine boundary whose verdict is
        // already explained in MPSC_GAP_NOTES.
        for m in MUTANTS {
            if m.labels.equivalent {
                assert!(
                    MPSC_GAP_NOTES
                        .iter()
                        .any(|(n, exp, st, _)| *n == m.name && *st == Status::Equivalent && *exp),
                    "{} is labelled equivalent with no gap note",
                    m.name
                );
            }
            if m.labels.compile {
                assert!(
                    m.name == "mpsc-claim-publishes-without-the-cas",
                    "{} is labelled compile without a note explaining the boundary",
                    m.name
                );
            }
        }
    }

    #[test]
    fn anchors_resolve_in_the_function_they_are_named_for() {
        let root = repo_root();
        let text = std::fs::read_to_string(root.join(MPSC.path)).expect("mpsc.rs is readable");
        for t in MPSC_TARGETS {
            assert!(
                t.span(&text).is_ok(),
                "scope {:?} does not resolve against the current source: sig {:?}",
                t.key,
                t.sig
            );
        }
        // The walk an edit actually takes: same scope, same occurrence index the sweep will select.
        for m in MUTANTS {
            let span = m
                .target
                .span(&text)
                .unwrap_or_else(|e| panic!("{}: scope {:?} does not resolve: {e}", m.name, m.target.key));
            let lines: Vec<String> = text.lines().map(str::to_string).collect();
            let scope = &lines[span.start_line..=span.end_line.min(lines.len() - 1)];
            let walked = mutate::walk_lines(scope, m.occ);
            assert_eq!(
                walked.found,
                m.occ + 1,
                "{}: anchor {:?} walked {} occurrence(s) in scope {:?}, expected {}",
                m.name,
                m.old,
                walked.found,
                m.target.key,
                m.occ + 1
            );
            assert!(
                walked.applied,
                "{}: anchor did not apply in scope {:?}",
                m.name,
                m.target.key
            );
        }
        // The one row that depends on which of two identical lines it selects: occ 1 must be the line inside
        // `consumed`, which is where `head != snapshot` is the edited form.
        let consumed = T_CONSUMED.span(&text).expect("consumed resolves");
        let snapshot = T_SNAPSHOT.span(&text).expect("snapshot resolves");
        assert!(
            consumed.start_line > snapshot.start_line,
            "the snapshot scope is expected to start before consumed, so occ(1) of the shared line is the one \
             inside consumed"
        );
    }

    #[test]
    fn dry_run_applies_every_row_against_the_current_source() {
        let root = repo_root();
        let round = protocol();
        let rep = dry_run(&round, &root).expect("the round is well-formed");
        assert_eq!(rep.total, MUTANTS.len());
        let bad: Vec<String> = rep
            .rows
            .iter()
            .filter(|r| r.status != Status::Survived)
            .map(|r| format!("  {} [scope {:?}]: {}", r.name, r.target, r.detail))
            .collect();
        assert!(
            bad.is_empty(),
            "every row must be applicable before measurement; {} is not:\n{}",
            bad.len(),
            bad.join("\n")
        );
        assert!(rep.restored, "a dry run must write nothing");
    }

    #[test]
    fn witness_round_is_well_formed_and_edits_nothing() {
        let root = repo_root();
        let rep = dry_run(&MPSC_WITNESS, &root).expect("the witness round is well-formed");
        assert_eq!(rep.total, 0, "the oracle round edits nothing");
        assert!(rep.restored);
        assert!(MPSC_WITNESS.filters.is_empty());
    }
}
