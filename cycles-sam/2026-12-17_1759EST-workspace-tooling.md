# Pause note: rs-fibmalloc workspace, tooling and remotes

Written by Sam (from Jcode + Qwen) on 2026-12-17, to resume after a reboot. Godfather: David Marceau.
This file is at the workspace root on purpose: the audit only scans `rs-fibmalloc/{docs-sam,fibmalloc-core/src,probes-sam,scripts}`
and `fibmalloc-sam-tools/src`, so a root-level note is free to carry exact line references without being a scanned
citation. The references below were checked against the tree, not written from memory.

## The goal

Keep `rs-fibmalloc/fibmalloc-core` a pure allocator whose only external dependency is `libc`, and put every Phase 4
gating tool in the sibling crate `fibmalloc-sam-tools`. An allocator that pulls a regex engine into a production
build is one nobody can ship, so this split is a dependency decision, not tidiness.

## Layout (current, committed)

```
rs-fibmalloc-wrkspc/            outer workspace git repo; drives both members
  Cargo.toml                    [workspace] members = fibmalloc-sam-tools + rs-fibmalloc/fibmalloc-core
  .cargo/config.toml            clang + wild, CC/CXX=clang (copied in deliberately; see gotcha 2)
  fibmalloc-sam-tools/          tools crate: engines (src), 5 gate tests (tests), fib-citation-sam bin
  rs-fibmalloc/                 the library, a git submodule AND a workspace member
```

`fibmalloc-core` and `fibmalloc-sam-tools` are both addressable from the workspace root with `-p`, because the
library is listed as a member even though it is also the root package of its own nested workspace.

## Verified state at handoff

*Superseded figures.* This section records the state at the U8a-era handoff. Since then the quote suite went
47 to 60, `take_slot_refuses_a_run_that_has_no_vacancy` was gated off the `run-batch` profile, and the library
line counts moved; the current numbers are in "Citation-quality pass, the quote tooling surfaces, and one real
defect" at the end of this file. Left intact because the drift and lock history it describes is the point.

- Runner `scripts/run-gates-sam.sh` (release) is the entry point, not the retired shell. Its gate stages:
  `gate_tests` 249 pass / 0 fail across 7/7 gate binaries (the full 250 minus `gate_drift_against_head_sam`,
  excluded by design; the stage passes `--no-fail-fast` and refuses a run that started fewer than seven
  binaries, because cargo otherwise stops at the first failing target and silently skips the rest); `gate_clippy`
  cold, 31 units checked, 0 warnings; `gate_fmt` reports drift, non-fatal (14 hunks: 13 `src/runner.rs`,
  1 `src/repo.rs`, all pre-existing - my additions are fmt-clean). Whole run ends **`GATES: all passed`** with
  `doc=0 source_warnings=0` and `feature run-batch passed=396 failed=0 binaries=4` - G1 closed these two
  (see below); before this session they were the only failures (`doc=1 features=1`).
- Tools crate, unskipped: 250 pass / 0 fail / 1 ignored across seven binaries - bare 38, citation 27 (+1
  ignored), disasm 13, mutate 82, quote 47, runner 27, topology 16. Combined with the library release run
  (377 + 11 + 11) that is 651 pass / 0 fail / 1 ignored.
- Library after U8a: debug lib 379 pass / 0 fail, release lib 377, `--all-features` lib 374, `--all-features`
  whole-crate 396 across 4 result-line binaries. The release/debug gap is still exactly 2 (the same two
  `#[cfg(debug_assertions)]` narrowing tests), which is the profile-neutrality check on U8a's three new tests -
  none of them is `cfg`-gated, unlike four of U7's default-magazine tests.
- `gate_fmt` drift is pre-existing, 14 hunks, 13 in `src/runner.rs` and 1 in `src/repo.rs`. `tests/runner_gate_sam.rs`
  is rustfmt-clean. It stays a separate commit by design; `fmt` has always been reported-not-fatal.
- Citation audit after the G12 commits: 72 files, 2854 coords, `hard=0`, drift 957 compared / 0 changed.
  Re-run after G1: `fib-quote-sam --full` = 3391 citations, `out_of_range=0`, `quote_mismatch=104` (baseline);
  `fib-bare-sam` = 42 files, 6264 citations, `0 range failures`.
  Re-run after U8a: 3425 citations, `quote_mismatch=104` (still baseline, set byte-identical), `out_of_range=0`,
  `hard=0`; `fib-bare-sam` = 42 files, 6365 citations, 0 range failures.

## U8a (closed this session)

Landed `Arena::pop` and `Arena::ts_pop` (`arena.rs:6797`-`:6854`), the six upstream `pop`/`ts_pop` declarations
at `arena.hpp:1091`-`:1128` collapsed to two Rust methods. This is the site `ArenaState::release`'s deviation
note had been pointing at - "when U7/U8 add `Arena::free`, that is where the token appears" (`arena.rs:5165`) -
so U8a is where the `(&mut ArenaState, &Owner<'_>)` shape from shape decision 1 first runs against a real free
caller instead of existing only in prose. Three new tests, none `cfg`-gated. Full write-up:
`rs-fibmalloc/docs-sam/fibmalloc-arena-lane-sam.md` section 29.

