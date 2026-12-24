# Instructions for AI agents working in this repository

Project-local layer. Jcode loads this file automatically for the coordinator and for every spawned
worker, so a rule written here is enforced by the environment rather than by an agent's recall.
The global machine-level policy lives in `~/.jcode/prompt-overlay.md`.

## 1. Verify before you assert, and say which you did

Every load-bearing claim about this tree must come from a command you ran in the current session, not
from memory, a summary, or a previous cycle. This project has repeatedly been damaged by confident,
unverified statements - including claims about my own tools that were wrong in the telling.

- Quote the command output, or state "unverified" next to the claim.
- A number in prose is a promise. `grep -c`, `wc -l`, and the citation gates are cheap; being wrong is not.
- When you correct yourself, say what the earlier claim was and what falsified it. Silent rewriting
  destroys the audit trail that makes the rest of this project's evidence meaningful.
- **When you record why a test caught something, name the assertion that fires and verify it in each
  profile you claim.** Recording only "this kill is a dev-profile fact" is not a mechanism. I wrote that
  twice about the RESIZE GAPs, attributing both to `debug_assert!(fresh.len >= n)` at `arena.rs:7201`, and
  both attributions were wrong: release kills the off-by-one mutant on my own
  `assert_eq!(granted, 2 * FIB_UNIT)` in `resize_grow_by_one_past_a_full_grant_rounds_up_not_down`, which
  is not a debug-only check. The failure was not checking my own test, which is the cheapest thing in the
  repo to check. The consequence is not just a wrong comment: the kill is profile-independent *only while
  that assertion stays an equality*, so a future reader who loosens it to `>=` silently makes the claim
  true in the opposite direction. A note that says "dev-only" invites a reader to trust the wrong thing in
  the wrong place, and a note that says "robust" without naming the guard is the same error dressed up.

- **Adjectives in a claim about behaviour are unaudited until the behaviour is read.** I wrote that a MASKED row
  "invisibly" into three prose drafts and "no signal in the report" into commit df762b9's message, all of it
  written before opening the reporting code, which prints
  `MASKED name : detail`, tallies it, and flags the row `BASELINE`. The part that survives checking is narrower and
  less dramatic: `is_kill` matches only the four `Killed` variants, so the row is *visible* and merely not
  *counted as a kill*. "Invisibly", "silently", "no signal" are verdicts about the report, and the report is a
  function you can read in ten seconds. Same session, same shape: `rg --no-matches` and `Report::gaps_block` were
  both invented names I typed before checking they existed. Checking which version ever shipped: `git show` on every
  landed blob finds the claim only in df762b9's commit message. STATE, the status row, and the round note were all
  corrected before their commits went in, and `rg -c invisib` on the pre-session versions is clean, so nothing
  landed as a claim. That is the useful part - the error was caught by reading the code, and only the message is
  stuck with it.

- **A recalled number is not evidence either, and digits are the easiest thing to invent.** Writing up the fix above
  I claimed `AGENTS.md` cited `mutate.rs` at line 1420, and that the file kept exactly one line citation. Neither was
  true: that file has never carried a citation pointing at 1420 in `mutate.rs`, and it holds a dozen-plus line
  citations across `arena.rs`, `va.rs`, `run-gates-sam.sh` and others. The real reference was the range 1421-1422, and
  `0117b9e` removed it, so I had mangled a number I read minutes earlier and then generalised from it. Adjectives get
  checked because they read as opinions; a four-digit number reads as a fact, which is why it survives longer. This
  bullet spells neither a count nor the `file`-colon-`line` form of the number it is about, because writing that
  citation here would make the claim about citations false, and a count would go stale on the next edit. Quote a
  symbol, or run the `rg`.
- **Checking a figure does not stop you inventing an error in it.** The stale-lane note said the worktree gap grew by
  about 32 commits in eleven hours. I resolved every drift number in that bullet to a commit index, found the two
  intervals were 32 and 14, concluded the note's rate was wrong by half, and deleted the sentence. The sentence was
  correct: it described one interval, and 32 was that interval. I had compared it against a later one the note never
  claimed. This is harder to catch than inventing a number, because the command really was run and the data really was
  true, so the check feels like it happened when only half of it did. Digits verified, inference fabricated. State what
  a figure measures before judging whether it is stale, and when a note gives a number *and* an interval, re-derive
  the interval from the number rather than from your memory of what the note should have said.

## 2. Do not write shell or Python harnesses

Rust only. The rule is not asceticism: `fibmalloc-sam-tools/Cargo.toml` already carries `regex`, `nom`,
`walkdir`, and pinned `icu_collator`/`icu_locale`, and the crate exists precisely so gate logic can
*parse* rather than munge text, while `fibmalloc-core` is held to `libc` alone (`mitts tree -p fibmalloc-core`
must show only `libc`). Anything a shell harness would do with `grep | sed | sort` has a better answer in
those dependencies, and `icu_collator` is pinned because reproducing the reference scripts' locale-dependent
`sort -u` order from memory would silently change citation verdicts. Before creating any script, run this
check in order:

1. `ls fibmalloc-sam-tools/src fibmalloc-sam-tools/src/bin` - the mutation engine, citation/quote/bare
   screens, gate-runner decisions, ELF and topology readers, and four CLI binaries already exist here.
2. `grep -rn '<your topic>' fibmalloc-sam-tools/tests` - the gate tests show how to drive those engines.
3. Only if nothing exists, extend an existing Rust module.

`sed` and `awk` are for trivial one-off inspection, never for harness logic. `rg` and `ast-grep` are
installed for code discovery.

Why the rule is not stylistic: ad hoc harnesses in this repo reproduced three defects every time, and
each is already solved in `fibmalloc-sam-tools/src/mutate.rs` - pinned `LO, HI` line ranges that go
stale silently and mutate prose instead of code; no baseline run, so a pre-existing failure is credited
as a mutation kill; and classification from the presence of `error:`, which mislabels real kills as
build failures because libtest prints `error: test failed, to rerun pass` on failure.

## 3. `scripts/mutate-*.py` are live inputs, not dead files

**Status changed 23 Dec 2026: the user has ruled that no gate may use a Python or Bash harness any more.**
That is forward-looking, not a licence to rewrite `scripts/run-gates-sam.sh` on this instruction alone: the
existing shell runners stay in place until their logic is ported, and new gate logic goes into
`fibmalloc-sam-tools` as Rust tests (which is also how the advisory, ceiling, and multi-hunk `--shift`
checks were landed). Do not add a gate step that shells out to `grep`/`sed`/`awk` or to a `.py` file.
The rest of this section is still true about the *existing* files, which the generator reads as inputs.

`rs-fibmalloc/scripts/gen-mutate-rounds-sam.py` regenerates `fibmalloc-sam-tools/src/mutate_rounds.rs`.
It names each input explicitly - `read_script(SCRIPTS / "mutate-bin-sam.py")` - **11** from `scripts/` plus
**1** from `probes-sam/mutate-u3a-sam.py`: 12 inputs. It does **not** glob `scripts/`. Verified: running it
reproduces the checked-in catalogue byte-for-byte. There are 13 `mutate-*.py` in `scripts/`, and exactly two
(`mutate-crust-round2-sam.py`, `mutate-crust-round2b-sam.py`) are unreferenced by the generator.

How to count this without lying: `rg -o 'mutate-[a-z0-9-]+\.py'` over the generator returns 13, because it
matches `mutate-rounds-sam.py` **inside the generator's own filename** `gen-mutate-rounds-sam.py` and inside
prose mentions. Anchor on the call that reads a file instead:
`rg -o 'read_script\(SCRIPTS / "[a-z0-9-]+\.py"' scripts/gen-mutate-rounds-sam.py | sort -u | wc -l`.
This miscount happened twice in one session, in both directions. Consequences:

- Retiring *running* those harnesses did not retire *being read by* the generator. Do not delete them.
- Do not hand-edit `mutate_rounds.rs`; regeneration overwrites it. A new round (e.g. RESIZE) must be a
  separate module declared in `lib.rs` and added to `all()`, or a deliberate extension of the generator.
  Because inputs are named rather than globbed, adding a `.py` file changes nothing on its own.
