# Pause note: quote screen port, state at pause (2026-12-18)

Written by Sam (Jcode) to survive a model switch. Supersedes nothing; `2026-12-17_1759EST-workspace-tooling.md` (2026-12-17) still holds the
workspace layout, remotes, and the arena defects. This file covers only the quote screen and the citation-gate
retirement. Root level on purpose: the audit scans `rs-fibmalloc/{docs-sam,fibmalloc-core/src,probes-sam,scripts}`
and `fibmalloc-sam-tools/src`, so a root note may carry exact line references without being a screened citation.
Every number below was measured this session, none is from memory.

## Where things are committed

- Outer workspace: the commit adding this flag is a child of `3634e24` "Fix quote exit precedence, pin UPSTREAM,
  and test the CLI as a process", which carried
  `fibmalloc-sam-tools/{src/citation.rs,src/bare.rs,src/bin/fib-quote-sam.rs,tests/quote_gate_sam.rs}` and the
  handoff. Naming the parent rather than HEAD because a commit cannot record its own hash, and amending this
  document to add a line changes it.
- Library submodule: `4cfce34` wires the runner (`scripts/run-gates-sam.sh`, plus the first coordinate repairs in
  `README.md` and `docs-sam/fibmalloc-harness-port-sam.md`), and `9d27bba` finishes the coordinate repairs and
  records the retirement blocker. `c289df5` is the earlier docs commit covering
  `rs-fibmalloc/docs-sam/fibmalloc-harness-port-sam.md` (2.2, 2.2.1, 2.2.2, 5.2, 5.2.1 and the checker table).
- Current sizes: `quote.rs` 1384 lines, `fib-quote-sam.rs` 272, `quote_gate_sam.rs` 2223.
- Both trees are clean. The broader-port churn that an earlier revision of this handoff listed as unstaged
  (`bare.rs`, `citation.rs`, `disasm.rs`, `mutate.rs`, `mutate_rounds.rs`, `topology.rs`,
  `bin/fib-citation-sam.rs`, and five `tests/*_gate_sam.rs`) landed in `6dc4343` "Tools: commit the in-flight lane
  work carried into the quote session" and in `3634e24`, so keeping it here as a warning against sweeping it into
  a quote commit no longer describes the tree. The rule behind it still does: do not mix unrelated in-flight work
  into a parity commit.
  `repo.rs` was restored to HEAD exactly and `runner.rs` reduced to one line of content
  (`pub fn newline_count` becomes crate-visible) because `cd08e83` records that this crate is hand-wrapped, not
  rustfmt-clean. Do not run package-wide `cargo fmt -p fibmalloc-sam-tools`.

## Verified state at pause

- `cargo test -p fibmalloc-sam-tools --release`: 237 passed, 2 ignored, 0 failed, and zero `DRIFT` findings.
  Quote suite alone (`--test quote_gate_sam`): 49 passed, 1 ignored (the ignored one is the whole-tree live survey
  below). Measured after `--selftest`, the wired runner, and every coordinate repair.
- `cargo clippy -p fibmalloc-sam-tools --all-targets -- -D warnings`: clean.
- `rustfmt --check --edition 2024`: clean for `quote.rs`, `bin/fib-quote-sam.rs`, `tests/quote_gate_sam.rs`, and
  `tests/citation_gate_sam.rs`. The package as a whole is still hand-wrapped (see `cd08e83`), so no `cargo fmt -p`.
- `bash -n`: clean for `scripts/run-gates-sam.sh` and `scripts/locks-sam.sh`.
- `full_tree_live_parity_sam` (run with `--ignored`) passed in 277 s against the live shell: plain stdout, merged
  `SHOW=1` log as `run-gates-sam.sh:412` captures it with `2>&1`, and the canonicalised upstream header are all
  byte-identical. Port 0.57 s vs shell 4 m 11 s, about 415x. Re-checked this session for the plain stream only:
  the shell run's stdout is byte-identical to `fib-quote-sam --full` on the current tree (50452 B, 619 lines).