Landed as two commits, code then docs, following the `8c58f81` precedent so the README state anchor names a
commit that actually contains the work: `5f7236f` (`arena.rs`, `arena_test.rs`) and `5bf7237` (README, lane doc).

Three things worth carrying forward from how this went:

1. **A scoping claim was wrong and the fix is recorded rather than quietly edited.** The pre-work plan deferred
   `__containing_block` as blocked on a missing region-level `run_at`. It is not blocked: `run_at(range, p)`
   (`arena.hpp:666`) composes from the landed `window_of` (`arena.rs:6112`) plus `ArenaState::run_at`
   (`arena.rs:4683`). So `push`, `__hot_pop`, `__hint_pop`, `__pop_known` and `__containing_block` are landable
   now as U8b. Only `launder` (`sync_remote`) and `__maybe_drain` (`__remote_drain`) genuinely wait on U12.
2. **The quote screen cross-checks every backtick on a line against every citation on that line**, inside a
   +/-12-line window from the range start, and table rows are exempt. Writing a name list on the same line as a
   line range therefore asserts every one of those names occurs near that range's start. That is how U8a's first
   full-pipeline run failed `gate_tests` (4 `quote_gate_sam` parity tests, 104 -> 109) and how it caught a real
   content error: I had put `__maybe_drain` inside `arena.hpp:955`-`:1128` when it lives at `:1499`. Check with
   `cargo run -q -p fibmalloc-sam-tools --bin fib-quote-sam -- --full` before spending two minutes on the whole
   runner.
3. **Commit ordering and `git checkout` both cost recoveries here.** I first amended the code commit after
   writing a README anchor that named it, which turned the anchor into a dead hash; splitting code and docs
   commits and writing the anchor last means it can name a hash that already exists. Then `git checkout
   README.md` destroyed uncommitted doc edits when I meant only to unstage them - the work survived because the
   dangling amended commit was still in the reflog. To unstage, use `git restore --staged` or `git reset`;
   `git checkout -- <path>` discards the working tree.

The anchor was itself the staleness defect section 28 named: it read `6d822ad` while the ledger on the same page
said 44 landed, and `6d822ad` defines zero `pop`/`ts_pop` (verified with `git show 6d822ad:fibmalloc-core/src/arena.rs
| grep -c 'fn ts_pop'` = 0). Measuring also found `arena_test.rs` listed at 9,495 lines when HEAD already had
9,518, stale from an earlier session rather than from this unit.

## U8b (closed this session)

Landed `Arena::push` (`arena.rs:6590`-`:6746`), `ArenaState::hot_pop` (`:5581`-`:5655`), `hint_pop`
(`:5698`-`:5749`), `pop_known` (`:5830`-`:5902`) and `containing_block` (`:5960`-`:6026`): upstream
`arena.hpp:954`-`:1065`. Five names, five single declarations upstream, so the ledger moved 44 to 49 of 74 and no
overload set is hiding behind any of them. Code is `912bb8b`, docs follow it, matching the U8a two-commit
precedent so the state anchor names a commit that contains the work.

Thirteen tests (`arena_test.rs:9601` onward), none `cfg`-gated, all behavioural. Full write-up:
`rs-fibmalloc/docs-sam/fibmalloc-arena-lane-sam.md` section 30.

Four things worth carrying forward:

1. **Five reasoned expectations from the C++ were wrong, and measurement is what caught them.** A fresh grant
   arrives outstanding in `hot` (so `hot_pop` accepts it, not refuses it); a second `hot_pop` on the armed slot is
   refused; a `pop` right after a successful `hot_pop` returns false because `release` sees the slot free before
   it clears `hot`; `hint_pop` hits a fresh grant without an explicit `remember_hint` because `allocate` stamps
   the hint; and direct `pop_known` parks the region in `direct_cache` rather than unmapping. Had the tests been
   written to the reading, five would have encoded false behaviour as spec. The lesson is not "read carefully",
   it is that queue state here is coupled tightly enough that only running it settles it.
2. **A deviation that borrowck forced is a real behaviour difference and has to be tested as one.** Upstream holds
   one owner scope across the whole of `push` (`:957`). Rust cannot hold the token across `allocate`, which takes
   its own, so `push` narrows the scope to the queue fast path and re-enters on the miss. That is not cosmetic: a
   borrower can observe the gap. `push_reenters_the_gate_it_narrowed` pins it.
3. **Deferred is not the same as stubbed, and `freeze` shows the difference.** `launder` and `__maybe_drain` wait
   on U12 and are simply absent, with the `LAUNDER` arm compile-time dead and debug-asserting if the pin flips.
   `freeze` is different: it is reachable in principle but its frozen-region arm cannot be entered from a unit
   test without hand-flipping `frozen`, which violates a `release_run` invariant. Both were left undone. Writing a
   test that broke the invariant to reach the branch would have manufactured a passing suite over unsound code.