- `mutate-crust-round2-sam.py` and `mutate-crust-round2b-sam.py` exist in `scripts/` but are **not**
  referenced by the generator, so those two are the only genuinely unreferenced mutate scripts, and even
  they need an owner check before removal.

## 3b. Four look-alike trees: which one is real

Session root `~/milkv-titan-f45-vibe-jcode/` is **not** a git repository. Everything below lives under
`davidmarceau-projects-sam/`. Measured 21 Dec 2026:

| path | nature | `fibmalloc-core/src/arena.rs` |
|---|---|---|
| `rs-fibmalloc-wrkspc/rs-fibmalloc/` | **canonical library**: workspace submodule, branch `master`, remote `github.com/omac777/rs-fibmalloc` | 7382 lines, `resize` present |
| `rs-fibmalloc-wrkspc/` | **canonical workspace** repo: tools, `docs-sam/`, gates | n/a |
| `mutate-verify-sam/`, `mutate-head-sam/` | registered **git worktrees** of the library, detached HEADs `6398c5d` / `2dc024b`, 121 and 120 behind `master` | 4428 lines, **no `resize`**: pre-U10 code |
| `headcensus-sam/` (at `davidmarceau-projects-sam/`, **not** inside the workspace) | plain file copy, no `.git` | 6 files, no `arena.rs` at all; every one byte-identical to a blob already in library history, so it holds nothing unique |
| ~~`rs-fibmalloc-wrkspc/{probe,mut-crust,head-probe,head20c}-sam/`~~ | **all four absent as of 22 Dec.** Only `probe-sam` has any record of removal: the status board's mouse row says "Resolved 13:55Z by me, not by you", and that row mixes coordinator and lane prose, so who did it is not actually established. Nothing at all records the other three | were 7382, 7382, **7178**, absent, 7382 lines: mixed vintages, and edits were invisible to every repo |

This is the single biggest way to silently lose work here. The set is not stable: `head20c-sam` appeared
between two listings of the same directory inside one session, so count the copies again rather than
trusting this table - `find . -name arena.rs -not -path '*/target/*'` is the only honest census.
Re-counted 22 Dec 06:45Z: that find returns **3** paths now (canonical plus the two worktrees), not four.
The table's previous row claimed the five plain copies sat under `rs-fibmalloc-wrkspc/`; four no longer
exist, and the one that does was never there, it is a sibling of the workspace. Both errors are the same
failure the rest of this file is about, reading the table instead of running the command. Two empty
`wire-green-sam`/`wire-nobin-sam` and a 4-file `wire-nous-sam` (5 lines of gate logs in total) also sit at
that level; checked for uniqueness, none. `rs-fibmalloc-wrkspc/cycles-sam/` looks like another stray copy
by name but is ordinary tracked content, `git ls-files` lists all five of its markdown notes, so it is not
listed above as a hazard.

- `rg -l 'pub fn resize'` matches the file in several different trees. A hit proves nothing about which
  repo you are in; only `git -C <path> rev-parse --show-toplevel` does, and it reports the *workspace*
  root for a snapshot copy rather than erroring, because the copy sits inside a tracked parent. That makes
  it worse, not safer: the file looks tracked when the snapshot itself is not committed anywhere.
- Editing a snapshot copy compiles and passes tests, then commits nothing. These copies used to occupy roughly
  117M (`probe-sam` 53M, `mut-crust-sam` 46M, `head-probe-sam` 14M, `head20c-sam` 3.8M, `headcensus-sam`
  636K) of stale forks that `find` matches as easily as the real file. Re-measured 22 Dec: of that list only
  `headcensus-sam` (636K) survives, so the 117M is a snapshot of a condition that has largely gone away, and
  the live total at that level is now 636K plus the two worktrees (`mutate-verify-sam` 165M, `mutate-head-sam`
  24M), which are real checkouts rather than copies and are the bigger consumers.
- The git worktrees are the inverse trap: they are tracked, so `git status` works, but they are pinned to
  commits that **predate** U10, so code you expect to exist is absent, and a commit there lands on a
  detached HEAD nobody will ever merge.

Hard rule: run every edit, `cargo` invocation, and `git` command from `rs-fibmalloc-wrkspc/` or
`rs-fibmalloc-wrkspc/rs-fibmalloc/`. Before reading a file whose name matches a common pattern, confirm
with `git rev-parse --show-toplevel`. Never grep from `davidmarceau-projects-sam/` or the session root -
scope searches to a named repo path. `find` for a filename returns up to four copies here, and most are
not the one you want.

`resize` landed at `rs-fibmalloc/fibmalloc-core/src/arena.rs:7142` as
`pub fn resize(&mut self, p: *mut u8, n: usize, keep: usize) -> *mut u8`, upstream-faithful to
`arena.hpp:1185` returning `byte *`. That line number is a snapshot, not a fact to quote later.

## 4. Claim files before editing them, and report when you are done

Trust does not serialise two agents writing one file; the lock board does.

```sh
bash rs-fibmalloc/scripts/locks-sam.sh list                     # before you touch a shared file
bash rs-fibmalloc/scripts/locks-sam.sh acquire <path> "<note>" --adopt   # --adopt for pre-existing dirt
```

`list` is the board. Running the script bare prints usage text, which reads like an empty board and is not.

**The ball, not the file.** One lane holds the ball at a time, and that lane holds the right to edit a *set* of
files (up to `SET_MAX`, default 1000); every other lane is denied until it is handed back. The earlier rule was one
active file per worker, and it backfired exactly once: a fix whose engine change, gate test, and prose all move
together could not be held as a unit, so the next file got edited while unclaimable, which is the unannounced edit
the register exists to prevent. Serialisation is now per-lane rather than per-file, which is stronger against the
collision that actually happened, not weaker. `land` releases one file and keeps the ball; `release` with no path
gives the whole set back. A commit past `LAND_MAX_FILES` (default 1000, capped at the same 1000) still needs a `--sweep
"<reason>"` that goes into history. `scripts/locks-sam-test-sam.sh` exercises all of it in its own
throwaway repo (`bash rs-fibmalloc/scripts/locks-sam-test-sam.sh` prints a `pass=/fail=` tally), so it is safe to
run while a real claim is held. I do not put its assertion count here on purpose: it grew the moment the land
check got tests, and a stale count in guidance is the same drift the rest of this file warns about.

**`land` names the last commit that touched the path, not HEAD.** So you can commit a batch in logical groups and
land them one at a time, in any order, after later groups are committed. Before this, `land` required HEAD itself to
touch the path. Commit a second group before landing the first and the first was unlandable, and the escape hatch that
offered itself was a bare `release`, which leaves no commit reference in the ledger at all. The cleanliness check
still means the landed blob is the version in the working tree. Attribution no longer proves your commit is the newest
one in the repository, and it never proved you did not batch: the width ceiling is what governs that.

**Reading the ledger: a `RELEASE` line is not by itself a drop.** `do_land` releases the claim before writing its
`LAND` line, so every landing logs a `RELEASE` first. A drop is a `RELEASE` with no `LAND` at the same timestamp *and*
`removed=1`; `removed=0` means the path was not held, and still logs. Audit with the pairing and the count, never the
verb alone, because scanning for `RELEASE` finds almost only landings. The history file is
`$(git rev-parse --git-common-dir)/fiblocks-sam/history.log`, and it is per repository, so the workspace board and the
library board are separate ledgers. **That path is relative to the shell CWD, not to the repo you asked about**: `git -C rs-fibmalloc rev-parse --git-common-dir` prints `.git`, so a loop over both repos from one directory reads the *workspace* ledger twice. Mine printed byte-identical tails for both halves, which is what gave it away - an identical result is the tell, so stop and re-derive the path rather than trusting the tally. Resolve the repo first (`git -C X rev-parse --show-toplevel`) and prefix that, and confirm separateness by reading a per-repo marker (a path only one table holds) rather than by hoping the numbers differ.

