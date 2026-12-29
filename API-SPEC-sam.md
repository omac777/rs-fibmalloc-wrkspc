# fibmalloc Rust port: the API specification, for human approval

Version 0.1, drafted 2026-12-21 05:50 by dromedary (coordinator).

Read this top to bottom. It is written for a person, not for an agent. Every claim is traceable to a file in
the committed C++ reference tree or to the current Rust code, but the citations are kept at the end of each
line so they do not obstruct the prose.

**Nothing here is approved until the sign-off block at §6 says so.** The implementation plan does not proceed
past §4 of any section that a human has not initialled.

---

## 0. How this document is meant to be used

1. A human reads §1 (what the library promises) and §2 (the use cases). If a promise is wrong or a use case is
   missing, that is fixed here, in words, before any code changes.
2. A human reads §3 (the same use cases expressed in Rust) and approves or rejects the Rust API shape.
3. §4 is the test map: one small test per use case, plus the drill-down tests that give breadth.
4. Two reviewers then attack it from their own sides, at every API level:
   - the **Rust expert**: is this the right Rust API? Is the unsafe boundary honest? Is the threading model
     expressible and enforced by types?
   - the **RTM expert**: does every promise in §1 and §2 have a test in §4, and does every test trace back to
     a promise? Nothing untested, nothing tested that nobody asked for.
5. Only then does the API get frozen and the remaining vertical slices get filled.

---

## 1. What fibmalloc promises, taken from the C++ itself

The reference tree is `/home/fedora/milkv-titan-f45-vibe-jcode/fibmalloc-upstream-sam` (own git repo, HEAD
`a7d1b67`). The claims below are lifted from its README and headers, not invented.

### 1.1 The three ways a program uses it

|#|Way|What the user writes|Source|
|---|---|---|---|
|1|**C++ API**|`#include <fibmalloc.hpp>`, then `abc::alloc(n)` / `abc::dealloc(p)`|README `:37`, `:97`-`:109`|
|2|**Drop-in C symbols**|link the library, keep calling `malloc` / `free` unchanged|README `:37`, `src/malloc-c.hpp` (9 entry points, `__attribute__((weak, used, retain))`)|
|3|**Explicit disable**|`-DABCMALLOC_DISABLE` keeps the host's `malloc`, `abc::` still works|README `:111`|

### 1.2 The promises, in plain language

- **P1 - Allocation.** A request returns at least that many usable bytes, correctly aligned for the size class,
  or null. `alloc(0)` returns null. It never aborts on size alone. (`malloc.hpp:199`-`:205`)
- **P2 - Freeing.** Freeing a pointer this allocator made returns its slot to circulation. Freeing a pointer it
  did **not** make is refused, not silently adopted. The port must be *stricter* than C++ here, and already
  claims to be: ownership is proven by the callee (`size_of_alloc` returning 0), never promised by the caller.
- **P3 - Resize.** Growing keeps `min(keep, old, new)` bytes. Shrinking is in place: same pointer, contents
  intact, nothing freed. A resize of a foreign or dead pointer returns null and leaves the pointer alone. A
  failed grow leaves the original block owned by the caller. (`arena.hpp:1187`-`:1224`)
- **P4 - Zeroed allocation.** `calloc(num, size)` returns zero-filled memory and saturates rather than wraps on
  overflow. (`malloc.hpp:593`, `tests/abi/standalone.c` proves the shape end-to-end)
  **[16:20Z, dromedary: "saturates" is not what upstream does - `malloc.hpp:598` calls `check_mul_overflow` and returns null, so both sides refuse an overflowing product and nothing saturates; the RTM P4 row carries the same correction plus the witnesses. The zero-fill half of this promise is now tested at level 0 and level 1 against the core grant mechanism; see the UC-10 row.]**
- **P5 - Alignment.** `aligned_alloc(a, s)` requires a power-of-two `a` and `s` a multiple of `a`. The page and
  super-page classes are naturally aligned because windows are aligned and Fibonacci splits preserve alignment.
  (`malloc.hpp:676`, README `:292`)
- **P6 - Introspection.** `musage()` reports the mapped capacity of published windows and dedicated mappings,
  and reading it does not change the heap. Per-class variants exist. It is *capacity*, not live payload; the
  README says so explicitly and warns that RSS additionally carries side metadata and up to ~2 MiB of
  unpublished spare backing per owner. (README `:210`, `malloc.hpp:570`)
- **P7 - Cross-thread free.** A block allocated on one worker and freed on another is routed to the owning
  arena through the owner's inbox, and drained by the owner, with an overflow list when the inbox is full.
  (`arena.hpp` `__remote_push` / `__remote_drain` / `__poll_remote`, `src/mpsc_free.hpp`)
- **P8 - Startup provisioning.** `__boot_abcmalloc()` per worker pre-maps and write-prefaults windows to a byte
  budget or per-class demand, so the first allocation in the hot path does not fault. (README `:214`)
- **P9 - Teardown.** An arena can be destroyed and its memory returned. (`~__arena()` opens with
  `__remote_drain()`, `arena.hpp:866`; `tests/fib/teardown.cpp`)
- **P10 - Ownership discipline.** Each allocation belongs to its provider. Mixing `abc::alloc` with the host's
  `free` is user error, stated as a warning. (README `:121`)
- **P11 - Predictability.** Fixed-stride runs for small objects, Fibonacci buddy for page grants, dedicated
  mappings for huge requests; latency is the point, so no operation takes a lock on the single-thread profile.
  (README `:23`-`:29`, `:263` design table)

### 1.3 What the C++ explicitly does *not* promise

Recorded so nobody later reads a gap as a bug.

- No `malloc_usable_size` (README `:148`), despite `__size_of_alloc` existing internally.
- Freestanding builds default to single-threaded; threading requires `MICRON_ABC_MT`. (README `:198`)
- Interposition is weak: another allocator can win the symbol. (README `:121` warning)
- `harden.hpp` (redzones, guard writes) is an optional layer, off by default on several profiles.

---

## 2. Use cases, extracted from the C++ examples and tests

This is the spec's spine. Each use case is one thing a user does, with the C++ artifact that shows it and the
one test that proves the Rust port does it. Deliberately one scenario per row - breadth comes later.

