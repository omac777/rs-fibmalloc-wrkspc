# The API crust: a Rust expert's read of `fibmalloc-core`'s public surface

Reviewer: Rust expert, `lane:1:rust-api`. Window 2026-12-21T03:41Z to 08:40Z
(local = EST here, i.e. 22:41 on 2026-12-20 to 03:40 on 2026-12-21; the local zone is EST and the tree stamps its commits in local time).
All "NN:NN" times below are local.

**Tree, and a warning about citations.** Library HEAD `82ff3c3`
(`git log -1`: `docs(rtm): add the API-crust traceability matrix with per-UC case lists`,
2026-12-21 01:15 local) with `fibmalloc-core/src/arena.rs` dirty and four untracked test files.
The code lane was live during this review and HEAD advanced repeatedly while I worked (`dc34129` →
`52b0518` → `82ff3c3` → the test-lane commits `8034e00`, `d03f1c8`, `20c606f`, `4a3306c`, and the RTM docs
`ff8b7a8`, `9f6f9a8`, `38c66bd` at 03:29-03:31 local), `arena.rs` gained its 204-line `resize` at 23:54
local (it later landed as U10, `4cdd788`, 02:05:30; `arena.rs` still matched my snapshot byte-for-byte when
I re-checked at 07:14:44Z against HEAD `d03f1c8`, and again at 03:11 local against `4a3306c`), and test
files appeared, changed, and vanished between my runs. So I snapshotted the sources at 01:28:31 local
(md5s in `$JCODE_SCRATCH_DIR/api-snap/MD5SUMS`) and re-checked at 01:30:05 and again at 03:11:52:
**every file in `fibmalloc-core/src/`<!-- citation-check:ignore --> is byte-identical to that snapshot except `arena_test.rs`**
(which grew by the 369-line resize matrix in `20c606f`), so the line numbers below are good for
`arena.rs` as it stands now. They will drift again the moment the code lane commits. Where I quote a
line I also quote its text, so a drifted citation can be found by grep. Citations to `mpsc.rs`,
`region.rs`, `va.rs`, `runs.rs`, `config.rs`, `gate.rs`, `tree.rs`, `Cargo.toml` and the tests are at
HEAD and stable.

**Evidence labels.** *Measured* means I read the line or ran the thing. *Inferred* means I am
reasoning from what I read and ran, and I say so. Probe output below is verbatim, with the timestamp
of the run — with one disclosed departure: two lines inside the `E0277` rustc excerpts in `§3.4`/`§4.2`
carry the citation gate's own `citation-check:ignore` marker appended at end-of-line (nothing was deleted
or reworded), because those blocks print probe-relative paths the repo's citation resolver cannot map. The
rest of each block is byte-for-byte what rustc emitted. Three probes live under `$JCODE_SCRATCH_DIR` (`probe-gate-sam`, `probe-arena-move-sam`,
`probe-api-sam`), each a scratch cargo tree with its own `CARGO_TARGET_DIR=/mnt/rust-ramdisk/target-probe-sam`;
none of them writes to the repo tree or the repo target directory. Repo test runs use
`CARGO_TARGET_DIR=/mnt/rust-ramdisk/target-fibmalloc-sam` and an isolated
`MITTS_CACHE_DIR=/mnt/rust-ramdisk/mitts-cache-fibmalloc-sam`, through `mitts`, per the `scripts/run-gates-sam.sh`
convention as it stood at this review; that convention is since gone - the runner now invokes plain cargo and no
cache dir beyond `CARGO_TARGET_DIR`.

---

## 0. Headline