Then append your state to the `working on` / `completed` / `touched` rows in
`docs-sam/team-file-status-sam.md`, and say so to the other workers. Never run `cargo fmt` across the package when
another lane has uncommitted files - format your own paths.
- **A denied `acquire` does not stop a `;`-chained command, and the board cannot protect a file you edit after
  it refuses you.** `locks: DENIED` goes to stderr and the shell moves on, so `acquire X; echo >> X` edits a
  file you were just told you do not hold. Chain with `&&`, or check the exit status, before any write. Cost me
  a stray line in `mutate_rounds_free.rs`; caught it the same command, restored it against a saved copy, and
  confirmed the md5 matched the certified bytes, so no commit was affected.
- **Never write `rg -r` meaning recursive.** `-r` is *replace*: it takes the next argument as a replacement string
  and rewrites the match text it prints. I did it twice in one session. The second one passed `n` as the
  replacement, so every hit for `locks-sam.sh` printed as `ln.sh`, and I went looking for a script that did not
  exist and nearly cited it into a document. Recursive is the default, so ask for nothing: `rg -n` for lines,
  `rg -l` for file names, `rg -q` to test silently. A grep whose output looks authoritative and is actually a
  substitution is worse than no grep, because it invites you to stop checking. Note that this entry first shipped
  with `rg --no-matches`, a flag I invented; `rg --help` says it does not exist. Same failure, one layer down.

## 4b. Commit and push first; a gate never holds a commit hostage (owner ruling, 24 Dec 2026)

The order is: land the work, then verify it. A gate, a screen, a lock-board refusal, or an unresolved finding is
never a reason to leave changes in the working tree, and the fix for something wrong in a pushed commit is
**another commit on top**, not a revert. Two reasons, both learned here by paying:

- **Uncommitted work is lost work.** I overwrote my own uncommitted `README.md` while proving a gate non-vacuous
  and had to rebuild the restructure from scratch. Nothing in the tree, the board, or history could recover it,
  because it existed only in a working directory. Had it been pushed an hour earlier the probe would have cost
  nothing: a commit is a backup and a `git checkout` becomes survivable.
- **Verification after landing is cheaper, not riskier.** Once a change is pushed, a follow-up correction is an
  ordinary commit with its own message and its own provenance, which is what the history is for. `011970c` and
  `7bd9adc` exist precisely because I pushed a README line count of 113 that was actually 120 - the wrong number
  is in the record, the right one is in the next commit, and both are auditable. Batching the correction into some
  later verified sweep would have hidden the error entirely, which is worse than shipping it visibly.

Corollaries that follow from the ruling rather than from my taste: never `git checkout`, `restore`, or overwrite a
file that holds work you have not pushed, even as a test fixture, and even to prove a gate works - copy it
somewhere else first. A non-vacuity probe runs against blobs, not against the working tree. If a screen says a
landed commit is wrong, you have not failed and do not unwind: you add the commit that fixes it and say what
changed. `locks-sam.sh` still applies as the edit fence, but being denied a claim is a reason to hand the file
back, not a reason to leave the rest of your work uncommitted.

## 5. Runtime budget: you are co-tenant with the koji web server on this RISC-V box

This session was started with `systemd-run --user --scope --slice=jcode.slice nice -n 19 ionice -c 3`,
and `~/.config/systemd/user/jcode.slice` sets the caps below. Measured values (21 Dec 2026):

| resource | cap | consequence for you |
|---|---|---|
| memory | high 54G, max 58G | a build over 54G is throttled into swap first; do not raise parallel jobs to "use all the RAM" |
| CPU | `CPUQuota=680%`, `AllowedCPUs=0-7` | 8 cores visible, but the slice shares them with the web server and SSH |
| CPU priority | `nice=19` | inherited by your children, so a runaway build yields to the web server instead of hurting it |
| disk I/O | `ionice -c 3` idle, `IOWeight=10` | throughput arrives in bursts; a build that looks stalled may be I/O-starved |

The machine has 62G and 8 cores; `MemoryMax=58G` is deliberately 4G below physical so the OOM killer
chooses *us* and not httpd. Keep headroom: normal operating point is around 10G, so a single job should
stay well under that on riscv64, where a release build of this workspace peaks far higher than on x86.

Operational rules that follow from these numbers:

- Default to `-j 4`. The 680% quota is 6.8 cores' worth, so `-j 8` is legal but leaves nothing for httpd,
  and `-j 1` wastes the quota. Drop to `-j 2` when another lane is building at the same time, or when a
  full release suite is compiling together with anything else. Check `memory.current` in
  `/sys/fs/cgroup/user.slice/user-1000.slice/user@1000.service/jcode.slice` before starting a big job;
  above about 40G, serialise. Oversubscribing here buys latency and swap, not throughput.
- Expect wall-clock times several times longer than an x86 dev machine. Launch long builds and mutation
  sweeps with `run_in_background` and report progress; do not sit in a foreground command that times out,
  and do not conclude a job is dead because a phase is slow. Check `memory.current`, `cpu.stat` throttling,
  and `ps` before deciding anything is hung.
- Do not edit, move, or "optimise" any systemd unit under `/etc/systemd/system/`, including `kojid.service.d`,
  `saratoga-kojid.slice`, or the web server. The user asked for those files to be left alone; they are what
  keeps production alive while we build here.
- Never run `sudo` to raise our own limits. Being constrained relative to the web server is the point.

## 6. Provider and model, so you do not go hunting

Single provider, paid plan: Alibaba Cloud Model Studio (DashScope) via the OpenAI-compatible API,
model `qwen3.8-flash`, launched as `--provider openai-compatible --model qwen3.8-flash`. `config.toml`
restricts the model picker to that provider on purpose. Do not try to switch providers or fall back to
another endpoint, and do not route work through a provider that needs a different key.

Naming trap, do not get misled by it: inside Jcode the OpenAI-compatible transport lives in a module
and environment slots inherited from the old OpenRouter code, so `JCODE_OPENROUTER_API_BASE`,
`JCODE_ACTIVE_PROVIDER=openrouter`, and `"openrouter"` in source do **not** mean traffic goes to
OpenRouter. On this host that base var resolves to
`https://ws-iml8ouuaht3gg0lj.ap-southeast-1.maas.aliyuncs.com/compatible-mode/v1`, `config.toml`
contains zero references to `openrouter.ai`, and no `~/.jcode/openrouter.env` exists. All inference
billed here is DashScope, and no OpenRouter account is involved or funded.

Practical consequences of a fast, mid-size model on a long verification-heavy task:

- Keep each verification cheap and decisive. Prefer one `cargo test` filter over re-running whole suites
  hoping for a signal, and re-read a file section rather than the whole file.
- Do not carry facts forward in prose. Re-derive them from the tree each cycle, because a summary that
  was true two commits ago is now a hypothesis.
- State the command behind a number. "454 passed" should arrive with the invocation that produced it.

## 7. Memory: search is exact-substring, and automatic recall is disabled

From source (`jcode-memory-types/src/lib.rs:830-844`) plus experiments on 21 Dec 2026:

- `memory_matches_search` is `searchable_text().contains(normalized_query)` - a single substring test.
  It is not keyword-AND, not OR, not semantic. `normalize_memory_search_text` lowercases and turns
  whitespace, `-`, `_`, `/`, `\`, `.`, `:` into spaces, so punctuation never needs to be typed.
- Consequence: a multi-word query only matches if those words are **contiguous** in the entry.
  Measured: `regenerates the Rust catalogue` hit; `fibmalloc-sam-tools mutate_rounds generator` hit
  nothing even though all three terms live in one entry. Even a 2-character query matches by substring.
- Scopes: `search` and `recall` default to `MemoryScope::All` (`tool/memory.rs:290`), which contains
  **both** stores, while `remember` defaults to `project` (`tool/memory.rs:149`). So project-scope entries
  are found by the default search - verified, every entry I saved as `(project)` this session was
  retrieved by `search`. Narrowing breaks it: a `scope: "global"` query cannot see a project entry and
  vice versa. Pick a scope on `remember` deliberately when a fact is meant to be user-level.
- Automatic recall needs a Jev route (`auto|laya|openrouter|typesafe|aimlapi|jcode`). This host has no
  credential for any of them, so the route resolution bails (`jev/route_resolution.rs:39`) - measured
  directly on explicit `recall`, which returned exactly that error. Whether each automatic injection
  attempted during this project got that far is not in the logs, because `persist_memory_injections = false`
  and the event log records no provider errors, so treat the automatic path as unproven-but-broken by the
  same mechanism rather than as observed to fail. `[features] memory = false` now stops both automatic
  recall and automatic extraction; the latter had fired 7 times today per `~/.jcode/logs/memory-events-*`,
  and extraction does use the session provider, so it was spending DashScope quota. The explicit `memory`
  tool remains registered because `tool/mod.rs:528` is not gated by the feature flag.

Rules that follow from substring matching rather than fighting it:

- Write the entry so that the **exact phrase you will later search for** appears verbatim in it, and keep
  that phrase short and contiguous. One topic per entry.
- When a search misses, do not conclude the fact was never recorded. Re-run with a shorter contiguous
  phrase, then fall back to `list`, before asserting anything is missing.
- Never store what a command can recompute - line counts, HEAD hashes, "which tests exist". Those entries
  go stale silently, which is how this project was told its own tooling did not exist.
- Before acting on a remembered project fact, confirm it against the tree. Memory is a lead, not evidence.
- Durable project truth belongs in a repo doc, ideally behind a gate: that is what sections 2, 3, and 5
  above are, and why they live in this file instead of in anyone's recall.

## 8. Command preferences

- Prefer `rg` (ripgrep) over `grep` for all searching, including counts. `rg -c`, `rg -l`, `rg --stats`.
  It is faster, respects `.gitignore`, and handles Unicode without locale surprises.
- `rg -r PATTERN REPLACEMENT` is the **replace** flag, not a recursive switch (recursion is the default).
  It rewrites matched text in the printed output, which produced two bad readings in one session:
  `rg -rl 'fn search'` displayed `pub l(&self, query: &str)` because the real name matched and got
  replaced, and `grep -c` prefix matching then reported a variable that did not exist. Use plain `rg`.
- Count with `rg -c` per file and sum, and verify a number before quoting it. Use `rg -F` for literals
  containing regex punctuation, and check exit status: `rg` returns 1 on no match, which is a finding,
  not an error.
- **Do not invent a CLI flag and then read the tool's own help text as its output.** I ran
  `fib-citation-sam --check`, got `unknown option`, and the usage block printed
  `exit: 0 clean, 1 hard findings, 2 audit did not run`. That last line is a *legend for exit codes*, and I
  briefly recorded it as "1 hard finding" from my own edits. The tools take no `--check`: `fib-quote-sam --full`
  and `fib-citation-sam` with no option. When a command errors, the output that follows describes the command,
  not the tree. Read the real invocation from the caller (`run-gates-sam.sh:504`), and check whether a number
  appearing in help text could possibly be a measurement of anything.

## 9. Where durable knowledge belongs

| kind of fact | where it goes |
|---|---|
| something the tree can be checked against | a `-sam` doc in this repo, ideally behind a gate |
| user preference, tooling policy, procedure | this file, or `~/.jcode/prompt-overlay.md` if machine-wide |
| user-level identity, cross-project taste | agent memory |

Agent memory here is keyword-AND retrieval only, so an entry is findable only if it contains the exact
words a later searcher will type. Put the searchable nouns in the first line, one topic per entry, and
never store a conclusion about files that a command can recompute - that conclusion goes stale the moment
the tree moves, and nothing will tell you.

## 10. Gates need oracles that can be wrong

Lessons from replacing the frozen `quote_mismatch=104` pin (2026-12-21). All of these were measured, not assumed.

- **A frozen count is a claim about a tree nobody can rebuild.** `104` matched no tree at all: the capture came
  from a dirty working tree, and the port over a clean worktree at the closest commit `7918341` reports 105.
  Derive the expectation from what the capture *asserts*, claim by claim, so prose growth and honest repair
  both pass and only a lost finding fails. A count floor (124 > 104) does not catch a screen gone blind on one
  citation; a per-claim rule does. Proven by deleting a single `munmap` ident from the screen and watching the
  gate name it.
- **"Still asserted" has to mean "still quoted", judged by the screen's own accept path.** `claim_states` called a
  captured claim live from `site.contains(cite) && word_matches(site, ident)`. That agreed with the screen only
  while the screen had found a finding, because a `QuoteMismatch` is produced from a span that already passed the
  span gates; on an `AbsentFromTarget` claim, which never saw a span gate, the two strings stay on the line as
  prose long after the quoted form is gone. Measured against the remedies the screen prints for itself: moving the
  citation retires a claim, dropping the backticks does not, adding a companion citation does not. Two of three
  documented repairs would have left parity demanding a verdict no screen run can produce, so a doc-repair batch
  fails the gate *for repairing*. `quote::asserts_claim` is now the single model. The parity test is what proved
  the first two attempts at it wrong: requiring a span to contain its own citation retired 6 live claims, and
  taking only the first accepted C++ token retired `__default_redzone`, whose verdict the screen still prints
  because `screen_cxx_span` breaks after the first token that *mismatches*, not the first it accepts. Both errors
  pointed the same way. A stricter liveness rule does not fail closed: it deletes obligations and reports green.
- **Two checks on the same text should not share a grammar.** `unexplained_verdicts` keeps the weaker substring
  test on purpose, even though `asserts_claim` now exists next to it. It is the only check that does not consult
  the screen's accept path, so it can still see a screen that misparses a span. Reusing the stronger helper there
  would have made the checker inherit the bugs of the thing it exists to catch, and it would have looked like
  good de-duplication while doing it.
- **A capture with no revision stamp is not evidence.** Every oracle needs the commit it came from in the file.
  `fibmalloc-sam-tools/tests/data/quote-full-sam.log` carries its provenance and the disagreement, measured, in a
  header comment. Anything that lives only under ignored `target/` is a one-machine claim: a fresh clone skips
  the comparison silently and reports green. Do not write "checked in under `target/`" in prose either, because
  that is a contradiction on its face.
- **One rule should need no oracle at all.** Every verdict the screen prints must be literally explained by its
  own citing line: the line carries both the citation string and the identifier as a whole word. A capture can
  never catch an invented or replayed finding, because it only says what was found once. `quote::unexplained_verdicts`
  is that rule and it holds for all 123 current verdicts with no baseline to compare against.
- **`Path::starts_with` is not a root-membership test when `..` can appear.** A `../..` leg makes the components
  line up while the path leaves the tree, which is how a citation escaped the repo root. Decide membership
  lexically on normalised components (fce2141), not with `starts_with`.
- **`fib-quote-sam --diff <capture>` exists; use it before hand-comparing logs.** It prints `added (n), removed (n)`
  plus the named verdicts, which is the shape this whole repair needed and had no tool for.
- **`absent` is the one summary counter the working directory moves**, by a couple of points, because bare-name
  candidate resolution searches from the CWD (measured 234 from `rs-fibmalloc/` against 216 from this root at 11:50Z).
  Do not pin the exact number in prose; it moves with every doc edit, which is the frozen-count error above. Quote it
  with the root attached or not at all. The other five counters do not move.
- **A crate with no `rustfmt.toml` above it is formatted by defaults, and defaults are a third style.** `gate_fmt`
  reported DRIFT on `fibmalloc-sam-tools`: it has no config file and none above it, while `rs-fibmalloc` has one
  (`use_small_heuristics = "Max"`). Two measurement traps on the way there. Counting hunks with a per-file
  `rustfmt --check` loop inflates the total, because `rustfmt` recurses into the `mod` submodules of the file you
  hand it, so `lib.rs` re-reports `mutate.rs`, `repo.rs`, and `runner.rs`; `cargo fmt --check` is the number to trust
  (47, where the loop said 62). And the "obvious" fix is the trap: adding a config at the workspace root made it
  worse, 47 against 644, because `cargo fmt` passes a root `--config-path` that overrides per-file discovery for
  *every* member, so it reformats `fibmalloc-core` as well. Measure a config change by counting hunks both ways
  before landing it, and look at which member the new hunks belong to. See 1ff1454.
- **A mutation "unreachable" note is an oracle claim about inputs, and test-suite state is not evidence about
  inputs.** Two RESIZE rows survived the 11:31Z sweep annotated as equivalences: one said `fresh.ptr` is never
  null because nothing exhausts the arena mid-grow, the other said bin rounding hides an off-by-one request.
  Both were false. `allocate` refuses `n > usize::MAX >> 1` (`arena.rs:6566`) on its second line, before
  provisioning and before boot, so `push(usize::MAX)` yields null through the public API; and at
  `n = FIB_UNIT + 1` the tier rounds `push(n)` to `2 * FIB_UNIT` while `push(n - 1)` returns an exact `FIB_UNIT`
  grant, i.e. shorter than the request. The first draft recorded *what its tests happened to do* and then read it
  back as a property of the function. A public API that takes a `usize` has every `usize` as input: probe the
  ceiling and boundary cases before calling an arm unreachable. Two tests, no fixtures, closed both GAPs and took
  the sweep from `killed=7 survived=5` to `killed=9 survived=3`.
- **Record which profile a kill or an equivalence was measured in, because the profile is part of the claim.**
  `mitts test` runs the dev profile (measured: `target/debug/deps`, "dev profile completed"), so both new kills
  die on `debug_assert!(fresh.len >= n)` at `:7201`. In a release build that check is gone and the same mutants
  would survive with the same tests. The rows therefore stay unlabelled rather than `equiv`, so a profile change
  surfaces as a GAP instead of a quietly satisfied claim. Same reasoning applies to the sweep baseline count: a
  battery that reports "16 ok" is asserting the filter matched 16, which is why an added test must be reflected
  in the round's own doc header, not just in the test file.
- **A recorded count is a claim about a tree, so check that some tree matches it.** The status row carried core
  `457 passed / 1 ignored` default and `451` all-features. Counting `#[test]` attributes per tracked tree gives
  447 at `20c606f`, 457 at `5107a5e`, 459 at `1a0a4c1` and `912f6f3`, 462 at `37a733a`, and no tree in
  `20c606f..HEAD` has 458. Attributes are a valid stand-in for the compiled set here: today they match exactly
  (462 attributes = 461 passed + 1 ignored), and the all-features run is 462 - 6 = 456, the six
  `cfg(not(feature = "run-batch"))` tests. So `457 passed` would need a 458-attribute tree, which matches nothing:
  those numbers came from a dirty tree, exactly like the `104` quote pin. The corrected pair (461 / 455, from the
  13:45Z logs) is self-consistent by the same arithmetic. Prefer a delta that *explains itself* over a delta you
  can narrate, and say which of the two you did.
