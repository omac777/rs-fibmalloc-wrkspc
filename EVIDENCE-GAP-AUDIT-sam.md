# Evidence persistence audit (2026-12-26)

Prompt: row 13 was closed on the rule that every dashboard number must be derivable from a committed
artifact. Checking that rule across the whole dashboard found it holds for four rows and fails for six.
This file states what was measured, with the command that reproduces each line.

## Method

- `fibmalloc-sam-tools/evidence-sam/` is the only evidence directory in either repo:
  `find . -type d -name 'evidence*' -not -path './target/*'` returns exactly one hit.
- Committed reports: `git ls-files fibmalloc-sam-tools/evidence-sam/ | wc -l` = 24, all of them prefixed
  `batch-`, `prewarm-`, `teardown-`, or `usage-`.
- For each row family, the sweep tier was checked for two things: a `write_evidence` function (so a run
  persists) and an `evidence_path` / `evidence-sam` read (so a committed report is re-read by a test).
  `rg -l 'fn write_evidence' fibmalloc-sam-tools/tests/*.rs` returns four files: `mutate_usage_sam.rs`,
  `mutate_teardown_sam.rs`, `mutate_batch_sam.rs`, `mutate_prewarm_sam.rs`.
- No file anywhere in either tree contains an `align-`, `zeroed-`, `alloc-`, `free-`, or `resize-` report
  header: `rg -l --hidden '^round: (align|zeroed|alloc|free|resize)'` returns nothing, and
  `git status --porcelain --ignored` shows no stray untracked evidence.

## Result

| Row family | Tier persists a report | A test re-reads it | Committed reports | Dashboard prose cites them |
|---|---|---|---|---|
| `zeroed` (rows 1-5) | no | no | 0 | no |
| `alloc` (rows 1, 3) | no | no | 0 | no |
| `free` (row 2) | no | no | 0 | no |
| `resize` (rows 3-4) | no | no | 0 | no |
| `align` (row 6) | no | no | 0 | no |
| `usage` (row 7) | yes | yes | 6 | yes |
| `prewarm` (row 8) | yes | yes | 5 | no |
| `teardown` (row 9) | yes | yes | 4 | no |
| `batch` (row 13) | yes | yes | 9 | yes |

`fibmalloc-sam-tools/evidence-sam/` appears three times in `README.md`, at lines 50, 80 and 86, and all three
belong to rows 7 and 13. No row 1-6 sentence cites an artifact that does not exist. Rows 7 and 13 are the two
whose prose names the directory and a `*_union_closes_the_row_sam` checker, and both have the reports and the
checker. Rows 1-6 claim mutation evidence only as "mutation batteries in `fibmalloc-sam-tools`", which is true:
the rounds exist and run. They simply leave nothing on disk.

The table's last column previously said row 6 claimed `evidence-sam`. That was my error, the third in this file,
and it is the error `mutation-oracle-auditor` describes as rule 10, trust reading over recall. Corrected by
reading all three `rg` hits rather than one. The two earlier errors were a `galloc-1..4` naming scheme quoted
from a recap that never existed, and test counts taken from a `fn` grep.

Sweep counts differ from edit counts, because a family sweeps the same edit against several batteries. Two
numbers, both read out of the tier assertions rather than guessed:

| Family | `Mutant::` constructions (distinct edits) | `TOTAL` (sweeps = one rebuild each) |
|---|---|---|
| `zeroed` | 13 | 25 (pinned in `mutate_zeroed_sam.rs:106`) |
| `align` | 21 | 51 (pinned in `mutate_align_sam.rs:112`) |
| `alloc` | 14 | 14 (`ALLOC_MUTANTS.len()`, single round) |
| `free` | 35 | 35 (`FREE_MUTANTS.len()`, single round) |
| `resize` | 12 | 12 (`RESIZE_MUTANTS.len()`, single round) |
| **unbacked total** | **95** | **137** |

For comparison, the four backed families: usage 38 edits, prewarm 20, teardown 20, batch 52.

## Why the tiers do not catch it

`mutate_align_sam.rs:588` and the four siblings named above build a `Report` and then
`eprint!("{}", report.text())`. The report goes to stderr and dies with the test run. The assertions that
follow check the report in memory, so the tier is green whether or not anything was written to disk. The
row 7-9 and row 13 tiers call `write_evidence(r.name, &evidence_text(...))` *before* their checks, with the
comment that discarding the evidence of a failure is how a row ends up argued instead of measured. That
convention simply predates the five older tiers.

Two of the older tiers also pass a display label with a space to the sweep helper (`sweep_round(r, &mut
runner, "align facade")`), where the batch convention asserts `r.name == label` so a report cannot be
misfiled. That equality assertion is absent from the five older helpers.

## What this does and does not mean

