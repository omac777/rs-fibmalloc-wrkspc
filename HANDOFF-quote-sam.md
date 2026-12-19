# Handoff: quote screen port, state at pause (2026-12-18)

Written by Sam (Jcode) to survive a model switch. Supersedes nothing; `HANDOFF-sam.md` (2026-12-17) still holds the
workspace layout, remotes, and the arena defects. This file covers only the quote screen and the citation-gate
retirement. Root level on purpose: the audit scans `rs-fibmalloc/{docs-sam,fibmalloc-core/src,probes-sam,scripts}`
and `fibmalloc-sam-tools/src`, so a root note may carry exact line references without being a screened citation.
Every number below was measured this session, none is from memory.

## Where things are committed

- Outer workspace HEAD `c186bc6` "Port the quote screen: src/quote.rs, fib-quote-sam, and its gate suite".
  Carries `Cargo.lock`, `fibmalloc-sam-tools/{Cargo.toml,src/lib.rs,src/runner.rs,src/quote.rs,
  src/bin/fib-quote-sam.rs,tests/quote_gate_sam.rs}` and the `rs-fibmalloc` gitlink.
  Sizes: `quote.rs` 1384 lines, `fib-quote-sam.rs` 141, `quote_gate_sam.rs` 1624.
- Library submodule HEAD `c289df5` "Docs: record the quote screen as ported, and what made parity hard"
  in `rs-fibmalloc/docs-sam/fibmalloc-harness-port-sam.md` (2.2, 2.2.1, 2.2.2, 5.2, 5.2.1 and the checker table).
- Both trees clean for this work. Thirteen files stay modified and unstaged from the broader port
  (`bare.rs`, `citation.rs`, `disasm.rs`, `mutate.rs`, `mutate_rounds.rs`, `topology.rs`,
  `bin/fib-citation-sam.rs`, and five `tests/*_gate_sam.rs`). Not quote work; do not sweep into a quote commit.
  `repo.rs` was restored to HEAD exactly and `runner.rs` reduced to one line of content
  (`pub fn newline_count` becomes crate-visible) because `cd08e83` records that this crate is hand-wrapped, not
  rustfmt-clean. Do not run package-wide `cargo fmt -p fibmalloc-sam-tools`.

## Verified state at pause

- `cargo test -p fibmalloc-sam-tools --release`: 228 passed, 2 ignored, 0 failed.
  Quote suite alone: 40 passed, 1 ignored (the ignored one is the whole-tree live survey below).
- `cargo clippy -p fibmalloc-sam-tools --all-targets -- -D warnings`: clean.
- `rustfmt --check`: clean for the three new files only.
- `full_tree_live_parity_sam` (run with `--ignored`) passed in 277 s against the live shell: plain stdout, merged
  `SHOW=1` log as `run-gates-sam.sh:289` captures it with `2>&1`, and the canonicalised upstream header are all
  byte-identical. Port 0.57 s vs shell 4 m 11 s, about 415x.
- Live corpus counters at recapture: plain stdout 615 lines, merged SHOW 2423 lines,
  `check-citations: 3374 citations; out_of_range=0 unvendored=382 absent=128 quote_spans=445 quote_mismatch=104`.
  `quote_spans=445` and `quote_mismatch=104` are properties of the screen and are pinned; the first three are prose
  inventory and are floored, because docs-sam is in the screened corpus and moves whenever prose is written.
- Baselines installed and current for that tree: `target/.harness-baseline-sam/quote-full-sam.txt` (50153 B),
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
"SKIPPED, NO citation was checked" (`run-gates-sam.sh:301-305`) and clears it to 0, so a genuine failure was being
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

## Selftest parity (measured, unchanged)

`run-gates-sam.sh:263` runs `SELFTEST=1 scripts/check-citations-sam.sh`, which self-invokes the same script over
`scripts/quote-selftest-sam.md` and then makes six assertions on that run (`:126-144`). All of it reproduces on the
CLI, measured this session:

- `bash scripts/check-citations-sam.sh scripts/quote-selftest-sam.md` and
  `target/release/fib-quote-sam --full scripts/quote-selftest-sam.md` both give
  `check-citations: 8 citations; out_of_range=0 unvendored=0 absent=0 quote_spans=6 quote_mismatch=3`, both rc 0.
- The five name assertions match one for one between shell output and CLI `--full` output:
  `__fib_totally_made_up` 1/1, `__fib_class_demand` 0/0, `__fib_radix` 0/0,
  `MADV_POPULATE_WRITE` 1/1, `ABC_DOCTOR` 0/0.
- stdout and stderr are byte-identical when kept in separate streams, which is the property the merged
  `2>&1` capture in the runner depends on.
- So a wired selftest can be `fib-quote-sam --full scripts/quote-selftest-sam.md` with the same greps, or better,
  the assertions already in `fixture_parity_sam` (`quote_gate_sam.rs:1030`) plus a `--selftest` flag on the CLI.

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
into exit 1 (`:418-421`).

The port adds `quote::is_vacuous` (`fib-quote-sam.rs:124-127`, rule at `quote.rs` `pub fn is_vacuous`): exit 2 when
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
**last** line of a merged log on the rc 2 path. That makes `run-gates-sam.sh:291-294` extract nothing: `tail -1`
returns the notice, both greps come back empty, and `${CITE_CHECKED:-0}` / `${CITE_MISMATCH:-0}` silently become 0.
The exit-1 paths are unaffected, because there the shell also writes its FAILED line last, so both tools leave the
same final line for the extraction.

The consequence for wiring is sharper than a cosmetic one. `run-gates-sam.sh:301-305` maps rc 2 to "upstream tree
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

## Retirement is wiring now, not proof

`check-citations-sam.sh` is still called at `run-gates-sam.sh:263` and `:289`. To retire it:

1. ~~Add the process-level CLI test above.~~ Done.
2. Give the CLI a `--selftest` that reproduces the six fixture assertions, or keep the greps in the runner. The
   assertions are already in `fixture_parity_sam`; a flag is the cheaper runner.
3. Rewrite `:261-276` and `:288-323` to exec `fib-quote-sam` **with `--full`** (bare prints only the summary, so the
   runner's `grep -E "^QUOTE_MISMATCH"` and the `show_placement` evidence would vanish) and keep the `rc == 2` skip
   branch and the `rc >= 128` signal branch. Build the binary first; the runner is the only caller, so a stale
   binary is a real risk.
4. Split the rc 2 branch by message before deleting anything: `upstream tree not found` is a genuine skip, while
   `no citation was parsed` / `no backticked span was compared` is a misconfigured corpus and should stay a failure
   or at least be reported as itself. Both are rc 2 today, and the current branch prints the `export UPSTREAM=`
   remedy for both, which sends a reader to fix a tree that is already there. A citation-free corpus also exits 2
   in the CLI and 0 in the shell, so this split is new behaviour the shell never needed.
5. Prove the wired runner's log against the current shell's, then delete the script and its `SHOW`/`FATAL_QUOTES`
   notes in `docs-sam/fibmalloc-harness-port-sam.md` section 2.2.
6. Do it in the runner lane. The runner itself is unported (gap G1); retiring the citation script inside an unported
   runner leaves the harness half shell anyway.

## Commands (from the workspace root)

```sh
cargo test -p fibmalloc-sam-tools --release                        # 234 pass, 2 ignore
cargo test -p fibmalloc-sam-tools --release --test quote_gate_sam  # 46 pass, 1 ignore
cargo test -p fibmalloc-sam-tools --release -- --ignored           # + whole-tree live parity, ~5 min
cd rs-fibmalloc && bash scripts/check-citations-sam.sh | tail -1   # the live oracle, ~4 min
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
  runner's `quotes -> N backticked identifier(s) ... (informational)` line at `run-gates-sam.sh:297-300` depends on
  rc 0 with `quote_mismatch=104`, so passing `--fatal` there would flip a green stage to a violation.