- **A sweep that exits 0 in 0.00s did not run.** `full_sweeps_enabled()` returns false
  when `FIBMALLOC_MUTATE_FULL` is unset, so the round self-skips and prints a line that reads like a pass. I
  nearly recorded a RESIZE re-sweep off such a run. Trust a sweep only when it reports a wall-clock cost and a
  baseline count it actually built per mutant, not a bare `0 ok`-shaped green.
- **A null from one big carve is not exhaustion, it is often just "too big for what is left".** `bump` rejects on
  `off + len > VA_RESERVATION_SIZE` (`va.rs:174`), so a single `carve_reserved(WHOLE)` fails once the cursor has
  moved for any reason, even with most of the reservation free. To reach real exhaustion a probe has to fill the
  reservation granule by granule until a sentinel null lands, not ask for the whole thing at once. My first probe
  asked for the whole thing, got null, and would have "proved" a degradation that was only a size refusal.
- **A test that corrupts process-global, unresettable state cannot live in a lib unit-test binary.** `VA_OFFSET`
  is a `static AtomicUsize` (`va.rs:56`) with no reset, and libtest runs every `#[test]` of one binary in a single
  process, so a reservation drain inside `arena_test.rs` would starve `carve_reserved` for every later
  in-reservation `va::contains` check in that same binary. Give such a test its own `fibmalloc-core/tests/*.rs`
  integration binary to contain the blast radius. A side benefit is that it stays out of the `--lib` mutation
  baseline (`Runner::args` pushes `--lib`), which is right here: the test asserts a *degradation*, so it should not
  count as a mutant-kill oracle for the target-bearing allocation paths.
- **A citation into the tools crate can be wrong and the gate will not fail, because the kinds that catch it are
  soft.** `Repo::open` wires the sibling `fibmalloc-sam-tools` crate into the scan on purpose (via `TOOLS_DIR`),
  so a line-numbered reference into `mutate.rs` resolves. If the number is merely wrong but still inside the file,
  the finding is `Kind::AnchorMiss`, and `is_soft` puts `AnchorMiss`, `Unvendored`, `External` in the
  "counted, never a failure" bucket while only `OutOfRange`, `Unresolved`, `ReversedRange` are hard. With
  several hundred anchor misses already on the board a new one is invisible by eye too: removing two stale
  references from the FREE and ALLOC round docs moved `anchor_miss` by exactly 2 and left every other counter
  untouched, which is the only reason the effect was visible at all. So a wrong-but-in-range line number is not
  caught, and `files=91` includes the tools sources. The corpus is narrower than the repo, which matters for
  status prose. Reconstructed to match `files=91` exactly: `repo::root()` resolves to the **library** checkout
  (`REPO_DIR = "rs-fibmalloc"`), never the workspace, so `SCAN_DIRS` (`docs-sam`, `fibmalloc-core/src`,
  `probes-sam`, `scripts`) are library-relative. The 97 files with a `SCAN_EXTS` extension are those four directories,
  plus `rs-fibmalloc/README.md` from `ROOT_SCAN_FILES` (pushed directly rather than through `collect`, because
  `collect` runs at `min_depth(1)` and a plain file would add nothing), plus `fibmalloc-sam-tools/src`; minus the seven
  `is_quarantined` drops (six `wip` / `arena-recovered-sam` probes, plus the generated register module) = 91. Per
  component: 27 `docs-sam`, 18 `fibmalloc-core/src`, 18 `probes-sam`, 7 `scripts`, 20 `fibmalloc-sam-tools/src`, 1
  README. Read the two lists as two questions: `SCAN_EXTS` (`rs`, `md`, `cpp`, `sh`) is which files are *read for*
  citations, `TARGET_EXTS` (`rs md cpp hpp h cc cxx c toml sh py txt`) is what a citation may *name*. So the three
  `mutate-bin-sam.py:NN` coordinates in `mutate.rs` (14 across all `.py` targets there) are resolved and
  range-checked, while `mutate-bin-sam.py`'s own comments are never scanned for coordinates. That is also what section
  13 means when it says a `.py` edit can regress drift: the file is a target, so shifting its lines breaks the
  coordinates that point at it, whatever its extension.
  **This number was `files=86` here for about 45 hours (`c102b15` is dated 2026-12-22 02:48Z), and the drift was
  silent in exactly the way section 10 is about:** three tools sources (`register.rs`, `bin/fib-register-sam.rs`,
  `bin/fib-fast-sam.rs`) and two library
  files (`docs-sam/fibmalloc-coverage-faq-sam.md`, `scripts/locks-sam-test-sam.sh`) entered the corpus, and a third
  library file (`fibmalloc-core/src/citation_register_sam.rs`) entered and was dropped again by a quarantine rule
  added after the pin. 86 + 3 + 2 = 91 closes it. The reconstruction above is the durable part; if you cannot
  reproduce the total from the components, the components are what to re-measure, not the total to re-pin.
  `fibmalloc-sam-tools/tests/` is outside the scan, only its `src` is taken. Consequence: the workspace root's
  `AGENTS.md`, `README.md` and `STATE-RUST-PORT-sam.md` are not scanned at all, because every root they could be
  relative to is the library. Verified rather than assumed: appending a stale `mutate.rs` line range to a line in
  the workspace status board left every counter identical. Rule for prose anywhere: cite a symbol, not a line.
  Do not infer a gate's coverage from which files you think it scans, and do not write an explanation of a
  silent-pass into the state doc until the delta has been measured. My first draft of this claimed `mutate.rs`
  was invisible to the screen; it was not.

## 11. Scratch state is shared state

