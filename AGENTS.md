# Instructions for AI agents working in this repository

Project-local layer. Jcode loads this file for the coordinator and every worker, so a rule written
here is enforced by the environment rather than by recall. The global machine policy lives in
`~/.jcode/prompt-overlay.md`.

## 1. Workflow: implement, test, commit, report

One agent does the work. There are no doc-checking pipelines, no file-claim boards, and no parallelism in
this project: nothing that inspects prose may block compiling, testing, committing, or pushing, and no such
machinery may be rebuilt in any form, including as a "quick" test that asserts on document text.

The order is: implement, run the tests, commit and push, report. A stale line number in a document is a
next-commit fix, not a rollback reason. Uncommitted work is lost work; the fix for something wrong in a
pushed commit is another commit on top, not a revert. Never overwrite or `git restore` a file holding
unpushed work, even as a test fixture.

What counts as evidence: the instrumented **debug/dev** build, Miri, source-level behavior, and mutation
batteries in `fibmalloc-sam-tools`. Release-mode builds are not part of verification; do not run, measure,
or discuss them for progress. Keep semantic memory-ordering terms (`Ordering::Release`, `release_run`,
`release_spare`) where they genuinely name a barrier.

Every load-bearing claim about this tree comes from a command you ran this session, not from memory or a
summary. Quote the command output or say "unverified". When you correct yourself, say what the earlier
claim was and what falsified it.

## 2. Code work is Rust and structural

Rust is preferred for every test, battery, and mutation/evidence harness wherever Rust is viable.
Python and Bash are permitted fallbacks when Rust is genuinely impractical, but they are not the
default. A new mutation round is a `Round`/`Mutant` declaration in `fibmalloc-sam-tools` (types in
`src/mutate.rs`; hand-authored rounds follow `src/mutate_rounds_alloc.rs`, which exports `pub fn all()`
and `pub const TOTAL`). Ad-hoc shell inspection remains fine; harness logic follows this Rust-first
preference.

Use `ast-grep` for shape-based search and to verify a structural edit landed (definitions, impl blocks,
call sites), not `rg` substring matching. A signature-only pattern matches nothing: a Rust `function_item`
includes its body, so write `pub fn $F($$$) -> T { $$$ }`. An empty result means the pattern is wrong, not
that the code is absent; validate a pattern where you know the answer. `rg` stays correct for prose and raw
counts.

## 3. Mutation round test-target scoping

`cargo test` stops at the first failing test **target**, and a harness that sums `test result:` lines across
targets attributes kills to whichever target failed first. So a round that claims an integration oracle must
name it: `--test <target>`, with the test-name filter after `--`. Read every kill name against the tests that
actually exist in the file it claims; a clean `killed=N bad=0 restored=yes` is consistent with the intended
oracle never having started. If a mutated binary crashes, other targets still print `0 passed; 0 failed`, so a
classifier that parses a summary before the crash branch reports "vacuous" instead of a kill.

## 4. Look-alike trees: only one is real

Session root `~/milkv-titan-f45-vibe-jcode/` is not a git repo. Everything is under
`davidmarceau-projects-sam/`. The canonical paths are `rs-fibmalloc-wrkspc/` (workspace: the tools crate)
and `rs-fibmalloc-wrkspc/rs-fibmalloc/` (library submodule, branch `master`).

Run every edit, `cargo`, and `git` command from inside one of those two. Never grep or build from the session
root or `davidmarceau-projects-sam/` directly: `find . -name arena.rs` returns several stale copies (old git
worktrees pinned to pre-U10 detached commits, plain snapshot copies), and editing one compiles, passes, and
commits nothing. Before reading a common filename, confirm with `git rev-parse --show-toplevel`.

## 5. Runtime budget: co-tenant with the koji web server

This box (Milk-V Titan, 8 cores, 62G) also serves a production koji web server. The session runs under
`jcode.slice` with `CPUQuota=680%`, `MemoryMax=58G`, `nice=19`, `ionice -c 3`. So:

- Default to `-j 4`; drop to `-j 2` if a build is already running. Above ~40G used, serialise.
  Oversubscribing buys latency and swap, not throughput.
- Expect wall-clock times several times an x86 machine. Launch long builds and sweeps with
  `run_in_background` and report progress; do not conclude a job is dead because a phase is slow.
- Do not edit any systemd unit under `/etc/systemd/system/` (kojid, the slices, the web server) and never
  `sudo` to raise our own limits. Being constrained relative to the web server is the point.

## 6. Command traps

- Prefer `rg` over `grep`. **`rg -r PAT REPL` is the replace flag, not recursion** (recursion is the
  default): it rewrites the printed match text and gives a confidently wrong reading. Never combine flags
  that include `r`. Use `rg -n`, `rg -l`, `rg -q`, `rg -F` for literals, and treat exit status 1 as "no
  match", not failure.
- Do not invent a CLI flag then read the tool's help text as its output. When a command errors, what it
  prints describes the command, not the tree.

## 7. Board build flags live in `.cargo/config.toml`, not in your command

Every Milk-V Titan-specific setting is carried by two project-local files: the workspace
`.cargo/config.toml` and `rs-fibmalloc/.cargo/config.toml`. Both hold the same `rustflags` array
(clang as linker driver, `ld.wild` via `-B`/`-fuse-ld=wild`, the explicit
`+zba,+zbb,+zbc,+zbs,+zicbom,+zicboz,+zicbop,+zihintpause` list, `-C instrument-coverage`) plus
`CC`/`CXX` forced to clang, `RUST_TEST_THREADS=1`, and the same `LLVM_PROFILE_FILE`. Nothing on a command
line supplies these.

- **`RUSTFLAGS` on the environment replaces the array, it does not merge.** Setting it silently deletes the
  wild linker and the whole ISA list, so the build measures a generic-rv64 binary linked differently from
  every test. Add flags in the config file, and keep the two `rustflags` arrays and the two
  `LLVM_PROFILE_FILE` values byte-identical (check with `diff <(rg -A6 '^rustflags = \[' ...)`) when you
  change either.
- cargo walks **ancestors** and merges the config files it finds, so building from inside `rs-fibmalloc/`
  applies both copies and every board flag reaches `rustc` twice (measured on `-p fibmalloc-abi`: 3
  occurrences per crate from the workspace root, 6 from inside the submodule). The repeats are idempotent and
  produce no diagnostic. The submodule still needs its own copy so the library builds standalone, and that is
  the only reason there are two. `[profile.*]` is different: it is read from the workspace root only, so a
  profile block inside the submodule is ignored when the build is driven from the workspace.
- Toolchain policy stays project-local, never in `~/.cargo/config.toml`: a global linker entry would break
  a `--linker` override for every other project on this board.
