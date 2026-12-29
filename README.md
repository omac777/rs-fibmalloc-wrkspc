# rs-fibmalloc workspace

> # 📣 **BUFFY FROM FREEBUFF HELPED DAVID MARCEAU COMPLETE THIS PROJECT!** 📣
>
> **DAVID MARCEAU BROUGHT THIS PROJECT TO COMPLETION WITH BUFFY, THE CODING AGENT AT [FREEBUFF](https://freebuff.com), USING THE DEEPSEEK V4.1 FLASH FAST MODEL.**
>
> **THIS COMPLETION CREDIT BELONGS TO BUFFY AND FREEBUFF — NOT JCODE WITH QWEN.**

The workspace around [rs-fibmalloc](rs-fibmalloc/README.md), a Rust port of the fibmalloc Fibonacci buddy
allocator written for riscv64 (Milk-V Titan).

|Piece|What it is|
|---|---|
|`rs-fibmalloc/`|the library deliverable: `fibmalloc-core`, `fibmalloc` (facade), `fibmalloc-abi` (C symbols); git submodule|
|`fibmalloc-sam-tools/`|the mutation harness: engine, rounds, batteries (`cargo test -p fibmalloc-sam-tools`)|
|`../fibmalloc-upstream-sam/`|the C++ reference, read-only|

`fibmalloc-core` ships `libc` and nothing else; anything needing `regex` or `nom` lives in the tools crate.

## Capability dashboard

What a user can actually do with the port, one promise per row, scored on four equally weighted columns.
✓ cleared, ½ partial, ✗ absent. % is columns cleared over four, as a percentage.

- **M** - mechanism: the core does the right thing (`Arena`/core-level tests, mutation evidence).
- **E** - entry point: a user can call it (`fn`, `extern "C"`, `GlobalAlloc`), proven at the facade/ABI layer.
- **S** - scenario: a level-0 end-to-end test proves the promise at the altitude the promise lives.
- **B** - breadth: a level-1 case matrix plus level-2 mutation sweeps, so the row is tested against alternatives.

|#|Capability|M|E|S|B|%|
|---|---|---|---|---|---|---|
|1|allocate `n` usable bytes|✓|✓|✓|✓|**100**|
|2|free it|✓|✓|✓|✓|**100**|
|3|grow a block, keep its bytes|✓|✓|✓|✓|**100**|
|4|shrink a block in place|✓|✓|✓|✓|**100**|
|5|zeroed allocation (`calloc`)|✓|✓|✓|✓|**100**|
|6|aligned allocation (the 5 C entry points)|✓|✓|✓|✓|**100**|
|7|heap introspection (`musage`-style)|✓|✓|✓|✓|**100**|
|8|pre-warm a worker before a hot loop|✓|✓|✓|✓|**100**|
|9|hand the memory back (teardown)|✓|✓|✓|✓|**100**|
|10|free from another thread|✓|✓|✓|✓|**100**|
|11|be the process allocator (`GlobalAlloc`)|✓|✓|✓|✓|**100**|
|12|replace `libc` symbols for C programs|✓|✓|✓|✓|**100**|
|13|batch allocate (`balloc` family)|✓|✓|✓|✓|**100**|

Rows 1-5 are closed on behavioral evidence in the instrumented debug build, Miri, and mutation batteries in
`fibmalloc-sam-tools` (dev kills all 24 zeroed-row runtime judgments, miri kills its 1, `bad=0` and
`restored=yes` in every round). Row 6 is closed the same way: five `align-*` rounds sweep the ten facade shift
edits against the facade unit tests, the level-0 scenario, the level-1 matrix, and the preloaded C child, and the
eleven ABI entry-point edits through the child - union 10 of 10 on the shift edits, 10 kills plus one measured
equivalence on the crust. The 137 sweeps behind rows 1-6 are committed under
`fibmalloc-sam-tools/evidence-sam/` and read back by `alloc_evidence_closes_row_1_sam`,
`free_evidence_closes_row_2_sam`, `resize_evidence_closes_rows_3_and_4_sam`,
`zeroed_evidence_closes_row_5_sam` and `align_evidence_closes_row_6_sam`; each report hashes the oracle that judged
it, not only the mutated file, so it stops verifying if the assertions it cites are changed. Four earlier sets are
kept under uppercase labels that no gate auto-selects: `ORACLEUNHASHED` (identity covered only the mutated file),
`SIBLINGDERIVED` (identity guessed the witness from a `_test` sibling name), `SOURCEONLY` (row 11's reports hashed
`lib.rs` but not the two harnesses that produced the kills), and `NOIDENTITY` (rows 7, 8, 9 and 13 recorded no tree
and no hashes at all, and their gates asked only that a command line be non-empty). They record how the derivation
was wrong; they are not the evidence for the row. Row 13's `HANDWRITTEN-FULLBATTERY` record is the same story in a
fifth shape: the file that supported "passed the other 425 arena tests" was a pasted terminal transcript that no
test produced, so `batch_core_masking_control_sam` now measures it - 426 unit tests pass unmutated, exactly one
fails under the edit, and it is the witness - with `batch_too_big_spill_masking_is_measured_at_full_battery_sam`
reading the fields the shared writer emits instead of the paste. Two further labels mark records that were displaced
rather than mis-derived, and a renamed file stays on disk as the history of the measurement: `SUPERSEDED` (an older
sweep of a round that was swept again) and `DIRTYSOURCE` (row 12, below). Rows 7, 8, 9 and 13 are closed the same way rows
1-6 are: one `runner_for(name)` shared by each sweep and its gate, `round_identity` stamped by the writer, and
`require_report_identity` in the gate, which rejects a report with no revision, a round whose filters resolve to no
test that exists, or any recorded file whose bytes have changed. The gates also re-derive the command from the runner
rather than trusting a non-empty `cargo:` line, so a report swept against a different package, target or filter set
is rejected. A recorded tree is now also checked against itself: `tree_identity` appends ` (dirty)` when tracked
content differs from `HEAD`, and `tree_claim_problems` rejects a dirty sweep outright, then resolves every
`source:` line against the commit the report names and requires the same blob, and rejects a revision that is not
a commit at all. One function serves both kinds of gate, so every row that has sweep evidence carries the rule -
rows 1-6 through the problem-collecting `closure_problems`, rows 7-9, 11, 12 and 13 through `require_report_identity`
in `require_report_identity_extra`; row 10's committed queue and wiring sweeps carry the same rule, read back
by `mpsc_evidence_closes_row_10_sam` and `remote_union_closes_row_10_wiring_sam`. The rule is proven on both paths, by `the_collecting_gate_applies_the_same_tree_rule_sam`
and by editing a committed row 1 report
in place - pointing `alloc-SUPERSEDED-20261226-081431.txt` at a real ancestor commit made every working-copy hash check still
pass and the gate still fail, naming both files the claim could not support. That closes the last way a header
could lie. Row 12's first re-sweep is the case: it stamped `0788809` while hashing a `libc_surface_sam.rs` that
only exists in a later commit, so `git show 0788809:fibmalloc/tests/libc_surface_sam.rs` contradicted the file's
own identity, and every gate passed because hashes were compared only to the working copy, never to the tree
claimed. The invalidated sweep is kept as `libc-abi-DIRTYSOURCE-20261226-110938.txt`; the clean-tree sweep it led
to is kept as `libc-abi-SUPERSEDED-20261226-112155.txt`, and the row is now closed by
`libc-abi-20261229-093437.txt` (18 killed, 1 equivalence, 0 gaps), with the naming invariant rejecting any
selectable report that admits a dirty tree. Row 11 was re-swept the same way at `b235d2f` - 15 of 18 and 14 of 15,
plus its inherited-battery control at the same revision - and its gate
migrated to the shared check, which was proved by rewriting its report's `tree:` to a commit that predates
`global_allocator_sam.rs`: every hash still matched the tree, and the gate failed on the claim. Row 7: six `usage-*` rounds sweep the 38 distinct
heap-introspection edits against the arena unit tests, the level-0 scenario, the level-1 matrix, the same-process
facade/route pair, and the preloaded ABI child - union 36 of 38 killed by at least one battery, the other two
measured equivalences (`window lookup rounds the address down a page`, `trim body emptied`), `bad=0`, `skipped=0`,
`masked=0`, and `restored=yes` in every recorded report under `fibmalloc-sam-tools/evidence-sam/`, which
`usage_union_closes_the_row_sam` reads back. Row 9 is closed the same way: four `teardown-*` rounds sweep the 20
distinct hand-back edits against the arena unit tests, the level-0 scenario, the level-1 matrix, and the facade
module - union 17 of 20 killed by at least one battery (the matrix alone kills 15, because the field-read unit and
scenario batteries cannot see an unback or unmap that still clears the field), the other three core edits measured
equivalences (`release_spare skips the owner gate`, `release_spare runs regardless of HOT`, `drop_spare releases an
empty spare too`), `bad=0`, `skipped=0`, `masked=0`, and `restored=yes` in every recorded report, which
`teardown_union_closes_the_row_sam` reads back. Row 8 is closed the same way: five `prewarm-*` rounds sweep the 20
distinct pre-warm edits - the twelve `Arena::boot`/`reserve_run`/`allocate` auto-boot edits through the arena unit
tests, the level-0 scenario, and the level-1 matrix; six byte-budget edits inside the extracted
`initial_windows(bytes)` curve through the config module; two `Heap::boot` route edits through the facade - union 16
of 20 killed by at least one battery (the matrix alone kills 9, and is the only battery that kills `boot ignores the
memo flag`, because after a first successful boot both provisioning loops sit at their bounds so re-entering them is
invisible to a unit or scenario read), the other four measured equivalences (`boot skips the owner gate`, two demand
`[equiv]`s sharing the all-zero `CLASS_DEMAND`, `zero-budget guard replaced with a value-equal form`), `bad=0`,
`skipped=0`, `masked=0`, and `restored=yes` in every recorded report, which `prewarm_union_closes_the_row_sam` reads
back. Row 13 is closed the same way: one `batch-*` round family sweeps the 24 distinct batch edits over 52 runs -
the fourteen `Arena::push` edits judged against three reaches (the arena unit tests, the level-0 scenario, and the
level-1 matrix) and the ten `balloc`/`fetch`/`retire`/`pointer_to_grant` facade edits judged against the facade
module - union 17 of 24 killed by at least one battery (12 at core, 7 at scenario, 8 at matrix, 5 at facade), the
other seven measured equivalences: `whole-tier bound one rung short` at all three reaches, because
`FIB_DIAGNOSTIC == 0` makes push's tier arm and `allocate`'s direct arm answer from the same parked list at
`FIB_DIRECT_LIMIT`; `parked-run re-serve bound test deleted`, because the bound only guards a re-serve whose
caller can accept a `Chunk::EMPTY` and no batch entry forwards one; and five facade edits whose premise the
table records - `balloc`'s zero-size guard is unreachable from below (the `size == 0` arm returns before the
mutated `push` line) and dropping that guard still answers empty (via `push(0)` into `allocate`'s zero arm),
`fetch` bypassing those guards is a pass-through at the only sizes the battery asks (4096 and 0), the
`retire` null guard is covered by `tag_word`'s own null arm, and the `retire` route swap between
`ts_pop` and `pop` cannot be seen because the battery reads only the accept/refuse answer, which the two
agree on, `bad=0`, `skipped=0`, `masked=0`, and `restored=yes` in every recorded report
under `fibmalloc-sam-tools/evidence-sam/batch-*.txt`, which `batch_union_closes_the_row_sam` reads back. Two of
those 52 rows reversed their pre-registered label when measured, and one survivor was a real blind spot rather than
an equivalence: deleting push's own `spill_hot()` left the other 425 tests in the arena battery passing and
failed only `push_spills_a_too_big_hot_block_before_serving_a_cached_slot`, because the redundant flush inside
`take_slot`/`whole` masks it on every route but the cached-slot one. That masking is measured, not asserted:
`batch_too_big_spill_masking_is_measured_at_full_battery_sam` reads the full-battery report at
`evidence-sam/batch-core-FULLBATTERY-*.txt`, which no filtered sweep produces. Row 12's breadth is one
`libc-abi` round (`mutate_rounds_libc.rs`) over 19 distinct ABI edits and 19 sweeps, judged by the preloaded child
alone (`cargo: test -p fibmalloc --test abi_interpose_sam -- interposed_symbols_serve_a_real_process`) and read back
by `libc_union_closes_against_the_committed_report_sam`, recorded at
`fibmalloc-sam-tools/evidence-sam/libc-abi-20261229-093437.txt`: measured 18 `KILLED-RUNTIME`, 1 measured
equivalence, 0 registered coverage gaps, `masked = 0`, `bad = 0`, `restored = yes`, tree byte-exact. The first sweep
of this table, `libc-abi-NOIDENTITY-20261226-023844.txt`, measured 8/1/10; probes §17-§26 of the child closed all ten.
The equivalence is `free null guard removed`, and its premise is `p01`'s `Allocator::dealloc(std::ptr::null_mut())`,
which neither faults, writes through, nor disturbs a live block. Six of the closed gaps were the `errno` channel -
the child asserted a null return without reading `errno` (§8, §12, §13) or never made the refused call at all
(`malloc`, `calloc`, `realloc` past the arena ceiling) - and §17, §19, §20, §22, §23 and §24 now poison and read it
on each of those arms. The remaining four were uncalled paths, closed by §18 (`malloc` past the layout limit), §25
(`c_layout`'s zero-size floor), §21b (`realloc(NULL, 0)`) and §26 (`preserved_align`'s upper clamp). §26 grows eight
64 KiB-aligned blocks past the ceiling and asserts at least one fresh grant has lowbit below 64 KiB; on the original
all eight fresh grants land at lowbit 4096, while dropping the clamp keeps the 64 KiB alignment and fails the
assertion. §21b is the interesting one: `realloc(NULL, 64)` does *not* kill the edit, because the ABI's null branch
and `realloc_ptr`'s own null-means-allocate arm (`fibmalloc/src/lib.rs:486`) implement the same C rule twice and agree
on every non-zero size, so the two only disagree at size 0 - the input is not chosen to suit the mutant, it is where
the port's own documented rules contradict each other. `p02` is what makes an errno survivor a gap rather than an
equivalence: it pins the exhaustion arm as reachable and observes the refusal, so the silence is the oracle's, not
the code's. The row was closed against measurements that disagreed with its own prediction table twice: the first
sweep returned 8/1/10 where 9/1/9 had been annotated, and §17's attribution was then checked by deleting the probe
and re-sweeping (`libc-abi-NO17-20261226-062627.txt`) to watch the edit survive again. Both disagreements were
resolved by re-reading the child and the crust rather than by moving a survivor into `equiv`. Its S is ✓ because
`UC-16` is registered in `API-SPEC-sam.md` and `abi_interpose_sam.rs` is that scenario, judged at the altitude the
promise lives: `fibmalloc-abi` is `staticlib`/`cdylib` with `test = false`, and `fibmalloc` does not depend on it, so
no in-process cell can exercise the symbols. All thirteen rows now have S and B.
Row 11 is the one that is otherwise strong - its S is cleared on `UC-15` and `global_allocator_sam.rs` (installed
for real at the crust altitude, not a preload path, which stays row 12's). Its B is measured at submodule `b235d2f`:
`galloc-crust` kills 15 of 18 and `galloc-inherent` kills 14 of 15, leaving four labelled equivalences and zero gaps;
`galloc-crust-20261229-093347.txt` and `galloc-inherent-20261229-093426.txt` are read back by the union gate, and
`galloc-crust-INHERITED-20261229-093542.txt` is the control separating the inherited battery's leak from its
readings. Two of the six formerly registered gaps are now killed by new witnesses: `null_frees_do_not_let_the_arena_allocate`
calls `Allocator::dealloc(null)` two million times and asserts `total_usage` and `available_buffer` do not move, which
kills the hidden 8-byte allocation in `galloc-fa-dealloc-allocs`; `process_arena_is_booted_with_new_state` (a facade
unit test selected by the crust round's `--lib` target) asserts `GLOBAL_ARENA.built` is true and `remote_polls == 1`
after the first allocation, which kills `galloc-wa-never-boots` because the zeroed placeholder keeps `built` false and
`remote_polls` 0. The other four are measured equivalences with stated premises: the two zeroed-route swaps return the
same grant and pointer and only clear memory whose contents plain `alloc` leaves unspecified
(`galloc-trait-alloc-zeroed-route`, `galloc-fa-alloc-zeroed-route`), and the two boot-order edits keep both the load
and the store inside the same `Guard` so the Acquire edge and publish order have no reader outside the lock
(`galloc-wa-acquire-dropped`, `galloc-wa-publishes-before-writing`). The row also produced two findings worth more
than its tally: the crust mutant named `galloc-wa-publishes-before-writing` never tested publish-before-write (it
inverted the boot guard, so it measured `never boots` and was split into three honest mutants), and
`galloc-trait-alloc-zeroed-route`'s earlier kill was an order-dependent abort in the liveness cells, not a
distinguishing reading, which is why it is now measured as an equivalence on every clean sweep.

Row 10 (free from another thread) is closed at all four levels, with D3 ruled on 2026-12-29.
`Arena`/`ArenaState`/`Heap` stay `!Send + !Sync`; `RemoteFree<'a>` is `Send + Sync` and is the only
producer handle (`Arena::remote_free_handle`), validating ownership and queueing into bounded
`MpscFreeQueue<64>` inbox + overflow rings (128 outstanding maximum). The owner reclaims through
`Arena::reclaim_remote`/`Heap::reclaim_remote`, and `Arena::teardown` drains first. Evidence: level-0
`uc12_remote_free_scenario_sam.rs`, ten-cell level-1 `uc12_remote_free_matrix_sam.rs`, four-cell
facade `uc12_remote_free_sam.rs`; three clean-tree sweeps in `fibmalloc-sam-tools/evidence-sam/` -
`mpsc-cross-thread` (`mpsc-cross-thread-20261229-090825.txt`: 14 queue edits, 7 killed including the
labelled hang, 7 measured equivalences whose x86_64 store-order and unreachable-boundary premises
`mpsc_equivalences_rest_on_measured_premises_sam` re-reads), `remote-core`
(`remote-core-20261229-090943.txt`: 11 killed), and `remote-facade`
(`remote-facade-20261229-090943.txt`: 1 killed) - with zero gaps, zero masked, and `restored=yes` in
each. Older sweep attempts are kept as labelled history (`SUPERSEDED`, `DIRTYSOURCE`, `BADANCHOR`,
`STALEBEFORE`, `BADHEADER`). The queue round closed its gaps with witnesses for the one-slot ring,
the nonempty hint, the foreign push's thread, and a stall-bounded wraparound loop; the snapshot
boundary edit was made observable, and four ordering/reachability edits are labelled equivalences.

## How to verify

```sh
cd rs-fibmalloc
cargo test                    # library unit + integration tests (debug, instrumented)
cd ..
cargo test -p fibmalloc-sam-tools   # mutation engine tests + batteries (sweeps are opt-in, see below)
```

A live mutation sweep rewrites sources inside `rs-fibmalloc` between builds, so it stays opt-in with
`FIBMALLOC_MUTATE_FULL=1`; the ordinary test run checks the rounds catalogue against the current source
without touching disk.

## Docs

- `rs-fibmalloc/README.md` - library landing page, same dashboard, API summary.
- `rs-fibmalloc/docs-sam/fibmalloc-usage-sam.md` - what a caller can do today, in code.
- `rs-fibmalloc/docs-sam/fibmalloc-build-sam.md` - toolchain, workspaces, flags, features.
- `API-SPEC-sam.md` - the API promises, use cases (UC-01..UC-16), decisions awaiting sign-off.
- `AGENTS.md` (= `CLAUDE.md`) - working rules.

## Authorship and license

Brought to completion by David Marceau with Buffy, the coding agent at Freebuff (https://freebuff.com), using
the DeepSeek V4.1 Flash Fast model. This completion credit belongs to Buffy and Freebuff, not Jcode with Qwen.
David Marceau is the copyright holder. MIT, with an authorship note in `LICENSE.md`. The allocator in the
submodule carries its own license, dual-copyright with upstream fibmalloc.
