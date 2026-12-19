# Handoff: rs-fibmalloc Phase 4 tooling workspace

Written by Sam (from Jcode + Qwen) on 2026-12-17, to resume after a reboot. Godfather: David Marceau.
This file is at the workspace root on purpose: the audit only scans `rs-fibmalloc/{docs-sam,fibmalloc-core/src,probes-sam,scripts}`
and `fibmalloc-sam-tools/src`, so a root-level note is free to carry exact line references without being a scanned
citation. The references below were checked against the tree, not written from memory.

## The goal

Keep `rs-fibmalloc/fibmalloc-core` a pure allocator whose only external dependency is `libc`, and put every Phase 4
gating tool in the sibling crate `fibmalloc-sam-tools`. An allocator that pulls a regex engine into a production
build is one nobody can ship, so this split is a dependency decision, not tidiness.

## Layout (current, committed)

```
rs-fibmalloc-wrkspc/            outer workspace git repo; drives both members
  Cargo.toml                    [workspace] members = fibmalloc-sam-tools + rs-fibmalloc/fibmalloc-core
  .cargo/config.toml            clang + wild, CC/CXX=clang (copied in deliberately; see gotcha 2)
  fibmalloc-sam-tools/          tools crate: engines (src), 5 gate tests (tests), fib-citation-sam bin
  rs-fibmalloc/                 the library, a git submodule AND a workspace member
```

`fibmalloc-core` and `fibmalloc-sam-tools` are both addressable from the workspace root with `-p`, because the
library is listed as a member even though it is also the root package of its own nested workspace.

## Verified state at handoff

- Gates (release, after `mitts build --release`): citation 19 pass / 0 fail / 1 ignored; bare 33; disasm 13;
  topology 12; mutate 82. All green.
- `mitts tree -p fibmalloc-core`: `libc v0.2.191` and nothing else. Invariant holds.
- `mitts clippy -p fibmalloc-sam-tools --all-targets --release --no-cache`: 19 units linted, 0 warnings.
- `mitts test -p fibmalloc-core --release`: 315 pass, 0 fail. (Was 314 / 1 with defect A open; A is now fixed.)
- `mitts test -p fibmalloc-core` (debug): 317 pass, 0 fail.
- Citation audit (`fib-citation-sam --json`): 65 files, 1795 clusters, 2533 coords, 630 findings,
  `hard=[]`, unresolved 0, out_of_range 0, read_errors 0.

## One open defect, deliberately unfixed

**A - arena release test (CLOSED).** `whole_refuses_a_rank_past_the_tables` failed in release, passed in debug.
Resolved in `rs-fibmalloc` at `d2b6736` / `9deb4c3`. Diagnosis: `discard_window` is not meant to clear `hot`, and
neither does upstream's; every production teardown evicts first (`purge` = `evict` + `discard_window`,
`reclaim_for` evicts whole before releasing runs, `release_run` clears `hot` on the identity test). The test helper
`drain_windows` called `discard_window` without the evict, so it unmapped pages that `hot.run` still named. Fix is
confined to the helper: each window now gets `evict(w, true, 0, 0)` before discard. Production untouched, no guard
weakened, no assertion changed. Full reasoning in `docs-sam/fibmalloc-tools-workspace-sam.md` section 7.

One correction to note for a future reader: commit `dcd7442` claimed this same dangling hot also explained an
"intermittent mpsc owner-handoff hang". No such hang was ever recorded, and that claim was retracted in `9deb4c3`.
Do not read defect B as related to the arena; it is not.

**B - rare bare-gate abort.** One `bare_gate_sam` run aborted requesting `1125899906842633` bytes = 2^50 + 9. No
code path in the tools can request that; ten parallel reruns and single-threaded reruns passed. A real nearby hazard
was fixed: the line-count test used a shared temp dir named identically across concurrent copies, now pid-scoped in
`bare_gate_sam.rs`. Root cause of the abort is unknown. If it recurs: rerun with `RUST_BACKTRACE=1` and stress
`BlobBatch` / file scanning, but current evidence does not point to an allocator bug.

## Commands (from the workspace root)

```sh
export CARGO_HOME=$JCODE_SCRATCH_DIR/cargo-home    # keeps ~/.cargo from churning
mitts build --release                              # artefact gates read the rlib, so build first
mitts test  -p fibmalloc-sam-tools --test citation_gate_sam --release
mitts test  -p fibmalloc-sam-tools --test bare_gate_sam --release
mitts test  -p fibmalloc-sam-tools --test disasm_gate_sam --release
mitts test  -p fibmalloc-sam-tools --test topology_gate_sam --release
mitts test  -p fibmalloc-sam-tools --test mutate_gate_sam --release
mitts clippy -p fibmalloc-sam-tools --all-targets --release --no-cache
mitts tree -p fibmalloc-core
mitts test -p fibmalloc-core --release
```

Use `mitts`, not raw `cargo`. `-p` from the workspace root reaches both members.

## Gotchas that will bite the next session