4. **Two README figures were stale before this unit and only a full recount found them.** The `unsafe` table's
   `arena.rs` row read 7/91 where `5bf7237` actually had 9/123, and the file-size lines read 6133/9495 against a
   real 6241/9589. Both are counts no gate re-derives. The section also claimed every `unsafe` block has a
   `// SAFETY:` comment, which measured false for `arena.rs` (106 of 148) and true for the other five files; the
   claim is now the measurement, with the counting window stated because the answer changes with it.

## U9 (closed this session, 2026-12-21)

Landed the eight-function foreign/const block, upstream `arena.hpp:1131`-`:1182`, as `size_of_alloc`,
`shared_size_of_alloc`, `present`, `is_valid_block`, `has_provenance`, `total_usage`, `total_usage_of_class`,
`available_buffer`, plus a private `const_owner` helper (`arena.rs:6075`). Code is `7918341`. The ledger moved 49
to **57 of 74**, 17 names remaining. Six new tests (`arena_test.rs:10155` onward), none `cfg`-gated. Full write-up:
`rs-fibmalloc/docs-sam/fibmalloc-arena-lane-sam.md` section 31.

Four things worth carrying forward:

1. **The U12 blocker I had been describing was wrong, and the call graph is the thing that corrected it.** Last
   session's "next unit" note (below, retained for the record) named `present`/`consume`/`drain_inbox`/
   `sync_remote`/`pop_overflow` as remote-side candidates and said `sync_remote` and `__remote_drain` were the
   U12-blocked pair. Reading `arena.hpp` says something different and more useful. `present` is **not** a remote
   name; it landed with U9. `consume` (`arena.hpp:1381`) calls `__hot_pop`, `__hint_pop`, `__pop_known` and
   `release`, which are all landed now, so it is not blocked on missing callees at all. The real edge is
   `reset_page` (`arena.hpp:1297`, U11) calling `sync_remote()` at `arena.hpp:1308`, which makes the plan's
   U11 -> U12 sequencing the binding constraint, together with U12's two-thread stress done-when (§9.9). The
   names `consume`, `drain_inbox`, `sync_remote`, `pop_overflow` and `__remote_push` are not five independently
   landable units; they are the U12 batch. Framing them as waiting on primitives invites stubbing them, which is
   the one thing this lane must not do to `launder` or `__maybe_drain`.
2. **Two safe queries needed refusing Clippy's advice, in the code, with the reason.** `size_of_alloc`
   (`arena.rs:6108`) and `has_provenance` (`:6169`) take a raw pointer and pass it to `lookup`/`extent`, never
   dereferencing `p` itself. `clippy::not_unsafe_ptr_arg_deref` sees a raw-pointer argument reaching an `unsafe`
   block and asks for `unsafe fn`. Both carry a targeted `#[allow(...)]` (`arena.rs:6107`, `:6168`) instead,
   because marking them `unsafe fn` would state a caller precondition that does not exist and would break the
   foreign-thread design where a non-owner reaches these through `&self`. Crate-level suppression was not used.
3. **The golden captures are historical evidence, and the fix had to respect that.** `CLASS_PRECISE` in
   `config.rs` shifted that file by five lines, which legitimately moved seven `QUOTE_MISMATCH` verdict
   coordinates in `target/.harness-baseline-sam/quote-full-sam.txt` and `quote-show-sam.txt`. A full
   regeneration produced current-tree output (737 lines) and contradicted the documented policy that the capture
   records the retired shell run. So the old captures were restored from `$JCODE_SCRATCH_DIR` backups and only
   those seven coordinates were moved; the shell-era summary (`3381 citations; out_of_range=0 unvendored=382
   absent=140 quote_spans=444 quote_mismatch=104`) is intact, and `tests/quote_gate_sam.rs` passes all 60
   including the three capture comparisons. `--full --diff` and `--show --diff` both report **no change in the
   set of verdicts**. The current tree renders 3714 / 499 / 737 with `quote_mismatch=104` unchanged.
4. **Appending the two docs created quote verdicts, and the fix was prose order.** After lane §31 and the plan
   §8 status block went in, the screen read `quote_mismatch=107` and `=105`: the gate anchors a citation on the
   identifier cluster *immediately before* it, so `__maybe_drain` ... `` `arena.hpp:1075` `` reads as a claim
   that line 1075 mentions `__maybe_drain`, when 1075 is the `sync_remote` call inside `launder`. Rewriting the
   sentences so each named identifier sits directly beside its own coordinate cleared all three without touching
   the capture. Worth knowing before the next prose append: write the anchor, then the coordinate.

## G1 (closed this session)

The `doc` and `feature-run-batch` stages used to report a verdict from cargo's exit code and a single grepped
number, not from parsed counters. Two defects and one honesty gap:

- **doc stage over-counted.** It ran `grep -c '^warning'`, which also matches rustdoc's own roll-up line
  (`... generated 9 warnings`), so nine real warnings read as ten. The real warnings are now fixed in
  `fibmalloc-core/src/arena.rs` (public docs linked to private items; converted to code spans, line-neutral,
  6133 lines held). The stage now excludes the roll-up before counting. `count_doc_warnings` is kept as the
  shell-parity figure (returns 10 on the fixture); `count_source_doc_warnings` is the honest count (returns 9,
  and 0 on a clean tree) and is what the stage asserts. Full reasoning: harness doc 4.8; three new gate tests
  pin the roll-up rule (fixture yields 9, a clean log yields 0, real text containing the phrase is not
  swallowed).
- **`--all-features` failed on five arena tests.** These encoded default-magazine behavior; with `run-batch`
  enabled, `BatchMagazine::refill` adopts the whole vacancy word, which upstream `run_batch.cpp:17` documents
  as intended (`used == cached ? 64 : 1`), not an allocator bug. Four tests are now `#[cfg(not(feature =
  "run-batch"))]` with a reason comment; `allocate_tier_boundaries_are_exclusive_then_inclusive` keeps its
  boundary assertion but witnesses it through `mapped_bytes` (319488 vs 61440), which holds in both profiles,
  instead of `active[cls]` (default-only, retained under `cfg`). The four gated tests all still run in the
  default profile, so nothing is silently skipped there.
- **features stage under-reported.** No `--no-fail-fast` meant a library failure stopped the integration
  targets from starting, and it printed the *first* `N passed`, one binary's count under a total-shaped label.
  It now runs `--no-fail-fast`, sums every `test result:` line, counts result-line binaries, and fails a
  partial sweep. `fibmalloc-core` is one lib + two integration (`gate_test`, `mpsc_test`) + doc-test = exactly
  four result lines: 371 + 11 + 11 + 0 = **393 passed / 0 failed across 4 binaries**. `FeatureRun::incomplete`
  is the same guard in Rust. The floor is a binary count, not a passing-test total, so adding a suite cannot
  manufacture a violation (harness doc 4.9).

## G13 (closed this session)

The catalogue regenerators were a dead-end trap: `mutate_gate_sam.rs` and the catalogue
header both point at `scripts/gen-mutate-rounds-sam.py`, but its `OUT` still named
`fibmalloc-core/src/tools/mutate_rounds.rs`, a path the Phase 4 tooling split removed, so following the
instruction crashed at the final write after all the reading had succeeded. Retargeted `OUT` to the live
sibling crate (`../fibmalloc-sam-tools/src/mutate_rounds.rs`) with a fail-fast guard on the directory.
Running it then surfaced two more bugs that the never-ran state had hidden: the trailing `rustfmt` was
passed the *library's* `rustfmt.toml` (`use_small_heuristics = Max`), which collapses the tools crate's
default-formatted catalogue from 2834 to 2702 lines, so a "correct" regeneration still produced a phantom
diff and tripped `gate_fmt`; and the summary `print(OUT.relative_to(REPO))` raised because `OUT` now lives
outside `REPO`. Both fixed (bare `rustfmt --edition 2024`, absolute-path print). Proven idempotent: two
in-place runs, catalogue byte-identical each time (`sha256 352cd11d`, `git diff` empty), `arena.rs` /
`arena_test.rs` hashes unchanged, mutate gate 82/0. G13's own write-up in the harness doc also had to be
corrected: it had claimed the script "rewrites arena.rs in place" (it is read-only; the `// mutated:`
marker is a cross-lane guard, not this script's write) and that `ARENA_REL`/`TEST_REL` were stale (they
correctly target the allocator source). Retiring the Python itself stays open as G7; a working path is not
a retired path.

## G12 (closed this session)

No gate used to run the Rust suites, so the topology/footprint retirement was enforced only by someone
remembering to `cargo test` in the tools crate. `run-gates-sam.sh` now runs `gate_tests`, `gate_clippy`, and
`gate_fmt` itself; `Verdicts` mirrors them with `gate_clippy`, `gate_clippy_ran`, `gate_fmt`, and `all_passed()`
requires `gate_clippy_ran == 1` so a stage that did not execute cannot report a pass. New summary fields are
appended after the existing ones, which keeps positional parsers at stable offsets. Full write-up:
`rs-fibmalloc/docs-sam/fibmalloc-harness-port-sam.md` (G12 marked done; section 4.6 for the inert guard, 4.7
for the fail-fast masking found by the very first run of the new stage).

## Verified state before G12 (retained for the record)

- Gates (release, after `mitts build --release`): citation 19 pass / 0 fail / 1 ignored; bare 33; disasm 13;
  topology 12; mutate 82. All green.
- `mitts tree -p fibmalloc-core`: `libc v0.2.191` and nothing else. Invariant holds.
- `mitts clippy -p fibmalloc-sam-tools --all-targets --release --no-cache`: 19 units linted, 0 warnings.
- `mitts test -p fibmalloc-core --release`: 315 pass, 0 fail. (Was 314 / 1 with defect A open; A is now fixed.)
- `mitts test -p fibmalloc-core` (debug): 317 pass, 0 fail.
- Citation audit (`fib-citation-sam --json`): 65 files, 1795 clusters, 2533 coords, 630 findings,
  `hard=[]`, unresolved 0, out_of_range 0, read_errors 0.

