# Lessons learned: the Python harness and the ignored tooling rule (row 5, 24 Dec 2026)

This file exists because two standing instructions were violated in one session and had to be raised by the user
six times between them (15:25 why not `ast-grep`; 15:29 rewrite the tests in Rust; 15:29 I told you to stop
writing Python; 15:30 why do you keep forgetting; 15:30 put it in durable memory; 15:32 `ast-grep` in durable
memory too), and because two of the misses produced work that had to be thrown away. It is written down so the
next session does not have to learn it from a seventh correction.

## What the user had already ruled

Verified against this repository while writing this, not from memory:

- `AGENTS.md:59` is a section heading: *"Do not write shell or Python harnesses"*.
- `AGENTS.md:74`: `sed` and `awk` are for trivial one-off inspection, never for harness logic, and names
  `rg` and `ast-grep` as the tools.
- `AGENTS.md:85`: *"Status changed 23 Dec 2026: the user has ruled that no gate may use a Python or Bash
  harness any more."*
- `~/.jcode/prompt-overlay.md` already carried an `ast-grep` section, and that section was present in the running
  context throughout. The `ast-grep` failure was therefore not a missing record; it was an ignored instruction.

Both rules were therefore reachable before the work started. One was in the project file, one was in the prompt
context. Neither was read or applied at the point where it mattered, which is why "put it in memory" is not by
itself a fix: the second rule was in memory-shaped form already and still lost.

## Error 1: writing a Python mutation harness for row 5

