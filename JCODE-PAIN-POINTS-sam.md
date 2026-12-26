# Jcode pain points, from the row-13 / UC-14 closure session

Written 2026-12-26 (00:52Z). Scope: friction observed while using Jcode to close
dashboard row 13 of `rs-fibmalloc` - correcting four mutation tables, regenerating
timestamped evidence, running the live sweeps, and updating the two dashboards, the
API spec, and `AGENTS.md`. Each item is something that cost calls, cost a wrong
claim, or both. Ordered by how much of the session it consumed.

Working commits in this session: submodule `f3b1f90`, `7e4b229`; workspace `07a5577`,
`2825735`, `910daa4`.

## 1. Prose claims have no checkable link to the tables they describe

The biggest cost was not writing the docs, it was discovering they were wrong.
Three factual errors landed in prose I wrote in this session, all of the same kind:
a sentence that paraphrased a table and in doing so asserted something the table
did not say.

- The API spec row said "nine cells c01-c09". The file declares eight numbered
  cells plus `batch_matrix_shipped_profile_sam`. The claim was not false so much
  as unreproducible from the artifact it named.
- The workspace README summarised the five facade equivalences as "guards whose
  earlier branch returns first". That is the reason for two of them. A third is
  unreachability, a fourth a tautological condition, and a fifth a route
  equivalence. One paraphrase covered five different premises, so the sentence was
  not checkable even where the numbers were right.
- The row cited a commit as `1327090a`, which is not a hash in the repository. The
  real commit is `132709a`, and the bogus one came from typing a seventh character.

The harness catches exactly this for one direction: `batch_union_closes_the_row_sam`
reads the evidence files back and fails if a recorded verdict contradicts a table
label. Nothing does the reverse - nothing checks a human sentence against the table.
So the automated tier was green while the prose was wrong, which is the worst failure
mode here: a passing check that makes the wrong text feel verified.

What would help:

- A convention, enforced by test, that prose quoting a mutation number also quotes
  the label it came from, so a doc claim can be matched against `mutate_rounds_*.rs`
  mechanically. Where that is impractical, keep the claim at the level the evidence
  is filed at ("seven measured equivalences, listed in `batch_equiv_premises_*`")
  rather than summarising five distinct reasons into one.
- Validating commit hashes in docs. A test that extracts every `` `xxxxxxxx` ``
  backtick token from the READMEs and the spec and resolves each against
  `git rev-parse --verify` is cheap and would have caught `1327090a` before it was
  written down.

## 2. Exact-match editing fights multi-kilobyte Markdown table rows

The dashboard rows in `API-SPEC-sam.md` are single lines of 3-4 thousand characters.
The first attempt to insert a new row failed outright: `old_string` not found, because
reproducing a whole row verbatim across a line that long is not reliable. The recovery
was a two-step dance - read the last 200 bytes of the line with `awk`, then anchor on
that short suffix. Several calls spent on mechanics that have nothing to do with the
content.

Markdown tables of long cells are also hostile to the same discipline this repo
insists on elsewhere (88-column wrapped files, no long lines), so the documents that
carry the most evidence are the ones hardest to edit safely.

What would help: a structural Markdown editor (row append, cell replace) rather than
substring replacement, or at minimum a documented idiom here of anchoring edits on the
tail of a long line. This is also the place where `ast-grep`-style tooling has a real
answer for tables if a grammar is available, and it is where I should have reached for
it instead of hand-copying.

## 2b. An unmeasured claim survived three files because nobody had to prove it

Found while verifying item 1, and it is worse than the examples above. All three docs
asserted that deleting push's own `spill_hot()` "passed the whole 425-test unit battery".
No recorded run measured that. `batch-core` judges nine filtered tests, so the full-battery
number was carried over from the battery's size *before* the witness existed, and the
behaviour was inferred from route analysis rather than observed. The sentence was repeated
in both READMEs and the spec, which is what made it feel checked.

It happened to be true, but true-by-inference in a repo whose whole protocol is
true-by-measurement. I ran it (425 pass, witness alone fails, source restored clean),
committed the report as `evidence-sam/batch-core-FULLBATTERY-*.txt` with a label outside
the sweep naming rule so it can never be mistaken for a sweep, and added
`batch_too_big_spill_masking_is_measured_at_full_battery_sam` to pin it. The wording now
states the measured form, which is stronger than what I had written.

The general lesson for an agent: a claim repeated across files gains false authority from
its own repetition. Repetition is not evidence, and consistency between documents is the
cheapest thing to fake by accident.

## 3. Three-second auto-backgrounding, and a stale task resolution

Short commands were moved to background repeatedly, each time costing a second call to
collect the result, and each time turning a one-step check into a two-step one:

- `cargo test ... | tail -5` - 3.0s, backgrounded (task `158713qj2h`)
- `cargo test ... | grep` - 3.0s, backgrounded (task `242575k60k`)
- `git push` on both repos - 3.0s, backgrounded (task `332574l9c4`)

These are all ordinary commands at 3-4 seconds. The threshold is below the latency of
a single cargo invocation, so anything that actually compiles something gets shunted,
which is precisely the class of command where a piped `tail` or `grep` needs the
output inline to be useful.

Worse, the recovery path is unreliable. On the first one I called `bg wait` with
`latest: true` and it resolved to a task from 2026-12-23, three days earlier, reported
"already finished", and told me nothing about the command I had just run. I had to
`bg list --status-filter running` to discover the real id. `latest` selected latest
*known*, not latest *started*, so it is a trap immediately after an auto-background:
the answer looks clean and it is the wrong task.

What would help: raise or remove the auto-background threshold for commands whose
output was explicitly truncated by the caller; make `latest` mean most-recently-started;
and have `bg wait latest` refuse or annotate when the resolved task predates the call
that triggered the backgrounding.

## 4. Session recap is not evidence, and the tooling encourages trusting it

The continuation summary for this session named a row-13 mutant as
"pop route re-serve bound test deleted". No such label exists in any batch table; the
real one is `parked-run re-serve bound test deleted`. Had I acted on the recap -
editing that label, or asserting it in a doc - I would have written a phantom test
name into the evidence trail, which is exactly the failure this repo's whole protocol
exists to prevent.

There is nothing to fix in the summariser here; long-session compression will lose
exact identifiers. The fix is procedural: any identifier taken from a recap must be
re-grepped before it is used. Worth stating explicitly in `AGENTS.md`, because the
default affordance (a confident, fluent recap) reads like a source.

## 5. Policy I had agreed to and then did not follow

`AGENTS.md` section 2 is unambiguous: use `ast-grep` for shape-based search and to
verify a structural edit landed. I used `rg` and Python regex instead, throughout -
for the `#[test]` attribute that had been dropped from a reuse test, for counting
`hot_pop` call sites, for reading mutant declarations. The one place a structural
check would have caught a real bug early was the dropped `#[test]`: an attribute on a
function is invisible to substring search and trivially visible to a pattern match.

The failure is mine, but the environment made it easier to fail. The standing rule lives
in a file that is only sometimes injected, the `ast-grep` skill exists and is listed,
and nothing at the point of a `bash` or `edit` call reminded me a structural rule was
in force. Three long commands later, the context that carried the rule is summarised
away.

What would help: surface the repo's code-work rules as a precondition hint when a tool
call is a search or a source edit; and the skill list is short enough that the
relevant skill being unused should be visible somewhere in a session's accounting.

## 6. Search tool footguns that fail silently

Two ripgrep behaviours cost wrong readings rather than errors:

- `rg -h` is `--help`, not "no filename". My first pass over the evidence headers
  printed help text into a loop and looked like empty data, which is read as "the
  field is absent".
- `rg -r PAT REPL` is replace, not recursive. `AGENTS.md` warns about this because it
  has burned this project before: it rewrites the printed match text, so the output is
  confidently wrong rather than empty.

  Hit it again on 26 Dec about an hour after writing that warning, and this time it
  nearly cost something. Triaging five Rust skill repos, I ran
  `rg -ril 'GlobalAlloc|allocator API'` to test coverage. `-r il` rewrote every match,
  so the output showed `std::alloc::deil`, `` `il` `` and `` `ilator` `` instead of
  `GlobalAlloc`. I read that as the repos containing corrupted identifiers and was
  about to write off all five on quality grounds. Re-running with `--no-heading -l`
  showed the corruption was mine, not theirs, and that the real answer was that none of
  them mention `GlobalAlloc` at all. The dangerous property is that the mangled output
  looked *more* diagnostic than clean output: a plausible-sounding defect, self-authored.
  The rule in `AGENTS.md` was in my context and I still did it, which says the fix is
  to stop typing `-r` alongside a search rather than to know the rule.

  Two more things came out of that episode. First, the correct flags are `--no-heading`
  and `-l`; the `-l` in `-ril` was doing what I wanted and the `-r` silently did
  something else, so a single mistyped cluster was half right, which is why it read as
  plausible. Second, I asserted the corruption to the user as a property of the
  repositories before testing it, and the test (a clean `rg -n 'std::alloc'`) showed the
  file says `std::alloc::dealloc` correctly. A claim about someone else's artefacts needs
  the same re-grep discipline as a claim about a mutation table, and I skipped it because
  the mangled text already looked like an answer.

  The same table of reasons carried a second unverified claim: that one repo's Chinese
  docs contained repeated-character mojibake (`结构体体体体`). Checked after the fact, no file
  in that repo has a repeated-CJK run at all, and its `_ZH.md` files contain real Chinese
  (376-594 CJK chars). So two of my five stated reasons were invented, and only after
  telling the user. What is actually true of that repo: 259 Markdown files, one of which
  (`references/best-practices/best-practices.md`) is not valid UTF-8 because box-drawing
  sequences are truncated mid-byte, and a `rust-testing` skill of 53 lines - thin, not
  corrupt. The conclusion to skip it survived on checked grounds (one repo is a
  byte-identical copy of an installed skill, one ships no LICENSE, none of the five
  mention `GlobalAlloc`, mutation testing, equivalent mutants, or test oracles), which is
  exactly the situation where a wrong reason and a right answer are hardest to tell apart
  - and where nobody checks the reasons.