- **The lock board is per git repository, not per workspace.** `scripts/locks-sam.sh` resolves its directory with
  `git rev-parse --git-common-dir` (line 59), so there are two tables: `rs-fibmalloc-wrkspc/.git/fiblocks-sam` and
  `rs-fibmalloc/.git/fiblocks-sam`. Running the library's script with a CWD at the workspace root silently registers
  a claim on the *workspace* table for a path that lives in the *library*, and `list` from the library then reads
  "no claims held" while a claim is held elsewhere. Acquire from the repo whose file you are editing. My claim for
  `fibmalloc-core/tests/uc01_sizes_test.rs` sat on the wrong board for fifteen minutes before I noticed, because the
  script happily accepted a path that does not exist in the repo it was run from.
- **A probe file under `fibmalloc-core/tests/` is a build input, not a scratch file.** Anything matching
  `tests/*.rs` there is compiled by every `--all-targets` sweep: `clippy -D warnings`, cold clippy, `cargo fmt`
  (a `rustfmt` run over the whole member), and every test-count baseline. One leftover `zz_branch_sam.rs`, deleted
  and recreated three times during mutation probing, flipped `clippy=101 clippy_cold=101 fmt=1` on an otherwise
  green run, and the failures were reported against the lane that happened to be running, not against the file.
  Remove the probe in the same command that reads its output. Two specific traps that bit: `Arena::pop` is
  `#[must_use]`, so a cleanup loop that ignores its return value is a hard clippy error in a probe that compiles
  fine with `cargo test`; and an unformatted probe makes the *crate* look fmt-dirty.
- **A gate field that was green and goes red is my fault until the working tree proves otherwise.** The cheap
  check that settles it is `git status --porcelain` including untracked, in the repo the gate reads, not just in
  the repo I typed commands from. Both failures above were self-inflicted and both looked like someone else's
  regression.
- **Read a diff hunk before concluding anything from it, including whether I was wrong.** I wrote `README.md:26`
  for the shrink row in a status row and a commit message, then "corrected" it to `:25` after seeing
  `git diff -U0 aba4a59..HEAD -- README.md` print `@@ -25,2 +25,2 @@`. That hunk header means *two* lines starting
  at 25 changed, i.e. 25 **and** 26, so my original number was right and the correction was the actual error. The
  cheap disambiguation is to match on content rather than count: `grep -n '^| 4 | shrink' README.md` returns 26
  in both the old and the new tree (the leading `|` is literal in BRE; do not write `^\| 4 \|`, which with BRE
  alternation matches every line and I had to delete that from this very entry), and the table is row N at line
  22+N. **That last clause was a property of one tree, not a rule, and it is now false in both READMEs it could
  mean.** Re-measured 24 Dec: the workspace dashboard moved to `25 + N` when the two evidence columns left the
  table, and the library README is `33 + N` in the same tree, so the same phrase `| 4 | shrink` sits on line 29
  and line 37 depending on which file a bare `README.md` resolves to. The content match survives; the arithmetic
  does not, and there is nothing to infer the offset from. The general shape worth remembering: a
  `-U0` hunk `@@ -L,C` covers lines L through L+C-1, and a count of 2 is easy to misread as a single line while
  half-expecting to find a mistake.
- **When I go to fix a phrase and rg cannot find it, that is a finding about my notes, not a no-op.** The
  "no public route to a frozen block" wording existed only in my status row, never in README. Editing from memory
  instead of searching first would have invented a change to a file that needed none, and shipped a wrong reason
  with it. The fact was wrong too: `region.frozen` is a public `AtomicBool` (`region.rs:83`), so reachability was
  never the argument. `Arena::resize` has no frozen load at all; its three mentions in `arena.rs:7142`-`:7221` are
  comments. Search, then write the reason that survives the search.

## 11. Lessons from the ALLOC round (2026-12-21, row 1 breadth)

- **Split a composite demotion reason into its claims and test each one separately.** Row 1's `B ½` rested on
  one sentence, "no level-1 matrix, no mutation sweep", which was actually two claims with opposite truth
  values: the matrix existed all along (`uc01_sizes_test.rs`, landed 01:57, before the 05:52 note cited its
  absence), while the sweep genuinely was missing for the dispatch body. Confirming or refuting "the reason"
  as a unit would have got both halves wrong: accepting it misses an existing matrix, rejecting it wholesale
  skips building the round that turns the rejection into evidence. A recorded reason is a conjunction, and a
  conjunction needs one verdict per conjunct.
- **Check what an anchor substring matches in, not just that it matches.** `if n < FIB_UNIT` appears in the
  generated catalogue (`mutate_rounds.rs:983`), which reads as "the tier boundary is already swept" until
  you look up and find it is `temporal_key`'s body, a different function with similar bounds code. Same for
  `return Chunk::EMPTY;`, which appears three times in `allocate` itself, so a one-line anchor is ambiguous
  and needs a second line to pin the arm. The check that costs one `sed -n` around each hit is the check that
  keeps a coverage claim honest.
- **libtest ORs multiple positional filters; put them all after `--`.** `mitts test -p fibmalloc-core --lib
  -- allocate_ cadence_` runs the union (4 tests, 410 filtered, verified before the sweep). Without the `--`
  the second filter is rejected outright as an unexpected argument, which I hit with a hand-typed command.
  A round with two test families needs both filters or one family silently has no oracle, and its mutants
  survive for the wrong reason - which no per-mutant line in the report distinguishes from a true GAP.


## 12. Lessons from the FREE round (2026-12-22, row 2 breadth)

- **Verify a gate at the same scope the gate runs.** I ran `cargo clippy -p fibmalloc-sam-tools --tests`, got
  a clean finish, and reported "clippy clean". The pipeline then failed at `clippy=101` because the actual
  gate is `mitts clippy --workspace --all-targets -- -D warnings` run from `rs-fibmalloc`, whose members are
  `fibmalloc-core` and (via the workspace-root manifest) `fibmalloc-sam-tools`, and the real error sat in the
  library's **test target**, the one place a tools-crate-only run cannot see. A subset green is a subset
  claim. Run the gate at its own scope, or state the narrower scope in the report and do not extend it to
  "clean".
- **Adopt and land with the identical path string; the board will not catch a mismatch.** `do_release` does
  an exact `awk` match on the table, so adopting `arena_test.rs` (basename) and later landing
  `fibmalloc-core/src/arena_test.rs` (full path) leaves a stale row: `list` still reports `claims=1` even
  though the commit is real and pushed. The land itself succeeds and the history shows the correct SHA, so
  the leak only surfaces an hour later when the next `acquire` is refused. Clear it explicitly with
  `release <the exact basename you adopted>`. Best practice: use the same full path for every board verb on
  one file, or pick the basename once and stick with it, do not mix.
- **Cold clippy on a warm cache proves nothing; look for units_checked.** The lesson text is in the script's
  own comment (line 21 area) but I relearned it: the first clippy re-run after the fix finished in 0.12s with
  no `Checking` line at all, which reads like a pass and is a cache hit. The cold re-run in a fresh target dir
  took 12.29s and printed `Checking fibmalloc-core`; that one is evidence. A green fast path on a warm dir
  can be a green *nothing ran* path, and the only cheap disambiguation is a `Checking` line or the wall-clock
  it took to not-print one.

## 13. A manifest pin is load-bearing prose, not metadata (2026-12-22, MSRV 1.95 -> 1.102)

Raising `rust-version` to match the installed nightly looks like a one-line edit to a build file. Here it was
six files, because the old value was the *stated reason* for code that exists. Lessons, all measured:

- **Grep the old value as a *claim*, not just as a setting.** `rg '1\.95'` found the two manifests and four
  places where prose *explains a decision by citing the pin*: `bin`'s doc comment, section 16.1 of the arena
  lane doc, a comment in `mutate-bin-sam.py`, and the build doc. Editing only the manifests would have left
  all four asserting something the toolchain no longer does. When a number justifies code, changing the number
  falsifies the justification. Fix the reasoning or delete the claim; do not leave it in the present tense.
- **Re-measure the constraint instead of assuming it lifted.** The `bit_width` intrinsic had been rejected by
  `incompatible_msrv` at 1.95. Rather than assume 1.102 changed that, I put the intrinsic back in `bin`'s body
  and ran the real gate: workspace clippy `--all-targets --all-features -D warnings`, exit 0, with a
  `Checking fibmalloc-core` line to prove it was not a cache hit (section 12 above applies to this probe too -
  my *first* run of it finished in 1.2s with no `Checking` line, which is nothing ran, not a pass). So
  deviation 3's *reason* moved from compulsion to fidelity, while the *body* stayed put: rewriting it would
  shift every line below it, and `arena.rs` is pointed at by 538 numbered coordinates (175 written inside the
  file itself, 363 from 26 other files), so a body-only tidy buys nothing and costs a renumber.