Asked for the level-1 breadth evidence (the `B` in the dashboard's `E`/`M`/`S`/`B`) for row 5, the mutation
sweep was written as `rs-fibmalloc/scripts/mutate-uc10-zeroed-grant-sam.py`, 216 lines. This happened despite
`fibmalloc-sam-tools` already containing the Rust equivalent of exactly that machinery:

- `src/mutate.rs` defines `Round` (line 792: `name`, `files`, `targets`, `filters`, `classify`, `neuter`,
  `mutants`) and `Mutant` (line 678: `name`, `target`, `old`, `new`, `occ`, `labels`).
- Hand-authored rounds live in `src/mutate_rounds_alloc.rs`, `mutate_rounds_free.rs`, `mutate_rounds_resize.rs`,
  each exporting `pub fn all() -> Vec<&'static Round>` and `pub const TOTAL`.
- Gate tests live in `fibmalloc-sam-tools/tests/` (`mutate_gate_sam.rs`, `mutate_alloc_sam.rs`,
  `mutate_free_sam.rs`, `mutate_resize_sam.rs`, `mutate_rounds` coverage).

So the correct move was a Rust `Round` declaration, and it was available. The reason the wrong one was chosen
is worth naming: `rs-fibmalloc/scripts/` holds 16 `.py` files, 14 of them named `mutate-*-sam.py`, and their
presence was read as precedent. It is the opposite. `AGENTS.md:85` marks them as the legacy being retired, and
`mutate_rounds_alloc.rs:4` describes rounds that *replace* retired Python harnesses, pinned one row per retired
script by the gate `gate_catalogue_covers_every_retired_round_sam`. Existing files are evidence of what has been
done here, not of what should be done next.

**Correction applied.** The Python file was deleted before it was ever committed
(`rs-fibmalloc/scripts/mutate-uc10-zeroed-grant-sam.py`, untracked, removed; `git status` clean for it). The
row 5 sweep is to be written as a Rust round in `fibmalloc-sam-tools`.

## Error 2: string replaces and `rg` where `ast-grep` was the instruction

Two concrete failures in the same session, both in work on the row 5 matrix file
`rs-fibmalloc/fibmalloc/tests/uc10_calloc_matrix_sam.rs`:

1. A blind two-edit string replace was issued where the second edit's `old_string` was
   `use fibmalloc::{Allocator, Heap};\nuse std::alloc::Layout;`. It matched, and overwrote the import block
   with a test signature, leaving `#[test]` on line 38 directly above `use std::sync::...`. The file did not
   compile. Nothing in a substring replace can detect that a syntax tree was broken.
2. Immediately after, `rg` was used to inspect the result and the breakage was still argued from text rather
   than from structure.

**Correction applied.** The file was rewritten whole, then verified structurally with `ast-grep`: the item list
was enumerated, the six test functions were confirmed by name, and the run gave 6 passed / 0 failed
(`cargo test -p fibmalloc --test uc10_calloc_matrix_sam`). The rule as now written in the overlay is that a
shape match is evidence and a substring hit is not, because a substring can land in a comment or in a different
function.

## Error 3: the anchor that matched nothing

The deleted harness keyed its core-site mutations on the pattern `fn push_zeroed(&mut self, n: usize) -> Chunk`
and, for one mutant, on `Chunk { ptr: c.ptr, len: c.len }`. Checking both with `ast-grep` before running:

- The method is `pub fn push_zeroed(...)` at `arena.rs:7516`; the anchor as written matched **zero** times.
- The method body ends with a bare `c` at `arena.rs:7544`; the `Chunk { ... }` site does not exist inside it.

Had the harness been run as written, every core mutant would have been skipped and the final line would have
printed `killed=0 survived=0 invalid=6` on the same footing as a clean sweep. A sweep whose patterns never
resolved is not a negative result, it is no result, and the output does not look like the difference.

**Correction applied.** No anchor is trusted until `ast-grep` reports exactly one match, and every site is
resolved the same way before a run. This is now stated as a pre-sweep gate in the overlay, with this example
attached to it.

## Error 4: claiming a memory was stored without checking it

After being told to keep the rule in memory, a `remember` call returned success and it was reported as done. The
entry had in fact landed in `~/.jcode/memory/projects/3c3f98d4df09830d.json`, i.e. project scope, and
`grep -c 'rewrite ALL test cases' ~/.jcode/memory/global.json` returned `0`. Retrieval is separately unreliable
here: `memory recall` fails outright with *No credential for the selected Jev route*, because semantic ranking
needs an embedding key that is not configured, and `memory search` returned *No memories matching* for the rule's
own keywords even after the global entry existed on disk.

The consequence is that a memory-only record of a standing rule is not a durable channel here. A tool result
saying "Remembered" is not proof that the rule will ever be seen again.

**Correction applied.** The rule was written to `~/.jcode/prompt-overlay.md`, which is injected into every
session and does not depend on retrieval, and the file was then read back from disk to confirm exactly one copy
of each section. The global memory entry was kept as a second copy, not as the record. The verification step is
itself the lesson: check the store after writing it.

## Error 5: six false survivors, caused by my own battery scope

The first row 5 sweep printed `killed=6 survived=6` and the register would have recorded six gaps. Six were
false. The facade round ran `Runner::default`, which passes `--lib`, and `--lib` excludes `fibmalloc/tests/`
entirely - so `uc10_calloc_matrix_sam.rs` never saw a single mutant, and the round's filters (`alloc_zeroed`,
`zero_size_block`) named none of its cases either. Three facade mutants and two core ones died the moment the
battery actually included the witnesses that assert those behaviours: facade went 2/5 to **5/5**, and the two
width mutants went 0/2 to **2/2** once they were judged by a battery holding grants wider than a page.

The core pair failed for a different and more interesting reason: arithmetic, not luck. That witness's grant is
64 bytes, so `4096usize.min(c.len)` *evaluates to* `c.len` at its input, which makes the one-page mutant the
identity there; and `c.len + 1` writes one byte no assertion over `g.len` ever reads. A test cannot kill a mutant
it does not exercise, and neither of those was a defect in the port.

Two rules come out of this, and both belong before the sweep, not after it:

1. **Ask what the runner can see before believing what survived.** `--lib` versus integration binaries, package,
   and filter list are three separate chances to sweep a battery that cannot reach the witness.
2. **Check the mutant's discriminator against the witness's input.** If the mutated expression evaluates to the
   original at every input the test supplies, a survivor is guaranteed and means nothing.