1. **Mitts caches lint units like compile units.** A clippy run can print zero warnings without running
   clippy-driver on anything. Judge a lint by the summary's *linted vs cached* count, not by exit status or the
   absence of a `warning:` line. `--no-cache` forces all units. `touch` does NOT invalidate: cache keys are content
   hashes, so a touch with unchanged bytes is a 100% cache hit. This bit me once in this very phase.
2. **Profiles read from the workspace root only.** The outer `Cargo.toml` repeats `[profile.release]
   debug = "line-tables-only"` and `[workspace.package]` on purpose. Drop them and the disasm and mutate gates
   quietly lose the ability to map an address to a source line - they degrade rather than fail. Same for the copied
   `.cargo/config.toml`.
3. **Repo resolution is strict.** `repo::root()` requires a dir containing BOTH `fibmalloc-core/src` AND `docs-sam`.
   That excludes the outer workspace root. Order: `FIBMALLOC_REPO` env, then `CARGO_MANIFEST_DIR/../rs-fibmalloc`,
   then walk up from cwd.
4. **Target dir is found from the running exe**, not the repo root: `CARGO_TARGET_DIR`, else `current_exe()` walking
   up out of `release/deps`, else repo-root `target`. Needed because after the split cargo writes to the outer
   `target/`, not `rs-fibmalloc/target/`.
5. **Gate tests are NOT scanned for citations; engine sources ARE.** `tests/*_gate_sam.rs` intentionally contain
   false coordinates (they prove the gate catches a broken citation), so they stay outside the corpus. `src/*.rs`
   engines are inside it. Do not weaken that split.
6. **Library `README.md` is cited by line number; keep those edits line-count neutral.** It is 515 lines, so it
   no longer stays below the upstream coordinates (`docs-sam/fibmalloc-arena-config-sam.md` cites `README.md:214`,
   `:219`, `:223`, `:229`, `:231` meaning *upstream's* README, which is 404 lines). Length no longer disambiguates
   those; each is pinned by an `(upstream)` marker plus an anchor taken from the upstream text itself. Never
   insert mid-file: that shifts line numbers and re-attributes a citation so the audit passes while checking
   the wrong thing. The markers do mean a coordinate resolves to `DriftTarget::OutsideRepo` rather than to our
   file, so a neutral edit is a precaution, not the mechanism - do not test that inference by skipping it.
7. **Gate test headers carry stale prose.** `disasm_gate_sam.rs` and `topology_gate_sam.rs` still say the engine is
   "pulled in by path rather than through the library." Post-split they `use fibmalloc_sam_tools::...`. Harmless
   (not scanned) but wrong; fix if you touch those files.

## Authorship / license (settled this session)

Created by Sam, an agent born from Jcode and Qwen, directed by David Marceau, the godfather and the only copyright
holder (an agent cannot own copyright, so holders stay human). Recorded in both `LICENSE.md` files, both
`[workspace.package] authors = ["David Marceau", "Sam (Jcode + Qwen)"]`, and both READMEs. Library LICENSE keeps the
upstream fibmalloc (David Lucius Severus) dual-copyright; the tools LICENSE does not, since tools read the library's
layout rather than reproducing upstream source.

Git identity in use: `David Marceau <uticdmarceau2007@yahoo.ca>` (global and per-repo; verify before new commits).
Library history already has two older commits authored as `gate-lane <gate@lance>` (d8c1e2c, 9ebf63a) that are
already pushed/public - do not rewrite pushed history to fix that.

## Remotes

- Library: `https://github.com/omac777/rs-fibmalloc` (public, existed). HEAD `798419b`, 31 commits ahead of
  `origin/master` as of this handoff; pushed with this change.
- Outer workspace: `https://github.com/omac777/rs-fibmalloc-wrkspc` (public). Was remote-less; created and pushed
  with this change. The submodule URL in `.gitmodules` still points at the library repo, which is correct.

## Committed state (final)

- Library HEAD `798419b` "docs: say where the gates went, and who wrote them".
- Outer HEAD `14bf2bd` "docs: give the workspace its own README, licence, and name", submodule pointer = `798419b`.
- Then `HANDOFF-sam.md` (this file) committed on top of `14bf2bd` in the outer repo.

Earlier this session, before the authorship work: pid-scoped bare temp dir (`00dc078`); 4 clippy fixes
(`e359973`, let-chain in `repo.rs::target_dir` plus two bare-gate nits); the record doc
`rs-fibmalloc/docs-sam/fibmalloc-tools-workspace-sam.md` (`be38170`, then gate-count/audit reconciliations `62f4563`,
`82911af`, `ae7ac61`) with walkdir timings (plain audit ~0.26s to ~0.11s; drift ~0.30s to ~0.15s) and both defects.
`fibmalloc-sam-tools` `repository` now points at the workspace repo, not the library's (verified via `cargo metadata`).

## Resume checklist

1. Read `rs-fibmalloc/docs-sam/fibmalloc-tools-workspace-sam.md` (the full record) then this file.
2. `git -C rs-fibmalloc log --oneline -1` and `git log --oneline -1` - confirm the pointer matches.
3. Re-run the command block above; expect the gate counts in "Verified state".
4. Only then touch the arena defect A, in the arena lane, not as a drive-by.