- Live corpus counters at recapture: plain stdout 619 lines, merged SHOW 2423 lines,
  `check-citations: 3382 citations; out_of_range=0 unvendored=382 absent=132 quote_spans=446 quote_mismatch=104`.
  Captured again 2026-12-19 after the rewiring prose landed in the port document; the shell and the port agree on
  every byte of it, which is the point of re-capturing rather than trusting the older file.
  `quote_mismatch=104` is pinned as an absolute because it counts the screen's verdicts. `quote_spans` is *not*
  pinned as an equality, and the correction came from measurement rather than argument: adding the rewiring prose
  to the port document moved the run from `445` to `446` spans with mismatches unchanged, because a span is any
  backticked run that resembles a symbol and prose is full of them. It is now a floor (`FULL_MIN_SPANS`), paired
  with `spans >= mismatch`, which catches a screen that stops extracting without failing on documentation work.
  `citations`, `unvendored` and `absent` stay floored as prose inventory.
- Baselines installed and current for that tree: `target/.harness-baseline-sam/quote-full-sam.txt` (50452 B,
  re-captured 2026-12-19 and verified byte-identical to `fib-quote-sam --full` on the same tree),
  `quote-show-sam.txt` (203669 B), `quote-fixture-sam.txt` (650 B). Captured from `rs-fibmalloc` after the doc commit.

## Whole-tree parity is now measured, and the gap below is closed

The rerun happened, on fresh non-colliding paths under `$JCODE_SCRATCH_DIR`, one pass at a time. Shell and CLI were
pointed at the same tree in the same state (`3379 citations` after the doc commit, up from the 3374 recorded above;
the durable pins `quote_spans=445` and `quote_mismatch=104` did not move, which is the point of pinning them).

- `bash scripts/check-citations-sam.sh >parity-shell-def.log 2>&1` -> rc 0, 50396 bytes.
- `fib-quote-sam >parity-cli-def.log 2>&1` -> rc 0, 198 bytes. Bare invocation is summary-only by design, so this
  comparison differs on purpose; it is the `--full` run that has to match, and it does.
- `fib-quote-sam --full >parity-cli-full.log 2>&1` -> rc 0, 50396 bytes, and `cmp` against the shell log reports
  **byte-identical**, including the `check-citations: upstream ...` header and every interleaved verdict line.
- The two extractions `run-gates-sam.sh` performs agree on both sides: `citations` 3379 vs 3379,
  `quote_mismatch` 104 vs 104.
- Timing again: CLI 0.57 s against shell 4 m 11 s.

Verification after both fixes, re-run at the end of the session: `cargo test -p fibmalloc-sam-tools --release` gives
234 passed, 2 ignored, 0 failed. The quote suite alone gives 46 passed, 1 ignored (the ignored test is still the
whole-tree live survey). `cargo clippy -p fibmalloc-sam-tools --all-targets -- -D warnings` is clean. `rustfmt
--check --edition 2024` is clean for all four touched files.

## Two real defects found by that measurement, both fixed

**Exit precedence.** The first version of `fib-quote-sam` tested `quote::is_vacuous` before it looked for
findings, so a run that found `out_of_range=1` *and* had no quote spans exited 2. The runner reads 2 as
"SKIPPED, NO citation was checked" (`run-gates-sam.sh:435-448`) and clears it to 0, so a genuine failure was being
reported to the caller as a harmless skip. This is the exact class of defect the vacuity check exists to prevent,
imported in the opposite direction. `main()` now emits findings first in the shell's order, with the shell's exact
wording on stderr (`check-citations: FAILED (N citation(s) point past the end of an existing file)`), returns 1 if
anything was found, and only then tests a clean run for vacuity. Verified against the shell on a scratch fixture
with `out_of_range=1` and zero spans: both exit 1, stdout identical, stderr identical; and with
`FATAL_QUOTES=1` / `--full --fatal` both exit 1 with an identical merged log.

**`UPSTREAM` fallback.** `check-citations-sam.sh:101` is `up=${UPSTREAM:-$(find_upstream ...)}`, so an explicitly
set `UPSTREAM` is honoured even when it names a directory that does not exist, and line 105 exits 2. The Rust
`find_upstream` instead treated an unresolvable `UPSTREAM` as unset and walked ancestors for
`fibmalloc-upstream-sam`, so a caller who pointed the screen at a specific tree could be handed a pass computed
against a different tree. Found by accident: a scratch fixture under `$JCODE_SCRATCH_DIR` still exited 0, because a
symlink left there by an earlier session satisfied the walk. Fixed in both copies (`citation.rs`, `bare.rs`) to
match the shell and `repo::root`'s convention for `FIBMALLOC_REPO`: an explicit non-empty value is authoritative,
empty or unset is what allows discovery.