One survivor remains and is real: dropping the null guard makes the zero-length path call
`core::ptr::write_bytes(null, 0, 0)`. ~~A throwaway miri probe settled it on this toolchain
(`miri 0.1.0 (bd0fb336e8 2026-12-21)`): *"calling this function with a null pointer is undefined behavior, even if
the result of the function is unused"*, `#[deny(invalid_null_arguments)]` on by default. The same code runs
harmlessly at runtime, which is exactly why the runtime sweep cannot kill it.~~
**Corrected 2026-12-24 18:20Z: the quotation is genuine but the attribution was wrong, and the conclusion drawn
from it was wrong in the useful direction.** Re-measured on the same toolchain: the rejection above only fires for
a *statically provable* null, and `#[deny(invalid_null_arguments)]` is a **rustc compile-time lint**, not a miri
finding - it aborts before the interpreter evaluates the call. When the null is computed at runtime, which is the
shape `Arena::push_zeroed` has because `c.ptr` arrives from `self.push(n)`, miri **accepts** the zero-length write
and the probe passes. So the mutant survives miri as well as every runtime battery, and a miri sweep is not the
cheap close this note implied. The guard is still load-bearing for soundness (rustc's own wording: the null
argument is UB "even if the result of the function is unused"), so it is recorded as a gap and `B` is not
credited. Full measurement, including why the boot-dependent scenario cannot run under miri at all
(`PROT_NONE` at `fibmalloc-core/src/va.rs:115`), is in `rs-fibmalloc/docs-sam/fibmalloc-test-harness-sam.md` under
"Row 5 breadth at core altitude". Note the harness cannot reach that profile today:
`mutate.rs:1487` builds argv as `["test", "-p", pkg, ...]`, so the literal `test` is not overridable by
`Runner::program`, and there is no miri field on `Runner`. <mark>**Superseded 19:56Z** - `Runner::program` is the
seam it was, and it is used: `fibmalloc-sam-tools/src/bin/fib-miri-sam.rs` rewrites that leading `test`, and
`ZEROED_MIRI` sweeps the guard through it. See the same section, "Row 5 closed at checker altitude".</mark>

**Corrected again 2026-12-24 18:44Z, because "miri is not the close" was itself too strong.** The tier was run
against the mutant (guard replaced at `arena.rs:7530`, then restored byte-exact) and passed, which is what the
sentence above records. A positive control added in the same pass shows the interpreter is *not* blind to this
class of defect: with the null computed at runtime it rejects a `write_bytes` of length 1
(`attempting to access 1 byte, but got null pointer`) and rejects a null slice base at length 0
(`constructing invalid value of type &[u8]: encountered a null reference`), and declines only a null argument to a
write of length zero. Changing one expression - the same zeroing written as
`core::slice::from_raw_parts_mut(c.ptr, c.len).fill(0)` - makes the mutant abort under the tier. So the right
statement is that miri kills this mutant for the shape it happens to be written in, and the close is a code
decision (carry the non-null obligation in a reference type) rather than a missing checker. What the *first*
correction got right and this one keeps: the lint attribution was wrong, and `B` is still not credited.

**Corrected a third time 2026-12-24 19:56Z, and this one closes the item.** The code decision was taken: that
expression is now what ships, in library commit `4b6fe80`. The guard mutant dies in the debug runtime batteries and
under miri, and miri runs as a harness round rather than a manual probe. `B` **is** credited now, so the last
sentence above - `B` is still not credited - describes the raw shape and is withdrawn. Two lessons from the chain
of corrections are worth keeping independent of the outcome: (a) each of these notes was written from a probe whose
shape, not whose conclusion, was the subject - the first read a compile-time lint as an interpreter finding, and the
second concluded the checker was blind from a program that never reached a checkable shape; (b) when a gap's only
close is "rewrite the code under test", the resulting kill must be reported as *the shipped shape is now checkable*,
never as *the defect was always visible*, because for the raw form it demonstrably was not.

**And a methodology cost, from the same pass.** The control shapes were first run as several `#[test]`s in one
target, which reported the runtime-null slice case as a compile error. It was not one: the literal-null test in the
same binary tripped `invalid_null_arguments` at compile time and killed the whole target, so the runtime case never
ran. This is the masking class already recorded above for mutation batteries - an absent result is not a clean
result - and it applies to hand-written probes exactly as much as to sweeps. One shape per target after that.

## Error 6: line anchors I wrote before measuring them

In the README I cited `arena.rs:11905` and `arena_test.rs:7603` for the core witness. Both were wrong: `11905` is
a line in the *register* file, and the witness is actually at `arena_test.rs:11095`. I wrote them from the shape
of a previous citation rather than from a measurement, which is the failure mode this whole document is about.
In the same batch I claimed `2048` appeared in the matrix and it does not, and I wrote that upstream's `1<<20` tier
"was tried" when I had no record of trying it. Every one was caught by going back to the file before committing.

