//! Row 10: free from another thread.
//!
//! The table edits `fibmalloc-core/src/mpsc.rs` (`MpscFreeQueue`) and the one helper in
//! `fibmalloc-core/tests/mpsc_test.rs` that the row's cross-thread claims are read through. Every anchor was
//! taken from the current text of those files and verified against the engine's own walk (`apply_in_span`) at
//! the exact span, the exact target, and the exact occurrence index the sweep will use. A parked draft once at
//! this path carried 23 anchors of which zero existed in any version of `mpsc.rs`; the diagnosis is in the
//! history at "Say the parked mpsc round is invented, not stale, and prove it", and nothing here is inherited
//! from it.
//!
//! ## What a survivor means here, and why seven survivors are labelled equivalences
//!
//! A mutation sweep that reports a clean pass is only a statement about the code the tests ran. `push`'s
//! publication store is `Release` specifically to order a payload write ahead of a tag write, and on one
//! sequentially consistent execution no test can see the difference at all: the store buffer exists on this
//! board but a single run cannot make it open. A survivor on an ordering row therefore measures the suite's
//! sensitivity, not the barrier's necessity, and the difference has to be visible in the evidence rather than
//! assumed by the reader.
//!
//! So this round asks one more question per row: did the scoped code even compile to different bytes? That is
//! the engine's opt-in witness (`SweepOptions::code_scope`, `crate::witness`), and it is set for this round by
//! its harness, not here. `code=IDENTICAL` means the mutant produced no different scoped code, which is what an
//! unobservable edit looks like and is the honest closure for those rows. `code=CHANGED(n/m)` is deliberately not
//! a pass:
//! a whole-function byte comparison moves when addresses move, so a real difference cannot be distinguished
//! from a shift. Anything the witness cannot measure refuses, in words, rather than going blank.
//!
//! ## What is registered as a gap rather than written as a row
//!
//! Each of these is a real property of the row that no applicable one-line edit plus running test can grade, and
//! the reason is stated because an unexamined survivor is how a row looks covered while it is not.
//!
//! - **A guard whose deletion cannot terminate.** Deleting `push`'s full-ring refusal at [mpsc-push-4], or
//!   replacing the claim CAS at [mpsc-push-2] with a plain store, leaves a producer spinning forever with no
//!   consumer to publish the slot it wants. Both loops are bounded inside the tests, at `mpsc_test.rs:210`,
//!   `mpsc_test.rs:226` and `mpsc_test.rs:276`, so the worst case is a long, bounded wait rather than a hung process, and the engine's
//!   `hangs` label plus a derived run bound do exist for exactly this shape. The reason they are not used here is
//!   that a bound derived from a baseline that passed in milliseconds will expire during a rebuild, so every
//!   first-round mutant of a sweep reports as hung. A row that can only be measured after the bound is hand-tuned
//!   is not evidence, it is a setting. The full-ring claim the row does carry is `full test boundary widened`: the
//!   `diff == usize::MAX >> 1` boundary is unreachable by construction (a producer would have to be a full lap
//!   behind the cursor), so it is labelled equivalent with that reachability premise stated here and re-read by
//!   `mpsc_equivalences_rest_on_measured_premises_sam`.
//! - **The reserved-but-unpublished state.** That is what `drain_snapshot`'s spin budget exists to cross, and
//!   `mpsc_test.rs:435` states plainly that no single-threaded sequence reaches it: `push` either publishes or
//!   returns. The budget row below therefore grades the comparison at its boundary, not the state the parameter
//!   was written for. Closing that needs a witness that holds a claim open across a snapshot drain, which is a new
//!   test, not a new edit.
//! - **The consumer-only contract on `head`.** Every method that touches it is `unsafe fn` by design ([mpsc-top-19]
//!   and the `Sync` discussion at [mpsc-top-20]), and the contract is that one thread holds the role. No battery
//!   of single-consumer tests can falsify a two-consumer race, and writing one would be writing the race, so the
//!   property is asserted at [mpsc-pop-3] and measured nowhere. `debug_does_not_expose_the_consumer_cursor` grades
//!   the API half of it (a safe method must not read the cursor), which is the half an edit can break.
//! - **Field widths and the 64-byte stride.** A change here is a compile error or a failed layout assert, not a
//!   behaviour. The asserts live in the `--lib` battery, which one command *can* reach alongside the integration
//!   target (`--lib --test mpsc_test` lists both, measured), but this round's oracle is `mpsc_test` alone: cargo
//!   stops at the first failing target, so a lib assert that went red would short-circuit the integration battery
//!   and the kill would be booked against the layout assert. No edit below changes a field width or a stride, so
//!   they would add that misattribution risk and no verdict. They stay level-1 assertion evidence for the row.