## Selftest parity (measured)

The shell's selftest was `SELFTEST=1 scripts/check-citations-sam.sh`, which self-invoked the same script over
`scripts/quote-selftest-sam.md` and then made six assertions on that run (`check-citations-sam.sh:126-144`). The
runner called it at `run-gates-sam.sh:263` of commit `c289df5` before this port; it now calls
`fib-quote-sam --selftest` at `run-gates-sam.sh:368`.
All of it reproduces on the CLI, measured this session:

- `bash scripts/check-citations-sam.sh scripts/quote-selftest-sam.md` and
  `target/release/fib-quote-sam --full scripts/quote-selftest-sam.md` both give
  `check-citations: 8 citations; out_of_range=0 unvendored=0 absent=0 quote_spans=6 quote_mismatch=3`, both rc 0.
- The five name assertions match one for one between shell output and CLI `--full` output:
  `__fib_totally_made_up` 1/1, `__fib_class_demand` 0/0, `__fib_radix` 0/0,
  `MADV_POPULATE_WRITE` 1/1, `ABC_DOCTOR` 0/0.
- stdout and stderr are byte-identical when kept in separate streams, which is the property the merged
  `2>&1` capture in the runner depends on.
- So a wired selftest can be `fib-quote-sam --full scripts/quote-selftest-sam.md` with the same greps, or better,
  the assertions already in `fixture_parity_sam` (`quote_gate_sam.rs:1045`) plus a `--selftest` flag on the CLI.

## Why the earlier on-disk result had to be ignored, kept for the lesson

The first whole-tree attempt wrote `/tmp/sh-def.log` and `/tmp/cli-def.log` under fixed names. One probe was
backgrounded while still holding the file open and the second started against the same path; both truncate on open,
so each overwrote the other mid-pass, and the symptoms looked like checker bugs rather than a collision (a `tail -1`
that returned a verdict line instead of a summary, and a log file that appeared not to exist). The rerun used fresh
paths under `$JCODE_SCRATCH_DIR`, one pass at a time. A gate that captures to a fixed path is a gate that can be
poisoned by its own previous run; the new CLI tests all go through `scratch(tag)` for that reason.

## Exit-code semantics differ deliberately, in one place

The shell returns 2 only for: upstream tree absent (`:105`), empty doc list (`:216-219`), missing selftest fixture
(`:115`), `mktemp` failure (`:222`). Otherwise `exit $((oor > 0))` (`:422`), with `FATAL_QUOTES=1` turning mismatches
into exit 1 (`:418-421`). Coordinates below are as of pushed HEAD `b845412`. Note that the drift gate cannot keep
this file honest. Its scan set is `SCAN_DIRS` (`docs-sam`, `fibmalloc-core/src`, `probes-sam`, `scripts`) plus
`ROOT_SCAN_FILES` (`README.md`) under the `FIBMALLOC_REPO` root, plus the sibling tools crate's `src` directory, so
the handoff is not scanned at all, and `fibmalloc-sam-tools/tests` is not either. A coordinate written here points
at code that grows, and it goes stale silently; two of them had by the time this note was added. Re-derive rather
than trust: `grep -n "fn selftest" fib-quote-sam.rs`.

The port adds `quote::is_vacuous` (`fib-quote-sam.rs:267`, rule at `quote.rs:1259`): exit 2 when
`citations == 0` or `spans == 0`, even on a non-empty doc list. That is stricter than the shell and was added because
this check has gone green while matching nothing three times (`check-citations-sam.sh:208-219` records it). The
consequence to handle before wiring: screening a document that legitimately contains no citation makes the CLI exit 2
where the shell exits 0. Harmless for the default corpus; it would break a per-file loop. The CLI also exits 2 on an
unknown option, where the shell would treat the argument as a document. Both are intended divergence and should be
written down in 5.2.1 when wiring lands, not discovered later. Vacuity is now checked *after* findings, so it can
never mask a violation; only a run with nothing to report can be judged a skip.