The README also has a policy gate (`gate_readme_policy_holds_in_the_real_tree_sam`, citation gate) that bars line
coordinates in a README outright, and it failed my first version. So the coordinates belong in the RTM, and the
README keeps prose. Check that gate after any README edit.

## Error 7: an `ast-grep` pattern that cannot match, used as proof of presence

Measured 16:22Z with `ast-grep 0.51.4`. Asking whether a method exists, written the way you would write it:

```sh
ast-grep run -l rust -p 'pub fn push_zeroed(&mut self, n: usize) -> Chunk' fibmalloc-core/src/arena.rs
# exit 0, no output - ZERO matches, and the method is right there at arena.rs:7516
```

Adding the body makes it match:

```sh
ast-grep run -l rust -p 'pub fn push_zeroed(&mut self, n: usize) -> Chunk { $$$ }' fibmalloc-core/src/arena.rs
# fibmalloc-core/src/arena.rs:7516
```

The reason is that `-p` matches a whole *node* of the requested kind, and a `function_item` node in Rust includes
its block, so a signature alone is a pattern no node satisfies. `--strictness relaxed` and `--selector
function_signature` did not help either (the latter is for extracting a sub-part of a pattern, not for narrowing
what is matched). Two more things learned in the same probe: several `-p` flags do not OR, so a pattern list
matching nothing looks identical to a codebase missing the construct; and `--kind` is mutually exclusive with
`--pattern`, so the kind-only fallback needs its own call.

This is the same failure mode as the `fn push_zeroed` versus `pub fn push_zeroed` anchor from error 3, one level
up: an anchor that matches nothing silently invalidates whatever it was checking. The rule that generalizes is to
prove the pattern against a known-present input before trusting a null result, in this exact order:

1. Write the pattern with the shape the node has (`{ $$$ }` for a function item).
2. Run it against a file where you already know the answer.
3. Only then run it as evidence, and only then read an empty result as absence.

## What to do differently, in order

1. Before writing any test, gate, or sweep in this workspace, read `AGENTS.md` sections 2 and the harness rule,
   then look for the Rust home in `fibmalloc-sam-tools`. Write a `Round`/`Mutant` declaration there.
2. Verify every structural pattern with `ast-grep` and require exactly one match, for anchors and for sites,
   before any experiment runs.
3. Never use a substring replace to insert code into a syntax tree; rewrite the region and verify with
   `ast-grep`.
4. After a `remember`, confirm the entry is where it needs to be to be seen, and treat the prompt overlay as the
   durable channel for standing rules on this machine.
5. Do not count on `memory recall`: the embedding provider is unconfigured, so it errors rather than returning
   nothing useful. `memory search` has also returned no matches for text that is present on disk.
6. Before a sweep, state which binaries the runner can see and which test would kill each mutant. Report
   `killed=N` only against that prediction, and treat a survivor as unmeasured until you have confirmed the
   witness runs in that profile and the mutated expression differs at the witness's input.
7. Re-measure every line anchor from the file you are citing, and run the citation gate after README edits -
   coordinates are barred there by policy, not by taste.
8. Give every `ast-grep run -p` item pattern its body (`{ $$$ }`), and validate the pattern on a known-present
   file before treating an empty result as absence. See error 7.
9. Name the test target (`--test <target>`) in any round that claims an integration oracle, and check every kill
   name against the tests that exist in the file the round claims. Do not infer a target from a `::` prefix; see
   error 8, where my own rule about prefixes was wrong.
10. Do not read `bad=0` or `killed=N` as proof the oracle ran. Both held while the claim was false.

## Error 8: a sweep that reports kills from a battery that never ran

The generalisable failure, and the one that survived rule 6 above. Rule 6 says to state which binaries the runner
can see and which test would kill each mutant. I did that, and the experiment still measured nothing.

I added a core-altitude scenario and a round to judge the core edits by it. The round filtered on `push_zeroed_`
and `uc10_zeroed`, the gate swept with `lib = false`, and the report came back `killed=4 survived=1` with a clean
restore. Every number in it was true. The kills named
`arena::arena_test::push_zeroed_commits_the_whole_grant_not_just_the_request`, the *unit* witness, a second time.
`cargo test` stops at the first failing test **target**, so the lib target failed, the integration binary never
started, and the sweep re-reported the old battery's results as the new one's. Two filters that both match is not
two oracles.