- **Not every blocker lifts with the pin; check each one.** The `ilog2` rejection rests on
  `Option::unwrap_or`/`map_or` not being const-callable, which still fails at 1.102 (E0658, measured). And
  `run_at` is still not const, for three reasons I could name from the failure text: pointer-to-integer casts,
  `AtomicU16::load`, and `usize::from(u16)`. A bump removes *some* constraints; asserting "the MSRV reason is
  gone now" wholesale is the same lazy-conjunction error as section 11's demotion reason.
- **A raised pin silently excludes older toolchains.** `cargo +stable` (1.100.1) now refuses the workspace
  outright. Nothing here runs `+stable` (checked: live `.sh` runners have no toolchain override, and the
  historical `cargo +nightly` lines in the review docs resolve to the nightly the pin names), but it belongs
  in the build doc because it is a fact about how this tree is allowed to be built.
- **Content drift against HEAD is a commit-ordering problem, not a gate bug.**
  `gate_drift_against_head_sam` flagged all three new `Cargo.toml:8` citations while the edit was uncommitted:
  HEAD still holds `1.95`, so the cited line no longer says what the prose anchors on. Committing the library
  resolves it, because the gate's baseline is HEAD. What did *not* self-resolve was a real one-line gain in
  `mutate-bin-sam.py`: my rewrite of its comment overflowed the original 3 lines by one, shifting `:188` and
  `:195`, which `fibmalloc-sam-tools/src/mutate.rs:1742` cites. Condense prose to the line budget the corpus
  already cites against, then re-check the specific cited lines are byte-identical to HEAD, not merely that the
  file compiles.
- **`citation-check` reads `.rs`/`.md`/`.py`/`.toml`; the quote screen does not screen `.py` as a source.**
  The two gates have different corpora. Script comments are checked by the citation gate for coordinates and
  were invisible to the quote screen, so a `.py` fix cannot regress the ratchet but *can* regress drift.

## 14. A prebuilt screen binary is a snapshot; rebuild it before trusting a count (2026-12-22)

This is the stale-artifact trap from section 10 and 12, hit again on the quote screen itself, and the reason is
sharper than the test-count case: a gate binary compiled *before* a screen-logic commit silently uses the old
logic while the source on disk reads as new.

- **The `fib-quote-sam --full` total depends on `quote.rs`, not just the docs.** A `QUOTE_MISMATCH` count is a
  function of (documents, tree, screen logic). Editing the screen changes the count with no doc edit at all. When
  `bac534b` ("a digit-led span is not a symbol name", committed 03:13 local / 08:13 UTC) landed, it retired six
  digit-led commit-reference verdicts in the arena lane doc (`rs-fibmalloc/docs-sam/fibmalloc-arena-lane-sam.md`:
  seven-digit git-SHA spans like `7559390` and `2957579`; the old screen read six of them as symbol names). The
  tree's honest total went 82 -> 76 *because of that screen change*, not any doc edit.
- **The release binary predated that commit.** Earlier in the session `ls` showed `target/release/fib-quote-sam`
  built about an hour before `bac534b` landed, and running it reported 82: six findings that no longer exist in
  source. That exact build mtime is no longer re-measurable (I rebuilt it at 14:58 local), so the pre-rebuild
  observation is quoted, not reproducible. The tell was that the same tree gave 76 from a fresh debug build and
  82 from the stale release binary. A stale binary manufactured six non-existent findings.
- **Fix before anything else: `cargo build --release -p fibmalloc-sam-tools --bin fib-quote-sam`, then re-run.**
  The rebuilt release binary and the current debug binary agreed on 76, which is what the ceiling artefact pins.
  Confirm by mtime (`ls -l target/release/fib-quote-sam`) against the screen-logic commit date, not by which
  number "feels" right.
- **This is a standing hazard across any toolchain or `mitts`/jcode upgrade.** A rebuild can leave a `target/`
  binary from before a screen-logic change if nothing recompiled it. Re-read the count from a binary you just
  built whenever the number will drive an edit. The captured oracle `quote-full-sam.log` carries the same hazard
  in the other direction: it is a frozen capture, so diff a live run against it (`fib-quote-sam --diff
  <capture>`) instead of assuming it equals the present.

## 15. What the ABI layer can and cannot prove about itself (2026-12-23, measured)

Three facts about the facade/ABI crates that cost real time to establish, all re-measured in the session that
landed `57248ca`, and each one is the kind a doc comment quietly assumes:

- **`fibmalloc-abi` cannot hold tests, and the manifest says so on purpose.** `crate-type = ["staticlib", "cdylib"]`
  with `test = false`. Building that source as a test binary defines strong `malloc`/`free` inside the process
  running the suite, so the harness allocates through the allocator under test. The symbols *are* the artifact, so
  the artifact is what gets exercised: `fibmalloc/tests/abi_interpose_sam.rs` re-executes one of its own tests as a
  child under `LD_PRELOAD`. Do not "fix" this by setting `test = true` to get a green test count.
- **`cargo test -p fibmalloc` does not build `fibmalloc-abi`.** Measured: with the ABI source touched to 01:27:31,
  the debug cdylib stayed at 01:22:40 across a passing test run, and `cargo test --workspace --all-targets --no-run`
  leaves it untouched too. So an interposition test that only searched for an existing artifact would certify an
  arbitrary earlier build, or skip. The test therefore builds what it cannot find, and rejects a candidate older
  than `fibmalloc-abi/src/lib.rs`. The nested `cargo` is safe because the outer cargo drops the package lock before
  running tests (verified by calling it from inside a test), not by assumption.
- **The C oracle for interposition is not "glibc crashes", it is "glibc does not refuse".** Unpreloaded,
  `malloc_usable_size(&stack_slot)` answers with a number (a hand-run variant of the same sequence instead died on
  SIGSEGV, exit 139; the C standard leaves both outcomes open for a pointer libc did not return). Preloaded, it
  returns 0 and `realloc` returns null. That asymmetry, not a crash, is what makes the child test a discriminator.
  Do not write the glibc side as a fault in docs or tests; only one of the two shapes was reproduced on demand.

**And a correction to my own record, because it is the failure this file is about.** In the same session I stated
that `include/fibmalloc_abi.h` was tracked and that `AGENTS.md` already carried these lessons at commit `6f05273`.
Both were false: `6f05273` is not an object in either repository, and `find` over the whole session root for a
`fibmalloc_abi.h` returns nothing, in the tree or in `git log --all --diff-filter=A` for either repo. There is no C
header. The entry points are `#[unsafe(no_mangle)] pub unsafe extern "C" fn` (the edition 2024 spelling of the
attribute), thirteen of them, and `nm -D --defined-only` on the cdylib lists exactly the same thirteen names the
source declares, so a consumer can use them by declaring them without a header. Nothing documented claims a
header exists, so no doc is wrong. This entry is the first place any of this
is written down, which is the point of section 9, not a footnote to it.

## 16. Two more fabrications, and the shell trap that made one of them look confirmed (2026-12-23)

Continuation of section 15, same failure, two more instances. Both are recorded rather than quietly fixed,
because the audit trail is the only thing that makes the earlier corrections worth anything.

- **`pub const IMPORTED: [&str; 5]` in the ABI crate does not exist.** My session notes listed it as a crate
  export. `rg -q 'pub const IMPORTED'` on `fibmalloc-abi/src/lib.rs` returns exit 1. What the crate actually
  publishes is seven `pub const`: six `M_*` mallopt names and `EXPORTED`. I never ran `rg IMPORTED` before
  writing about it, and the name was plausible enough to survive a summary, a plan, and two mentions in
  conversation.
