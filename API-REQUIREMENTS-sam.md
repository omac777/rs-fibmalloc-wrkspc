# API requirements, expressed the way a Rust user will meet them

Written 2026-12-21 05:35, in response to: "clarify requirements with respect to a Rust-focused set of
requirements the system provides capabilities for ... map it to the reference committed C++ fibmalloc ... map
it to the existing Rust implementation ... I care about the high-level APIs the real user will ultimately be
faced with ... those are the ones I want gated."

Citations are indicative, not audited. The unit of this document is the **promise a caller can rely on**, not
the line of code that implements it.

## The measured starting point

Three facts, each measured at 05:34 this pass, that reframe where the project actually is:

1. **The C++ ships a C ABI**: `src/malloc-c.hpp`, 128 lines, 11 weak/retain interposition attributes, 9
   distinct entry points: `malloc`, `calloc`, `realloc`, `free`, `aligned_alloc`, `memalign`,
   `posix_memalign`, `valloc`, `pvalloc`. That is what a real user of the library is faced with.
2. **Rust has none of it.** Zero matches across `fibmalloc-core/src/*.rs` for `fn malloc|free|realloc|calloc|
   aligned_alloc`, zero `GlobalAlloc`, zero `extern "C"`. `lib.rs:15` states the absence as a choice: "the
   crate still has no `GlobalAlloc`".
3. **What Rust does expose is machinery, not product**: `Arena` has exactly 8 public methods (`new`, `boot`,
   `allocate`, `push`, `pop`, `ts_pop`, `release_spare`, `resize`); `ArenaState` has ~35 more; the crate
   surface is 45 public `fn` across 11 modules. `ArenaState::allocate` returns a `Chunk`, not a pointer, and
   there is no matching top-level `deallocate`.

So the ledger tracks 58 of 74 internal names, while **0 of 9 user-facing entry points exist**. U10 `resize`,
the thing this whole session has been reviewing, is a mechanism that no caller can reach yet. That is not a
criticism of the work, it is the map: the port has been built from the inside out, which is the only way to
port an arena, and the outside has not been built yet.

## 1. Layer A: the C ABI (what a linker-level user gets)

| ID | Requirement (the promise) | C++ reference | Rust today | Rust-native expression | Gate |
|---|---|---|---|---|---|
| API-A01 | `malloc(n)` returns a block >= n bytes, aligned to the platform minimum, and NULL on failure - never aborts | `malloc-c.hpp:35` -> `abc::alloc` -> `arena->alloc` | **ABSENT** | `pub fn malloc(n: usize) -> *mut u8` in a `fibmalloc-abi` layer; per-thread arena resolved by a thread-local | compile-time `alloc_size` analogue is impossible in Rust; gate is a test matrix incl. n=0, n=usize::MAX/2, failure injection |
| API-A02 | `calloc(num, size)` returns zeroed memory, saturating on overflow rather than wrapping | `malloc-c.hpp:41`, `abc::calloc` `malloc.hpp:593` | **ABSENT** | same signature family; zeroing must not go through the global allocator | overflow test at `num*size` boundary |
| API-A03 | `realloc(p, n)` preserves `min(usable_size(p), n)` bytes, accepts NULL `p`, accepts `n == 0`, and returns the same pointer when the block can be grown in place | `malloc-c.hpp:47` -> `malloc.hpp:608`; `__arena::resize` `arena.hpp:1187`-`:1224` | **MACHINERY ONLY** - `Arena::resize` exists (uncommitted) and matches the C++ semantics, including the `keep`/`n` convention; the routing above it (`__route_*`, ownership test) is not ported | `pub fn realloc(p, n)` composing `size_of_alloc` + `resize` | resize is U10; routing is U12; **gate after U12, not now** |
| API-A04 | `free(p)` on a foreign pointer is not UB: it is routed to the owning arena or to the C library | `malloc-c.hpp:76` -> `abc::dealloc`/`__route_dealloc` `malloc.hpp:226`-`:275` | **ABSENT** | `pub fn free(p: *mut u8)`; the routing decision is the same `is_present`/owner test | needs API-B04 (current-arena / ownership query) first |
| API-A05 | Alignment family: `aligned_alloc(a,s)`, `memalign`, `posix_memalign` (with its int return and `EINVAL` on non-power-of-two), `valloc`, `pvalloc` | `malloc-c.hpp:86`-`:120`; `abc::aligned_alloc` `malloc.hpp:676` | **ABSENT** | one aligned entry plus the C wrappers; `posix_memalign` out-param shape is a C-ABI-only concern | power-of-two and multiple-of-size validation tests |
| API-A06 | Interposition must be opt-in and weak, so a binary can link the library without overriding libc | `__MICRON_C_ALLOC_INTERPOSE` = `weak, used, retain`, 11 sites | **ABSENT** | Rust equivalent: a feature-gated `#[no_mangle] extern "C"`, or ship only a staticlib; `GlobalAlloc` is a *different* promise and must stay a separate decision (`lib.rs:15` already defers it) | `nm` evidence: symbols present with the feature, absent without |
| API-A07 | `usable_size`-equivalent introspection is available to the caller before it frees | `__size_of_alloc` `arena.hpp:1130`, `__shared_size_of_alloc` `:1137`; exposed via `abc::within`/`fetch` | **LANDING NOW** - `ArenaState::size_of_alloc` `arena.rs:6108`, `shared_size_of_alloc` `:6137` | a public `usable_size(p) -> usize` wrapper | single-thread correctness tests exist for the machinery; public wrapper unstarted |

