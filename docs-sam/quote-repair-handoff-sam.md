# Quote-repair handoff (arena.rs), 2026-12-22

State snapshot for resuming the `QUOTE_MISMATCH` cleanup after the MSRV bump to 1.102. This file lives in the
workspace `docs-sam/`, which is outside `fib-quote-sam`'s `default_docs` scope (the screen root resolves to the
`rs-fibmalloc` submodule, where `fibmalloc-core/src` and that submodule's own `docs-sam` live). So nothing here
can move the whole-tree count. Every line reference in the table below is inside a table row (a line starting
with `|`), which the quote screen skips even if scope later changes. Verify the count with a freshly built binary
first: see AGENTS.md section 14, a stale release binary is what produced a phantom 82 earlier.

## Confirmed ground state (this round, no edits applied)

- Library HEAD: `5420077` (Raise MSRV to 1.102). Workspace HEAD: the MSRV lesson commit. Both trees clean.
- `fibmalloc-core/src/arena.rs`: exactly **7382 lines**. Unchanged.
- Whole-tree `quote_mismatch` with the rebuilt release binary and the current debug binary: **76**, matching the
  ceiling in `fibmalloc-sam-tools/tests/data/quote-drift-ceiling-sam.txt`. The earlier 82 was a stale release
  binary built ~1h before screen-logic commit `bac534b`; ruled out, lesson recorded in AGENTS.md section 14.
- `arena.rs` mismatch rows: **42 rows on 38 distinct lines** (line 720 carries four spans, line 1327 two; the rest
  are one row per line). Captured oracle `quote-full-sam.log` is stale (40 rows) and
  disagrees by three live-only rows on 7096, 7120, 7179 and one captured-only row on 4130 (the 4130 claim was
  retired by the MSRV repair; the three 7xxx rows postdate the capture). Use a live run, not the capture.
- Lock board: `arena.rs` is claimed by dromedary ("repairing 42 remaining quote mismatches"). Keep the claim.
- Helper probes left in scratch (reusable, disposable): `wq-sam.sh`, `cands-sam.sh`. Regenerate if wiped.

## Screen rules that bound every repair (measured, from fibmalloc-sam-tools/src/quote.rs)

- A line is screened only if it has a backtick and is not a table row (`screen_applies`), holds exactly one
  numbered citation, and that citation is a single line, not a range (`line_is_screened`).
- Each qualifying plain-identifier backtick span on the line must appear within `QUOTE_WINDOW = 12` lines of the
  cited coordinate, else it is a `QUOTE_MISMATCH`.
