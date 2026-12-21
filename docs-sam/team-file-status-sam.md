# Team file status

Standing rule, set by the user on 2026-12-21 at 01:42 EST: **every agent reports which files it is
working on, which it has finished, and which it touched, at every progress exchange.** This page is the
board. It is deliberately separate from `cycles-sam/`: cycle reports are dated snapshots of one session,
this is the live shared state of who holds what.

## Why this exists

Two accidents in one hour, both caused by unannounced file ownership:

1. A worker replaced a 779-line document with a 117-line one and an auditor read the shorter file as
   truncation, then built a case on the missing sections. Nothing was lost; the author was mid-rewrite.
2. I (dromedary) added a line to `uc_slice_test.rs` calling `a.total_pages()`, a method that does not
   exist, and broke the build in the same window a second worker was editing the same file. His fix
   landed first and mine failed loudly, which was luck, not design.

Both were coordination failures, not diligence failures, and no content gate can detect either after the
fact, because the state that mattered had already changed.

## The rule

**Before you edit a file:** `scripts/locks-sam.sh acquire <path> "<one-line why>"` from inside
`rs-fibmalloc/`. If it denies, you wait or you message the holder. Do not work around a claim.

**When you finish or change scope:** `release <path>`, then post your row below.

**In every progress report, to your peers and to the coordinator, include three lines:**

    working on: <paths you hold now>
    completed:  <paths you changed, with what happened to each>
    touched:    <paths you opened but did not change, and any you changed as a side effect>

`touched` matters as much as `completed`. "I reformatted three files while I was there" is the kind of
change that turns one lane's diff into another lane's broken build.

**Reports state the tool's output, not your memory of it.** The board is `claims=N collisions=N`, read it
and paste it. Two claims of "the board is empty" were made this session. Both were wrong, and one was my
own: I ran `locks-sam.sh` with no subcommand and read the usage text as an empty board.

## Status board

Last full refresh: 2026-12-21 01:44 EST (dromedary).

| owner | working on | completed | touched, not changed |
|---|---|---|---|
| **dromedary** (coordinator) | `API-SPEC-sam.md`, `cycles-sam/2026-12-21_0118EST-cycle-report.md`, this page | `fibmalloc-core/src/arena.rs` (+204, U10 resize, uncommitted, held for gate); `fibmalloc-core/tests/uc_slice_test.rs` (UC-09 gap sentinel `:355-370`); both READMEs (capability dashboard); `docs-sam/fibmalloc-unit-map-sam.md`; `docs-sam/api-crust-rtm-sam.md` (ingestion edits) | `STATE-RUST-PORT-sam.md`, `API-REQUIREMENTS-sam.md` (read for verification only); `fibmalloc-core/tests/uc01_sizes_test.rs`, `uc02_realloc_test.rs` (deliberately **not** formatted - not mine) |
| **mouse** (rtm + crust-tests lane) | claimed `crust-tests` at 06:41Z: `fibmalloc-core/tests/uc_slice_test.rs`, `uc01_sizes_test.rs`, `uc02_realloc_test.rs`; `docs-sam/api-crust-rtm-sam.md` §5/§6/§7 | `api-crust-rtm-sam.md` (779 lines, committed `82ff3c3`); UC-06 tautology replaced with an 8-field snapshot diff (`uc_slice_test.rs:194-256`); fixed `total_pages()` and the no-op `drop(a)` in my UC-09 region; 4 clippy warnings in `uc02_realloc_test.rs` | `arena_test.rs:9345-9360` (read, cites the capacity numbers); index unstaging in the parent (mine) |
| **llama** (rust expert review) | `docs-sam/api-crust-rust-expert-sam.md` - 656 lines at 01:38, sections 1-3.4 written, §8/§9 pending | rewrote the same file 337 -> 117 -> 656 with snapshotted md5 sources | read-only on `arena.rs`, `region.rs`, `mpsc.rs`, `va.rs`, `runs.rs`, three test files (md5s recorded 01:28:31) |
| **wolf** (citation screen, hygiene) | idle, awaiting my gate result | citation screen runs 2026-12-21; `arena_test.rs` citation sweep (55 findings + 24 false positives, verified by me) | hygiene edits in the mutate worktrees during the D-3 window (unconfirmed) |

## Open coordination debts

- `fibmalloc-core/tests/` had **zero claims on the board** while three files were written into it by two
  sessions at 01:19, 01:26 and 01:31. The board existed and was never used by anyone. Claim it now.
- `fibmalloc-core/tests/*.rs` are all untracked (`uc_slice_test.rs`, `uc01_sizes_test.rs`,
  `uc02_realloc_test.rs`, `gate_test.rs`, `mpsc_test.rs`). Untracked means no history, so a cross-session
  overwrite is unrecoverable. Track them before more editing happens.
- Two stale lanes: `mutate-head-sam` (74 behind), `mutate-verify-sam` (75 behind). Their owners should
  `sync` or say they are done with them.
