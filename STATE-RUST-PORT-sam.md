# State of the Rust design and implementation, as-is

Compiled 2026-12-21T04:54Z by `dromedary`, refreshed 04:56Z. **Read-only snapshot.** No design decision
in this file was made or changed here; each is attributed to the commit, doc section, or agent report it
came from. Nothing existing was modified to produce it. Two worker reports are folded in
verbatim-in-substance: `wolf` (concurrency review, DM at 04:52) and `horse` (unit map, final response
04:53).

> **Addendum 04:56Z, corrected 04:58Z** — after this snapshot was compiled, `wolf` edited `arena.rs` (+5/-5,
> his stated purpose: "Fix clippy doc_lazy_continuation and fmt drift in resize"). I confirmed the edit
> read-only: the rationale block at `arena.rs:7133`-`:7139` is `//` throughout with `#[allow]` at `:7141`
> and the signature at `:7142` (the `///`/`//` switch that triggered the lint), and `arena.rs:7174` now reads
> `if const { crate::config::REDZONE } {` on one line, which is the fmt fix — **not** `:7171`, which is the
> `:1197` comment line I first guessed at. The diff hunk is still `@@ -7017,0 +7018,204 @@`, so every line
> number and citation shift in this document remains valid (file grew 468,339 -> 468,348 bytes; `resize`
> still at `:7142`).
>
> **Neither lint is recorded as cleared**, because wolf has not reported a re-run and I have not run one: my
> instruction was to proceed with nothing else, and `arena.rs` is his lock. Rows 2-3 of section 2 are
> therefore marked *edit applied, re-run pending*.

---

## 1. Where the tree stands, mechanically

| item | value | how known |
|---|---|---|
| library HEAD | `dc34129` (U9 closeout, pushed) | `git rev-parse HEAD` |
| parent workspace HEAD | `9a7ec66` (pushed, gitlink verified) | `git rev-parse HEAD` |
| uncommitted work | `fibmalloc-core/src/arena.rs`, **+204 lines, insertions only** | `git status --short` = ` M`, `git diff --stat` |
| what that diff is | one new function, `Arena::resize` + its rustdoc, inserted at `@@ -7017,0 +7018,204 @@ impl Arena {` | `git diff -U0` |
| ledger at HEAD | **57 landed / 74 / 17 remaining** | `scripts/arena-ledger-sam.sh` |
| ledger with the diff | **58 landed / 74 / 16 remaining** | same script, run 04:44 |
| test count | ~~`arena_test.rs` 291 `#[test]`~~ **315 `#[test]` at `bcb6843` (`rg -c '#\[test\]' fibmalloc-core/src/arena_test.rs`; the file lives under `src/`, not `tests/`). Measured per commit: 314 at `cb859f2`, 315 at `7d5f6c3`, so row 5 added exactly the one `push_zeroed` witness. The 291 to 314 drift is older than this row and unattributed - I did not measure which work caused it, so I am not claiming it.** `arena.rs` has exactly **1** inline test (re-measured, still 1) | `grep -c`, `git show` |
| `arena.rs` surface | 75 `fn` definition lines, **72 distinct names** (overloads/helpers) | `grep -cE` (horse measured, I reproduced) |
| `arena.rs` size | 468,339 bytes, last written 23:30:41 by me; no agent has edited it since | `ls -la` |
| arena lock | held by `wolf` since 04:36:41 (`--adopt`), note "u10 concurrency review" | `locks-sam.sh list` |

`resize` currently sits at `arena.rs:7142` (signature), closing brace `:7221`. The doc block starts at
`:7019` (**corrected 05:12**; my earlier `:7046` was wrong and was goat's claim too — `:7046` is inside the
embedded C++ snippet, which runs `:7021`-`:7056`, not the start of the doc comment).

## 2. Verification state of the uncommitted code

**Update 05:04Z — wolf's review is complete and all three verdicts are ACCEPT.** His post-edit cold runs
(isolated `CARGO_TARGET_DIR`, shared target untouched, nightly 1.102.0 `fb83c26bd6`): check rc=0 in 6.04s,
fmt rc=0, clippy `--all-targets -- -D warnings` rc=0 in 7.81s. Pre-edit he measured fmt rc=1 and clippy
rc=101. I verified the tree state he reports, read-only: diff is still a single hunk
`@@ -7017,0 +7018,204 @@`, +204/-0, `#[allow]` at `arena.rs:7141`, rationale block `:7133`-`:7140` uniformly
`//`, `if const { crate::config::REDZONE } {` on one line at `:7174`.

> **Important qualifier, mine not his.** Those three rc=0 values were measured in *his* fresh target dir. I
> have **not** re-run anything, because the user ordered work stopped and `arena.rs` is his lock. So:
> clippy/fmt/check = *reported green by wolf at 05:03, independently unconfirmed by me*. The rows below
> marked "never done" remain never done.

| check | literal result | measured by |
|---|---|---|
| `scripts/run-gates-sam.sh` | **never run on this code** | me |
| tests for `resize` | **zero references to `resize` anywhere in the test file** (re-verified 05:05 against the correct path `fibmalloc-core/src/arena_test.rs`: `grep -cE 'fn .*resize'` = 0, plain `grep resize` = 0 hits) | me |
| mutation sweep | **never run** | me |
| asm evidence | `--emit=asm` release build: the string `resize: redzone rewrite` appears **0** times, while positive controls in the same file appear once each -> const-folding proven, not assumed | wolf 05:03 |

## 2b. The two things wolf's review changed in my earlier notes

1. **Section 2's "not green" heading is now stale for clippy and fmt.** Those two are green per his cold
   run. It stays true for tests, gates, and mutations: all three are still absent.
2. **My "clippy failure is a new one, caused by my allow-rationale comment" line is right about the cause
   and now also right about the fix.** The fix was hygiene-only and semantic-preserving: reindent `:7140`, apply
   rustfmt wrapping to `:7174`-`:7178`. Both are inside the +204 hunk, so **every line number and every
   citation shift in this document is unaffected**, which I confirmed against `git diff -U0`.

### Miri: a real stop, and I agree with the recommendation

Wolf's probe hits `fibmalloc-core/src/va.rs:115` — `let raw = libc::mmap(` with `libc::PROT_NONE` at
`:118` (I verified these exact lines in the canonical file, not a scratch copy). Miri does not support
`PROT_NONE` mappings, so any `resize` test boots through the real mapping and dies before reaching the
function. His recommendation is **do not add a miri stage to `scripts/run-gates-sam.sh`**, and `run-gates-sam.sh`
was left untouched. This is consistent with what I found independently: `arena_test.rs:6938`-`:6945`
already carries a lane note on the same limitation, and §7.1's framing of "no miri" as *the largest gap*
needs to be softened: the gap is real but it is **not cheaply closable**, because the blocker is Miri's own
`mmap` support rather than a missing test stage. The consequence that *is* actionable later: every
soundness argument in `arena.rs` remains hand-made prose, verifiable only by review plus asm inspection.

The clippy failure is a **new** one, not the one this session was tracking:

- The original failure was `clippy::not_unsafe_ptr_arg_deref`. The `#[allow]` at `arena.rs:7141`
  **does** suppress it.
- The remaining error is `clippy::doc_lazy_continuation` at `arena.rs:7140`, caused by the allow's own
  rationale comment: lines `:7133`-`:7139` used `//` and then `:7140` flipped to `///`, so rustdoc parsed
  that line as a continuation of deviation 7's list item at `:7131` and demanded indentation. wolf's 04:56
  edit makes the whole rationale block `//`, which is the right shape for a non-doc comment.
- Net effect, stated plainly: **the fix I wrote traded one clippy failure for another.** The earlier
  handoff line "fix written but not re-run" was true, and the re-run is red.
- wolf's planned remedy (his choice, not mine): fix `:7140`, apply the fmt drift, and convert `#[allow]`
  to `#[expect(...)]` per the `lint-expect-over-allow` rule, so a stale suppression cannot outlive the
  code that excused it.

## 3. The design as it stands (U10 `resize`), and the review verdicts on it

Seven deviations are written into the function's own rustdoc at `arena.rs:7068`-`:7131`. Verdicts below
are wolf's, from his 04:52 interim report; he has made **no edits to `arena.rs` yet** (confirmed by him,
consistent with the unchanged mtime).

### 3.1 Deviations as written

1. No default argument for `keep` (C++ has `keep = ~usize{}` at `arena.hpp:1185`). Justified by: the only
   upstream caller is `malloc.hpp:499`, which passes `preserve_bytes` explicitly, so the default is
   exercised by nothing in this tree.
2. `ArenaState::release` called directly instead of going through C++'s `pop(byte*)` wrapper
   (`arena.hpp:1192`); the returned `bool` is dropped, as upstream drops it (`:1095`, `:1215`).
3. `is_valid_block(p)` is not re-tested; `old != 0` is the validity gate.
4. The `if constexpr ( __default_redzone )` body (`arena.hpp:1196`-`:1208`, measured 04:58) is kept as a
   const-false guard with `unreachable!()`. `harden.hpp` (`:176`, `:204`) has no counterpart module in this
   crate.
5. The owner/gate scope **does not** cover the calls to `push`, unlike upstream, which holds it across
   `push`/`pop` for the whole body (`arena.hpp:1187`-`:1216`, measured 04:58).
6. `micron::min(keep, old, n)` becomes binary `.min().min()` (`arena.rs:7194`).
7. `[[unlikely]]` on the failed-grant branch (`:1212`) is dropped.

> **Resolved at 04:58Z** (read-only check of `arena.hpp:1184`-`:1217`): the two spans are **not** in
> conflict, they name different things, and both are exact. `arena.rs:7173`'s `:1196`-`:1208` is the
> `if constexpr ( __default_redzone )` block, which opens at `arena.hpp:1196` and closes at `:1208`.
> Deviation 4's prose at `arena.rs:7094`-`:7109` does not cite a range for that block at all; its `:1204`
> is `r->lengths.put(...)` and its `:176`/`:204` are `harden.hpp`. The other nearby numbers also check out:
> `arena.rs:7167` `:1195` = the shrink `if`, `:7171` `:1197` = `__fib_lookup`, `arena.rs:7110` `:1187` = the
> `__fib_gate::owner` declaration, `arena.rs:7099` `:1209` = `return p`. No citation change needed.

### 3.2 wolf's verdict (a) — safe `fn` + suppression: **ACCEPT, hygiene MODIFY** (done)

Load-bearing evidence, and note the method: he did not argue it, he **tested** it. Negative control on a
scratch copy with the `#[allow]` removed -> clippy rc=101 `not_unsafe_ptr_arg_deref`, so the suppression is
provably doing work rather than decorating dead code. The only deref is the copy at `arena.rs:7216`, gated
by `old != 0` from `size_of_alloc` (`arena.rs:6108`), which is itself the liveness proof; the redzone arm
const-folds away (proven by asm string count, §2).

Both load-bearing claims in deviation 3 checked out against source:

- `config_amd64.hpp:226`-`:232` defines `__default_redzone = MICRON_ABC_REDZONE` with
  `#define MICRON_ABC_REDZONE false` when absent, so `arena.hpp:1195`'s second conjunct is const-false and
  `__fib_lookup(p)->frozen` is never evaluated. The port pins the same value at `config.rs:140`, asserted
  at `config.rs:402`.
- `arena.rs:6155` is `is_valid_block -> present` and `:6146` is `present -> size_of_alloc(p) != 0`, so
  `old != 0` at `arena.rs:7157` **is** upstream's validity test rather than a weaker surrogate.
- The only read of caller memory is the copy at `arena.rs:7216`, and it is behind that test. Conclusion:
  `unsafe fn` would impose on callers a contract the body already enforces (rule: unsafe-sound-abstractions).

### 3.3 wolf's verdict (b) — dropped owner token: **ACCEPT for today's threading model**, boundary already recorded

Verified findings, plus **two corrections I made against source and one strengthening**:

- The explicit `drop(_access)` at `arena.rs:7186` is **load-bearing, not cosmetic**: the destructure
  `let Arena { state, gate } = self;` at `:7150` makes `Owner<'_>` borrow `*gate`, and `Owner` has a `Drop`
  impl, so without the explicit drop the borrow extends to end of scope.
- **Correction to his wording:** he reported "zero non-test `gate.borrow` callers" and cited
  `arena_test.rs` as `tests/arena_test.rs`. There is **no method named `borrow` on `Gate`** — I listed the
  whole public surface: `is_active` (`gate.rs:188`), `is_requested` (`:194`), `is_expedited` (`:204`),
  `borrowers_locked` (`:210`), `acquire` (`:215`), `try_acquire_exclusive` (`:224`),
  `exclusive_with_barrier_result` (`:237`). And the test file is `fibmalloc-core/src/arena_test.rs`, not
  `tests/`. **His conclusion survives both errors and is actually stronger**: `grep` for
  `try_acquire_exclusive`, `exclusive_with_barrier_result`, and `Exclusive<` outside `gate.rs` returns **0
  hits each**, so the exclusive/borrow side has no user anywhere in `fibmalloc-core/src` at all, test code
  included. His `arena_test.rs:10111` cite for `push_reenters_the_gate_it_narrowed` is correct.
- **Strengthened by a fact he did not use.** The reason a foreign thread can be inside the arena during
  `resize`'s unguarded window is not the gate API at all, it is the **deliberately gate-free const-query
  path**: `ArenaState::run_at_shared` (`arena.rs:4724`) takes `&Window` and no gate, and its own doc at
  `arena.rs:4706`-`:4710` says why — `__size_of_alloc` (`arena.hpp:1131`-`:1135`) "takes no gate" and
  `malloc.hpp:501` calls it on an address the calling thread "was never granted exclusive access to". So
  unlocked concurrent reads are a *design goal*, and `resize`'s window overlaps them by construction. That
  is a better framing for deviation 5 than "no borrow callers", and it is what to cite in the plan §4(iv)
  narrative.
- Stronger than convention, as he found: **`Arena` is neither `Send` nor `Sync`** — the compiler rejects
  `Send`, `Sync`, and `&Arena: Sync`; `NonNull<Window>` is the culprit (`arena.rs:729`, `arena.rs:6376`).
  His cite `runs.rs:604`-`:606` is exact, I quoted it: "No `unsafe impl Send`/`Sync` for these types, on
  purpose... a wrong `Sync` is exactly the kind of claim that cannot be taken back later."
- Trigger for it becoming a live concern, his words: the moment phase 4 adds `Send`/`Sync` impls or a
  non-test `Exclusive` user.

### 3.4 wolf's verdict (c) — `region.owner` ordering: **ACCEPT**

- What `resize` actually reads is the owner identity test inside `size_of_alloc`, at `arena.rs:6119`; the
  field is a plain `pub owner: Option<Owner>` (`region.rs:71`) and only `frozen` (`region.rs:83`) is atomic.
- It is ordered by the `Release` publish stores at `region.rs:263` / `:274` (flat table) and `:333` (radix
  entry) pairing the `Acquire` loads at `region.rs:363` (radix entry) and `:395` (flat table); `back`
  (`region.rs:420`) writes `owner` at `:475` strictly before publish in program order. `region.rs:24`-`:25`
  states the discipline verbatim: fields "are written once by [`back`] before the region reaches [`publish`],
  and the publish store is a Release, so an Acquire load that finds the pointer also sees every field."
  **Labels and the `back` line corrected 05:12** after goat's Q3 audit: my first version carried wolf's
  swapped flat/radix labels and a `region.rs:474` that is `*out = Region {`, not the `owner` store. The
  pairing conclusion never depended on the labels.
- The retire/reuse hazard is **already documented, not open**: `region.rs:31`-`:39` has a section literally
  titled "The hazard this module cannot remove", citing `fib_region.hpp:39`'s "WARNING: readers walk the
  directory without a lock so keep its pages mapped" (exact line verified) and noting the port *inherits*
  rather than solves it, "because the borrow checker cannot see through an address the kernel handed out."
  One deliberate divergence is recorded at `region.rs:26`-`:28`: `Region::frozen`, which `arena.hpp:1275`
  sets after publication, is a plain `bool` upstream and an `AtomicBool` here.
- wolf's two remaining checks from his 04:52 interim report (the unpublish/reuse window, and `Extent`'s
  live-byte pairings) did not survive into his final verdict; he closed the lane with all 6/6 tasks done. If
  his final file reopens them, this section needs revisiting.

### 3.5 One soundness question already closed

Whether the copy's source and destination can alias. They cannot: `p` is not released until
`arena.rs:7219`, which is after `push` returned, so `push` structurally cannot hand back `p`. The port's
own SAFETY comment states this at `arena.rs:7212`-`:7215`, and wolf reached the same conclusion
independently. I had earlier written a note claiming slot-reuse aliasing was possible; that note was
wrong and is retracted in `cycles-sam/2026-12-20_2334EST-u10-resize.md`.

### 3.6 Second opinion (`goat`, 05:06) and my adjudication of the two reviews

A `goat` I had stopped at 04:38 resumed, kept its `arena.rs` claim invisible to the board (wolf held it),
wrote a separate file rather than editing wolf's, and returned a review that **contradicts wolf on
presentation while agreeing on all three verdicts**. I re-measured every disputed line myself. Neither
review is clean.

**Confirmed against `goat`'s report — defects in `wolf`'s review file:**

- Three **dead addresses**. `arena.rs` is **7382 lines**; wolf's list of production `acquire` sites
  (`u10-review-sam.md:69`) includes `:7522`, `:7632`, `:7695`, and `sed -n` returns nothing for all three.
  The real `gate.acquire()` sites are exactly six: `:6458` (`boot`), `:6636` (`release_spare`), `:6765`
  (`push`), `:6962` (`pop`), `:7011` (`ts_pop`), `:7152` (`resize`). Every one is a `&mut self` method, so
  his *conclusion* holds and is strengthened; the citations are unusable.
- `arena.rs:5197` cited as the owner read is `return false;`; the comparison `region.owner !=
  self.owner_token()` is at **`:5196`**. Off by one.
- `region.rs:519` for `unback` is blank; the definition is **`:521`**. Off by two.
- The `:363`/`:395` labels are swapped. Measured: `:363` is `entry[...].load(Acquire)` (radix) and `:395`
  is `REGIONS[off >> SHEET_ALIGN_LOG2].load(Acquire)` (flat table). Pairing still holds.
- **My own §3.4 inherited wolf's labels**, so the mislabel was in this document too. Corrected above.

**Confirmed against `wolf` — defects in `goat`'s review, and one in mine:**

- goat writes that `push_reenters_the_gate_it_narrowed` starts at `arena_test.rs:10108`. It does not:
  `:10110` is `#[test]`, `:10111` is `fn push_reenters_the_gate_it_narrowed`. **wolf was exact.**
- goat puts `Region::frozen` at `region.rs:85`. It is **`:83`** (`pub frozen: AtomicBool`); `:85` is blank.
  **wolf was right.**
- goat's Q3 item 5 accuses my handoff of falsely claiming "no concurrent callers exist" as a test fact.
  Mis-attributed: my handoff `:119` says "the crate's own `mpsc_test`/`gate_test` are the only concurrent
  callers", and that is **true** — `fibmalloc-core/tests/gate_test.rs` and `mpsc_test.rs` both exist and
  both contain `thread::spawn`. Only `arena_test.rs` has zero, which is what I measured.