It does **not** mean rows 1-6 are untested. The batteries exist and pass; the mutation rounds exist and are
runnable behind `FIBMALLOC_MUTATE_FULL=1`; the union claims in the README are consistent with the tables in
`mutate_rounds_*.rs`. Row 6's `align_expectations_are_recorded_and_stated_sam` pins `TOTAL == 51` and the
per-table sums, which is a static check, not a measurement.

It does mean that rows 1-5 and row 6 carry a `100` whose mutation column (`B`) cannot be re-derived from any
committed file, which is the standard row 13 was held to. The difference is procedural, not a claim of wrong
numbers: for rows 7-9 and 13 a later reader can open a report and check the tally, and for rows 1-6 they
cannot. To state it the other way round, my first draft of this file asserted that row 6's prose cited the
evidence directory; it does not, and that assertion was mine rather than the document's, which is the same
error rule 10 of the skill describes.

History note: `rs-fibmalloc` commit `5f8c62b` (2026-12-24) deleted a `docs-sam/evidence-sam/` tree, which
might look like the loss of this evidence. It is not. That tree held the pre-row-era gate and round-2 logs
(`mutation-round2-sam.json`, `resize-keep-scenario-sam.log`), none of them round-family reports, and the
align tier was authored the same day in workspace `de8b880` with no `write_evidence` in any version of it
(`git log --all -S'write_evidence' -- fibmalloc-sam-tools/tests/mutate_align_sam.rs` is empty). The evidence
was never written, not lost.

## Battery census (the part that affects rows 11 and 12)

Two batteries are executed by sweep runners recorded in committed evidence, and named in neither
`README.md` nor `API-SPEC-sam.md`. Test counts are from `cargo test -p fibmalloc --test <name> -- --list`,
not from grepping for `fn`, which also counts helper functions and helpers called by the preloaded child:

| Battery | Tests | Passes today | Declared as a judge by | Named in committed evidence | Named in docs |
|---|---|---|---|---|---|
| `global_allocator_sam` | 9 | 9/9 in 0.21s | `USAGE_ROUTE.filters` | yes, the `cargo:` line of `usage-route-20261225-061051.txt` | no |
| `abi_interpose_sam` | 5 | 5/5 in 0.49s | `ALIGN_ROUTE`, `ALIGN_ABI`, `USAGE_ROUTE`, `USAGE_ABI` filters | yes, in `usage-route-*.txt` and `usage-abi-*.txt` | no |

That is the strongest form of this evidence, since it records the command that ran rather than a test's
recollection of it. `usage-route-20261225-061051.txt` line 3 (the file was renamed with its sweep timestamp
later the same day; content unchanged):

```text
cargo: test -p fibmalloc --test abi_interpose_sam --test global_allocator_sam -- \
       interposed_symbols_serve_a_real_process release_spare_keeps_what_is_live \
       queries_on_std_owned_memory_are_consistent
```

The align rounds are the gap in this table: `align-route` and `align-abi` each declare
`interposed_symbols_serve_a_real_process` as their only filter, so row 6's crust claim rests on that battery,
and there is no `align-*.txt` on file to show it ever ran. For rows 7 and 13 the same kind of claim is backed
by that `cargo:` line. This is the persistence gap surfacing as one concrete missing check rather than as an
abstraction, and it is the only row-6 exposure of that kind.

Row 6's actual prose is sound about what it asserts. It claims a union, naming the ten shift edits and the
eleven ABI entry edits, and says the crust was measured through the child. It cites no artifact, so nothing on
the dashboard is contradicted by the absent files; the claims are unfalsifiable from committed evidence rather
than false. The 10/11 split matches the source, verified rather than remembered: `TOTAL =
ALIGN_SHIFT_MUTANTS.len() * 4 + ALIGN_ENTRY_MUTANTS.len()` at `mutate_rounds_align.rs:514`, with the shift
table ending at line 333 and the entry table holding 11 constructions from line 336, giving 10 and 11 and a
pinned total of 51.

That is why rows 11 and 12 read `S = ✗`. `global_allocator_sam.rs:13` declares
`#[global_allocator] static ALLOC: fibmalloc::Allocator`, so every allocation in that process including
libtest's own goes through the arena, which is the level-0 promise for row 11 stated as a test. It has been
in the tree since 2026-12-23 (`51a5548` "facade: install the allocator for real, in a test binary", extended
by `def9454` and `3335484`). Crediting it is a bookkeeping change, not new work.

Two of my own numbers here were wrong on the first pass and are corrected: I wrote 14 and 30 tests, taken
from a `fn`-count script, into a commit message that is already pushed. The real counts are 9 and 5. The
`fn` grep also counts the child-body helpers in `abi_interpose_sam.rs`, which is exactly why a census has to
ask the test harness what exists.