## 2. Layer B: the namespaced C++ API (`namespace abc`, `malloc.hpp`)

This is what a C++ program including the headers gets. 36 namespace-scope entry points; the contractually
significant ones:

| ID | Requirement (the promise) | C++ reference | Rust today | Rust-native expression | Gate |
|---|---|---|---|---|---|
| API-B01 | `alloc(n) -> byte*` and `salloc(n)`: direct allocation without the C shape; `n == 0` yields null | `malloc.hpp:199`, `:208` | **PARTIAL** - `Arena::allocate(n) -> Chunk` `arena.rs:6560` is the same operation with a richer return (provenance + size) | keep `Chunk` internally; `alloc` is the ABI projection of it | decide: does Rust ever expose raw `alloc`, or only `Chunk` + the C ABI? |
| API-B02 | `balloc`/`fetch`/`retire`: batch-grab a block and hand back whole spans, for callers that manage their own subdivision | `malloc.hpp:143`, `:156`, `:176` | **LANDED** at the facade: `balloc_in`/`fetch_in`/`retire_in` (`fibmalloc/src/lib.rs:848`, `:879`, `:922`), over `Arena::push` and `Arena::ts_pop` | the three names, arena passed in rather than resolved from a thread-local; `Chunk` as the span; `bool` from `retire_in` where upstream throws | **kept and implemented** (24 Dec 2026), following §7.4 of `docs-sam/api-crust-rust-expert-sam.md`, whose own heading reads *do not descope `launder` or the batch family*. Owner ruling on D4 as a whole is still open; the batch half of it is no longer pending |
| API-B03 | `dealloc(p)` / typed `dealloc(p, size)`: free with optional caller-known size, and a size hint never overrides ownership truth | `malloc.hpp:226`, `:239`, `:535` | **ABSENT** at that level; `Arena::pop` / `ArenaState::release` are the machinery | `pub fn dealloc(p)` composing owner-test + `release` | depends on API-B04 |
| API-B04 | `which()` / `current_arena()`: a thread can name its arena; `within`/`is_present`: any pointer can be tested for ownership | `malloc.hpp:314`, `arena.hpp:__current_arena`; `is_present` `malloc.hpp:42`, `within` `:67` | **PARTIAL** - `ArenaState::present` `arena.rs:6147`, `is_valid_block` `:6155`, `has_provenance` `:6169`; **no per-thread current-arena resolution exists in Rust** | current-arena is the load-bearing gap: no Rust thread-local arena registry was found | this is the single largest missing API-level concept; test = two threads, two arenas, cross-ownership free |
| API-B05 | `freeze(p)` / `freeze_sheet(p)` / `relinquish(p)`: hand an arena's claim on memory to another arena or to the OS, and the operation fails closed when the caller does not hold the lock | `malloc.hpp:277`, `:300`, `:87`; `__arena::freeze` `arena.hpp:1259`-`:1282`, `relinquish` `:1297`-`:1303` | **ABSENT** - U11, not started; upstream requires an `exclusive` gate and refuses on failure | the only place in the port where a *non-owner* thread must take the exclusive gate | **blocking**: this is the API that makes the sharing contract live, so it needs the contract first |
| API-B06 | `launder(n)`: obtain a fresh provenance-tagged chunk for callers that must fake provenance (the harden/redzone path) | `malloc.hpp:338`, `:354`; `arena.hpp` launder sites | **DEFERRED** - `LAUNDER = false` (`config.rs:269`, asserted `:459`), `push`'s launder arm is `debug_assert!(false)` `arena.rs:6758`-`:6761`; deferred to U12 | a Rust port may express this as a provenance-restore primitive, or drop it if `harden` stays out of scope | user ruling: is `harden.hpp` in the port's scope? |
| API-B07 | `musage()`: report allocated bytes for the calling arena | `malloc.hpp:570` | **PARTIAL** - `total_usage` `arena.rs:6184`, `total_usage_of_class` `:6202`, `available_buffer` `:6223` | public `musage` is a projection over landed code | tests exist for the machinery; wrapper unstarted |
| API-B08 | `mark_at`/`unmark_at`: external metadata slots on a block, for the C++ redzone/debug machinery | `malloc.hpp:106`, `:122` | **ABSENT** | probably out of scope: Rust's `Chunk` carries the metadata that C++ stores beside the block | user ruling: confirm descope |
| API-B09 | `purge`/`reset_page`: return clean pages to the OS; the promise is "no user-visible data is lost" | `arena.hpp:7` `purge` sites, `reset_page` `arena.hpp:1104`-`:1120` | **ABSENT** - U11: 1 of 3 names landed (`purge`); `freeze`, `reset_page` absent | `unsafe impl Drop for Arena` is also here (upstream `~__arena()` opens with `__remote_drain()`, `arena.hpp:866`) | **gates the port's memory-return claim**; also the first real use of the exclusive gate |