Both are silent-wrong-answer failures, the most expensive kind. `AGENTS.md` also records
that an empty `ast-grep` result means the pattern is wrong, not that the code is absent,
and that a zero-match anchor silently invalidates an entire mutation sweep. Same shape.
Where a tool distinguishes "nothing matched" from "your query was invalid", surfacing
that as an error rather than an empty result is worth having.

## 7. Todo lane status reverted under a coordinator/worker split

Workers completed items and could not hold them completed: coordinator-side lane sync
reverted a finished `AGENTS.md` task back to in-progress. The worker had done the work,
the panel disagreed, and the disagreement was resolved by me re-asserting status, which
is bookkeeping that produces no value and reads as unreliable state. Ended up closing
the plan at the end rather than continuously, which defeats the point of a live plan.

What would help: lane writes from the owning worker winning over coordinator sync, or
at least a visible marker on a task whose status a worker asserted and the coordinator
overrode.

## 8. Skills that did not help

No installed skill covered the actual discipline of this work: deciding whether a
surviving mutant is a false green or a genuine equivalence, and what evidence makes that
claim honest. `rust-skills`, `rust-best-practices`, `rust-review`, `rust-concurrency`,
`rust-nom`, `llvm-tools`, `slint`, `dnf5-packaging` were all off-topic.

The method for this row was precedent, read out of the row-7 and row-8 round tables in
the same repository, plus `AGENTS.md` section 5 (label a survivor `[equiv]` only with a
source premise, and re-read that premise in a test) and section 6 (name the blind spot;
never invent a test to close a gap). That is project-local knowledge, and it is working
where a generic skill would not. The honest conclusion from this session is that adding
skills was not the lever; the precedent files were.

## 9. What worked, so it does not get optimised away

- Evidence read back by tests: `batch_union_closes_the_row_sam` plus the witness and
  premise checks turned "the tables say X" into a machine-checkable claim, and they are
  the reason items 1-3 were caught at all rather than shipped.
- Timestamped evidence files (`batch-core-NOIDENTITY-20261226-003608.txt`) with pre-correction runs
  kept under a `-PRE-` label. The fix is in `evidence_path`/`write_evidence` in the
  sweep battery. Before this, a rerun destroyed the run it was verifying, which made it
  impossible to show that a label was wrong rather than merely different.
- `Classify::WithCompile` in the sweep battery, which keeps compile failures and runtime
  kills as separate verdicts, and `batch_no_compile_claims_sam` failing if a row-13 label
  ever rests on a compile kill.
- Commit discipline in `AGENTS.md` (commit as you go, never `git add -A`, preserve
  unrelated work) held across a submodule and a superproject without an accident.
- The `git commit -F -` heredoc idiom, with the message content separated from quoting.

## Priority

If only one thing is changed, change item 3: it is a fixed tax on every build and test
interaction, and its recovery path (`bg wait --latest`) actively returns the wrong
answer. Item 1 is the highest-risk one, because it is how an evidence-disciplined repo
ships an undisciplined sentence.

## The pattern behind item 1, seen twice in one session

Two independent incidents, same shape, both caught by re-running something instead of by
thinking harder:

1. The dashboards asserted that deleting push's `spill_hot()` "passed the whole 425-test
   unit battery". True-sounding, consistent across three files, and never measured - the
   sweep runs nine filtered tests. It happened to hold, but it was inference wearing the
   clothes of an observation.
2. I asserted that a repo's docs contained corrupted Rust identifiers. I had caused the
   corruption myself with a mistyped flag, and reported my own tool output as a property
   of somebody else's artefacts. This one was simply false.

The common failure is treating a plausible intermediate result as a finished finding. The
cheap guard that would have caught both is the same one: before any claim leaves the
session, re-derive it from the artifact with a command whose flags I have not mistyped,
and be suspicious of a diagnosis that arrives on the first try. Number 2 is also a
reminder that confident evidence about *other people's* code deserves the strictest check,
because the cost of being wrong there is their reputation, not just my docs.
