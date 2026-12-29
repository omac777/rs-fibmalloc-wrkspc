# Row 10 state, saved 2026-12-27 ~05:28 UTC

Snapshot at the point the owner said *stop there* and exited the session. Written
to the workspace and committed, not left in scratch.

## Repo state

- Workspace `rs-fibmalloc-wrkspc`, branch `master`, **clean and pushed**.
  - `36f89b2` File the first real row-10 sweep, and let it hold the row open
  - `d9f181a` Give row 10 its harness, and let it fail on what is measured
  - `72310bc` Say why the layout asserts stay out of the row 10 oracle
  - `2a10b0d` Write the row 10 round from the real source, and gate it at the engine
- Submodule `rs-fibmalloc` at `75d3546`, clean, no mutation markers in either
  edited file. Sweep lease `rs-fibmalloc/target/mutate-sweep-sam.lock` released.
- No background jobs running.

## The dashboard has NOT been touched, and must stay that way

- Workspace `README.md:35` — `|10|free from another thread|½|✗|✗|✗|**13**|`
- Library `rs-fibmalloc/README.md` row 10 — `| ½ | ✗ | ✗ | ✗ | **13** |`, D3 named.
- `API-SPEC-sam.md`: D3 still unruled (three independent markers asserted by the
  harness); D4 still `RESOLVED` / descoped.

The owner authorized **running the sweep** and then stopped further work. Closing
the row, editing either README, or touching D3/D4 is **not authorized**.

## What the first canonical sweep measured

Artifact: `fibmalloc-sam-tools/evidence-sam/mpsc-cross-thread-SUPERSEDED-20261227-051216.txt` (the previous canonical stem now carries the `SUPERSEDED-` label)

```
killed=2 survived=11 bad=0 skipped=0 restored=yes
equivalences asserted: 3
hangs_killed=1 timed_out=1 bound=126s derived from a baseline run of 1s
```

Wall time 902.73s. Witness scope `fibmalloc_core::mpsc+mpsc_test::`.
Identity: `fibmalloc-core/src/mpsc.rs`, `fibmalloc-core/tests/mpsc_test.rs`.

- **Killed:** `ctor tags not seeded with slot index` (12 of 14 tests fail,
  `code=CHANGED(6/280)`); `drain retries past the published tail`
  (`KILLED-HANG` at 126s, `code=none(run bound hit)`, as labelled).
- **Survived as labelled:** `stale tail reload made acquire`,
  `reserved counter read upgraded to acquire`,
  `backoff schedule is not doubling with a cap`.

## Row 10 does NOT close from this artifact

`mpsc_evidence_closes_row_10_sam` fails with 9 problems, and that is the honest
answer. Two open findings, neither yet acted on:

### 1. Eight unlabelled survivors (real coverage gaps)

Only `constructor accepts a one-slot ring` is inert (`code=IDENTICAL(1/280)`);
the rest change scoped bytes that nothing in the battery reads, so they cannot be
closed as equivalences:

| survivor | changed scoped symbols |
|---|---|
| full test boundary widened | 201/280 |
| payload published without a release store | 208/280 |
| slot handed back without a release store | 6/280 |
| cursor advanced by a non-aligning write | 211/280 |
| snapshot give-up threshold off by one | 203/280 |
| nonempty hint probes past the cursor | 198/280 |
| foreign push runs in the owner's thread | 249/280 |

Fix route: add tests to `fibmalloc-core/tests/mpsc_test.rs` (a **submodule**
change, needs its own commit), or register gaps, then re-sweep.

### 2. One row never graded, and the table mislabels it

`pop publishes its slot without the claim guard` hit the derived **126s** bound
and then the **504s** confirmation bound. Not a slow build: removing the `+ 1`
from `if cell.seq.load(Ordering::Acquire) != head + 1` (`mpsc.rs:324`) makes
`pop` never return `None`, so a drain loop livelocks. The round note in
`fibmalloc-sam-tools/src/mutate_rounds_mpsc.rs:216-226` claims it is "expected to
be caught by a single thread", which the measurement contradicts.

Fix route: add `hangs` to that mutant's labels (making it a `KILLED-HANG`
verdict, which the engine counts as a kill) or give the battery a bounded-drain
test. Then re-sweep; label the 2026-12-27 artifact `SUPERSEDED-` only if the
owner wants the new run to be canonical.

## Harness state (`fibmalloc-sam-tools/tests/mpsc_cross_thread.rs`)

Two gates were re-read rather than relaxed after evidence landed, exactly as
their own failure messages instructed:

- `canonical_evidence_name_scheme_sam` — no longer asserts
  `newest_report(..).is_none()`. Tests the canonical-vs-labelled discriminator
  against the 84 labelled reports actually on disk.