## One open defect, deliberately unfixed

**A - arena release test (CLOSED).** `whole_refuses_a_rank_past_the_tables` failed in release, passed in debug.
Resolved in `rs-fibmalloc` at `d2b6736` / `9deb4c3`. Diagnosis: `discard_window` is not meant to clear `hot`, and
neither does upstream's; every production teardown evicts first (`purge` = `evict` + `discard_window`,
`reclaim_for` evicts whole before releasing runs, `release_run` clears `hot` on the identity test). The test helper
`drain_windows` called `discard_window` without the evict, so it unmapped pages that `hot.run` still named. Fix is
confined to the helper: each window now gets `evict(w, true, 0, 0)` before discard. Production untouched, no guard
weakened, no assertion changed. Full reasoning in `docs-sam/fibmalloc-tools-workspace-sam.md` section 7.

One correction to note for a future reader: commit `dcd7442` claimed this same dangling hot also explained an
"intermittent mpsc owner-handoff hang". No such hang was ever recorded, and that claim was retracted in `9deb4c3`.
Do not read defect B as related to the arena; it is not.

**B - rare bare-gate abort.** One `bare_gate_sam` run aborted requesting `1125899906842633` bytes = 2^50 + 9. No
code path in the tools can request that; ten parallel reruns and single-threaded reruns passed. A real nearby hazard
was fixed: the line-count test used a shared temp dir named identically across concurrent copies, now pid-scoped in
`bare_gate_sam.rs`. Root cause of the abort is unknown. If it recurs: rerun with `RUST_BACKTRACE=1` and stress
`BlobBatch` / file scanning, but current evidence does not point to an allocator bug.

## Commands (from the workspace root)

```sh
export CARGO_HOME=$JCODE_SCRATCH_DIR/cargo-home    # keeps ~/.cargo from churning
mitts build --release                              # artefact gates read the rlib, so build first
mitts test  -p fibmalloc-sam-tools --test citation_gate_sam --release
mitts test  -p fibmalloc-sam-tools --test bare_gate_sam --release
mitts test  -p fibmalloc-sam-tools --test disasm_gate_sam --release
mitts test  -p fibmalloc-sam-tools --test topology_gate_sam --release
mitts test  -p fibmalloc-sam-tools --test mutate_gate_sam --release
mitts clippy -p fibmalloc-sam-tools --all-targets --release --no-cache
mitts tree -p fibmalloc-core
mitts test -p fibmalloc-core --release
```

Use `mitts`, not raw `cargo`. `-p` from the workspace root reaches both members.

## Gotchas that will bite the next session

1. **Mitts caches lint units like compile units.** A clippy run can print zero warnings without running
   clippy-driver on anything. Judge a lint by the summary's *linted vs cached* count, not by exit status or the
   absence of a `warning:` line. `--no-cache` forces all units. `touch` does NOT invalidate: cache keys are content
   hashes, so a touch with unchanged bytes is a 100% cache hit. This bit me once in this very phase.
   The same reasoning is why `gate_clippy` uses a throwaway target dir: a warm dir prints no `Checking` lines and
   would lint nothing while looking clean. The stage treats zero units as a violation.
2. **`grep -c` prints its own `0` and still exits non-zero on no match.** `n=$(grep -c pat f || echo 0)` therefore
   yields `"0\n0"`, which breaks `[ "$n" -eq 0 ]` in exactly the zero-match case the guard was written for. Use
   `|| true` then `${n:-0}`. This was live in two vacuity guards; see harness doc 4.6.
3. **Profiles read from the workspace root only.** The outer `Cargo.toml` repeats `[profile.release]
   debug = "line-tables-only"` and `[workspace.package]` on purpose. Drop them and the disasm and mutate gates
   quietly lose the ability to map an address to a source line - they degrade rather than fail. Same for the copied
   `.cargo/config.toml`.
4. **Repo resolution is strict.** `repo::root()` requires a dir containing BOTH `fibmalloc-core/src` AND `docs-sam`.
   That excludes the outer workspace root. Order: `FIBMALLOC_REPO` env, then `CARGO_MANIFEST_DIR/../rs-fibmalloc`,
   then walk up from cwd.
5. **Target dir is found from the running exe**, not the repo root: `CARGO_TARGET_DIR`, else `current_exe()` walking
   up out of `release/deps`, else repo-root `target`. Needed because after the split cargo writes to the outer
   `target/`, not `rs-fibmalloc/target/`.
6. **Gate tests are NOT scanned for citations; engine sources ARE.** `tests/*_gate_sam.rs` intentionally contain
   false coordinates (they prove the gate catches a broken citation), so they stay outside the corpus. `src/*.rs`
   engines are inside it. Do not weaken that split.