## 3. Layer C: the Rust-focused requirements (what the Rust system must provide, that C++ could not express)

These are the ones that were never deliberated as a set. They are not translations of C++ lines; they are the
properties the Rust target adds or demands.

| ID | Requirement (the promise) | C++ reference | Rust today | Rust-native expression | Gate |
|---|---|---|---|---|---|
| API-C01 | **Threading model is a compile-time promise.** Single-thread profile must generate no synchronization at all; multi-thread profile must be safe under `thread::spawn` | `__default_multithread_safe` (per-profile: `config_amd64.hpp:85`/`:88`, `config_embed.hpp:94`/`:97`) with `if constexpr` elision at `tapi.hpp:246`, `:267` | **NOT EXPRESSED.** `MULTITHREAD_SAFE` exists in `config.rs`, but no Rust type-level encoding of the consequence | the `Send`/`Sync` verdict per public type, per profile. Plan `:976`-`:978` currently leaves this optional ("add the impls... or add none") | **Must, and prerequisite to U11.** Gate = static assertions for both profiles + a two-thread cross-arena free test. No `thread::spawn` exists in `arena_test.rs` today |
| API-C02 | **Ownership and liveness are proven by the callee, not promised by the caller.** A free/realloc on a foreign or dead pointer must be rejected, not trusted | implicit: `__fib_lookup` + owner compare + `__size_of_alloc` returning 0 for dead | **PARTIALLY HELD** - this is exactly what `resize` deviation 3 claims, and what the `#[allow(clippy::not_unsafe_ptr_arg_deref)]` at `arena.rs:7141` asserts | keep it; it is the strongest safety property the port has over the C++ | gate = negative tests (foreign ptr, dead ptr, out-of-reservation ptr) for every public entry |
| API-C03 | **The unsafe boundary is small, named, and documented.** No `unsafe fn` without a `# Safety` section that states the caller's obligation | n/a (C++ has no such concept) | **HELD** - `#![deny(unsafe_op_in_unsafe_fn)]` `lib.rs`; `unsafe fn` requires docs; wolf proved the one `#[allow]` in `resize` is load-bearing by negative control | three `not_unsafe_ptr_arg_deref` allows in `arena.rs` (`:6107`, `:6168`, `:7141`) - each needs the same treatment `resize` got | gate = `unsafe_code` lint accounting + a count of `#[allow]` that may only go down |
| API-C04 | **Allocation failure is a value, never a panic and never an abort** | `oom.hpp` exists; C++ `alloc_size` contract implies NULL | **HELD in the machinery** - `allocate` returns `Chunk::EMPTY` for `n == 0` and has an explicit oversize path (`arena.rs:6560`-`:6566`); no `expect`/panic on the allocation path found | keep: `*mut u8` null return in the ABI layer | gate = failure-injection test at every public entry |
| API-C05 | **no_std, and the allocator never calls itself.** No dependency on the global allocator, including its own | header-only, syscall-based (`__sys.hpp`, 20 `mmap` sites) | **HELD** - `no_std` unconditionally, `libc` reached via raw syscalls, `lib.rs:10`-`:15` | must stay true when the ABI layer lands; that layer is exactly where std would sneak in | gate = `cargo tree` assertion + build without std |
| API-C06 | **Layout and profile choices are compile-time and checkable** - the port must not silently differ from the C++ bit-layout it is claiming to match | `config.hpp` + 4 profile headers; `micron` ABI check `MICRON_ABI == 9` | **HELD** - `config.rs` with const asserts (e.g. `:402` REDZONE, `:459`/`:469`), `fib-bare-sam`/`fib-citation-sam` tools | Rust has no preprocessor; the const-assert chain is the substitute and it is real | gate = existing const asserts + bare-layout check |
| API-C07 | **Memory returned to the OS is provably unused** (the `purge`/`evict` promise) | `__arena::purge`, `evict`; `madvise` 2 sites | **PARTIAL** - `evict` landed (U3b, `arena.rs:2410`); `purge` landed; `reset_page`/`freeze` absent (U11) | `Drop for Arena` does not exist, so today the port cannot make any teardown promise | gate = the destructor + `purge` after-free reclamation test |
| API-C08 | **Cross-thread free is a first-class path, not an accident.** A block allocated on thread X is freed on thread Y correctly, or refused cleanly | `mpsc_free.hpp` exists; `__remote_drain`/`__remote_push`/`__poll_remote` in `arena.hpp`; 15 `__gate` references in `arena.hpp` | **ABSENT** - U12, 0 of 8 remote names landed; `mpsc.rs` exists as a primitive but nothing wires it to `Arena` | this is the API-level reason U12 exists; it is also where `Exclusive` gets its first non-test consumer | gate = two-thread mpsc free test; **needs API-C01 first** |
| API-C09 | **Introspection is safe from any thread** (`is_valid_block`, `total_usage`, `size_of_alloc` while another thread allocates) | `__shared_size_of_alloc` `arena.hpp:1137`; `malloc.hpp:__shared_size_of_alloc` | **PARTIAL** - `shared_size_of_alloc` `arena.rs:6137` landed in U9 as single-threaded code; plan §9.6's concurrent-read test was **never built** | a gate-free shared read path must be justified against the sharing contract, not just against the current types | gate = the missing §9.6 concurrent-read test; **currently unrepresentable** because `Arena` is `!Send`/`!Sync` |

