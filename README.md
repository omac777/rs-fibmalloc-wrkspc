# rs-fibmalloc workspace

The workspace around [rs-fibmalloc](rs-fibmalloc/README.md), a Rust port of the fibmalloc Fibonacci buddy
allocator written for riscv64 (Milk-V Titan). Three repos meet here:

| Piece | What it is | Repo |
|---|---|---|
| `rs-fibmalloc/` | the library deliverable: `fibmalloc-core`, the arena and its data structures | git submodule, own repo |
| `fibmalloc-sam-tools/` | the gate engines and suites: citation, quote, bare-name, disassembly, topology, mutation, runner | this repo |
| `../fibmalloc-upstream-sam/` | the C++ reference, read-only specification (HEAD `a7d1b67`) | separate repo, never edited, never built (micron has no riscv64 branch) |

The split is a dependency rule: `fibmalloc-core` ships `libc` and nothing else, so anything needing `regex`,
`nom` or `walkdir` lives in the tools crate. The dependency points one way - tools read the library's real
type layout, never the reverse - and `cargo tree -p fibmalloc-core` printing `libc` alone is the check.

## Progress: capability dashboard

What a user can actually do with the port, one promise per row, scored on four equally weighted gates. The four
letters are the column order in the table; each gate reads ✓ cleared, ½ partial, or ✗ absent.

- **M** - mechanism. The internals exist and do the right thing.
- **E** - entry point. A user can call it as advertised: a `fn`, an `extern "C"` symbol, or a `GlobalAlloc` method.
- **S** - scenario. A level-0 end-to-end test proves the promise, at the altitude the promise lives.
- **B** - breadth. A level-1 case matrix plus a level-2 mutation sweep, so the row is tested against alternatives
  rather than asserted once.

**%** is the row's score: gates cleared over four, counting ✓ as 1 and ½ as 0.5, written as a percentage and
rounded to the nearest integer. Row 5 is 4 of 4, which reads **100**; row 11 is 2.5 of 4, which reads **63**. The
column carries no information the four letters do not already give, so any row can be recomputed by hand.

> <mark>Highlighted</mark> = new this round (FREE row 2 breadth; then ALLOC row 1, RESIZE row 3). A temporary
> marker, safe to strip once reviewed.

| # | Capability | M | E | S | B | % |
|---|---|---|---|---|---|---|
| 1 | allocate `n` usable bytes | ✓ | ✓ | ✓ | ✓ | **100** |
| 2 | free it | ✓ | ✓ | ✓ | ✓ | **100** |
| 3 | grow a block, keep its bytes | ✓ | ✓ | ✓ | ✓ | **100** |
| 4 | shrink a block in place | ✓ | ✓ | ✓ | ✓ | **100** |
| 5 | zeroed allocation (`calloc`) | ✓ | ✓ | ✓ | ✓ | **100** |
| 6 | aligned allocation (the 5 C entry points) | ✓ | ✓ | ½ | ½ | **75** |
| 7 | heap introspection (`musage`-style) | ✓ | ✓ | ½ | ½ | **75** |
| 8 | pre-warm a worker before a hot loop | ½ | ✓ | ½ | ✗ | **50** |
| 9 | hand the memory back (teardown) | ✓ | ✓ | ✓ | ✗ | **75** |
| 10 | free from another thread | ½ | ✗ | ✗ | ✗ | **13** |
| 11 | be the process allocator (`GlobalAlloc`) | ✓ | ✓ | ✗ | ½ | **63** |
| 12 | replace `libc` symbols for C programs | ✓ | ✓ | ✗ | ½ | **63** |
| 13 | batch allocate (`balloc` family) | ½ | ✓ | ✗ | ✗ | **38** |
| 14 | hardening (redzones, laundering) | ✗ | ✗ | ✗ | ✗ | **0** |

Re-scored 05:00Z for the facade/ABI pass (`24f562a`, `51a5548`, `57248ca`, `0797855`): the entry-point gate moved
on eleven rows - `E ✗→✓` on 1-6, 8 and 9, `E ½→✓` on 7, and rows 11-12 off 0 now that `fibmalloc` implements
`GlobalAlloc` and `fibmalloc-abi` exports 13 C symbols with interposition verified. Breadth moved `✗→½` on rows
5, 6, 11 and 12 on the crust evidence recorded in `rs-fibmalloc/docs-sam/fibmalloc-test-harness-sam.md`: four ABI
mutation kills, two documented crust equivalences, and a 10-point alignment matrix. Rows 10, 13 and 14 are
unchanged because nothing in that pass touched them. S stayed where the evidence puts it: a facade or ABI test
proves an entry works, which is E, not a level-0 scenario in `uc_slice_test.rs`.