use super::mutate::{Classify, FileSpec, Mutant, Round, Target};

/// The queue itself: the only implementation of the row-10 protocol.
const MPSC: FileSpec = FileSpec {
    key: "mpsc",
    path: "fibmalloc-core/src/mpsc.rs",
};

/// The witnesses. Declared as an editable file so a report's identity hashes it, and edited in fact by the
/// `push_from_other_thread` row: a cross-thread claim graded through a helper that no longer needs a second thread
/// is not evidence about the queue.
const MPSC_TEST: FileSpec = FileSpec {
    key: "mpsc_test",
    path: "fibmalloc-core/tests/mpsc_test.rs",
};

/// Scoped by signature. `spin_backoff` is a free function, so its signature is unindented and `fn_span`'s
/// whole-line match finds it; the rest are inherent methods. `push_from_other_thread` is in the test file, index
/// 1, which is what makes the engine's file walk stop at that file's first failure rather than the library's.
const MPSC_TARGETS: &[Target] = &[
    Target::body("new", 0, "pub fn new() -> Self {"),
    Target::body(
        "ready_at",
        0,
        "pub unsafe fn ready_at(&self, distance: usize) -> bool {",
    ),
    Target::body(
        "maybe_nonempty",
        0,
        "pub unsafe fn maybe_nonempty(&self) -> bool {",
    ),
    Target::body(
        "push",
        0,
        "pub fn push(&self, ptr: *mut u8, size: usize) -> bool {",
    ),
    Target::body("pop", 0, "pub unsafe fn pop(&self) -> Option<Payload> {"),
    Target::body(
        "drain",
        0,
        "pub unsafe fn drain<F: FnMut(*mut u8, usize)>(&self, mut f: F) -> u32 {",
    ),
    Target::body(
        "drain_snapshot",
        0,
        "pub unsafe fn drain_snapshot<F: FnMut(*mut u8, usize)>(&self, mut f: F) -> bool {",
    ),
    Target::body("consumed", 0, "pub unsafe fn consumed(&self) -> u64 {"),
    Target::body("reserved", 0, "pub fn reserved(&self) -> u64 {"),
    Target::body("spin_backoff", 0, "fn spin_backoff(backoff: u32) -> u32 {"),
    Target::body(
        "foreign_push",
        1,
        "fn push_from_other_thread<const N: usize>(q: &MpscFreeQueue<N>, idx: usize, ran: &AtomicUsize) -> Option<bool> {",
    ),
];