Re-measured this session rather than recalled, on a scratch tree holding one prose line and no citation: the shell
exits 0 and prints `check-citations: 0 citations; out_of_range=0 unvendored=0 absent=0 quote_spans=0
quote_mismatch=0` on stdout with only the upstream header on stderr. The CLI's stdout is **byte-identical** to that
under `cmp`, and its stderr is the same header line plus `fib-quote-sam: no citation was parsed by the quote screen`.
The exit codes are 0 versus 2, and that is the whole difference in the text a grep can see.

Which stream a line goes to decides the merged log, because the runner captures with `2>&1`. Rust's stdout is
line-buffered and stderr unbuffered, and the summary is printed before the vacuity notice, so the notice is the
**last** line of a merged log on the rc 2 path. That makes `run-gates-sam.sh:415-418` extract nothing: `tail -1`
returns the notice, both greps come back empty, and `${CITE_CHECKED:-0}` / `${CITE_MISMATCH:-0}` silently become 0.
The exit-1 paths are unaffected, because there the shell also writes its FAILED line last, so both tools leave the
same final line for the extraction.

The consequence for wiring is sharper than a cosmetic one. `run-gates-sam.sh:435-448` maps rc 2 to "upstream tree
absent", prints the `export UPSTREAM=...` remedy, and sets `CITE_RC=0`. A vacuous corpus therefore arrives as a
cleared skip carrying the wrong diagnosis, which is the exact outcome `is_vacuous` was written to prevent: the
screen refuses to call nothing a pass, and the runner then calls the refusal a skip. Wiring has to tell the two
rc 2 reasons apart, by grepping the message, rather than clearing both. Do it before the script is deleted, or the
retirement loses the guard it was meant to inherit.

## Coverage gap is closed: the binary is now tested as a process

`CARGO_BIN_EXE_fib-quote-sam` is used by `quote_bin()`, and six gates spawn the real process through
`run_capture()` (bounded, captures stdout and stderr separately). They were written against the library's claims,
and three of them failed the first time, so what is recorded below is what the code now asserts, not what was
first assumed:

- `cli_default_corpus_exit_and_greps_match_the_shell_sam` - the whole corpus at process level: rc 0, the two
  durable pins (`spans=445`, `mismatch=104`), a citation **floor** of 3300 rather than the literal 3379 (that
  number moves with prose, which is why the measured value belongs here and not in a gate), and the runner's two
  `grep -oE` pipelines reproduced literally so a wording change that keeps the fields but breaks the extraction
  fails. Also asserts stderr is exactly the canonicalised upstream header, and that the header is on no other
  stream.
- `cli_out_of_range_exits_1_with_the_shell_failure_line_sam` - the regression above: rc 1, not 2. stdout is pinned
  to the shell's `OUT_OF_RANGE` verdict plus summary, stderr to the header plus the shell's FAILED line. Takes
  `--full` and an explicit `UPSTREAM`; the scratch needs one, because the screen will not run without it.
- `cli_fatal_flag_exits_1_with_the_shell_failure_line_sam` - `--fatal` is the port of `FATAL_QUOTES=1`, over the
  real fixture; plain rc 0 with no FAILED line, `--fatal` rc 1, and stdout identical between the two.
- `cli_show_rows_interleave_and_strip_back_to_full_sam` - `--show` rows form **blocks** under their citation:
  exactly one block per reported mismatch (asserted as `blocks == FIXTURE_MISMATCHES`), each row following either
  a `QUOTE_MISMATCH` or another row. Every row sitting immediately after a verdict line is false, and asserting it
  is what failed this gate first. Stripping indented rows reproduces `--full` byte for byte, `--full` alone
  produces no rows, and a bare invocation prints exactly one summary line.
- `cli_usage_and_skip_are_exit_2_and_never_a_pass_sam` - `--help` rc 0, unknown option rc 2, no upstream rc 2 with
  the shell's message and no parsable summary line, and `FIBMALLOC_REPO` winning over discovery from an unrelated
  cwd - including that verdicts still render repo-relatively, so an absolute document path cannot leak a
  machine-specific prefix into the log.
