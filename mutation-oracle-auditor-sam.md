---
name: mutation-oracle-auditor
description: >
  Close a row of a test-evidence dashboard honestly using mutation testing: distinguish a
  false green from a real equivalence, write witness tests that kill specific surviving
  mutants, prove every equivalence claim with a source premise a test re-reads, and keep
  timestamped evidence that a checker can read back. Use when a mutation sweep leaves
  survivors, when a row is about to be marked complete, when an `[equiv]` label is
  proposed, when a "passed the whole battery" claim is written down, or when a rerun would
  overwrite the run it is verifying.
license: MIT
metadata:
  author: davidmarceau (derived from a maintainer session, rs-fibmalloc row 13 / UC-14)
  version: "0.1.0"
  supersedes: a generic version of this description; the load-bearing rules are 3, 4, 5, 7 and 8
---

# Mutation & Oracle Auditing

The failure this exists to prevent is not "untested code", it is **a claim of correctness
that no artifact supports**. A mutation harness makes that claim checkable in one direction
(tests versus code). The rules below make it checkable in the other direction too
(documents versus evidence).

Work the rows in order. Do not mark a row closed before step 7 passes.

## 1. Scope and baseline

- Sweep the code the promise actually lives in, not the layer the docs were written at. If
  the promise is a core mechanism with a thin facade, the core battery is the judge and the
  facade battery is a second, weaker reach (see rule 4).
- Confirm the clean suite passes first and record the count. A baseline that did not run
  makes every later verdict meaningless.
- Prefer a hand-authored mutation table over tool-generated operators: knowing *why* each
  edit is interesting is what lets you argue about a survivor in step 5.
- Sweep the code that changed, and the logic whose failure is expensive, before sweeping for
  its own sake. A mutation score over unchanged code is a poor use of a slow loop.

## 1b. Name which kind of oracle a battery uses

Four kinds. A matrix should say which one each cell uses rather than leaving it implied:

- **Assertion**: the expected value is written down. Cheap, and brittle to an intended change.
- **Property**: an invariant must hold for all inputs - conservation, idempotence, range. This is what a
  bounded-memory or all-handles-distinct cell already is, whether or not it is called that.
- **Differential**: compared against a reference implementation. The C-ABI cells that cross-attribute a
  failure to the system allocator are differential oracles, and so are the traced-vs-untraced cells.
- **Metamorphic**: a relation over input transformations, so no expected value is needed at all. `alloc`,
  `dealloc`, `alloc` of the same size must equal a direct `alloc`; the same path under tracing must match
  the path untraced.

A battery of assertion oracles alone passes a refactor that changes nothing observable and breaks on one
that changes something intended. Naming the kind is how you notice the whole suite is one kind.

## 1c. The oracle is the specification, not the implementation

A witness that only restates what the code currently does converts a bug into a guarantee.
Derive the assertion from the promise (the spec row, the upstream C++ test it came from, the
documented contract), then check the code against it. If the code disagrees with the promise
and the new witness passes by matching the code, you have pinned the bug.

## 2. Classify every survivor. Never accept "survived" as a finding.

Each survivor is exactly one of:

| Class | Test | Obligation |
|---|---|---|
| **false green** | a battery that should see it does not, and no premise explains why | write a witness (step 3) |
| **masked blind spot** | correct behaviour, hidden by a *redundant second code path* | write a witness that forces the unmasked route (rule 3c) |
| **measured equivalence** | behaviour cannot differ, for a stated source or profile reason | premise + premise test (rule 5) |
| **undetectable in this harness** | killing it would hang, corrupt, or needs an unreachable state | say so in the table with the measured reason (rule 6) |

The second row is the one most often mislabelled as the third. Redundancy means the code is
doubly defended, so deleting one defence is invisible while the behaviour stays correct:
that is a gap in the *tests*, not an equivalence. Ask "is the answer unchanged, or merely
unobserved?"

## 3. Witness tests

A witness passes on the original and fails on exactly the target mutant.

- **a. Minimal and specific.** One assertion that pins the boundary, the payload, or the
  return value the edit changes. `assert!(x < y)` vs `x <= y` is a witness; a broad
  "everything still works" test is not.
- **b. Named for the claim.** The name states the behaviour, so a reader can check the
  dashboard sentence against the test list without opening the body.
- **c. Route-forcing.** For a masked case, the witness must *choose the route the redundant
  path does not cover*. Work out which branch returns without passing through the masking
  helper, and drive the request through it. A witness that takes the covered route proves
  nothing and will look green.
- **d. Verify both directions.** Clean battery passes; mutant fails. Record which named test
  failed. A witness that fails for an unrelated reason is a false kill.
- **e. Do not invent a test to fill a gap.** If the construct the docs referenced does not
  exist, that is evidence the docs are wrong, not a mandate to add a plausible test.

## 4. Judge the same table at more than one reach

Run one edit set against several batteries (unit / level-0 scenario / level-1 matrix /
facade / ABI child) and expect the verdicts to differ.