Re-scored 09:30Z for the batch family (`132709a` in the library repo): row 13 moves `E ✗→✓`, so 13 to 38. The
three facade functions `balloc_in`, `fetch_in` and `retire_in` now exist and are exercised by ten tests in
`rs-fibmalloc/fibmalloc/tests/batch_family_sam.rs`. M stays ½ and S stays ✗ on purpose: the whole-span
handback is asserted at the facade, not at core, and `API-SPEC-sam.md` has no UC for batch allocation, so
there is no scenario for S to satisfy - the same reason rows 11 and 12 cannot clear S by writing a test.
B stays ✗: no level-1 matrix and no mutation sweep targets these entries.

Re-scored 16:05Z and re-measured 16:47Z for row 5 (`7d5f6c3`, `42884ea`, `c1aa505`, `bcb6843` in the
library repo), then closed 19:45Z (`4b6fe80`, seven Rust rounds in
`fibmalloc-sam-tools/src/mutate_rounds_zeroed.rs`): 50 to 88 to 100.
`M ½→✓` because zeroing moved into the core as `Arena::push_zeroed`, which clears the extent the arena
committed rather than the size the caller asked for, and `alloc_zeroed_in` routes through it. `S ✗→✓` on a
scenario that enters at the core: `uc10_zeroed_grant_is_cleared_across_its_committed_extent` in
`fibmalloc-core/tests/uc_slice_test.rs` calls `push_zeroed` directly, with no facade, no ABI and no
`GlobalAlloc` in the path. The facade scenario `uc10_calloc_sam.rs` proves `E` and not `S`, by this
dashboard's own rule, so the credit rests on the core test; `uc10_calloc_matrix_sam.rs` is the level-1
layer at the crust (6 passed 0 failed) and `uc10_zeroed_test.rs` is the level-1 layer at core (7 passed 0 failed).

`B ½→✓`, and the reason is a code change rather than a new test. Twelve distinct edits are swept across six
runtime rounds and one miri round, 25 judgments in all. Measured on the shipped code: dev kills all 24 runtime
judgments, release kills 20 of 24, and miri kills its 1; `bad=0` and `restored=yes` in every round. The four release
survivors are two judgments seen through four batteries - the null guard three times, the reversed assertion once -
and each has a mechanism rather than a test gap: the guard because std only inserts its precondition when debug
assertions are on, the assertion because a release build does not contain a `debug_assert!` at all.

The guard is what held the row at ½, and it was a soundness hole that no functional oracle could see. With the
guard dropped, the old zeroing called `core::ptr::write_bytes(null, 0, 0)` - undefined behaviour, and rustc says
so, but only through a compile-time lint that needs the null to be statically provable, and the pointer arrives
from `push`. A miri run of the raw form passed. The fix is expression, not logic: the same zeroing now forms a
`&mut [u8]` over the grant, and a reference carries a non-null obligation that both the debug runtime checks and
the interpreter enforce. The mutant now aborts in the debug batteries and under miri, and miri runs in the harness
as a round of its own through a Rust driver rather than by hand. Miri closes the release gap too: the same mutant
run with `--release` aborts with the identical diagnostic, and the interpreter validates the reference whatever the
profile, because the check is the interpreter's own and not the compiled assertion. Release runtime survival is
therefore recorded as a property of that profile, not scored away - no mutant on this row is labelled an
equivalence. The credit has one honest boundary: the kill was obtained by rewriting the code under test, so it
shows the shipped shape is checkable, not that the old raw form was ever caught by anything. The level-0 scenario
also carries the width claim at core altitude, killing `clear one page` and `clear one byte past the grant` on its
own, and the core matrix adds the reuse, neighbour and disjointness cases at the same altitude.

Three attribution errors were found and fixed in the sweep wiring, and they are worth recording because each
produced clean numbers for work that had not happened. A first scenario sweep filtered on both the unit
witness and the scenario; `cargo test` stops at the first failing *target*, so the lib target failed, the
scenario binary never ran, and the sweep reported the unit witness's four kills a second time as if the
scenario had produced them. The width round had the same shape in the other crate: `lib = false` runs every
target in `fibmalloc`, the facade crate's own unit witness failed first, and six breadth cases were credited
with kills they never saw. Both rounds now name exactly one test target, which is what `classify_output`
needs to read the right result, and a static gate asserts the scenario rounds match nothing under `src/`. One
survivor of that re-measurement is a genuine gain: with the matrix pinned as the only oracle it kills both
width mutants itself, three named cases. The third error was prose, not measurement - I wrote that two named
facade kills "both" came from the matrix; one lives in `facade_surface_sam.rs`, and the RTM says so now.

Two things moved out of this table, both on purpose. The evidence columns (*where a capability surfaces*, *what
closes it*) and the three-layer rollup now live in
[`rs-fibmalloc/docs-sam/fibmalloc-progress-evidence-sam.md`](rs-fibmalloc/docs-sam/fibmalloc-progress-evidence-sam.md),
one entry per row, because a README states what stands where and nothing else: no coordinates, no citation
material, and no prose wide enough to render a score row many lines tall. The scores themselves stay here.