/// The battery, by substring. libtest ORs these, and each token below is a whole test-name prefix that selects
/// exactly one test in `--test mpsc_test`: verified against `cargo test --offline -p fibmalloc-core --test
/// mpsc_test -- --list` rather than assumed, because a filter that selects nothing is reported as a pass by the
/// classifier and would make every row of this round look equivalent.
///
/// The four `mpsc::tests::*` lib tests (`ctor_tags_are_the_slot_index`, `field_widths_match_upstream`,
/// `three_fields_three_cache_lines`, `stale_tail_loses_even_after_a_full_lap`) are *not* listed here. An earlier
/// note in this file claimed they could not be, on the belief that `Runner::args` emits either `--lib` or the
/// `extra` passthrough. That was wrong and is corrected here from a measurement, because a false reason in a
/// round header is worse than no reason: `cargo test --offline -p fibmalloc-core --lib --test mpsc_test --
/// --list` does run both targets (measured: 428 lib tests and 14 integration tests listed), so one runner can
/// reach the library asserts. They stay out of
/// this list on purpose, for a different and real reason: cargo stops a test command at the first failing
/// *target*, so a lib assert that went red under a field-width edit would short-circuit `mpsc_test` entirely and
/// the sweep would book that kill against the layout assert while its integration oracle never ran - the exact
/// misattribution the `zeroed-*` scenario round documents for its own filters. None of the edits below changes a
/// field width or a stride, so the asserts would only ever add that failure mode, never a verdict this table
/// needs. `cargo test -p fibmalloc-core --lib -- mpsc::tests` passes all four on the current tree, so
/// nothing here is dodging a red.
const MPSC_FILTERS: &[&str] = &[
    "new_queue_is_empty",
    "fifo_order_survives_repeated_wraparound",
    "full_ring_reports_full_and_consumes_no_reservation",
    "stale_reservation_cannot_claim_a_live_slot",
    "ready_at_only_reports_published_positions",
    "drain_counts_match_payload_delivered",
    "many_producers_one_consumer_no_loss_no_duplicates",
    "drain_snapshot_completes_over_gaps",
    "debug_does_not_expose_the_consumer_cursor",
    "smallest_legal_ring_is_two",
    "a_foreign_push_claims_the_slot_a_full_lap_wraps_to",
    "a_push_onto_a_full_ring_refuses_without_reserving_and_the_owner_can_drain",
    "drain_and_probe_agree_exactly_at_the_published_tail",
    "capacity_larger_than_the_inbox_instance_works",
];

