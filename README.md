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
type layout, never the reverse - and `mitts tree -p fibmalloc-core` printing `libc` alone is the check.

## Progress: capability dashboard

What a user can actually do with the port, per promise, scored on four equally weighted gates - mechanism,
entry point, scenario test, breadth (✓ cleared, ½ partial, ✗ absent; `%` is gates over four):

> <mark>Highlighted</mark> = new this round (FREE row 2 breadth; then ALLOC row 1, RESIZE row 3). A temporary
> marker, safe to strip once reviewed.

| # | Capability | M | E | S | B | % | Where it surfaces | What closes it |
|---|---|---|---|---|---|---|---|---|
| 1 | allocate `n` usable bytes | ✓ | ✗ | ✓ | <mark>✓</mark> | <mark>**75**</mark> | `Arena::allocate`; level-1 matrix `tests/uc01_sizes_test.rs` (7 cases: full ladder aligned/disjoint/writable, whole precise tier, edge triples, refusals, extent, spacing, per-arm bucketing) + ALLOC sweep `killed=13 bad=0` <mark>(21:02Z)</mark> | the public entry point; <mark>B was ½ on "no level-1 matrix, no mutation sweep" - both measured false: `uc01_sizes_test.rs` landed 01:57 (`328f220`), before the 05:52 note that cited its absence, and a hand-authored ALLOC round now covers the dispatch arms that no generated round touched (none of `n == 0`, `usize::MAX >> 1`, `!self.boot()`, `small/whole/dedicated`, `CLASSES_BY_SIZE`, `standby`, `cadence & 31` appears in `mutate_rounds.rs`) - so B clears: 14 mutants, 13 killed, the lone survivor is the provable `n == 0` extent equivalence, and the two cases left unlabelled on purpose (boot polarity, rank truncation) both died</mark> |
| 2 | free it | ✓ | ✗ | ✓ | <mark>✓</mark> | <mark>**75**</mark> | `Arena::pop` / `ts_pop`; level-0 scenario `tests/uc_slice_test.rs` (`4a3306c`, 13 pop/ts_pop assertions across 8 UC cases: double-free, foreign-free, null polarity, churn) + 47 `release_`/58 `pop_`-substring unit tests + FREE sweep `killed=31 survived=4 bad=0` <mark>(23:33Z, and re-run under `FIBMALLOC_MUTATE_PROFILE=release`, finished 02:08Z: identical verdicts on all 35 mutants, so the result is not profile-specific; the one kill annotated as a dev-only OOB panic was measured false, the array bounds check fires in both profiles - this confirms row 2's breadth, it does not raise the score)</mark> | entry point, drop discipline; <mark>B was ½ on "no level-1 matrix, no mutation sweep". Auditing each half: the *matrix* claim is still TRUE - `uc_slice_test.rs` is level-0 (its own header: "thin and tall"), and there is no free-specific level-1 file (correcting the earlier summary, which had wrongly called it level-1); the *sweep* claim was true and is now closed. B clears on the sweep plus 7 new unit tests, the same basis as row 4, which cleared B with no level-1 matrix: 35 mutants over `release`/`pop`/`ts_pop`, four provable equivalences (`scrub value dropped`, `size source flipped`, `ts_pop null guard dropped`, `huge tombstone dropped`), seven gaps each killed by a dedicated new test</mark> |
| 3 | grow a block, keep its bytes | ✓ | ✗ | ✓ | <mark>✓</mark> | <mark>**75**</mark> | `Arena::resize` (committed `4cdd788`); level-1 matrix `uc02_realloc_test.rs` (6 `keep` values incl. above-`old`, `usize::MAX`; neighbour isolation `growing_one_block_never_tramples_another`) + 16 unit cases + <mark>`tests/resize_exhaustion_sam.rs` (degradation)</mark> + RESIZE sweep `killed=9 bad=0` <mark>(19:24Z)</mark> | entry point; <mark>B was ½ on "no test for a grant *failing* from real window exhaustion" - measured false, so B now cleared: a drained reservation does not fail a grow, `region::back` degrades to an out-of-reservation map (`region.rs:431`-`:457`) and `WINDOW_LIMIT` (9) only gates discarding (`arena.rs:2313`), so `resize_exhaustion_sam.rs` pins the real branch at region and grow altitude</mark> |
| 4 | shrink a block in place | ✓ | ✗ | ✓ | ✓ | **75** | same, in-place arm; `every_class_edge_shrinks_in_place_and_keeps_its_prefix` is 22 tier edges, the 43-step up/down `boundary_walk_...` covers shrink with `keep == usize::MAX`, and `resize_at_exact_old_...` pins the `n == old` boundary the sweep needed | entry point; B cleared 14:52Z - the arm is the only shrink exit and every guard exit has a named test, `shrink: n < old` is killed in dev *and* release, and the frozen/redzone rewrite is const-folded dead (`config.rs:402` asserts `!REDZONE`) so no reachable path is untested. Upstream `:1185`-`:1217` has seven `return`s and this port exits six ways (five `return`s plus the tail expression), the missing one being `:1202` inside the dead `if constexpr` |
| 5 | zeroed allocation (`calloc`) | ½ | ✗ | ✗ | ✗ | **13** | metadata zeroing only | zeroed-grant path + entry |
| 6 | aligned allocation (the 5 C entry points) | ✓ | ✗ | ½ | ✗ | **38** | emergent from class grants (UC-07) | aligned family + release pair |
| 7 | heap introspection (`musage`-style) | ✓ | ½ | ½ | ½ | **63** | `ArenaState` queries | snapshot-diff rewrite of UC-06 (RTM: false green), per-class parity, free-function entry |
| 8 | pre-warm a worker before a hot loop | ½ | ✗ | ½ | ✗ | **25** | `Arena::boot` only | budgeted provisioning |
| 9 | hand the memory back (teardown) | ✗ | ✗ | ✗ | ✗ | **0** | nothing - no `Drop for Arena` | reclaim + freeze |
| 10 | free from another thread | ½ | ✗ | ✗ | ✗ | **13** | inbox field, 0 call sites | remote driver + concurrency contract |
| 11 | be the process allocator (`GlobalAlloc`) | ✗ | ✗ | ✗ | ✗ | **0** | nothing | product decisions below |
| 12 | replace `libc` symbols for C programs | ✗ | ✗ | ✗ | ✗ | **0** | nothing | the C ABI decision |
| 13 | batch allocate (`balloc` family) | ½ | ✗ | ✗ | ✗ | **13** | `Arena::push` primitive | batch family + profile coverage |
| 14 | hardening (redzones, laundering) | ✗ | ✗ | ✗ | ✗ | **0** | nothing | descope-or-port decision |

| Layer | Progress | Reproduce |
|---|---|---|
| Mechanism (internals ported) | **78 %** | `bash rs-fibmalloc/scripts/arena-ledger-sam.sh` -> 58/74 names |
| Capability (promises half-shipped) | <mark>**33 %**</mark> | mean of the rows above <mark>(exact 33.04)</mark>; re-scored 11:40Z for rows 3-4 after the level-1 matrix and the RESIZE sweep, from 27 %; row 4's B cleared 14:52Z to 75 (mean 29.46 to 30.36); row 3's B cleared 19:24Z to 75 after the exhaustion claim was measured false (mean 30.36 to 31.25); row 1's B cleared 21:02Z to 75 after both halves of its recorded reason were measured false (mean 31.25 to 32.14); <mark>row 2's B cleared 23:33Z to 75 on the FREE sweep + 7 unit tests (no level-1 matrix, like row 4): the sweep claim was true and is closed, the matrix claim was and remains true (mean 32.14 to 33.04)</mark> |
| Product (a usable allocator) | **0 %** | `grep -rn "no_mangle\|GlobalAlloc" rs-fibmalloc/fibmalloc-core/src/` -> comment only |

The scenario column is real, not aspirational: `rs-fibmalloc/fibmalloc-core/tests/uc_slice_test.rs` runs 8
green user-level slices (allocate / grow / shrink / foreign-refusal / zero-null / usage / alignment / churn)
as measured 05:51. The three layers disagree because phases 1-4 built the machine under the API; the product
decisions that convert it live in `API-SPEC-sam.md` §3.2 (C ABI scope, per-thread arena resolution,
`Send`/`Sync` contract, descoped capabilities) and they are the owner's to make.

## Reproducing what we accomplished

From a fresh clone of this workspace, the whole measured state regenerates:

```sh
git clone --recurse-submodules <this repo url>          # rs-fibmalloc comes with it
export CARGO_TARGET_DIR=/mnt/rust-ramdisk/target-fibmalloc-sam   # tmpfs for build output

# 1. the library: build, unit tests, and the user-scenario slice
cd rs-fibmalloc
mitts build --release
mitts test -v
mitts test --offline --release --test uc_slice_test -v   # expect 8 passed / 1 ignored (teardown)

# 2. the full gate pipeline (all four profiles: default + run-batch, debug + release)
MITTS=/path/to/patched/mitts ./scripts/run-gates-sam.sh

# 3. the gate suites themselves, from the workspace root
cd ..
mitts test -p fibmalloc-sam-tools --release   # citation, bare, disasm, topology, mutate, quote, runner

# 4. the ledger numbers quoted in any README or spec
bash rs-fibmalloc/scripts/arena-ledger-sam.sh
```

Non-negotiables, each of which has already produced a false green here: use the patched `mitts` first on
`PATH` (it substitutes itself as linker driver when timing links); give cold/timed builds their own throwaway
target dir, never the shared one; keep the mitts cache on NVMe and build output on tmpfs; export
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