- `cli_citation_free_doc_is_a_skip_where_the_shell_passes_sam` - the intentional divergence, pinned rather than
  merely noted: rc 2 with `no citation was parsed by the quote screen` on stderr, after the zero-count summary
  still goes to stdout. A control document with one in-range citation and one comparable span must not exit 2, or
  the first assertion would be indistinguishable from a binary that always skips; it exits 0 carrying
  `quote_spans=1 quote_mismatch=1`, which also pins that a mismatch is informational without `--fatal`.

## Retirement: wiring done, script deleted

The runner no longer calls `check-citations-sam.sh` anywhere. It builds the port in a `quote-build` stage
(`run-gates-sam.sh:301`), runs `fib-quote-sam --selftest` at `:368` and `fib-quote-sam --full` at `:412`, and
pins `FIBMALLOC_REPO=$PROJECT_DIR` on both so the library cannot resolve a different checkout. Steps 1 to 4 below
are therefore finished:

1. ~~Add the process-level CLI test above.~~ Done, six gates in `fibmalloc-sam-tools/tests/quote_gate_sam.rs`.
2. ~~Give the CLI a `--selftest`.~~ Done. It screens `scripts/quote-selftest-sam.md`, asserts
   `quote_spans=6 quote_mismatch=3`, asserts both planted fabrications are reported (`__fib_totally_made_up`,
   `MADV_POPULATE_WRITE`) and the three tolerated symbols are not (`__fib_class_demand`, `__fib_radix`,
   `ABC_DOCTOR`), exits 2 on a missing fixture and 1 on a moved assertion. Proven byte-identical to
   `SELFTEST=1 scripts/check-citations-sam.sh` on the real merged `2>&1` log by
   `cli_selftest_matches_the_shell_selftest_byte_for_byte_sam`, with a negative control
   (`cli_selftest_fails_when_the_fixture_cannot_match_sam`) that plants an upstream whose verdicts move and
   requires rc 1, so the gate cannot pass by detecting nothing.
3. ~~Rewrite the two stages to exec the binary with `--full`.~~ Done, with the `rc == 2` and `rc >= 128` branches
   kept (`:435`, `:459`) and a `CITE_RAN` flag added at `:401` so a build failure is `NOT RUN` rather than a skip.
   The build is required because the runner is the only caller and a stale binary is a real risk.
4. ~~Split the rc 2 branch by message.~~ Done via `cite_skip_reason` (`:348`): `upstream tree not found` clears to
   a skip, anything else is reported as `citations -> VACUOUS` and keeps failing.

What *is* done now is deleting the script. The reason recorded here previously, that
`check-bare-citations-sam.sh:69` extracted `cite_re` from the citation script so the two screeners could not
disagree, was only half right and is now fixed. The extraction existed and did gate the bare stage's exit status,
but nothing ever expanded `CITE_RE` after the guard, so it asserted the other file's existence rather than sharing
a grammar with it. A/B on the live corpus: corrupting `cite_re` left the bare run byte-identical at 45 files and
6279 citations, and the same test on the unused `tok_re` variable was also inert. Both are gone; the bare stage
keeps its own awk patterns at `:176`/`:201` and no longer skips when the citation script is absent.

The three couplings that had to be cleared before `check-citations-sam.sh` could go, and how each went:
`live_shell_subset_parity_sam` (a default, non-ignored gate in `fibmalloc-sam-tools/tests/quote_gate_sam.rs`, now
retired) asserted the script exists and is *not* ignored, so it ran in the default `cargo test`; it retired in the
same commit as the script, together with the other
live-oracle gates (`full_tree_live_parity_sam`, the byte-comparison selftest gate), not softened into a skip. The
remaining coverage is transitive (captured logs, fixtures, port selftest). `mutate-head-sam` and `mutate-verify-sam`
each still exec the shell checker from their own unwired runner revisions, but they are separate trees pinned to
their own revisions, so master's deletion does not strand them; they take the same rewiring when they merge. And
the bare sweep scans `scripts`, so deleting the file legitimately drops a few citations and one file from its own
reported total; the captured baseline and pinned counters are re-measured after the deletion for exactly that.