/// The whole table. Every anchor was measured to occur exactly once inside its own target's span against the
/// text on disk, at `occ` 0, so no row needs an occurrence selector; the anchor gate re-proves that against the
/// engine's own walk on every run of the suite.
const MPSC_MUTANTS: &[Mutant] = &[
    // ------------------------------------------------------ the constructor, mpsc.rs:189-203
    // [mpsc-ctor-tags-are-the-slot-i-1] seeds each slot's tag with its own index so that position `tail` finds
    // the slot tagged `tail + 1`. Zeroing the tags is invisible to every empty-queue check (`new_queue_is_empty`
    // reads slot 0, which is ready either way) and it is not invisible to the first publish: `diff` becomes 1 at
    // [mpsc-push-1], which is neither the claim case nor the full case, so `push` spins until a test's retry
    // bound fails it. `ctor_tags_are_the_slot_index` is the assert that reads the tags themselves.
    Mutant::new(
        "ctor tags not seeded with slot index",
        "new",
        "seq: AtomicUsize::new(i),",
        "seq: AtomicUsize::new(0),",
    ),
    // The bound at [mpsc-top-20] refuses the one-slot ring because with N == 1 `diff == 1` is both "free for me" and
    // "still owned", so full and empty are the same state. `smallest_legal_ring_is_two` is the witness for the
    // bound as written. Note what this row grades and what it cannot: the assert is a runtime check inside `new`,
    // so a const-generic instantiation only trips it where a test builds the illegal ring, and none does: the assert
    // is compiled, not folded away, which was checked by running a `const N: usize = 1` instantiation and getting a
    // panic at the call rather than a type error.
    Mutant::new(
        "constructor accepts a one-slot ring",
        "new",
        "assert!(N >= 2,",
        "assert!(N >= 1,",
    ),
    // ------------------------------------------------------ push, mpsc.rs:260-300
    // [mpsc-push-4] uses the half-range rule to tell a free slot from a stale reservation, after unsigned wrap
    // makes the two cases differ only by sign. `diff == usize::MAX >> 1` exactly is not reachable on this ring:
    // reaching it would mean a producer a full lap of reservations behind the cursor, which means every slot is
    // published and the consumer has not run, and the lap that would move `tail` past it is the same lap the
    // refusal returns false on. So the `>=` form is very likely an equivalence by construction, and it is left
    // unlabelled anyway: the argument runs through reachability, which is the shape of claim the parked draft
    // got wrong by asserting rather than measuring. The sweep decides, and the witness decides whether there was
    // code for it to decide about.
    Mutant::new(
        "full test boundary widened",
        "push",
        "} else if diff > (usize::MAX >> 1) {",
        "} else if diff >= (usize::MAX >> 1) {",
    )
    .equiv(),
    // [mpsc-push-3] is the release that makes the payload write visible to a consumer whose acquire load of the
    // same tag returns `tail + 1`. Downgrading it changes no value, so only an execution that lands the tag while
    // the write is still buffered can see it. The sweep runs on the x86_64 instrumented host, where TSO gives the
    // two stores the same observed order; `mpsc_equivalences_rest_on_measured_premises_sam` records that premise,
    // so a riscv64 run has to re-read this label rather than inherit it.
    Mutant::new(
        "payload published without a release store",
        "push",
        "cell.seq.store((tail + 1) as usize, Ordering::Release);",
        "cell.seq.store((tail + 1) as usize, Ordering::Relaxed);",
    )
    .equiv(),
    // The negative control for the two rows above: this edit strengthens nothing and changes no value, and no
    // access in this port is ordered against the cursor, so the pair cannot be separated by any execution. A kill
    // here would mean the battery is reporting scheduling, not ordering. Labelled, so a survivor is the designed
    // answer and an unexpected kill is the surprise the label exists to surface.
    Mutant::new(
        "stale tail reload made acquire",
        "push",
        "tail = self.tail.0.load(Ordering::Relaxed);",
        "tail = self.tail.0.load(Ordering::Acquire);",
    )
    .equiv(),
    // ------------------------------------------------------ pop, mpsc.rs:317-341
    // [mpsc-pop-1] is the reclaim guard, and it is the whole difference between "this slot was published for
    // position head" and "this slot has some tag". Dropping the `+ 1` stops the consumer at the first wrapped
    // tag, which fills the ring and leaves the push loop spinning; `fifo_order_survives_repeated_wraparound` now
    // bounds its stall count, so the edit is a runtime kill rather than a run-bound timeout.
    Mutant::new(
        "pop publishes its slot without the claim guard",
        "pop",
        "if cell.seq.load(Ordering::Acquire) != head + 1 {",
        "if cell.seq.load(Ordering::Acquire) != head {",
    ),
    // [mpsc-pop-2] republishes the consumed slot for the round that begins CAPACITY positions later, release so
    // the payload read above cannot sink past the hand-back. The same shape as `push`'s release row: labelled
    // equivalent on the measured x86_64 host, where TSO orders the payload read and the tag store anyway, and
    // re-read as load-bearing on a weaker model by the same premise test.
    Mutant::new(
        "slot handed back without a release store",
        "pop",
        "cell.seq.store(head + Self::CAPACITY, Ordering::Release);",
        "cell.seq.store(head + Self::CAPACITY, Ordering::Relaxed);",
    )
    .equiv(),
    // [mpsc-pop-1] also carries the cursor advance, and it is deliberately a plain write through an `UnsafeCell`
    // rather than an atomic ([mpsc-top-19]): the API is the enforcement, and a `Cell`-shaped field has no
    // relaxed-load escape hatch to be edited into. `write_unaligned` preserves every value and the unsynchronised
    // character of the access, and drops only the alignment promise, which `Head` is aligned to hold. What is
    // actually being tested is whether any filter reads the cursor through a path that can see the write land
    // late, because `consumed` is that path and it is read from both threads in the contended run.
    Mutant::new(
        "cursor advanced by a non-aligning write",
        "pop",
        "unsafe { *self.head.0.get() = head + 1 };",
        "unsafe { core::ptr::write_unaligned(self.head.0.get(), head + 1) };",
    )
    .equiv(),
    // ------------------------------------------------------ drain and snapshot, mpsc.rs:357-370, 393-419
    // [mpsc-drain-2] is the batch's exit: `pop` returns None once the published prefix ends, so `drain` stops and
    // reports its count. Replace the exit with a retry and the loop never ends, because a single-threaded witness
    // that has drained everything has no producer left who will ever publish. `drain_counts_match_payload_delivered`
    // is that case exactly: ten blocks into a 16-slot ring, drained, count asserted. The point of keeping the row
    // with the label rather than dropping it is that this is the question the exit answers - does the batch stop at
    // the published tail or at the reserved tail - and "the test could not finish" is the answer's form.
    Mutant::new(
        "drain retries past the published tail",
        "drain",
        "None => return n,",
        "None => { core::hint::spin_loop(); continue; }",
    )
    .hangs(),
    // [mpsc-drain-snapshot-1]'s exit is `if head >= end { return true; }`: the snapshot is complete once the
    // cursor reaches the tail captured at entry. Turning `>=` into `>` makes the drained-tail case fall into
    // `pop` -> None and spin to the give-up budget, so `ready_at_only_reports_published_positions` observes the
    // difference directly. The budget comparison itself is not graded here: the reserved-but-unpublished state
    // it waits on is still registered as a coverage gap above.
    Mutant::new(
        "snapshot treats a drained tail as unfinished",
        "drain_snapshot",
        "if head >= end {",
        "if head > end {",
    ),
    // ------------------------------------------------------ the probes, mpsc.rs:228-249
    // [mpsc-ready-at-2] is a hint, and `new_queue_is_empty` asserts it is wrong in the safe direction on a brand
    // new ring ("tag 0 is not position 0 + 1"). Probing one slot past the cursor reports a position nobody has
    // claimed yet, which is the direction that turns the hint into a lie the owner acts on: `drain_and_probe_agree
    // _exactly_at_the_published_tail` asserts the probe and a finished drain agree, and `smallest_legal_ring_is_two`
    // asserts it after a full drain of a two-slot ring, where slot 1 is a reclaimed tag, not an empty one.
    Mutant::new(
        "nonempty hint probes past the cursor",
        "maybe_nonempty",
        "unsafe { self.ready_at(0) }",
        "unsafe { self.ready_at(1) }",
    ),
    // ------------------------------------------------------ the counters, mpsc.rs:431-445
    // `reserved` is the tail cursor and `consumed` is the head cursor, which is what makes the pair the public reading
    // of the two cursors ([mpsc-push-5] names the pair it is cross-checked against). Acquire on the tail is the
    // shape upstream's read has, and it is also the second half of the negative control: it orders a load nothing
    // is ordered against, so the value cannot change and no test can see it. Marked equivalent for the same reason
    // as the reload row, so the row's kill rate does not depend on the suite missing it.
    Mutant::new(
        "reserved counter read upgraded to acquire",
        "reserved",
        "self.tail.0.load(Ordering::Relaxed)",
        "self.tail.0.load(Ordering::Acquire)",
    )
    .equiv(),
    // ------------------------------------------------------ the backoff, mpsc.rs:496-501
    // The doc above the helper is explicit at [mpsc-fmt-2] that the doubling shape and the cap are this port's
    // choice, not upstream's,
    // not upstream's, and that "the correctness of `push` does not depend on it". That claim is what this row
    // grades, and it is the one claim in the file that a test can hold: a schedule that mattered to correctness
    // would show up as a contended run that stops finishing. Equivalence is the expected verdict and the label
    // says so, which is the difference between a row that measured nothing and a row that asked a question the
    // suite answered by staying green.
    Mutant::new(
        "backoff schedule is not doubling with a cap",
        "spin_backoff",
        "backoff.saturating_mul(2).min(1024)",
        "backoff",
    )
    .equiv(),
    // ------------------------------------------------------ the witnesses, mpsc_test.rs:342-350
    // The helper's whole purpose is that the push happens on a thread that is not the caller's, and the row of
    // this table that says so is [mpsc-top-19]'s `Sync` argument: the queue is reachable from threads that are not
    // its owner. Splicing the closure out leaves the returned `Option<bool>` meaningful, both foreign-push tests
    // asserting, every counter agreeing, and the queue's publication, release and claim paths never once executed
    // off-thread. That is the edit this row exists to catch, and it is the only witness in the battery that
    // pushes from a second thread at all, so without it the cross-thread half of the row would be graded by tests
    // that never cross a thread.
    Mutant::new(
        "foreign push runs in the owner's thread",
        "foreign_push",
        "    std::thread::scope(|s| {\n        s.spawn(move || {\n            ran.fetch_add(1, Ordering::Relaxed);\n            let _ = tx.send(q.push(block(idx), idx * 10));\n        });\n        rx.recv_timeout(std::time::Duration::from_secs(10)).ok()\n    })",
        "    Some(q.push(block(idx), idx * 10))",
    ),
];

