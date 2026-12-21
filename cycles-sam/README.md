# Cycle reports

One file per work cycle. A cycle is: I work, I report to David, I pause. The file is the record of
what was true when I paused, so the next cycle starts from a measured state instead of a memory.

## Naming

    YYYY-MM-DD_hhmmEST-<subject>.md

Time is **Eastern local** (`America/Toronto` on this box), with the literal suffix `EST`. Not UTC,
not Greenwich mean time, because David reads these. A bare 24-hour clock: no colon, no space, no `T`
separator, no brackets. A file named `2026-12-20_2334EST-u10-resize.md` means 23:34 local on
2026-12-20, which is 04:34 the next day in UTC.

## Required first section: the commit hash pairs

Every report opens with this table, filled from `git log -1` at the moment of writing, never from
memory:

| Repo | HEAD | Commit time (local) | Parent gitlink records | Dirty in this repo |
|---|---|---|---|---|
| `rs-fibmalloc` (library, submodule) | short hash | `%ad` local | n/a | paths, with `git diff --stat` numbers |
| workspace (parent) | short hash | `%ad` local | library short hash | paths |

The "Parent gitlink records" column matters more than it looks. The parent pins the submodule by
commit, so a docs commit inside the submodule does not appear in the parent until the gitlink is
bumped. When those two differ, the parent is describing an older library than the tree on disk, and
any claim of the form "this repo is at X" is ambiguous unless the table says which X it means.

## What belongs in a report

1. What was asked for, in the user's words.
2. What was done, with the measured evidence (command, result, timestamp) for every claim of green.
3. What is still blocked, and on whom.
4. Open decisions reserved to the user.

## What does not belong here

Specs, requirements, and API promises. Those live at the workspace root (`API-SPEC-sam.md`,
`API-REQUIREMENTS-sam.md`) and in `rs-fibmalloc/docs-sam/`. A cycle report is a snapshot, and
snapshots go stale: the oldest one here was corrected by a review that ran before anyone read it.

## Citation safety

This directory is outside the citation screen's scan set, the same reason the workspace root is:
these files carry exact `file:line` references freely, and the screen must not treat them as
assertions about code. They are assertions about a moment.

Proof, not inference (01:22 local): `fibmalloc-sam-tools/src/citation.rs:54` reads
`const SCAN_DIRS: &[&str] = &["docs-sam", "fibmalloc-core/src", "probes-sam", "scripts"];`, all
relative to the *library* repo, plus `ROOT_SCAN_FILES = ["README.md"]` and the tools crate at `:63`.
Then the direct test: a probe file containing `arena.rs:99999` was placed in both `cycles-sam/` and
`rs-fibmalloc/docs-sam/`. The screen reported the second and ignored the first. Probe files deleted
afterwards.
