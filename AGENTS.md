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

## 2. Do not write shell or Python harnesses

Rust only. Before creating any script, run this check in order:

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

`rs-fibmalloc/scripts/gen-mutate-rounds-sam.py` regenerates `fibmalloc-sam-tools/src/mutate_rounds.rs`
from the `mutate-*.py` harnesses. It is still idempotent against the checked-in catalogue. Retiring
*running* those harnesses did not retire *being read by* the generator. Do not delete them, and do not
hand-edit `mutate_rounds.rs`: a new round belongs in a separate module declared in `lib.rs` and added to
`all()`, or regeneration destroys it.

## 4. Claim files before editing them, and report when you are done

Trust does not serialise two agents writing one file; the lock board does.

```sh
bash rs-fibmalloc/scripts/locks-sam.sh list                     # before you touch a shared file
bash rs-fibmalloc/scripts/locks-sam.sh acquire <path> "<note>" --adopt   # --adopt for pre-existing dirt
```

`list` is the board. Running the script bare prints usage text, which reads like an empty board and is not.
One active file per worker is the intended constraint, not an obstacle. Then append your state to the
`working on` / `completed` / `touched` rows in `docs-sam/team-file-status-sam.md`, and say so to the other
workers. Never run `cargo fmt` across the package when another lane has uncommitted files - format your
own paths.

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

- Build serially or with `-j 2`, never `-j $(nproc)` or bare `make -j`. With quota 680% and nice 19,
  oversubscribing buys no throughput, only latency and swap.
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

Practical consequences of a fast, mid-size model on a long verification-heavy task:

- Keep each verification cheap and decisive. Prefer one `cargo test` filter over re-running whole suites
  hoping for a signal, and re-read a file section rather than the whole file.
- Do not carry facts forward in prose. Re-derive them from the tree each cycle, because a summary that
  was true two commits ago is now a hypothesis.
- State the command behind a number. "454 passed" should arrive with the invocation that produced it.

## 7. Memory: retrieval here is keyword-AND, and automatic recall is disabled

`memory` entries are stored and read locally, but retrieval needs **every** search word present in the
entry; it is not semantic. Queries shorter than three characters error out. Automatic recall was turned
off on 21 Dec 2026 (`[features] memory = false`) because it required a Jev inference route
(`auto|laya|openrouter|typesafe|aimlapi|jcode`) and this machine has no credential for any of them -
no `~/.jcode/*.env` file and no `OPENROUTER_API_KEY`/`TYPESAFE_API_KEY`/`JCODE_API_KEY` in the
environment, only the Alibaba `OPENAI_API_KEY`, which is not a Jev route. So every automatic recall
errored while `remember` kept appearing to succeed. The explicit `memory` tool still works with `list`
and `search` regardless of that flag.

Rules that make memory worth writing here:

- One topic per entry, and the searchable nouns in the first line, since matching is literal.
- Never store anything a command can recompute - file line counts, HEAD hashes, "which tests exist".
  Those entries go stale silently, which is how this project got told its own tooling did not exist.
- Before acting on a remembered project fact, confirm it against the tree. Memory is a lead, not evidence.
- Durable project truth belongs in a repo doc behind a gate, which is what sections 2, 3, and 5 above are.

## 8. Where durable knowledge belongs

| kind of fact | where it goes |
|---|---|
| something the tree can be checked against | a `-sam` doc in this repo, ideally behind a gate |
| user preference, tooling policy, procedure | this file, or `~/.jcode/prompt-overlay.md` if machine-wide |
| user-level identity, cross-project taste | agent memory |

Agent memory here is keyword-AND retrieval only, so an entry is findable only if it contains the exact
words a later searcher will type. Put the searchable nouns in the first line, one topic per entry, and
never store a conclusion about files that a command can recompute - that conclusion goes stale the moment
the tree moves, and nothing will tell you.