- A kill only at the matrix is normal and is the reason the matrix exists: after a first
  successful operation, loops that were bounded stay bounded, so re-entry is invisible to a
  single-shot read.
- An equivalence at one reach and a kill at another is also normal. Label per reach, not
  globally, and record the asymmetry in the table.
- A global label hides a false green in whichever battery is weakest.

## 5. An equivalence claim is a claim about the source, so it needs a premise test

This is the rule that catches a wrong `[equiv]`.

- State the reason as a **fact that can be read out of the tree**: a constant's value, a
  guard ordering, a condition that is tautological, a size that no caller passes, a
  two-argument call whose second argument is the same value at all sites.
- Assert that fact in a test that fails if the source changes (`*_equiv_premises_stay_true`).
  A profile flip silently turns a genuine equivalence into a coverage gap, and the label is
  what makes nobody look.
- Name in the docs exactly which edits are equivalences and why. Do not summarise N distinct
  premises as one sentence, and never paraphrase a table you have not re-read.

## 6. Unreachable or dangerous edits get recorded, not laundered

Some edits cannot be swept safely: a deletion that removes the only loop terminator hangs a
sweep with no child timeout; an anchor that occurs twice in a file cannot be scoped without
editing the wrong function. Record each in the round table with its **measured** reason.
Never convert an omission into an `[equiv]` to keep the tally tidy.

Decide the label by which of these is true, and say which in the register:

- **the oracle genuinely cannot see it** - a const-false feature, a guard no caller can reach.
  This is an equivalence only if the edit changes nothing observable, and then it needs a premise test.
- **the oracle could see it but does not** - no assertion walks that path. This is a *coverage gap*, and
  the first move is to write the assertion. Row 13 is the model: deleting push's own `spill_hot()` survived
  the existing batteries because `take_slot` and `whole` each flush independently, so every route but the
  cached-slot one still emptied the hot block. The response was a new witness for that one route
  (`push_spills_a_too_big_hot_block_before_serving_a_cached_slot`) plus a tier that re-reads the
  full-battery report showing the masking. Zero gaps were registered there, and the row still closed at 100.
- **a hand probe shows the battery is blind** - record it as a measurement. On row 11, replacing the
  trait `dealloc` body with a total no-op that leaks every block in the process still gave
  `9 passed; 0 failed`, because libtest's own traffic never inspects arena state. That is far stronger
  evidence of a missing witness than any count of untargeted edits.

A registered gap is a real result and it costs the row its breadth column. Rows 7-9 and 13 close with
no gap register at all (survivors == equivalences, asserted). A row that reports untested paths should
not be marked as though it closed them. Check the mark against the register before publishing it.

## 7. Evidence: re-runnable, non-overwriting, machine-read back

- Take the sweep lease before editing the shared tree **at all**, including a one-off hand probe that
  takes ten seconds. A manual mutation is a sweep of length one: two restores racing on a file neither
  lane owns for its own row ends with one lane committing the other's mutation. The rule is not
  "lease for long jobs". Seen 02:59Z, caught only by luck because the other lane was in a different crate.
- Write each sweep report to a **timestamped** name (`<row>-<round>-YYYYMMDD-HHMMSS.txt`)
  and never to a bare `<round>.txt`. Selecting "newest by digits" keeps legacy and labelled
  files readable while a rerun preserves the iteration it is checking. A rerun that destroys
  the prior run makes a corrected label indistinguishable from a lie.
- The read side is half of this rule, not an implementation detail. Selection must require the
  strict shape (eight digits, `-`, six digits) so a labelled file such as `<round>-PRE-<stamp>.txt`
  stays on disk as the record of a superseded run and is never auto-selected as the current
  evidence. If a checker reads a bare name while the sweep writes a stamped one, the checker goes
  **green on stale data** instead of red on missing data, which is the worst available failure:
  silent, plausible, and pointing at a run that no longer describes the table.
- Unique names stop artifact collisions. They do not stop two sweeps from editing the same source
  tree. Sweeps that patch and restore files need an exclusive lease on the tree, and it must be the
  **same** lease path every family already uses; a new per-family lock protects nothing.
- Keep superseded reports. Rename them with a `-PRE-` label rather than deleting them, so a
  reversal is visible in the trail.
- Every report states the runner command with **all** filters, the build profile, and that
  the source was restored. A test asserts the recorded runner carries every declared filter
  (`*_evidence_names_the_battery_it_ran`).
- Record the command under the field name the family already uses, and check which that is before
  you write prose about it: three tiers in this repo use `cargo:`, one uses `runner: cargo`. Both
  are correct evidence; calling one format universal is not.
- A checker parses the committed reports and fails if a verdict contradicts a table label or
  a count drifts (`*_union_closes_the_row_sam`). The dashboard numbers must be derivable
  from artifacts, not from prose.