Field names differ by tier and both forms record the command: `usage`, `teardown` and `prewarm` write
`cargo: <args>`, while `batch` writes `runner: cargo <args>`. My first pass called this a "runner line" and
then asserted no such field existed; the first was right about `batch-*.txt` and wrong about `usage-*.txt`.
Both citations above were re-read from the files.

## Naming rule for new evidence (owner, 2026-12-26)

Every evidence file a sweep writes carries a UTC date-time stamp in its name, so no two runs can overwrite each
other, and workers running in parallel cannot clobber each other's output. The convention already exists in the
row 13 tier and new families copy it rather than inventing one (`tests/mutate_batch_sam.rs`):

```text
evidence_write_path(rnd) = evidence-sam/{rnd}-YYYYMMDD-HHMMSS.txt   // line 1488, stamp from 1496
```

The read side is half the rule, not an afterthought (`evidence_path`, line 1454): it accepts only the strict
shape, so `galloc-core-PRE-<stamp>.txt` is kept on disk as the record of a pre-correction run yet never
auto-selected as the sweep evidence, and newest-timestamp-wins is chronological because every field is zero
padded. A bare `{rnd}.txt` is a fallback only. For a new family, writing one is an error: a union checker that
reads the bare name while the sweep writes a stamped one goes green on stale data instead of red on missing
data.

Unique names cover evidence files. They do not cover the shared source tree, which a sweep edits and restores;
that needs the lease at `target/mutate-sweep-sam.lock` (batch 1853), and `mutate_align_sam.rs` uses the same
lease file. Both are required for parallel sweeps: names stop artifact collisions, the lease stops edit
collisions.

## Checked and cleared: per-round `GAP` lines are not uncaught mutations

The committed reports carry a third flag next to `expected`, and reading it first suggests rows 7-9 are not
100: `teardown-core-20261225-102629.txt` reports `killed=2 survived=16` with 26 lines ending `GAP`, and
`usage-scenario-20261225-060952.txt`
has 14. Those numbers look like a dashboard row passing at 100 while its own evidence files 16 survivors.

They are not, and the reason is in the tier's own doc comment (`mutate_usage_sam.rs:933`):

> The pass criterion is the union across the batteries, not this round alone ... Asserting `gaps.is_empty()`
> per round instead would demand what row 6 does not: that each battery independently see every edit.

`GAP` marks a survivor **in that round** which carries no `[equiv]` label. The edit is expected to be caught by
a sibling battery that can reach it. `teardown_union_closes_the_row_sam` is the check that says whether that
happened, and it builds a per-edit view across all four rounds, pushing a gap only when an edit survived
*everywhere* with no label (`mutate_teardown_sam.rs:1375`) or when a labelled equivalence was actually killed
(line 1383), then asserts `gaps.is_empty()` at line 1403 and pins `killed_edits == 17` at line 1345. Row 9's
tier passes today: 20 tests green in 7.5s, `test -p fibmalloc-sam-tools --test mutate_teardown_sam`.

So a per-round `GAP` is coverage reach, not a miss, and the vocabulary is honest. Worth writing down because
the opposite reading is the natural one, I arrived at it, and it would have been a serious-sounding accusation
against work that is correct. The load-bearing artifact is the union checker, which is exactly the thing rows
1-6 do not have.

One consequence for the row 11/12 lane designs: the round table should be authored so the union closes, and
the tier should reuse that shape, since a per-round `gaps.is_empty()` assertion would fail on legitimate
rounds whose battery cannot see an edit by construction.

## Remedy

Add `write_evidence`, `evidence_path`, timestamped names, and a `*_union_closes_the_row_sam` reader to the
five tiers, then run the 15 rounds once with `FIBMALLOC_MUTATE_FULL=1` and commit the 137 sweeps. The naming and
selection machinery is now shared in `fibmalloc-sam-tools/src/evidence.rs`, so a tier only has to call
`evidence::write_unique(r.name, &text)` and read back through `evidence::resolve_report`.

The cost is small and it is measured, not assumed: row 13's four rounds (52 sweeps, 14 + 14 + 14 + 10) wrote
their reports 23, 25 and 8 seconds apart, so roughly two seconds per sweep with incremental debug rebuilds.
137 sweeps is therefore on the order of five minutes of wall time. That figure has a caveat: those three gaps
were measured against a warm `target/` at the end of a long session, and each family edits a different file,
so a cold first rebuild per family is extra and unmeasured. Treat five minutes as a floor, not a budget.

Until it is done, the honest mark for rows 1-6 is `M ✓ E ✓ S ✓ B ½` at 88, with a note that breadth rests on
table checks and a rerun rather than on a committed report, and the score column adjusted to match.

Sweeps take an exclusive lock over the shared source tree, so this must run serially and not while the
row 11 or row 12 lanes are sweeping.