- `row10_dashboard_reads_open_until_closing_evidence_sam` (renamed from
  `..._until_canonical_evidence_exists_sam`) — keeps the full `**13**` line and
  D3/D4 checks, and now ends by running `closure_problems` on the real report and
  requiring it to stay **non-empty**, with floors on the gap count (>= 8) and the
  ungraded tally. The open state is now defended by a measurement, not by an
  absent file.

Verified on the committed tree: static tier 9 passed / 0 failed / 2 ignored;
`--lib` 45 passed; `dashboard_sam` 8 passed; `cargo fmt --check` clean; clippy
clean for this target.

## Command reference

```sh
cd /home/fedora/milkv-titan-f45-vibe-jcode/davidmarceau-projects-sam/rs-fibmalloc-wrkspc
# static tier
CARGO_BUILD_JOBS=2 nice -n 19 ionice -c 3 cargo test -p fibmalloc-sam-tools \
  --offline --test mpsc_cross_thread -- --test-threads=1
# closure read (needs evidence, already on disk)
FIBMALLOC_MUTATE_FULL=1 CARGO_BUILD_JOBS=2 nice -n 19 ionice -c 3 \
  cargo test -p fibmalloc-sam-tools --offline --test mpsc_cross_thread \
  -- --exact mpsc_evidence_closes_row_10_sam --ignored --test-threads=1
# re-sweep (~15 min, whole-tree lease) — NOTE `--ignored` is required, without it
# the #[ignore]d test silently reports "1 ignored" and measures nothing
FIBMALLOC_MUTATE_FULL=1 FIBMALLOC_MUTATE_ROUND=mpsc-cross-thread CARGO_NET_OFFLINE=true \
  CARGO_BUILD_JOBS=2 nice -n 19 ionice -c 3 cargo test -p fibmalloc-sam-tools \
  --offline --test mpsc_cross_thread -- --exact mpsc_cross_thread_canonical_sweep_sam \
  --ignored --nocapture --test-threads=1
```

## Session mistakes worth not repeating

- The first sweep launch omitted `--ignored`, so cargo reported `1 ignored` and
  `EXIT=0`: a clean status for a run that did nothing. Caught only by checking
  the log text, not the exit code.
- A commit message claimed removal of a README sentence that was already absent
  at `HEAD~1`; verified against the diff and amended before pushing.
- Earlier drafts asserted a third identity file and that `push_from_other_thread`
  was unsymbolised. Both falsified by measurement; truth is two identity files and
  52 keys all already under the `mpsc_test::` needle.

---

## Addendum, 2026-12-29: owner lifted the policy block

The owner read the list of blockers and replied: "you may correct my mistake and you may
continue to get checkmarks on my row 10 dashboard in both README.md files at the workspace
and project level." That authorizes what this snapshot said was not:

- ruling **D3** in `API-SPEC-sam.md` (the Send/Sync table and the cross-thread free path);
- editing both README dashboards for row 10;
- closing row 10 when the measured evidence supports it.

The snapshot above stays as the record of the state at 2026-12-27 ~05:28 UTC. Since then:
`RemoteFree<'a>`, the bounded inbox+overflow drain, `Arena::reclaim_remote`, the `Heap` route,
`Arena::teardown` draining, the three UC-12 test files and the arena U12 unit cells are in the
submodule working tree; the `mpsc-cross-thread` round has its witnesses and labels corrected
and is being re-swept; two wiring rounds (`remote-core`, `remote-facade`) are authored in
`fibmalloc-sam-tools/src/mutate_rounds_remote.rs` with the union harness
`fibmalloc-sam-tools/tests/mutate_remote_sam.rs`. The old 2026-12-27 report was retained as history under a `SUPERSEDED-` label once the new canonical
report was committed (`mpsc-cross-thread-SUPERSEDED-20261227-051216.txt`).

## Completion note, 2026-12-29

- Submodule commits: `a689af8` (cross-thread free wiring + UC-12 tests) and `75473bc`
  (keep `push_from_other_thread` on one line so the mutation scope anchor resolves).
- Clean committed reports at submodule `75473bc`:
  `mpsc-cross-thread-20261229-090825.txt` (killed=7 including KILLED-HANG, survived=7 labelled
  equivalences, bad=0, masked=0, restored=yes), `remote-core-20261229-090943.txt` (11/11
  KILLED-RUNTIME), `remote-facade-20261229-090943.txt` (1/1 KILLED-RUNTIME).
- Labelled history kept on disk: `mpsc-cross-thread-SUPERSEDED-20261227-051216.txt`,
  `mpsc-cross-thread-DIRTYSOURCE-20261229-085950.txt`, `mpsc-cross-thread-BADANCHOR-20261229-090333.txt`,
  `remote-core-STALEBEFORE-20261229-090338.txt`, `remote-facade-STALEBEFORE-20261229-090339.txt`,
  `remote-core-BADHEADER-20261229-090830.txt`, `remote-facade-BADHEADER-20261229-090830.txt`.
- Both dashboards read row 10 as 100% and the closed-row/dashboard/remote/mpsc gates pass.