- **A pipeline's `$?` is the last command's status, and that made a no-match look like a match.** Twice in one
  session I wrote `rg ... | head -3; echo "exit=$?"` and read the printed status as the search result. `head`
  exits 0 whether or not anything reached it, so one run reported `exit=0` for a search whose own section then
  prints `(empty = clean)`. The same trick in reverse made a `rg -c` inside `$(...)` followed by `head` report
  success for a citation scan that found nothing, which is the exact shape that turns a false claim into a
  "verified" one. Test the tool you care about, alone: `if rg -q PAT file; then ...; else ...; fi`, or capture
  first and check after. Section 8 already warns about `rg` exit 1 being a finding rather than an error; this is
  the same hazard one layer out, and it is worse because the output *looks* like a status check was done.
- **`nm` output shape differs between a shared object and an archive, and reading one with the other's field
  offsets silently drops data.** An undefined reference in a `.a` has no address column, so it is two fields
  (`                 U malloc`) where a definition is three (`0000...0 T malloc`). My first self-recursion check
  filtered on `$2=="U"`, which matches nothing, so it "proved" no ABI object imports `malloc` by never looking at
  an import. The conclusion happened to be right and the evidence was zero. Re-derived with correct field
  positions: `std` imports five of the thirteen (`malloc`, `free`, `realloc`, `calloc`, `posix_memalign`) from a
  single member, and no `fibmalloc_abi` member imports any of them. `--defined-only` hides the two-field lines
  entirely, which is the right flag for a `.so` and the wrong one when the question is about imports.
- **The static-link claim is real and was tested before it was trusted.** `fibmalloc-abi`'s docs say linking the
  `.a` "replaces libc's malloc outright". Hand-run on riscv64: `<malloc>` in the linked binary branches into
  `fibmalloc_abi::c_layout`, and the *same* source built without the archive aborts with 134 on a `realloc` of a
  stack address where ours returns null. So the second deployment works, and `e057278` pins the preconditions for
  it (one strong definition per entry point, no weak one, owned by a `fibmalloc_abi` member) by injecting both a
  weak and a duplicate-strong `malloc` into the archive and watching each fire a different assertion.

## 15. A copied binary points at the tree it was built in, not the tree you copied it to (2026-12-23)

`register::workspace_root` reads `FIBMALLOC_WORKSPACE`, then `std::env::var_os("CARGO_MANIFEST_DIR")`, then
`option_env!("CARGO_MANIFEST_DIR")`. Each candidate is accepted only if it has a `fibmalloc-sam-tools` child, and that
last one is a **compile-time** constant, so a `target/` directory copied into a scratch tree brings the *original*
absolute workspace path with it. Consequence, hit live: running
`fib-register-sam reset --force` inside `$JCODE_SCRATCH_DIR/regen2-sam/...` emptied
`citation-register-sam/register-sam.md` in the **real** workspace. Recoverable only because the file is committed
(`git checkout --` restored 2760 entries, and the library's macro file too), which is the argument for tracking the
register rather than generating it on demand.

- Never run a register verb from a copied `target/` without exporting `FIBMALLOC_WORKSPACE` to the scratch root, and
  verify the effect with a checksum of the real register taken *before* the run. `reset --force` is not scoped by CWD.
- An empty `FIBMALLOC_WORKSPACE=` is not a safe way to say "unset": `PathBuf::from("")` passes the child-directory
  guard whenever the CWD happens to sit at a workspace root, and is then returned as a **relative** root. Upstream
  discovery walks ancestors of that root, and a relative path has none, so `find_upstream` returns nothing and a
  `check` reports the *no-upstream* counters while appearing to succeed. Use `env -u FIBMALLOC_WORKSPACE`. This
  produced a bogus 1272 `coord_unverified` reading before it was caught; the true landed figure was 88.
- The CLI has no workspace argument (`usage: fib-register-sam <verb> [path ...]`), so trailing paths are file
  filters, not roots. `fib-register-sam . migrate` fails with `unknown verb .`, which is the correct refusal.
- **Rebuild in the scratch tree, do not copy `target/`.** `files_changed=0` on a pristine tree was this hazard, not a
  broken rule; the same library call (`migrate_surface`) on the same files returned `coords=3378 files=15`. When a
  CLI and an in-process call disagree, suspect the root the CLI resolved before you suspect the engine.

## 16. Bare-coordinate attribution is a capacity question, and `build` regenerates the register document (2026-12-23)

The migration's bare-continuation rule was "the most recently cited filename". In a file that cites several headers
that is wrong: `arena.rs`'s opening prose cites `arena.hpp`, then `fib_runs.hpp:308-315`, then a bare `:859`, and
recency inherited `fib_runs.hpp`, which is 322 lines. The register therefore asserted `fib_runs.hpp:859`, a
coordinate that cannot exist, and `coord_out_of_range` stayed 0 because an invisible file is `coord_unverified`, not
checked - **a soft count going down is not the finding being repaired, it is the finding being hidden.**

- The rule is now `register::target_from_stack`: walk the authored names newest-first and take the first whose line
  count can hold the number; an unknown file counts as capable, so a synthetic root reproduces the old behaviour
  exactly; if no cited file can hold it, keep the most recent name rather than re-pointing at an unrelated large
  file. `migrate_file_caps` / `migrate_code_line_caps` carry the oracle, and the plain entry points delegate with a
  caps-free closure so every existing caller and test keeps its behaviour.
- **Measured on the pristine pre-migration tree, 384 rows moved, all of them justified:** 0 rows whose old target
  could hold the line were touched, 0 rows moved to a target too small for the line. `coord_verified` went 2897 ->
  3253, `coord_anchor_miss` 388 -> 4, `coord_unverified` 88 -> 116, `coord_out_of_range` stayed 0, and accounting
  closes twice over: 3253+4+116+5 = 3378, and the 384 moved rows split exactly into the 356 newly verified plus the 28
  newly unverified. Those 28 are targets absent from all three roots - 15 `memory/mmap_bits.hpp`, 12 `mman.hpp`, 1
  `runs.hpp` - so `unverified` there means "not vendored, cannot range-check", which is honest where the old row
  claimed a file that was too short to hold the line. Counting visibility by basename only mis-scored 5 further rows
  that are path-qualified (`docs-sam/fibmalloc-buddy-tree-and-runs-sam.md`): the tool resolves a path or a basename, a
  census that indexes basenames alone must strip the directory first or it reports a regression that is not there.
  The basename-only split (351 moved between two visible files, 33 to invisible) plus those 5 path rows is the
  356/28 the audit reports, so the two measurements agree rather than compete.
- **The repair changes attribution only, never prose or line counts.** Regenerating the whole surface from the
  pristine pre-migration tree reproduced 20 of the 21 tracked sources byte-identical; the exception is the generated
  macro surface, which differs on exactly 384 lines and no others, and its total stays at 67354 lines. The register
  document stays at 14383 lines and 2760 entries. That is the check that separates a rule fix from a rewrite: if the
  sources move, the migration stopped being inert text surgery.
- **`build` and `migrate` both call `refresh`, which rewrites the register *document*, not only the macros.** So a
  transplant of a regenerated doc is not final until a `build` has round-tripped it. It nearly lost a section:
  `parse_register` closed an entry on the next `###` and grouped it under the heading current *then*, so a section
  holding one entry migrated into the following section and its heading disappeared (15 sections -> 14). Fixed by
  tracking the opening name; the regression test is
  `selftest_a_single_entry_section_survives_a_render_round_trip_sam`, and the mutant that reproduces the bug is to
  group on the current heading again (verified: that one line turns the test red and nothing else).
- Upstream discovery has one owner, `citation::find_upstream`, now `pub(crate)` and called by `register::Roots::discover`
  so the register and the citation screen resolve the same tree rather than keeping two rules that can drift. The
  three roots are library, workspace, and the vendored `fibmalloc-upstream-sam` tree, which sits at the *session root*,
  beside `davidmarceau-projects-sam`, not inside the workspace - a capacity census that `find`s only the workspace
  misses every header and invents a phantom invisible-file population. `bare.rs` still carries its own private
  `find_upstream`, so "one rule" covers citation and register only, not all three screens.
- A name that resolves to several files takes the **largest** line count, because the question is only "could this
  line exist somewhere this name denotes". `Repo::open` already puts the tools crate in the scan for the same
  reason; a basename is not unique in this tree (`README.md` is upstream's 404-line file, the workspace's, and the
  library's).
