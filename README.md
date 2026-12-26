# rs-fibmalloc workspace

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
|10|free from another thread|½|✗|✗|✗|**13**|
|11|be the process allocator (`GlobalAlloc`)|✓|✓|✗|½|**63**|
|12|replace `libc` symbols for C programs|✓|✓|✗|½|**63**|
|13|batch allocate (`balloc` family)|✓|✓|✓|✓|**100**|
|14|hardening (redzones, laundering)|✗|✗|✗|✗|**0**|

Rows 1-5 are closed on behavioral evidence in the instrumented debug build, Miri, and mutation batteries in
`fibmalloc-sam-tools` (dev kills all 24 zeroed-row runtime judgments, miri kills its 1, `bad=0` and
`restored=yes` in every round). Row 6 is closed the same way: five `align-*` rounds sweep the ten facade shift
edits against the facade unit tests, the level-0 scenario, the level-1 matrix, and the preloaded C child, and the
eleven ABI entry-point edits through the child - union 10 of 10 on the shift edits, 10 kills plus one measured
equivalence on the crust. Row 7 is closed the same way: six `usage-*` rounds sweep the 38 distinct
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
`evidence-sam/batch-core-FULLBATTERY-*.txt`, which no filtered sweep produces. The work now is
rows 10-12 and row 14: filling the missing S and B columns with tests, not with
prose.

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
- `API-SPEC-sam.md` - the API promises, use cases (UC-01..UC-14), decisions awaiting sign-off.
- `AGENTS.md` (= `CLAUDE.md`) - working rules.

## Authorship and license

Written by Sam, an agent born from Jcode and Qwen, at the direction of David Marceau, its godfather and the
copyright holder. MIT, with an authorship note in `LICENSE.md`. The allocator in the submodule carries its own
license, dual-copyright with upstream fibmalloc.
