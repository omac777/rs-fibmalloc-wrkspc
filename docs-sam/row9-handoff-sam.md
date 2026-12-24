# Session state: row 9 teardown landed, Jcode memory caps uncommitted (2026-12-24T03:28Z)

Resumption note. Every number below came from a command run in this session at the stated tree; nothing is
carried forward from an earlier summary. Re-derive anything load-bearing before acting on it, per AGENTS.md 1
and 7. Line references are written as symbols, not coordinates, because the workspace root `AGENTS.md` and
`STATE-RUST-PORT-sam.md` are outside every citation screen root (AGENTS.md 10), and this file lives in the
workspace `docs-sam/`, which is outside `fib-quote-sam`'s docs scope, so nothing here can move the whole-tree
count. Same placement rule as `quote-repair-handoff-sam.md`.

## Where the two repos are

- Library `rs-fibmalloc`: `1f7aeac`, pushed. `git ls-remote origin -h refs/heads/master` returned `1f7aeac`,
  so the remote was read live, not from a cached ref. Three commits on top of `0375fe7`:
  `d36fcf3` (teardown + Drop + UC-09 rewrite), `1f8a8d0` (the four doc corrections), `1f7aeac` (README rescore).
- Workspace: `9b900e2`, pushed. `15f3719` is the landing (gitlink + README mirror + STATE + status row),
  `9b900e2` is a self-correction to my own status row.
- Both trees clean: `git status --porcelain` empty in each. Both lock boards drained (`list` prints
  `no claims held`), and the library ledger has a `LAND` line paired at the same timestamp for each of the
  seven paths, so no claim was dropped instead of landed (AGENTS.md 4).

## What landed, and the shape of it

`Arena::teardown` plus `impl Drop for Arena`. `git diff -U0 0375fe7..cb859f2 -- fibmalloc-core/src/arena.rs` gives
exactly three hunks: `+7383,123` (the tail-append) and two line-neutral prose fixes reported as `-6366 +6366`
and `-6630,2 +6630,2`. So 7382 -> 7505 lines with no coordinate below 7383 moving, which is why no register
renumber was needed. The range is pinned to `cb859f2` rather than `HEAD` because a later row 5 change tail-appends
`Arena::push_zeroed` to the same `impl Arena` block and takes the file to 7556 lines. The property that made
row 9 anchor-free is the one that survives: an append at the end of the block moves no coordinate below it.

`teardown` asserts `pending == 0`. That is the honest boundary: upstream `~__arena()` opens with a
`while ( __remote_drain() )` loop and U12 is not ported, so the drain cannot be written without inventing U12.
Do not "fix" that assertion into a drain unless U12 lands.

UC-09: the negative sentinel `uc09_gap_arena_has_no_destructor` is deleted (it fired as designed) and
`uc09_arena_teardown_returns_its_memory` runs un-ignored. Measured on the committed bytes:
`cargo test -q -p fibmalloc-core --test uc_slice_test` -> `9 passed; 0 failed; 0 ignored`.

## Verification actually run (and one thing that is not)

Run against `FIBMALLOC_REPO` pinned to the library checkout, the way `run-gates-sam.sh` does it:

- `fib-citation-sam`: exit 0, `hard=0`, `drift=0`, `drift_compared=1380`. Release binaries rebuilt first,
  because AGENTS.md 14 is about exactly this trap.
- The drift result was not trusted on its own. Same corpus with the seven changed paths reverted to `0375fe7`
  yields `drift=12 hard=12`, and restoring from HEAD yields `drift=0 hard=0`. That A/B is the evidence that the
  drift gate is live rather than vacuously green after a commit, because a fresh commit makes HEAD equal the
  worktree by construction.
- `citation_gate_sam`: `36 passed; 0 failed; 1 ignored`. `citation_gate_sam readme`: `5 passed`.
- `quote_gate_sam`: `86 passed; 0 failed; 1 ignored`. `fib-quote-sam --full` exit 0.
  `--diff` against the frozen oracle is `added (7) / removed (92)`, which is the documented disagreement in that
  log's own header (the capture came from a dirty tree), not new findings.
- **Not run: the full core suite and the whole gate runner.** `run-gates-sam.sh` was not executed this session.
  Targeted suites are green; a full-suite green is not claimed. If you want the runner, budget for riscv64
  wall-clock and run it in the background.

One caveat found while reading, not fixing: `gate_drift_empty_comparison_is_vacuous_sam` prints
`fatal: not a git repository` inside a passing run. It is the test pointing the screen at a non-repo on purpose
to prove the vacuity guard fires. It looks like a failure and is not.

## Deliberate non-claim: the mechanism ledger

Ledger stays `58 / 74`. `scripts/arena-ledger-sam.sh` matches `fn name(`; upstream `~__arena()` normalises to
the name `arena`, and a Rust `impl Drop for Arena` does not emit `fn arena(`, so the destructor cannot land that
row. The reason is written into `docs-sam/fibmalloc-progress-evidence-sam.md` rather than claiming a gain that
the scorer cannot see. If the ledger script is ever changed to match `impl Drop`, that row and this note both
need re-checking.

## Open item 1: facade/ABI dashboard rows are still stale

Verified present, scored as absent. `ast-grep -p 'unsafe impl GlobalAlloc for $T'` finds
`unsafe impl GlobalAlloc for Allocator` in `fibmalloc/src/lib.rs`, and the ABI crate exports 13
`pub unsafe extern "C" fn` items (confirmed twice: ast-grep with pattern `pub unsafe extern "C" fn $F` -> 13
`rs-fibmalloc/fibmalloc-abi/src/lib.rs:151`..`:387`, and `rg -o 'extern "C" fn [a-z_]+' | sort -u` -> 13).
Do not count the raw string: `rg -c 'extern "C"'` gives 15 because that adds a doc-comment mention at `:43` and an
`unsafe extern "C" {` import block at `:87`. My first version of this line said 15 and was wrong; corrected in
workspace `9b900e2`.
Both landed at library `24f562a`, yet both READMEs still score rows 5/6/11/12 and Product low or at zero.