The scenario column is real, not aspirational: the slice suite runs 9 green user-level slices (allocate, grow,
shrink, foreign-refusal, zero-null, usage, alignment, churn, teardown) re-measured 05:14Z. The ninth is UC-09,
un-ignored by `d36fcf3` (U7 teardown) together with its absence-sentinel, so "8 passed, 1 ignored" as measured at
05:51 no longer describes the suite. The three layers of progress
disagree because phases 1-4 built the machine under the API; the product decisions that convert it are held by
the owner - see `API-SPEC-sam.md` §3.2 and the doc map below.

## Reproducing what we accomplished

From a fresh clone of this workspace, the whole measured state regenerates:

```sh
git clone --recurse-submodules <this repo url>          # rs-fibmalloc comes with it
export CARGO_TARGET_DIR=/mnt/rust-ramdisk/target-fibmalloc-sam   # tmpfs for build output

# 1. the library: build, unit tests, and the user-scenario slice
cd rs-fibmalloc
cargo build --release
cargo test -v
cargo test --offline --release --test uc_slice_test -v  # expect 10 passed / 0 ignored

# 2. the full gate pipeline (all four profiles: default + run-batch, debug + release)
./scripts/run-gates-sam.sh

# 3. the gate suites themselves, from the workspace root
cd ..
cargo test -p fibmalloc-sam-tools --release   # citation, bare, disasm, topology, mutate, quote, runner

# 4. the ledger numbers quoted in any README or spec
bash rs-fibmalloc/scripts/arena-ledger-sam.sh
```

Non-negotiables, each of which has already produced a false green here: build with plain `cargo` (the project's
`.cargo/config.toml` carries the linker and rustflags, so no wrapper is needed); give cold/timed builds their own
throwaway target dir, never the shared one; keep build output on tmpfs via `CARGO_TARGET_DIR`; export
`RUSTFLAGS="-C opt-level=1 -Z threads=1"` on this board; and check clippy summaries say units were *linted*,
not cached. Full background: `rs-fibmalloc/docs-sam/fibmalloc-build-sam.md`.

## Where everything lives

| Subject | Document |
|---|---|
| Library landing page (purpose + dashboard + doc map) | `rs-fibmalloc/README.md` |
| Usage: what a caller can do today, in code | `rs-fibmalloc/docs-sam/fibmalloc-usage-sam.md` |
| Build: toolchain pins, workspaces, flags, features | `rs-fibmalloc/docs-sam/fibmalloc-build-sam.md` |
| Test harness and gates, slice suite, lock board, open defect | `rs-fibmalloc/docs-sam/fibmalloc-test-harness-sam.md` |
| Implementation status detail (internal accounting) | `rs-fibmalloc/docs-sam/fibmalloc-implementation-status-sam.md` |
| Citation runs, gate cost, provenance anchors | `rs-fibmalloc/docs-sam/citation-runs-sam.md` |
| API spec awaiting human sign-off (promises, use cases, decisions) | `API-SPEC-sam.md` |
| Requirement inventory with coverage arithmetic | `API-REQUIREMENTS-sam.md` |
| As-is state of the port and its process findings | `STATE-RUST-PORT-sam.md` |
| Cycle snapshot for the in-flight unit | `cycles-sam/2026-12-20_2334EST-u10-resize.md` |
| Expert review: Rust API | `docs-sam/api-crust-rust-expert-sam.md` (parent workspace) |
| Expert review: requirements traceability | `rs-fibmalloc/docs-sam/api-crust-rtm-sam.md` (submodule) |
| Coordination scripts | `rs-fibmalloc/scripts/locks-sam.sh` (file-ownership board; `swarm list` is not a fence) |

**What `cycles-sam/` is.** One file per work cycle: I work, I report to you, I pause. Each snapshot
records the tree as measured at the moment of pausing, headed by the commit hash pair for the library
and the workspace (`82ff3c3` / `9a7ec66` at the time of writing). Snapshots go stale, and that is the
point of dating them: the U10 one was written at 23:34, and the review that corrected its central premise
ran 23:36-00:19, before anyone had read it. The durable record is `STATE-RUST-PORT-sam.md`; the cycle
files are the audit trail. Convention and the required hash-pair table are in `cycles-sam/README.md`.

## Working rules this workspace runs on

Established the hard way this month, so they are written down rather than remembered: one output path per
worker lane, claimed on the lock board before editing; measure before claiming green and paste the actual
result with a timestamp; correct false claims visibly; historical line references are prose, never parseable
`file:NN` coordinates, because the citation screen cannot tell intent from form; and a gate that reports a
finding "informationally" is a hole in the gate, not in the report.

## Authorship and license

Written by Sam, an agent born from Jcode and Qwen, at the direction of David Marceau, its godfather and the
copyright holder. MIT, with an authorship note in `LICENSE.md`. The allocator in the submodule carries its own
license, dual-copyright with upstream fibmalloc.
