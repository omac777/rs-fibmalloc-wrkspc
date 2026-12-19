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

## Measured since the commit: the selftest stage already works

`run-gates-sam.sh:263` runs `SELFTEST=1 scripts/check-citations-sam.sh`, which self-invokes the same script over
`scripts/quote-selftest-sam.md` and then makes six assertions on that run (`:126-144`). All of it reproduces on the
CLI, measured this session:

- `bash scripts/check-citations-sam.sh scripts/quote-selftest-sam.md` and
  `target/release/fib-quote-sam scripts/quote-selftest-sam.md` both give
  `check-citations: 8 citations; out_of_range=0 unvendored=0 absent=0 quote_spans=6 quote_mismatch=3`, both rc 0.
- The five name assertions match one for one between shell output and CLI `--full` output:
  `__fib_totally_made_up` 1/1, `__fib_class_demand` 0/0, `__fib_radix` 0/0,
  `MADV_POPULATE_WRITE` 1/1, `ABC_DOCTOR` 0/0.
- So a wired selftest can be `fib-quote-sam --full scripts/quote-selftest-sam.md` with the same greps, or better,
  the assertions already in `fixture_parity_sam` (`quote_gate_sam.rs:1030`) plus a `--selftest` flag on the CLI.

## Still unmeasured, and why the result on disk must be ignored

The whole-tree comparison of the two extractions the runner performs was **not** completed, and the attempt that
looked like it produced a result produced nothing usable. Two probes were launched at the same tree, writing the
same paths (`/tmp/sh-def.log`, `/tmp/cli-def.log`) under fixed names: the first was backgrounded after 120 s and kept
running, the second started while it still held the file open. Both truncate on open, so each overwrote the other
mid-pass. Observed symptoms of that interference, recorded so nobody reads a conclusion out of them: one probe's
`tail -1` of the shell log showed a verdict line rather than a summary (the file was caught before the summary was
written), and the other showed a verdict from a different document a minute later; `/tmp/cli-def.log` did not exist
when last checked, which is the shell pass still running, not the CLI failing. Neither background task was cancelled
with a clean result. Treat every file under `/tmp` from this session as scratch, and use the fresh paths below.

Rerun from `rs-fibmalloc` (about 5 min), one pass at a time:

```sh
cd rs-fibmalloc
S=../target/release/fib-quote-sam
D=$(mktemp -d /tmp/cite-parity.$(date +%s).XXXXXX); echo "logs in $D"
bash scripts/check-citations-sam.sh >"$D/sh-def.log" 2>&1; echo "shell rc=$?"
$S >"$D/cli-def.log" 2>&1; echo "cli rc=$?"
tail -1 "$D/sh-def.log" | grep -oE '[0-9]+ citations' | grep -oE '[0-9]+'
tail -1 "$D/cli-def.log" | grep -oE '[0-9]+ citations' | grep -oE '[0-9]+'
tail -1 "$D/sh-def.log" | grep -oE 'quote_mismatch=[0-9]+' | grep -oE '[0-9]+'
tail -1 "$D/cli-def.log" | grep -oE 'quote_mismatch=[0-9]+' | grep -oE '[0-9]+'
FATAL_QUOTES=1 bash scripts/check-citations-sam.sh >/dev/null 2>&1; echo "shell FATAL_QUOTES rc=$?"
$S --fatal >/dev/null 2>&1; echo "cli --fatal rc=$?"
```

Expected from the live-subset parity already passing: identical strings, so identical grep results, shell rc 0 and
`--fatal` rc 1 (104 mismatches, `out_of_range=0`). Confirm rather than assume; the prediction is inference from a
bounded four-document subset, not a whole-tree measurement, and it has not been checked end to end.

The fixture-level numbers in the section above are different in kind: those two runs are sub-second, were not
overlapping, and agreed with `fixture_parity_sam`, which has been passing since. Those are measured. These are not.

## Exit-code semantics differ deliberately, in one place

The shell returns 2 only for: upstream tree absent (`:105`), empty doc list (`:216-219`), missing selftest fixture
(`:115`), `mktemp` failure (`:222`). Otherwise `exit $((oor > 0))` (`:422`), with `FATAL_QUOTES=1` turning mismatches
into exit 1 (`:418-421`).

The port adds `quote::is_vacuous` (`fib-quote-sam.rs:124-127`, rule at `quote.rs` `pub fn is_vacuous`): exit 2 when
`citations == 0` or `spans == 0`, even on a non-empty doc list. That is stricter than the shell and was added because
this check has gone green while matching nothing three times (`check-citations-sam.sh:208-219` records it). The
consequence to handle before wiring: screening a document that legitimately contains no citation makes the CLI exit 2
where the shell exits 0. Harmless for the default corpus; it would break a per-file loop. The CLI also exits 2 on an
unknown option (`:78-82`), where the shell would treat the argument as a document. Both are intended divergence and
should be written down in 5.2.1 when wiring lands, not discovered later.

## The one real gap in coverage

No test spawns the binary: `CARGO_BIN_EXE` does not appear in `quote_gate_sam.rs`, and the only `Command::new` calls
are `sort` (the collation oracle, `:782`, `:893`) and `bash` (the live shell, `:1494`). Every assertion so far runs
the library. So these runner-facing properties are unverified at process level: exit status, the stdout/stderr split
(the header goes to stderr, the verdicts to stdout), the `skip (no such file)` line placement, and the `--full` /
`--show` / `--fatal` flag handling including the `2>&1` merge order. Add a CLI integration test before retiring the
script; that is what "prove equivalence" means for a gate the runner execs.

## Retirement is wiring now, not proof

`check-citations-sam.sh` is still called at `run-gates-sam.sh:263` and `:289`. To retire it:

1. Add the process-level CLI test above.
2. Give the CLI a `--selftest` that reproduces the six fixture assertions, or keep the greps in the runner.
3. Rewrite `:261-276` and `:288-323` to exec `fib-quote-sam` (built first; the runner is the only caller, so a
   stale binary is a real risk) and keep the `rc == 2` skip branch and the `rc >= 128` signal branch at `:306-318`.
4. Prove the wired runner's log against the current shell's, then delete the script and its `SHOW`/`FATAL_QUOTES`
   notes in `docs-sam/fibmalloc-harness-port-sam.md` section 2.2.
5. Do it in the runner lane. The runner itself is unported (gap G1); retiring the citation script inside an unported
   runner leaves the harness half shell anyway.

## Commands (from the workspace root)

```sh
cargo test -p fibmalloc-sam-tools --release                        # 228 pass, 2 ignore
cargo test -p fibmalloc-sam-tools --release --test quote_gate_sam  # 40 pass, 1 ignore
cargo test -p fibmalloc-sam-tools --release -- --ignored           # + whole-tree live parity, ~5 min
cd rs-fibmalloc && bash scripts/check-citations-sam.sh | tail -1   # the live oracle, ~4 min
```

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