The port has a real, tested, honest engine and no product. `fibmalloc-core` is ten `no_std`-outside-tests
modules exposing one owner-thread arena whose shape tracks the C++ almost cell for cell: 442 tests pass
in the committed subset (final confirmation run 01:53:54, `§8.2`), 454 at current HEAD `4a3306c` in three
back-to-back clean runs (03:11:53-55 local, `§8.2`, with one measured flake caveat — `mpsc_test` fails
~7% of isolated runs on this board, D-17), and the `# Safety` sections on all sixteen public unsafe functions state
preconditions a caller can actually check (`§6`). What the user of this crate needs and cannot get
today is Level 1 — the crate has no `GlobalAlloc` (`lib.rs:15` states it flatly: "the crate still has no
`GlobalAlloc`."), defines no `extern "C"` symbol, and the package metadata agrees on its own line:
`fibmalloc-core/Cargo.toml:3` reads `description = "… arenas. No C ABI symbols."` There is also no
`fibmalloc` crate on the path yet; the product line at `../STATE-RUST-PORT-sam.md:724` records it as
"0 entry points, 0 `no_mangle`, 0 `extern "C"`". That absence is the milestone order working, not a
defect, and `lib.rs:4-5` states the current status
plainly, "there is no allocator yet, and this crate defines no `malloc` symbols."

What *is* fixable now, and cheaply, is the thing this review was scoped to find: **the owner-token
discipline is documented, asserted in tests, and not enforced by the types.** Three measured facts
make that concrete. A foreign thread can take an *outer* gate token on safe code
(`Arena::pop` → `gate.acquire()`), and the move/copy "cannot happen … structurally" comment at
`arena.rs:6349`-`:6353` is false as
written — three threads concurrently called `acquire()` on one gate and all three got `outer == true`
(`§3.1`, verbatim probe output). `Arena` is movable, and moving it silently turns every outstanding
allocation into a leak the arena will never see again, which contradicts `arena.rs:6349`-`:6352` where
the docs claim move is "structurally impossible" and the reason it gives
(`ArenaState::inventory` tracking) no longer exists (`§3.2`, probe output). And `Arena` is
`!Send + !Sync`, which is *correct* but means the one threading contract the crate most needs to state
— "Keeping these `&self` is what lets a foreign thread run `present` against a shared arena, which is the
§9.6 concurrent-read contract U9 exists to satisfy" (`arena.rs:6072`-`:6073`) — is untypeable today, so the U9 const
queries are currently unreachable from any other thread (`§4.2`).

Verdict per level, in one line each:

| Level | Verdict |
|---|---|
| **0 — public surface today** | **Accept with 5 blocking changes** (`§2.6`). The engine is sound; the API is C++ in Rust spelling and its central invariant is unenforced. |
| **1 — user-facing allocator** | **Absent, correctly so.** Shape and feature-gate layout in `§5`. Do not design it before B-1 and B-2 land. |
| **Threading contract** | **Not ready to publish.** `Send`/`Sync` profile in `§4.3`; three fixes needed, none of them in the gate's atomics. |

The rest of this document: Level 0 item-by-item (`§2`), the two enforcement gaps with their probes
(`§3`), the Send/Sync contract table (`§4`), the recommended Level-1 API (`§5`), the unsafe-boundary
audit (`§6`), positions on D1-D4 each with its strongest counterargument (`§7`), and a ranked defect
list with one-line repros (`§8`).

---

## 1. What exists, at each altitude

**Level 0, what is public.** `fibmalloc-core`, edition 2024, one dependency (`libc`,
`Cargo.toml:16-20`), one feature (`run-batch`, `Cargo.toml:29`). Ten `pub mod`s
(`lib.rs:28-37`: `arena`, `config`, `gate`, `mpsc`, `region`, `runs`, `sync`, `topology`, `tree`,
`va`) — note `gate`, `sync` and `topology` are now unconditionally public, where an earlier revision
of the crate gated `gate` behind `any(test, feature = "run-batch")`. Crate lints at `lib.rs:16-21`:
`#![deny(unsafe_op_in_unsafe_fn)]`, `#![warn(missing_docs, missing_debug_implementations,
unreachable_pub, unused_qualifications)]`, `#![warn(unsafe_code)]`, and
`#![cfg_attr(not(test), no_std)]` at `:26`.

*Measured surface* (`grep -c` over non-test sources, at my snapshot): **89 `pub fn`, 27 `pub const fn`,
16 `pub unsafe fn`, 29 public types, plus public consts/statics.** The concentration is severe and it
is in one place. `arena.rs` (7382 lines) carries 41 + 3 + 7 and 7 of the types; of its 51 functions,
**49 sit on `ArenaState`** (30 `pub fn` + 4 `pub unsafe fn`, i.e. 34, plus 34 `pub` fields) and
8 on `Arena`. Everything else in the crate is small and coherent: `mpsc.rs` 4 + 6, `region.rs` 3 + 2,
`va.rs` 4 + 1, `runs.rs` 29, `gate.rs` 10, `tree.rs` 15, `sync.rs` 5, `topology.rs` 2, `config.rs` 57
consts and no functions.

Line counts (`wc -l`, re-measured 03:09-03:29 local against the `4a3306c` tree): arena 7382, arena_test
10669, config 688, gate 515, mpsc 596, region 533, runs 864, sync 144, topology 604, tree 420, va 353,
plus six in-tree `*_test.rs`<!-- citation-check:ignore --> modules (arena, region, runs, topology, tree, va) and five integration files
under `tests/` (gate, mpsc, uc01_sizes, uc02_realloc, uc_slice).

**Level 1, what a user would call.** *Measured, at HEAD and again at 06:17Z:* zero `impl GlobalAlloc`
in the workspace (the string appears only in doc prose — `lib.rs:15` states it as a property: "the
crate still has no `GlobalAlloc`"; `docs/` design notes discuss it). Zero `extern "C"` in
`fibmalloc-core/src`. The workspace root `Cargo.toml:15` still lists `fibmalloc`, `fibmalloc-sys`, and
`benchmarks` as members, and `ls` shows those three directories contain nothing but a target-dir
`CACHEDIR.TAG`. So there is no crate a program can allocate from, and no way to link this against a C
program, because `malloc` does not exist to link. The C++ has nine `extern "C"` definitions in
`malloc-c.hpp` (`:35` `malloc`, `:41` `calloc`, `:47` `realloc`, `:76` `free`, `:86` `aligned_alloc`, `:92`
`posix_memalign`, `:108` `memalign`, `:114` `valloc`, `:120` `pvalloc`), five more declarations in
`malloc_forward.hpp` (`:79`-`:84`), and one boot hook in `tapi.hpp:306` — ten total. The Rust crate has
zero (`../API-SPEC-sam.md:192`) — the gap is not a matter of polish.

**Level 2, the decisions that gate Level 1.** D1 C ABI scope, D2 per-thread arena identity, D3 profile
defaults, D4 descopes. Two of them are already constrained by measured facts rather than taste:
`MULTITHREAD_SAFE` is hard `true` (`config.rs:155`) with a compile-time assertion right below it
(`config.rs:420`-`:421`, `assert!(MULTITHREAD_SAFE, "arena hands out per-thread state; threading cannot
be off")`), and `ts_pop` exists to serve the cross-thread free it implies (`arena.rs:7009`). So the
port has committed to threading; D2 is about *how*, not *whether*. These are `§7`.

**One test-suite fact to record before anything else, because it is measured and the assignment brief
disagrees with it.** The brief said "9 new scenario tests, all passing." The actual result line for
that binary, from my run at 01:19:02 local, is `test result: ok. 8 passed; 0 failed; 1 ignored; 0
measured; 0 filtered out; finished in 0.01s` over `running 9 tests`. The ninth is
`uc09_arena_teardown_returns_its_memory`, marked `#[ignore = "blocked on U11 (freeze/reset_page) and
U12 (remote drain); no Drop for Arena exists yet"]` at `uc_slice_test.rs:293` with a written
rationale at `:286`-`:291` refusing to "write a test that 'passes' by draining internals through
`#[doc(hidden)]` hooks." That is the right call and I endorse it; the brief's phrasing was just wrong.
**Worse, and current:** as of 01:30:07 the suite did not pass — four failures in the untracked
`uc01_sizes_test`, all since fixed by the test lane (green at 01:36:08 and again at 01:53:54). Details
and verbatim logs in `§8.2`, defect D-3.

---

## 2. Level 0, item by item

Four verdict labels: **Keep** (as is), **Change** (behaviour stays, spelling goes), **Hide**
(`pub` → `pub(crate)`; the type may stay public, the method does not), **Document** (keep it
callable, make the contract labelled rather than enforced). **Blocking** is reserved for the five in
`§2.6`.

### 2.1 `Arena` (`arena.rs:6376`)

| Item | Measured line | Verdict |
|---|---|---|
| `pub state: ArenaState` | `arena.rs:6378` | **Hide to `pub(crate)`.** Blocking (B-1). |
| `pub gate: Gate` | `arena.rs:6380` | **Keep public.** The one field that must stay reachable. |
| `pub fn new() -> Self` | `arena.rs:6390` | **Change** → `Arena::boot()` returning the composite; `new` stays but only as the `Default` ctor. |
| `pub fn boot(&mut self) -> bool` | `arena.rs:6455` | **Change** → returns `Result<(), BootError>`. |
| `pub fn allocate(&mut self, n: usize) -> Chunk` | `arena.rs:6560` | **Keep the return type, add a `Layout` variant.** |
| `pub fn push(&mut self, n: usize) -> Chunk` | `arena.rs:6753` | **Change** → the `Chunk` should be a `Grant` newtype with an owner marker. |
| `pub fn pop(&mut self, p: *mut u8, claimed: usize) -> bool` | `arena.rs:6960` | **Change** → `free(Grant) -> Result<(), FreeError>`; drop `claimed`. |
| `pub fn ts_pop(&mut self, p: *mut u8, claimed: usize) -> bool` | `arena.rs:7009` | **Change** → same shape, plus an arena-identity guard. |
| `pub fn release_spare(&mut self)` | `arena.rs:6632` | **Hide**, or gate it behind a `Maintenance` token. |
| `pub fn resize(&mut self, p: *mut u8, n: usize, keep: usize) -> *mut u8` | `arena.rs:7142` (committed as U10, `4cdd788`) | **Change** the return to `Result<Chunk, ResizeError>` — argued as a *departure*, not a correction: see `§3.3`. |
| `fn owner_token(&mut self) -> Option<region::Owner>` | `arena.rs:6061`, **private** | **Change** → tie the returned pointer's lifetime to the borrow. |
| `fn const_owner(&self) -> Option<region::Owner>` | `arena.rs:6074`, **private** | **Change** → same, and it is the linchpin of `§3.4`. |

**`pub state` is the root defect and the cheapest fix.** The field exists so code outside the module
can reach `ArenaState`, and `ArenaState` carries 34 more public functions, roughly thirty of which the
file itself says require the gate. Publishing the field is what makes the port's central invariant
unstatable. The docs are honest about the tradeoff — `arena.rs:6385` onward explains that upstream
declares `__arena`'s state `private:` (`:858` is where `public:` starts) and that the port opened it,
and `arena.rs:66` records the intended shape ("methods taking `(&mut ArenaState, &Owner<'_>)`", i.e.
the token *is* a parameter) which nothing in `Arena`'s eight public methods actually does. The gap
between "shape decision 1" at `arena.rs:66` and the eight signatures at `:6390`-`:7142` is the whole
of `§3`.

There is a second, sharper problem with the doc comment. At `arena.rs:6346`-`:6352` the type claims
the C++ deleted special members are reproduced "by structure rather than by declaration" and that
move, specifically, is "structurally impossible without an explicit `impl`":

> Move is what would invalidate [`ArenaState::inventory`], because windows track against a pointer
> into that field (`:194`). Also structurally impossible without an explicit `impl`, which must not
> be written.

*Measured: both halves of that are stale, and the consequence is a leak.* First, move is not
structurally impossible: `Arena` has no `Drop` impl (`grep -n "impl Drop for Arena" arena.rs` returns
only two doc-comment mentions at `:6366` and `:6630`, and U11's destructor is unlanded), no field is
`!Move`, so `let b = a;` compiles. Second, the stated *reason* is gone: `FibTree` does not store a
pointer into `inventory` at all — `tree.rs:11`-`:18` says so on purpose ("`inventory` is *not* a
field … So every operation takes the array as an explicit `Option<&mut Inventory>` parameter. Same
arithmetic, same order of updates, and the borrow checker can no longer be defeated by a stale
pointer"), and `track()` at `tree.rs:185` stores only a `bool` (`tracked`, `tree.rs:210`, "self.tracked
= into.is_some()"). So the invariant the comment cites was deliberately engineered away, and the
comment was not updated. The real hazard is elsewhere and it is worse, in `§3.2` with the probe.

**`allocate` cannot express an alignment request, and that is inherited, not introduced.**
`arena.rs:6560` takes `n: usize` and returns `Chunk`, which matches upstream `allocate(usize n)`
(`arena.hpp:824`-`:856` (upstream)). Upstream has no aligned
entry point on `__arena` either: alignment lives one layer up in `malloc.hpp`, where
`__aligned_grant(alignment, size)` (`malloc.hpp:403`, read from the vendored copy) allocates
`size + alignment - 1 + sizeof(__aligned_prefix)` and carves the aligned pointer out of it with a
guard word, because `native_block_alignment` (`malloc.hpp:359`) is only `__hdr_offset`. So the correct
statement is not "`allocate` is missing a parameter a C++ version has" — it is that **Level 1 must
supply the whole aligned-alloc machinery, and the port has no `__aligned_prefix` equivalent yet.**
*Measured:* no type named `aligned_prefix` and no `native_block_alignment` const anywhere in
`fibmalloc-core/src` (`grep -rn "aligned_prefix\|native_block_align" src/`, zero hits). That is a real
U-series gap that belongs in the plan's open list, and it is D1's cost, not a signature nit. I flag it
in `§7.1` and in the defect list (D-7).

**`pop(null, 0)` returns `true` and the suite has an assertion that disagrees with the code.**
`arena.rs:6960`-`:6964` documents deviation 2: "`!p ||` becomes the early return
`if p.is_null() { return true; }`, keeping upstream's short-circuit: a null pointer is reported as a
successful no-op". I read `arena.rs:6962`-`:6964` and the code matches the comment. *Measured:*
`uc01_sizes_test.rs:278` (that file has since moved: at 4a3306c the same assert is at `:350`) asserts the opposite — `assert!(!a.pop(zero.ptr, 0), "UC-01: and it
cannot be freed, because it was never granted")` — and that test failed in my run at 01:30:07
(verbatim panic: `UC-01: and it cannot be freed, because it was never granted` at
`uc01_sizes_test.rs:278:5`). Upstream is unambiguous (`arena.hpp:1095`, `return !c.ptr || release(...)`),
so the test is wrong and the code is right. But note what this pair of facts means for the API: **a
free of a pointer you do not own is reported as success.** `pop` conflates "freed", "was already
free", and "was never mine", and returns `bool` where the C++ returns a `bool` nobody checks. That is
the single most consequential signature in `§2.1`, because an allocator whose free path silently
accepts a wild pointer gives you a double free later. `ts_pop` at `:7012`-`:7014` gets this right by
accident of upstream's polarity flip (`p &&` — null is *failure*, deviation 2 at `:7002`-`:7004`,
and `uc_slice_test.rs:183` asserts it). Make `pop` say which of the three happened.

**`boot` returning `bool` inverts the usual Rust convention and hides why it failed.** `arena.rs:6455`
returns `true` on success; `allocate` at `:6575` does `if !self.state.provisioned && !self.boot()`.
Fine as a faithful port of `bool boot() noexcept`. As an API, `false` collapses at least three
different failures (a `carve` that could not get pages, a `prepare_window` that could not get a shape,
a `new_small` that failed mid-provisioning) and leaves `provisioned` false with a partially built
window list. For a `GlobalAlloc` behind it (`§5`) that is survivable — an allocator may fail — but
callers who want to log or retry need the reason. `Result<(), BootError>` with the error naming the
arm. *Inferred,* not measured: I did not construct a failing `boot`.

**`new` should not be public on a type whose first real call is `boot`.** `arena.rs:6390` is a faithful
`= default` and it is harmless. But `Arena::new()` alone is a value that cannot allocate, and nothing
in the type distinguishes "constructed" from "booted" except the `pub provisioned: bool` field
(`arena.rs:888`). `§5.2` returns `boot()` as a constructor (`Arena::boot() -> Result<Arena, BootError>`),
which makes the unbooted state unnameable and costs nothing, because `new` is only ever a pre-boot
state today.

### 2.2 `ArenaState` (`arena.rs:729`) — 35 functions and 38 public fields

*Measured:* `grep -c '^\s{4}pub (const )?(unsafe )?fn '` over `impl ArenaState` (`arena.rs:971`-`:6227`)
= 35, and `pub` field declarations in the struct body (`:729`-`:969`) = 38; both counts match the `D-3`
row in `§8.1`.

`size_of::<ArenaState>() == 42944`, align 64 (*measured*, `§4`). The field list is a faithful `__arena`
transcription and I would not change its contents. What should change is that it is public at all.
The `pub` on 24-plus of these 73 items is demonstrably a lint workaround — *measured*: 26 `dead_code`
entries inside attribute blocks in `arena.rs` (8 one-line `allow(dead_code, …)` and 18 multi-line
entries, the difference an artefact of how `reason = "…"` is wrapped), 24 of them inside
`impl ArenaState` (`:971`-`:6227`) — and the file says so
in as many words at `arena.rs:6532`-`:6535`:

> Upstream declares this under the class's default `private:` (`public:` starts at `:858`), reached
> only through `push` (`:985`) and `launder` (`:1077`). `pub` here for the same reason every other
> landed body is: the module is externally visible (`lib.rs:28`), so `pub` also keeps the unused-code
> lint from firing on a body whose production callers are still unwritten. See the lane doc's note on
> visibility.

*Measured:* **31 `dead_code` mentions in `arena.rs`**, 26 of them attribute entries (the other 5 are
prose in doc comments) — i.e.
at least 26 items are `pub` because otherwise the build would say "never used". The remaining `pub` items
may be `pub` for reasons, but nothing records which, which is itself the finding. Example reasons, verbatim:
`arena.rs:4913` ("no production caller yet: the grant path that sets `temporal` (launder, :1082) and
the drain paths (:906, :1269) that would call this are still ahead of U6a; arena_test.rs is the only
caller so far") and `arena.rs:3730` ("production callers are pop/ts_pop in U8; reachable from arena
tests until then"). A public API whose source documents that its only caller is the test module is a
`pub(crate)` API wearing a `pub` hat. **Recommendation: hide all 35 `ArenaState` functions to
`pub(crate)` except the borrower-query set below, and let the `dead_code` lint fire where it should.**
This one change removes ~35 of the crate's 132 public functions (and 38 public fields on top of that —
the ~46 figure I first wrote conflated functions and fields) and is the single highest-value API edit in
this document. It is also mechanically safe for the *internal* tests: `arena_test.rs` is an in-tree `#[path]` module (see
`arena.rs:7382` region / `lib.rs` test wiring), so it keeps access; only the three `tests/*.rs`
integration files that touch `a.state.*` need re-pointing at `Arena` methods, and they are the new
ones (`uc01_sizes_test.rs`, `uc02_realloc_test.rs`, `uc_slice_test.rs` — *measured* `.state.` touch counts
10, 29, 17 respectively, so "four files" was my error, and the 29-count file is the heaviest; none of this
is mechanical); `uc_slice_test.rs:76` (re-verified at 4a3306c)
`a.state.present(c.ptr)` is the representative call shape).

The exceptions — the genuinely borrower-facing queries, which `arena.rs:6065`-`:6073` documents as
upstream `const noexcept` and which the U9 contract needs reachable:

`size_of_alloc` (`:6108`), `shared_size_of_alloc` (`:6137`), `present` (`:6147`), `is_valid_block`
(`:6155`), `has_provenance` (`:6169`), `total_usage` (`:6184`), `total_usage_of_class` (`:6202`),
`available_buffer` (`:6223`). **Keep public**, and put them on a `Borrower<'a>` view (`§5.2`) rather
than on the raw state type, because the doc at `:6070`-`:6072` states an availability the type cannot
currently back ("Keeping these `&self` is what lets a foreign thread run `present` against a shared
arena, which is the §9.6 concurrent-read contract U9 exists to satisfy") and `§4.2` shows that a
foreign thread *cannot* today, because `ArenaState: !Sync`.

**`size_of_alloc` returns `0` for two different answers and the doc says so.** The doc comment at
`arena.rs:6088`-`:6095` (the `pub fn` follows at `:6108`):
"Three arms collapse to two outcomes … all report 0, so the caller cannot tell 'not mine' from 'mine
but empty'. That is upstream's contract, not a loss." Agreed that it is upstream's, and `present`
(`:6147`, `size_of_alloc(p) != 0`) is what consumes it. But `present(p)` cannot distinguish "this is a
zero-length grant" from "not mine", and upstream has the same collapse while also having the C++
overload set to disambiguate at the call site. Rust has overloading-equivalent naming. `len_of_mine(p)
-> Option<usize>` is the whole change and it makes the `§9.6` audit path (`uc_slice_test.rs:158`,
`assert_eq!(b.state.size_of_alloc(ca.ptr), 0, "UC-04: foreign block reports no length")`) say what it
means.

**`release`'s `claimed` argument is computed and thrown away.** `arena.rs:5167`-`:5172` takes
`claimed: usize`; at `:5265` the body computes `let _scrub = if claimed != 0 && claimed < size { claimed
} else { size };` and *measured* that is the only mention — `grep -n "_scrub" arena.rs` gives exactly
one line. The comment at `:5259`-`:5264` is candid: the name is kept "with a leading underscore rather
than deleted, because it is the argument all three free-time wipes would take … and because a claim
shorter than the grant is otherwise silently dropped on the floor here." So `pop(p, claimed)`'s second
argument is, on the shipped profile, an input that changes nothing. Two consequences for the API:
(a) a caller reading `pop`'s signature believes `claimed` matters, and the doc at `:6949`-`:6951`
explicitly instructs callers to pass `c.ptr, c.len` or `p, 0`, i.e. it teaches a distinction the code
does not implement; (b) the moment `LAUNDER`/`REDZONE`/`ZERO_ON_FREE` flips (`config.rs:269` for `LAUNDER`, `config.rs:140` for `REDZONE`, `config.rs:281` for `ZERO_ON_FREE`; laundering is asserted off at `:459`, redzones at
`:402`), `claimed` starts mattering and its *current* meaninglessness will be invisible.
Either document `claimed` as "advisory, ignored on the shipped profile, live in the doctor profiles" or
drop it from `pop`/`ts_pop` and keep it on `release`. I would do the first, because the second loses the
`harden.hpp` fidelity the file is organised around.

### 2.3 `region.rs`, `mpsc.rs`, `va.rs`, `runs.rs`

**`region.rs` — the `pub owner` field is the actual hole, and `Owner` being a `pub type` makes it
forgeable.** *Measured:* `region.rs:60` `pub type Owner = core::ptr::NonNull<core::ffi::c_void>;`
(also public), and `region.rs:71` `pub owner: Option<Owner>` inside `pub struct Region`
(`region.rs:66`), with `Region` reachable as `ArenaState::spare` (`arena.rs:825`) and through
`window_of`/`direct_of`'s public return types. So a caller can write
`unsafe { (*region_ptr).owner = Some(my_nonnull) }` with no `unsafe` beyond the pointer dereference,
and the doc at `:67`-`:70` argues for nullability without ever arguing for public *writability*. The
`# Safety` blocks on `publish` (`:309`, contract verbatim at `:306`-`:307`: "`region` must be live for as
long as it is published, and its `base`/`reservation` must describe a mapping it actually owns") and
`unback`
(`:521`, `:516`-`:518`) are well written and caller-checkable, and **I keep both as `pub unsafe fn`.**
The fix is at the field, not the functions: `owner` → private with an accessor. Note the whole crate
has zero `debug_assert!` in `region.rs` (*measured*, `grep -c debug_assert region.rs` = 0), so nothing
currently catches an owner mismatch other than the identity tests in `release`/`present`.

**`mpsc.rs` — best API in the crate.** `MpscFreeQueue<const N: usize>` (`:175`) with `CAPACITY`
(`:183`), safe `new`/`capacity`/`push`/`reserved` (`:189`, `:207`, `:260`, `:443`) and six `unsafe`
consumer-role methods (`:228`, `:246`, `:317`, `:357`, `:393`, `:431`). The design is the right one
and the doc says why: `mpsc.rs:37` "A **safe** method may be called from any thread. An **`unsafe`**
method requires the *consumer role*," and `:50`-`:57` states the consumer-only invariant and explains
that making the consumer methods `unsafe fn` is the anti-rot mechanism. Every one of the six has a
`# Safety` heading (*measured:* 7 in this file, six public `unsafe fn` plus one on the `unsafe impl`, and
`Payload` at `:126`-`:128`). Two nits:
`drain<F: FnMut(*mut u8, usize)>` (`:357`) and `drain_snapshot` (`:393`) hand the caller a raw
`*mut u8` where `NonNull<u8>` is free and would stop the callback from inventing a null; and `Payload`
(`:126`) has `pub ptr: *mut u8` (`:128`). **Measured nit worth filing:** `push` (`:260`) does *not*
reject null — its own doc says so (`mpsc.rs:258`-`:259`: "A null `ptr` is stored without complaint,
exactly as upstream stores it"), and `drain` (`:357`) hands whatever it dequeues straight to the
callback. So `Payload.ptr` → `NonNull<u8>` is not a no-op: it is either paired with a null-rejecting
`push` or with `Option<NonNull<u8>>`, and the choice has to be argued against upstream fidelity, because
storing the null is what upstream does. The callback-signature nit above stands unchanged.
**Keep everything else.**

**`va.rs` — four safe functions, one unsafe one, and lazy boot with no way to check it.** `base()`
(`:79`) maps the reservation on first call via `reserve_once()` (`:88`), returning null when the kernel
refused. `carve` (`:227`) and `carve_reserved` (`:257`) both start with `let b = base(); if b.is_null() {
return null }`. `pub unsafe fn release(slot, bytes)` (`:288`) and `contains` (`:339`). The `# Safety` on
`release` (`:286`-`:287`) is honest about what the bounds check cannot do ("it cannot tell whether a
range inside it is still in use"), and I keep it. Changes: `base()` → `Option<NonNull<u8>>` (its null
means "reservation refused", which `region.rs:311` then silently compares arithmetic against at
`let base = va::base() as usize;` inside `publish` — a null base there means every in-reservation
address is treated as offset-from-zero, and nothing says so); `carve`/`carve_reserved` → same, since
`arena.rs` already converts null to a `bool` refusal at the call sites; `release(slot, bytes)` → take
the `NonNull` that `carve` handed out. There is no `boot()` in this module — the earlier revision I
read had one at `:543` and that is gone; boot is now implicit in `base()`, which is fine, but it makes
"assert the reservation exists" a thing no caller can do explicitly, which is exactly why `§3.4`
(B-4) matters.

**`runs.rs` — keep, entirely.** 29 public items: `Run` (`:292`), `Window` (`:482`), `Direct` (`:555`),
`CachedSlot` (`:595`), `ClassEntry` (`:93`), `Deferred` (`:236`), `Lengths` (`:217`), `Claims` (`:255`),
the two magazine types (`:614`, `:627`) and the alias (`:649`/`:652`), `CLASSES_BY_SIZE` (`:151`),
`CLASS_MAGAZINES` (`runs.rs:102`), and the class/stride/reciprocal helpers. The comment at `runs.rs:604`-`:607`
is the best API decision record in the crate, and it is a *decision to do nothing*:

> No `unsafe impl Send`/`Sync` for these types, on purpose. Upstream does move windows and runs between
> threads through arena's lists, so the markers will be needed, but the correct one depends on who may
> hold what and under which lock — that is arena's design, phase 4. Adding them here would be asserting
> a sharing rule this module has not established, and a wrong `Sync` is exactly the kind of claim that
> cannot be taken back later.

That is the correct instinct and `§4` is written in its spirit: the module declines to guess, and the
consequence — `Window: !Send`, so no arena containing a `NonNull<Window>` can ever cross a thread — is
*this* module's problem to solve. Flagged in `§4.4`.

**`gate.rs` — the API is good, the discipline it enables is not enforced.** Ten public items:
`Gate` (`:114`), `new` (`:163`), four probes (`is_active` `:188`, `is_requested` `:194`,
`is_expedited` `:204`, `borrowers_locked` `:210`), `acquire` (`:215`), `try_acquire_exclusive`
(`:224`), one `#[doc(hidden)]` test seam (`exclusive_with_barrier_result` `:237`), `Owner` (`:312`) and
`Exclusive` (`:389`). `#[must_use = "dropping an Owner immediately releases the gate"]` (`:311`, `:388`)
is right. `Option<Exclusive>` replacing upstream's `acquired` flag plus `operator bool` (`:220`-`:222`)
is a genuine API improvement, and the reasoning is stated. `Owner::new`'s ordering table (`:334`-`:346`)
is the clearest atomics documentation I have read in this tree. **Change two things:** `Owner::new`
should not be `pub` (`:338`) — a public constructor for the token that means "I hold the arena" lets
anyone mint one from any `&Gate` without going through `acquire()`, which is not a soundness hole by
itself (it does the same store sequence) but it means `gate.acquire()` is not the only way to be
"the owner", and the type is supposed to be that proof — and the module doc, which at `:31`-`:32`
correctly warns "No unit test can demonstrate the absence of that race", should also state the one
thing it currently does not: **the gate is not mutual exclusion between owners.** `§3.1`, measured.

### 2.4 What I would *not* change, because it is better than the alternatives

Three things deserve to be said out loud, because a review that only lists defects misprices the work.

`Chunk` (`arena.rs:423`, `pub ptr: *mut u8` + `pub len: usize`, and `pub const EMPTY: Self` at `:433`) is the right return
type for a C-fidelity allocator core, and `allocate`/`push` returning it instead of a bare pointer is
an improvement over upstream's `chunk` in that it is *named*. `size_of::<Chunk>() == 16`,
`align_of == 16` (*measured*, `§4.1`), which the module's const block at `arena.rs:7305`-`:7306` pins
and `arena.rs:7310`-`:7313` then explains with a mutation result: dropping `align(16)` from `Chunk`
leaves the array size at 2288, so the size assertion "would NOT catch that mistake" and only the
`align_of` line does — "Recording which assertion carries which risk is the point: an earlier draft
claimed the size pinned the alignment and was wrong." Tests that report their own weakness are worth
more than tests that pass.

`HintTable` (`arena.rs:253`, with `hint_index` at `:334`, `RunHint` at `:223`, `EMPTY` at `:232`) —
keep public. It is the port of `arena.hpp:133`-`:136`, its `slot`/`peek`/`clear_all` trio is
exactly what an inspector needs, and the `HotSlot` doc block carries a measured layout bug the port
found in its own earlier draft (a field-order change that shifted `spare` by 8 bytes and made every
`spare` write misaligned — legal on RVWMO, hence invisible, now pinned by a test).

`sync.rs` — 5 public items, `SpinLock` (`:31`) over an `AtomicBool` with `acquire`/`release`/`locked`
(`:40`, `:56`, `:61`) and `Guard` (`:81`, `:93`). Small, correct, and it is what lets `mpsc.rs` port
upstream's `free_guard<>` without a `Mutex`. Keep.

### 2.5 The five blocking items

| ID | Item | Why blocking |
|---|---|---|
| **B-1** | `Arena::state` is `pub` (`arena.rs:6378`) | Publishes 34 gate-requiring functions with no gate in their signature. Everything else in `§3` follows from this. |
| **B-2** | `Gate::acquire` has no thread identity (`gate.rs:215`, `Owner::new` `:338`) | Multiple threads can each hold an *outer* token on one gate, concurrently, from safe code. Measured: 3 of 3. |
| **B-3** | `Arena` is movable and moving it orphans live grants | Silent leak of every outstanding allocation. Docs claim the opposite (`arena.rs:6349`-`:6352`). |
| **B-4** | No assertion anywhere that the VA reservation exists before an arena is used | `arena.rs`'s own comment says the assertion "belongs on the type that owns the gate"; measured, it is on no type. |
| **B-5** | `pop` cannot distinguish foreign/free/never-mine and returns `true` for a foreign pointer | `arena.rs:6962`-`:6964` + `§3.4`: an allocator that accepts a wild pointer and says so turns a caller bug into later UB. |

B-1 is a one-line change plus call-site fixes in four test files. B-2 is the one that needs thought —
`§3.1` gives the shape and `§7.2` argues the TLS consequences. B-3 is an `impl Drop for Arena` that
does nothing but make move illegal, which is 6 lines and one sentence of doc. B-4 is an assertion in
`boot()`. B-5 is an enum. None of them is a rewrite; all five touch the *contract*, which is why they
should happen before the first Level-1 caller freezes them.

---

## 3. The threading contract: what is documented, and what is enforced

The module docs are unambiguous about the intent. `arena.rs:66` records "shape decision 1" as methods
taking `(&mut ArenaState, &Owner<'_>)`. `arena.rs:6385` onward describes the discipline as "documented
and test-enforced, not type-enforced, and a caller that ignores it produces a corrupt arena rather
than a compile error". That self-assessment is accurate, and I believe the author wrote it knowing it
was a compromise. Three probes say the compromise is worse than "not type-enforced": in two cases the
documented rule is *false* as an statement about the current code.

### 3.1 A `Gate` token does not mean "the owner thread", because there is no owner thread

*Measured*, `$JCODE_SCRATCH_DIR/probe-gate-sam`, run 2026-12-21T01:20:35 local, safe code only:

```text
case1 foreign thread got outer=true is_active_after_drop=false
case2 main_outer=true foreign_outer_while_main_inside=false
case3 three concurrent acquires, outer count=3
case3 is_active after all dropped=false
gate size_of=4 align=1 owner size_of=16
```

Reading it line by line:

- **case 1**: a spawned thread calls `g.acquire()` on a `Gate` living on the main thread's stack and
  receives `outer == true`. It is now, as far as the type system is concerned, the arena's owner.
  (The second field, `is_active() == false` after the token drops, confirms the RAII half works.)
- **case 2**: the main thread holds an outer token; a foreign thread calls `acquire()` and gets
  `outer == false`. So the gate *does* observe that somebody is inside — this is the re-entry arm at
  `gate.rs:338`-`:341` reading `active` and returning `outer: false` — and the foreign thread is
  *told* it is a re-entering owner rather than refused. That is a mislabeling, not a protection: the
  `outer` flag is documented at `gate.rs:362` as "Was this the outer acquisition? `false` only for
  the re-entry case" — nested re-entry by the *owning* thread, which is correct behaviour I keep — and
  the branch cannot tell the owner from a stranger, so a caller that reads `false` as "so I am nested
  inside the real owner" is wrong: there is no real owner relationship on that path. What it should get
  is a refusal. `uc_slice_test` cannot see this, because it never spawns a thread.
- **case 3, the one that matters**: three threads call `acquire()` on one `Gate` *concurrently* and
  **all three** get `outer == true`. The gate is not mutual exclusion between owners. It never was,
  upstream either: `active` is a `bool`-ish flag whose only writer-side test is the *Relaxed* load at
  `gate.rs:339`, so two threads that both see `false` both store `true` and both proceed. The
  borrow→owner handoff (`Owner::new`'s step 5 backoff at `:346`-`:357`, gated on `requested`) is
  correctly implemented and is what the gate is *for*. What is absent is any claim that two owners
  cannot overlap, and the crate's docs elsewhere read as if that claim were included: `gate.rs:108`
  ("Upstream constructs one per arena and the port keeps that, so gate state stays arena-local instead
  of becoming a process-wide lock on the allocation path") describes it as a handoff, and the
  re-entrancy doc at `arena.rs:6941`-`:6942` ("The token is re-entrant … so a caller already holding
  the gate nests rather than deadlocks") uses the *same* code path that case 3 shows accepts a
  *different thread* as a co-owner.

**Why this is a real API problem and not a theoretical one.** Every owner-path mutation in `arena.rs`
is written against the assumption of one owner. `gate.rs:118`-`:130` states the pattern (C++ "declares
these two as plain `bool` and reaches them through `micron::atom::load`/`store`, i.e. it treats a
non-atomic object as a relaxed atomic via a different type"), and the same argument is recorded at
`docs-sam/fibmalloc-arena-plan-sam.md:313`: "not atomic as a compound update, so a lost update is
possible if a second writer existed. Only owner threads write, so none does" — a property the port
documents for itself and that `§3.1` case 3 shows the types do not enforce. Case 3 shows the type
system permits a second writer to exist with a token in each hand. So the correctness of roughly
thirty `ArenaState` methods rests on a property that is true *by caller convention* and that the
convention is currently impossible to check. `MULTITHREAD_SAFE == true` (`config.rs:155`, with the
compile-time assert at `:420`-`:421`) means this is not a dormant single-threaded build: the port has
committed to a threaded process, and in a threaded process the entry points that mint tokens are
`Arena::allocate`, `push`, `pop`, `ts_pop`, `resize`, `boot`, `release_spare` — seven of the eight
public `Arena` methods.

**The fix, and its cost.** The cheap version is what every real mutex-lite does: store a thread
identity in the gate and assert it.

```rust
pub struct Gate {
    active: AtomicBool,
    requested: AtomicBool,
    // NEW: the tid that owns `active`, or 0. Written only by the thread that flips false -> true.
    owner_tid: AtomicU64,
    borrowers: SpinLock,
    ...
}
```

`Owner::new` then compares its own tid against `owner_tid` in the same place it already loads `active`
(`gate.rs:339`): match → re-entry, `outer = false`; zero → claim it, `outer = true`; other → this is
the case that today silently returns a *mislabelled* token and instead must not return one. Because
`acquire()` currently returns `Owner` and not `Option<Owner>` (`gate.rs:215`), the honest signature
change is `try_acquire() -> Option<Owner<'_>>`, which ripples into all seven `Arena` methods: each
either fails its allocation (`Err`) or, for `pop`, has to decide whether a foreign free is dropped,
queued to the inbox, or an error. The inbox machinery is exactly the answer for that case and U12 owns
it (`arena.rs:6402` records `sync_remote` as the unwritten callee). *Inferred:* the tid check costs
one relaxed load plus one syscall-free TLS read on the acquire path — `nanorod`-style
`SYS_gettid` cached in a `#[thread_local]`/`thread_local!` cell — so the marginal cost is a few
cycles on a path that already does two atomics and a `fence(SeqCst)`. *Measured:* I did not benchmark
it; `docs-sam/fibmalloc-gate-barrier-cost-sam.md` in the same directory has the fence numbers.

The stronger version is D2 (`§7.2`): make "this thread owns arena X" a fact about *identity*, so
`Arena::allocate` is only callable on the owning thread and the borrower path is a *different type*.
That is what the `Owner<'g>`/`Exclusive<'g>` split was reaching for. The gate's atomics are correct;
what is missing is a notion of person.

### 3.2 Moving an `Arena` orphans every grant it handed out

*Measured*, `$JCODE_SCRATCH_DIR/probe-arena-move-sam`, `src/bin/move.rs`<!-- citation-check:ignore --> (a file inside the scratch probe tree, not the repo), run 2026-12-21T01:22:08
local, 100% safe code:

```text
boot ok = true
allocate -> ptr=0x7fbfb7608000 len=1024
present BEFORE move = true
moved. present AFTER move = false
size_of_alloc AFTER move = 0
pop AFTER move = false
second allocate after move gave 0x7fbfb7608400 (old 0x7fbfb7608000)
size_of::<Arena>() = 43008
```

The mechanism, traced through the code. Windows and directs record their arena as an *address*:
`ArenaState::owner_token()` (`arena.rs:6061`) returns
`NonNull::new(core::ptr::from_mut(self).cast())` — the address of the `ArenaState` — and that value is
what `region::back` stores into `Region::owner` (`region.rs:420`, reached from `arena.rs:4616` in
`dedicated` and from the window paths). The read side compares addresses: `size_of_alloc`
(`arena.rs:6108` → the owner test at `:6118`-`:6124`) and `release` (`:5196`,
`if region.owner != self.owner_token() { … }`). Now `let b = a;` moves the arena 43008 bytes to a new
address; every region still carries the old one. So after the move `present()` is false for pointers
that were live a statement earlier, `pop()` **refuses them** (`false`, measured), and the memory is
unrecoverable — `release` will not touch it, and the second `allocate` demonstrates the allocator
simply hands out *different* memory, so the orphaned grant is not even re-adopted. That is a permanent
leak of every live allocation, produced by safe code, with no panic and no debug_assert.

Three aggravating details, each measured:

1. **The docs' stated reason for prohibiting move does not exist.** `arena.rs:6349`-`:6352` says move
   is impossible because it "would invalidate [`ArenaState::inventory`], because windows track against
   a pointer into that field (`:194`)" and that this is "Also structurally impossible without an
   explicit impl". But `tree.rs:11`-`:18` (module prose: "`inventory` is *not* a field") removed the stored
   pointer deliberately ("the borrow checker can no longer be defeated by a stale pointer", `:18`) and the tree
   now stores a `tracked: bool` (`tree.rs:87`, written at `:210`). The
   doc's first claim is stale and its second is false. Meanwhile `inventory` is *not* in fact safe from
   a move in the way that matters: `arena.rs:749`-`:755` on the field still tells the reader "an arena
   must never be moved or copied once a window tracks against it" — a rule whose stated rationale the
   type no longer implements and whose actual violation (`Region::owner`) it does not name.
2. **The `offset_of!(Arena, state) == 0` coincidence is load-bearing and unpinned.**
   `arena.rs:5118`, `:6058`, `:6070` each assert it, and the identity comparisons work *because* the
   state address equals the arena address (I confirmed it: `offset_of!(Arena, state) = 0`,
   `offset_of!(Arena, gate) = 42944` (both printed by the probe transcript in `§4.1`); `&a as *const Arena ==
   &a.state as *const ArenaState` printed `true`). *Measured:* **no `const` assertion and no test
   anywhere checks it** (`grep -rn "offset_of!(Arena" src/ tests/` → three doc-comment hits in
   `arena.rs`, zero in `arena_test.rs` or `uc01_sizes_test.rs`). A field added above `state`, or the
   `#[repr(C)]` dropped, breaks owner identity in the direction of *refusing* grants: no UB, but every
   `pop` returns false and the arena leaks everything. One line fixes it, and the file's own style
   already uses that line elsewhere (`const _: () = assert!(size_of::<Radix>() == PAGE_SIZE);` at
   `region.rs:162`): `const _: () = assert!(core::mem::offset_of!(Arena, state) == 0);`.
3. **Nothing in the crate makes an `Arena` non-movable, and something needs to.** I would not force
   `Arena` onto the heap by returning `Box`/pinning it — the C++ puts `__arena` in a `thread_local`
   (`docs-sam/fibmalloc-arena-plan-sam.md` §5.2, and `arena.rs:974`-`:976` flags the practical obstacle:
   `MpscFreeQueue::new` cannot run in const context because of `array::from_fn` at `mpsc.rs:196`, which
   `arena.rs:975` notes "blocks a `const`-initialised `thread_local!` arena, which is what U7's bootstrap
   would otherwise want"). The cheap, Rust-idiomatic lock is to make the type non-`Move` *by accident
   of a real feature it needs anyway*: `impl Drop for Arena` (U11, which the file says must exist and
   must live on `Arena`, `arena.rs:6366`-`:6372`) also makes the type non-copyable and, more to the
   point, makes moving it a *drop*. So the right sequencing note for the code lane is: when U11 lands
   `Drop`, `Drop::drop` must assert the arena's address still matches what its regions carry, or —
   better, since a moved value's `Drop` runs at the *new* address and would fail spuriously — U11 must
   add an explicit `assert_eq!(self.owner_token(), stored_first_region_owner)` **plus** document that
   `Drop` makes moving an arena with live grants a panic rather than a leak. Until then, a
   `#[deny(unused)]`-style guard is not available, so the honest interim fix is a doc-comment
   correction (B-3's minimal form) plus the `offset_of` pin.

### 3.3 The three `#[allow(clippy::not_unsafe_ptr_arg_deref)]` sites

*Measured:* exactly three, at `arena.rs:6107`, `:6168`, `:7141`. (The brief expected three; the count
holds. `:5807` is a doc mention, not an attribute.) All three are on *safe* `pub fn`s taking
`*const u8`. My judgement, individually:

| Line | Item | Reads memory at `p`? | Verdict |
|---|---|---|---|
| `:6107` | `size_of_alloc` (`:6108`) | Indirectly: `region::lookup(p)` derefs the *table*, then `&*region` for the owner test, then `extent(region, p)` | **Load-bearing as written, and the reasoning is right** — see below |
| `:6168` | `has_provenance` (`:6169`) | Same `lookup` + `&*region` owner test, no `extent` | **Load-bearing, same reasoning, one flaw** |
| `:7141` | `resize` (`:7142`, U10 `4cdd788`) | **Yes**: `copy_nonoverlapping(p, fresh.ptr, bytes)` at `:7216` | **Weakest of the three; keep the allow but change the signature** |

For `:6107` and `:6168` the stated rationale is (`:6097`-`:6106`): the lint "is a false positive *for
this body* … nothing here reads memory at `p`. `region::lookup` derives an index from the address;
`extent` compares `p` against a base and computes … all address arithmetic. A garbage `p` can only
produce a wrong answer, never a fault, and `arena_test.rs` proves it by passing null and
`usize::MAX / 2` and getting 0." I verified the substance: `region.rs:386` `lookup` computes
`addr - base`, bounds-checks against `VA_RESERVATION_SIZE`, and indexes the table — no dereference of
`p`'s surroundings — and the fail-closed arm is the final membership test documented at `region.rs:382`
-`:385` ("A region is published across its whole `reservation`, but only `bytes` of that is accessible,
so a pointer landing in the padding tail must still read as unknown"). **Agree: keep both allows.**
Making these `unsafe fn` would be actively harmful, because they are the *auditing* API — a foreign
thread checking whether a pointer is live must be able to ask without first proving the pointer is
safe, which is the point `:6104`-`:6106` makes.

The flaw in `:6168`'s case is one line of doc, not logic: the comment for `has_provenance`
(`:6160`-`:6167`) does not itself restate the "no dereference" argument, it borrows the one attached to
`size_of_alloc`, so a reader at `:6168` sees an `#[allow]` with no justification within the same
screenful of text. Duplicate the sentence.

`resize` at `:7141` is different in kind and I disagree with its allow as written. The comment
(`:7133`-`:7140`) argues the lint is "a false positive about the *caller* having to prove anything",
because `copy_nonoverlapping` only runs past the `old != 0` check at `:7157`-`:7158` and `size_of_alloc` is
the liveness proof. That argument is sound **today**, and it is now *tested*, not just argued: the eleven
resize tests at `arena_test.rs:10360`-`:10650` (at 4a3306c; the body landed in 4cdd788, the matrix in 20c606f) pin the two arms that make refusal
durable — `resize_foreign_pointer_is_refused_and_its_owner_is_untouched` (`:10396`),
`resize_interior_pointer_is_refused_rather_than_freed` (`:10430`), `resize_to_zero_frees_the_block_and_reports_null`
(`:10452`). That last one corrects a claim I had drafted here and the coordinator's measurement confirmed
by test: `resize(p, 0, keep)` **frees** the block via `state.release` at `:7164` and reports null — it
does not leak — and a foreign/dead pointer returns null at `:7158` *without* allocating, so the port is
not libc-`realloc`-shaped (which would alloc-and-free-the-original); both were worth verifying and I
could not have from reading alone. The redzone arm inside the shrink path is `unreachable!()` at `:7176`
guarded by `const { crate::config::REDZONE }` (`:7174`) with the assert at `config.rs:402`, so any
redzone-axis test I could name is unbuildable on this profile — that coverage belongs to the `harden`
lane, not the test lane. What remains true of my criticism: the argument depends on a property the crate
does not guarantee — that `size_of_alloc` cannot report nonzero for a pointer that is not live and
writable. That
is exactly what `§3.4` shows is forgeable, and what `§3.2` shows can *become* wrong after a move (post-move,
`size_of_alloc` returns 0 and `resize` refuses — so the move case *fails safe* here, which I checked and
is worth knowing). And the body dereferences `p` regardless of the caller's knowledge. My recommendation
is to keep the function safe and *drop the allow* by removing the trigger: take `NonNull<u8>` instead
of `*mut u8` (`:7142`'s `p`) and keep the null case as a separate `resize_or_alloc` arm. A `NonNull`
argument is not a "raw pointer that might be dereferenced", so the lint does not fire, and the
`Option`-shaped API (`resize(Option<NonNull<u8>>, Layout)`) says out loud the thing the current code
says in a comment at `:7145`-`:7147` (`if p.is_null() { return self.push(n).ptr; }`, i.e. "null means
allocate"). The `malloc.hpp:499` fidelity argument in the comment ("the safe signature is what lets the
malloc layer resize a pointer it did not allocate without an `unsafe` block" — and that line is real,
`byte *ptr = owner->resize(old.ptr, size, preserve_bytes);`, I read it this time) survives that change
intact, because `Option<NonNull>` is still safe to construct from a caller's arbitrary address.

One more API note on `resize`, and it is narrower than "return `Result`". The raw `*mut u8` return is
*faithful*: upstream declares `resize(byte *p, usize n, usize keep = ~usize{}) -> byte *` at
`arena.hpp:1184`-`:1185`, and the port mirrors its five return sites one-for-one — `:7146`
(`self.push(n).ptr`), `:7158`, `:7165`, `:7182` (`return p`), `:7191`, `:7220` (`fresh.ptr`). So my
`Result<Chunk, ResizeError>` in `§2.1` is a **departure, not a correction**, and it has to be argued
against D1: `Chunk` is 16-byte `#[repr(C)]` and `Result<Chunk, E>` has no stable layout, neither of
which crosses an `extern "C"` boundary well. The ergonomic defect the raw return actually creates is
that length is lost and every caller must recover it through `state.size_of_alloc(p)` — a method on
`ArenaState` (`arena.rs:729`; struct doc from `arena.rs:700`, impl from `arena.rs:971`), which today *requires* the public `state` field this
review recommends hiding (`§2.2`/D-3). That is the dependency worth naming: if the return became
`(NonNull<u8>, usize)` or a safe-Rust-only `Result<Chunk, _>`, one more reason to keep `state` public
would disappear. The dedicated-tier measurement the coordinator ran makes the same point from the other
side — `resize` past `FIB_DIRECT_LIMIT + 3*FIB_UNIT` (274432) reports extent 278528 = 68 pages, not a
Fibonacci number, because the direct tier rounds by bin step; the test
`resize_grow_past_the_direct_limit_reports_a_bin_rounded_not_fibonacci_extent` (`arena_test.rs:10603`)
pins it. A caller that learns "sizes round up to Fibonacci numbers" from the ladder table will be wrong
for exactly the requests whose length it most wants back, which is another argument for returning it.

*Inferred, and stated as such:* I did not attempt to compile with the attributes removed to confirm the
lint fires at each site. The two reviews that precede mine in `docs-sam/u10-review-sam.md` and
`docs-sam/u10-review-goat-sam.md` both report that experiment for `:7141` (wolf, VERDICT 1 item 3:
deleting the attribute on a scratch copy gives `error: this public function might dereference a raw
pointer but is not marked 'unsafe'`, rc=101), and I have no reason to doubt it. For `:6107`/`:6168` I
read the lint's own trigger condition against the bodies instead of running clippy.

### 3.4 A foreign thread can become the arena's owner in the only way that matters

`Region::owner` is an address (`region.rs:60`, `pub type Owner = NonNull<c_void>`). The owner test is
an address comparison. So the question "can a thread that is not the owner make the arena believe it
is?" reduces to "can it produce the address?". Yes, from a `&Arena`, in safe code:

```rust
// The arena's own address is reachable by safe means:
let forged: Option<region::Owner> =
    Some(core::ptr::from_mut(&mut arena.state).cast());   // exactly arena.rs:6061's expression
```

`Arena::owner_token` (`:6061`) and `const_owner` (`:6074`) are `fn`, i.e. private, so an *external*
caller cannot use them — good, and worth noting as a deliberate choice I confirmed by reading, since
`region.rs:309`'s doc (`publish`'s `# Safety`) once pointed callers at `Arena::owner_token` as "the safe
way to obtain the pointer of the region that granted an address" and no longer can. But the *shape* of
the identity is unguarded: `region.rs:60` makes `Owner` a public alias for a `NonNull` anyone can mint
from any address, and `region.rs:420`'s `back(out, owner, bytes, direct)` takes that alias as an
argument. `ArenaState::dedicated` at `arena.rs:4616` is a `pub fn` on a `pub` type reached through a
`pub` field (B-1), so `arena.state.dedicated(...)` runs on any thread the caller likes — with no gate
acquired at all, because the gate lives on `Arena` and this call goes straight to `ArenaState`. That is
the concrete form of the abstract complaint: **B-1 and B-2 compose.** Hiding `state` closes the
`ArenaState`-direct route; the tid check in the gate closes the token route. Either alone leaves the
other open, which is why `§2.5` lists both.

The one genuinely good news in this section: *measured*, `ArenaState: !Sync`, so none of this is
reachable from *another* thread while the owner is running — a borrow of the arena across `thread::scope`
fails to compile. I ran that probe deliberately, and the error is a real line of defence:

```text
error[E0277]: `NonNull<Window>` cannot be shared between threads safely
   --> src/bin/share.rs:4:38  citation-check:ignore
    = help: within `ArenaState`, the trait `Sync` is not implemented for `NonNull<Window>`
note: required because it appears within the type `Option<NonNull<Window>>`
note: required because it appears within the type `ArenaState`
   --> .../fibmalloc-core/src/arena.rs:729:12 citation-check:ignore
```

But that defence is *accidental*: `runs.rs:604`-`:607` says the module declined to add the markers, so
`Sync` is negative because a `NonNull` field happens to be in the middle of `ArenaState`'s field list,
not because anyone decided `ArenaState` must not be shared. The moment a future unit needs to hand a
borrower a view — which is precisely what §9.6 and U9 are for — someone will add the `unsafe impl Sync`
that makes the "foreign thread can now mint owner tokens" case live. `§4.4` is the recommendation that
prevents that: state the split *now*, as two types.

---

## 4. The `Send`/`Sync` contract, measured and judged

### 4.1 Layout and auto-traits, verbatim probe output

Run 2026-12-21 01:38:57 local (`2026-12-21T01:38:57-05:00`), `$JCODE_SCRATCH_DIR/probe-api-sam`,
release, default features. The probe is the method-existence trick (an inherent `fn is_send` only
compiles when `T: Send`, and inherent methods beat a blanket trait method), so it reads the *actual*
auto-trait computation rather than a name match. 100% safe code, no repo mutation.

```text
Arena                 43008 a64  Send=false Sync=false
ArenaState            42944 a64  Send=false Sync=false
Gate                      4 a1   Send=true  Sync=true
Owner<'static>           16 a8   Send=true  Sync=true
Exclusive<'static>       16 a8   Send=true  Sync=true
Chunk                    16 a16  Send=false Sync=false
HotSlot                  24 a8   Send=false Sync=false
RunHint                  16 a8   Send=false Sync=false
HintTable              4096 a64  Send=false Sync=false
Region                   40 a8   Send=false Sync=false
Run                     280 a8   Send=false Sync=false
Window               149552 a8   Send=false Sync=false
Direct                  136 a8   Send=false Sync=false
CachedSlot               24 a8   Send=false Sync=false
Magazine               1160 a8   Send=false Sync=false
StackMagazine          1160 a8   Send=false Sync=false
BatchMagazine            24 a8   Send=false Sync=false
FibTree                5150 a2   Send=true  Sync=true
Inventory               104 a8   Send=true  Sync=true
ClassEntry                2 a1   Send=true  Sync=true
SpinLock                  1 a1   Send=true  Sync=true
Payload                  16 a8   Send=false Sync=false
MpscFreeQueue<64>      4224 a64  Send=false Sync=true
*mut u8                   8 a8   Send=false Sync=false
core::ptr::NonNull<u8>      8 a8   Send=false Sync=false
core::ptr::NonNull<Run>      8 a8   Send=false Sync=false
offset_of!(Arena, state) = 0
offset_of!(Arena, gate)  = 42944
va::base() = 0x7fbfb8600000
fresh Arena address = 0x7ffff58d5700, fresh state address = 0x7ffff58d5700, equal = true
va::base() after an Arena was created but never booted = 0x7fbfb8600000
```

*Measured, from the same source tree as the run, for the one thing the probe cannot tell me:* there is
exactly **one** `unsafe impl` in the crate — `mpsc.rs:483`, `unsafe impl<const N: usize> Sync for
MpscFreeQueue<N> {}`. Everything else in the table is the compiler's own auto-trait derivation. That
matters for how much of it is a *decision* versus an *accident*, which is what the rest of this section
is about.

Two profile notes from the same probe directory. Enabling `run-batch` swaps the magazine alias
(`runs.rs:649`/`:652`, the two cfg-gated `pub type Magazine` lines), which shrinks the enclosing arena type from 43008 to 14592 bytes — the earlier measurement of that
switch, verbatim: `Magazine=1160 StackMagazine=1160 BatchMagazine=24 Arena=43008` on the default profile
against `Magazine=24 StackMagazine=1160 BatchMagazine=24 Arena=14592` with `--features run-batch`. I
re-ran the batch build at 01:39:29 as a confirmation and the run is reported separately below; treat the
earlier pair as the recorded figure and the `run-batch` feature as the crate's one real shape knob.
Second note, relevant to `§7.3`: `HintTable` at 4096 bytes is 9.5% of a default-profile `Arena` and the
`recent` array (27 magazines × 1160 B, `arena.rs:933` + `runs.rs:102`) is the dominant term. The batch
profile trades a 24-byte magazine for 28 kB of arena, which is the whole argument for keeping it as a
feature rather than a runtime knob.

### 4.2 `Arena: !Send + !Sync` is right, and it is right by accident

*Measured reasoning for each half:*

`!Send` — correct, and for the reason the crate cares about. An `Arena` is per-thread state by design
(`arena.rs:6385` onward — the `impl Arena` block; the same const-context argument against a `thread_local` is at `arena.rs:974`-`:977`, and `docs-sam/fibmalloc-arena-plan-sam.md` §5.2 puts it in a `thread_local`). It
would also be wrong in a second way: `owner_token()` (`:6061`) publishes the arena's *address* into
every region it backs, so sending an arena that has already granted something would break identity
exactly like `§3.2`'s move does. `!Send` prevents that for free, and this is the strongest argument for
keeping the type un-sendable even after U11's `Drop` lands.

`!Sync` — the *consequence* is wrong even though the *status* is desirable. `ArenaState: !Sync` is
derived from `Option<NonNull<Window>>` (`windows`, `arena.rs:735`) appearing in the field list, and
`runs.rs:604`-`:607` explicitly declines to make that a decision ("No `unsafe impl Send`/`Sync` for
these types, on purpose … a wrong `Sync` is exactly the kind of claim that cannot be taken back later").
So the crate currently has this property: **the U9 borrower queries, which `arena.rs:6065`-`:6073`
documents as upstream `const noexcept` and "what lets a foreign thread run `present` against a shared
arena, which is the §9.6 concurrent-read contract U9 exists to satisfy", are unreachable from a foreign
thread.** I verified that directly (`probe-api-sam/src/bin/share.rs`<!-- citation-check:ignore -->, a file inside the scratch probe tree, `thread::scope` + `&arena.state`):

```text
error[E0277]: `NonNull<Window>` cannot be shared between threads safely
   --> src/bin/share.rs:4:38  citation-check:ignore
    = help: within `ArenaState`, the trait `Sync` is not implemented for `NonNull<Window>`
note: required because it appears within the type `Option<NonNull<Window>>`
note: required because it appears within the type `ArenaState`
   --> .../fibmalloc-core/src/arena.rs:729:12 citation-check:ignore
```

That is not a bug today, because U9's contract is unwired and the tests that exercise the borrower path
do it on the owner thread (`uc_slice_test.rs:158`, `:183`). It becomes a bug at the moment someone wires
the concurrent audit, and the way it will be "fixed" is by adding `unsafe impl Sync for ArenaState` —
which is precisely the change that makes `§3.4` live: it would give another thread `&ArenaState` on
which `dedicated`/`new_small`/`release`/`pop_known` are all `pub fn`, so it could mint owner tokens and
mutate shared state without ever touching the `Gate`. The gate is on `Arena`; the mutable surface is on
`ArenaState`; `state` is `pub`.

One more measured sentence for this section, because it is the kind of thing a `Sync` debate turns on:
nothing in `gate.rs` declares `unsafe impl Send` or `unsafe impl Sync` (*measured*: `grep -c "unsafe impl"
gate.rs` = 0, and no `PhantomData` or marker type anywhere in the file). `Gate`'s `Send + Sync` and
`Arena`'s `!Send + !Sync` both arrive by structure alone. That is fine for `Gate` — `AtomicBool`s make
the right answer automatically — and unsatisfying for `Arena`, where the auto-derived answer happens to
be the one the design wants but is not the one the design argues for. The crate already knows how to do
this explicitly: `MpscFreeQueue`'s `Sync` is an `unsafe impl` under a written `# Safety` block
(`mpsc.rs:477`-`:483`, "the invariant, not the type system", `:470`). The `Borrower<'a>` in `§5.2` is
the place where that same explicitness belongs on the arena side, whichever polarity the owner-lane
finally picks.

### 4.3 The contract table: what each type's traits mean, and what they should mean

| Type | Measured | Is that what the module intends? | Action |
|---|---|---|---|
| `Arena` | `!Send !Sync` | `!Send` intended. `!Sync` **undesirable** but currently protective. | Keep both, and *add* a `Borrower<'a>` that is `Sync` (`§5.2`). |
| `ArenaState` | `!Send !Sync` | Never decided; derived from `NonNull<Window>`. | **Hide it** (B-1). Then its auto-traits stop being a public contract. |
| `Gate` | `Send + Sync`, 4 B, align 1 | Intended: it is the cross-thread handoff, `membarrier` path at `gate.rs:41`. | Keep. `align(1)` is worth pinning with a const assert — it costs nothing and the four-byte layout is the whole "no lock" claim. |
| `Owner<'g>` | `Send + Sync`, 16 B | **Wrong on both.** A token proving "I hold the arena" must not be sendable. | Add `PhantomData<*const ()>` or `Rc`-style `!Send` marker; keep the lifetime. |
| `Exclusive<'g>` | `Send + Sync`, 16 B | Wrong on both, same reason. | Same. |
| `Chunk` | `!Send !Sync`, 16 B a16 | Fine (`*mut u8` does it). Note `a16` is deliberate and pinned (`arena.rs:7305`). | Keep. |
| `Region` / `Run` / `Window` / `Direct` | all `!Send !Sync` | `runs.rs:604`-`:607` declines to decide. `Window` = 149552 B. | Keep as is; do not add markers in `runs.rs`. |
| `Magazine` (both variants) | `!Send !Sync` | Consistent with holding `CachedSlot`s. | Keep. |
| `FibTree` / `Inventory` | `Send + Sync` | Fine — no raw pointers to foreign-owned memory (`tree.rs:11`-`:18`). | Keep. |
| `MpscFreeQueue<N>` | `!Send`, `Sync` (via `mpsc.rs:483`) | Intended and correct: multiple producers, one consumer. *Measured:* the `Sync` is not the compiler's — `mpsc.rs:483` is an `unsafe impl` whose `# Safety` block (`:477`-`:482`) states the consumer-only invariant it is conditioned on; the `!Send` comes from `Cell`-ish interior state, so the *queue object* cannot migrate while shared, which is what a multi-producer/single-consumer design wants. The row's subtlety: `Payload` is `!Send !Sync` (`§4.1`), so what migrates is the *address inside* the queue, not anything pointer-like — exactly the asymmetry U9's cross-thread free depends on. | Keep, and add a doc sentence that `Sync` is what the `unsafe impl` grants and `!Send` is what the compiler withholds. |
| `Payload` | `!Send !Sync` | Correct: it is a token for a slot another thread's arena owns. | Keep. |
| `SpinLock` | `Send + Sync` | Standard and right. | Keep. |

**The row that surprises people:** `Owner<'static>` and `Exclusive<'static>` are both `Send + Sync` and
both *should* be `!Send + !Sync`. `Owner` holds `&'g Gate` (`gate.rs:312`, measured 16 bytes = 8-byte
reference + 1-byte `outer` + padding). Nothing about the type says "the thread that called `acquire()` is
still running". So a caller can move a token to another thread and the RAII `Drop` will release *that*
thread's claim, which is worse than the `§3.1` case because it looks intentional. A one-line marker
(`PhantomData<core::marker::PhantomPinned>` does not give `!Send`; use
`PhantomData<*const ()>` or hold a `thread_local`-derived id) makes both traits negative, costs 0 bytes
(*measured*: `Owner` is 16 bytes with 7 bytes of padding available, since `outer: bool` sits in an
otherwise 8-byte-aligned struct), and it converts `§3.1`'s "safe code can pass a token around" from
possible to uncompilable. **This is the cheapest single fix in the whole review and I would do it before
the tid work**, because it also documents itself: a reader who sees `!Send` on the token asks "why?" and
the answer is the invariant.

The tid check is still needed — `!Send` on `Owner` stops token *passing*, not token *creation* on a
foreign thread (`§3.1` case 1 and case 3) — but the two fixes are complementary and the marker is the
cheaper one.

### 4.4 The self-deadlock/livelock that `§3.1` case 4 found, and what it says about `Exclusive`

*Measured*, same probe, run 01:20:35 local: main thread holds an `Owner` from `acquire()`, then calls
`g.try_acquire_exclusive()`. The process did not return; I killed it (`exit=137`, i.e. `SIGKILL`).

The mechanism, from `gate.rs:224` (`try_acquire_exclusive`) → `exclusive_with_barrier_result` (`gate.rs:237`)
→ the borrower-side sequence: `lock_borrowers()` then `requested.store(true)` then `fence(SeqCst)` then
`is_active()` — and `active` is `true`, because this same thread set it in `Owner::new` and never
dropped the token. So it waits for an owner that is itself. Upstream has the identical structure
(`fib_gate.hpp:71`-`:78`) and does not deadlock only because the borrower in C++ is by construction a
*different* thread — the whole freeze/relinquish scenario at `fib_gate.hpp:13`-`:15` presumes two people.
Rust cannot presume that, because Rust's `&Gate` is `Sync` and nothing on `try_acquire_exclusive` takes a
thread identity either.

For the API this means: `Gate`'s two entry points are a *pair* that only makes sense across threads, and
neither one can tell whether it is being used that way. That is the same missing concept as `§3.1`
(personhood), surfacing as a hang instead of corruption. It is also the reason `§5.2`'s `Borrower<'a>`
should be the only way to reach `try_acquire_exclusive` from a public API: the borrow token should be a
*separate type from the owner token* and its constructor should refuse to run on the owner thread.

`§7.2` (D2) is the recommendation to make thread identity a first-class value in this crate. `§3.1`'s
fix list, ranked by cost:

1. `PhantomData<*const ()>` in `Owner`/`Exclusive` — 2 lines, 0 bytes, kills token passing. **Do now.**
2. `offset_of!` pin for `Arena::state` — 1 line, kills the silent-breakage path from `§3.2`. **Do now.**
3. `Gate::owner_tid: AtomicU64` + `try_acquire() -> Option<Owner>` — ~30 lines and 8 bytes per gate,
   kills `§3.1` case 1/3 and `§4.4`. Do before M6, because a Level-1 `GlobalAlloc` is exactly where
   someone will call this from a second thread.
4. `impl Drop for Arena` (U11) asserting owner-address consistency — needs `§3.2`'s caveats. Do with U11.

---

## 5. The missing Level-1 API, and the shape I would freeze

### 5.1 What must exist for this to be an allocator

Five things, none of which are in the workspace today (`§1`). The C++ has all five; `../API-SPEC-sam.md:193`
counts nine `extern "C"` definitions in `malloc-c.hpp` (plus five declarations in `malloc_forward.hpp`), and `lib.rs:4` ("there is no allocator yet, and this
crate defines no `malloc` symbols") is the port agreeing that it has none.

1. A `#[global_allocator]`-compatible type: `alloc`, `dealloc`, `realloc`, `alloc_zeroed`, taking and
   returning `Layout`/`NonNull<u8>` per `GlobalAlloc`'s signature.
2. Per-thread arena identity — TLS or a handle — so `dealloc` from thread B routes to the arena that
   made the block, or to its inbox. (`ts_pop` at `arena.rs:7009` is the primitive; `arena.rs:6402`
   records `sync_remote` as the unwritten caller that drains the inbox.)
3. The alignment path. *Measured gap:* nothing in `fibmalloc-core` implements upstream's
   `__aligned_grant` over-allocate-and-carve trick — no `aligned_prefix` type, no
   `native_block_alignment` const anywhere in `src/` (grep, zero hits), and `Arena::allocate` takes a
   plain `usize` (`arena.rs:6560`). So the libc aligned entry points have no core to
   sit on yet. This is real work, not naming; see D-7 and `§7.1`.
4. The C ABI: `extern "C" { fn malloc(size: usize) -> *mut u8; ... }` with `errno = ENOMEM` on failure
   (D1 and the FR rows in `../API-SPEC-sam.md`), plus the `fibmalloc_*` introspection set if D1 says so.
5. The failure contract, stated once: malloc returns null and sets ENOMEM; Rust's
   `GlobalAlloc::alloc` returns null (which the runtime turns into `handle_alloc_error`);
   `try_alloc` returns `None`. Three callers, one behaviour.

### 5.2 The Rust-level API I would recommend, before the C ABI

Two types and an error, replacing today's 132-item surface with about 20 items:

```rust
/// The owning handle. Not `Send`, not movable-out-of-their-thread, one per thread.
pub struct Arena { /* gate: Gate, state: ArenaState */ }        // as today, state now private

/// A borrower's view of a *live* arena: exactly the const queries, no gate, no mutation.
pub struct Borrower<'a> { /* &'a Arena, with an arena-identity proof captured at construction */ }

pub struct Grant { ptr: NonNull<u8>, len: usize }               // replaces `Chunk` at Level 1

pub enum AllocError { OutOfMemory, NotProvisioned, MisalignedShape }
pub enum FreeError  { NotMine, AlreadyFree, DoubleFree, ForeignQueued }

impl Arena {
    pub fn boot() -> Result<Arena, AllocError>;                 // was: new() + boot(&mut self) -> bool
    pub fn alloc(&mut self, layout: Layout) -> Result<Grant, AllocError>;
    pub fn alloc_zeroed(&mut self, layout: Layout) -> Result<Grant, AllocError>;
    pub fn realloc(&mut self, g: Grant, new_layout: Layout) -> Result<Grant, AllocError>;
    pub fn free(&mut self, g: Grant) -> Result<(), FreeError>;  // was pop(p, claimed)
    pub fn borrower(&self) -> Borrower<'_>;                     // the ONLY way to get a &Arena view
    pub fn stats(&self) -> ArenaStats;                          // replaces 5 public query methods
}

impl Borrower<'_> {
    pub fn len_of(&self, p: *const u8) -> Option<usize>;        // was size_of_alloc's 0-means-two
    pub fn present(&self, p: *const u8) -> bool;
    pub fn is_valid_block(&self, p: *const u8) -> bool;
    pub fn has_provenance(&self, p: *const u8) -> bool;
    pub fn usage(&self) -> usize;
    pub fn available_buffer(&self) -> usize;
    pub fn try_lock_for_maintenance(&self) -> Option<Maintenance<'_>>;  // owns Exclusive
    pub fn remote_pop(&self, g: Grant) -> Result<(), FreeError>;        // was ts_pop
}

impl std::alloc::GlobalAlloc for FibMalloc { /* delegates to the thread's Arena */ }
```

Why this shape specifically, in four sentences. `Grant` as an opaque newtype is what makes `free`'s
error enum meaningful — a caller cannot hand me a pointer that was never a `Grant`, so `NotMine` becomes
"freed into the wrong arena" (a real, checkable event via `Region::owner`) instead of "you lied to me".
`Borrower<'a>` with the identity proof captured at construction is what lets the crate add
`unsafe impl Sync for Borrower<'_>` *without* making `ArenaState` sync — it is the type-level expression
of "these six reads are safe concurrently, everything else needs the gate", which is exactly the
boundary `arena.rs:6062`-`:6064` says upstream makes total with `private:` and that this port currently
makes total with a convention. `boot()` returning `Result<Arena, _>` deletes the unbooted-arena state
rather than documenting it. And `try_lock_for_maintenance()` owning the `Exclusive` is what turns
`§4.4`'s hang into an `Option::None`.

What I would **not** do: no `unsafe fn` on the Level-1 surface, no raw `*mut u8` parameter anywhere
above the C ABI layer, no `claimed`-style advisory argument, and no public `ArenaState`. If the plan's
U-series needs public internals for its own tests, `pub(crate)` plus the in-tree `#[path]` test module
already covers it (that is how `arena_test.rs` works today).

### 5.3 Feature-gate posture

*Measured, `Cargo.toml:23-29`:* one feature, `run-batch`, and the crate is
`#![cfg_attr(not(test), no_std)]` (`lib.rs:26`) with `libc` an unconditional dependency
(`Cargo.toml:16-20`). That is the right default and it needs one addition and one clarification:

```toml
[features]
default = []            # keep: the crate must stay usable from a no_std kernel-adjacent caller
std     = []           # NEW: gates std::alloc::GlobalAlloc impl + thread::current ids + the errno path
run-batch = []         # already there; the shape knob for the per-thread cache (see §7.3)
```

and the Level-1 crate (`fibmalloc`, M6) rather than the core owns the `GlobalAlloc` impl, so that
`fibmalloc-core` keeps its "no allocator yet" property (`lib.rs:4`, `Cargo.toml:3`) and a `no_std`
consumer is not forced to link `std` to read the stats API. Threading: **do not** feature-gate
`MULTITHREAD_SAFE`. It is `true` with a compile-time assert (`config.rs:155`, `:420`-`:421`) and the
`membarrier` fallback in `gate.rs` is written for the threaded case; making threading a feature would
mean two different owner-discipline models in one crate, and `§3.1` is hard enough to reason about with
one. If a single-threaded build is ever wanted, express it as "gate operations are `#[inline(always)]`
no-ops and the tid check is `const { true }`", which keeps one API.

---

## 6. The unsafe boundary: 16 functions, 3 suppressions, and who can check what

### 6.1 Complete inventory of public unsafe surface

*Measured* (`grep -n "^ *pub unsafe fn"` over the non-test sources, at my snapshot): **16 items**, and
every one has an adjacent `# Safety` block — the gap between heading and signature is 4 to 23 lines, so
none is a bare marker:

| # | Item | Line | `# Safety` gap | Precondition caller-checkable? | Verdict |
|---|---|---|---|---|---|
| 1 | `pub unsafe fn remember_hint(hints: &mut HintTable, p: *const u8, r: NonNull<Run>)` | `arena.rs:356` | 10 | **Partly.** "p must be a live, dereferenceable pointer into r." is not checkable by anyone; that is the point of `unsafe`. | Keep the `unsafe`; **change** the shape (`§6.3`). |
| 2 | `ArenaState::discard_window` | `arena.rs:1714` | 14 | Yes: gate held + `&mut Window` you own. | **Hide** with the rest of the type. |
| 3 | `ArenaState::extent` | `arena.rs:4813` | 9 | Yes: `region` must be live and backed. | Keep, hidden. |
| 4 | `ArenaState::forget_temporal` | `arena.rs:4918` | 16 | Yes, and the note is the best in the crate — see below. | Keep, hidden. |
| 5 | `ArenaState::pop_known` | `arena.rs:5830` | 15 | Yes: "known to be mine", i.e. the caller holds a `Chunk` from this arena. | Keep, hidden. |
| 6 | `window_of` (free fn) | `arena.rs:6275` | 23 | Yes: `region` from `lookup` on an address this arena granted. | **Keep public.** |
| 7 | `direct_of` (free fn) | `arena.rs:6308` | 4 | Same. | **Keep public.** |
| 8 | `MpscFreeQueue::ready_at` | `mpsc.rs:228` | 6 | Yes: consumer role. | Keep public. |
| 9 | `MpscFreeQueue::maybe_nonempty` | `mpsc.rs:246` | 4 | Yes: consumer role. | Keep public. |
| 10 | `MpscFreeQueue::pop` | `mpsc.rs:317` | 11 | Yes: consumer role. | Keep public. |
| 11 | `MpscFreeQueue::drain` | `mpsc.rs:357` | 7 | Yes: consumer role. | Keep public; **change** the callback to `NonNull`. |
| 12 | `MpscFreeQueue::drain_snapshot` | `mpsc.rs:393` | 10 | Yes, plus "the snapshot may contain recycled slots" per its note. | Keep public. |
| 13 | `MpscFreeQueue::consumed` | `mpsc.rs:431` | 4 | Yes: consumer role. | Keep public. |
| 14 | `region::publish` | `region.rs:309` | 4 | Yes for lifetime; the *ownership* half points at a constructor that is now private. | Keep public; see below. |
| 15 | `region::unback` | `region.rs:521` | 5 | Yes, and the note names the RVWMO `sc.w` livelock consequence. | Keep public; **change** signature to take `&mut Window`. |
| 16 | `va::release` | `va.rs:288` | 4 | **Partly** — the bounds check is real, the in-use check is not, and the doc says so. | Keep public. |

Type-level: **`MpscFreeQueue` has exactly one `unsafe impl` in the crate** (`mpsc.rs:483`, `Sync`), and
its comment (read at that line) is the one place where the crate makes a cross-thread claim in code
rather than prose. All other `Sync`/`Send` facts in `§4.3` are the compiler's derivation.

**Counting the `# Safety` headings:** *measured* 14 in `arena.rs`, 7 in `mpsc.rs`, 3 in `region.rs`, 2 in
`va.rs` — 26 against the 16 public functions. The ten extras are *measured*, and they are all real
doc blocks rather than padding, which is the point: `arena.rs` has seven on non-public or safe-but-
contract-bearing items (`:648` `metadata`, `:1070` `sync_ranks`, `:1815` `unlink_run`, `:1867` `list_run`,
`:2706` `purge`, `:2789` `reclaim_for`, `:4456` `reclaim_direct` — by visibility three `pub(crate)`, two
private, and two *public but safe* (`unlink_run`, `list_run`), where a `# Safety` heading on a safe
function is the crate saying "no `unsafe` block needed, but the contract is real"), `region.rs` one on its
private `unsafe fn index_range` (`:243`), `va.rs` one on `commit` (`:153`), and `mpsc.rs` one on the
`unsafe impl Sync` block (`:477`-`:482`). That
density is good evidence the author treated `unsafe` as a documentation obligation rather than a lint
suppression, and `forget_temporal` (`arena.rs:4918`-`:4923` is its `# Safety` doc — the earlier `:4903` cited the wrong run) is the representative quality:

> `last.ptr` must be null or a live allocation in a region this arena owns, and the caller must hold
> exclusive arena access. Those are the `window_of`/`direct_of` embedding contract plus the gate: the two
> `temporal` writes mutate a run/direct that other owner-path code reads, and only an exclusive holder
> may be doing this while the memo is being rewritten.

That is a precondition, a justification, and a pointer to the invariant that makes it checkable, in
three lines. Same for `remember_hint`'s explanation of *why* the marker exists rather than a debug
assert (`arena.rs:353`-`:355`: "The body itself performs no unsafe operation … so this marker exists
purely to carry the precondition above. That is why it is kept rather than traded for a runtime check:
`p`'s liveness is unprovable here, and a debug assert would not catch the aliasing case.") — a
statement about the *type* of the contract, which most unsafe APIs get wrong by making `unsafe` mean
"the compiler could not figure it out".

**One precondition in the set is not stated by the function that has it, and that is the actual finding —
a correction to my earlier draft.** `region.rs:309`'s `publish` does *not* require gate-held-or-main in
its `# Safety`; verbatim (`:306`-`:307`): "`region` must be live for as long as it is published, and its
`base`/`reservation` must describe a mapping it actually owns." The gate claim lives one layer up, in
prose the compiler never checks: the module header at `region.rs:27` (the upstream write "happens under
the owning arena's exclusive gate") and `region.rs:44` ("which is the requirement the gate is really
checking"). So the public contract as written *is* caller-checkable — but it lets a caller with no gate
publish unsafely and soundly, which is the loophole `§3.4`'s owner forgery walks through. The second
clause is the weak one for a different reason: "a mapping it actually owns" has no runtime check and
`owner` is a public field (`§2.3`). The fix is not to make `publish` private (borrower-side
republish needs it); it is to make the *evidence* a parameter — `publish(region: &Region, active: bool,
proof: &Owner<'_>)` — so the caller must hold a gate token to call it, which is what the module's own
prose asks for and what `Exclusive`/`Owner` exist to mean.

### 6.2 The three `#[allow(clippy::not_unsafe_ptr_arg_deref)]` sites, and the rule they imply

Count *measured*: exactly three, `arena.rs:6107`, `:6168`, `:7141`, all on safe `pub fn`s taking a
`*const u8`/`*mut u8`. My per-site judgement is in `§3.3`: two are correct and load-bearing (the audit
queries must be callable on a wild pointer, and `region::lookup` is pure address arithmetic — I traced
that at `region.rs:386`, with the fail-closed membership arm at `region.rs:382`-`:385`), and the third
(`resize`) should keep its behaviour and lose its suppression by taking `Option<NonNull<u8>>`.

The rule I would write down for the crate, since the three sites imply one that is unstated:

> A **safe** function may take a raw pointer and *address-arithmetic* it — compute, compare, index —
> provided it never dereferences anything at that address. Such functions are the audit surface and they
> must stay safe, because their whole use is being called on a pointer whose validity is the question.
> A safe function that **dereferences** a caller-supplied raw pointer must either be `unsafe fn` or take
> `NonNull` and prove the dereference is bounded by a lookup that already validated the address.

Under that rule, `size_of_alloc`/`has_provenance`/`present`/`is_valid_block` are correctly safe (address
arithmetic only, and the one memory read they do is at a *derived, validated* address), and `resize` is
incorrectly safe-but-suppressed, because `copy_nonoverlapping` at `:7216` is a real dereference gated by
a validation the crate does not fully own (`§3.3`, `§3.4`). The rule also explains why the allows are
acceptable in the first place, which matters when the next reviewer sees three suppressions and wants
them gone.

### 6.3 Two smaller unsafe-API notes

**`remember_hint`'s signature is a C++ struct parameter in Rust clothing.** `arena.rs:356` takes
`hints: &mut HintTable` as an argument. Every other owner-path operation is a method on `ArenaState`,
which holds the table (`arena.rs:921`). As a public free function, its precondition set includes a case
nobody can satisfy meaningfully: "pass the hint table of the arena that owns `r`". Nothing checks that,
and nothing can. The comment at `:342`-`:344` explains the reason honestly (upstream's call site is
inside a body that already holds the state), so the fix is a signature, not a doc: make it a method on
`ArenaState` (`hints` comes from `self`), and the cross-arena misuse becomes unrepresentable. This is
also one of the 34 items `§2.2` says to hide, so if the hiding lands the exposure goes away either way.

**`window_of`/`direct_of` (`arena.rs:6275` and `arena.rs:6308`) are the right shape and I would copy it.** They are
free functions, they take `*const Region` and return `*const Window`, and their contracts say: you may
call this on whatever `lookup` handed you, and if you got it from `lookup` it is valid. That is what a
typed accessor over a C-style embedded-header layout should look like in Rust, and it keeps `Region`
opaque, which is why `region.rs:71`'s `pub owner` field should be private (B-1's cousin, `§2.3`) —
`Region` should be *only* its accessors, and it is one field away from being exactly that.

---

## 7. D1-D4: positions, evidence, and the argument against each

The four decisions are stated at `../API-SPEC-sam.md:188`-`:212` ("These correspond to the open rows in
`../API-REQUIREMENTS-sam.md`. They are decisions, not tasks; an agent should not pick them."). I was asked
to take positions as the Rust expert, so I give them, but each is labelled as a **recommendation for the
human decision-maker, not a pick**, and each carries the strongest counter-case I could build. The
requirements table `../API-REQUIREMENTS-sam.md:67` (row API-C01) is the sharpest of the governing
statements: "the threading model is a compile-time promise … **NOT EXPRESSED** … Must, and prerequisite
to U11", and `../API-SPEC-sam.md:214`-`:231` lists nine Rust-specific guarantees C01-C09, of which C01,
C07, C08, C09 are the ones my `§3`/`§4` findings speak to directly.

### 7.1 D1 — C ABI scope. Recommend: **(b) now, (a) behind a feature, (c) never as the only option**

*Verified upstream facts, read from `/home/fedora/milkv-titan-f45-vibe-jcode/fibmalloc-upstream-sam/src/`
just now (01:43 local).* The C ABI is **nine** weak interposed symbols in `malloc-c.hpp` (`:35` `malloc`,
`:41` `calloc`, `:47` `realloc`, `:76` `free`, `:86` `aligned_alloc`, `:92` `posix_memalign`, `:108`
`memalign`, `:114` `valloc`, `:120` `pvalloc`), one macro doing the attribute work
(`malloc-c.hpp:33`, `__attribute__((weak, used, retain))`, with the comment at `:31` stating the intent:
"weak definitions let all translation units share the same entry points"), five `extern "C"` forward
declarations in `malloc_forward.hpp:79`-`:84`, and one more in `tapi.hpp:306`-`:307`
(`__boot_abcmalloc`). So `../API-SPEC-sam.md:193` ("The C++ ships one (9 weak symbols)") is accurate — that
opening clause is verbatim on line 193 — and I
want to record that my earlier note of "33 entry points in `tapi.tpp`" was wrong in both count and
filename — there is no `.tpp` in that tree, and I had not opened `malloc-c.hpp` when I wrote it. Correct
figure: **10 `extern "C"` definitions in the vendored source**, of which 9 are libc interposition and 1
is a boot hook.

My position, in the order it should be built:

1. **(b) first — `impl GlobalAlloc` only, in a new `fibmalloc` crate at M6, `std`-gated.** This is the
   one promise that has no `unsafe` obligation beyond "the arena machinery is correct", and it is the one
   the existing test surface can actually validate (the UC tests already exercise `allocate`/`push`/`pop`
   semantics, which are exactly `GlobalAlloc`'s three operations). It is also the promise C04/C05 speak
   to: allocation failure as a value, and never allocating through itself.
2. **(a) behind `#[cfg(feature = "c-abi")]`, same crate, second.** The nine symbols are trivially thin:
   every one is a 1-3 line wrapper around `abc::alloc`/`abc::free`/`abc::aligned_balloc`, and the
   reference implementation of the hard one (`realloc`, `malloc-c.hpp:47`-`:72`) is 25 lines of
   size-query-and-copy logic the Rust port must reproduce, *including* the
   `__aligned_base_of` displacement arithmetic at `:59`-`:62` which unwraps an aligned grant's prefix.
   That dependency is why I put (a) *after* (b): the C `realloc` needs the aligned-grant representation
   that does not exist yet (D-7), and `GlobalAlloc::realloc` needs it just as much. Doing C first would
   freeze the missing piece in the wrong shape.
3. **(c) — safe API only, downstream does FFI — reject.** *Measured reason:* a downstream crate cannot
   write `extern "C" fn malloc` against this core correctly, because the core does not yet expose the two
   things the ABI needs: the aligned-grant representation, and an arena-resolution primitive
   ("give me the arena that owns this address, or its inbox"), which today is a private function
   (`arena.rs:6074` `const_owner`). FFI-by-downstream would just move the missing API from a place where
   I can review it to a place where I cannot.

*The strongest argument against my position, and it is a good one:* **(a) first, because interposition is
the product.** `../API-SPEC-sam.md:193`-`:194` says replacing `libc` is the C++'s "whole commercial purpose", and the
upstream comment at `malloc-c.hpp:75`-`:77` states a hard constraint my ordering ignores: "WARNING:
interpose the aligned functions together with free / libraries can pass any of these results straight to
free". Ship `GlobalAlloc` alone and you get a Rust allocator that cannot be dropped into a process with C
dependencies — which is the entire reason this codebase exists — and every benchmark in `benchmarks/` (a
workspace member that is an empty directory today, `§1`) becomes unrunnable. A second argument: the
weak-symbol design is *cheap* in Rust (`#[no_mangle] pub unsafe extern "C" fn` plus a linker script for
weakness, or a `libc`-override crate) and deferring it means the alignment work gets designed for Rust's
`Layout` (which cannot express `valloc`'s page-rounding-plus-`size-not-a-multiple` case cleanly) instead
of for the C set that must actually be served. My answer: the risk of designing alignment around
`Layout` is exactly why (b) should be a thin wrapper over a core-level `alloc_aligned(layout)` rather
than a `GlobalAlloc` impl that invents its own prefix encoding. Do (b) and (a) in that order, but design
the core's aligned path against `malloc-c.hpp:47`-`:72`'s semantics, not against `Layout` alone, and
pin the ABI with a C test harness before M6 review. If the human reading this weights "commercial
purpose" as I think they should, then (a) may go first — the prerequisite is D-7 either way.

### 7.2 D2 — Thread identity: TLS vs caller-supplied handle. Recommend: **TLS for the allocator layer, handle for the core, and thread-identity inside `Gate` regardless**

*Verified upstream facts.* The C++ does both and the combination is the answer:
`tapi.hpp:48` `inline thread_local __arena *__tls_arena = nullptr;` plus an arena pool
(`tapi.hpp:37`-`:39`, `__arena_pool_storage[__max_arenas * sizeof(__arena)]`, with `__max_arenas` from
`config_fib.hpp:78` and a `static_assert(__max_arenas >= 1)` at `:79`), a TLS destructor helper
(`tapi.hpp:130`, `__arena_slot_releaser __arena_releaser_tls{}`), and a boot hook that tolerates a null
arena (`tapi.hpp:307`-`:310`: `if ( auto *a = __current_arena() ) (void)a->boot();`, with the comment at
`:305` "keep the boot hook for older startup files / other callers get an arena on first use"). So
upstream's resolution is: TLS for identity, pool for slots, lazy boot for ordering, and the caller never
passes a handle.

My position, three layers:

- **Level 1 (`fibmalloc` crate, the `GlobalAlloc` + C ABI): TLS, and it is not optional.** `free(ptr)`
  has no arena argument. The only honest options are (i) a thread-local arena, or (ii) a global
  arena-index radix lookup by address. Upstream picked (i) plus (ii) for the cross-thread case, and
  `../API-SPEC-sam.md:199`-`:201` correctly notes the cost in Rust: `thread_local!` needs either `std` or a
  hand-rolled TLS, "and interacts with the `no_std` rule". My answer to that tension: `fibmalloc-core`
  stays `no_std` and **holds no TLS**; the TLS lives in the Level-1 crate, which is `std`-gated
  (`§5.3`). That is exactly the C++ layering (`arena.hpp` vs `tapi.hpp`) and it keeps C05 intact.
- **Level 0 (`fibmalloc-core`): caller-supplied `Arena`, always. No ambient arena.** The core's value is
  being usable as an arena library by a kernel module or a real-time thread that cannot afford a TLS
  lookup. Every core entry point should keep taking `&mut Arena`. `../API-SPEC-sam.md:200`-`:201` frames
  this as an either/or ("which changes the port from a drop-in allocator into an arena library"); it is
  not an either/or, it is a *layer boundary*, and the C++ already proves the two can coexist.
- **Inside `Gate`: a thread id, independent of both choices.** This is not a substitute for D2, it is a
  prerequisite for whatever D2 picks. `§3.1` case 3 (three threads, one gate, three outer tokens) and
  `§4.4` (self-deadlock, `exit=137`) are both "the gate cannot tell who is talking", and both survive
  whichever of TLS/handle wins. If D2 lands without the tid check, a TLS-resolved arena is still a
  borrowable `&mut Arena` that any thread holding the reference can drive.

*The strongest argument against:* **thread identity in a userspace allocator gate is a lie waiting to
happen, and TLS makes it worse.** A `tid`-keyed check assumes thread ids are unique-for-lifetime, which
Linux does not guarantee — ids are recycled from a 32-bit counter, so a stale `owner_tid` from a dead
thread can collide with a new one, and then `§3.1`'s corruption returns via a path that *looks*
guarded. And TLS has its own failure mode, documented by upstream itself: the existence of
`__arena_releaser_tls` (`tapi.hpp:130`) and a boot hook "for older startup files" (`:305`) is an
admission that TLS destructor ordering and static-init ordering are part of this problem, and a Rust
`thread_local!` with a destructor runs at a point where the allocator may already be dead — which is
exactly the case `arena.rs:974`-`:976`, citing `mpsc.rs:196`, flags as the const-init blocker for a `thread_local!` arena ("a
const constructor is what lets a thread free its own arena without first running allocator code"), and
`ArenaState::new` is not `const` because `array::from_fn` cannot run in const context. That is a
measured, cited obstacle, not my speculation. My partial concession: prefer a `ThreadGuard`-style RAII
identity *plus* the tid check, and make the TLS cell hold a plain `NonNull<Arena>` with no destructor,
with teardown as an explicit call (`fibmalloc_thread_release()`), which is what upstream's
`__arena_releaser` is doing in spirit and avoids the destructor-ordering trap entirely.

### 7.3 D3 — Profile defaults. Recommend: **keep the shipped profile as-is; make `run-batch` the default for the Level-1 crate; and refuse to ship either doctor profile without a test that turns it on**

*Measured facts, and I want to be careful because two of the "defaults" in the open question are not the
port's choice, they are the upstream riscv64 profile's.* Verified at HEAD, `fibmalloc-core/src/config.rs`:
`MULTITHREAD_SAFE: bool = true` (`:155`) with the compile-time assert at `:420`
("arena hands out per-thread state; threading cannot be off"); `LAUNDER: bool = false` (`:269`) with a
hard `const _: () = assert!(!LAUNDER, "laundering is off in the shipped riscv64 profile")` at `:459`;
`REDZONE: bool = false` (`:140`) with `REDZONE_SIZE: usize = 16` (`:106`); `ZERO_ON_FREE: bool = false`
(`:281`); `HOT_ENABLED: bool = !DOCTOR` (`:352`). So laundering is *asserted off*, not defaulted off — a
crate that wanted `LAUNDER` would not build, and that is a decision already made and defended by a
line of code.

The `run-batch` feature is different, and the numbers make the argument for me. From the layout probe,
default vs `--features fibmalloc-core/run-batch`, two runs 01:38:57 and 01:39:34 local, same tree:

| Quantity | default | `run-batch` | delta |
|---|---|---|---|
| `Magazine` (= `StackMagazine`, `runs.rs:649`) | 1160 B | 24 B (= `BatchMagazine`, `runs.rs:652`) | −1136 B × 27 classes |
| `Arena` | **43008 B** | **14592 B** | −28416 B (−66%) |
| `ArenaState` | 42944 B | 14528 B | −28416 B |
| `offset_of!(Arena, gate)` | 42944 | 14528 | follows the state size |

Send/Sync is unchanged across both profiles (*measured*: `Arena !Send !Sync`,
`ArenaState !Send !Sync`, `Gate Send + Sync`, `MpscFreeQueue<64> !Send + Sync`, in both runs), which
matters for API-C01's demand for a per-profile table (the C01 row at `../API-REQUIREMENTS-sam.md:67`): **there is one
table, not two.** That is a publishable fact I would put in the crate docs, because the requirement asks
for "the `Send`/`Sync` verdict per public type, per profile" and the honest answer is "the profiles differ
in size, not in sharing".

So: for a per-thread allocator sitting in a `thread_local`, 43 kB of thread-local state per thread is the
main cost of the whole product, and the batch profile cuts it by two thirds. My recommendation is that
**`run-batch` should be the default of the Level-1 crate** (`fibmalloc`), not of the core, and that the
core's `default = []` stays empty so a `no_std` embedder keeps the stack-magazine semantics it may depend
on. But note what `§4.1` also measured: the batch magazine is 24 bytes, i.e. it holds *few* slots and
delegates bulk to the run's own free list, so the choice is a latency/footprint trade and I have not
benchmarked it. **I would not make run-batch the default until the `benchmarks` crate exists** and the
two profiles are compared on the board.

On the doctor profiles: `LAUNDER`/`REDZONE` are the C++'s debug tier and they are *already* descoped by
assertion. The API consequence the port has not yet written down is the one in `§2.2`: `pop`'s
`claimed: usize` argument exists *for* those profiles and is inert without them (`arena.rs:5265`, `let
_scrub = ...`, one occurrence, unused). If the profiles are descoped permanently, `claimed` should go; if
they might return, the parameters need a doc line saying "advisory on the shipped profile". Silence here
is what produces a future reviewer asking why a public API has a dead argument.

*The strongest argument against:* **feature-dependent defaults are the wrong knob for a memory allocator,
and the 43 kB number is a reason to fix the layout, not to switch profiles.** A caller who builds the
Level-1 crate with `run-batch` off and links a third-party `.rlib` built with it on gets two different
arena shapes in one process, which is a silent ODR-style hazard; Rust avoids it only if the feature is
not part of a public type's layout. But `Arena`'s layout *is* the difference (43008 vs 14592) and
`Arena` is public, so any crate that names the type in its own ABI is now feature-coupled. That is a
real objection to my recommendation and the only clean answer is: make the magazine profile a
**const-generic parameter** (`Arena<const SHAPE: MagazineProfile>`) or a compile-time crate-level
config value (as upstream does with `MICRON_ABC_*` defines), so the layout is visible in the type and
mismatch is a *type error* rather than an ABI collision. My fallback position, which I think is actually
better: keep one default profile for Level 1 (whatever benchmarks say), and if `run-batch` stays a
cargo feature, document that it must be selected by the *root* crate and add a debug-time check that an
arena's `size_of` matches what the linked core expects.

### 7.4 D4 — Descopes. Recommend: **descope `mark_at`/`unmark_at` and `freeze_sheet`; do *not* descope `launder` or the batch family; add one descope the list is missing**

`../API-SPEC-sam.md:208`-`:212` names four candidates "with a real cost: `launder`/temporal allocation and
the `harden` redzone layer …, `mark_at`/`unmark_at` side metadata, the batch `balloc`/`fetch`/`retire`
family, and `freeze_sheet` read-only windows", and the last sentence is the important one: "silently not
deciding is what produced the current U10 `unreachable!()` arm."

My reading, item by item, with the code evidence:

- **`launder`/temporal: keep, and it is closer to landed than the framing suggests.** The machinery is
  already ported and tested: `Chunk::EMPTY`'s temporal memo, `forget_temporal` (`arena.rs:4918`, with the
  best `# Safety` note in the crate), `temporal_key` (the 143-entry `LAST_TEMPORAL_LEN` array pinned by
  const assert at `arena.rs:7300`-`:7313`), and `arena.rs:4913`'s own comment naming the missing piece as
  "the grant path that sets `temporal` (launder, :1082)". So this is one unwired call site, not a
  subsystem. Descoping it would delete a tested 143-slot design for no gain. **Keep.**
- **harden / `REDZONE`: descope for now, formally.** `config.rs:140` fixes `REDZONE = false` with
  `REDZONE_SIZE = 16` (`:106`) already reserved, and `LAUNDER`'s hard assert (`:459`) means the tier
  cannot even be enabled. The honest decision is "not in this port's shipped profile; the field width and
  the offsets stay reserved so it can come back", which is one paragraph in a decisions doc and costs
  nothing. **Descope with a recorded re-enable path.**
- **`mark_at`/`unmark_at`: descope.** These are side-metadata APIs for external tools; the Rust port has a
  better answer (§5.2's proposed Borrower queries plus the landed `has_provenance`, `arena.rs:6169`), and every side
  metadata API you *do* expose becomes a promise to keep the metadata layout stable. Nothing in the
  workspace's test suite (454 green at `4a3306c`, `§8.2`) needs it. **Descope, and note the substitute.**
- **`balloc`/`fetch`/`retire`: do not descope — this is the batch profile from D3, and it is already half
  in.** *Measured:* `BatchMagazine` exists (`runs.rs:627`, 24 bytes) and `run-batch` selects it
  (`runs.rs:652`), so the port has committed layout-wise. If the batch family is descoped, the feature
  flag should be renamed or removed rather than left to imply an API that will not arrive. That is the
  "silently not deciding" failure mode in its purest form: a *cargo feature* that promises an unscoped
  API family. **Keep, or delete the feature. Not both.**
- **`freeze_sheet` read-only windows: descope, with a caveat that needs deciding now.** It is the C++'s
  borrowed-shard mechanism (`fib_gate.hpp:13`-`:15` is exactly about `freeze_sheet` and `relinquish`
  borrowing a shard, and `gate.rs:3`-`:7` restates that citation in its module header). The gate's Exclusive half is ported and tested
  (`gate.rs:224`, 11 gate tests pass), but the freeze path itself is not, and *measured* the exclusive
  path has a live hazard (`§4.4`, self-deadlock `exit=137`). Descoping `freeze_sheet` while keeping
  `Exclusive` means the port has a lock nobody uses — so my recommendation is to descope `freeze_sheet`
  **and** keep `Exclusive` but move it behind `Borrower::try_lock_for_maintenance` (`§5.2`), which makes
  the dead-but-tested code an internal primitive instead of a public half-promise.
- **The descope the list is missing, and I would add it as D5: the aligned-grant path.** There is no
  `__aligned_prefix` equivalent and no alignment parameter in the core (`§2.1`, D-7), yet five of the nine
  C ABI symbols are the aligned family (`malloc-c.hpp:86`, `:92`, `:108`, `:114`, `:120`) and
  `malloc-c.hpp:59`-`:62` makes C `realloc` depend on decoding an aligned prefix. "Do we do alignment?" is
  the largest unlisted scope question in the port, because the answer decides whether D1 can be (a) at
  all. I would add it to the decision table rather than let it emerge at M6.

*The strongest argument against this whole section:* **every one of these descopes is a fidelity break in a
project whose stated goal is a faithful port, and the port's own test style shows the cost.** This crate
pins `size_of::<[Chunk; 143]>() == 2288` with a comment that the figure came from a C++ probe
(`arena.rs:7313`, "probes-sam/chunk-layout-sam.cpp") and refuses to write `16 * 143` because a literal
catches more. Teams that build to that standard are the ones that *can* port `mark_at` faithfully, and a
recommendation to descope is a recommendation to stop measuring. Once you descoped `balloc`/`fetch`/
`retire` you have a different allocator with the same layout notes, and the const asserts become
archaeology rather than evidence. My answer: the descopes I recommend are exactly the ones where the
port already has an equivalent or an assert proving the absence is deliberate (`REDZONE`,
`mark_at`/`has_provenance`, `freeze_sheet`/`Exclusive`), and the two I refuse (`launder`, batch) are the
two where code and layout already commit. That is a fidelity-preserving line, not a convenience line.

---

## 8. Defect list, ranked, with repros; and the exact test status

### 8.1 Defects

Ranked by (probability a real caller hits it) × (severity if they do). "Blocking" here means I would not
publish the API as it stands; it does not mean the code is wrong.

| ID | Defect | Evidence | Severity | Fix size |
|---|---|---|---|---|
| **D-1** | `Gate::acquire` grants an *outer* owner token to any thread, and to several at once | `gate.rs:215`, `gate.rs:338`-`:341`; probe 01:20:35: `case3 three concurrent acquires, outer count=3` | High. Breaks the one-owner premise of ~30 methods | ~30 lines (tid in gate) + 2 lines (`!Send` marker) |
| **D-2** | Moving an `Arena` orphans every live grant; silently, in safe code | probe 01:22:08: `present AFTER move = false`, `size_of_alloc AFTER move = 0`, `pop AFTER move = false`; docs at `arena.rs:6352`-`:6353` claim the opposite | High. Permanent leak, no diagnostic | 6 lines + doc rewrite |
| **D-3** | `ArenaState` is `pub` with 35 `pub fn` (of which 34 are reached through `Arena::state`) and 38 `pub` fields, while the gate lives on `Arena` | `arena.rs:729` (struct), `arena.rs:6378` (`pub state`); `§1` counts | High. It is what makes D-1 and D-4 exploitable | mechanical, but touches 3 test files |
| **D-4** | `region::Owner` is a public alias for `NonNull<c_void>` and `Region::owner` is a public field, so the identity check in `release`/`size_of_alloc` is forgeable | `region.rs:60`, `region.rs:71`; consumed at `arena.rs:5196`, `arena.rs:6119` | Medium-high. Same root cause as D-1 | small; needs D-3 first |
| **D-5** | `pop` returns `true` for a pointer it never granted and for null | `arena.rs:6963`-`:6965`; upstream agrees (`arena.hpp:1095`) | Medium. Faithful, but wrong for a Rust Level-1 API | enum in `§5.2` |
| **D-6** | `Owner`/`Exclusive` are `Send + Sync`, so a gate token can be moved to another thread and dropped there | probe 01:38:57: `Owner<'static> 16 a8 Send=true Sync=true` | Medium | 2 lines |
| **D-7** | No aligned-grant path anywhere in the core; five of the nine C ABI entry points need it | *Measured:* zero `aligned_prefix`/`native_block_align` in `src/`; upstream `malloc-c.hpp:59`-`:62`, `:86`, `:92`, `:108`, `:114`, `:120` | Medium. Blocks D1 option (a) | real work, not a patch |
| **D-8** | `offset_of!(Arena, state) == 0` is load-bearing for identity and is asserted nowhere | `arena.rs:5118`, `:6060`-`:6061`, `:6070`-`:6071` all say "measured"; probe confirms 0; `grep` finds no const assert | Medium. Silent breakage toward "refuse everything" | 1 line |
| **D-9** | `region::publish`'s public `# Safety` only requires liveness and mapping ownership — both checkable — but the *gate* requirement the module prose states (`region.rs:27`, `:44`) is absent from the contract, and `owner` is publicly writable, so the identity the entry is keyed on is forgeable | `region.rs:306`-`:307`; `region.rs:71`; `arena.rs:6061` (private `fn`) | Medium. Unenforced precondition on a public `unsafe fn` | take `&Owner` as a param |
| **D-10** | `va::base()` returning null makes `publish` compute offsets against zero | `region.rs:313` (`let base = va::base() as usize;`), no null check | Medium. Debug-only guard elsewhere | 2 lines + doc |
| **D-11** | `pop`/`ts_pop`'s `claimed: usize` is inert on the shipped profile | `arena.rs:5265` (`let _scrub = …`), single occurrence in the file | Low-medium. API teaches a distinction the code ignores | doc line, or drop the arg |
| **D-12** | `try_acquire_exclusive` on the owner thread livelocks | probe 01:20:35, `case4 exit=137` | Low today (no caller), high for U9/U11 | same fix as D-1 |
| **D-13** | `size_of_alloc` returns 0 for "not mine" and "mine, empty" | `arena.rs:6088`-`:6091` documents it as upstream's contract | Low | `Option<usize>` in `§5.2` |
| **D-14** | `resize` is safe but dereferences its raw argument; clippy suppressed | `arena.rs:7141`-`:7142`, `:7216` | Low as written (measured behaviour is fail-safe: `old == 0` refuses at `:7157`-`:7158`, `n == 0` frees-and-nulls at `:7163`-`:7165`, eleven tests from `:10360` pin it); Medium if the identity check weakens | signature change per `§3.3` |
| **D-15** | Stale doc claims: "structurally impossible" move (`arena.rs:6353`), the `inventory`-pointer rationale (`arena.rs:752`-`:754`, contradicted by `tree.rs:11`-`:18`), and `runs.rs:604`-`:607` declining `Sync` while `arena.rs:6072`-`:6073` promises a foreign-thread read | *Measured* by reading + the `E0277` probe | Low, but these are the sentences a future maintainer will trust | doc pass |
| **D-16** | `run-batch` changes public type layouts by 66%, so downstream crates become feature-coupled | probe 01:38:57: `Arena 14592` vs `43008` (`§4.1`/`§4.5`) | Low, and fixable by const-generic shape (`§7.3`) | design note |
| **D-17** | `mpsc_test::drain_snapshot_completes_over_gaps` fails ~7-12% of runs on this riscv64 board, so the green-suite signal is not reproducible | *Measured*: 3 of 40 isolated runs of the `4a3306c` binary (`$JCODE_SCRATCH_DIR/mpsc-flake-sam.log`, 03:25:50-03:25:54, iterations 3-5, 0.81-0.82 s each) + 2 of 5 full-suite attempts (03:02:09, 03:10:07, green at 03:11:53-55); all at `mpsc_test.rs:286`, never at the count check `:290`; root cause is the rounds cap vs `SPIN_BUDGET` interaction (`§8.2`) | Medium *for the gates*, zero for shipped code (it is a test, not the queue) | test-lane fix: progress-based bound or larger round cap |

The good-faith counterweight, because a list this long misprices the tree: **D-3 through D-16 (and D-17,
which is in the tests, not the crate) are
visibility and signature problems in code whose logic I could not break.** Every probe I ran against the
allocation paths returned correct values (`boot ok = true`, a 1024-byte grant at a page-aligned address,
`present BEFORE move = true`, usage queries side-effect-free per `uc_slice_test.rs` case 6). The port's
`# Safety` documentation, its const-assert discipline (`arena.rs:7249` onward, and its self-critique at
`:7310`-`:7312` about an assertion that "could not fail, so it was not a check"), and its measured
deviation notes are above the standard of most hand-written Rust allocator code I have read. The defects
above are what happens when a faithful C++ transcription is made `pub` before anyone asked "who is
allowed to call this?" — which is precisely the question the C01-C09 table at `../API-SPEC-sam.md:214`-`:231` was
written to force.

### 8.2 Test status, verbatim, with timestamps

Five green runs today plus the two red states above, all through
`mitts test --release` (the `-p fibmalloc-core --all-targets` form for the 01:xx runs, which is what
covers the five `tests/` binaries; the workspace form for the 03:xx runs, which on this checkout resolves
to the same six binaries because the workspace has exactly one member (`rs-fibmalloc/Cargo.toml:3`), with
`CARGO_TARGET_DIR=/mnt/rust-ramdisk/target-fibmalloc-sam` and
`MITTS_CACHE_DIR=/mnt/rust-ramdisk/mitts-cache-fibmalloc-sam`. Logs at
`$JCODE_SCRATCH_DIR/alltests-final.log`, `alltests-final2.log`, `alltests-final3.log`,
`alltests-final4.log`, `alltests-head5.log`, `alltests-head6.log` and `alltests-head8.log`. The
current-HEAD figure is from **`alltests-head8.log` (03:11:53-55, three identical RC=0 runs)**; the 442
from `alltests-final4.log` stays as the number for the pre-`20c606f` tree, and was the headline until
the resize matrix and uc slice committed.

**Run at 01:30:07 local — FAILED.** 8 binaries. The committed set green, the untracked `uc01_sizes_test`
red (from `alltests-final2.log`):

```text
test result: ok. 396 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.41s   # unit_test (arena+runs+region+mpsc+sync+gate+config in-tree)
test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.06s    # gate_test
test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s    # mpsc_test
test result: ok. 3 passed; 0 failed; ... # tmp_probe2_sam
test result: ok. 3 passed; 0 failed; ... # tmp_probe3_sam
running 5 tests
test each_edge_n_minus_one_n_and_n_plus_one_are_distinct_and_monotone ... FAILED
test every_ladder_size_is_granted_aligned_disjoint_and_writable ... FAILED
test page_and_direct_grants_keep_their_extent_and_their_contents ... ok
test the_entire_precise_tier_is_granted_and_writable_end_to_end ... FAILED
test zero_and_the_overflow_request_are_refused_without_side_effects ... FAILED
...
thread 'each_edge_n_minus_one_n_and_n_plus_one_are_distinct_and_monotone' (134887) panicked at fibmalloc-core/tests/uc01_sizes_test.rs:243:13:
UC-01: 513 got capacity 576 with slack 63
thread 'every_ladder_size_is_granted_aligned_disjoint_and_writable' (134888) panicked at fibmalloc-core/tests/uc01_sizes_test.rs:144:9:
UC-01: request 544 got capacity 576 with slack 32, over the measured bound of 31
thread 'the_entire_precise_tier_is_granted_and_writable_end_to_end' (134890) panicked at fibmalloc-core/tests/uc01_sizes_test.rs:203:9:
UC-01: 513 got capacity 576 with slack 63
thread 'zero_and_the_overflow_request_are_refused_without_side_effects' (134891) panicked at fibmalloc-core/tests/uc01_sizes_test.rs:278:5:
UC-01: and it cannot be freed, because it was never granted
test result: FAILED. 1 passed; 4 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
RC=101  (mitts: "release profile failed in 2.21s (Test harness failed: ... uc01_sizes_test)")
```

Attribution, and it matters who owns what here: **all four failures are in `fibmalloc-core/tests/uc01_sizes_test.rs`,
which is untracked and belongs to the test lane, not to me** (`git status --short fibmalloc-core/` at
01:39: ` M src/arena.rs`, `?? tests/uc01_sizes_test.rs`, `?? tests/uc02_realloc_test.rs`,<!-- citation-check:ignore -->
`?? tests/uc_slice_test.rs`;<!-- citation-check:ignore --> no file in the library at HEAD is red). Three failures are the test's own
slack bound being wrong: `runs::classes_by_size` (`runs.rs:110`-`:141`) maps 513 → 576, which is the
Fibonacci ladder's own capacity table, and the test asserted a bound of 31. The fourth failure
(`:278`) is the test asserting `!a.pop(zero.ptr, 0)` against `arena.rs:6963`-`:6965`, which is a correct
port of `arena.hpp:1095`; that one is a **test** bug against faithful code, and it is D-5's evidence.

**Run at 01:36:08 local — all green, after the test lane fixed its own files** (`alltests-final3.log`,
timestamp line `2026-12-21T01:36:08-05:00`, RC=0, footer `All tests passed (8 test binaries executed)`):

```text
test result: ok. 396 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.40s    # unit_test
test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.06s     # gate_test
test result: ok. 11 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s     # mpsc_test
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s      # tmp_probe2_sam
test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s      # tmp_probe3_sam
test result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.05s      # uc01_sizes_test (5 -> 6 tests)
test result: ok. 9 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.05s      # uc02_realloc_test
test result: ok. 8 passed; 0 failed; 1 ignored; 0 measured; 0 filtered out; finished in 0.01s      # uc_slice_test
└─ ✨ release profile completed in 2.89s (All tests passed (8 test binaries executed))
RC=0
```

Totals for *that* run: **447 passing, 1 ignored, 0 failing across 8 binaries** (396+11+11+3+3+6+9+8). Of
those, the two `tmp_probe*_sam` targets contribute 6 that are not the crate's business, leaving **441** as
the crate-relevant figure — which is the number my headline carried until I re-ran. The ignored one is
`uc09_arena_teardown_returns_its_memory` (`uc_slice_test.rs:343`, `#[ignore = "blocked on U11
(freeze/reset_page) and U12 (remote drain); see uc09_gap_arena_has_no_destructor"]`, with the earlier
draft's note that "no Drop for Arena exists yet" now carried by the sentinel test at `:363`), and I agree
with the ignore: writing that test against `#[doc(hidden)]` drain hooks would make it pass for the wrong
reason.

**Run at 01:53:54 local — the crate number for that tree: 442 passed, 1 ignored, 0 failing.**
(`alltests-final4.log`, timestamp line `2026-12-21T01:53:54-05:00`, RC=0, footer `All tests passed
(6 test binaries executed)`.) The scratch `tmp_probe2_sam` / `tmp_probe3_sam` targets are gone, so the six
binaries are the crate's real set, and the two tests that replaced the scratch six went into
`uc01_sizes_test` and `uc_slice_test`'s successor counts:

```text
ok. 396 passed; 0 failed; 0 ignored    # fibmalloc-core-fibmalloc_core_unit_test
ok.  11 passed; 0 failed; 0 ignored    # gate_test
ok.  11 passed; 0 failed; 0 ignored    # mpsc_test
ok.   6 passed; 0 failed; 0 ignored    # uc01_sizes_test
ok.   9 passed; 0 failed; 0 ignored    # uc02_realloc_test
ok.   9 passed; 0 failed; 1 ignored    # uc_slice_test
```

396+11+11+6+9+9 = **442**, one ignored — the crate figure for that tree, and the reason the headline said
442 and not 441 before `20c606f` landed. The ignored one is the same
`uc09_arena_teardown_returns_its_memory`, and note `uc_slice_test` passed 8 there and 9 here — the file
changed under me between the two runs (`git status` at 07:38 shows it untracked, `??
fibmalloc-core/tests/uc_slice_test.rs`, with `arena_test.rs` now the only modified test file, ` M
fibmalloc-core/src/arena_test.rs`). That drift is why I re-ran before quoting a total.

**Runs at HEAD `20c606f` / `4a3306c` — 454, with one reproducible-sometimes failure that I traced.** The
test lane has since committed everything that was untracked at 01:53 (`20c606f` added the eleven resize
cases to `arena_test.rs`, 4a3306c added `uc_slice_test.rs`), so the crate-relevant set grew:
the unit binary is 407 (396 + the 11 resize cases), `uc01_sizes_test` is 7, `uc_slice_test` is 9+1 ignored.
My first full run at `20c606f` (03:02:09 local, `alltests-head5.log`, RC=101) and my first run at
`4a3306c` (started 03:10:06, finished 03:10:07, `alltests-head6.log`, RC=101) each aborted on
`mpsc_test::drain_snapshot_completes_over_gaps` — so the coordinator's 454/0 at `20c606f` is not
reproducible on every run on this board, and I did not adopt it until I understood the difference.
Three back-to-back runs at 03:11:53/54/55 (`alltests-head8.log`, RC=0 each) then came in identically:
**454 passed, 1 ignored, 0 failing across the six crate binaries** — which matches the coordinator's
figure and is now the current-HEAD number. Verbatim from iteration 1 of that log, per binary:

```text
ok. 407 passed; 0 failed; 0 ignored    # fibmalloc_core_unit_test (396 + the 11 resize cases)
ok.  11 passed; 0 failed; 0 ignored    # gate_test
ok.  11 passed; 0 failed; 0 ignored    # mpsc_test
ok.   7 passed; 0 failed; 0 ignored    # uc01_sizes_test
ok.  10 passed; 0 failed; 0 ignored    # uc02_realloc_test
ok.   9 passed; 0 failed; 1 ignored    # uc_slice_test
```

407+11+11+7+10+9 = 454. The same log prints one further result line per run, `0 passed; 0 failed;
0 ignored`, with no `Running` line above it — that is mitts' doc-test stub reporting nothing, not a
seventh binary, and it is why "across six binaries" is the right phrasing. The reconciliation of the two
RC=101 runs is a measured race, not a disagreement:

- *Measured*, the `mpsc_test` binary (built at `4a3306c`, then run 40 times at tree HEAD `ff8b7a8` — the
  three RTM docs commits between them touch only `docs-sam/` and `scripts/`, so the binary is the one the
  suite ran) single-threaded (`--test-threads=1`, so nothing else in the process competes by construction):
  **3 failures, iterations 3-5 of `$JCODE_SCRATCH_DIR/mpsc-flake-sam.log` (03:25:50-03:25:54)**, all
  `drain_snapshot never made progress` at `mpsc_test.rs:286`; each failed run took 0.81-0.82 s
  against 0.00-0.05 s for the passes. Under a full-suite run (parallel binaries, 7 cores) the window is
  wider: the two first-attempt suite runs failed (03:02:09 and 03:10:07), the three re-runs did not
  (03:11:53-55). Counting every suite attempt and every isolated run: 5 failures in 43 recorded runs
  (~12%), 3 of 40 bin-only (~7.5%). Timing, not logic: every failure was the same assert, and no run ever
  mismatched the drained-total assert at `mpsc_test.rs:290`.
- The mechanism, from reading `mpsc.rs:393`-`:419`: `drain_snapshot` snapshots `tail` once at `:395`
  (`let end = self.tail.0.load(Ordering::Acquire)`), and the test's loop cap is on *rounds*
  (`rounds < 2_000_000`, `mpsc_test.rs:286`), not on the per-slot spin budget. A slot reserved inside the
  snapshot but slow to publish burns one round per spin against its own 2^26 budget (`mpsc.rs:423`), so a
  producer descheduled under the load of six concurrently-running test binaries on seven cores
  (*measured*, `nproc` = 7, riscv64) exhausts the round cap before the publication lands. The code's
  `SPIN_BUDGET` comment (`mpsc.rs:421`-`:422`) says the bound exists "so an implementation bug reports
  rather than hangs" — on this board it reports under scheduler pressure even when no bug exists.
- The same shape exists in `push never found room` (`mpsc_test.rs:276`), whose 100_000_000-attempt cap
  fired in the 03:10:06 run's producer thread *after* the consumer had already failed — a consequence of
  the same stall, not an independent defect.

This is filed as **D-17** below. It is a test-robustness defect, not a `mpsc.rs` soundness defect — I
found no evidence the queue itself lost or duplicated a slot; the count check at `mpsc_test.rs:290`
(`assert_eq!(total, PRODUCERS * PER_PRODUCER)`) never failed in any run. But it means the honest headline is
"454 on clean runs, ~7% of isolated runs fail one timing test on riscv64", and any gate that runs
the release battery on this hardware will see red roughly 1 run in 13 (bin-only), worse when suites
run concurrently. The fix belongs to the test lane: bound the drain loop by wall progress or raise the
round cap, and let the producers retry rather than assert (`mpsc_test.rs:281`'s comment — "The bounded
spin is documented as unreachable under the protocol, so giving up is a failure here rather than a soft
result") — that reasoning holds for the queue's contract and does not hold for a shared, loaded board.

Two notes on the passing suite from an API reviewer's seat. First, the two `tmp_probe*_sam.rs`<!-- citation-check:ignore --> files were
**untracked scratch test targets in `tests/`** (mtimes 01:25/01:27, and they were present in my 01:30
run and gone by 01:39 — `ls` at 01:39:06 shows only `gate_test.rs`, `mpsc_test.rs`, `uc01_sizes_test.rs`,
`uc02_realloc_test.rs`, `uc_slice_test.rs`), so "8 test binaries" is not a stable description of this
crate; whoever owns them should delete them before the commit — and by 01:53:54 they were gone, which is
the difference between the 8-binary run (447 raw, 441 crate-relevant) and the 6-binary 442 above. Second, and this is the one I would put in
front of the plan: **nothing in the suite — 442 then, 454 now — spawns a thread against an `Arena`.**
*Measured, and re-measured with `rg` at 4a3306c:*<!-- citation-check:ignore --> `rg -l "thread::spawn|thread::scope" fibmalloc-core/tests/ fibmalloc-core/src/*_test.rs`
returns exactly two files, `gate_test.rs` (eight `thread::spawn` hits — the
handoff across threads at the unit level) and `mpsc_test.rs` (two `thread::scope` sites, the multi-producer
queue); `arena_test.rs` has zero. So the suite has no coverage of the exact
surface D-1/D-2/D-3/D-4 are about, which is how a foreign-thread outer token survived in a tree with 442
(and now 454) green tests. I corrected an earlier draft here that said "only `gate_test.rs`": the mpsc threads are real
and they are the positive control — the pattern D-1 needs exists in the repo and just isn't pointed at the
arena. `../API-REQUIREMENTS-sam.md:67` already demands it ("Gate = static assertions for both profiles
+ a two-thread cross-arena free test. No `thread::spawn` exists in `arena_test.rs` today"). My probes in
`§3.1`/`§3.2` are the shape of those missing tests and can be lifted into `tests/api_contract_sam.rs`<!-- citation-check:ignore --> (that file does not exist yet) by
the test lane if it wants them.

---

## 9. If you only do five things

1. **`PhantomData<*const ()>` in `Owner` and `Exclusive`** (`gate.rs:312` and `gate.rs:389`) — two lines, zero
   bytes, and D-6 dies. This makes both tokens non-`Send`/non-`Sync`, which is a statement of intent a
   reader sees immediately, and it is the only fix here that cannot break anything: no code in the crate
   moves a token across threads today.
2. **`const _: () = assert!(offset_of!(Arena, state) == 0);`** plus an `impl Drop for Arena` that is
   empty and documented as "move is now a drop, so `Arena` is only ever used behind a `thread_local` or a
   `Box`" — kills D-8 and mostly kills D-2's silence. Do both *before* U11 writes the real destructor, so
   the doc-comment correction at `arena.rs:6352`-`:6353` is in the same commit as the change that makes it
   true.
3. **`pub(crate)` on `Arena::state` and on 27 of `ArenaState`'s 35 functions**, keeping the eight
   borrower-facing queries (`§2.2`; "const" there in the upstream sense — *measured*, only `bin` is a Rust
   `const fn` in that impl). Mechanical, unglamorous, and it removes most of the crate's public function surface, plus
   26 `dead_code` attributes that only exist because `pub` suppresses the lint
   that would otherwise flag them (`arena.rs:6531`-`:6533` says this out loud, which is why I trust the
   rest of the file).
4. **Thread identity in Gate, and `acquire` → `try_acquire() -> Option<Owner>`** (`gate.rs:215` is today's infallible acquire). This
   is D-1 and D-12 and it is the one that needs a decision rather than a diff, because it changes what a
   failed acquisition *means* for all seven owner-path methods. My recommendation is in `§3.1`'s fix list
   and `§7.2`.
5. **Publish `§4.3`'s table as the crate's threading contract**, with the `Borrower<'a>` split from
   `§5.2`, and check it against `../API-REQUIREMENTS-sam.md`'s C01 row. Today the crate's `!Sync` is an
   accident of a `NonNull<Window>` field, and the docs promise a foreign-thread read path that the type
   system forbids (`§4.2`). The C09 row of `../API-SPEC-sam.md:228` says it exactly: "`!Send` makes this
   unrepresentable, which is safety by absence, not a design". Agreed; `Borrower` is what turns the absence
   into a design.

**One-sentence bottom line.** The engine is trustworthy, the documentation is unusually honest about its
own tradeoffs, the unsafe boundary is well-formed and well-labelled (16 functions, 26 `# Safety` blocks —
the 10 extras sit on private helpers and the `unsafe impl`, per the count in `§6.1` —
one `unsafe impl`, three justified suppressions), and the API layer needs the owner-token discipline
promoted from prose to types before anything calls it from a second thread or through a `GlobalAlloc`.

*(End of review. Citations valid for `fibmalloc-core/src/` as snapshotted at
`$JCODE_SCRATCH_DIR/api-snap/MD5SUMS` — taken at 01:28:31 local against HEAD `82ff3c3` with `arena.rs`
dirty, re-verified byte-identical at 07:14:44Z against HEAD `d03f1c8`, and re-verified again at 03:11:32
local against `4a3306c` with exactly one expected change, arena_test.rs gaining the 369-line resize
matrix (commit 20c606f) — so the resize text at `arena.rs:7142` is unchanged from U10 (commit 4cdd788) through the last
docs-only commits (`ff8b7a8`/`9f6f9a8`/`38c66bd` at 03:29-03:31 local, which touch `docs-sam/` and
`scripts/` only, *measured* zero files under `fibmalloc-core/src/`, and the tree has since advanced to
`94e1fc2` (03:34:34) whose twelve changed files since `4a3306c` are likewise all `docs-sam/` or
`scripts/`, zero under `fibmalloc-core/`, *measured* at 03:35). Measured 2026-12-21 01:15-01:55
local / 06:15-06:55Z, with follow-ups to 02:35 local / 07:35Z and the `20c606f`/`4a3306c` test re-run,
D-17 measurement, and citation-gate pass at 03:02-03:29 local / 08:02-08:29Z. The `D-9`/`§6.2`
`publish`-contract correction and the resize-behaviour notes came from the coordinator's 07:24Z message
and were each re-verified against the tree before adoption; the coordinator's 454/0 test claim at
`20c606f` was adopted only after my own three clean runs reproduced 454 and I had measured, and can
re-produce, the one flaky case (`§8.2`, D-17).)*