The same shape was in a round I had already written up. `ZEROED_EDGE` claims the breadth matrix as its oracle and
reported `killed=2`. Those kills named `tests::alloc_zeroed_clears_the_whole_grant_not_just_the_request`, which is
a lib test - the inline `mod tests` at `fibmalloc/src/lib.rs:971` - caught by the filter `alloc_zeroed`, a name
that also matches four non-test items in that file. The six matrix cases never ran, and the docs credited them
with the kills.

A note on reading these names, because I got it wrong while writing this entry. An integration binary prints its
cases **bare** (`every_rung_clears_the_committed_extent_after_reuse`), and a lib target prints a module path
(`arena::arena_test::push_zeroed_...`, `tests::alloc_zeroed_...`). But `tests::` is not evidence of an integration
target: it is just what an inline `mod tests` looks like, and here it meant the opposite. Match the name against
the file, not against the prefix.

The fix is to name the target: `--test <target>` in `Runner.extra`, filter after `--`. Re-measured, `zeroed-edge`
is still 2/2 and now names three matrix cases against a 5-ok baseline, and the new `zeroed-width-core` is 2/2 on
the core scenario alone, which is evidence row 5 did not previously have.

One more way the same bug hides: a crash can be filed as "nothing to measure". When the core scenario segfaulted
under `c.len + 1`, the other targets in the package still ran and each printed `0 passed; 0 failed`.
`classify_output` sums the `test result:` lines and returns before the crash branch when any summary parsed, so
the mutant came back `BAD-MUT: vacuous run, nothing was measured` while the scenario had in fact died. Run by hand
with `--test uc_slice_test`, the identical mutant reports `KILLED-RUNTIME, test process aborted`. A vacuous
summary outranked a segfault.

## Related state, so this is not mistaken for finished work

Row 5 as it stands: core `Arena::push_zeroed` (`arena.rs:7516`, commit `7d5f6c3`), facade route through the core
(commit `42884ea`), level-0 scenario `rs-fibmalloc/fibmalloc/tests/uc10_calloc_sam.rs` (commit `c1aa505`),
level-1 matrix `uc10_calloc_matrix_sam.rs` with 6 cases passing (commit `bcb6843`). The register row is
`b9421f4` in the workspace.

Done since that was written: the Rust rounds exist as three `Round` declarations in
`fibmalloc-sam-tools/src/mutate_rounds_zeroed.rs` (commit `03994c2`, then `3510a94`), measured **killed=11
survived=1** across 12 mutants (core 4/5, facade 5/5, width 2/2, restored=yes, no asserted equivalences). The
dashboard is rescored on that evidence: row 5 **50 to 88**, with `B` held at ½ because of the one real survivor
(workspace `e9863ed`, `6709d01`). RTM rows and the STATE test count were corrected in the same pass
(submodule `4ffe8cc`, `0048b04`).

**Still open on row 5:** ~~the null-guard mutant needs a miri-profile sweep, which the harness cannot currently
express (`mutate.rs:1487`); no `CALLOC`-style round touches the ABI crate; the matrix drives zeroing through the
facade, so core altitude has one witness rather than a breadth battery; and level-2 (release, asm, miri) is
untouched.~~
**Updated 2026-12-24, twice.** First update: core altitude now has a breadth battery
(`fibmalloc-core/tests/uc10_zeroed_test.rs`, 7 cases) and a Rust round that judges it (`ZEROED_CORE_MATRIX`,
measured `killed=4 survived=1 bad=0 restored=yes`), and a miri tier exists
(`fibmalloc-core/tests/uc10_zeroed_miri_sam.rs`, no-boot by construction). Second update, same day: that tier
accepting the guard mutant is *not* a checker limitation - the control shows miri flags a runtime-computed null at
length 1 and in a slice base at length 0, and the same zeroing written through a `&mut [u8]` makes the mutant
abort. So what remains is (a) the code decision above, with a re-sweep of all six rounds, (b) a crust round
touching `fibmalloc-abi`, and (c) level-2 release/asm. Row 13 is unchanged.