5. Prove the wired runner's log against the current shell's. Done for the stage region: extracted from the
   committed file by line range and run across six tree shapes (green, explicit bad `UPSTREAM`, lane worktree
   with no tooling crate, lane with `FIB_TOOLS` pointing at the workspace crate, `FIB_TOOLS` naming a directory
   with no `Cargo.toml`, and a crate that does not compile). Green gives `3382 citations` with
   `quote_mismatch=104` and rc 0; a bad upstream and a missing crate are cleared skips that say which; a crate
   that fails to build leaves rc 1 and reports `NOT RUN`, never a skip. Harness kept at
   `$JCODE_SCRATCH_DIR/stage-harness-sam.sh` (scratch, so regenerate rather than trust it later).
   Deleting the script and retiring the `SHOW`/`FATAL_QUOTES` live-oracle notes in
   `docs-sam/fibmalloc-harness-port-sam.md` 2.2/5.2.1 cleared the last coupling, the bare-stage one above.
6. Do it in the runner lane. The runner itself is unported (gap G1), but the citation screen no longer depends on
   it: both screens run in `fib-quote-sam`, so the shell script is dead weight, not a live oracle. Keeping a checker
   whose dependents already point at the port is the half-shell state the retirement removes.

## Commands (from the workspace root)

```sh
cargo test -p fibmalloc-sam-tools --release                        # 235 pass, 1 ignore (the citation drift count)
cargo test -p fibmalloc-sam-tools --release --test quote_gate_sam  # 47 pass, 0 ignore (no live-shell gate remains)
cargo test -p fibmalloc-sam-tools --release -- --ignored           # only the citation drift count, no live parity
cd rs-fibmalloc && ../target/release/fib-quote-sam --full | tail -1 # the port, ~0.6 s (was the ~4 min live shell)
rustfmt --check --edition 2024 <files>                             # edition 2024, not 2021
```

`rustfmt --edition 2021` fails to parse `citation.rs` and `bare.rs` because they use let-chains, and reports zero
diffs for the wrong reason. The workspace pins edition 2024 (`Cargo.toml:20`).

## Gotchas learned this session, so they are not relearned

- `OUT_OF_RANGE` is followed by one space, `ABSENT` by seven: the script pads to twelve columns and the tag is
  already longer than it (`:1008` test). Any edit that reflows the summary loses it.
- `SHOW` rows interleave with their verdict, per citation, and the shell recomputes `lead` per token rather than from
  the whole span prefix. Getting this wrong reported a fabrication against prose that merely named a macro (`2.2.1`).
- Ambient collation is load-bearing twice: `head -1` of sorted candidates picks the file a coordinate is checked
  against, and the sorted doc list fixes print order. ICU with `AlternateHandling::Shifted` matches live `sort -u` on
  all 378 multi-citation lines; byte order disagrees on 29 of them (`sort_unique_matches_live_sort_over_the_corpus_sam`
  re-measures this every run). One known glibc divergence is left unfixed and cannot occur in this corpus.
- A doc line that cites an example of the ordering rule, and nothing real, needs inline `citation-check:ignore`, the
  same as the shell would want. Editing this very handoff cannot trigger it: root is not scanned.
- A per-file loop over documents cannot use the CLI's exit code as the shell's, because a citation-free file is rc
  2 rather than rc 0. Screen the corpus in one invocation, as the runner does today, or treat 2 as 0 per file and
  lose the guard.
- `check-citations-sam.sh` ignores `FIBMALLOC_REPO`: line 78 sets `root` from `dirname $0/..`, so the script always
  screens the checkout it lives in. The Rust tools honour it. A comparison run that sets `FIBMALLOC_REPO` to a
  scratch tree gets a shell pass over the real tree and a CLI pass over the scratch one, and the numbers differ for
  a reason that has nothing to do with the port. This produced a false `absent=1` versus `absent=0` divergence in a
  probe this session before it was caught; pin the document and the root explicitly instead.
- `fib-quote-sam` never fails a run on mismatches unless `--fatal` is given, matching the shell's default. The
  runner's `quotes -> N backticked identifier(s) ... (informational)` line at `run-gates-sam.sh:421-424` depends on
  rc 0 with `quote_mismatch=104`, so passing `--fatal` there would flip a green stage to a violation.