- The sanctioned remedies, in order of honesty:
  1. De-backtick a span that names a concept, not code at that coordinate (the screen's own printed remedy).
  2. Move the citation to the coordinate that actually carries the symbol.
  3. Split or add a second numbered coordinate / turn the citation into a range, which declines the whole line.
     This is legitimate only when the prose genuinely spans two sites or a range; it suppresses screening and
     does not fix a false claim, so it is the last resort, and `line_is_screened` treats a declined line as not
     asserted (parity will read the claim as gone).
- Do not use remedy 3 to make a wrong citation "pass" without deciding whether the claim is true. A repair that
  only declines the line leaves the false assertion in the text.

## Per-row plan (all 42)

Legend: MOVE = repoint to the real coordinate; DEBT = de-backtick a conceptual span; REWORD = the sentence
asserts something the coordinate cannot carry, rewrite it; RANGE = widen to a true range or add the second real
coordinate (declines, use sparingly). What is verified: the *cited* coordinate (what is actually on that line) for
all 42 rows was opened and read this round. The *proposed target* line (the "real coordinate" column) was
confirmed for most rows but a few still say "decide"; re-check each target against source before editing it.

| # | arena.rs | cites | span | verdict | action / real coordinate |
|---|---|---|---|---|---|
| 1 | 383 | version.hpp:14 | MICRON_ABI | AMBIGUOUS | bare `version.hpp` resolves to the vendored fibmalloc copy, whose :14 is license text; the micron copy is where `MICRON_ABI = 9` sits. Decide: cite the micron path explicitly, or reword to say fibmalloc's `static_assert(MICRON_ABI == 9)` is at `version.hpp:47` (which is true and in-tree). |
| 2 | 541 | runs.rs:565 | unsigned | DEBT | runs.rs:565 is `pub cache_bin: usize`; `unsigned` is the C++ width (fib_runs.hpp:311). `unsigned` is conceptual here; cache_bin already uses the line. De-backtick `unsigned`. |
| 3 | 594 | plan:109 | munmap | REWORD | plan:109 is a `va::carve` table row and carries no `munmap`. The `munmap` is the prose's own point (the plan is called out as wrong). De-backtick `munmap` or reword; do not move the plan citation (the sentence is about that line). |
| 4 | 703 | runs.rs:289 | class | DEBT | runs.rs:289 is a field-order comment; `class` names the C++ construct. De-backtick `class`, keep runs.rs:289. |
| 5 | 719 | region.rs:66 | Window | MOVE | region.rs:66 is `pub struct Region`. Window is at runs.rs:482. Repoint. |
| 6-9 | 720 | sync.rs:31 | Deferred,Direct,Inventory,repr | DEBT | sync.rs:31 is `pub struct SpinLock`. Deferred=runs.rs:236, Direct=runs.rs:555, Inventory=tree.rs:41. Two ways: repoint each to its own file (but they share one cited coordinate on one line, so only one can own it), or de-backtick the four spans. Likely de-backtick the file-name list to prose; keep `SpinLock` tied to sync.rs:31. |
| 10 | 757 | tree.rs:111 | unsigned | DEBT | tree.rs:111 is `pub const fn mask`. `unsigned` is the C++ type of `rank_mask`; conceptual. De-backtick. |
| 11 | 926 | runs.rs:143 | FIB_CLASSES | MOVE | FIB_CLASSES is runs.rs:177 (and config). runs.rs:143 is `class_count` used for CLASS_MAGAZINES. Repoint to 177. |
| 12 | 1020 | runs.rs:613 | Copy | DEBT | runs.rs:613 is `#[derive(Debug)]` over StackMagazine (614). StackMagazine is genuinely not Copy, but 613 does not carry the word `Copy`. De-backtick `Copy` (conceptual) or move to the struct line where the derive absence reads. Recommend de-backtick. |
| 13 | 1253 | topology_test.rs:293 | MAX_RANK | MOVE/DEBT | topology_test.rs:293 is a test fixture tuple; MAX_RANK is topology.rs:212. The prose (terminates because of this bound) needs MAX_RANK; repoint to 212, or de-backtick if the point is the measured value not the symbol. |
| 14-15 | 1327 | region.rs:83 | Copy,Clone | MOVE | region.rs:83 is `pub frozen: AtomicBool`. If a Copy/Clone is meant, it belongs on a type that has/omits that derive. Decide what the sentence claims; repoint or de-backtick both. |
| 16 | 1347 | region.rs:414 | next | REWORD | region.rs:414 is a doc line; `next` here means the window's next link. Not the coordinate's word. De-backtick `next`. |
| 17 | 2067 | arena.rs:1503 | prepare_window | MOVE | prepare_window is arena.rs:1249; 1503 is a sync_ranks call inside it. Repoint to 1249 (the def). |
| 18 | 2084 | tree.rs:141 | frozen | MOVE/REWORD | tree.rs:141 is `pub const fn tracked`. The tracked/frozen distinction is real but 141 is tracked. Repoint the `frozen` claim to where frozen is defined, or de-backtick; the line already correctly ties tracked to 141. |
| 19 | 2137 | arena.rs:3124 | None | DEBT | arena.rs:3124 is `r.window = Some(w_id)`. `None` is conceptual (un-granted default); the assignment is at 3124. De-backtick `None`. |
| 20 | 2265 | arena.rs:1213 | prepare_window | MOVE | same as #17, repoint to 1249. |
| 21 | 2315 | arena.rs:1700 | discard_window | MOVE | 1700 is a `# Safety` header; discard_window def is 1714. Repoint to 1714. |
| 22 | 2413 | arena.rs:1295 | prepare_window | MOVE | 1295 is `win.layout = layout;`. If the claim is the layout assignment in prepare_window, repoint to 1249; if it is specifically about win.layout, de-backtick `prepare_window`. |
| 23 | 2477 | arena.rs:1307 | whole | MOVE/DEBT | 1307 is a const block line; `whole` is the runtime param of evict (2410). De-backtick `whole` or repoint to 2410. |
| 24 | 2486 | runs.rs:715 | classify | MOVE | runs.rs:715 is Magazine::evict (the `impl Fn` arg). `classify` is arena.rs:2430 (the closure). Repoint to 2430 or de-backtick if the claim is only about the `impl Fn` by-value shape. |
| 25 | 2504 | arena.rs:3124 | evict | MOVE | reserve_run is 2935; 3124 is inside it. Repoint evict's "reserve_run now writes the field" claim to 2935, or de-backtick if it means the specific write line. |
| 26 | 2646 | arena.rs:433 | base | MOVE/DEBT | arena.rs:433 is `Chunk::EMPTY`. `base` is Window.base (runs.rs:240). Repoint or de-backtick. |
| 27 | 2759 | arena.rs:1700 | discard_window | MOVE | same as #21, 1714. |
| 28 | 2906 | arena.rs:2430 | evict | MOVE | 2430 is the classify closure inside evict; evict def is 2410. Repoint to 2410. |
| 29 | 2922 | tree.rs:337 | MAX_RANK | MOVE | 337 is `if rank > TOPOLOGY.max_rank`. `MAX_RANK` symbol is topology.rs:212. Repoint to 212 or de-backtick (the prose is about the guard at 337). |
| 30 | 3145 | config.rs:265 | provisioned | DEBT | config.rs:265 is `PERSISTENT_MODE`. `provisioned` is a runtime ArenaState flag (arena.rs:888), cited next line. De-backtick `provisioned` on 3145 or move to 888 (but 888 is used by #31). |
| 31 | 3146 | arena.rs:888 | advance_window | MOVE | 888 is `pub provisioned`. advance_window is 1588; boot is 6455 (sets provisioned). Repoint to the real site for whichever the sentence claims. |
| 32 | 3166 | runs.rs:677 | store_slot | MOVE | runs.rs:677 is `Magazine::put` (correct for `put`). `store_slot` is arena.rs:3236. store_slot is discussed on 3164 too. De-backtick `store_slot` here (it refers to this function, not the put coordinate) or reword. |
| 33 | 3226 | runs.rs:327 | CLASS_MAGAZINES | MOVE | 327 is `pub magazine: u8` (correct for `r.magazine`). CLASS_MAGAZINES is runs.rs:102. Repoint or de-backtick. |
| 34 | 3335 | arena.rs:2219 | release_run | MOVE | release_run is arena.rs:2173; 2219 is inside it. Repoint to 2173. |
| 35 | 3612 | arena.rs:3105 | reserve_run | MOVE | reserve_run is 2935; 3105 is inside it. Repoint to 2935. |
| 36 | 4050 | arena.rs:3123 | reserve_run | MOVE | 3123 is `*r = Run::new();`. Repoint reserve_run to 2935. |
| 37 | 4056 | arena.rs:3668 | new_small | MOVE | new_small is 3561; 3668 is inside it (account). Repoint to 3561. |
| 38 | 4288 | topology.rs:218 | park | MOVE | topology.rs:218 is `RANK_COUNT` (correct for RANK_COUNT). `park` is arena.rs:2005. De-backtick `park` here since 4290 already cites park at arena.rs:2005, or repoint. |
| 39 | 4996 | arena.rs:3307 | release_run | MOVE | 3307 is `release_run_for(...)` call; release_run def is 2173. Repoint to 2173. |
| 40 | 7096 | arena.rs:6570 | LAUNDER | MOVE | 6570 is the OOM_ENABLE arm; `LAUNDER` is arena.rs:6754 and config.rs:269. 7097 already cites LAUNDER at 6754. Repoint 7096's LAUNDER to 6754 or de-backtick the OOM/LAUNDER pair to prose. |
| 41 | 7120 | arena.rs:6902 | release | MOVE | `release` is arena.rs:5167. 6902 is a brace in push. Repoint or de-backtick `release` (push's token drop). |
| 42 | 7179 | config.rs:401 | ABC_DOCTOR | REWORD | ABC_DOCTOR is an upstream-only macro (upstream harden.hpp/arena.hpp), not in config.rs:401 (which is `assert!(!DOCTOR)`). Move the ABC_DOCTOR reference to the upstream file, or de-backtick it as a C++ construct name. |

## Method for the next round

1. Rebuild the screen binary and re-extract the 42 arena rows from source, not the capture:
   `cargo build --release -p fibmalloc-sam-tools --bin fib-quote-sam`
   then `./target/release/fib-quote-sam --full | rg '^QUOTE_MISMATCH fibmalloc-core/src/arena.rs:'`.
2. Work in batches of 3-5 rows. After each batch: re-run `--full`, confirm the total dropped by exactly the rows
   touched and gained zero new rows, and confirm `wc -l arena.rs` is still 7382.
3. Prefer MOVE and DEBT over RANGE. A RANGE/add-coordinate repair declines the line (parity reads the claim as
   gone); only use it when the sentence genuinely names two sites.
4. Watch for re-anchoring: if the same false assertion appears twice in arena.rs (e.g. `discard_window`
   `arena.rs:1700` on both 2315 and 2759), fixing one row leaves the other, so fix the identical pairs together,
   or the parity logic can keep the claim alive at the unfixed site.
5. Keep one citation per line while fixing, unless you deliberately decline. Two numbered citations silently stop
   the whole line from being screened, which would make a row vanish without being repaired.
6. Lower the ceiling only to the honest post-repair total, with the usual provenance block in
   `quote-drift-ceiling-sam.txt` naming the library and workspace commits and the per-row reason.
7. Before pushing, run the quote gates: `full_tree_parity_sam`,
   `full_tree_output_matches_captured_shell_log_sam`, `quote_drift_does_not_exceed_the_ceiling_sam`. The capture
   test may need the oracle recaptured if a repair legitimately retires a captured claim; record why in the commit.