- goat quotes "the handoff's claim that §9.6 'should be satisfied by U9's tests'". That string exists in
  **no** document except goat's own file (grepped `docs-sam/`, `cycles-sam/2026-12-20_2334EST-u10-resize.md`, `cycles-sam/2026-12-17_1759EST-workspace-tooling.md`).
  The plan **already discloses it** at `fibmalloc-arena-plan-sam.md:755` ("U9 is landed, but §9.6's
  concurrent-read test was not built as written") and `cycles-sam/2026-12-17_1759EST-workspace-tooling.md:479` says the same. His *underlying*
  point is correct and matches my §5.2 item 6; the accusation of a false claim is itself unfounded.
- **My error, retracted.** At 05:05 I told wolf "the test file is `fibmalloc-core/src/arena_test.rs`, not
  `tests/`; `tests/` does not exist." The first half is right (`arena_test.rs` is in `src/`), the second is
  **false** — `fibmalloc-core/tests/` exists and holds `gate_test.rs` and `mpsc_test.rs`. I checked only
  for `arena_test.rs` and over-generalised from a failed `find`. Same failure mode I criticised in the
  phantom-`arena` claim: a weak single-target test promoted to a broad conclusion.

**Genuinely new and load-bearing, from goat, not in wolf's review or in mine:**

1. **Deviation 5's necessity was *tested*, not argued.** He deleted only `drop(_access);` from a scratch
   copy and got `E0499` twice, at `:7188` and `:7216`/`:7219`, each anchored on `let Arena { state, gate } =
   self;` at `:7151`, with rustc's note naming `gate::Owner`'s Drop. rc=101. That is the strongest evidence
   in either review, and it is the only one where the claim was falsified-if-removed.
2. **He refuted his own wider-window hypothesis.** He had guessed the drop exposed all of `push`; reading
   `push`'s own scope (`acquire` at `:6765`, `_access` ending at `:6905`) showed it does not. Deviation 5's
   stated window is accurate. Recorded because a reviewer killing his own point is the behaviour worth
   trusting.
3. **A real asymmetry at the tail, with a cheap fix.** The `n == 0` arm uses the state call
   (`state.release(p, 0, false, None)`, `:7164`) but the grow arm uses the `Arena::pop` **forwarder**
   (`self.pop(p, 0)`, `:7219`), which re-acquires a token. Deviation 2 (`:7077`-`:7080`) justifies the
   forwarder by the second token it costs, yet here that cost buys nothing. Changing `:7219` to
   `state.release(p, 0, false, None)` removes a gate acquisition and makes the two arms consistent.
   **Not applied**: it is a design change, the user gate forbids it, and it trades deviation 2's stated
   intent against deviation 5's, which is a narrative call I should not make silently.
4. **An unstated soundness link.** Can the region behind `p` be recycled between `size_of_alloc(p)`
   (`:7155`) and the copy (`:7216`)? `push` *can* reach `unback` (via `reserve_run -> reclaim_for /
   release_run -> discard_window`, `unback` at `:1470`, `:1776`, `:4437`, `:4464`, `:6044`), but not the
   region holding `p`, because `can_reclaim` returns false for any run with `r.used != 0` and a live slot
   (`:1963` verified) and `p` is outstanding until `:7219`. That invariant is what makes the copy safe and
   it is **only implied** by `:7212`-`:7214`. It belongs in deviation 3 as a numbered fact, since a later
   `can_reclaim` edit could break it silently.
5. **Three off-by-one drifts in my own code comments** (verified): `arena.rs:6902` -> should be `:6905`
   (`:6902` is `}`); `arena.rs:6693` -> should be `:6694` (`:6693` is the U12 deferral sentence);
   `runs.rs:210`-`:215` -> the note starts at `:208`. These are inside the +204 block and in deviation 4's
   prose. The quote gate exists for exactly this.

**Both reviewers converge, which settles the contested question:** `pub fn resize` + suppression is ACCEPT
(two independent verdicts, one with a negative control, one with an E0499 experiment), the dropped token is
ACCEPT for today (`Arena` `!Send`/`!Sync` is the barrier, and it is a type-system barrier not a convention),
and `region.owner` ordering is ACCEPT. goat's headline is **"land the port"**, with five pre-commit items.

**A process finding that matters more than any citation:** `swarm list` showed only `horse`, `koala`, `wolf`
and me, and `goat`/`lion` were *not* listed, yet `goat` wrote a review at 05:06 (33,829 bytes by 05:21, i.e.
the same file roughly 1.6x the size of wolf's 13,991) and `lion` claimed
`docs-sam/fibmalloc-unit-map-sam.md` at 04:59 asserting horse had "released 04:46:35 and was stopped". So
**stopping a member does not revoke its board claim or its filesystem access, and `swarm list` is not an
authoritative membership check.** Do not treat a stop as a fence. It reproduced a second time at 05:24: I ran
`swarm list` again and got `koala`, `wolf`, `dromedary` only, while `goat` had messaged 90 seconds earlier and
`lion` still held a live board claim; `swarm stop` then refused `goat`'s own session ID as "unknown". The
board, not the roster, is the reliable signal for file ownership.

### 3.7 goat's proposed fix, preserved out of scratch (05:24-05:26)

goat's strongest point is not a citation, it is a code gap wolf's review did not name: the grow path releases
through `self.pop(p, 0)` at `arena.rs:7219`, which *re-acquires* a token, so the copy at `:7216` runs with no
owner token held at all - the exact window deviation 5 was meant to bound, widened by one line. The `n == 0`
arm at `:7164` already calls `state.release(...)` directly, which is what deviation 2 cites as the reason the
outer scope can be dropped. goat built the re-acquire-plus-direct-release fix in scratch (`cargo check` rc=0
5.85s, `clippy --all-targets -D warnings` rc=0 7.60s) and did not apply it because the claim was wolf's.

I extracted his diff and copied it to **`rs-fibmalloc-wrkspc/u10-reacq-fix-sam.patch`** (16 lines, region
`:7213`-`:7222`), because scratch is disposable and an untracked review artefact should not live where a wipe
can reach it. I did **not** apply it: it is a design change under an active "change nothing" gate, it needs
`:7217`-`:7218` reworded in the same commit or deviations 2 and 5 read as contradicting each other, and it is
your call. It is recorded as a ruling item, not a default.

### 3.8 The citation gate cannot fail on drift - verified myself (05:22)

goat reports `arena.rs` carries 612 citations with `out_of_range=0` but **43 `quote_mismatch`**, three inside
the new block, and that the gate stays green anyway. I read `scripts/run-gates-sam.sh:511`-`:516` directly:
the pass/fail branch keys only on `CITE_RC`, and mismatches are printed as *"(informational)"* with the first
12 shown. So a citation that points at the wrong line can never redden the gate; only an unparseable or
absent screen can. That is the mechanism behind every off-by-one in this session, including my three, and it
means **"the citation gate is green" is not evidence that citations are correct.** It is also the strongest
argument for the tooling surface you asked about: making `quote_mismatch` nonzero a failure is a one-branch
change to `run-gates-sam.sh`, and it is the kind of gate that would have caught wolf's three out-of-range
addresses without any reviewer noticing them by hand.

### 3.9 wolf's open questions, and my answers as coordinator

His file has three, all in `docs-sam/u10-review-sam.md`:

1. *Fold his two reachability measurements into deviation 5's note (`arena.rs:7118`-`:7126`)?* **Yes in
   principle, no action yet.** He correctly declined to edit coordinator-owned narrative, and the user's gate
   forbids edits to existing files anyway. Prepared change on resume: cite `run_at_shared` (`arena.rs:4724`,
   doc `:4706`-`:4710`) as the *reason* unlocked concurrency exists, plus the 0-hit `Exclusive` grep, and
   drop the `gate.borrow` phrasing since no such method exists.
2. *`resize`'s window has no test; whose lane?* **Mine**, i.e. the §9.7 test task. Note his constraint that
   no such test can run under Miri (§2b), so it must be a native test. A borrow -> resize -> `p` still live
   shape needs the `Exclusive` API to have a caller, which it currently has none of, so this is a new
   consumer of a token type built for U11 — worth flagging rather than assuming it is free.
3. *`unreachable!` vs abort for the redzone arm.* **Accepted as-is.** His caveat is the one that matters and
   it is already gated: a release-profile `unreachable!` is UB-if-taken, so any future `REDZONE=true` flip
   must land with that arm's body, not without it. `config.rs:402` asserts `!REDZONE` and is the thing that
   makes that safe today.

## 4. Dependency state: what U10 needs, and what the port still owes

- **U10 `resize` needs neither U11 nor U12.** Measured from the body (`arena.rs:7142`-`:7221`): its only
  callees are `self.push`, `gate.acquire`, `state.size_of_alloc`, `state.release`, `self.pop`, plus one
  `unreachable!()`. `pop` forwards only to `release`. All are landed code. The two paths that could have
  pulled in unlanded code are const-guarded: `LAUNDER` false (`config.rs:269`, asserted `:459`) makes
  `push`'s launder arm a `debug_assert!(false)` at `arena.rs:6758`-`:6761`; `REDZONE` false (`config.rs:140`,
  asserted `:402`) kills `resize`'s redzone arm.
- **U10's scope is `resize` only.** Plan `fibmalloc-arena-plan-sam.md:742` says "Resize + evict" with
  range `1185-1256`; that row is stale. `evict` landed as U3b work in `13506cf` and sits at
  `arena.rs:2410`, and plan row `:172` already assigns `evict` to U3. Upstream `resize` spans
  `arena.hpp:1184`-`:1217`.
- **U11 is 1 of 3 names in, not 0.** `purge` is landed (`arena.rs:2721`, commit `40e844b`); `freeze` and
  `reset_page` are absent (measured 0). It needs `gate::Exclusive`, which has **no consumer anywhere in
  `fibmalloc-core/src` outside `gate.rs` itself** (measured 05:03: `grep` for `try_acquire_exclusive`,
  `exclusive_with_barrier_result`, and `Exclusive<` all return 0 hits outside that file), and whose only
  in-file users are its own constructors at `gate.rs:225` and `:238` plus `Drop` at `:449`.
- **U12 is 0 of 8 remote names**, all verified absent from `arena.rs`.
- **`Drop for Arena` exists as of U7 (`Arena::teardown`, called from the destructor); the same grep = 1** and
  `:6366` / `:6630` record it. Upstream `~__arena()` (`arena.hpp:866`) opens with `while ( __remote_drain() )`, so
  drain stays U12: teardown asserts `pending == 0`, and the ledger still counts `arena` as a name-level gap.
- Permanent skip: `reclaim_subtree` (`SUBTREE_RECLAIM = false`).

## 5. Documentation state, including errors found and how each was settled

### 5.1 Delivered but uncommitted

| file | lines | state | verification |
|---|---|---|---|
| `rs-fibmalloc/docs-sam/fibmalloc-unit-map-sam.md` | 324 | untracked, **not committed**, horse's claim released | all cited hashes resolve; I re-checked all 24 earlier, horse checked 39 with `--is-ancestor`; ledger figures match my own run |
| `rs-fibmalloc-wrkspc/cycles-sam/2026-12-20_2334EST-u10-resize.md` | ~227 | untracked, mine | contains 2 self-retractions (§5.3) |
| `rs-fibmalloc/docs-sam/u10-review-sam.md` | 214 | **exists as of 05:03** (13,991 bytes), untracked, not committed; wolf retains his `arena.rs` claim | tree state re-verified by me read-only at 05:04 (`git diff -U0` single hunk +204/-0; `#[allow]` at `:7141`; `:7174` one-line guard) |
| `rs-fibmalloc/docs-sam/u10-review-goat-sam.md` | ~310 | **appeared at 05:06, written by a `goat` I believed stopped** (21,281 bytes, untracked). Third opinion, independent, and it catches real defects in wolf's review and in my own code comments | adjudicated in §3.6; each disputed line re-measured by me |
| `rs-fibmalloc/docs-sam/fibmalloc-requirements-traceability-sam.md` | 233 | **written by `koala` at 05:14** (36,652 bytes), untracked, not committed; self-labelled `DRAFT, for review` | its own §7 `:175`-`:177` warns its `arena.rs` coordinates read a snapshot including uncommitted work and will move |

### 5.2 Existing docs that are false or stale, each independently verified by me

1. **Plan `:742`** — "Resize + evict", range `1185-1256`. Wrong name set, and the span is the union of
   `resize`+`evict`, another sign it predates the pull-forward.
2. **Lane doc §31 `:2756`-`:2757`** — "17 remaining, which is 13 queue-side plus `arena` and the remote
   batch" cannot add up (13+1+8=22). Measured split at HEAD is **9 non-remote + 8 remote = 17**.
3. **Plan §9.11 `:912`-`:919`** requires an end-of-`arena.rs` marker naming the four doctor ranges
   (`:1508`, `:1518`, `:1529`, `:1551`). `grep -cE '1508|1518|1529|1551' arena.rs` is **0**. The
   requirement and the tree disagree.
4. **`U1a` has zero documentary existence** across all docs and handoffs; it exists only as the title of
   commit `8c77c5d`. horse also notes that commit is dated 2026-12-16T13:26, *after* U3a (`9bdc11c`) and
   `release_run` (`df800b3`), so the label cannot mean an early unit.
5. **Three stale citations** caused by my own insertion, all pre-existing content above line 7017 that
   moved +204, verified by content match rather than arithmetic alone:
   - `README.md:163` `arena.rs:7036` → correct is `7240` (const-assertion prose)
   - `README.md:72` `arena.rs:7161` → correct is `7365` (the 4224-byte `MpscFreeQueue` layout assertion)
   - `docs-sam/fibmalloc-arena-lane-sam.md` one reference `arena.rs:7036` → `7240`
   Note for whoever fixes these: `fibmalloc-unit-map-sam.md` cites `arena.rs:7141`/`:7142` for `resize`
   itself. Those are **new-file** coordinates inside the insertion and must NOT be shifted — that is
   precisely the failure mode `fibmalloc-sam-tools/src/citation.rs:2526` warns about.
6. **Plan §9.6's concurrent-read test was never built as written.** §9.6 predicted two threads racing
   `total_usage()`/`is_valid_block()`/`present()`; `grep -c 'thread::spawn'` on the test file is **0**
   (re-verified 05:05 on the correct path `fibmalloc-core/src/arena_test.rs`). U9 shipped six
   single-threaded tests instead. This is disclosed in the plan at `:747` onward, so the doc is honest, but
   "U9 landed with §9.6 coverage" would be a false claim.

### 5.3 Claims this session made and then withdrew, kept here so they are not resurrected

- **"The ledger counts a phantom name `arena`."** False. Both horse and I believed it. I tested it: copied
  `arena-ledger-sam.sh`, added `860 861 863` to its `:54` skip list, re-ran, got **byte-identical** output
  (`74 / 58 / 16`, `arena` still in gaps). `~__arena()` at `arena.hpp:866` normalises to the same token
  and step 3 ends in `sort -u` (`:70`), so the destructor's contribution survives. horse reproduced the
  experiment independently and confirmed. **Denominator 74 is correct; no figure needs renumbering.** The
  weak test was `grep 'fn arena'` returning 0, which discriminates nothing since neither a ctor nor a dtor
  yields `fn arena`.
- **"`fresh` might alias `p`."** False, retracted 20 seconds after I wrote it (§3.5).
- Two smaller ones of mine, in the same handoff note: the destructor is `arena.hpp:866` not `:865`
  (`:865` is blank), and it is **not** "separately accounted as `~__arena` under U7" — it is unaccounted,
  which is what the gap entry means.

### 5.4 A git hazard for anyone citing unit landing commits

`b07d9d0` is a **same-title twin** of `42f14bf` ("wip(arena): U2 accounting, teardown, and
advance_window") and is **not an ancestor of HEAD** (verified: `git merge-base --is-ancestor b07d9d0 HEAD`
fails, `42f14bf` passes). There are 333 commits under `--all`. Anyone resolving "the U2 commit" from
`git log --all` can land on an unreachable commit.

## 6. Your two questions, answered as far as evidence goes

### 6.1 Where the original C++ discusses parallelism and concurrency

**Upstream has no design document.** `fibmalloc-upstream-sam/README.md` (404 lines) is the whole prose
corpus; there is no spec, PDF, or texinfo. So concurrency is a few README paragraphs plus the code:

| aspect | documented in prose? | code location |
|---|---|---|
| Per-worker arenas, owner inbox, cross-thread free via bitmap overflow | `README.md:26` (one bullet), `:208` (~1 paragraph) | `src/arena.hpp`, `src/mpsc_free.hpp` |
| Gate / owner-vs-borrow exclusion | **no prose at all** | `src/fib_gate.hpp:16` (`class __fib_gate`); declared `arena.hpp:859`; **15** `__gate` references in `arena.hpp`, of which **12** owner scopes (`:893`, `:904`, `:915`, `:938`, `:957`, `:1070`, `:1093`, `:1100`, `:1113`, `:1120`, `:1187`, `:1442`) plus `exclusive` at `:1261`, `:1299` (counted by me 05:18) |
| Threading availability / freestanding single-thread default | `README.md:184` (`MICRON_ABC_MT`) | `src/config_*.hpp` |
| Atomic ordering choices | **no prose** | ~12 `micron::atom::` sites in `arena.hpp` (our plan §5, `:506`, tabulates them) |
| Worker provisioning and pool sizing | `README.md:212`-`:225` | `arena.hpp`; `malloc.hpp` has **26** concurrency-keyword lines on a narrow pattern (my earlier "~4" was wrong, see the correction below) |
| Retirement — **and there is no epoch mechanism** | **no prose** | `fib_runs.hpp` **14** concurrency-keyword lines (re-measured 05:18; my earlier "~5" was wrong). `grep -rniE 'epoch' src/` returns **0** hits upstream, and `arena.hpp` has 15 `__gate` references with 0 `epoch`. Retirement there is quarantine plus the `retire` bitmap (`arena.hpp:21`, `:815`-`:818`). "epoch" is a *soak-test* filename term (`tests/rigor/abcmalloc_soak_mt_realloc.cpp:12`), not an upstream mechanism |
| Test coverage of concurrency | `README.md:389` — the soak target is explicitly **single-threaded** | `tests/` |
| ELF introspection descriptor (`FIBI` v2) | `README.md:208` | `src/inspect.hpp` |

Consequence, stated because it changes how you should read our own docs: **every concurrency requirement
in the Rust plan is derived from reading C++ code, not quoted from a specification.** Our §4 (RAII→tokens),
§5 (atomics) and the U12 design have no upstream prose authority behind them; their authority is line
numbers.

**Concurrency line counts, corrected 05:18 after koala's challenge.** The figures in the table above were
originally `arena.hpp` ~69, `fib_runs.hpp` ~5, `malloc.hpp` ~4. They were **keyword-pattern-dependent and two
of the three were wrong.** Re-measured by me against `fibmalloc-upstream-sam/src/`: a narrow term list gives
`arena.hpp` **46**, a broad one **139**; `fib_runs.hpp` **14**; `malloc.hpp` **26** on the narrow list — the
big miss, because owner-lookup dispatch sits on nearly every entry point (`malloc.hpp:47`, `:70`, `:91`,
`:111`, `:282`, `:343`, `:487`, `:561`, `:658`). The lesson is worth keeping: **a count without its grep
pattern is not a measurement.** The only pattern-independent numbers in that table are the 12
`micron::atom::` sites and the 15 `__gate` references. A third correction from koala, also verified by me:
**upstream has no epoch mechanism at all**, so "epoch/retirement" phrasing anywhere in our docs conflates a
soak-test filename with the actual `retire`-bitmap design.

### 6.2 Was there a requirements traceability matrix? (04:53 finding, superseded by §6.3)

**Answer as of 04:53, superseded at 05:14 — see §6.3.** I measured this and reported it to you as absent,
and that was correct when I said it. `koala` has since written a draft; this section's body is kept because it
documents the substrate that draft was built on.

**There was no RTM for fibmalloc in any form:**

- Requirement IDs (`REQ-nn`, `FR-nn`, `R-nn`) appear **0 times** across all 17 `docs-sam/*.md`. The only
  regex hits machine-wide were `BCP-47`, `ABC-11`, `AVX-512` — all unrelated.
- The only RTM artefacts on this machine belong to **a different project**:
  `rs-dma-workspace/RTM-schema-review.md` and `rs-dma-workspace/rs-dma-lib/tests/traceability.rs`. They
  must not be read as fibmalloc traceability.
- `rs-fibmalloc/README.md:609` **explicitly disclaims** the nearest candidate: "The Rust unit tests are
  **not** transcriptions of the C++ tests, and traceability claims..." And `:640` warns about a
  traceability hazard on the shared `README.md` filename between upstream and local.

What functions as traceability today is four **disconnected** layers, none with a sign-off column:

| layer | location | covers | cannot cover |
|---|---|---|---|
| Inventory | plan §2.1, `:102` (85 rows from `:106`) | `arena.hpp` line range → unit | requirements, behaviour |
| Unit order | plan §8, `:694`, rows `:731`-`:744` | unit → C++ lines → dependencies → "done when" | whether done-when was met |
| Test plan | plan §9.x, `:785`-`:919` | unit → intended test | tests never written (§5.2 item 6) |
| Ledger | `scripts/arena-ledger-sam.sh` | name-level landed/remaining | semantics; a name can be landed and wrong |
| Gates | `fibmalloc-sam-tools/src/citation.rs`, `quote.rs`; driven by `scripts/run-gates-sam.sh` | that a `file:line` points where prose says | any requirement→test chain |

Also verified: `scripts/run-gates-sam.sh` **never calls the ledger** (`grep -n 'arena-ledger\|fib-ledger'`
returns nothing) and no test asserts a count, so ledger numbers are prose-only evidence. That is exactly
why the phantom-name error in §5.3 was able to survive one round of review.

### 6.3 The draft RTM that now exists, and what it proves about the concurrency gap

**It exists as of 05:14.** `koala` wrote `docs-sam/fibmalloc-requirements-traceability-sam.md` (233 lines,
36,652 bytes, untracked, **not committed**), self-labelled `DRAFT, for review`. It uses `ARENA-nn` IDs, 27
rows, in four groups (gate/ownership/exclusion; cross-thread free path; ordering/atomics/provisioning;
profile switches), each row carrying requirement, MoSCoW priority, fit verdict, upstream source coordinate,
Rust design coordinate, config dependency, test name, status. The ID choice is deliberate: koala notes at
`:178`-`:180` that single-letter `A/B/C/D/F/R/T-nn` IDs already mean *C++ test files* in this tree.

Its own coverage summary (`:154`-`:166`) is the answer to your question expressed in numbers:

| metric | count |
|---|---|
| rows (arena lane only) | 27 |
| Must / Should / Could | 18 / 7 / 2 |
| rows carrying `MISSING` for an untested half | **12** |
| rows with **no two-thread test anywhere** | **10** |
| rows whose only coverage is another module's test or a const assert | 7 |
| rows naming an absent Rust symbol | 8 |
| **rows sign-off complete** | **0** |
| rows the user must rule on | 5 (ARENA-03, 04, 11, 15, 25) |

Two rows state the concurrency problem directly. **ARENA-01** ("each arena has exactly one owner thread at a
time; a borrowing thread excludes the owner") is *Must* priority and its test column reads **"MISSING at arena
level - no owner/exclusion test in `arena_test.rs`"**, with coverage only in `gate.rs` and
`tests/gate_test.rs` — the primitives are tested, the composition is not. **ARENA-03** ("a gate scope covers
the same region of work it covers upstream") is marked **"deviation, documented, unreviewed"**, which is the
same gap wolf and goat both worked around rather than closed.

Koala records six disagreements instead of resolving them (`:199`-`:233`). I verified the ones that bear on
my own document and they were **corrections to §6.1 as I first wrote it** — the epoch finding and the three
concurrency counts, both taken above. Its other claims worth your attention: the `README.md:208` "at most 64
items per drain" contradicts `drain_remote<2>` at `arena.hpp:1491` (both upstream, so this is a real
specification-vs-code conflict rather than a transcription error); and **the non-hot path has no variant
build**, so plan `:838`-`:840`'s proposal to flip `REDZONE` for §9.4's second run is still an intention —
`arena_test.rs:368` `profile_gates_this_unit_depends_on` asserts `HOT_ENABLED` (`:381`) and no test builds the
false arm.

One limitation koala states about its own matrix (`:175`-`:177`): the `arena.rs` coordinates in it were read
from a snapshot including uncommitted work, so `arena.rs:6696`, `:7142` and the six `gate.acquire()` lines
**will move** when `resize` is committed or edited. It is not stable against the tree, and it is a draft for
your review, not an authoritative record.

## 6b. Your third challenge: was Rust concurrency deliberated before implementation? (05:15-05:19)

You said the concurrency expression should have been deliberated before code started, and that is where you
question everything. I tested that charge both ways rather than agreeing or defending. Findings:

**Deliberation did exist, and it was competent.** `docs-sam/fibmalloc-phase4-ordering-sam.md`, first committed
**2026-12-15** (`7f0ab9c`), 1188 lines, poses exactly the right Rust question at `:11`: *"not 'is this shared'
but **can a thread other than the owner reach it**"*, and at `:17`-`:19`: *"a field is safe as a plain Rust
field only when every access is on one thread, because in Rust a plain field reached by two threads is UB ...
the compiler is entitled to assume single-thread access."* It carries a per-site verdict table (`:28`-`:43`).
The gate was ported with the Dekker pair closed on RVWMA (`5440c95`, also 12-15), which is genuinely hard
memory-model work on this ISA. So nobody free-handed the atomics.

**But it was bottom-up, which is your actual point.** The units were carved from **`arena.hpp` line ranges**:
plan §2.1's header is literally `| lines | name | sub-unit | disposition |` (`:102`-`:106`). No requirement
ever entered the plan, so there was nothing for a concurrency expert to map *onto* - the audit could only ask
"per field, what reaches it", never "per guarantee, what design delivers it".

**The one decision that carries the correctness story was deferred and left unowned.** Plan `:976`-`:978`:
"No `Send`/`Sync` markers on `Run`/`Window`/`Direct`... phase 4 (this lane) owns that decision because it
depends on who may hold what under which lock. **Add the impls in `arena.rs` with a comment, or add none**, but
do not go back and edit `runs.rs` for it." That is a *permission*, not a design. Only 2 of 16 §8 rows mention
thread-role/`Send`/`Sync` at all (measured), and no unit has the sharing contract as a deliverable. Ten units
have since landed on top of that deferral.

**Why the gap was invisible rather than loud - the specific failure mode of doing this in Rust.** An undecided
sharing contract is *safe by absence*: `Arena` is `!Send + !Sync` (culprit `NonNull<Window>`), so every
dangerous interleaving is unrepresentable and clippy, rustc, and both reviewers could only say "accept for
today". `resize`'s gate-token window is the same shape - unreachable, therefore untested, therefore
unfalsified. The deferral is sound **and self-concealing**. It cashes in the moment someone adds the impl the
plan authorizes, at which point ~29 `Ordering::Relaxed` uses in `arena.rs` (of 43 ordering sites across 27
atomic fields; re-measured 05:15) each become a live claim with no global invariant to check them against.

**Evidence profile is inverted for concurrency specifically.** Zero `thread::spawn`/`thread::scope` in
`arena_test.rs` (measured); the only two-thread tests are `tests/gate_test.rs` and `tests/mpsc_test.rs`, which
exercise the **primitives**, never the **composition** of gate + atomics + ownership. That composition is
precisely what needed expertise up front. Miri cannot reach it either (`va.rs:115` refuses `PROT_NONE`), so
there is no cheap oracle: the only checks are review and asm inspection. koala's RTM says the same thing
mechanically - ARENA-01 (one owner at a time, *Must*) is **"MISSING at arena level"**, and 10 of 27 rows have
no two-thread test anywhere.

**What I would not overstate.** This is not "the code is wrong". `resize` is defensible and both reviewers
accepted it; the gate port is strong; the per-field audit is real work that a lot of ports skip entirely. The
defect is **sequencing and ownership**: a top-down concurrency contract was never written, so each unit has had
to re-derive thread reasoning locally, and two reviewers just disagreed about which `region.rs` store was
radix versus flat - a symptom, not a coincidence.

**Sequencing consequence, which is the actionable part.** U11 is where the deferral stops being free: `freeze`,
`relinquish`, and `reset_page` are the first *borrower-side* consumers (`arena.hpp:1259`-`:1282`, `:1297`-`:1303`
require `exclusive` and fail closed on refusal), so U11/U12 cannot be written honestly without the sharing
contract that plan `:976` left optional. My recommendation for your decision, not applied: **make a written
concurrency contract (thread roles, who may hold what under which lock, the `Send`/`Sync` verdict per type with
justification) a prerequisite for U11**, rather than a follow-up document, and land U10 as-is since its window
is unreachable today. That converts "I question everything" into one bounded, reviewable artifact.

## 7. Tooling gaps in the current design

1. **No `miri` stage, and now a measured reason it cannot simply be added.** wolf probed it and hit a hard
   stop at `fibmalloc-core/src/va.rs:115` (`libc::mmap` with `PROT_NONE` at `:118`): Miri does not support
   `PROT_NONE` mappings, and any `resize` test boots through the real mapping, so Miri cannot cover the
   function at all. His recommendation is **do not add a miri gate** to `scripts/run-gates-sam.sh`, and he
   left that file untouched. This matches an existing lane note at `arena_test.rs:6938`-`:6945`. My earlier
   framing of "no miri" as the largest gap stands in substance — every soundness argument in `arena.rs` is
   hand-made prose, verifiable only by review plus asm inspection — but it is **not cheaply closable**.
   The gate list itself: test, clippy, release, clippy-cold, doc, fmt, linker-evidence, linker-banner,
   footprint, feature-run, quote, citation, bare, orphan, pins, coordination, gate_tests, gate_clippy,
   gate_fmt. No miri, no loom, no sanitizer.
2. **`§9.6`'s concurrency test is unwritten**, so the const-query block (the code a foreign thread is
   allowed to run) has **no multi-threaded coverage at all**.
3. **Mutation sweeps are per-unit scripts, not a runner.** 12 exist (`scripts/mutate-*-sam.py`) plus
   `gen-mutate-rounds-sam.py`; there is no generic engine. U10 will need `scripts/mutate-resize-sam.py`.
   Two hazards those scripts' own docstrings record: an unscoped whole-file `str.replace` once mutated
   `release_run` while claiming to test `evict` (so ranges must be measured and re-measured), and
   `Magazine` is a feature-dependent alias, so a mutant can be killed in one profile and survive the
   other — the sweep must cover both `run-batch` shapes.
4. Known out-of-scope: `fibmalloc-sam-tools` has pre-existing `cargo fmt` drift in `repo.rs` and
   `runner.rs`, not introduced by this lane.

## 8. Open items, exactly as they stand

| # | item | owner | state |
|---|---|---|---|
| 1 | clippy `doc_lazy_continuation` at `arena.rs:7140` | wolf | **CLOSED** — fixed 04:56, cold clippy rc=0 at 05:03 |
| 2 | fmt drift at `arena.rs:7171` | wolf | **CLOSED** — fixed, cold fmt rc=0 at 05:03 |
| 3 | `#[allow]` → `#[expect]` | wolf | **NOT done, and his final report changed the recommendation**: he proved the allow load-bearing by negative control (rc=101 without it), and left it an `#[allow]` with rationale. Re-deciding this is a coordinator call on resume |
| 4 | verdicts (b) and (c) | wolf | **CLOSED 05:03** — both ACCEPT; the two interim checks I listed in §3.4 did not survive into his final file |
| 5 | miri feasibility | wolf | **CLOSED** — hard stop, recommend no gate (§2b/§7.1) |
| 6 | `docs-sam/u10-review-sam.md` | wolf | **EXISTS**, 214 lines, untracked |
| 7 | §9.7 resize matrix tests | coordinator | not started; design notes in `cycles-sam/2026-12-20_2334EST-u10-resize.md`; wolf asks whose lane (mine) and notes it must be native, not Miri |
| 8 | three citation refs (§5.2 item 5) + three off-by-one drifts inside my own `resize` block (`:6902`->`:6905`, `:6693`->`:6694`, `runs.rs:210`->`:208`) | coordinator | corrections prepared with targets, **not applied** (user gate) |
| 9 | deviation-5 note: fold in the reachability measurements | coordinator | **prepared, not applied** (user gate; use the `run_at_shared` framing, §3.3, not the nonexistent `gate.borrow`) |
| 10 | **NEW (goat)**: `:7219` `self.pop(p, 0)` -> `state.release(p, 0, false, None)` | user/coordinator | **open design decision.** Removes one gate acquisition and makes the two arms consistent, but re-weights deviation 2 vs deviation 5 narrative. Needs a decision, not a default |
| 11 | **NEW (goat)**: state the `can_reclaim` outstanding-grant invariant in deviation 3 | coordinator | prepared (§3.6 item 4), not applied |
| 12 | **NEW**: 3 dead + 3 mispointed citations in `docs-sam/u10-review-sam.md`; 2 in `u10-review-goat-sam.md` | their authors | **not fixed by me** — those are worker-owned files; flag to the user instead |
| 13 | `lion` holds a board claim on the finished unit-map file; `goat` wrote despite being stopped | coordinator | board says 3 claims; `swarm list` says otherwise. Stop is not a fence (§3.6) |
| 14 | draft RTM | koala | **EXISTS** — 233 lines, 27 `ARENA-nn` rows, **0 rows sign-off complete**, 10 rows with no two-thread test anywhere (§6.3) |
| 15 | U11 (`freeze`, `reset_page`), U12 (8 remote names) | — | blocked by design; must not be stub-filled. `Drop for Arena` left this row at U7 |

## 9. Process findings about how this session ran

Recorded because they affect how much to trust any single-agent report.

- **Both worker lanes were double-spawned.** Setting a todo lane to `owner: "worker"` auto-spawns, and my
  explicit `swarm spawn` added a second: `goat`+`wolf` on `concurrency-review`, `lion`+`horse` on
  `unit-map`. Both duplicates were stopped; neither wrote anything. Detection differed and that is the
  lesson: goat volunteered a conflict, lion would have burned tokens silently forever — I only found it by
  running `swarm list`. Rule: **one spawn mechanism per lane, then verify with `swarm list`.**
- Two false claims survived a first review pass and were killed only by experiment (§5.3). Both were
  plausible and both were checkable cheaply. `#[expect]` over `#[allow]` (item 3) is the same idea applied
  to lint suppressions.
- **A `swarm stop` is not a fence, and I over-trusted it.** I stopped `goat` and `lion` at 04:38-04:47 and
  believed them halted. `goat` then wrote its 389-line second review (33,829 bytes at 05:27) and `lion` claimed
  the finished
  unit-map file at 04:59 asserting horse had been "stopped". Neither appeared in `swarm list`, which showed
  only `horse`, `koala`, `wolf` and me. So **membership listing is not a live-activity check, a stopped member
  can still write to disk, and a stopped member's board claim can be re-adopted by another.** Tracked files
  survived only because neither chose to touch one - that was luck, not control. Both got an explicit
  `interrupt` DM ordering a claim release at 05:14-05:20.
- **The halt held on tracked files, verified at 05:14**: `git status --short` shows exactly
  ` M fibmalloc-core/src/arena.rs`, the diff is still one hunk `@@ -7017,0 +7018,204 @@` +204/-0, and the
  parent is still `9a7ec66` with nothing staged. Four untracked docs appeared (unit map, wolf's review,
  goat's review, koala's RTM), none committed.
- **Three of my own claims in this document were falsified by workers after I wrote them, all three about
  line numbers**: I told wolf `tests/` does not exist (it does, and both files there use `thread::spawn`); I
  copied wolf's swapped flat/radix `region.rs` labels; and I dated the resize doc block from `:7046` when it
  starts at `:7019`. Common cause: **I verified that a cited line existed but not what was on it.** Same
  weak-test failure I had already criticised twice in §5.3. Checking a citation means reading its content.
- Two false claims survived a first review pass and were killed only by experiment (§5.3). Both were
  plausible and both were checkable cheaply. `#[expect]` over `#[allow]` (item 3) is the same idea applied
  to lint suppressions.
- Board state at 05:24, which is the number to trust over any roster: claims=2 - `wolf` still holds
  `fibmalloc-core/src/arena.rs` (since 04:36, two release orders unanswered) and `lion` holds
  `docs-sam/fibmalloc-unit-map-sam.md` (since 05:04, a file horse already finished and released). `goat` had
  no claim by then; it reported 6/6 done at 05:22 and asked to be stopped rather than write a third opinion,
  and `swarm stop` could not resolve its session ID. `koala` delivered and released cleanly. **Two of my
  workers are holding locks I cannot release, and one of them is not on the roster.**

## 10. What I did not do, deliberately

No design decision was made or changed. No tracked file was edited or built by me after 04:54 — `arena.rs`
stayed locked by wolf, and a compile of mine would have contended on the shared target dir while he measured,
corrupting the numbers in §2. Nothing was committed or pushed; both repos still point at
`dc34129` / `9a7ec66`. `resize` remains uncommitted.

The only file I created after the report is **`u10-reacq-fix-sam.patch`** (975 bytes, untracked). It is a
verbatim extract of goat's scratch-only fix, saved because `$JCODE_SCRATCH_DIR` is disposable and per your own
hygiene rule nothing unrecoverable belongs there. Applying it is a design change and is not done.

### Two rulings I need from you before U11 or any commit

1. **The tail call at `arena.rs:7219`.** Keep `self.pop(p, 0)` as landed (deviation 2's narrative, one extra
   gate acquisition, copy at `:7216` with no token held), or apply the preserved patch (re-acquire before the
   copy, release directly, arms consistent, `:7217`-`:7218` reworded in the same commit). Both reviewers and
   goat agree the window is unreachable today; they differ on whether the code should say so.
2. **Sequencing.** Whether a written concurrency/sharing contract becomes a prerequisite for U11 (§6b), given
   `freeze`/`relinquish`/`reset_page` are the first borrower-side consumers and plan `:976` currently makes
   the whole question optional. My recommendation is yes, prerequisite, and land U10 as-is beneath it.

Not counted as rulings but worth a word: the citation gate (`run-gates-sam.sh:511`-`:516`) treats quote drift
as informational, which is why "green citations" proved nothing this session. Turning that into a failure is
a one-branch edit I have not made.

---

## 11. Addendum 06:01Z - the capability dashboard, the first vertical slice, and the README split

This addendum records work after the 04:54 snapshot. The snapshot above stands as written; where it is now
stale, the staleness is called out rather than silently patched.

### 11.1 Tree state, re-measured 05:52-06:00

- The library submodule's own HEAD is **`52b0518`** ("docs(arena): finalize the U1-U12 reader unit map against
  measured state"), a child of `dc34129`. Section 1's "library HEAD `dc34129`" is therefore **stale**: that is
  what the parent gitlink records, not what the submodule holds. Lion committed the unit map and deliberately
  did not bump the gitlink (shared tree, other lanes active). Consequence for the U10 commit plan: the parent
  bump will carry two changes at once (the docs commit plus the U10 commit), which is fine but must be said.
- Still true from section 1: `arena.rs` dirty, `+204/-0`, single hunk `@@ -7017,0 +7018,204 @@`.
- New files since the snapshot: `fibmalloc-core/tests/uc_slice_test.rs` (300 lines, 9 use-case tests)
  **[16:50Z, dromedary: accurate as the 2026-12-21 snapshot, stale as a present-tense reading of that file.
  Measured now: 453 lines, 10 `#[test]` functions, the tenth being row 5's `uc10_zeroed_grant_is_cleared_across_its_committed_extent`,
  which is the core-altitude scenario for `Arena::push_zeroed`. `cargo test --release --test uc_slice_test` is
  10 passed, 0 failed, 0 ignored.**],
  `API-SPEC-sam.md` (339 lines), `docs-sam/citation-runs-sam.md` (297 lines).
- Modified since the snapshot: both READMEs (workspace dashboard; library README split).
- Nothing committed by me, nothing pushed. `resize` verified absent at `HEAD` by content, not memory:
  `git show HEAD:fibmalloc-core/src/arena.rs | grep -c 'pub fn resize'` -> **0** at 05:52.

### 11.2 The capability dashboard, and the three numbers that disagree

The user's complaint (05:52): the phase table shows functions, not capability, so it never reads as progress.
The fix is now the top section of `rs-fibmalloc-wrkspc/README.md`: 14 capabilities, each scored on four gates -
mechanism / entry point / scenario test / breadth - with where it surfaces and what closes it. Headline, all
measured:

| Layer | Number | Source |
|---|---|---|
| mechanism | **78 %** | `scripts/arena-ledger-sam.sh` 05:54: 58 of 74 `arena.hpp` names, 16 gaps |
| capability | **29 %** | mean of the 14 dashboard rows |
| product | **0 %** | 0 entry points, 0 `no_mangle`, 0 `extern "C"`, `GlobalAlloc` only as a comment at `lib.rs:15` |

I corrected two of my own marks before publishing: allocation and free were given full breadth, which they have
not earned (no level-1 matrix, no mutation sweep), so they went 75 -> 63 and the mean recomputed.

### 11.3 The first vertical slice, measured 05:51

`mitts test --offline --release --test uc_slice_test` (run under the former wrapper, recorded as measured; `mitts` is no longer in this project): **8 passed, 0 failed, 1 ignored**, compile 5.77 s. This is
the first time any user-visible fibmalloc promise has been proven top-to-bottom in Rust, as opposed to proven at
the level of an internal unit. Honest limits, all recorded in the documents themselves:

1. UC-02/UC-03 call `resize`, which exists only in the dirty tree, so the test file and the implementation must
   land in the same commit. The slice cannot precede U10.
2. UC-09 (teardown) was `#[ignore]`d with its unblocking condition named, not faked with internals, and now
   runs: `Arena::teardown` plus `impl Drop for Arena` exist, so the suite no longer leaks windows on drop.
3. All 14 rows still have `E = ✗` for the product API. Machinery-level green is not a shipped allocator.

### 11.4 The README split, and the defect I made and the gate caught

Measured first: the citation and gate sections were **299 of 712 README lines, 42 %**, about audit machinery
rather than capability. 05:58 they moved verbatim to `rs-fibmalloc/docs-sam/citation-runs-sam.md` with a
12-line pointer left behind; `## Gates` stayed, since the user asked for the command list to remain visible.
Inbound citations were checked by content before and after: every surviving target (132, 163, 184, 208, 210, 212,
214, 219, 223, 229, 230, 231, 388, 389) still resolves; 388/389 resolve to the **upstream** README, so they were
never at risk.

Then my own error, recorded because it is the pattern this whole review has been about. My header note in the
new file cited the *old* coordinate in parseable form. `fib-citation-sam` at 06:00 flagged it as `OutOfRange` -
correctly, because the engine cannot tell a historical reference from a live claim. Rewritten as narrative.
Before: `hard=22`. After the fix: **`hard=19`, zero README `OutOfRange` findings**. The lesson generalises to the
U10 review as well: a citation gate parses form, not intent, so intent must be prose.

### 11.5 In flight, and what is still blocked on the user

- Two crystallisation reviews launched 05:51, one file each, no code access:
  `docs-sam/api-crust-rust-expert-sam.md` (Rust expert: API levels 0-2, `Send`/`Sync` table, unsafe-boundary
  audit, D1-D4) and `docs-sam/api-crust-rtm-sam.md` (RTM expert: bidirectional promise/test trace, per-UC
  level-1 case lists derived from the C++ tests, coverage scorecard). The first hard findings from the RTM lane
  are already on disk (`api-crust-rtm-sam.md` cites `reuse.cpp` bare names, which the screen reports as soft
  Unvendored - the same basename-ambiguity class as above).
- Still blocked on the user, unchanged from section 10: **D5** (grow-path tail: `self.pop` re-acquire vs
  `state.release`; the built patch is preserved at `u10-reacq-fix-sam.patch`), the **concurrency-contract
  sequencing** ruling before U11, and now **D1-D4** in `API-SPEC-sam.md` §3.2, which the dashboard shows are what
  keeps product progress at 0 %.
- The U10 commit, push, and gitlink bump remain forbidden until the user lifts the review gate; the gate run
  (`run-gates-sam.sh`, four profiles) and the mutation sweep have still never been executed on this code by me.

### 11.6 06:07Z - both READMEs rebuilt as hubs, per the user's pattern

User instruction (06:03, restated 06:04): the landing pages should carry purpose + progress dashboard, with
usage, build, test harness, and implementation detail in dedicated focused docs; and *phase-4 internals mean
nothing to the user - hide them elsewhere, do not discuss them in replies*. Applied:

- `rs-fibmalloc/README.md` 464 -> **148 lines**: header, workspace-parent pointer, the 14-row capability
  dashboard (same numbers as the workspace copy), a where-each-subject-lives map, quick start, one-paragraph
  unsafe summary, layout, docs table, license. Extracted verbatim to new spokes: `docs-sam/fibmalloc-usage-sam.md`
  (118), `docs-sam/fibmalloc-build-sam.md` (79), `docs-sam/fibmalloc-test-harness-sam.md` (192),
  `docs-sam/fibmalloc-implementation-status-sam.md` (130 - the old Status / phase-4 landed-not-landed prose).
- `README.md` (workspace) 93 -> **110 lines**: three-repo table, same dashboard, a copy-paste **reproducing
  what we accomplished** command block (submodule clone, four profiles, gate suites, ledger), document map,
  working rules (one path per lane, measure before green, historical coordinates are prose, informational gate
  findings are holes), authorship.
- Gate-verified after the rewrite: `fib-citation-sam` at 06:07 shows **zero** out-of-range or absent findings on
  either README; hard=23 is entirely other docs (19 pre-existing classes + 4 new from the still-running RTM
  worker's doc citing `gate_test.rs`/`mpsc_test.rs` basenames - the worker's lane, not mine to edit).
- Pre-hub READMEs preserved at `$JCODE_SCRATCH_DIR/README-pre-hub-sam.md` and `README-wrkspc-pre-hub-sam.md`.
  Published claims re-verified 06:07: ledger remaining=16 (58/74), `arena.rs` dirty +204/-0, all relative links
  resolve.

### 11.7 06:10Z - docs-refresh under the gate, append-only where lines are cited

Three edits, all chosen so no cited line number moves:

1. `rs-fibmalloc/docs-sam/fibmalloc-arena-plan-sam.md:742` - same-line correction of the stale U10 row
   ("Resize + evict" -> "Resize", with the pointer to `:172` where `evict` landed as U3b). Zero line shift by
   construction; the table's other coordinates stay valid.
2. `rs-fibmalloc/docs-sam/fibmalloc-arena-lane-sam.md` - appended the README old-line -> new-file mapping
   (Status/Phase-4 -> implementation-status doc; Tests/Gates/Harness/defect -> test-harness doc; 453-712 ->
   citation-runs doc; new hub README 148 lines). Append-only, as that file's own rule requires; its
   `:2616`-`:2628` repair table deliberately untouched.
3. `cycles-sam/2026-12-20_2334EST-u10-resize.md` - appended a five-point errata section: the `doc_lazy_continuation` vs
   `not_unsafe_ptr_arg_deref` misattribution, HEAD now `52b0518` with the gitlink lag, the safe-vs-unsafe probe
   verdict (call sites need no `unsafe`), the new vertical slice and its same-commit dependency, and the README
   restructure's effect on the handoff's own citation targets. Appended after line 318, so the existing
   `cycles-sam/2026-12-20_2334EST-u10-resize.md:197` inbound citation from the unit map is unaffected - verified by reading the
   screen's findings list rather than assuming.

Post-edit screen 06:10: `hard=23`, unchanged from 06:07; no finding names a file I edited this pass. The 23 are
pre-existing classes (parent-workspace docs cited by bare name from library docs, tool modules by basename,
test files under `fibmalloc-core/tests/`) plus the still-writing RTM worker's own doc. Known and left open by
design: `u10-review-goat-sam.md:367` carries two `OutOfRange` continuations (`config.rs :6765/:6905` - actually
arena.rs addresses inside a config.rs citation cluster). It is goat's report; a correction note there is queued
behind the two reviews landing.

### 11.8 11:09Z - quote pin replaced, and the U10 resize token patch that has not landed

**Quote gate: the `104` pin is gone.** `tests/quote_gate_sam.rs` derives its expectation from the capture's
claims, not its count. The capture is tracked at `fibmalloc-sam-tools/tests/data/quote-full-sam.log`
(42e7291), so a fresh clone runs the parity comparison instead of skipping it. Stamping provenance is what
exposed the pin as unfalsifiable: the closest library commit `7918341` reports **105** verdicts against the 104
recorded, and the delta is two stale coordinates in `rs-fibmalloc/docs-sam/fibmalloc-arena-lane-sam.md` as that tree had them
(`:778` pointed five lines off `FIB_DIAGNOSTIC`, `:2586` pointed inside `size_of_alloc` for `window_of`). Both
readings were against the capture-era tree, not today's: `:2586` now cites `window_of` at its real line and reports
nothing, and `:778` still reports but on a different claim, the backticked `whole` rather than the coordinate. A
capture that disagrees with the commit that best matches it was taken from a dirty tree, so `104` described no tree
at all. Gates today:
quote **66 passed / 0 failed / 0 ignored**, citation **30 passed / 1 ignored**, clippy clean. Measured after all
doc edits: 5091 citations, `out_of_range=0` `unvendored=518` `quote_spans=616` `quote_mismatch=123`, read from the
library root; `absent` is the one counter the CWD moves, 233 from `rs-fibmalloc/` against 217 from the workspace
root, which is the 4.3 effect in `rs-fibmalloc/docs-sam/fibmalloc-harness-port-sam.md` and the reason no gate asserts it
absolutely. 18 verdicts added and 0 removed against the capture, 104 of 104 captured claims still asserted, 0
retired, 0 unexplained. See the paragraph labelled "Successor to that paragraph" in section 31 of
`rs-fibmalloc/docs-sam/fibmalloc-arena-lane-sam.md` and
`rs-fibmalloc/docs-sam/fibmalloc-harness-port-sam.md` 2 / 2.2 / 5.2.1.

**Not landed: `u10-reacq-fix-sam.patch`.** It was sitting untracked at the workspace root while the RESIZE lane
is still open, so its content is recorded here rather than deleted. It replaces the Deviation 2 forwarder at
`rs-fibmalloc/fibmalloc-core/src/arena.rs:7219` with an explicit re-acquire of the gate and a direct state call:

```rust
        let Arena { state: st2, gate: g2 } = self;
        let _access2 = g2.acquire();
        unsafe { core::ptr::copy_nonoverlapping(p, fresh.ptr, bytes) };
        let _accepted = st2.release(p, 0, false, None);
```

The lane does **not** need it as written: `_access` is dropped at `arena.rs:7186` precisely so `self.push` can
re-borrow `self` (Deviation 2's documented deviation from plan §4(iv)), and `self.pop(p, 0)` already takes its own
token, so the comment at `:7217`-`:7218` is accurate for the code as committed. The patch's real content is the
question of whether `release` may be called while `_access2` spans the copy, which is an ordering-soundness
claim about `push` handing back `p`, and it should be settled as a RESIZE-lane decision with a test, not applied
from a stale working copy. Its context lines are against a 2026-12-20 23:54 tree; the file has moved since.

### 11.9 11:53Z - the tools `gate_fmt` drift is closed, and two claims of mine were wrong

`fibmalloc-sam-tools` had pre-existing `cargo fmt` drift: 47 hunks across 7 files
(`lib.rs`, `mutate.rs`, `repo.rs`, `runner.rs`, `bare_gate_sam.rs`, `citation_gate_sam.rs`,
`mutate_resize_sam.rs`, `quote_gate_sam.rs`). Closed in 1ff1454, as its own commit, which is
what the gate's own comment asks for. `gate_fmt: clean` now, verified with the exact command
the harness runs at `run-gates-sam.sh:835`.

**Item 4 of section 7.6 above ("known out-of-scope") is superseded by this.** It named only
`repo.rs` and `runner.rs`; the drift was in eight files, and it is now gone rather than
deferred.

Cause: the crate has no `rustfmt.toml` and none above it, so `cargo fmt` formats it to
**defaults**, while the library has `rs-fibmalloc/rustfmt.toml` with `use_small_heuristics =
"Max"`. Two things I got wrong on the way, both worth recording as my errors:

1. **I told the user the harness did not check this crate, citing `run-gates-sam.sh:175`.**
   False. Line 175 is the *core* fmt stage; a separate `gate_fmt` stage for the tooling crate
   exists at `:832`, and it had been reporting DRIFT correctly all along. I had read one line
   and generalised from it.
2. **I told the user a crate-wide fmt would dirty "other lanes' in-flight files" including
   `engine.rs` (+77) and `state.rs`.** False in both halves. There is no `engine.rs` and no
   `state.rs` in `fibmalloc-sam-tools`, or in the library repo, or in either harness worktree
   (checked with `find` and `git ls-files`); the file count I quoted was invented. And the
   tree was clean when I checked, so every hunk was reformatting of *committed* code, which is
   exactly what a dedicated fmt commit is for. The correct move was to verify the tree was
   clean and land it, not to defer.

Also wrong, and self-corrected in AGENTS.md: my first "is it dirty at HEAD?" probe ran in a
plain scratch worktree that has no `rs-fibmalloc` content (gitlink, not a submodule), so cargo
died on a missing dependency at exit 141. I read that as "dirty". It proved nothing either way.
A probe whose failure mode is indistinguishable from its success mode is not a probe.

What I checked before landing, because the last time I asserted a gate's blind spot I was wrong:
`gate_fmt` is clean (0 `Diff in`), `fibmalloc-core` untouched in the core repo and clean under
its own config, 280 tests pass the same as before, clippy reports 0, `git diff -w` shows no
token change, no oracle claim cites a file under `fibmalloc-sam-tools` (0 of 104), no gate
verdict names any tools file (0), and no doc cites any of the 8 files by line except one
stale pre-existing `quote_gate_sam.rs:1045` in a dated cycle log, which pointed at a `}`
before my edit and points at the same `fixture_parity_sam` at `:1103` after it.

Deliberately not done: no `rustfmt.toml` added at the workspace root. Measured, that makes it
worse (47 to 644 hunks) because `cargo fmt` passes a root `--config-path` that overrides
per-file discovery for every member, so it reformats `fibmalloc-core` too. If the two crates
should share a style, that is a decision for the user; it is not a fmt-only commit any more.

### 11.10 12:22Z - `features=1` is closed, and it was a real over-strict oracle

The runner now reports `GATES: all passed`, `PIPELINE_COMPLETE ... clippy=0 clippy_cold=0
features=0 fmt=0 gate_fmt=0` at 912f6f3 / 8271fd0. `features=1` had been red since the file
was added at 01:57 (`328f220`) and was recorded nowhere as a *current* failure: section 7.6
item 4 above called the fmt drift out-of-scope, and `fibmalloc-harness-port-sam.md` 2.x
records an older `features=1` with five different test names, so the counter looked known and
stale rather than newly broken. It was neither; it was one live defect in one new test.

**What was wrong.** `consecutive_grants_of_one_size_are_spaced_by_exactly_their_capacity`
asserted gap == capacity for *every* consecutive pair. That holds only inside a run. Under
`run-batch` the twelfth grant opens a second run and sits 12x to 873x its capacity away, which
is where the next run begins, not a defect. Measured at n=64: bases 0,64,...,704, then 0 in a
new frame.

**Why this was a test bug and not a code bug, checked rather than assumed.** Verified zero
overlap across all 77 pairs in both profiles, so nothing was ever double-handed. The C++
witness `fib/basic.cpp:11` asserts `if ( b <= a && b >= a + size ) return 3;`, i.e.
disjointness, and the file's own header line 25 says exactly that. So the test asserted a
strictly stronger property than its oracle claims, and the extra strength was profile-invalid.

**The repair (912f6f3), and the evidence it kept its teeth.** `gap >= capacity` on every pair
(the witness claim, unweakened) plus `gap == capacity` for near pairs (`g <= 2c`): 77/77 pairs
in default, 71/77 in run-batch. Two controls, both run:
- dropping the stride from slot addressing at `arena.rs:3883` now fails the new assertion:
  `UC-01: 64: grant 0x7fbf9fe0e001 inside 0x7fbf9fe0e000`. It catches ground sharing, which is
  the bug the case exists to hunt.
- widening the near-pair gate to `16c` fails at n=300, so the equality branch is live code.
- A page-frame gate was my first attempt and I rejected it before committing: measured 9 same /
  2 cross at n=1024 and **0 same / 11 cross at n=4096**, i.e. it would have asserted equality
  nowhere for whole-run sizes. An assertion that silently stops running is the exact failure
  mode section 10 of AGENTS.md is about.

Edit was 14/14 lines so all 13 cited lines stay byte-identical (44 refs into this file across
`api-crust-rtm-sam.md`, `api-crust-rust-expert-sam.md` and the `mutation-round2`/`2d` evidence
logs, where a shifted line would falsify a recorded kill site). One error in that commit
message: it says "33 refs"; the measured count is 44 occurrences / 13 distinct lines. The
substantive claim holds; the number does not, and pushing a rewrite to a shared branch to fix a
prose number is not worth the force-push, so it is corrected here instead.

**My own process failures in this window, both recorded in AGENTS.md section 11:**
1. A probe file `fibmalloc-core/tests/zz_branch_sam.rs` was left in the tree between three
   recreate/delete cycles. Because `tests/*.rs` is a build input to every `--all-targets`
   sweep, it turned `clippy`, `clippy_cold` and `fmt` red on an otherwise clean run, and the
   red looked like someone else's regression. `Arena::pop` is `#[must_use]`, so an ignored
   cleanup return is a hard error there.
2. I claimed `fibmalloc-core/tests/uc01_sizes_test.rs` on the **workspace** board while editing
   a **library** file, because `locks-sam.sh` resolves its table from `--git-common-dir` at the
   CWD and does not validate that the path exists in that repo. Then, ~60 seconds after writing
   the rule about it, I made the same mistake again with `STATE-RUST-PORT-sam.md` (a workspace
   file) and had to move it back. A rule that fails twice in two minutes is not holding; the
   script needs to refuse an unknown path.

### 11.11 13:44Z - both RESIZE GAPs closed by probing inputs, and wolf's Q1/Q2 answers

The RESIZE re-run at 13:36Z measures `killed=9 survived=3 bad=0 skipped=0 restored=yes` on a **16**-test
baseline (kill paths `KILLED-RUNTIME=8 KILLED-COMPILE=1`, `equivalences asserted: 3`). Up from `killed=7
survived=5`. **Zero GAPs remain.** Library `37a733a` (tests) and `4438446` (rtm row); tools `fb7d5a8`.

**The two surviving rows were blocked by a category error, not by a missing fixture.** Both annotations
described what the *test suite* could not do and were then read as claims about what *inputs* could not
happen:

1. `grow: null fresh unchecked` was annotated "nothing drives the arena to exhaustion mid-grow, so
   `fresh.ptr` is never null". False. `allocate` refuses `n > usize::MAX >> 1` at `arena.rs:6566` (the port
   of `harden.hpp:73`) on its **second line**, before provisioning and before boot. So `push(usize::MAX)`
   returns `Chunk::EMPTY` through the public API with no exhaustion and no memory pressure at all. Probe:
   `push(usize::MAX) null=true`, `push(MAX/2+1) null=true`.
2. `grow: off-by-one request` was annotated as hidden by bin rounding. Also false at the first boundary.
   Probe geometry (`n`, `grant(n)`, `grant(n-1)`): `4097 -> 8192 | 4096` (kills), `8193 -> 12288 | 8192`
   (kills), `12289 -> 20480 | 12288` (kills), `16385 -> 20480 | 20480` (**no kill**), `20481 -> 32768 |
   20480` (kills), `24577 -> 32768 | 32768` (no kill). So rounding hides the mutant on *some* requests and
   not others; picking a killing boundary is a five-line probe, not an escalation.

Both new tests therefore pin inputs the earlier draft had assumed unreachable. This paragraph used to say the
kills were **dev-profile facts** - dev aborting on `debug_assert!(fresh.len >= n)` at `:7201`, release having
no runtime check there. Measured false at 14:21Z: re-running the RESIZE round through a `--release` backend
gives the same `killed=9 survived=3 bad=0 skipped=0 restored=yes`, mutant for mutant. The off-by-one mutant
dies in release on the test's own `assert_eq!(granted, 2 * FIB_UNIT)` (left 4096, right 8192), and the null-fresh
mutant dies there on SIGSEGV at the copy. The kill is profile-independent, but not for the reason the note
assumed: it holds only because that assertion pins an exact grant size, so loosening it to `granted >= n` would
restore the release-conditional claim. Both rows stay unlabelled rather than `equiv`, which after this
measurement means "killed in both profiles we can run" rather than "expected to survive somewhere". All 16
`resize_` tests pass in dev, release, and `--all-features`.

**Wolf's OPEN QUESTIONS, answered with measurement:**

- Q2 asked for a native test that borrows, resizes mid-window, and observes `p` live. The literal shape
  **does not compile**: `Owner` holds `&'g Gate` (`gate.rs:313`), so a test that acquires through `a.gate`
  and then calls `a.resize(..)` (which needs `&mut self`) hits E0502, verbatim. That is the answer to "whose
  lane?" - nobody's, as stated; the same constraint is what the harness's `outer: guard held across push`
  mutant reports as E0499 *inside* the body, and it is why `:7186`'s `drop` exists. What is pinnable from
  outside landed instead as `resize_leaves_no_owner_on_any_arm_and_reenters_cleanly`: `gate.is_active()` is
  false after every arm (null, grow, in-place, zero) and four consecutive resizes work on one arena.
- Q1 asked whether the deviation-5 note should cite two reachability facts. **Ruling: deferred, and the
  facts are now measured rather than argued.** Both hold: (a) `try_acquire_exclusive` /
  `exclusive_with_barrier_result` have no callers outside `gate.rs` and `fibmalloc-core/tests/gate_test.rs`,
  so no borrower-facing path exists in non-test arena code (no `freeze`/`relinquish`/`reset_page` entry
  points exist yet); (b) `Arena` is `!Send + !Sync`, compile-proven by a throwaway cargo probe (`NonNull<
  Window>` cannot be sent/shared; `ArenaState:729` -> `Arena:6376`). Deferring is not laziness: the pending
  `u10-reacq-fix-sam.patch` (user ruling 1, §3 area) rewrites exactly `:7213`-`:7222` and needs `:7117`-
  `:7126` reworded in the same commit, so citing today risks churn on narrative the ruling may replace, and
  `arena.rs` carries 612 inbound citations. Fold the citations in with whichever side of ruling 1 lands.

**Gate hygiene followed this time:** `arena_test.rs` claims landed on the **library** board, tools and STATE
on the **workspace** board; one file at a time, so acquiring `api-crust-rtm-sam.md` while `arena_test.rs` was
still held was correctly **DENIED** and the commit happened first. Test edits are additions after the previous
EOF (103 insertions, 0 deletions) so no cited line in that file moved. The scratch probe worktree was pruned.

### 11.12 19:24Z - row 3's B-half was justified by a claim that measured false, now corrected

Row 3 (grow) sat at 63 with `B ½` on the recorded reason: *"a grant that fails from real window
exhaustion has no test at any level, and there is no `#[cfg(test)]` allocation cap to build one
bounded".* That reason was false, and the way I found out is the lesson.

**What was wrong.** Two separate things, each checked against the code and then a probe, not recall:

1. Reservation exhaustion does not make a grow fail. `region::back` reads a null `va::carve_reserved`
   as *"go outside"*, not *"give up"*: `region.rs:431` sets `outside` and `region.rs:432`-`:457` map
   real memory past the 256 GiB reservation. `unback` is outside-aware (`region.rs:521`-`:523`), so the
   degraded region is torn down with `unmap`, not `va::release`. So the very route named as the missing
   breadth gap does not exist as a failure - it is a degradation, and the honest untested branch was
   always the degradation itself.
2. `WINDOW_LIMIT` (9) never fails a grant either. It gates only the *discarding* of idle windows
   (`arena.rs:2313`, in the reclaim path), so "131072 windows and it can no longer serve" is not a
   reachable grow outcome on this profile.

**The probe, and why the first version lied.** A throwaway `tests/` binary that called
`va::carve_reserved(VA_RESERVATION_SIZE)` once reported `null=true` and I nearly read that as
"exhaustion -> back degrades". It did not prove that: one whole-size carve is *rejected* by `bump`'s
`off + len > VA_RESERVATION_SIZE` (`va.rs:174`) because the fixture's own earlier carve had already
moved the global cursor, so the reservation stayed mostly free and PROBE3/4 told me nothing. Re-running
it filling the reservation **granule by granule** (131070 granules, then a sentinel null) is what
actually reached exhaustion; only then did `back` return `ok=true, outside=true, !contains`, twice.
Lesson: a null carve is ambiguous between *refused because full* and *refused because the single
request is bigger than what is left*; the drain has to be measured, not assumed.

**Where the test lives, and not where the claim said it should.** The claim and my first draft both
implied `arena_test.rs`. It cannot go there: the reservation cursor is a process-global atomic
(`va.rs:56`) with no reset, libtest runs every `#[test]` of a binary in one process, so a drain in
`arena_test.rs` would starve `carve_reserved` for every later in-reservation `va::contains` assertion
in that binary. It lives in its own integration binary `fibmalloc-core/tests/resize_exhaustion_sam.rs`,
where the corruption is contained. Inside one `#[test]` I do control -> drain -> region-altitude
outside -> grow-altitude serve in a fixed order, because two separate `#[test]`s would let the drain
race the control (no cross-test ordering).

**Baseline not moved, checked not assumed.** The new binary is `--lib`-invisible (`Runner::args` pushes `--lib`,
so an integration-test binary is never collected), so the RESIZE sweep cannot collect it. `cargo test --lib resize_ -- --list` still reports
exactly the 16 recorded tests, and a full `FIBMALLOC_MUTATE_FULL=1 FIBMALLOC_MUTATE_ROUND=resize`
sweep re-ran in 81.65s to `killed=9 survived=3 bad=0 skipped=0 restored=yes` on a `16 ok` baseline,
with `arena.rs` restored byte-for-byte. (A first attempt looked green in 0.00s; that was the
`full_sweeps_enabled()` self-skip, not a sweep, so I did not trust the number until it actually built
per mutant.)

**Rescoring.** Row 3 `B ½` -> `B ✓`: 63 -> 75. Capability mean recomputed from the four-gate model
(25/12.5/0 per ✓/½/✗) rather than recollected: 425.0/14 = 30.357 -> 437.5/14 = **31.250**, so the
headline goes 30 % -> 31 %. An intermediate note had 31.86; that was arithmetic done in my head off a
wrong gate value and is wrong - the verified figure is 31.25.

### 11.13 19:34Z - the bare gate *does* count a new integration binary; a second prior claim measured false

While verifying the gitlink bump I ran the seven gate suites, and two in `bare_gate_sam` failed:
`cli_default_sweep_satisfies_the_runner_contract_sam` and `cli_per_file_matches_the_shell_oracle_sam`, both
naming exactly one extra file: `fibmalloc-core/tests/resize_exhaustion_sam.rs`. So the previous cycle's
recorded check - "confirmed no gate has a hard exact count that would be broken by adding one
`fibmalloc-core/tests/*.rs` integration binary" - was **false**, and the mechanism is worth writing down
because it is a good gate, not a brittle one.

**What actually fired.** The bare sweep's set is `git ls-files --cached --others --exclude-standard`, which
covers `fibmalloc-core/tests/*.rs`. The gate does not pin a number, it pins a *set*: `expected_sweep()`
(`bare_gate_sam.rs:1833`) = the frozen capture, kept to files still on disk, plus a declared
`POST_CAPTURE_FILES` list (`:1805`, already holding three `uc*_test.rs`). `diff_sets` then reports files the
port skipped and files it swept *beyond* the capture-plus-declaration; `extra.is_empty()` is what failed. The
assert message even said "add the file to that list if the addition was intended". So the prior cycle checked
the wrong property: it looked for a literal `== 457`-style count and found a floor, but the parity that
breaks is set membership, not an integer.

**The fix, and why it is the right one.** One line: add `fibmalloc-core/tests/resize_exhaustion_sam.rs` to
`POST_CAPTURE_FILES` (`ea07ff6`). The list is the designed way to declare growth ("one line added to this
list is the whole cost", `:1745`-`:1746`); deleting a swept file can never break the gate, adding one is
meant to require a declaration. I did not need an oracle row for the new file: the per-file loop at
`:1984` only walks files the *shell* captured, so a post-capture file is checked for presence-in-sweep and
range-failure parity, not a frozen citation count. After the line, both tests pass and a full seven-suite
run is green: bare 38, then 29/13/82/66/27/16, 0 failed, all 7 `*_gate_sam` binaries confirmed executed (the
target count is itself a non-vacuity check at `run-gates-sam.sh:760`, `:778`).

**Two smaller findings from the same pass.** (a) Clippy on `fibmalloc-sam-tools --tests` is clean (exit 0),
and the new integration test passes standalone (1 ok, 0.03s). (b) The `fibmalloc-sam-tools` default-rustfmt
drift is still there (the line-26 `use bare::{...}` hunk) and it **predates** my edit: the pre-change blob has
the same single hunk at the same line, so `gate_fmt` (a non-fatal drift check, `run-gates-sam.sh:828`) was
already drifting on this file. I left it alone; a reformat belongs in its own deliberate commit (AGENTS
section 10), not drive-by noise on a one-line data change.

**Net against the prior claims.** Two of them were wrong and are now corrected here: (1) the RESIZE breadth
"no test for a failing grow" (11.12), and (2) "no gate exact-counts a new tests/ binary" (this section). Both
were asserted from reasoning about the gate rather than running it. The pattern is the same one AGENTS
section 1 and section 10 keep recording: a property you derive without executing the check is a guess about
the check, and this tree has now twice been bitten by exactly that in one cycle.

### 11.14 21:03Z - row 1 (allocate) B-half rested on two claims, and both measured false

After row 3 closed, the next tractable B gap was row 1 (`allocate`), which sat at `B ½` on the section 11.2
recorded reason: *"no level-1 matrix, no mutation sweep"*. That reason is two claims, and I went after them
separately rather than assuming the pair.

**"No level-1 matrix" was false when it was written.** `fibmalloc-core/tests/uc01_sizes_test.rs` is that
matrix: its own header says "UC-01 at level 1: the size-class table, drilled down from the scenario cases", and
it carries seven cases (full ladder aligned/disjoint/writable, the whole precise tier, edge triples on both
sides of every rung, the two refusals, page/direct extent+content, exact spacing, per-arm bucketing). It was
added at commit `328f220`, author date **01:57**, and last touched by `912f6f3` at 07:20. The 11.2 note that
cites its absence is timestamped **05:52**. So the file predates the claim by roughly three and a half hours;
the claim was wrong the moment it was written, not merely overtaken later. `git ls-files` confirms it is
tracked at library HEAD (`f830c44`), so the matrix is not a local artefact.

**"No mutation sweep" was genuinely true for the dispatch body.** This is the half that was real, and I checked
it the way 11.12 says to: by reading the generated catalogue, not by trusting the string match. Grep for the
body's own anchors over `mutate_rounds.rs` returns **zero** for every one of them - `if n == 0 {`,
`if n > (usize::MAX >> 1)`, `!self.boot()`, `state.small(cls, n)`, `state.whole(rank, n)`,
`state.dedicated(n)`, `CLASSES_BY_SIZE[`, `standby.is_some`, `cadence & 31`. A substring hit on
`if n < FIB_UNIT` and `FIB_DIRECT_LIMIT - FIB_DIAGNOSTIC` *does* exist at `mutate_rounds.rs:983`+, but reading
the enclosing round shows it is `temporal_key` (line 976), a different function with superficially similar
bounds code. Had I grepped the token and stopped there I would have recorded the same false "already covered"
that the substring match invites; the enclosing-function check is what separated coverage from coincidence.

**The round, and how it scored.** I added a hand-authored ALLOC round (`mutate_rounds_alloc.rs`, deliberately
outside the generated catalogue like RESIZE) with 14 behavioural mutants over the `allocate` body at
`arena.rs:6560`-`:6608`, scoped by signature, every one-line anchor measured unique in the span so none needs
an `occ`. The oracle battery is the four unit tests `--lib allocate_ cadence_` lists (verified: 4 run, 410
filtered, both filters OR correctly). First live sweep, debug runner: **killed=13 survived=1 bad=0 skipped=0
restored=yes**, baseline 4 ok, 100.7s (workspace commit `ed96672` carries the round + its static gate; no
library commit, no gitlink move).

The one survivor is `zero arm extent` - the single mutant labelled `equiv` - and it survived *exactly as
claimed*: it edits the arm where `n == 0`, so `Chunk { len: n }` and `Chunk::EMPTY` are the same value and no
input distinguishes them. Unlike the RESIZE lane (11.12), this round has **zero unlabelled survivors**, so
there is no GAP to close and no new test input to write. Two mutants were left unlabelled on purpose -
`boot guard polarity` and `rank truncates instead of rounding up` - precisely because deciding them needs an
argument about inputs, the kind of argument the RESIZE draft got wrong twice. Both came back **KILLED**. That
is the lesson paying off rather than costing anything: a pre-emptive `equiv` on either would have hidden a
real kill and turned a proof of coverage into an unfalsifiable claim.

**Rescoring.** Row 1 `B ½` -> `B ✓`: 63 -> 75. Mean over the 14 rows, computed on exact fractional gate values
(not the rounded display numbers): 31.25 -> **32.14** (display 31 % -> 32 %). No library code changed, so the
gitlink stays at `f830c44`; the round and its gate live in the workspace only.

**What this does not close.** E (the public entry point, D1-D4 owner decisions) is untouched, so row 1 is now
`✓ ✗ ✓ ✓`, still capped by entry, and improving B never closes E on its own. Row 2 (`free`) shares the same
recorded reason in 11.2 but I have **not** re-audited it independently this cycle - `pop`/`ts_pop` have their
own dispatch arms and their own test set, so the same two-claim split (is there a matrix? is there a sweep?
checked by reading, not by substring) has to be run on free before I move its score. That audit is the next
tractable B item.

**Gate results for this cycle, and one number carried forward wrong.** The static ALLOC gate is 7 passed
(`mutate_alloc_sam.rs`), clippy on `fibmalloc-sam-tools --tests` is clean, and after these records the prose
gates are green: bare 38, citation 30 (1 ignored), quote 66, exit 0. Two of my new workspace files
(`mutate_rounds_alloc.rs`, `mutate_alloc_sam.rs`) are under `fibmalloc-sam-tools/`, outside the bare sweep's
library-root set, so - unlike the row 3 integration binary in 11.13 - they need no `POST_CAPTURE_FILES`
declaration; that was verified by running the bare gate, not assumed. On the citation count: 11.13 records
"citation 29", but the gate file is byte-identical between `2640171` and here (`git diff` is empty, 31
`#[test]`, one `#[ignore]`, so 30 run), which means the 11.13 run was already passing 30 and the note
transcribed one low. Not worth rewriting 11.13 for; recorded here so the current figure has a source.

### 11.15 23:33Z - row 2 (free) B-half: the sweep claim was true, the matrix claim was half false

Row 2 (`free it`) sat at `B ½` on the section 11.2 recorded reason, the same two-part shape as rows 1 and 3:
*"no level-1 matrix, no mutation sweep"*. Row 1's two halves had both measured false (11.14), so I audited
this row's halves separately rather than assuming the pattern repeated. They did not. One half was true and
needed work; the other was a prior mislabel of mine that needed correcting.

**"No mutation sweep" was true, and I closed it.** Unlike row 1, where a matrix had already landed before the
absence note, here the sweep genuinely did not exist. I hand-authored the FREE round over `ArenaState::release`
and the `pop`/`ts_pop` wrappers (`fibmalloc-sam-tools/src/mutate_rounds_free.rs`), the third such round after
RESIZE and ALLOC and the first whose target has a wrapped signature (that is why `fn_span` was widened,
`ac9ebd3`). Thirty-five behavioural mutants, no compile-claimed arms.

**"No level-1 matrix" is true but the reason it was *stated* was partly my error.** A prior summary had
called `tests/uc_slice_test.rs` the row-2 level-1 matrix. It is not. Its own header describes it as "thin and
tall", one scenario per capability, and 11.4-11.6 records it as the level-0 slice. Measured against the file,
`uc_slice_test.rs` (`4a3306c`) carries thirteen `pop`/`ts_pop` assertions across eight UC cases (double-free,
foreign-free, null polarity, churn); that is real level-0 coverage, not a level-1 drill-down, and there is no
free-specific level-1 matrix file (allocate has `uc01_sizes_test.rs`, resize has `uc02_realloc_test.rs`, free
has none). So the README's "no level-1 matrix" claim stands. The correction matters because the wrong framing
had been used to argue breadth was already met.

**The sweep, first pass: `killed=24, survived=11, bad=0`.** Eleven survivors, no bad mutants. I did not label
them equivalences on the strength of surviving a run, because 11.11 records that the RESIZE lane labelled
two survivors `equiv` on "no input can kill this" arguments and both later had killing inputs. Instead each
survivor got a structural source proof or a gap test.

**Four proved equivalent, each on a structural fact, not an input argument.**
`scrub value dropped`: `_scrub` is assigned at `arena.rs:5265` and never read, a dead binding whose value is
unobservable. `size source flipped`: `Lengths::get` returns its `capacity` argument unconditionally in this
profile (`runs.rs:221`, the `__default_redzone == false` erasure), so both arms of the `cls` test denote the
same value, `r.capacity as usize`. `ts_pop null guard dropped`: dropping the guard routes `ts_pop(null)` into
`release(null)`, which returns `false` at `:5182` and writes no `ArenaState` field first, exactly what the
guard did; the sibling `pop null guard dropped` is *not* equivalent and was killed, because pop's guard returns
`true`, so the asymmetry lives in the two guards' constants (`:1095`/`:1115`), not in an input. `huge tombstone
dropped`: the tier-3 tombstone conjunct is dominated, taken earlier by the `:807` park branch for a live
unfrozen grant and nullified by the `&& !frozen` action gate at `:814` otherwise. Each proof is pinned by a
static test in `mutate_free_sam.rs` (`scrub_binding_is_still_dead_sam`,
`size_source_flip_is_equal_by_the_lengths_erasure_sam`,
`ts_pop_null_fallthrough_returns_false_but_pop_true_sam`,
`huge_tombstone_clause_is_dominated_by_park_and_frozen_gate_sam`), so a claim that stops holding fails
loudly rather than rotting into a comment.

**Seven were real gaps, each killed by a new dedicated test** in `fibmalloc-core/src/arena_test.rs`:
`release_refuses_an_interior_offset_within_a_classed_run` (slot index sign; this line said "dev-profile OOB
panic on the mutant", which 11.17 measured false: the bounds check is not a debug assertion and the kill
reproduces in release), `release_drops_a_frozen_retiring_direct_rather_than_parking_it`,
`release_drops_an_over_cap_direct_instead_of_caching_it`,
`release_clears_an_unclassed_temporal_memo_by_its_rank_key`,
`release_does_not_quarantine_a_frozen_retiring_whole_grant`,
`pop_parks_a_whole_grant_rather_than_quarantining_it`,
`ts_pop_quarantines_a_whole_grant_rather_than_parking_it`. One of these (the frozen whole-grant witness) first
panicked because I froze a still-tracked window; the fix was to call `untrack_window` before setting `frozen`,
which is what the real freeze protocol does and what the `tracked == !frozen` debug invariant demands. The test
was wrong, not the code.

**Re-sweep: `killed=31, survived=4, bad=0, skipped=0, restored=yes`,** and the four survivors are exactly the
four labelled equivalences, zero unlabelled survivors. `arena.rs` carries no mutation marker after the run.
The full library suite is 421 passed with the new tests; the static FREE gate is 11 passed; the whole
`fibmalloc-sam-tools` suite is clean across all sixteen binaries with no failures after I formatted my three
owned files to the workspace edition (the residual crate `gate_fmt` drift is the pre-existing `lib.rs` module
reorder and `mutate_alloc_sam.rs`, neither touched this round, both non-fatal per 11.9).

**Row 2 clears `B ½` to `B ✓`, score 63 to 75, capability mean 32.14 to 33.04 (about 33 %),** on the same basis
row 4 used: a mutation sweep plus named unit tests, with the arm's guard exits each witnessed, and no level-1
matrix. That is honest about what row 2 does and does not have: the level-0 slice, the release_/pop_ unit
battery (47 `release_`, 58 `pop_`-substring), and a sweep whose only survivors are provable equivalences.

### 11.16 01:22Z - the first full pipeline run caught a clippy error I had missed, and why

11.5 records that `run-gates-sam.sh` (the four-profile pipeline) had never been run on this code by me. After
row 2 landed I ran it, and it failed: `clippy=101 clippy_cold=101`. The stage was then `mitts clippy --workspace
--all-targets -D warnings`, run from `rs-fibmalloc`, so its scope is the `fibmalloc-core` **test target**. The
error was in the gap tests I added at `e2eaf84`: the `assert!(d.capacity as usize > ...)` in
`release_drops_an_over_cap_direct_instead_of_caching_it`, where `capacity` is already `usize`, so
`unnecessary_cast` is a hard error under `-D warnings`. Three sibling asserts I added also exceeded
`max_width=100` and left `cargo fmt -p fibmalloc-core` reporting drift.

**My verification had been the wrong scope, not a false claim in the repo.** 11.15 says the library suite is
421 passed and the tools suite is clean, and both are true; 11.15 never says clippy is clean. The overstatement
was in my chat summary: I ran `cargo clippy -p fibmalloc-sam-tools --tests`, got a clean finish, and reported
"clippy clean". But the gate that matters is workspace `--all-targets`, and the one crate whose test target the
gate actually lints for `-D warnings` (`fibmalloc-core`) is the one I had not linted. A green on a subset of
targets is a green on that subset. This is the same failure class 11.10 named for the RESIZE oracle, reached
from the other side: the check I trusted was narrower than the property it stood in for. Fix at library
`87b327c` (drop the cast, run the project's own `cargo fmt -p fibmalloc-core`, which reads
`rs-fibmalloc/rustfmt.toml` with `use_small_heuristics = "Max"`); re-landed on the library board with the
**full path** string, which is the other defect this session found.

**Board hygiene: adopt and land with the identical path string, or the row leaks.** I had adopted
`arena_test.rs` (basename) at 22:09 but landed `fibmalloc-core/src/arena_test.rs` (full path) at 23:46; the
land's `do_release` does an exact `awk` match on the table, so it removed 0 rows and left a stale claim that
`list` showed as `claims=1` an hour later. The land itself was correct (the commit is real and pushed), only
the ledger row was orphaned. Cleared it with an explicit `release arena_test.rs` (removed=1), then acquired and
landed the fix by full path, confirming `list` reports `no claims held` afterward. The rule the board assumes
but does not enforce: the path you pass to `acquire` and to `land` must be byte-identical.

**Re-run after the fix: the whole pipeline is green, first time it has ever fully passed.** Fatal fields all
zero, no `assertions=FAILED` suffix: `test=0 clippy=0 clippy_cold=0 release=0 linker=0 doc=0 features=0
footprint=0 banner=0 citations=0 (5111 checked) bare=0 (9244 in 57 files) orphan=0 pins=0 coordination=0
gate_tests=0 (300 passed) gate_clippy=0`. Two fields stay non-zero by design and are not failures: `fmt` is the
library fmt now clean at 0, and `gate_fmt=1` is the pre-existing tools-crate `lib.rs` reorder plus
`mutate_alloc_sam.rs` drift (11.9 records both as deliberately left, non-fatal). `stale_lanes=2` is
informational, not the coordination `VIOLATION` (that needs `collisions>0`, which is 0): it is two old detached
sweep worktrees (`mutate-head-sam` 113 behind, `mutate-verify-sam` 114 behind) left from earlier rounds, not
live claims. Library pushed `87b327c`, workspace gitlink bumped `03f0c74`, both synced, both boards drained.

### 11.17 02:08Z - the FREE sweep re-run under release, and a wrapper that should never have been the mechanism

11.16 left one thread open: `killed=31 survived=4 bad=0` was measured in the default `test` profile, and one of
the seven gap kills was annotated as resting on a dev-only out-of-bounds panic. Since 11.11 had just shown a
RESIZE "dev-profile fact" annotation measured false, the annotation was a liability either way: correct and
unproven, or wrong. So the round was re-swept under release.

**Result: identical, mutant for mutant.** `killed=31, survived=4, bad=0, skipped=0, restored=yes`,
`equivalences asserted: 4`, baseline 58 ok, `profile: release`. Not compared by totals: both logs were parsed
into per-name tables and diffed, giving 35 rows on each side, 35 matching verdicts, no row present in one and
missing from the other. `arena.rs` came back byte-identical (md5 `20312f1539cb925456081d5e426caa45` before and
after, plus the harness's own `restored=yes`), no `// mutated:` marker left. The library tree was clean at
`87b327c` when the sweep finished; the only library change since is the `arena_test.rs` doc note below.
The four `[equiv]` labels hold under release too, so none of them was a dev-only survival; they are equivalences
by construction, which is the stronger claim, and the measurement is consistent with it.

**The falsified annotation, and the mechanism.** `slot index sign dropped` removes the `i < 0 ||` guard, so
`index`'s -1 sentinel becomes `usize::MAX` and reaches `self.live[slot]` in `Run::has`. The note said that was a
dev-profile panic. It is not, and the reason is structural: `live` is `[AtomicU8; RUN_SLOTS]` (`runs.rs:301`),
and a Rust **array bounds check is not a `debug_assert!`**. It is emitted in every profile unless something passes
`-C bounds-checks=off`, and this tree passes it nowhere (checked in both `.cargo/config.toml` files, both
`Cargo.toml` profiles, and every script). Confirmed from the artifact rather than from the language rule: the
release test binary carries the `index out of bounds` panic strings, and the release sweep names
`release_refuses_an_interior_offset_within_a_classed_run` as the killing test instead of reporting an aborted
process. RESIZE 11.11 differed in exactly this way; `grow: null fresh unchecked` died by SIGSEGV under release
with no summary line, so the harness could only say `test process aborted`. Here the evidence is the same in both
profiles, so the difference the RESIZE run exposed does not arise. Same lesson though, and it is the one worth
keeping: both rounds had claimed a dev-only kill, and in both cases the kill was profile-independent. The claim
was cheap to check and nobody had checked it. The `arena_test.rs` doc note that carried the claim is corrected in
the library commit this section describes.

**One real gap in the harness, now closed in-tree.** 11.11's release re-run used `FIBMALLOC_MUTATE_CMD` pointed
at a shell wrapper that appended `--release`. That wrapper was never committed; the only copy was
`$SCRATCH/cargo-release-sam.sh`, and scratch is disposable, so the recorded RESIZE release numbers were not
reproducible from the tree. It also ran a `.sh` through the engine's own program slot, which is the shape
AGENTS section 2 forbids, and it worked only because the wrapper dropped the leading `test` argument. The
mechanism now lives in the engine: `FIBMALLOC_MUTATE_PROFILE` (`profile_from_env`, `profile_args`), read by
`Runner::default` into `extra`, plus `Runner::profile()`, `Backend::profile_note()`, and
`Report::profile_note`/`profile_line`, so every live report prints the profile it measured. `release` maps to
`--release`, an unknown name to `--profile <name>` for a `[profile.NAME]` with `inherits`, and `dev`/`test`/unset
to no argument at all, which is what every sweep in this repo has been. Three gate tests cover it
(`profile_args_map_names_to_runner_flags_sam`, `runner_profile_reads_back_its_own_args_sam`,
`report_carries_profile_and_dry_run_does_not_sam`); the last also asserts `dry_run` leaves the field empty, since
a dry run compiles nothing and must not claim a profile. The command, now reproducible by anyone:
`FIBMALLOC_MUTATE_FULL=1 FIBMALLOC_MUTATE_ROUND=free FIBMALLOC_MUTATE_PROFILE=release cargo test -p
fibmalloc-sam-tools --test mutate_free_sam free_full_sweep_sam`. Cost: 861 s for 35 mutants on this board, vs
248 s for the same sweep in dev, so a release re-sweep is roughly 3.5x and worth it once per round, not per edit.

**One open detail in the harness's own reporting.** Two rows state one more failing test than they list names
for, in dev only: `owner guard always refuses` (30 claimed / 29 listed) and `persistent early return` (9 / 8).
Under release both agree (29/29, 8/8). The listed names are the same set either way, so which tests catch the
mutant is not profile-dependent, and no verdict is affected. The count and the names come from different readers
(`test_result_re` sums `test result:` lines, `failed_line_re` collects `^test NAME ... FAILED` lines), so the
explanation has to be one reader seeing a failure the other did not. A process dying by signal is the obvious
candidate, and RESIZE saw the mirror image of it, but I did not verify that, and I am not writing it down as a
cause. Pinning it needs the raw per-mutant output, which the sweep does not keep, plus a name-level filter, which
`SweepOptions.names` has but `options_from_env` never populates. Filed as a harness detail, not a finding about
the allocator.

**The 11.16 lesson fired again on the way, and this time it was worth the repeat.** My first gate-scope clippy
run on the tools crate found one error: `unnecessary_to_owned` on
`rel.args(&["release_".into()]).contains(&"--release".to_string())`, in the profile test I had added twenty
minutes earlier, under the same `mitts`-shaped invocation (the former wrapper) I had previously satisfied myself with at dev scope.
It also only appeared in `--all-targets`, because the offending line is in an integration test target, which is
why a library-side clippy run could never have shown it. Two things follow, and the second is the useful one: a
lesson written down is not a lesson applied, and re-running the check after a formatting pass is not optional -
my first clean run linted the bytes *before* I re-ran rustfmt, so I had to run it a third time to certify what
actually gets committed. `cargo clippy --release --manifest-path fibmalloc-sam-tools/Cargo.toml --all-targets
-D warnings` in a cold target dir is now the recorded command for this crate.

**A citation hole the gates do not cover.** `mutate_rounds_free.rs` and `mutate_rounds_alloc.rs` both cited
`Runner::default` as `mutate.rs:1410`-`:1411`. That range falls inside `Session::write`, not `Runner::default`, and
it was wrong at HEAD too, so the reference was already stale when it was written; my own edit then moved the
target further away. The citation screen never fails on this, and I want the reason recorded accurately because my
first draft of this paragraph had it wrong. It is not that `mutate.rs` is invisible: the screen resolves it, and
`Repo::open` deliberately wires the sibling tools crate in (via `TOOLS_DIR`), which is what puts
`fibmalloc-sam-tools/src` in the scanned set. The ref resolves, the file is long enough
that 1410 is in range, and the cited lines simply contain none of the anchor identifiers, which is
`Kind::AnchorMiss` - and `is_soft` classifies `AnchorMiss`, `Unvendored`, and `External` as "reported and counted
but never a failure on its own", while only `OutOfRange`, `Unresolved`, and `ReversedRange` are hard. The
evidence is the delta, not my reading of the code: `anchor_miss` fell **770 -> 768** between the run before those
two refs were removed and the run after, while `out_of_range=0`, `unresolved=0`, `unvendored=136` and `hard=0`
were unchanged. So a wrong-but-in-range line number is a soft count here, and with 768 of them a new one is
undetectable by eye. Both refs now name `Runner::default` without a coordinate, which cannot go stale.
Practical rule: inside the tools crate, cite a symbol, not a line.

### 11.18 05:00Z - the count-versus-names gap was a libtest annotation the harness could not see

11.17 left that as "an open detail in the harness's own reporting" with a candidate cause (a process dying by
signal) that I had explicitly *not* verified. It was wrong, and pinning it was worth an hour because the same
blind spot reaches the verdict logic, not only the prose.

**How it was pinned, without new features.** The sweep keeps no per-mutant raw output and `options_from_env` never
populates `SweepOptions.names`, so 11.17 concluded that reproducing it needed harness work. It did not: both
mutants are one-byte edits, so I took the library board, applied each edit by hand to `arena.rs`, and ran the same
dev battery shape of the time (`mitts test -p fibmalloc-core --lib -- release_ pop_`, the former wrapper) capturing the raw output. `arena.rs` was
restored from a saved baseline and md5-confirmed at `20312f1539cb925456081d5e426caa45`, matching the certified
copy, and a clean baseline run confirmed the tree was whole again.

**Then I moved the evidence, because I had made it disposable.** The capture first went to two scratch logs. 11.17
records this exact failure: 11.11's release re-run used `FIBMALLOC_MUTATE_CMD` pointed at a wrapper whose only copy
was `$SCRATCH/cargo-release-sam.sh`, "and scratch is disposable, so the recorded RESIZE release numbers were not
reproducible from the tree." I wrote that sentence and then produced numbers that could only be re-checked from
scratch. Both logs are now tracked, at
`fibmalloc-sam-tools/tests/data/mutate-ownerguard-dev-sam.log` and
`fibmalloc-sam-tools/tests/data/mutate-persistent-dev-sam.log`, with the absolute build root replaced by the literal
`REPO`. That substitution is my convention, not an existing one; the four logs already in `tests/data/` carry no
`/home/fedora` path because none of them is a verbatim capture (`quote-full-sam.log` is a hand-authored oracle with a
provenance header, `bare-shell-sam.log` records `check-bare-citations` verdicts against repo-relative paths).
The substitution changes only the prefix: applying `s|…/rs-fibmalloc-wrkspc/rs-fibmalloc|REPO|g` to the scratch
originals (md5 `d2a748ab…`, `89f81fb3…`) reproduces the tracked bytes with a zero-line diff, and the tracked copies
hash differently (`1664107f…`, `4e626f24…`) for that reason alone.
`captured_dev_logs_now_name_every_test_they_count_sam`
reads those files and asserts the invariant the report violated: 30 and 9 names, the annotated test present, and
`classify_output`'s own detail string agreeing with its list. It also asserts the *old* pattern finds fewer names in
those bytes, which is what keeps the test honest: if a future libtest stops emitting the annotation slot, the logs
stop reproducing the bug and the test says so instead of passing on text that exercises nothing.

**The cause.** libtest puts an annotation between the name and the dots for a `#[should_panic]` test. It prints
`test NAME - should panic ... FAILED`. `failed_line_re` was anchored on `^test (\S+) \.\.\. FAILED`, so it skipped
those lines. The count and the names come from two different readers, `test_result_re` summing the summary lines
versus `failed_line_re` collecting the per-test lines, which is why a row could say `30 test(s) failed` and then
list 29 names. Measured on the captured bytes with `rg`: old pattern 29, new pattern 30, summary 30. Same for
`persistent early return`, 8 versus 9 against a summary of 9. The dropped test in both cases is
`release_refuses_a_cache_bin_outside_the_array`, which carries `#[cfg_attr(debug_assertions, should_panic)]`, so
the annotated FAILED line only appears in dev. That is the whole profile asymmetry: not a different set of tests
catching the mutant, only a different set of lines being *legible*.

**Why no recorded verdict was at risk, and why that is luck rather than safety.** `mask_against_baseline` returns
early when the baseline holds no failing names, and both sweeps ran clean (`baseline: SURVIVED (tests ran, 58 ok)`,
zero pre-existing failures, zero MASKED rows in either log), so masking was inert and the counts could not have
moved a status. But `failing_tests` feeds the baseline too, via `read_baseline`, and `Status::Masked` is not a kill.
On a tree that already failed one plain test, a mutant whose only *new* failure was annotated would have produced
an empty `fresh` and been graded `Masked`. That is *not* silent - `Report::text` prints a `MASKED name : detail`
line, `sweep` tallies it into `report.masked` and flags the row `BASELINE`, and the doc comment on
`mask_against_baseline` was accurate here where my prose was not. The damage is subtler than invisibility: `is_kill`
matches only the four Killed variants, so a mutant genuinely caught by an annotated test scores as *not killed*,
and a row can read BASELINE when the honest answer is KILLED. It would have been visible as a label and wrong as a
verdict. The fix matters for the next round, not this one. Worth noting the shape of that error: the claim went
into commit df762b9's message as "proved nothing, with no signal in the report", and into three prose drafts as
"invisibly" / "on invisible evidence", all of it written before I had opened the reporting code. The commit message
is the one that shipped unqualified; each of the three had the correction in place before it landed, and reading
them back to find out which had really gone out wrong produced two more misstatements in this very paragraph. The
under-crediting version is less dramatic and is the one that is true.

**The fix** is one regex, `^test (\S+)(?: - [^\n]+?)? \.\.\. FAILED`, tolerant of the slot, with the name captured
bare so baseline equality still matches. Two things I checked rather than assumed. The slot is delimited by a
newline, not a dot: a scratch probe showed `#[ignore]` does *not* use that slot at all (it prints
`test NAME ... ignored, reason. with a period`, reason after the status), so the earlier draft's claim that
`ignore` shares the annotation shape was false and is corrected. And the corpus logs contain exactly one slot
value, ` - should panic`. `annotated_failure_lines_are_not_invisible_to_the_name_list_sam` asserts the annotated
FAILED line is listed, an annotated pass and an ignore are not, the name comes back bare, period-bearing
annotation text still yields the name, and a dirty baseline plus a new annotated failure stays KILLED rather than
MASKED. That test caught a bug in itself first: the canned libtest output was written with `\`-continuations and
no `\n`, so Rust joined it into one line and the assertion saw zero names. A test that passes for the wrong reason
is the 11.16 failure mode inside the gate.

11.17's own warning then fired on me. Adding the doc comment and test shifted `mutate.rs` by ~168 lines, which made
the live `mutate.rs:2473` in `AGENTS.md` and `mutate.rs:1420` in STATE point at a closing brace and a blank line.
Both are now symbol citations (`full_sweeps_enabled()`, `Runner::args`). The `1410` reference inside 11.17's
write-up of *this* bug is left as a line number on purpose: it is describing the stale range that existed then,
which is history, not a pointer to follow. Worth knowing where the corpus ends, since it is narrower than "the
repo": `repo::root()` is the tools crate's parent, the library checkout, so the three workspace-root prose files
are never scanned - wolf's `bare-citation-sam.sh` finds them via `git -C "$PROJECT_DIR/.." ls-files`, the Rust
screen does not.

**Process: the board's one-file rule was producing the failure the board exists to prevent.** `mutate.rs`, its
gate test, and three prose files are one change; the rule let me hold one of them, so I *did* edit the test file
before I could claim it. The user removed the constraint ("let's take it away... one worker may hold the ball, the
right to edit a set of files"), then raised the commit ceiling from 3 to a default of 1000, capped at 1000. Now:
one lane holds the ball and may extend it to a set (`SET_MAX`), any other lane is denied while it is held, and
`land` still demands a `--sweep` reason past `LAND_MAX_FILES`. Serialisation moved from per-file to per-lane, which
is strictly stronger against the collision that actually happened. `scripts/locks-sam-test-sam.sh` is new and
durable, 38 assertions (33 at first writing, +5 when the land check below was found; 42 after 11.18's land fix added
section 14 and rewrote section 11), self-contained in a temp repo; it found that the bare-invocation help was `sed -n '22,34p'`
a hardcoded range into the file I was editing, so my own header growth had silently turned `--help` into prose.
Now marker-based. It also found the sweep-wedge risk: naively the ball rule lets a late claimer block a lease
holder's next file, so the holder checks exact paths instead. `board_num` clamps and rejects junk because both
bounds feed `[ -gt ]`, where a parse error exits non-zero and reads as "not over the limit", disabling the guard.
See library `fibmalloc-phase4-ordering-sam.md` lesson 31.

**A second board hole, found while landing this.** `land` checked that HEAD touched the path but not that the path
still equalled HEAD, so a lane can land against an earlier commit that happens to name the file while newer edits
to it sit uncommitted. I did exactly that to `AGENTS.md`: landed at `ab914d4`, corrected the same file twice, landed
again. Two history entries, one of them certifying a version that was no longer the one being released. The fix
refuses a land whose path differs from the named commit (dirty or staged), and leaves `release` permissive,
because abandoning a claim with dirt in the tree is legitimate and blocking it would push lanes to discard work
rather than announce it. The suite found two things about my own fixture first: the cleanliness branch is
unreachable unless HEAD already names the path, so the fixture needs a real content change, and deliberate dirt has
to be restored before the lease block since a lease is granted only on a clean tree. Both failures were mine, not
the code's, which is the normal outcome when a test is written before the behaviour is read.

**Two more, invented the same way, in the paragraph about not trusting recalled specifics.** I wrote that
`AGENTS.md` cited `mutate.rs:1420`. It does not, and never did: `git log -S'1420' -- AGENTS.md` is empty. The real
citation was ``mutate.rs:1421`-`:1422``, and `0117b9e` converted it to a symbol, so no `mutate.rs` line number
survives in that file. I mangled digits I had read minutes earlier, which is the `1636` error again (that one lives
in `docs-sam/team-file-status-sam.md`, not in STATE, so even my pointer to it was loose). Then I added that
`AGENTS.md` keeps exactly one line citation, for the `;` rule. `rg` finds a dozen-plus across `arena.rs`, `va.rs`,
`region.rs`, `run-gates-sam.sh` and others, and the `;` bullet cites no file and no line at all. Four wrong
statements in two paragraphs: `1420` invented, "exactly one line citation" invented, a pointer to the `1636` error
that named the wrong file, and a first draft of the paragraph above that credited 11.11 with the lesson while the
sentence is 11.17's - accurate only after both halves were put back together, since 11.11 ran the sweep through the
wrapper and 11.17 recorded why that made the numbers unreproducible. Each was caught the same way and cost one
command: run it instead of describing it. The AGENTS bullet this section produced deliberately avoids a count, and
this paragraph says "a dozen-plus" rather than a number, because writing the bullet added a citation and turned my
own "fifteen" into a stale claim one edit later. A count in prose about not trusting counts was the last trap here.

**A landed contradiction, found while editing the round note.** `mutate_rounds_free.rs` said the reproduction applied
the one-byte change "to a scratch copy of `arena.rs`", which contradicts this section and is the false one. The
battery is a `cargo test` invocation and its own log reports its build root as
`…/rs-fibmalloc-wrkspc/rs-fibmalloc/target/debug`, so the mutant had to be in the tracked source tree for the binary
to contain it. The scratch directory holds `arena-baseline-sam.rs` at exactly md5 `20312f1539cb925456081d5e426caa45`,
the name and content the account above implies; I hashed it rather than recalling it. So the note had the
mechanism wrong in the reassuring direction: I edited the real file, took the library board for it, and restored it,
rather than damaging nothing at all. `mutate_rounds_free.rs` carries both its tracked-log pointer and this
contradiction's removal in one commit (e0e40cb), and it is worth stating plainly because a wrong claim about *where a
mutation happened* is the kind of detail that makes a later reader distrust the numbers.

**The evidence move then surfaced a third board hole, by hitting it.** The attribution guard written above named HEAD
and verified HEAD touched the path, so committing a batch in logical groups made every group but the newest
unlandable. `mutate.rs` (429f97b) and `AGENTS.md` (2bfcbf1) both hit it once a later group was committed. `AGENTS.md`
is the one the ledger proves: `RELEASE dromedary AGENTS.md removed=1` at 06:03:45Z with no LAND beside it, a real gap
of about seven minutes before the fix let it land at its own commit. The script edit was on disk from 06:06:49Z and
e25256c was not committed until 06:11:12Z, so the repair ran against an uncommitted working-tree fix, which is worth
saying because it is the ordering a reader would otherwise assume the other way. A *refused* land writes nothing at
all, which is why the blocked `mutate.rs` attempts leave no trace; its only evidence is that the land at 429f97b
shows up at 06:10:54, nearly eighteen minutes after the commit.

The remedy was `release`, and the reason it is bad for the record is subtler than I first wrote it, so here is the
version I checked rather than the one I guessed. `do_land` calls `do_release` before writing its LAND line, so a
RELEASE line is not by itself a mark of abandonment. Every landing in this history is preceded by one: 85 LANDs among
100 RELEASEs on the workspace board. Of the 15 RELEASEs with no LAND at the same timestamp, 11 name a path with
`removed=1` and are real drops, and 4 are `removed=0`, releasing something not held, which still logs. So the ledger
can distinguish certified from abandoned, but only by pairing on timestamp and reading the count, not by the verb.
I had written that a release "reads *lane dropped its claim*", and that phrasing appears nowhere in the script or the
log: invented, and invented inside a section whose subject is not inventing things. The real risk is narrower and still
worth the fix: a lane pushed to `release` by an unlandable path produces a lone `RELEASE removed=1`, which is the same
shape as genuine abandonment, so the distinction survives only if the reader does the pairing. The fix removes the
pressure that produces the ambiguous shape.

Fixed in the library at e25256c. `rev` is now
`git log -1 --format=%H -- "$path"`, the last commit that touched the path, falling back to HEAD only when there is no
history, which is the untracked case. The relaxation is safe for a reason worth stating rather than assuming: the
named commit contains the path by construction, the cleanliness check still proves the path equals the working tree,
and no commit after the last toucher can have touched the path, so the path equals the named commit's version. The
check that *was* being made, "HEAD is the commit that landed this file," is given up knowingly. And what attribution
was never doing, which my commit message initially claimed before I tested it: preventing batching. One commit spanning
ten files still passes attribution for all ten, because that commit does contain each of the ten paths; if anything
the fix makes quiet batching marginally easier, since all ten now name the same commit instead of nine being refused.
`LAND_MAX_FILES` plus its recorded `--sweep` reason is the batching guard, and the code comment says that at the point
where the opposite claim would be tempting.

Suite went 38 assertions to 42 (`pass=42 fail=0`). Section 11 had to be rewritten rather than extended, which is the
more instructive part: it asserted that landing a tracked file whose newest commit did not name it prints `does not
touch`, and that is exactly the behaviour being removed, so a passing test had become a test of the bug. It now covers
an untracked path, where there is no commit to name and last-toucher selection genuinely cannot help. Section 14 is
new and lands a file whose commit is not HEAD, greps the LAND line out of `$(git rev-parse --git-common-dir)
/fiblocks-sam/history.log`, and asserts the recorded hash is the file's own commit rather than HEAD. Full hash on
purpose: `git rev-parse --short` width varies, so a message-based assertion would break on an unrelated reword. Then
it re-claims, dirties the file while HEAD is elsewhere, and asserts the land still refuses and still keeps the claim.
`git log -1 -- path` also simplifies history, which mattered enough to check rather than read about, because
`git show --name-only` prints nothing for a merge and a merge returned as last toucher would make every such path
unlandable. A throwaway repo with a `--no-ff -X ours` merge returned the ordinary parent commit with one parent and a
non-empty file list, so no special case was added. Verified live by landing `AGENTS.md` at 2bfcbf1 and `mutate.rs` at
429f97b, the two files the old rule had blocked; `AGENTS.md` section 6 now documents the rule instead of the old one.

**One thing this session proved about the size rule without meaning to.** `LAND_MAX_FILES` counts files, not lines. My
lesson 32 commit is 30 lines in one file and passed with no `--sweep`, so the 30-line ceiling is enforced by judgement
and by nothing on the board. It is the mirror image of the ceiling itself, which counts files and ignores lines. A
limit that guards the dimension the other one ignores is not a ceiling on the risk, it is a ceiling on one axis of
it. Not fixed: the knob exists because the ball made wide batches impossible, and treating a one-file 30-line commit
as a violation would only train lanes to reach for `--sweep` until the reason stops meaning anything. Recorded so
nobody cites the limit as though it bounded commit size.

## 12. Addendum 23:35Z - the register learns about upstream, and bare coordinates become capacity-checked

Two follow-ups from the migration, both landed, plus one accident worth writing down because it is a mechanism and
not a mistake.

**The register did not know upstream existed.** `register::Roots::discover` returned only the library and workspace
roots, while `citation` and `bare` both walked to `fibmalloc-upstream-sam` (which sits at the session root, beside
`davidmarceau-projects-sam`, not inside the workspace). Consequence: 88 coordinates into upstream headers were
counted `coord_unverified`, which is the same counter the register used for names that do not exist anywhere. Now
both tools call one `citation::find_upstream`, and `check` reports `coord_verified` separately.

**Bare continuation coordinates were attributed by recency, and recency is wrong.** `last_file` carried the most
recently cited name, so in prose that cites `arena.hpp` and then `fib_runs.hpp:308-315` before a bare `:859`, the
bare row inherited `fib_runs.hpp`. That file is 322 lines, so the register asserted an impossible coordinate and
`coord_out_of_range` stayed 0, because a file the tool cannot see is never range-checked. A soft count going down was
hiding the finding, not reporting it. `register::target_from_stack` now walks the authored names newest-first and
takes the first whose line count can hold the number; an invisible name still counts as capable (so a synthetic test
root reproduces the old behaviour exactly), and if no cited name can hold it the most recent name is kept rather than
re-pointing at an unrelated big file. The oracle is passed in as a closure: `migrate_file_caps` /
`migrate_code_line_caps` carry it, and the plain entry points delegate with a caps-free closure, so existing callers
and the whole existing suite keep their behaviour unchanged.

**Measured, and the accounting closes twice.** Regenerated from the pristine pre-migration tree (`git archive
d2f70bc`, the commit before the migration, extracted to a scratch root with `FIBMALLOC_WORKSPACE` exported):
files_read=20, files_changed=15, lines_rewritten=2443, coords=3378, ambiguous_bare=5 - which reproduces the certified
migration line for line, so the repair did not change what the migration did, only where bare rows point. Against the
landed register: 2994 of 3378 rows identical, 384 moved one-for-one. An independent capacity census says all 384
moves are justified: 0 rows whose old target could hold the line were moved, 0 rows moved to a target too small for
the line. 356 rows became verifiable, 28 became honestly invisible (15 `memory/mmap_bits.hpp`, 12 `mman.hpp`, 1
`runs.hpp`). Final `check`: entries=2760 coords=3378 violations=0 left=0 macro_in_sync=true attached=true,
coord_verified=3253, coord_out_of_range=0, coord_anchor_miss=4 (from 388), coord_unverified=116 (from 88),
coord_unresolved=5. 3253+4+116+5 = 3378. Attribution moved, prose did not: 20 of 21 regenerated sources are
byte-identical to the tree, the macro surface differs on exactly 384 lines and holds 67354 lines either side, the
register document holds 14383 lines and 2760 entries either side.

**`build` rewrites the register document, not only the macros.** `refresh` runs for both `migrate` and `build`, so a
transplanted document is not final until a `build` round-trips it. That round trip found a real grouping bug:
`parse_register` closed an entry when the next `###` appeared and attached it to whatever heading was current then,
so a section holding exactly one entry was rendered under the *following* section and its heading disappeared (15
sections became 14, `fibmalloc-abi/src/lib.rs` lost its entry). Fixed by remembering the heading an entry opened
under. The test is `selftest_a_single_entry_section_survives_a_render_round_trip_sam`, and its mutation is the one
line that caused the bug (group on the current heading again), verified to turn the test red and nothing else.

**The accident, because the mechanism generalises.** `register::workspace_root` falls back to
`option_env!("CARGO_MANIFEST_DIR")`, a compile-time constant, so a `target/` directory copied into a scratch tree
still points at the workspace it was built in. Running `reset --force` from a scratch copy emptied the real
`citation-register-sam/register-sam.md`. It was fully recoverable by `git checkout --` because the register is
tracked - which is the argument for tracking it. Two corollaries: an empty `FIBMALLOC_WORKSPACE=` is not "unset" (it
yields a relative root, upstream is not found, and `check` then reports the no-upstream counters as if they were real,
which is where a bogus 1272 came from), and a pristine scratch tree reporting `files_changed=0` was this bug, not a
dead rule. Fix: build in the scratch tree, or export `FIBMALLOC_WORKSPACE`, and checksum the real register before any
scratch run. Written up as sections 15 and 16 of `AGENTS.md`.

**Verification, workspace root and library root, cargo only, after the final fmt/build/transplant.** Full tools suite
`cargo test -p fibmalloc-sam-tools`: **359 passed / 0 failed / 2 ignored across 19 binaries**, which includes
`gate_drift_against_head_sam` passing against the README insert (it appends after line 141, so no cited line moved).
Per-target, all 0 failed: register_gate_sam 15, citation_gate_sam 31 (+1 ignored), quote_gate_sam 86 (+1 ignored),
runner_gate_sam 27, bare_gate_sam 39. The new capacity tests are
`selftest_a_bare_coordinate_skips_a_file_too_small_for_the_number_sam`,
`selftest_a_bare_coordinate_a_file_can_hold_is_not_moved_sam`,
`selftest_an_invisible_file_behaves_like_the_old_most_recent_rule_sam`,
`selftest_no_capable_file_keeps_the_most_recent_name_rather_than_inventing_one_sam`, and
`selftest_a_single_entry_section_survives_a_render_round_trip_sam`. Library: `cargo test -p fibmalloc-core --lib` 422
passed / 0 failed, and `cargo test -p fibmalloc-core` (all targets) **470 passed / 0 failed / 1 ignored**. The 471
total is not a surprise to be narrated, it is checked: `#[test]`/`#[rstest]` attributes per tracked tree give 462 at
`37a733a`, 470 at `3335484`, 471 at HEAD, and 470 passed + 1 ignored = 471 at HEAD, so attributes still stand in for
the compiled set exactly. The board's earlier 461/455 pair was true of `37a733a`; the tracked deltas are +8 attributes
between `37a733a` and `3335484` and +1 between `3335484` and `7a802d7`, which is all this paragraph claims, because
`3335484`'s subject says "the 20 reachable zero-entry public trait impls" and that is a count of impls entered, not of
tests added - reading a commit subject as a test count is the same invention this section is about. **My first draft of this line said 465, carried over from a
session summary rather than a run - the same stale-count failure `AGENTS.md` section 10 is about, caught here by
summing the per-binary `test result` lines instead of trusting the headline.** fmt drift: `cargo fmt --all -- --check`
from the library root reports exactly the accepted 14 blocks, distributed 6 in `arena_test.rs`, 7 in `config.rs`, 1 in
`gate.rs`, and nothing in the generated register module. `cargo clippy --workspace --all-targets -- -D warnings` exit
0. Citation screen `hard=0 soft=720`, quote screen `out_of_range=0` (4301 citations, 262 spans, 18 mismatches), bare
screen 59 files / 5497 citations / 0 range failures. (First draft quoted `hard=0` from a `tail -1` of the citation
binary, which prints a work-count line rather than the summary. The summary row is the `hard=` / `soft=` line, and
that is what is quoted now.)

README and the register: added, then moved out at the owner's instruction.
The section first went into `rs-fibmalloc/README.md` as `## Citations and the register`, inserted at what was HEAD
line 142 (`## License`) so inbound citations to lines 25, 26 and 36 stayed put, growing the file 149 -> 188. **The
owner then restated the policy this session had been missing: a README carries how to use the library, how to test
it, and the progress dashboard - and nothing else, no citation material and no coordinates.** So the section is
removed again, so the only change left against `7a802d7` is one doc-table row (line 140) that lists the new evidence
file, edited **in place** so the file still holds 149 lines and the inbound citations to lines 25, 26 and 36 cannot
move. Verified with `git diff 7a802d7 -- README.md`, which prints exactly that one hunk - not by counting. Its
substance now lives in `docs-sam/citation-runs-sam.md`, appended after the
last existing line (398 -> **426**) so the one inbound line citation into that file at `:196` stays valid.

The same rule caught a second violation that predates this session: the workspace README's dashboard carried three
coordinates (`region.rs:431`, `arena.rs:2313`, `config.rs:402`) plus a bare `:1185`-`:1217` range in the evidence
columns of rows 3 and 4. Those columns also caused the tall-row rendering the owner had asked about. Both are fixed
by the same move: the table is seven columns, and the evidence text went verbatim into a new dedicated file,
`docs-sam/fibmalloc-progress-evidence-sam.md` (**65** lines, stamped, linked from the library README's doc table
in place so that file still holds 149). Workspace README 121 -> **120** lines, with **zero** coordinates and zero
bare `:NN` continuations, confirmed by `rg -o '[A-Za-z0-9_.-]+\.(rs|md|hpp|py|sh|toml):[0-9]+'` returning no
match on both READMEs.

Moving prose out of the workspace README into `docs-sam` changed what the screens can see, and it found two real
defects that had been hiding. Out of corpus, the coordinates were unchecked; in corpus they were not:

- `:1185`-`:1217` was a **bare** range with no file name before it, so it attributed to the last named file,
  `config.rs`, which is 688 lines. Quote screen: `QUOTE_MISMATCH ... config.rs:402 [return] not on or near that
  line`, and the count went 18 -> **20**. Fixed by naming the target: `arena.hpp:1185`-`:1217`. The claim was then
  verified against upstream rather than trusted - `sed -n '1185,1217p' src/arena.hpp | rg -c 'return'` = **7**,
  1185 is the `resize` signature, and 1202 is the `return nullptr` inside the redzone branch that
  `if constexpr (!REDZONE)` makes dead, which is exactly what the sentence says.
- `region.rs:431`-`:457` was an `AnchorMiss`: the span holds none of the tokens the prose names. `region::back`
  starts at `region.rs:420` and `va::carve_reserved` is at `:429`, so the range now reads `region.rs:420`-`:457`
  and the sentence names `carve_reserved`. That is a corrected coordinate, not a loosened check.

After both fixes every counter is back at its certified value and one file is added: citation `files=92 coords=3345
hard=0 soft=720 anchor_miss=583 out_of_range=0 drift=0` (files 91 -> 92 and coords 3338 -> 3345 **because** the new
file is scanned and carries **7** coordinate forms - five named plus the two bare continuations `:457` and `:1217`
- the corpus grew, it did not lose reach), quote `4319 citations,
out_of_range=0, 262 spans, 18 mismatches` (spans and mismatches back to the certified pair; citations 4301 -> 4319
from the added prose, which AGENTS section 10 says moves with every doc edit), bare `60 files / 5504 citations / 0
range failures` (59 -> 60 for the same reason), register `violations=0 left=0 macro_in_sync=true attached=true`.

(Self-check, twice on me in one hour: my first draft of this section named five tests, two of which did not exist,
and I wrote "this file carries inbound line citations, so it waits for an owner ruling" about the workspace README
without checking - five minutes later I falsified it myself, every `README.md:NN` in the tree resolves to upstream,
to the library README, or to a `citation_gate_sam.rs` fixture. Rule for anyone appending here: take a test name
from `rg -n '^fn ' <test file>` in the same session you cite it, take a line count from `wc -l` in the same session,
and take a claim about what a screen sees from a screen run, never from which files you believe it reads. A
`rg -c` that returns 0 on a flag the tool does not have is not a measurement: my first attempt here used
`--show` with no value and `--all`, which does not exist, and read the resulting silence as "not in corpus".)

### 24 Dec 01:33Z: the 720/583 pair above is superseded by 719/582, and the cause was mine

Not a rewrite of the paragraph above, which was a true reading of the tree at 01:08Z. Two coordinates that
this round's own work left behind were retired, and both were soft, so no run failed over either:

1. `citation.rs:1066` cited in `docs-sam/citation-runs-sam.md`. The file grew twice since the number was
   taken and line 1066 holds a closing brace, so the anchor missed. Replaced with `read_provenance`, which
   cannot drift when lines are inserted above it.
2. A doc comment in `fibmalloc-sam-tools/src/citation.rs` that illustrated the bare-coordinate exclusion by
   spelling out one named file and line. `Repo::open` puts that crate in the scanned corpus, so the screen
   parsed the example as a reference and raised `ANCHOR_MISS` on it. The comment now names the shapes in
   words. This one was *added* by the README-gate round, which is why the same board read 720, then 721,
   then 719 within ninety minutes.

Post-repair sweep, one run, from `rs-fibmalloc`: `hard=0 soft=719` with `findings=719 out_of_range=0
unresolved=0 unvendored=119 external=18 anchor_miss=582`, so the two-bucket total closes (582+119+18=719) and
only `anchor_miss` moved. Quote is unchanged at `4319 citations / out_of_range=0 / 262 spans / 18 mismatches`
and the register at `violations=0 left=0 macro_in_sync=true attached=true`, which is the check that the repair
did not disturb anything else. `files=92`, `coords` 3346.

The generalisable part: a screen that reads its own source tree audits its comments, and a soft kind is the
worst place for a self-inflicted finding to land, because it can only ever show up as an unexplained number in
a summary. If a soft counter moves and nobody can say why, look for a coordinate-shaped example written by the
change that moved it.

## 13. Addendum 05:18Z - the facade/ABI rescore, and three names I had invented

The dashboard was stale, not wrong: `24f562a`, `51a5548`, `57248ca`, `0797855` shipped a user-facing surface and
the rows kept reading "nothing". Re-scoring it from the tree rather than carrying the old mean forward moved
capability 36.8 -> 62.5 (35.0 of 56 gates; displayed 877 over 14 = 62.6) and product 0 % -> 50 %. Eleven rows
moved on E, four on B. S did not move anywhere: a crust test proves an entry works, which is what E *is*.

Three claims I wrote into these docs were falsified by going and looking, which is the part worth recording:

- **`Arena::allocate_aligned` does not exist.** No `pub fn` mentioning `align` is in `arena.rs` at all.
  Alignment is emergent, exactly as the old row said: `grant_bytes` reserves `size + TAG_SIZE + align`
  (`fibmalloc/src/lib.rs:134`) and `tag` rounds the payload up (`:139`). I replaced a true row with a false one
  because the true one read awkwardly next to the new entries.
- **There is no `impl Drop for Heap`.** The facade has no `Drop` impl anywhere; a `Heap` returns its memory
  because it owns an `Arena` field and `impl Drop for Arena` is the one that runs. Also true of the re-export:
  `Arena::teardown` reaches a facade user through `pub use fibmalloc_core::arena::...`, which is *why* it works,
  and I had written the outcome without the mechanism.
- **`mallopt` does not validate anything.** It returns 0 for every option, on a documented reason: the topology
  is computed at compile time, so accepting a runtime tunable would claim a capability the port does not have.
  Listing it among "exported and validated" entries made an honest refusal look like support.

The row-4 credit needed a different kind of checking. `realloc_in` has a same-address arm (`fibmalloc/src/lib.rs:402`)
and the public shrink test used it, but that test asserts the *payload survives*, which a copy-and-free
implementation also passes. Row 4 promises "in place", so the assertion was added (the grow direction already had
its own same-address case, `realloc_ptr_grows_within_the_grant_without_moving`), and the facade suite is 50
passing where it was 49.

Two inherited claims also broke on measurement. `uc_slice_test.rs` now runs 9 green, not "8 passed, 1 ignored":
`d36fcf3` un-ignored UC-09 and deleted the absence-sentinel that pinned it, and the present-tense sentences in the
workspace README and the evidence witness still described the pre-UC-09 suite. And both Product cells said the
intended consumer "still ships jemalloc", which came from outside these repos and was wrong twice over - the
dependency there is an optional feature the default set does not enable, and it does not depend on fibmalloc at
all. Product's half is now what these trees can prove: scanning every `Cargo.toml` under the session root, the
only edge onto these crates is internal (`fibmalloc-abi` -> `fibmalloc`).

The convention questions the previous pass left open resolved as follows. E means *reachable and advertised*, so
`extern "C"` and `GlobalAlloc` methods count and eleven rows moved. S is level-0 in `uc_slice_test.rs` specifically,
so rows 11/12 cannot bank it from crust tests - and the legend now says the sharper thing: those two rows have no
UC in `API-SPEC-sam.md` at all, so their S is ✗ for want of a scenario, not for want of a test. B is judged at the
level the promise lives, which is why crust rows take crust evidence (four ABI mutation kills, two documented
crust equivalences, one 10-point alignment matrix) rather than inheriting core's sweeps.

D1 is **built and not ratified**. The code took options (a)+(b) while the decision stays open, and §3.2 says an
agent should not pick it, so `API-SPEC-sam.md` got the implementation state recorded and the decision left alone.

Two refinements to 13.5, both from finishing the measurement rather than stopping at the first count.

The 363/364 gap is not a profile difference. `-- --list` gives the same 37 citation test names in debug and in
release, and the gate suites total **348 passed / 2 ignored in both**, not 347; the tooling crate is **364 in
both**, and both-repo totals are **884 in debug / 882 in release**. The single missing test in the runner's
number is `gate_drift_against_head_sam`, excluded by an explicit `--skip` at `run-gates-sam.sh:783` because a
drift gate that runs while an edit is uncommitted can only fail on the edit it is validating. Running it
separately against this tree: 1 passed. `docs-sam/fibmalloc-test-harness-sam.md` carries the corrected per-suite
table, and `docs-sam/citation-runs-sam.md` gains an appendix superseding its "250 tests across the seven gate
suites", which was true on 2026-12-23 and is now eleven suites and 348.

And 13.5 overstates one point. It said the present-tense sentences in the workspace README and the evidence
witness "still described the pre-UC-09 suite". The witness line does re-measure in place ("now runs 9 ... The
8/1-ignored figure stamped 05:51 below ... is history"), and the README says the same in prose, so neither was
asserting the old figure as current. What was actually stale was the README's reproduce step, which told a reader
to expect "8 passed / 1 ignored" - a correct run would have looked like a failure. That comment now reads
"9 passed / 0 ignored".

13.6 Verification, 01:27Z. A full whole-board run (`run-gates-sam.sh full`, log kept at
`~/.jcode/scratch/fib-gates-vs-final.log`) reports `GATES: all passed` and
`PIPELINE_COMPLETE test=0 clippy=0 release=0 linker=0 clippy_cold=0 doc=0 features=0 fmt=0 footprint=0 banner=0
citations=0 citations_checked=4340 cite_selftest=0 bare_citations=0 bare_checked=5509 bare_files=60 orphan=0
pins=0 coordination=0 collisions=0 gate_tests=0 gate_tests_passed=363 gate_clippy=0 gate_fmt=0` at
0396faf / 8a3546f. It was run against the committed tree rather than the working tree, so the numbers above are
the numbers this revision produces. Nothing in the rescore depended on the run: rows 11 and 12 moved on
inspection of the shipped surface, and the run is the check that the rescore did not break the board.

One environment note worth keeping: `/mnt/rust-ramdisk` was absent when this session started, which is the target
dir every gate in this family writes to. It is a tmpfs with no `fstab` entry and no systemd unit, so it does not
survive a reboot, and a cold run without it fails in ways that look like test failures rather than like a missing
mount. Remounted with `mount -t tmpfs -o size=24G,uid=$(id -u),gid=$(id -g),mode=755 rust-ramdisk /mnt/rust-ramdisk`
and the target dir recreated. The absence of persistence is a real trap for the next lane.

The two stages that ran before the last doc commits were re-run against the tip afterwards, because 13.6's full
run had its citation stages ahead of `856ec70`. Both are green on the pushed tree, `citations=0` over 4340
checked citations and `bare_citations=0` over 5509 citations in 60 files, 0 range failures. The `GATES: all
passed` line therefore describes the revision that is on the remote, not an earlier one.

## 14. Addendum 08:30Z - the project moved off mitts onto plain cargo, and the board proves it

The user's instruction was not "add a cargo path alongside mitts", it was to stop using
mitts. That made every present-tense mitts claim in this repo a defect, and the citation
gate could not catch them: it validates coordinates, not claims about which tool runs. So
this was a documentation-and-tooling conversion, verified by running the board with cargo.

`rs-fibmalloc` 7d28e1e, then be71a80; workspace 5eede9e. Runner, tools, gate tests, and
docs converted. `Runner::default()` now names `cargo`. The five gate-test headers that
ordered readers to run their targets with `-p fibmalloc-core` were corrected to
`-p fibmalloc-sam-tools`, because those targets are not in that package at all; `bare`'s
header also named a target that has never existed (`bare_citation_gate_sam`; the real one
is `bare_gate_sam`). Both classes of error were checked against `cargo metadata` rather
than assumed, and every corrected command was then actually run.

Whole board on the converted runner, `CARGO_TARGET_DIR=/mnt/rust-ramdisk/target-fibmalloc-sam`,
reports `GATES: all passed` with
`test=0 clippy=0 release=0 linker=0 clippy_cold=0 doc=0 features=0 fmt=0 footprint=0 banner=0
citations=0 citations_checked=4340 cite_selftest=0 bare_citations=0 bare_checked=5508
bare_files=60 orphan=0 pins=0 coordination=0 collisions=0 gate_tests=0
gate_tests_passed=364 gate_clippy=0 gate_fmt=0`. Against 8a3546f/5c1cfb8 the same board read
`gate_tests_passed=363` and `bare_checked=5509`. Neither delta is drift, and both are mine:
364 is the one test 7d28e1e added (`default_runner_is_plain_cargo_sam`), and 5508 is the one
backticked bare identifier (`mitts`) 7d28e1e deleted from `api-crust-rtm-sam.md:118`. So the
`bare_checked=5509` figures in §13 describe the pre-conversion tree; this paragraph
supersedes them.

One real defect did come out of the run, which is the reason for be71a80. The board printed
`advisory: 1 citation assertion(s) were reported and not enforced`. Advisory is the default,
so it does not fail a green board, and the temptation is to read a passing run as a clean run.
The assertion was `full_tree_output_matches_captured_shell_log_sam`: 2 of 11 captured verdicts
rendered differently, because my §11 edit in `fibmalloc-rust-port-design-sam.md` grew one line
and shifted `:431` and `:433` to 432 and 434. The citation gate stayed green throughout, since
those citations still resolve; only the captured-comparison saw it. Fixed by restoring the
file to its original 520 lines, and verified with `FIBMALLOC_CITATION_STRICT=1`, which converts
a declined assertion into a failure - a plain `ok` after that flag is a pass, not a report.
Lesson worth keeping: line-count preservation is the invariant, not anchor arithmetic. A doc
edit that adds a line breaks a gate that no citation check will name as broken.

Also in be71a80: §11 of the design doc claimed `omac777/rs-fibmalloc` does not exist and
"nothing is pushed until this is resolved". That is false, and this session disproved it
directly - this repo's `origin` is `github.com/omac777/rs-fibmalloc` for fetch and push, and
`master` there equals local at every push. `rfgplk/fibmalloc` is upstream author's tree, the
remote of `fibmalloc-upstream-sam`, and never was our push target. Left in place struck
through with the measured state, inside the same 4-line extent so no anchor moves again.

Two claims I corrected while measuring rather than copying:
- `fibmalloc-test-harness-sam.md` said the runner's linker line proves PATH precedence. It
  never did. The riscv64 linker here is clang from `.cargo/config.toml`, and mitts was not a
  linker, so that line proved nothing about tool precedence. It now says what is true: cargo
  reads that config natively, and the gate proves the link used clang plus wild.
- The same doc gave 138 s as a cold-cache dependency build. That was mitts' action-cache
  number; cargo's cache is a different mechanism, so the figure is now labelled as the former
  wrapper's measurement instead of presented as cargo's.

The `mitts-build` expert skill has been deleted at the user's request and its two inbound
references cleaned from the `fedora-riscv-dev` and `milkv-titan-riscv` skills. Historical
evidence was annotated, not rewritten: the arena-lane gate table and the harness-port stage
coordinates are marked as measured under the former wrapper, and dev logs under
`fibmalloc-sam-tools/tests/data/` still hold original mitts output, because they are the
record of what was run at the time.

One hazard reproduced by accident during this work, which confirms the warning in
`.cargo/config.toml` is live and not folklore: I set `RUSTFLAGS` by hand to re-run clippy, and
a build script died with SIGILL. The environment variable replaces the config's `rustflags`
array rather than merging with it, so the host artifacts lost their target-feature set. The
fix is to set nothing and let cargo read the project config.

## 15. Addendum 09:40Z - row 13 landed at the facade, and the score moved 13 to 38

The batch family is now public. `balloc_in`, `fetch_in` and `retire_in` are in
`rs-fibmalloc/fibmalloc/src/lib.rs:848`, `:879`, `:922`, over the core primitives that
already existed (`Arena::push`, `Arena::ts_pop`). Library commits `b6bb249`, `f6ab644`,
`8bcf3e7`, `132709a`, then the doc sync `74cdfdb` and `cb859f2`. Upstream these are free functions in `malloc.hpp` at
`malloc.hpp:143`, `:156`, `:176`, not arena member functions, so the port keeps them at
the same altitude: they take the arena as an argument rather than resolving one from a
thread-local, which is the API-B04 gap and still open.

Two things I chose not to invent. There is no ABI projection for this family, because
upstream `malloc-c.hpp` has no entry calling `abc::balloc`, `abc::fetch` or `abc::retire`;
its batch-adjacent entries (`aligned_alloc` at `malloc-c.hpp:87`, then `:93`, `:109`, `:115`,
`:121`) all route to `abc::aligned_balloc` at `malloc.hpp:432`, which is the aligned family
and not this one. An earlier draft of this paragraph named a C entry
`fibmalloc_aligned_balloc`; that symbol does not exist upstream and the name was mine. I
checked `malloc-c.hpp` directly and it contains no `fibmalloc_` prefix at all.

And `retire_in` is local-only: it calls `ts_pop` and returns `false` where upstream would
hand off through `__remote_push`, which is U12 and not landed. A `bool` is the Rust
expression of an upstream path that throws.

The witness is `rs-fibmalloc/fibmalloc/tests/batch_family_sam.rs`, ten cases, and two of
them are the ones worth naming because they are contracts rather than smoke tests. The
pairing rule: a batch grant is not a tagged block, so `dealloc_in` cannot close one and
`retire_in` can, while a tagged block's *usable* pointer is not a valid batch pointer even
though its grant base is. Measured, not assumed - I wrote throwaway probes for the
wider-than-request grant and for the double-retire refusal, confirmed the behaviour, then
deleted the probes before the commit.

Row 13 moves `E ✗→✓`, so 13 to 38 on both dashboards. `M` stays ½ and `S` stays ✗. `S` is
✗ because `API-SPEC-sam.md` has no UC for batch allocation at all, so row 13 joins rows 11
and 12 in the category "no scenario exists to satisfy", which is a different fact from
"the scenario fails" and is written that way in the library README. `B` stays ✗: no level-1
matrix and no mutation sweep targets these three entries.

D4 is narrowed, not closed. §7.4 of `docs-sam/api-crust-rust-expert-sam.md` recommends
against descoping `launder` or the batch family; the batch half of that is now moot because
the family exists and is tested, so `API-REQUIREMENTS-sam.md` row API-B02 records kept and
implemented rather than a pending user ruling. `mark_at`/`unmark_at`, `freeze_sheet` and the
rest of D4 remain the owner's call.

The conversion pass also finished here: the remaining `mitts` mentions in STATE, API-SPEC,
gate-lane, mpsc-lane, phase4-ordering and tools-workspace were historical measurement
records, not instructions, so each got an inline clause naming the wrapper as the thing in
use at the time and none was rewritten. Every edited file kept its exact line count so the
existing coordinate anchors still resolve, and the `mitts`-worded compile fixture stayed
where it is.

## Addendum 2026-12-24 18:25Z - row 5 breadth at core altitude, and a miri claim that was wrong

Appended at end of file deliberately: `docs-sam/api-crust-rust-expert-sam.md` and
`rs-fibmalloc/docs-sam/fibmalloc-requirements-traceability-sam.md` cite this document at lines 412, 419, 436 and
724, so any insertion above those would be a coordinate event. Nothing here moves an existing line.

**What was added.** Row 5's `B` was ½ with every breadth witness at the crust. It now has a core-altitude matrix,
`rs-fibmalloc/fibmalloc-core/tests/uc10_zeroed_test.rs`, entering `Arena::push_zeroed` directly (no facade, no ABI,
no `Layout`), 7 cases, measured 7 passed 0 failed. It is judged by a sixth hand-authored Rust round,
`ZEROED_CORE_MATRIX` in `fibmalloc-sam-tools/src/mutate_rounds_zeroed.rs`, which re-applies the same five core
edits and runs with `--test uc10_zeroed_test` named explicitly. Measured dev sweep: `killed=4 survived=1 bad=0
skipped=0 restored=yes`, baseline 7 ok. Row totals across the six rounds are now twelve distinct edits, twenty-four
sweeps, twenty-one kills, three surviving rows (all one edit: the null guard), `bad=0` per round. `TOTAL` moved 19
to 24 and `zeroed_expectations_are_recorded_and_stated_sam` pins it.

**The claim in §2b and §7.1 needs one correction, and it makes the gap worse rather than better.** Both sections
say Miri cannot cover the boot-dependent paths because `fibmalloc-core/src/va.rs:115` maps `libc::PROT_NONE` (the
argument at `:118`). That part re-verified true today, and wolf's recommendation to leave no miri stage in
`scripts/run-gates-sam.sh` stands. What does not stand is the row 5 note in
`docs-sam/lessons-python-harness-sam.md` that a miri probe "settled" the surviving null-guard mutant by rejecting
`core::ptr::write_bytes(null, 0, 0)`. Re-measured on `miri 0.1.0 (bd0fb336e8 2026-12-21)` /
`rustc 1.103.0-nightly (bd0fb336e 2026-12-21)`:

- A literal, statically provable null is rejected, but by **rustc's compile-time `invalid_null_arguments` lint**,
  which aborts before the interpreter runs. The wording is real: *"calling this function with a null pointer is
  undefined behavior, even if the result of the function is unused"*.
- A runtime-computed null of the same shape - which is what `push_zeroed` has, since `c.ptr` comes from
  `self.push(n)` - is **accepted**. `write_bytes` with length 0 is not an access miri diagnoses.

So the mutant is not killable by miri **in the shape the code is written**, and a no-boot miri tier was written
anyway (`rs-fibmalloc/fibmalloc-core/tests/uc10_zeroed_miri_sam.rs`, one case, passes under miri) to separate
"miri cannot run here" from "miri runs and agrees". The tier was then run **against the mutant itself** with the
harness's own edit applied at `arena.rs:7530`: it passed, `1 passed; 0 failed`. So the dashboard's `B` stays ½ on a
*measured* gap rather than on missing wiring, and no row is credited for a miri kill that does not happen.

**Two follow-ups that changed the conclusion, both measured 18:34Z-18:42Z.**

1. A positive control was added (`rs-fibmalloc/fibmalloc-core/tests/uc10_zeroed_miri_control_sam.rs`, `#[ignore]`d,
   `#[cfg(miri)]`-gated, so it cannot fault a hardware run). miri catches a runtime-computed null write of length
   **1** - `memory access failed: attempting to access 1 byte, but got null pointer` - and catches a
   runtime-computed null **slice** base at length 0 - `constructing invalid value of type &[u8]: encountered a
   null reference`. It is not blind to nulls. It declines only the null *argument* to a zero-length raw write.
2. That makes the surviving mutant a property of the expression, not of the checker. Rewriting the same zeroing as
   `core::slice::from_raw_parts_mut(c.ptr, c.len).fill(0)` and dropping the guard makes the tier abort with
   `constructing invalid value of type &mut [u8]: encountered a null reference`. `arena.rs` was restored
   byte-exact after the probe (`git status --porcelain` empty).

So the earlier sentence in this addendum - that closing needs "a diagnosis that flags a runtime-computed null
argument" - is superseded: that diagnosis already exists and fires on the reference-typed form. What remains is a
**code decision**, not a missing tool: express the grant zeroing through a `&mut [u8]` so the non-null obligation
is carried by the type, which costs a departure from the shape the register records for upstream
(`micron::bzero(mem.ptr, mem.len)`), an emission change on release, and a re-sweep of all six row 5 rounds because
several mutants anchor on the write line. Not taken here, deliberately, so the kill is proposed with its cost
attached rather than smuggled in under a docs-only commit. The matrix's seventh case
(`no_grant_is_a_null_pointer_with_a_nonzero_length`) still pins the behavioural premise, and it held under every
mutant in the sweep.

**A methodology note, because the first attempt lied.** Running the write-shape and slice-shape probes inside one
test binary produced a table where the runtime-computed slice case appeared to be a compile error. It was not: the
literal-null case in the same binary tripped `invalid_null_arguments` at compile time, so the whole target failed
to build and the runtime case never executed. Re-run with one shape per target, the contradiction disappeared. This
is the same masking class already recorded for mutation batteries - a target that never starts cannot report a
failure, so an absent result is not a clean result.

**Also fixed while measuring this.** The core matrix file carried a `fib/basic.cpp:11` citation inherited from
`uc01_sizes_test.rs`, which is the shape the bare screen reports as an `ANCHOR_MISS` rather than a range failure.
No `basic.cpp` exists anywhere in `fibmalloc-upstream-sam` (verified with `find`), so the claim was real and the
coordinate was not; the new file now cites `abc_overlap_probe.cpp:66` (`find_overlap`, called per grant at `:114`),
which was read back from the file. `uc01_sizes_test.rs` still carries the dead citation, unfixed here because it is
outside this lane and its file already reports 16 misses at HEAD; recorded rather than silently repaired.

## Addendum 2026-12-24 19:56Z - row 5 closed, and two costs from the 18:25Z addendum did not exist

Appended at end of file for the same coordinate reason recorded above. Library commit `4b6fe80`.

The 18:25Z addendum ended with `Not taken here, deliberately`. It has been taken, and row 5's `B` is now ✓, 100.
That addendum listed three costs of the change. Two of them were assumptions, and both came out the other way:

- **`a departure from the shape the register records for upstream`** - still true, and now recorded rather than
  avoided: `fibmalloc-core/src/arena.rs:7539` cites [arena-push-zeroed-6] as an upstream deviation, and the
  `micron::bzero(mem.ptr, mem.len)` citation at `:7519` still describes the grant-length semantics the slice form
  keeps. What is *not* true is that the departure was costless to reason about: the register note is what a reader
  needs to know why the Rust reads differently from the C++ here.
- **`an emission change on release`** - measured false. Release `calloc` in `libfibmalloc_abi.so` is 49 instructions
  and byte-identical between the raw and slice spellings, after forced rebuilds whose artifacts differ by sha256
  (`da6afcf26f680ee7` raw, `f803171aaf3a32b1` slice), so the comparison is not a stale-cache reading. Mechanism:
  `check_language_ub` is `!cfg!(miri) && ub_checks()` and `ub_checks()` tracks debug assertions, so the release
  build carries no new check at all. Full table in
  `rs-fibmalloc/docs-sam/fibmalloc-test-harness-sam.md`, `### The change is free at the machine code level`.
- **`a re-sweep of all six row 5 rounds`** - done, and it was the part that actually found something. Six runtime
  rounds in both profiles plus a new miri round (`zeroed-miri`), 25 mutants in the row: dev 24 kills of 24, release
  20 of 24, miri 1 of 1. Anchors that had been written against `write_bytes` had to be retargeted to the slice
  expression first, because an anchor that matches nothing reports a clean sweep for edits that never happened.

**The miri round runs in the harness now.** `fibmalloc-sam-tools/src/bin/fib-miri-sam.rs` is a Rust cargo bin that
takes the engine's own argv and drives `cargo +nightly miri test`, clearing `RUSTFLAGS` for the repo's
`-C instrument-coverage` and setting `MIRIFLAGS`. It is not a shell script, so it is allowed by the global
Rust-only harness rule. It refuses an argv it cannot rewrite instead of pretending a check ran, and three tests pin
that. Worth knowing before trusting a miri row's profile: the round pins its own `extra`, so
`FIBMALLOC_MUTATE_PROFILE=release` is ignored by it and the report says `profile: test(dev)`. Release coverage came
from a direct `cargo +nightly miri test --release` instead, and it aborts with the same diagnostic, because Miri's
reference validation is its own check rather than the compiled assertion.

**One harness bug surfaced by the release sweep, and it was the dangerous kind.** `null grant reported as a block`
was reported as a release survivor with `tests ran, 4 ok` while cargo's own exit was 101: several test targets
passed, a later one aborted before printing a summary, and `classify_output` summed the summaries it could see. So a
*killed* mutant read as a *gap*, which is the inverse of a false green and easier to miss because it looks
conservative. Fixed by `aborted_target_marker` in `fibmalloc-sam-tools/src/mutate.rs`, line-anchored so a battery
printing cargo wording in its own stdout cannot fabricate a kill; three gate tests cover the three shapes.