|UC|Use case, in the user's terms|C++ evidence (example / test)|Rust test today|Status|
|---|---|---|---|---|
|UC-01|Allocate, fill it, read it back, free it|README `example.cpp` `:97`-`:109`; `tests/simple.cpp`|`uc01_alloc_write_read_free`|**new, being run now**|
|UC-02|Grow a block, keep the leading bytes|~~`tests/realloc.cpp` step 2~~ **corrected by RTM review**: that file never calls `realloc` (alloc+memcpy+free, verified); real witnesses `tests/rigor/abcmalloc_realloc.cpp:115`-`:145` (`keep = mn(n0,n1)` at `:135`) and `tests/abi/standalone.c:16-21`|`uc02_grow_preserves_content`|**new; PARTIAL: `keep=64` on a 64-byte block exercises only the degenerate `keep==old` arm**|
|UC-03|Shrink a block in place|~~`tests/realloc.cpp` step 3~~ **corrected by RTM review**: same defect; semantic source `arena.hpp:1195`-`:1209` + `abcmalloc_realloc.cpp:211`-`:222`|`uc03_shrink_is_in_place_and_keeps_the_block_live`|**new**|
|UC-04|Reject a pointer that is not mine|~~`tests/doctor/wild.cpp`~~ **corrected by RTM review**: `wild.cpp` is a signal/fault-injection test (`:35` `tgkill`); real witnesses `rigor/abcmalloc_harden.cpp:152` and `rigor/abcmalloc_cross_sized.cpp:115`|`uc04_second_arena_refuses_a_foreign_block`|**new; strongest level-0 test in the suite**|
|UC-05|Zero-size and null are handled, not errors|`tests/broad.cpp` edge cases; `malloc-c.hpp`|`uc05_zero_and_null_are_not_errors`|**new**|
|UC-06|Ask how much the heap holds, without disturbing it|~~`tests/core/abcmalloc_info.cpp`~~ **corrected by RTM review**: that file asserts nothing (`:19` is `return 1;` after console prints)|`uc06_usage_is_reported_and_queries_are_side_effect_free`|**new; FALSE GREEN: two assertions compare a value to itself; rename or add snapshot-diff (RTM U3)**|
|UC-07|Trust the alignment for the size class|`tests/alignment.cpp`; `tests/rigor/abcmalloc_c_aligned.cpp`|`uc07_page_class_grants_are_page_aligned`|**new**|
|UC-08|Churn: allocate/free repeatedly, no aliasing, no exhaustion|`tests/core/abcmalloc_leak.cpp`; `tests/fib/reuse.cpp`|`uc08_churn_alloc_and_free_without_aliasing`|**new**|
|UC-09|Destroy the arena, return its memory|`tests/fib/teardown.cpp`; `~__arena()` `arena.hpp:866`|`uc09_arena_teardown_returns_its_memory`|**NOT A TEST: body is `drop(a)` with no assertion (RTM U6); either assert or delete and record UC-09 as HELD pending U11**|
|UC-10|`calloc`: zeroed memory for an object array|~~`tests/abi/standalone.c` (`calloc(32,1)`, check `p[31]==0`)~~ the fuller witness is `is_zeroed.cpp:24-38` (cited bare, as elsewhere in these docs - the file is not vendored in this tree), with the caveat that `is_zeroed.cpp:26` shows upstream swapped the `calloc` line for `abc::malloc`, so it proves *fresh memory arrives zeroed*, not that `calloc` zeroes|~~none~~ `uc10_zeroed_grant_is_cleared_across_its_committed_extent` in `fibmalloc-core/tests/uc_slice_test.rs` (level 0, core altitude); `uc10_calloc_sam.rs` (facade entry, `c1aa505`); `uc10_calloc_matrix_sam.rs` (level 1, six cases, `bcb6843`)|~~**absent** - needs the top layer (§3.2)~~ **[16:20Z, dromedary: tested at level 0 and level 1, committed and passing, and zero-fill is a core mechanism via `Arena::push_zeroed`, so the capability no longer depends on the crust to be real. D2 is NOT settled and this row must not be read as settling it: §3.2 defines D2 as per-thread arena resolution (`:208`) and says it is "the single decision that unblocks UC-10 to UC-13" (`:212`). What the two tests actually do is enter through the two facade routes that exist today, measured rather than assumed - `Allocator::alloc_zeroed` (`fibmalloc/src/lib.rs:606`) goes through `with_arena` (`:577`), which is a single process-wide arena behind `GLOBAL_ARENA.lock`, i.e. neither of D2's two written options; `Heap::alloc_zeroed` (`:775`) is the caller-owned-arena shape, which is the second option. So the row is evidence about the mechanism and about both candidate routes, not a ruling on the resolution question. The drop-in `calloc` symbol stays pending D1, which §2 records as built but not ratified (`:114`). Re-read 17:10Z: the "tested at level 0" phrase above credited the facade file, which by this project's dashboard rule proves an entry (`E`) and not a level-0 scenario. The level-0 test is now the core one in the cell; the facade file is unchanged in role, only mislabelled in that earlier stamp. Also correcting the witness this cell originally rested on: `is_zeroed.cpp` proves fresh memory arrives zeroed, not that `calloc` zeroes. Sweep numbers are in RTM §UC-10.]**|
|UC-11|Aligned allocation for SIMD/page structures|`tests/rigor/abcmalloc_align_predicate.cpp`; README `:263`-`:292`|none|**absent** - API-A05 unstarted|
|UC-12|Free from a different thread than the allocator|`tests/fib/remote_poll.cpp`, `queue.cpp`; P7 above|`uc12_remote_free_scenario_sam.rs` (level 0, core altitude); `uc12_remote_free_matrix_sam.rs` (level 1, ten cells); `fibmalloc/tests/uc12_remote_free_sam.rs` (facade entry, four cells); the arena U12 unit cells in `fibmalloc-core/src/arena_test.rs`|**closed at all four levels 2026-12-29; D3 ruled (§3.2).** `RemoteFree<'a>` (Send + Sync) is the only producer handle; it validates ownership, queues into the bounded inbox + overflow rings, and the owner reclaims through `Arena::reclaim_remote`/`Heap::reclaim_remote` or `Arena::teardown`. Breadth: `mpsc-cross-thread` 7 killed of 14 (6 runtime + 1 labelled hang) and 7 measured equivalences whose premises `mpsc_equivalences_rest_on_measured_premises_sam` re-reads; `remote-core` 11 of 11 killed; `remote-facade` 1 of 1 killed; zero gaps, masked, or ungraded rows, restored in every report under `fibmalloc-sam-tools/evidence-sam/`.|
|UC-13|Pre-warm a worker's arena before the latency-critical loop|README `:214` (`__boot_abcmalloc`, `FIBMALLOC_BYTES_PER_WORKER`)|~~partly, as `boot()` machinery~~ `uc13_boot_prewarms_the_first_window_so_the_hot_loop_maps_nothing` in `fibmalloc-core/tests/uc_slice_test.rs` (level 0, core altitude, `3d4a57d`); `uc13_prewarm_matrix_sam.rs` (level 1, six cases c01-c06, `3d4a57d`); `initial_windows` config seam (`68a6898`)|~~**API-level entry absent**~~ **[22:17Z: the entry exists and is now swept, so the cell was stale. `Heap::boot` (`fibmalloc/src/lib.rs:765`) forwards to `Arena::boot` and is carried by two `prewarm-facade` edits killed against the facade module - a route that skips the arena and a route that inverts the answer - both witnessed by `heap_release_spare_routes_to_the_arena_release`, the facade cell that boots and then reads `window_count == 1`. This is an entry (`E`) proof, not a level-0 one, by the rule row 5's cell records: the level-0 test is the core-altitude `uc_slice_test.rs` case, and the level-1 matrix is the six-cell file. Breadth (`B`) is five `prewarm-*` rounds over 20 distinct edits and 44 sweeps, union killing 16, four measured equivalences (`c05f8fb`), recorded under `fibmalloc-sam-tools/evidence-sam/prewarm-*.txt` and read back by `prewarm_union_closes_the_row_sam`. The byte budget was unreachable as a test target until `initial_windows(bytes)` was extracted from the folded `INITIAL_WINDOWS` (`68a6898`), because `BYTES_PER_WORKER = 0` at `[c298]` collapses the whole curve to one window. Three omissions are recorded with measured reasons in `mutate_rounds_prewarm.rs` rather than papered over as equivalences: deleting `hint_class += 1` is the demand loop's only termination at zero demand and `Runner` has no child timeout, so it would hang the sweep; `hint_class: 1` at `ArenaState::new` cannot be scoped because `pub fn new() -> Self {` occurs twice in `arena.rs` and `fn_span` rejects an ambiguous signature; the demand-loop body is unreachable while `CLASS_DEMAND` is all zero at `[c305]`. D2 stays unsettled and this row does not settle it: `Allocator`'s process-wide arena still maps nothing until first use, which is the §3.2 resolution question, not a test gap.]**|
|UC-14|Request a batch, get a whole span back, divide it into objects, hand the whole span back as one unit|`tests/fib/run_batch.cpp`; `__arena::push`/`__arena::pop` (`arena.hpp`), cited as the upstream artifacts the port's `[arena-push-1]`-`[arena-push-12]` and `[facade-lib-balloc-in-1]`-`[facade-lib-retire-in-2]` markers track; not vendored in this tree, same convention as the UC-10 cell|~~none~~ `uc14_batch_family_grants_divides_and_returns_whole_spans` in `fibmalloc-core/tests/uc14_batch_scenario_sam.rs` (level 0, core altitude, `93d90ab`); `uc14_batch_matrix_sam.rs` (level 1, eight numbered cells c01-c08 plus `batch_matrix_shipped_profile_sam`, `93d90ab`); `fibmalloc/tests/batch_family_sam.rs` (facade entry, ten tests, `132709a`); nine `Arena::push`-family unit witnesses in `fibmalloc-core/src/arena_test.rs` (`push_*`, `hot_pop_*`, `spill_hot_*`, `pop_after_*`)|**closed at all four levels** **[00:45Z, dromedary: authored now. The dashboard row this maps to is row 13, not row 14; dashboard rows and UC ids are different numbering, which is why the files are `uc14_*`. M, E, S, and B are each satisfied at the altitude the promise lives, which is the core: the mechanism is `Arena::push`, and `balloc_in` is a thin facade over it. Breadth is one hand-authored `batch-*` round family (`mutate_rounds_batch.rs`) over 24 distinct edits and 52 sweeps: the fourteen `push` edits judged three times (unit battery 12 kills, level-0 scenario 7, level-1 matrix 8) and ten facade entry edits judged once (facade battery 5). Union kills 17 of 24; the other seven are measured equivalences whose source premises `batch_equiv_premises_stay_true_sam` re-read, recorded under `fibmalloc-sam-tools/evidence-sam/batch-*.txt` and read back by `batch_union_closes_the_row_sam`. Two pre-registered labels were wrong and are corrected here rather than quietly: `class table index granularity halved` was claimed equivalent at the unit battery but is killed there (the reuse test drives push's own spill-then-re-serve, and a shifted /32 index parks into a different magazine than the one the re-serve reads), and `whole-tier bound one rung short` was claimed an integration kill but survives all three batteries, because `FIB_DIAGNOSTIC == 0` makes push's tier arm and `allocate`'s direct arm coincide at `FIB_DIRECT_LIMIT` over the same parked list. One survivor was a real blind spot, not an equivalence: deleting push's own `spill_hot()` left the other 425 tests in the arena battery passing and failed only the witness added for it, because the redundant flush inside `take_slot`/`whole` masks it on every route except the cached-slot one; `push_spills_a_too_big_hot_block_before_serving_a_cached_slot` (`f3b1f90`) closes it, and `batch_too_big_spill_masking_is_measured_at_full_battery_sam` re-reads the full-battery report (`evidence-sam/batch-core-FULLBATTERY-*.txt`) that shows the masking, since no filtered sweep produces it. No claim here is a compile or const-eval kill: all 32 runtime judgments are runtime and `batch_no_compile_claims_sam` fails if that changes. What this row does not claim: it is not the `run-batch` profile variant §4 rule 2 mentions (this port has no profile variants; `LAUNDER`/`REDZONE` are const-false, which is row 14's open question), and it does not settle D2, since `balloc_in` takes the arena as a parameter rather than resolving a per-thread one. UC-14 was also not in §2 before this row existed, which is why the surrounding prose still enumerates only UC-01..UC-13.]**|
|UC-15|Make the whole process allocate from fibmalloc, by installing it as the allocator, with no changes to the code that allocates|**no C++ analogue exists, and this is the honest state of the cell rather than an unsearched claim:** the C++ replaces `libc` with 9 weak symbols (§3.2, the **D1** bullet) and has no Rust-process concept, so the promise is ported as D1's option (b), a *separate* promise from the `extern "C"` one, which is UC-16/row 12; the C++ sources are not vendored in this tree at all (verified: `find . -name '*.cpp'` empty), the same convention as the UC-14 cell|~~none~~ `fibmalloc/tests/global_allocator_sam.rs` (9 tests, `3335484`, on `origin/master`): `the_global_allocator_is_actually_ours` proves the substitution took (the binary's own `#[global_allocator] static ALLOC: fibmalloc::Allocator`, `:14`), `std_containers_work_on_the_arena` and `std_formatting_from_many_threads_survives` prove the crate serves allocations it did not ask for, including libtest's own, and `concurrent_allocation_is_serialised` is the only test anywhere that puts two threads on the one process-wide arena lock at once|**defined now [02:56Z, dromedary: added as this table's last row, and the reason row 11's S read ✗ is this row did not exist, not that no scenario does. The promise lives at the facade/crust altitude, so its level-0 test is a crust integration binary, which is what this file is; `M ✓ E ✓ S ✓` are each satisfied by the artifact above and re-measured at 9/9 in 0.21s. Two things the row must not claim: it does NOT ratify D1 (§3.2's status note, "D1 is **built but not ratified**"; option (b) is built, and this row is evidence about the built thing, not a ruling); and it does not cover the `extern "C"` drop-in, which is row 12/UC-16, judged by a *preloaded child* because `fibmalloc-abi` is `staticlib`/`cdylib` with `test = false` and installing strong `malloc` inside a test binary would hijack the harness. B is now closed at 100: the crust is swept by `galloc-crust` (15 killed, 3 labelled equivalences of 18, `evidence-sam/galloc-crust-20261229-093347.txt`) and `galloc-inherent` (14 killed, 1 labelled equivalence of 15, `galloc-inherent-20261229-093426.txt`), with zero gaps. The new witnesses kill a hidden allocation in `fa_dealloc` (`null_frees_do_not_let_the_arena_allocate`) and the never-booted zeroed placeholder (`process_arena_is_booted_with_new_state`); the four survivors are measured equivalences under `alloc`'s unspecified-content contract and the single `Guard` around the boot flag. Also recorded so the next reader does not repeat it: this battery was invisible to the docs for all of its existence - it is cited in committed sweep evidence, as the `cargo:` line of `usage-route-NOIDENTITY-20261225-061051.txt`, and in no workspace doc before this row.**|
|UC-16|Replace the `libc` allocation symbols in a C program at link or load time, with no change to that program's source|**the promise the C++ was built for, so unlike UC-15 it has a direct analogue:** §3.2's **D1** bullet records the C++ shipping 9 weak symbols, while this port ships 13 strong `#[unsafe(no_mangle)] pub unsafe extern "C"` definitions (`fibmalloc-abi/src/lib.rs`, the `EXPORTED: [&str; 13]` const, verified: 13 matching `fn` definitions, and the crate's own note on glibc says it is glibc's *weak* `malloc_usable_size` and `posix_memalign` that these strong definitions override). Strength is the difference with teeth: a strong definition displaces glibc's weak ones at link time and wins the lookup under `LD_PRELOAD`, so both deployments the crate documents are in scope, not one. C++ sources are not vendored (verified: `find . -name '*.cpp'` empty), same convention as the UC-14 and UC-15 cells|~~none~~ `fibmalloc/tests/abi_interpose_sam.rs` (5 tests; added `57248ca`, current as of `77b29bc`): `interposed_symbols_serve_a_real_process` is the level-0 scenario, a self-exec that re-runs its own body as a child with `LD_PRELOAD` on the built cdylib and then walks 16 numbered sections of behaviour through the real symbols (foreign-address refusal, foreign `free`/`realloc`, the live grow-and-free cycle, `cfree` as alias, the aligned family and the rule separating `aligned_alloc` from `memalign`, the page-aligned pair and the `pvalloc` round-up, `posix_memalign`'s three rejection arms plus its null-out-parameter rule, `calloc`'s product check, `realloc(p,0)`, alignment surviving `realloc`, the pinned `malloc_trim`/`mallopt` conventions, and the `errno == ENOMEM` report); `published_c_surface_is_the_same_three_ways` reconciles the `fn` definitions, the crate's `EXPORTED` const, and the built artifact's dynamic symbol table; `static_archive_supplies_each_entry_point_exactly_once` covers the `.a` deployment. The oracle discriminates by outcome and both sides were run: without the preload the child fails its first assertion (glibc answers a `malloc_usable_size` question about a stack address with a nonzero number; a hand-run variant of the same sequence faulted at exit 139, and neither outcome is ours), with it the child exits 0, so a green parent proves our symbols won the lookup rather than that the checks were vacuous. Supporting premise battery `fibmalloc/tests/libc_surface_sam.rs` (9 cells, `0336d60`, p01 comment corrected `e495188`) is *not* the scenario: `fibmalloc` does not depend on `fibmalloc-abi` (verified: the crate's `Cargo.toml` lists only `fibmalloc-core`, and its one `fibmalloc-abi` mention is a comment on why the core is pinned by path), so the matrix binary links no ABI code and no edit to the shim can move a cell of it|**closed at M, E and S; B is ½ and the open work is named [03:12Z: registered so the promise has a scenario to be scored against, which is the same reason UC-15 exists. `M ✓ E ✓` were already true. `S ✓` is new and rests on the child above, judged at the altitude the promise lives (a linked artifact, not a unit test), by the structural argument UC-15's cell makes for itself: `fibmalloc-abi` is `staticlib`/`cdylib` with `test = false`, so a test inside that crate would install strong `malloc` over the harness. Breadth is one hand-authored `libc-abi` round (`mutate_rounds_libc.rs`) of 19 distinct ABI edits over 11 scopes, swept against that child alone and read back by `libc_union_closes_against_the_committed_report_sam`, recorded at `fibmalloc-sam-tools/evidence-sam/libc-abi-NOIDENTITY-20261226-024806.txt`: 8 `KILLED-RUNTIME`, 1 measured equivalence, 10 registered coverage gaps, `masked = 0`, `bad = 0`, `restored = yes`. The equivalence is `free null guard removed`, and its premise is one call in `p01`: `Allocator::dealloc(std::ptr::null_mut())` returns without faulting, without writing through the caller's memory, and leaves a live block intact, so the shim's guard is redundant. Ten survivors are gaps rather than equivalences and stay listed with reasons in `LIBC_GAP_NOTES` rather than being relabelled to tidy the table. Six of the ten are the `errno` channel: the child does poison `errno` to 0 and read it back, but only in §16 and §16b, and both route exhaustion through `memalign` and `posix_memalign`, while §8 and §12 assert a null return without reading `errno` and §13 reads none at all. So the `set_errno(ENOMEM)`/`set_errno(EINVAL)` arms inside `malloc`, `calloc`, `realloc` and `memalign` are never walked, and a removed arm that still returns null is invisible there. `p02` is what makes those survivors gaps rather than equivalences: it pins the exhaustion arm as *reachable* (the largest C-legal layout still prices past the arena's ceiling, and the crust's refusal is observed, not inferred), so a survivor on that path is a hole in the oracle and not a redundant edit. The other four are entry paths the child never calls at all: `malloc` at a size past `isize::MAX`, `realloc(NULL, n)`, `preserved_align`'s clamp (§14's `>= size` and `% 64` checks are both clamp-invariant), and `c_layout`'s zero-size floor (§7c's zero size goes through `aligned_alloc`, a different path). The first sweep also produced a name change worth recording here rather than only in the table: `realloc zero size rewrites errno for a request that succeeded` was predicted as a §13 kill, and survives because `crust::realloc_from_ptr` (in `fibmalloc/src/lib.rs`) frees and returns null on its own for a zero `new.size()`, so deleting the shim's arm leaves both of §13's assertions passing while quietly writing 12 into `errno` on a path that did not fail. B is now closed at 100: `libc-abi-20261229-093437.txt` measures 18 killed, 1 measured equivalence (`free null guard removed` on premise `p01`), and 0 gaps, after §26 added the alignment assertion that kills `preserved_align clamp dropped`; the `errno` arms and uncalled paths are covered by §17-§25. Two things this row must not claim: it does not ratify D1 (§3.2, "D1 is **built but not ratified**"; this is evidence about the built shim, not a ruling on shipping it), and it does not claim the matrix or the in-process battery exercises the symbols, which the dependency check above shows they cannot.**|

UC-01 to UC-08 run against `Arena` directly. UC-11 to UC-13 could not until the facade and ABI crates landed;
~~UC-10 to UC-13 could not until the facade and ABI crates landed~~ **[16:20Z: UC-10 is no longer in that set - it can, does, and both its tests are committed; see its row]** they now have a top-level API to run against,
which the note below records, and their tests are still unwritten. ~~**[00:45Z: UC-14 is added as this table's last
row, and~~ **[00:45Z: UC-14 is added, and~~ unlike UC-11 to UC-13 it is tested at every level this rule asks for; its
mechanism lives in the core (`Arena::push`), so its level-0 scenario is a core-altitude file rather than a
`uc_slice_test.rs` case. UC-11, UC-12 and UC-13's cells above remain the current state of those rows.
**[02:56Z, dromedary: UC-14 is no longer this table's last row - UC-15 is added above for the process-allocator
promise, which is dashboard row 11. The rows and the UC ids stay different numbering, as UC-14's own cell records
(it is row 13). UC-15 exists because row 11's S column read ✗ on the strength of there being no UC to satisfy, not
because no scenario existed: `global_allocator_sam.rs` has been committed and passing since `3335484`. Adding the
row is what makes that scenario count, and it is why the surrounding prose here enumerated only UC-01..UC-13,
then UC-01..UC-14.**  **[03:12Z: UC-16 is now this table's last row, for the `extern "C"` drop-in promise, which is
dashboard row 12. UC-15's cell already pointed at it as "UC-16/row 12" before the row existed, so that reference is
now a live one instead of a forward promise. The enumeration above runs UC-01..UC-16. Row 12's S flips on the
strength of `abi_interpose_sam.rs` alone, and its B is now 100 after §17-§26 close all nineteen edits to 18 kills and one measured equivalence; both are stated in the row.**

> **Status note, 05:12Z.** The sentence above said "there is no top-level API yet - that is the substance of
> §3.2", which the tree no longer supports: `fibmalloc` provides `Allocator` (`impl GlobalAlloc`), `Heap`, and
> free functions, and `fibmalloc-abi` exports 13 `extern "C"` symbols as a `cdylib`/`staticlib` with `LD_PRELOAD`
> interposition verified by test. UC-10 (`calloc`), UC-11 (aligned allocation) and UC-13 (pre-warm) therefore have
> an API now; their Rust-test column still reads `none` because nobody has written the tests. ~~UC-12 (cross-thread
> free) has no entry point either way.~~ **[2026-12-29: stale. D3 is ruled in §3.2 and UC-12 has `RemoteFree`,
> the owner drain, a level-0 scenario, a ten-cell level-1 matrix, and a four-cell facade battery; see its row.]** Note what this does *not* mean: D1 is **built but not ratified**. The code
> took options (a)+(b) while the decision stands open, and §3.2 says an agent should not pick it, so the decision
> is left to the owner with the implementation state recorded, not closed.

### 2.1 Measured run of the vertical slice (05:51, this draft)


```text
running 9 tests
uc01_alloc_write_read_free ... ok
uc02_grow_preserves_content ... ok
uc03_shrink_is_in_place_and_keeps_the_block_live ... ok
uc04_second_arena_refuses_a_foreign_block ... ok
uc05_zero_and_null_are_not_errors ... ok
uc06_usage_is_reported_and_queries_are_side_effect_free ... ok
uc07_page_class_grants_are_page_aligned ... ok
uc08_churn_alloc_and_free_without_aliasing ... ok
uc09_arena_teardown_returns_its_memory ... ignored (U11/U12)

test result: ok. 8 passed; 0 failed; 1 ignored; finished in 0.00s (compile 5.77s) -- but see the RTM review's caveat, recorded in §8: this suite is untracked, so 8 of 13 level-0 scenarios exist in no commit, and two of the eight greens are weak (UC-06 tautological, UC-09 is the ignored stub).
```

Two honest caveats on that green:

1. **The file cannot be committed on a clean tree.** `resize` is `arena.rs:7018` and exists only in the
   uncommitted U10 work: `git show HEAD:fibmalloc-core/src/arena.rs | grep -c 'pub fn resize'` returns **0**
   (checked 05:52). UC-02 and UC-03 call it, so the whole test file compiles only against the dirty tree. The
   vertical slice for resize therefore waits on the same D-questions as the implementation, not ahead of it.
2. **The suite leaks.** There is no `Drop for Arena`, so each test releases grants but never unmaps windows.
   That is UC-09's gap showing up as a property of the harness, and it is why UC-09 is an ignored stub rather
   than a passing weak test.

---

## 3. The Rust design spec that answers §2

### 3.1 The Rust examples that match the C++ examples

The C++ README's whole program is eight lines. The equivalent in the port today is sixteen, and the difference
is not decoration - it is the missing product layer.

```cpp
// C++ (README:97-109) - what a user writes today
#include <fibmalloc.hpp>
int main() {
  auto *p = abc::alloc(128);
  if (!p) return 1;
  p[127] = 42;
  abc::dealloc(p);
  return 0;
}
```

```rust
// Rust, today (what the port actually offers a caller)
use fibmalloc_core::arena::Arena;
fn main() {
    let mut arena = Arena::new();          // maps nothing
    if !arena.boot() { return; }           // provision windows
    let chunk = arena.allocate(128);       // returns Chunk { ptr, len }, not a pointer
    if chunk.ptr.is_null() { return; }
    unsafe { *chunk.ptr.add(127) = 42; }   // still requires the caller's unsafe block
    arena.pop(chunk.ptr, 0);               // and an explicit release
}
```

```rust
// Rust, target (proposed, NOT yet implemented) - UC-01 as the user should meet it
use fibmalloc_core::{alloc, dealloc};
fn main() {
    let p = alloc(128);
    if p.is_null() { return; }
    // SAFETY: `p` is a live grant of at least 128 bytes from `alloc`.
    unsafe { *p.add(127) = 42 };
    // SAFETY: `p` came from `alloc` in this thread and has not been freed.
    unsafe { dealloc(p) };
}
```

The target form is what §3.2 is for. It is *not* written yet, and it is deliberately not written in this draft:
the API shape is exactly what needs a human decision first.

### 3.2 The four API decisions a human must make

These are the four API decisions the library must settle. They are decisions, not tasks; an agent should
not pick them unilaterally.

- **D1 - Does the Rust port expose a C ABI at all?** RESOLVED 2026-12-26 by the
  project owner: "I'm ok with the surface you have." That is the recommended
  (a) + (b) shape, both as built: `fibmalloc-abi` exposes the `extern "C"`
  symbols and `fibmalloc` carries `impl GlobalAlloc`. Resolution is a decision to
  keep testing the surface, not to freeze it: the row 11 and row 12 evidence is
  what has to stay honest, and both rows now close with zero registered gaps
  (`galloc-crust`/`galloc-inherent` and `libc-abi` sweeps, 2026-12-29) rather than waived.
  Original question, kept for the record: the C++ ships one (9 weak symbols) because replacing
  `libc` is its whole commercial purpose. A Rust port has three options: (a) `extern "C"` symbols behind a
  feature, matching C++; (b) only `impl GlobalAlloc` for Rust programs; (c) only the safe Rust API and let
  downstream crates do the FFI. Each implies a different set of `unsafe` obligations and a different test
  strategy. Recommendation for discussion: (a) + (b), as separate features, because they are different
  promises; but this is the project's product question, not mine.
- **D2 - Where does per-thread arena resolution live?** RESOLVED 2026-12-26 by
  the project owner, ratifying the shape already built rather than either option
  written here: neither a `thread_local!` registry nor a caller-supplied
  `ArenaHandle`. The facade resolves through one process-wide `GlobalArena`
  behind a `SpinLock` (`fibmalloc/src/lib.rs`), which is why it needs the
  `unsafe impl Sync for GlobalArena`, while `fibmalloc-core` stays explicit-arena
  and keeps the `no_std` rule. Consequence to keep in view: that lock is a
  correctness story under contention, not a performance one, and it is separate
  from D3, which still governs what a caller may do with an `Arena` it holds.
  Original question, kept for the record: the C++ hides it behind a thread-local and
  `__boot_abcmalloc()`. In Rust the honest options are a `thread_local!` registry inside the crate (needs a
  std dependency or a hand-rolled TLS, and interacts with the `no_std` rule), or caller-supplied arenas
  (`ArenaHandle` passed around explicitly), which changes the port from a drop-in allocator into an arena
  library. This is the single decision that unblocks UC-10 to UC-13.
- **D3 - Send/Sync, per type, per profile.** RESOLVED 2026-12-29 by the project owner after the
  policy-level block on row 10 was reported and lifted: "you may correct my mistake and you
  may continue". The contract is a table, and the row 10 evidence grades it:

  | Type | Send | Sync | Why |
  |---|---|---|---|
  | `Arena`, `ArenaState`, `Heap` | no | no | single-owner; concurrent access is a compile error |
  | `RemoteFree<'a>` | yes | yes | shared producer handle obtained from `Arena::remote_free_handle`; it borrows the owner immutably and holds no `&mut` |
  | `MpscFreeQueue<N>` | no | yes | producer-side claim/publish is safe across threads; moving the queue itself moves the owner cursor |
  | `Allocator` | yes | yes | process-wide `GlobalArena` behind a `SpinLock` (D2) |

  The cross-thread free path is `RemoteFree::free(ptr, size) -> bool`. The producer validates
  ownership and liveness (`present`) before queuing, refuses null and foreign pointers with
  `false` and no counter change, and pushes a core grant pointer plus its claimed size into a
  bounded inbox (`MpscFreeQueue<64>`) with a second bounded overflow ring (`MpscFreeQueue<64>`);
  at most 128 blocks can be outstanding, and a push beyond that returns `false`. A successful push
  increments `pending`. The owner drains via `Arena::reclaim_remote()` (or `Heap::reclaim_remote()`),
  releasing each payload and decrementing `pending`; `Arena::teardown` drains first and debug-asserts
  that `pending` and both queue counters are clean. `REMOTE_TOMBSTONE_SIZE` is accepted as a
  zero-claimed payload. This replaces the earlier note that D3 was blocked on the owner.
- **D4 - Which C++ capabilities are descoped?** RESOLVED 2026-12-26 by the project owner: **descoped, do not
  track this scope.** `launder`/temporal allocation and the `harden` redzone layer (`LAUNDER=false`,
  `REDZONE=false` today, with the code paths compiled out on them), `mark_at`/`unmark_at` side metadata, and
  `freeze_sheet` read-only windows are **out of scope for the Rust port**; the batch `balloc`/`fetch`/`retire`
  family had already been kept (~~descoped~~ landed and tested at the facade, row 13). The capability-dashboard
  row that stood for this scope (formerly row 14, hardening) is removed from both dashboards and is not to be
  re-added: the port neither claims these capabilities nor scores its lack of them. The inert switches already
  in `fibmalloc-core/src/config.rs` (`REDZONE`, `REDZONE_SIZE`, `LAUNDER`) stay as shipped defaults; no redzone
  or laundering behaviour is to be built. The C++ surfaces remain catalogued in Appendix A, so the descope is
  recorded against a listed scope, not an unmeasured one.

### 3.3 What the Rust system must additionally guarantee, that C++ could not state

These are the Rust-focused requirements, and they are the ones a Rust expert should review hardest.

|ID|Guarantee|Why it is Rust-specific|Current state|
|---|---|---|---|
|C01|The threading model is a compile-time fact, not a convention|`Send`/`Sync` can *prove* single-owner discipline; C++ can only document it|expressed: D3 table; `Arena`/`Heap` `!Send + !Sync`, `RemoteFree` `Send + Sync`, `Allocator` `Send + Sync`|
|C02|Ownership and liveness proven by the callee|`size_of_alloc(p) == 0` makes a foreign free a `false` return instead of UB|held in the machinery, untested at API level|
|C03|A small, named, documented unsafe boundary|three `#[allow(not_unsafe_ptr_arg_deref)]` in `arena.rs`; each needs the treatment `resize` got|held, partially reviewed|
|C04|Allocation failure is a value|no panic, no abort, on any size|held in `allocate`, unproven above it|
|C05|The allocator never allocates through itself|`no_std`, raw syscalls, no `GlobalAlloc`|held; must survive D1/D2|
|C06|Layout parity is compile-time checkable|const asserts replace `static_assert`|held|
|C07|Memory handed back is provably unused|`Drop` is where this becomes a Rust guarantee, not an API call|absent (U11/U12)|
|C08|Cross-thread free is a designed path|needs D3 before it can be written safely|held: `RemoteFree` producer handle, bounded inbox+overflow, owner drain in `reclaim_remote`/`teardown`|
|C09|Shared read while another thread allocates|`!Send` makes this unrepresentable, which is safety by absence, not a design|held: owner types stay `!Send + !Sync`; producers share only `RemoteFree<'a>`|

---

## 4. Tests: one scenario per use case, then breadth underneath

Two altitudes, and the distinction matters (this is the user's, and it fixes terminology that fibmalloc's own
source uses for something else - upstream uses "slice" once, about an L3 cache):

- **Depth** = the vertical slice of coverage for *one* capability. Thin, end-to-end, one small test per use
  case. That is `fibmalloc-core/tests/uc_slice_test.rs`, UC-01 to UC-09, mapped 1:1 to §2.
- **Breadth** = the horizontal slice across *all* capabilities. That is the existing unit suites
  (`src/arena_test.rs`, 10,300 lines; `src/runs_test.rs`; `tests/gate_test.rs`; `tests/mpsc_test.rs`), which
  cover machinery deeply but never compose into a user scenario.

The plan for each use case, in order:

1. **Level 0, the scenario test.** One test, named `ucNN_*`, asserting the promise in §2 in words a reviewer
   can check against the C++ test it came from. Small on purpose: 20-40 lines.
2. **Level 1, the drill-down.** For the same UC, the matrix: size ladder, boundary values, negative cases, and
   the profile variants (`run-batch`, and `LAUNDER`/`REDZONE` where relevant). This is where breadth is added,
   and it is the part currently missing for `resize` entirely (§9.7 of the plan).
3. **Level 2, the invariant sweep.** Mutation testing on the code the UC exercises, so a passing scenario test
   is shown to depend on real logic rather than luck. ~~The tooling exists (`scripts/mutate-*.py`,
   `fib-mutate-sam`).~~ **[00:45Z: that tooling is gone; the Python scripts were retired. The live tooling is the
   Rust harness in `fibmalloc-sam-tools` (`src/mutate.rs` for the engine, `src/mutate_rounds_*.rs` for the
   hand-authored round tables, `tests/mutate_*_sam.rs` for the sweep batteries), and every recorded report lives
   in `fibmalloc-sam-tools/evidence-sam/`.]**

Rule the RTM expert should enforce, per §2 row: **no UC without a Level-0 test; no Must-level UC without a
Level-1 drill-down; no UC marked delivered without a Level-2 sweep.** ~~By that rule, today's honest score is:
UC-01 to UC-08 have Level-0 tests as of this draft, zero have Level-1 or Level-2, and UC-09 to UC-13 have
nothing.~~ **[00:45Z: that score was stale when read against the tree, and it is more stale now. Rows 1-9 and
row 13 of the dashboard are closed with level-0, level-1 and level-2 evidence; UC-14 in particular has all
three plus the facade entry battery. UC-11 and the drop-in ABI rows are the ones that still have
nothing. **[2026-12-29: UC-12 is no longer in that set - D3 is ruled in §3.2 and the scenario,
matrix, and facade battery exist. UC-11 is the only "still nothing" row left.]**]

---

## 5. Traceability spine

Every layer links down and up, so an auditor or a new worker can start from either end.

```
Promise (§1: P1-P11)
   -> Use case (§2: UC-nn)
      -> Rust expression (§3: API row / D1-D4 / C0n)
         -> Level-0 scenario test (§4: ucnn_*)
            -> Level-1 drill-down (matrix, profile variants)
               -> Level-2 mutation sweep
      -> Existing machinery coverage (src/arena_test.rs, unit ids U1..U12)
```

The existing internal ledger (74 upstream names, 58 landed) stays what it is: a *mechanism* checklist. It is
not, and should not pretend to be, a requirements record. §2 is the requirements record.

---

## 6. Sign-off

|Section|Reviewed|Approved|Notes|
|---|---|---|---|
|§1 Promises P1-P11|☐|☐||
|§2 Use cases UC-01..UC-13|RTM reviewed 01:29|☐|four provenance cells were wrong and are corrected; UC-06 is a false green; UC-09 is not a test. **[00:45Z: UC-14 was added after that review, so this row's range no longer covers the table; UC-14's own provenance is asserted from markers, not from a vendored C++ file, and it has not been RTM-reviewed.]**|
|§3.2 Decision D1 (C ABI scope)|☑|☐|owner 2026-12-26: keep the surface as built, (a)+(b); row 11/12 gaps closed by witnesses and clean sweeps, not waived|
|§3.2 Decision D2 (arena resolution)|☑|☐|owner 2026-12-26: ratifies the built shape, process-wide `GlobalArena` under a `SpinLock`, not TLS and not `ArenaHandle`|
|§3.2 Decision D3 (Send/Sync contract)|☑|☐|owner 2026-12-29: contract table ruled; `Arena`/`Heap` `!Send + !Sync`, `RemoteFree` `Send + Sync`, `MpscFreeQueue` `Sync`-only, `Allocator` `Send + Sync`|
|§3.2 Decision D4 (descoped capabilities)|☑|☐|owner 2026-12-26: descoped, not tracked; the hardening dashboard row is removed and must not be re-added|
|§4 Test altitudes and the three-level rule|☐|☐||

Reviewer roles, per the user's instruction at 05:49: **Rust expert** on §3 (shape, unsafe boundary,
threading), **RTM expert** on §2 + §4 + §5 (completeness both directions), **David** on everything. D1, D2 and D4
are recorded as ruled (D4 by descope); D3 was ruled on 2026-12-29 (see §3.2).

## 7. Sources consulted for this document

- C++ reference: `fibmalloc-upstream-sam/README.md` (404 lines: features `:22`-`:29`, example `:97`, warning
  `:121`, `musage` semantics `:210`, boot hook `:214`, design table `:263`, aligned API `:263`-`:292`),
  `src/malloc-c.hpp`, `src/malloc.hpp`, `src/arena.hpp`, `src/tapi.hpp`, `src/mpsc_free.hpp`.
- C++ tests: `tests/simple.cpp`, `realloc.cpp`, `alignment.cpp`, `is_zeroed.cpp`, `leak.cpp`, `broad.cpp`
  (810-line declared scope: edge cases, stress, fuzz, alignment, thread safety), `core/abcmalloc_{alloc_free,
  info, leak,vet}.cpp`, `abi/{standalone.c,standalone.cpp,c_caller.c,freestanding.cpp,provider.cpp}`,
  `fib/{reuse,spare,teardown,reclaim,remote_poll,queue,retention,subtree,temporal,failure,descriptor}.cpp`,
  `rigor/abcmalloc_{realloc,sizes,aligned,huge_boundary,cross_sized,persistent,cache_grants,core_allocators}.cpp`,
  `doctor/{wild,faults,dtor_order}.cpp`.
- Rust port: `fibmalloc-core/src/{lib,arena,config,va,region,runs,gate,mpsc}.rs`, `tests/{gate_test,mpsc_test}.rs`
  (`gate` here is the upstream C++ `__fib_gate` allocator primitive).

---

## Appendix A - the complete C++ scenario catalog (the source of the use cases)

69 artifacts under `fibmalloc-upstream-sam/tests/`, listed as measured at 05:52. This is the universe the
requirements spec is distilled from: each UC in §2 must be traceable to at least one line here, and any artifact
that maps to *no* UC is a signal the spec is missing a use case. The RTM reviewer's first job is to attack this
table.

|Group|Files|What kind of scenario they contribute|
|---|---|---|
|top-level (16)|`simple` `primary` `tree` `list_strings` `shuffle` `fuzz` `fuzz_conv` `extensive` `extensive_tiered` `stress` `threading` `broad` `leak` `realloc` `alignment` `is_zeroed`|the end-user shape: minimal alloc/free, size sweeps, random churn, multithreaded churn, realloc semantics, alignment predicates, zeroed-content verification|
|core (6)|`abcmalloc_alloc_free` `abcmalloc_arena` `abcmalloc_imm` `abcmalloc_info` `abcmalloc_leak` `abcmalloc_vet`|the API-name contract: alloc/dealloc pairs, arena lifecycle, immutable/profile behaviour, `musage` introspection, leak-freedom, a general vet pass|
|fib (17)|`descriptor` `failure` `legacy` `queue` `reclaim` `remote_poll` `retention` `reuse` `run_batch` `spare` `subtree` `teardown` `temporal` `tree` `worker_failure` `workers` + `sparse_window.hpp`|the internals a user still depends on: run descriptors, failure paths, spare/window retention, slot reuse, the remote inbox and its polling, teardown and reclamation, batch profiles, multi-worker behaviour|
|rigor (17)|`abcmalloc` `abcmalloc_align_predicate` `abcmalloc_c_aligned` `abcmalloc_cache_grants` `abcmalloc_core_allocators` `abcmalloc_cross_sized` `abcmalloc_harden` `abcmalloc_huge_boundary` `abcmalloc_persistent` `abcmalloc_realloc` `abcmalloc_sizes` `abcmalloc_soak` `abcmalloc_soak_mt_realloc` `abcmalloc_soak_rand` `abcmalloc_soak_serial_bulk` `abcmalloc_stress` `abc_overlap_probe`|the edge-and-endurance layer: class boundaries, huge-object boundaries, cross-size realloc, cache-grant accounting, harden/redzone behaviour, soaks, overlap detection|
|doctor (6)|`dtor_order` `faults` `overflow` `selftests` `structdump` `wild`|diagnostics and hostile input: destructor ordering, fault injection, arithmetic overflow, layout dumps, wild-pointer frees|
|abi (7)|`standalone.c` `standalone.cpp` `standalone.sh` `c_caller.c` `freestanding.cpp` `provider.cpp` `second.cpp`|the integration contract: boot hook then C/POSIX calls (`calloc`/`realloc`/`free`), a pure-C translation unit, freestanding linking, provider selection, two-TU builds|

Three notes on reading this table against §2:

- The `abi/` group is the only place the *drop-in* promise is exercised, and it is the group we cannot port at
  all until D1 and D2 are ruled. That is why UC-10..UC-13 have no tests rather than weak tests. **[16:18Z, dromedary: false for UC-10 as of `c1aa505`/`bcb6843`; UC-11 to UC-13 still have none, and the reasoning holds for them.]**
- `threading.cpp`, `soak_mt_realloc.cpp`, `remote_poll.cpp`, `queue.cpp`, `workers.cpp`, `worker_failure.cpp`
  are all facets of one promise (P7, cross-thread free) that is one use case (UC-12) with a large level-1
  drill-down. Do not let their count inflate the UC list; do let it size the breadth work.
- `doctor/faults.cpp` and `fib/failure.cpp` plus `stress.cpp` are the two-sided negative/positive pair: a
  negative test paired with the positive it must not false-pass. Any level-1 case list that has only positive
  assertions is incomplete by this project's own standard.