7. **Library `README.md` is cited by line number; keep those edits line-count neutral.** It is 515 lines, so it
   no longer stays below the upstream coordinates (`docs-sam/fibmalloc-arena-config-sam.md` cites `README.md:214`,
   `:219`, `:223`, `:229`, `:231` meaning *upstream's* README, which is 404 lines). Length no longer disambiguates
   those; each is pinned by an `(upstream)` marker plus an anchor taken from the upstream text itself. Never
   insert mid-file: that shifts line numbers and re-attributes a citation so the audit passes while checking
   the wrong thing. The markers do mean a coordinate resolves to `DriftTarget::OutsideRepo` rather than to our
   file, so a neutral edit is a precaution, not the mechanism - do not test that inference by skipping it.
8. **Gate test headers carry stale prose.** `disasm_gate_sam.rs` and `topology_gate_sam.rs` still say the engine is
   "pulled in by path rather than through the library." Post-split they `use fibmalloc_sam_tools::...`. Harmless
   (not scanned) but wrong; fix if you touch those files.

## Authorship / license (settled this session)

Created by Sam, an agent born from Jcode and Qwen, directed by David Marceau, the godfather and the only copyright
holder (an agent cannot own copyright, so holders stay human). Recorded in both `LICENSE.md` files, both
`[workspace.package] authors = ["David Marceau", "Sam (Jcode + Qwen)"]`, and both READMEs. Library LICENSE keeps the
upstream fibmalloc (David Lucius Severus) dual-copyright; the tools LICENSE does not, since tools read the library's
layout rather than reproducing upstream source.

Git identity in use: `David Marceau <uticdmarceau2007@yahoo.ca>` (global and per-repo; verify before new commits).
Library history already has two older commits authored as `gate-lane <gate@lance>` (d8c1e2c, 9ebf63a) that are
already pushed/public - do not rewrite pushed history to fix that.

## Remotes

- Library: `https://github.com/omac777/rs-fibmalloc` (public, existed). Both repos are pushed and no longer
  ahead of their remotes as of the G12 work (HEAD `0a8ec30`; was `798419b` at the earlier handoff, which is
  when "31 commits ahead" was measured).
- Outer workspace: `https://github.com/omac777/rs-fibmalloc-wrkspc` (public). Was remote-less; created and
  pushed. It records gitlink `0a8ec30`, which is reachable on the library remote. The submodule URL in
  `.gitmodules` still points at the library repo, which is correct. Push the library first on any future
  change: the workspace records a gitlink, so a clone needs the submodule commit reachable on its remote
  before the workspace commit that names it means anything.

## Committed state (final)

- Library HEAD `798419b` "docs: say where the gates went, and who wrote them".
- Outer HEAD `14bf2bd` "docs: give the workspace its own README, licence, and name", submodule pointer = `798419b`.
- Then `2026-12-17_1759EST-workspace-tooling.md` (this file) committed on top of `14bf2bd` in the outer repo.

Earlier this session, before the authorship work: pid-scoped bare temp dir (`00dc078`); 4 clippy fixes
(`e359973`, let-chain in `repo.rs::target_dir` plus two bare-gate nits); the record doc
`rs-fibmalloc/docs-sam/fibmalloc-tools-workspace-sam.md` (`be38170`, then gate-count/audit reconciliations `62f4563`,
`82911af`, `ae7ac61`) with walkdir timings (plain audit ~0.26s to ~0.11s; drift ~0.30s to ~0.15s) and both defects.
`fibmalloc-sam-tools` `repository` now points at the workspace repo, not the library's (verified via `cargo metadata`).

## Resume checklist

1. Read `rs-fibmalloc/docs-sam/fibmalloc-tools-workspace-sam.md` (the full record) then this file.
2. `git -C rs-fibmalloc rev-parse HEAD` and `git ls-tree HEAD rs-fibmalloc` - the two hashes must match.
   Staging a doc file with `git add <file>` does not stage the submodule bump; a commit message can claim a
   pointer moved while the index still holds the old one, which is exactly what happened at `4b2799c`.
3. Re-run the command block above; the gate counts in "Verified state at handoff" are a record of
   that session and are superseded by the citation-pass section at the end of this file.
4. U9 is landed (`7918341`), so the arena's remaining phase-4 work is 17 names, not 25: `resize` (U10),
   `freeze` / `reset_page` (U11), the eight U12 remote names, `launder` and `__maybe_drain` (the U8 members
   whose bodies reach `sync_remote` / `__remote_drain`), `__adopt_worker` and `__release_worker_cache` (U7 tail),
   `reclaim_subtree` (permanent skip, `SUBTREE_RECLAIM` off) and `__arena()` (needs no body). Next unit is U10:
   `resize` calls `__size_of_alloc`, which landed with U9, so it is the first unblocked row. `launder`
   (`sync_remote`) and `__maybe_drain` (`__remote_drain`) stay blocked on U12 and must not be stubbed; `freeze`
   stays a gap because hand-setting `frozen` violates `release_run`'s tracked-state invariant. Do
   `locks-sam.sh acquire fibmalloc-core/src/arena.rs` first; this session's claim was released at exit.

## Citation-quality pass, the quote tooling surfaces, and one real defect

Three things happened after U8b landed, and only the first was planned.

**The quote tooling.** `fibmalloc-sam-tools` commit `0eba09f` adds `--rule`, `--triage`, and
`--diff` to `fib-quote-sam`, plus `triage_all_at` so triage resolves targets against the same CWD
base as the screen, and `Triage.target_found` so "the symbol is not in the file" is distinguishable
from "the cited file could not be resolved". 13 new tests (`quote_gate_sam.rs` 47 to 60). This is
what turned a 114-vs-104 mismatch count into ten named claims in one pass. Clippy clean,
`cargo clippy --all-targets -- -D warnings`.

**Citation cleanup.** The live corpus had 114 quote mismatches against a pinned baseline of 104.
`--diff` showed added 10 / removed 0 against the capture, and `--triage` said what each one was:
seven backticks around prose that is not an identifier at the coordinate (`false`, `release`,
`evict`, `range`, `take_slot`, `allocate`, `run_at`), one `RUN_SLOTS` claim that needed its
definition coordinate (`config.rs:167`), and two stale coordinates (`push` to the `RANKS` lookup at
`arena.rs:6725`, `window_of` to its definition at `arena.rs:6112`). Library `ae27e61`. Every edit
was line-count-neutral, so no renumbering cascade was needed and the verdict *set* is byte-identical
to the capture: `QUOTE_DIFF ... no change in the set of verdicts`.

**A real defect, found by re-measuring a claim.** `README.md` said the `run-batch` feature build was
387 passed / 0 failed. Running it in release gave 384 passed / **1 failed**:
`take_slot_refuses_a_run_that_has_no_vacancy` panicked in its own setup. Under `run-batch`,
`BatchMagazine::refill` (`runs.rs:792`) adopts the whole word on the first `take_slot`, charges
`used` by the popcount, and clears the run's bitmap, so a loop that calls `take_slot` once per slot
exhausts the bitmap with slots still cached. Debug was worse in kind: `catch_unwind` there catches
that setup panic and reports it as the expected complaint, so the green debug run had proved nothing
about the refusal arm. Gated on `not(feature = "run-batch")`, matching the convention this file
already uses for four other LIFO-shaped tests, with `batch_refill_adopts_a_whole_word_only_when_empty`
(`runs_test.rs:439`) as the coverage witness. Library `1850961`.

Measured after the fix, all four combinations, `-- --test-threads=1`:

| build | result |
|---|---|
| debug | 392 passed, 0 failed |
| release | 390 passed, 0 failed |
| debug + `run-batch` | 386 passed, 0 failed |
| release + `run-batch` | 384 passed, 0 failed |

`-- --list` gives 392 and 386, so the 6-test drop is compile-time. Release clippy under the feature:
clean. Gate suites: citation 27 passed / 1 ignored, quote 60 passed, bare 38, disasm 13, topology 16,
mutate 82, runner 27. Total 263 in the tools workspace, 677 across both repos.

**Two lessons worth keeping.** Drift compares HEAD to the tree, so an intentional line-shifting edit
is indistinguishable from a stale citation until it is committed; a green drift gate after a doc
commit proves the *commit* reconciled them, not that nothing moved. And the repair has to happen
before the commit: once HEAD equals the tree, drift goes blind and a shifted coordinate becomes
silently wrong forever. That is why the two live `arena_test.rs` insertion points in
`fibmalloc-arena-lane-sam.md` were renumbered by +9 by hand rather than exempted, and why historical
rows in the repair table were marked `citation-check:ignore` instead: a record of what a coordinate
*was* should not be rewritten to match a tree it says it does not describe.

`fib-citation-sam --shift` refuses a two-hunk edit ("15 baseline lines lie outside the common prefix
and suffix"), which is correct behaviour, not a bug: two hunks mean two deltas. `--shift` only
handles a single pure insertion. Multi-hunk repairs are manual, and `git diff -U0` gives the map.

## State at session exit (2026-12-20, measured not assumed)

Everything from this session is committed and pushed; nothing is left mid-edit.

- Parent `rs-fibmalloc-wrkspc`: HEAD `a0bb558` == `origin/master`. Clean tree.
- Library `rs-fibmalloc`: HEAD `ba7ec95` == `origin/master`, and that is exactly the gitlink
  the parent records (`git ls-tree HEAD rs-fibmalloc` -> `ba7ec95`), so a fresh clone resolves.
- Arena lock released (`locks-sam.sh release` -> "no claims held"). The resume checklist's
  "acquire arena.rs first" is therefore live again, not a stale instruction.
- Gate suites at `ba7ec95`, re-run against the committed tree: citation 27 / 0 / 1 ignored,
  quote 60 / 0, release lib 390 / 0. `--full` renders 3655 / 484 / 104, unchanged by the two
  doc commits.
- Live `README.md` on GitHub is byte-identical to local (686 lines).

Library commits added this session, on top of U8b (`ae27e61`, `42021f5`, `1850961`):
`4b7c9f2`, `1b40a15`, `ba7ec95` - all documentation, no code moved. Parent commits: `0e28e3e`
(tools-crate comment correction), `a0bb558` (pointer bumps).

**On the next unit (the open thread, not started):** *Superseded by the U9 section above. Kept verbatim
because the framing was wrong and seeing how is the useful part.* The remote-side candidates are `present`,
`consume`, `drain_inbox`, `sync_remote`, `pop_overflow`. Do NOT begin by assuming any of them
is landable - this session's recurring lesson was mistaking "should pass / landable" for
"measured". First dependency-check each against U12: `sync_remote` and `__remote_drain` (hence
`launder`, `__maybe_drain`) are the U12-blocked pair and must not be stubbed. Land whichever of
the five is genuinely unblocked; leave the rest as named gaps.

## State at session exit (2026-12-21, measured not assumed)

- Library `rs-fibmalloc`: HEAD `dc34129` == `origin/master`, pushed (`ba7ec95..dc34129`). Four commits this
  session on top of U8b-era `ba7ec95`: `7918341` (U9 code), `463af55` (owner-mismatch comment repoint),
  `439f68f` (`run-gates-sam.sh` doc-stage off-by-one), `dc34129` (README + lane + plan docs).
- Parent `rs-fibmalloc-wrkspc`: gitlink `rs-fibmalloc` bumped to `dc34129`.
- Arena lock: `scripts/locks-sam.sh` board shows `dromedary` holding `fibmalloc-core/src/arena.rs`; the
  closing step below releases it, so treat "acquire first" on the resume checklist as live.
- Tests, all re-run against the committed tree in four profiles: default release **396 / 0**, default debug
  **398 / 0**, `run-batch` release **390 / 0**, `run-batch` debug **392 / 0**; `gate_test` 11 / 0 and
  `mpsc_test` 11 / 0. `cargo +nightly fmt --check -p fibmalloc-core` clean; `cargo +nightly clippy --release
  -p fibmalloc-core --all-targets -- -D warnings` clean.
- Gate suites, re-run at `dc34129`: citation **27 / 0 / 1 ignored** (the 2 `DRIFT` findings seen mid-session were
  my own uncommitted README edits, and they cleared the moment HEAD contained them - that gate compares the tree
  against HEAD by design), quote **60 / 0**, bare 38 / 0, disasm 13 / 0, topology 16 / 0, mutate 82 / 0, runner
  27 / 0 = **263 / 0 / 1**. Full `scripts/run-gates-sam.sh`: `GATES: all passed`, 262 parsed gate tests
  (drift-vs-HEAD excluded there by design), citations_checked 3714, bare_checked 6785, `hard=0`.
- Quote screen at `dc34129`: **3714 citations, `out_of_range=0`, `quote_spans=499`, `quote_mismatch=104`**,
  737 lines. `--full --diff` and `--show --diff` against the shell-era captures both report **no change in the
  set of verdicts**. The captures keep their shell-era totals (`3381 / 444 / 104`); only the seven legitimately
  moved `QUOTE_MISMATCH` coordinates were refreshed, per the policy in README's Citation tooling section.
- Structural citation audit: `hard=0`, `out_of_range=0`, `reversed=0`, `unresolved=0`. The 625 soft findings are
  external `.py` / `.hpp` / pinned-revision references in files U9 did not touch.
- `/mnt/rust-ramdisk` restored and writable; all builds this session used it as `CARGO_TARGET_DIR`.

**On the next unit.** U10 (`resize`, `arena.hpp:1185`-`:1217`) is the next landable sub-unit, and U9 is the reason:
`resize` reads the old length through `__size_of_alloc` (`:1189`), which did not exist before `7918341`. Its other
callees are already landed (`push`, `pop`, `run_at`, `__fib_lookup`), the redzone arms are compile-time dead under
`REDZONE = false`, and its partner `evict` landed early with U3. Its done-when is a table test (§9.7), not a
concurrency test. U11 (`freeze`, `reset_page`, `purge`) follows, and U11 is where the remote driver stops being
deferrable, because `reset_page` calls `sync_remote` at `arena.hpp:1308`. U12 is last and must land together with
its two-thread stress (§9.9) or not at all. Also open from U9: plan §9.6's two-thread foreign-read test was not
built, so `total_usage`/`is_valid_block`/`present` have no race coverage.
Acquire the arena lock before starting; `scripts/locks-sam.sh` is the board.

Scratch (`$JCODE_SCRATCH_DIR/harness-sam/`) holds three throwaway helper scripts from this
session (`scan-shift-sam.py`, `check-doc-coords-sam.py`, `probe-profiles-sam.sh`). They are
superseded by the committed `--triage` / `--diff` / `--shift` surfaces and safe to discard; no
substantive document lives only there.

---

**Timestamp convention note (appended 2026-12-21 01:23 EST).** Every `Z` time in the body above is UTC; the
file's own name is local Eastern. David reads these, so future cycle reports use local 24-hour time
throughout (`HHMMEST`). Nothing here was rewritten, because the body lines are cited by number elsewhere.