## 4. Coverage summary (the honest one)

| Layer | Requirements | Delivered | Machinery only | Absent | Blocked on a decision |
|---|---|---|---|---|---|
| A, C ABI | 7 | 0 | 2 (A03, A07) | 5 | 1 (A06: interposition vs `GlobalAlloc`) |
| B, namespaced C++ | 9 | 0 | 3 (B01, B07, B09) | 4 | 2 (B02 batch, B08 metadata descoping) |
| C, Rust-focused | 9 | 3 (C03, C05, C06) | 4 (C02, C04, C07, C09) | 2 (C01, C08) | 1 (C01 sequencing) |
| **Total** | **25** | **3 (12%)** | **9 (36%)** | **11 (44%)** | **4** |

## 5. What should be gated, in order

You asked for the high-level APIs to be the gated things. That gives a clear sequence, and it says plainly
that several current gates are measuring the wrong altitude:

1. **Gate the API promise, not the unit.** Today the gates are per-unit (`check`/`clippy`/`fmt`/tests/
   mutation/ledger/citations). A row like API-A01 has no gate at all, because no artifact asserts a
   user-facing promise yet. Add one gate per Must row above, named after the row.
2. **Order by dependency, not by upstream file position.** API-B04 (current-arena / thread registry) and
   API-C01 (threading model) block A01, A04, B03, B05, C08, C09 - six rows. They were never scheduled,
   because they correspond to no single `arena.hpp` line range. That is the concrete cost of carving units
   from line ranges.
3. **Land U10, then stop the bottom-up sequence.** `resize` is done modulo your two rulings; it is real
   progress and it is needed by A03. But the next unit should not be U11-as-line-range. It should be the
   sharing contract (C01), because B05/B09/C08 all cash it in.
4. **Decide the four open items** (A06, B02, B08, C01 sequencing) and the table becomes executable. Three of
   the four are descoping decisions, which are cheap and which the current plan cannot express because it has
   no requirement rows to strike.

## 6. One deliberate omission

I have not written the concurrency contract itself, only requirement C01 that demands it, because you asked
for the requirements first and the design second. C01's "Rust-native expression" cell is the contract's scope.