- Run the binary from the repository root or with `FIBMALLOC_REPO` set, and never discard stderr when comparing it
  to a baseline. Discovery walks up from the crate directory, so a run from the workspace root exits 2 having
  printed nothing to stdout at all. Diffing that empty stdout against `quote-full-sam.txt` looks like a wholesale
  baseline change (all 619 lines reported removed) and was read that way here before the rc and the error line were
  checked; the baseline was in fact current. A parity comparison that drops stderr cannot tell "differed" from
  "did not run", which is the same conflation the vacuity work exists to remove.
- Amending the commit that documents a line range destroys the drift gate's ability to notice. The gate compares
  the working tree against `HEAD`, and an amend makes `HEAD` equal the worktree, so coordinates that moved by the
  13 lines this change added now match themselves and report clean. Those repairs have to be verified by content
  (`sed -n 'Np'` against what the citing sentence claims) rather than by re-running the gate. This is why
  `locks-sam.sh:400`'s `run-gates-sam.sh:421` was still false at `c289df5` and only found by grepping the tree for
  every `run-gates-sam.sh:N` claim: it pointed at `fi` in that commit too.
- `run-gates-sam.sh --stage citation` reports `GATES: FAILED` at `0fa47c9` with `doc=1 footprint=1`, and both are
  pre-existing, not caused by any prose edit. Verified against a clean tree. `doc=1` is nine intra-doc warnings,
  all in `fibmalloc-core/src/arena.rs` (private-link warnings, lines span 442 to 5116); `cargo doc` reads only
  `.rs` and manifest sources, so a `.md`/`.sh` change cannot move it. `footprint=1` is the gate reading only the
  `cgu.0` codegen object while the four topology tables (`TOPOLOGY`, `LAYOUTS`, `RANKS`, `YIELDS`) now emit into
  `cgu.1` (checked `scripts/check-topology-footprint-sam.sh`); across all CGU objects each table is present exactly
  once at its expected byte size, so the single-copy invariant holds and only the gate's object selection is
  stale. Neither is in the citation port's scope; both are logged here so the next session does not re-derive them
  or attribute them to the script it is about to delete.

## Environment: the ramdisk is not what made this fast

Asked directly whether `/mnt/rust-ramdisk` was helping. Measured, same crate, same flags, one cold build each:

| `CARGO_TARGET_DIR` | filesystem | cold `cargo build --release --bin fib-quote-sam` |
| --- | --- | --- |
| `/mnt/rust-ramdisk/rdprobe-sam` | tmpfs | 66.0 s |
| `~/.jcode/scratch/rdtest-sam/nvmeprobe` | btrfs on NVMe | 63.8 s |

The ramdisk was marginally slower, inside noise. That is expected for this task rather than surprising: the 4 m 11 s
the shell checker took was process-spawn cost from `grep`/`awk` over 3.4k citations, and a single-crate cold build is
dominated by compilation rather than artifact I/O. The port's runtime does not depend on which target directory
built it either, measured three runs each from the library root: 0.56/0.57/0.57 s for the binary in
`/mnt/rust-ramdisk/target-fibmalloc-sam`, 0.57/0.56/0.64 s for the one in `rs-fibmalloc-wrkspc/target` on NVMe.
The ramdisk does earn its place inside `run-gates-sam.sh`, which exports `CARGO_TARGET_DIR` at `:35` and then runs
roughly two dozen stages over one tree, including the deliberately cold clippy pass at `:107`. Note also that my
own `cargo test -p fibmalloc-sam-tools` runs did not use it: the export lives in the runner, not in the shell, so
those builds went to `rs-fibmalloc-wrkspc/target` on NVMe. Only the wired-stage harness cases exercised the ramdisk
path, because they run the runner's own text.

---

**Timestamp convention note (appended 2026-12-21 01:23 EST).** Every `Z` time in the body above is UTC; the
file's own name is local Eastern. David reads these, so future cycle reports use local 24-hour time
throughout (`HHMMEST`). Nothing here was rewritten, because the body lines are cited by number elsewhere.

## Errata (2026-12-23)

Line 138 above gives `fib-quote-sam.rs:267` for the `is_vacuous` call and
`quote.rs:1259` for its rule. Both were re-checked against the committed tree on
2026-12-23 and both were already wrong before the fibquote-tag commit, so the
numbers are left as written rather than rewritten: this is a dated pause note, and
its header claims every figure was measured at that timestamp. The live positions
are the call at `fib-quote-sam.rs:347` and the rule at `quote.rs:2535-2543`.