This was not touched because the instruction was the row-9 landing and its docs. Rescoring needs its own pass:
the mean is derived from the rows, so row 9's change to 37 % is itself provisional until these rows are re-read.
Do the arithmetic from the rows, not from the last recorded mean.

## Open item 2: `u10-reacq-fix-sam.patch` does not exist

Several status rows and `STATE-RUST-PORT-sam.md` refer to a pending `u10-reacq-fix-sam.patch` and defer an
`arena.rs` note edit to it. `find` over the whole session tree (excluding `target/`) returns no file matching
`*reacq*`. It was a scratch artefact, and scratch is disposable (prompt-overlay 6), so the deferral it justified
is now unbacked. The `arena.rs` note edit is therefore free to proceed, but the *decision* it depended on
(U10 tail call, and the sequencing ruling) is still an owner call, not a missing file. Do not resurrect the
patch as a reason to keep waiting.

## Open item 3: AGENTS.md 10's `files=86` reconstruction no longer reproduces the count

`fib-citation-sam --json` reports `files=92`. AGENTS.md 10 records a reconstruction that summed to 86 for its
tree, and I re-read the scan definition from source (`citation.rs`: `SCAN_DIRS` = docs-sam, fibmalloc-core/src,
probes-sam, scripts; `SCAN_EXTS` = rs, md, cpp, sh; `ROOT_SCAN_FILES` = README.md; plus the tools `src`). The
four directories hold 28 + 19 + 24 + 7 = 78 such files, `probes-sam` has 6 quarantined names, README adds 1, and
`fibmalloc-sam-tools/src` is 14 at depth 1 or 20 including `bin/`. That sums to 87 or 93, not 92, so my attempt to
explain the gap ("the tools crate has more `src` files now") was an invented cause and the cause is **unreconciled**.
The useful output here is the measurement plus the fact that the arithmetic no longer closes, not a story about
why. AGENTS.md 10 also warns against editing the old number, so it was left alone. If a precise corpus count is
ever needed, read it from `--json` and re-derive the membership from `citation.rs` in the same session.

## Jcode: source-only edits, deliberately uncommitted

Owner instruction was "only modify the relevant source code pieces. Do not build it. Do not run tests. Do not
commit or push Jcode." That was followed exactly: `~/jcode` was not built, not tested, not committed, not pushed.
Do not change that unless the owner says so. `git diff --stat` shows 4 files, 15 insertions, 10 deletions:

- `crates/jcode-base/src/memory.rs`: automatic recall limit `5` -> `20`, in all three call sites
  (`memory_jev::select(..., 20)`, `format_relevant_prompt(&relevant, 20)`,
  `format_relevant_display_prompt(&relevant, 20)`).
- `crates/jcode-base/src/memory_jev.rs`: `MAX_REQUEST_BYTES` `64 * 1024` -> `256 * 1024`;
  `MAX_QUERY_BYTES` `8 * 1024` -> `32 * 1024`; the three user-facing strings now read 32 KiB / 256 KiB so the
  message matches the constant instead of contradicting it.
- `crates/jcode-base/src/jev.rs`: transport-side `MAX_REQUEST_BYTES` `80 * 1024` -> `320 * 1024`. This one is
  load-bearing and was explicitly authorised after the fact: at 80 KiB, a 20-entry memory body can clear the
  memory-side guard and still be refused by the transport, so the recall change alone would have moved nothing
  for large stores.
- `.cargo/config.toml`: pre-existing dirt, not mine. Leave it.

Two facts for whoever tests this, both read from source and not assumed:

- `MAX_BATCH_ENTRIES` is 24 (`memory_jev.rs`), so 20 does not overflow the batcher. The batcher also
  re-queues an entry that does not fit rather than dropping it, and only counts `skipped` when a single entry
  alone busts the budget. So a bigger recall limit degrades by issuing more batches, not by losing entries.
- Tests in `jev.rs` build bodies from the constant itself (`json!("x".repeat(MAX_REQUEST_BYTES))`), so they
  scale with the cap and do not need editing. The literals that are independent of it (a `64 * 1024` vector
  around the payload round-trip tests, and `MAX_RESPONSE_BYTES: 256 * 1024`) were left alone: those measure
  response handling, not the request guard, and raising them would test a different thing.
- Nothing else in the repo references the memory-side caps by the old literals (searched for
  `memory_jev::MAX`, `MAX_QUERY_BYTES`, `MAX_REQUEST_BYTES` outside unrelated serverless/companion/browser
  code). `browser_jev.rs` and `jcode-companion/src/server.rs` have their own unrelated `MAX_REQUEST_BYTES`
  constants that were not touched.

## What to do next, in order

1. Facade/ABI rescoring pass (rows 5/6/11/12/Product) in both READMEs, recomputing the mean from the rows, and
   the `docs-sam` evidence rows that quote the mean.
2. Decide the U10 tail-call and sequencing ruling that the absent patch was blocking; the note edit in
   `arena.rs` is unblocked.
3. Optional: run `rs-fibmalloc/scripts/run-gates-sam.sh` for a whole-board green, and replace the frozen
   `quote-full-sam.log` only with a capture stamped with its revision.
4. Jcode stays as-is until the owner rebuilds it. If the owner asks for the build/test, the three edited files
   are the whole scope; nothing structural was redesigned.