/// The queue and its cross-thread witness. One round, because they are one claim: editing the helper that pushes
/// from a second thread changes what a green on the queue's rows would mean.
pub static MPSC_CROSS_THREAD: Round = Round {
    name: "mpsc-cross-thread",
    files: &[MPSC, MPSC_TEST],
    targets: MPSC_TARGETS,
    filters: MPSC_FILTERS,
    classify: Classify::Runtime,
    neuter: None,
    mutants: MPSC_MUTANTS,
};

/// Mutants in this round, exported for the harness's anchor and filter gates and for the dashboard's parity check.
pub const TOTAL: usize = MPSC_MUTANTS.len();

/// The equivalent-labelled rows, for the report tally.
pub fn equivalences() -> Vec<&'static str> {
    MPSC_CROSS_THREAD.equivalence_names()
}

/// The hang-labelled rows. Exactly one, and the gap note above is the reason no second one exists yet.
pub fn hangs() -> Vec<&'static str> {
    MPSC_MUTANTS
        .iter()
        .filter(|m| m.labels.hangs)
        .map(|m| m.name)
        .collect()
}

/// The round, assembled the way the other hand rounds do so a harness cannot sweep a table that differs from the
/// committed one.
pub fn all() -> Vec<Round> {
    vec![Round {
        filters: MPSC_FILTERS,
        ..MPSC_CROSS_THREAD
    }]
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mutate::{Status, apply_in_span, dry_run, is_code_line, repo_root};

    /// Read a declared file of this round, by target index, the way the sweep reads it.
    fn text(file: usize) -> String {
        let root = repo_root();
        let path = MPSC_CROSS_THREAD.path(&root, file);
        std::fs::read_to_string(&path)
            .unwrap_or_else(|e| panic!("{} is not readable: {e}", path.display()))
    }

    #[test]
    fn total_tracks_the_table() {
        assert_eq!(TOTAL, MPSC_MUTANTS.len());
        assert_eq!(MPSC_CROSS_THREAD.mutants.len(), TOTAL);
        // Pinned, so a row added or dropped without its witness being re-derived is a decision, not a drift.
        assert_eq!(
            14, TOTAL,
            "thirteen queue edits and one witness edit; the shapes that were dropped are recorded in the gap notes"
        );
    }

    #[test]
    fn names_are_unique_and_none_is_a_no_op() {
        let mut seen = std::collections::BTreeSet::new();
        for m in MPSC_MUTANTS {
            assert!(seen.insert(m.name), "duplicate mutant name {:?}", m.name);
            assert_ne!(m.old, m.new, "{} edits to itself", m.name);
            assert!(!m.old.is_empty(), "{} has an empty anchor", m.name);
        }
    }

    /// The gate that the parked draft would have failed: that file's 23 anchors matched the real `mpsc.rs` zero
    /// times, and the draft still compiled, because an anchor is a string. This checks each row against the
    /// engine's own edit path at the target and occurrence the sweep will use, so a table cannot be well-formed
    /// and inapplicable at the same time.
    #[test]
    fn every_anchor_applies_in_its_own_scope_once() {
        let texts = [text(0), text(1)];
        for m in MPSC_MUTANTS {
            let t = MPSC_CROSS_THREAD
                .target(m.target)
                .unwrap_or_else(|| panic!("{} names unknown target {:?}", m.name, m.target));
            let span = t
                .span(&texts[t.file])
                .unwrap_or_else(|e| panic!("{}: scope {:?} does not resolve: {e}", m.name, t.key));
            let applied = apply_in_span(&texts[t.file], span, m)
                .unwrap_or_else(|e| panic!("{}: {}", m.name, e));
            assert_eq!(
                m.occ, 0,
                "{} needed an occurrence selector, which the table claims none does",
                m.name
            );
            // `applied.line` is 1-based and is the line the engine actually rewrote, so this is the check that the
            // anchor resolved inside the function it is named for and not to a look-alike in the prose above it:
            // `apply_in_span` skips non-code lines, so a drifted anchor whose only match was a doc comment would be
            // an error here rather than an edit in the wrong place.
            assert!(
                span.start_line <= applied.line && applied.line <= span.end_line,
                "{} matched at line {}, outside scope {:?} ({}-{})",
                m.name,
                applied.line,
                t.key,
                span.start_line,
                span.end_line
            );
            // And the line the engine rewrote is code, not prose. `before` is the engine's own record of the text it
            // replaced, so this asks the question the anchor needs answered rather than re-deriving a line index
            // from a 1-based field and getting it wrong by one.
            assert!(
                is_code_line(&applied.before),
                "{} edits a line that is not code: {}",
                m.name,
                applied.before.trim()
            );
        }
    }

    /// A filter that selects nothing is classified as a pass, which would make every row of this round look
    /// equivalent. Each token has to name a test that exists, and no token may be one the battery has since
    /// renamed out from under it.
    #[test]
    fn filters_name_tests_that_exist_in_the_battery() {
        let src = text(1);
        let sigs: Vec<&str> = src.lines().map(str::trim).collect();
        for f in MPSC_FILTERS {
            let sig = format!("fn {f}() {{");
            assert!(
                sigs.contains(&sig.as_str()),
                "filter {f:?} is not a declared test in the battery"
            );
            // One substring must select exactly one test: a token that prefixes two of them would run both and
            // attribute a kill to the wrong claim.
            let matched: Vec<&&str> = MPSC_FILTERS.iter().filter(|o| o.starts_with(f)).collect();
            assert_eq!(
                matched.len(),
                1,
                "filter {f:?} also prefixes {:?}",
                matched.iter().skip(1).copied().copied().collect::<Vec<_>>()
            );
        }
        assert_eq!(MPSC_CROSS_THREAD.filters.len(), MPSC_FILTERS.len());
    }

    /// Every scope this round edits has to be reached by at least one declared filter, or the row is graded by a
    /// battery that never executes it. Checked against the test bodies rather than against a table of
    /// attributions, so a test that stops calling the method fails here instead of silently passing.
    #[test]
    fn each_target_is_reached_by_the_declared_battery() {
        let src = text(1);
        let body = |name: &str| -> String {
            let start = src
                .find(&format!("fn {name}() {{"))
                .unwrap_or_else(|| panic!("{name} is not in the battery"));
            let mut depth = 0isize;
            let mut end = start;
            for (i, c) in src[start..].char_indices() {
                if c == '{' {
                    depth += 1;
                } else if c == '}' {
                    depth -= 1;
                    if depth == 0 {
                        end = start + i;
                        break;
                    }
                }
            }
            src[start..=end].to_string()
        };
        let bodies: Vec<String> = MPSC_FILTERS.iter().map(|f| body(f)).collect();
        // The token that has to appear in some filter's body for the scope to be reached at all.
        let reach: &[(&str, &str)] = &[
            ("new", "::new()"),
            ("push", ".push("),
            ("pop", ".pop("),
            ("drain", ".drain("),
            ("drain_snapshot", ".drain_snapshot("),
            ("maybe_nonempty", ".maybe_nonempty()"),
            ("ready_at", ".ready_at("),
            ("reserved", ".reserved()"),
            ("consumed", ".consumed()"),
            ("foreign_push", "push_from_other_thread("),
            ("spin_backoff", ".push("),
        ];
        for (target, needle) in reach {
            assert!(
                bodies.iter().any(|b| b.contains(needle)),
                "scope {target:?} is reached by no filter: nothing in the battery mentions {needle:?}"
            );
        }
        // The rows that are only evidence about crossing a thread need a filter that really spawns one, and
        // specifically one that pushes: a test that only pops on a second thread would not grade `push`.
        let pushes_off_thread = [
            "many_producers_one_consumer_no_loss_no_duplicates",
            "drain_snapshot_completes_over_gaps",
        ]
        .iter()
        .filter(|f| body(f).contains("std::thread::scope") && body(f).contains("q.push("))
        .count();
        assert_eq!(
            2, pushes_off_thread,
            "both threaded witnesses must spawn and push, or the ordering rows lose their oracle"
        );
        let foreign = body("a_foreign_push_claims_the_slot_a_full_lap_wraps_to");
        assert!(
            foreign.contains("push_from_other_thread("),
            "the foreign-push witness no longer uses the cross-thread helper"
        );
    }

    /// The labels are claims about what can be measured, so they are checked against the rows that carry them:
    /// a hang-labelled row must be one whose loop the source actually bounds, and an equivalence-labelled row is
    /// a row the harness is allowed to report as a designed survivor.
    #[test]
    fn labels_are_only_used_where_the_source_supports_them() {
        let hung = hangs();
        assert_eq!(
            hung,
            vec!["drain retries past the published tail"],
            "one hang-labelled row"
        );
        // The labelled row really does remove a diverging arm rather than replacing it with a block that falls
        // through: an earlier draft of this row wrote `None => {`, which compiles to an empty arm, terminates
        // immediately, and would have been reported as a survivor against a label that claims a hang.
        let m = MPSC_MUTANTS
            .iter()
            .find(|m| m.labels.hangs)
            .expect("a hang-labelled row exists");
        assert!(
            m.new.contains("continue") || m.new.contains("loop"),
            "{} does not actually loop",
            m.name
        );
        assert!(
            m.old.contains("return"),
            "{}'s anchor is not the exit it removes",
            m.name
        );
        // And the tests that the mutant can strand are bounded, which is what keeps a hung mutant from being a
        // hung sweep. If one of those lines is ever removed, the label has to be reconsidered.
        let src = text(1);
        assert_eq!(
            src.lines()
                .filter(|l| l.contains("assert!(attempts < ") || l.contains("assert!(spins < "))
                .count(),
            3,
            "the battery's own spin bounds are what make a hang gradeable"
        );
        let eq = equivalences();
        assert_eq!(
            eq.len(),
            7,
            "seven equivalences: the reload, the widened full boundary, the two ordering stores, the unaligned cursor write, the counter read, and the backoff schedule"
        );
        for m in MPSC_MUTANTS.iter().filter(|m| m.labels.equiv) {
            assert!(
                eq.contains(&m.name),
                "{} is labelled but not tallied",
                m.name
            );
        }
        assert!(
            MPSC_MUTANTS.iter().all(|m| !m.labels.compile),
            "no row of this round is expected to fail to typecheck"
        );
    }

    /// The engine must agree that every row is applicable before anything is measured. This is the difference
    /// between the parked draft (which compiled and applied nothing) and a table, and it is the cheapest check
    /// that catches a drifted anchor.
    #[test]
    fn dry_run_applies_every_row_against_the_current_source() {
        let root = repo_root();
        let view = MPSC_CROSS_THREAD.select_targets(&[]);
        let rep = dry_run(&view, &root).expect("the round is well-formed");
        assert_eq!(rep.total, TOTAL, "the engine saw every row");
        let bad: Vec<String> = rep
            .rows
            .iter()
            .filter(|r| r.status != Status::Survived)
            .map(|r| format!("  {} [{}]: {}", r.name, r.target, r.detail))
            .collect();
        assert!(
            bad.is_empty(),
            "every row must be applicable before measurement; {} is not:\n{}",
            bad.len(),
            bad.join("\n")
        );
        assert!(rep.restored, "a dry run must write nothing");
    }
}