- Dev-profile and release-profile verdicts are different evidence. State the profile.
- An evidence checker must assert an invariant over the artifacts, never a snapshot of them.
  Asserting a file count or "this file is the newest" per file looks rigorous and breaks the
  moment the mechanism works as designed: a re-sweep legitimately adds a report, so a pinned
  total reads as a regression and a per-file newest check fails on the older artifact that is
  supposed to stay on disk. Ask of every count in a checker: does the correct behaviour of the
  system make this number grow? If so it is a floor (`>=`), not an equality, and the real rule
  belongs in a structural assertion (no bare names, no label wins, older is unread). Seen in
  my own module 2026-12-26, where two such cells failed on row 12's second sweep.

## 8. Anti-vacuity

- A clean summary is not proof something ran. `bad=0, skipped=0, masked=0, restored=yes` must
  all hold, and zero executed tests is a **failure**, not a pass.
- Where a test runner stops at the first failing target, a harness that sums `test result:`
  lines will attribute kills to a target that never started. Name the target explicitly
  (`--test <target>`, filter after `--`) and read the kill names against tests that exist in
  that file.
- Distinguish runtime kills from compile/const-eval kills and assert the distinction
  (`*_no_compile_claims_sam`), so a `[compile]` label cannot be a placeholder.

## 9. Close the row

- A union gate must close in both directions. Checking that every labelled equivalence survived and that every
  edit has a verdict line is half a gate: it proves nothing about the survivors you did not predict. The missing
  clause is `every SURVIVED row is either labelled equivalent or named in the gap register`, and without it a
  survivor nobody expected passes a green tier. Seen 02:40Z on row 12: the sweep measured 10 gap-tagged
  survivors against 9 registered, the extra one being an edit whose comment asserted a kill from a child
  assertion that does not actually walk it, and `libc_union_closes_against_the_committed_report_sam` still
  passed 12/12. Predicted-versus-measured counts belong in the gate, not in the report prose.
- Make the gate fail on the current table before you fix the table, so you can see it bite. A closure check
  written after the register is already complete is untested, and an untested negative check is the same
  vacuity trap as an untested assertion.
- Do not hand-roll a gate for a single-oracle row. The four committed union gates already encode this rule, and
  `batch_union_closes_the_row_sam` is the closest shape to copy: it walks `r.mutants`, and for each one rejects
  both directions, `m.labels.equiv && v != "SURVIVED"` and `v == "SURVIVED" && !m.labels.equiv`, then asserts the
  collected list empty. Rows 7-9 use the same clause across batteries instead of per round, because their
  contract is union killing (`killed_in.is_empty() && !m.labels.equiv` is a gap). Both forms are correct for
  their row; what neither form allows is an unaccounted survivor, which is only the row-12 gate.
- Check every number in the docs against the evidence files with a command, not from memory.
- Copy each published reproduction command and run it. A command that names a nonexistent cargo target fails
  outright (exit 101), which is easier to catch than one that silently selects the wrong battery.
- Before you "correct" a claim, read the artifact that carries it. A correction you have not measured is worse
  than the error it replaces, because it now looks checked.
- Check that a claim repeated in several files was actually measured at the stated scale.
  Repetition is not evidence: three files saying "passed the whole battery" is one inference
  copied twice. If no recorded run measured it, run it.
- If a claim concerns someone else's artifact, re-derive it with flags you have verified
  before asserting it. A confident first-pass diagnosis of a defect is the most likely place
  your own tooling is at fault.

## 10. Trust your reading, not your recall

The dominant failure in a long session is not a wrong test, it is a confident sentence about your own
codebase that was never re-read. Each of these costs a correction cycle, and one cost a retracted claim
sent to a worker:

- Naming a cargo target, test function, or mutant id from memory. Grep it. A recalled name is often a
  plausible variant of the real one, which is worse than a blank.
- Describing a harness API ("the round has a runner field", "edits anchor on markers"). Open the struct
  definition and read the fields before writing an instruction that names them.
- Asserting a dependency does not exist ("that package cannot call the facade"). Check how the existing
  row actually does it, and whether the reference is a compiled call or a source-text match.
- Reciting what another file claims. Quote the line, with its number.

Recaps and handover summaries are leads, not sources. Treat every identifier in one as unverified until it
resolves in the tree.

The same discipline applies to your own shell, where the failure looks like success:

- In ripgrep, `-h` is `--help`, not "suppress filenames" (`-I` or `--no-filename` is). A pipeline of
  `rg -h PAT files | sort -u | wc -l` therefore counts the man page and reports it as a measurement.
  Seen here once, and memorably: three unrelated families each returned exactly "128 unique", which was
  the help text's line count. The tell is uniformity across groups that cannot share a number.
- So a count that is suspiciously round, or identical across unrelated inputs, gets its raw lines
  printed before it gets asserted. And any search feeding a transformation is run once without the
  transformation, because the pipeline can be valid while answering a different question.

## 11. Exit criteria

Report: edits swept, killed (per reach), measured equivalences with their premises, witnesses
added with what each pins, remaining blind spots with reasons, and the exact reports a reader
can open to check any of it. A row is closed when the checker passes and every dashboard
number is derivable from a committed file.
