//! Row 12 (spec UC-16): the hand-authored round over the `fibmalloc-abi` C entry points - the drop-in promise.
//!
//! The promise under test is `API-SPEC-sam.md` way 2 ("Drop-in C symbols") and the artifact's own module docs
//! (`fibmalloc-abi/src/lib.rs:3-8`): a C program keeps calling `malloc` / `free` unchanged and is served by this
//! allocator. The only oracle that can judge that is the preloaded child in
//! `fibmalloc/tests/abi_interpose_sam.rs`, because the crate cannot have a test harness at all
//! (`fibmalloc-abi/Cargo.toml`, `test = false`: building its source as a test binary would define strong
//! `malloc`/`free` inside the process running the suite). So this round's `filters` are the child's, exactly as
//! rows 6 and 7 do it, and its runner names `--test abi_interpose_sam` with `lib = false`.
//!
//! # What this row is for, given that rows 6 and 7 already swept this file
//!
//! Fifteen edits are already booked to the ABI surface: eleven in `mutate_rounds_align.rs` (round `align-abi`,
//! over `allocate_aligned`, `aligned_alloc`, `posix_memalign`, `pvalloc`) and four in `mutate_rounds_usage.rs`
//! (round `usage-abi`, over `malloc_usable_size`, `malloc_trim`). That leaves eight of the thirteen published
//! entry points no existing edit can fail - `malloc`, `calloc`, `realloc`, `free`, `cfree`, `memalign`, `valloc`,
//! `mallopt` - plus the three private helpers those entry points run through (`c_layout`, `set_errno`,
//! `preserved_align`). This table sweeps exactly those eleven scopes, which makes row 12 the row that completes
//! the artifact rather than the row that re-judges row 6. Nothing here shares a `(target, old)` edit with rows 6
//! or 7, and no scope here overlaps theirs: `libc_shares_no_scope_or_edit_with_rows_six_and_seven_sam` checks
//! both claims against the other two tables rather than against a literal count.
//!
//! # Why a survivor here is the finding, not a failure
//!
//! The child is a strong witness where it asserts and silent where it does not, and it was written for rows 6 and
//! 7's entry points, not this row's. The first sweep (evidence-sam/libc-abi-20261226-023844.txt) measured 8 KILLED,
//! 1 EQUIV and 10 GAP, and the shape of that split was the row's real verdict: most of the published interposer
//! was untested. A second round of probes (§17-§26 of the child) closed nine of those ten, giving 17 KILLED, 1
//! EQUIV and 1 GAP at evidence-sam/libc-abi-20261226-064934.txt. The killed-by-whom attribution below is measured
//! per edit, not assumed: §17 in particular was checked by deleting it and re-sweeping to watch `malloc grant
//! failure leaves errno stale` go back to surviving.
//!
//! The most instructive finding is `realloc zero size rewrites errno for a request that succeeded`. My pre-sweep
//! reading of it, in an earlier revision of this table, was that §13 kills it because disabling the zero-size arm
//! "keeps the block alive" - which is false, and the first sweep proved it false. `realloc_from_ptr` in the crust
//! has its own `new.size() == 0` branch (`fibmalloc/src/lib.rs:489-494`) that frees the block and returns null, so
//! §13's `zr.is_null()` and `usable(z) == 0` assertions both pass on the mutant. The arm is not decorative: the
//! source comment on it says it exists to leave `errno` alone, and with it removed the crust's null re-enters the
//! entry point's `if out.is_null() { set_errno(ENOMEM) }` and writes 12 for a request that succeeded. §13 asserts
//! the pointer and the dead block but never reads errno, so that real behavioural change is invisible. §22 closes
//! it by reading errno. Registering it as a tenth gap rather than quietly moving it to `equiv` was the honest
//! interim fix. The mistake is worth keeping in the comment because the same trap is open for anyone who edits the
//! other entry points: a shim arm whose job is the errno channel, not the return value, will look equivalent to a
//! child that reads only the return value.
//!
//! `realloc stopped treating null input as malloc` is the second instructive one, and it is closed by an input,
//! not by an assertion style. §21's `realloc(NULL, 64)` does *not* kill it: the ABI's null branch and `realloc_ptr`'s
//! own null-means-allocate arm (`fibmalloc/src/lib.rs:486`) implement the same C rule twice and agree on every
//! non-zero size, so no non-zero request can tell the branch being present from it being absent. The two disagree
//! only at `realloc(NULL, 0)`, where the branch delegates to `malloc(0)` (a block, per §25) and the fall-through
//! reaches a `size == 0` arm that returns null. That input is not chosen to suit the mutant; it is the point where
//! the port's own two documented rules contradict each other, and what a caller sees as an allocation failure for a
//! request the same library satisfies.
//!
//! The general point: an allocator whose promise is "your C program needs no changes" is exactly where silent paths
//! matter, and the sweep turned that reading into measured evidence. One path is still silent - `preserved_align`'s
//! upper clamp, whose effect is grant size and for which no oracle states a decidable expected value. It stays in
//! the record as a gap rather than being relabelled an equivalence, the one failure mode this row must not commit.
//!
//! # The premise cells, and what they can and cannot prove
//!
//! `rs-fibmalloc/fibmalloc/tests/libc_surface_sam.rs` is an in-process battery over the same decisions. It is
//! *not* an oracle for any sweep in this module: `fibmalloc` does not depend on `fibmalloc-abi` (a dependency
//! carrying strong `malloc` definitions would hijack every consumer's process allocator, which is why the symbols
//! are a separate artifact), so the matrix binary links no ABI code and no edit to `fibmalloc-abi/src/lib.rs` can
//! change any cell of it. Its job is narrower, and is stated per cell. `p01` is the premise this row's single
//! equivalence rests on: `Allocator::dealloc` ignores a null and a foreign pointer before any entry-point arm is
//! consulted, so `free`'s guard is redundant. `p02` is not a premise for any label here, it is the reason there is
//! only one: it pins the exhaustion arm as reachable from a legal C layout, so no `ENOMEM` arm may be labelled
//! equivalent without a new witness and the six `errno` survivors stay registered as gaps. `p03` backs an
//! equivalence in a different row (`power-of-two rule dropped` in `mutate_rounds_align.rs`), not one in this table.

use crate::mutate::{Classify, FileSpec, Mutant, Round, Target};

/// The shim. Index 0 for every target below, and the path is repository-relative to the tier's `repo_root()`,
/// which is the `rs-fibmalloc` checkout, so it carries no `rs-fibmalloc/` prefix.
pub const ABI: FileSpec = FileSpec {
    key: "abi",
    path: "fibmalloc-abi/src/lib.rs",
};

/// The eleven scopes this row sweeps: the eight entry points rows 6 and 7 left alone, plus the three private
/// helpers they route through. Each signature was checked to occur exactly once in the artifact's source, and
/// each anchor is unique *within* its own body, which is what `Target::body`'s span buys - `set_errno(ENOMEM);`
/// appears six times file-wide and only the scope separates them.
pub const LIBC_TARGETS: &[Target] = &[
    Target::body(
        "malloc",
        0,
        "pub unsafe extern \"C\" fn malloc(size: usize) -> *mut c_void {",
    ),
    Target::body(
        "calloc",
        0,
        "pub unsafe extern \"C\" fn calloc(n: usize, nmemb: usize) -> *mut c_void {",
    ),
    Target::body(
        "realloc",
        0,
        "pub unsafe extern \"C\" fn realloc(p: *mut c_void, size: usize) -> *mut c_void {",
    ),
    Target::body(
        "free",
        0,
        "pub unsafe extern \"C\" fn free(p: *mut c_void) {",
    ),
    Target::body(
        "cfree",
        0,
        "pub unsafe extern \"C\" fn cfree(p: *mut c_void) {",
    ),
    Target::body(
        "memalign",
        0,
        "pub unsafe extern \"C\" fn memalign(alignment: usize, size: usize) -> *mut c_void {",
    ),
    Target::body(
        "valloc",
        0,
        "pub unsafe extern \"C\" fn valloc(size: usize) -> *mut c_void {",
    ),
    Target::body(
        "mallopt",
        0,
        "pub unsafe extern \"C\" fn mallopt(_name: c_int, _value: c_int) -> c_int {",
    ),
    Target::body("clayout", 0, "fn c_layout(size: usize) -> Option<Layout> {"),
    Target::body("seterrno", 0, "fn set_errno(value: c_int) {"),
    Target::body(
        "preserved",
        0,
        "fn preserved_align(p: *const u8) -> usize {",
    ),
];

/// The row's round: the shim, judged by the preloaded child.
pub static LIBC_ABI: Round = Round {
    name: "libc-abi",
    files: &[ABI],
    targets: LIBC_TARGETS,
    filters: &["interposed_symbols_serve_a_real_process"],
    // `Runtime`, like `align-abi`: every edit below is expressible in Rust, so a compile failure would mean the
    // anchor broke rather than that the type system refused a mistake. `usage-abi` uses `WithCompile` for a label
    // this table does not claim, and `libc_labels_are_recorded_and_stated_sam` in the battery pins that it stays
    // unclaimed here.
    classify: Classify::Runtime,
    neuter: None,
    mutants: LIBC_ABI_MUTANTS,
};

/// The nineteen edits, one per decision the artifact makes that no other round can fail. `§n` names a section of
/// the child body in `fibmalloc/tests/abi_interpose_sam.rs` (the oracle rows 6, 7 and 12 share). Each edit is
/// annotated with its expected verdict against that one oracle: KILLED (an existing assertion walks the mutated
/// line), EQUIV (the edit changes nothing observable, with its premise named - this row labels exactly one, the
/// `free` null guard, on `p01`), or GAP (the child
/// never exercises the path, so a survivor is a coverage hole recorded in `LIBC_GAP_NOTES`, not an innocence).
pub const LIBC_ABI_MUTANTS: &[Mutant] = &[
    // ---------------------------------------------------------------- malloc
    // Expected KILLED at §17 (see the note on §16 below for why the original prediction was wrong). Child
    // calls malloc only at 48, 64, 96, 32, all served: it never drove `malloc` to a
    // refused grant, so the `set_errno(ENOMEM)` arm on the null return was not read. §16 reads errno after a
    // refused grant but goes through `memalign`, not `malloc`.
    Mutant::new(
        "malloc grant failure leaves errno stale",
        "malloc",
        "    if p.is_null() {\n        set_errno(ENOMEM);\n    }",
        "    if p.is_null() {\n        let _ = p;\n    }",
    ),
    // Expected KILLED at §18. `c_layout` answers `None` only for a size whose aligned extent passes `isize::MAX`; the
    // child's `malloc` inputs were all small, so the invented-address arm was never reached. The promise (null, not
    // a fabricated pointer) is a real contract - the module docs call out the same bug class for the zero case -
    // and nothing in the current oracle proves it for `malloc`.
    Mutant::new(
        "malloc invented an address for an illegal layout",
        "malloc",
        "        None => core::ptr::null_mut(),",
        "        None => Allocator::alloc_zeroed(c_layout(1).unwrap()).cast::<c_void>(),",
    ),
    // ---------------------------------------------------------------- calloc
    // Expected KILLED at §12. `calloc(1 << 32, 1 << 32)` wraps to exactly 0, which `size.max(1)` would turn into
    // a live one-byte block; the child asserts that call returns null, so a wrapping multiply fails the second
    // assertion and not the first (`usize::MAX * 2` wraps to a still-huge size that a wrapping build also
    // refuses, vacuously). The child records this pair as the only one separating a checked multiply from any
    // other arithmetic.
    Mutant::new(
        "calloc product check unchecked",
        "calloc",
        "n.checked_mul(nmemb)",
        "Some(n.wrapping_mul(nmemb))",
    ),
    // Expected KILLED at §12. The zero-fill is checked on a *reused* extent (plant 0xA5, free, `calloc` the same
    // 64*64, expect every byte zero), so answering from the dirty route reports nonzero bytes. Measured there,
    // not assumed: the child notes dropping `alloc_zeroed` for `alloc` reports 4096 of 4096 non-zero.
    Mutant::new(
        "calloc answered from the dirty route",
        "calloc",
        "Allocator::alloc_zeroed(layout).cast::<c_void>()",
        "Allocator::alloc(layout).cast::<c_void>()",
    ),
    // Expected KILLED at §19. The overflow arm's `set_errno(ENOMEM)` is reached by `calloc(usize::MAX, 2)` at §12, but §12
    // asserted only the null return, never errno, so a stale errno there was unobserved.
    Mutant::new(
        "calloc overflow arm leaves errno stale",
        "calloc",
        "        set_errno(ENOMEM);\n        return core::ptr::null_mut();",
        "        let _ = (n, nmemb);\n        return core::ptr::null_mut();",
    ),
    // Expected KILLED at §20. The child never drove `calloc` to a refused-but-legal grant (the product never passes the
    // check while exceeding the arena ceiling), so this `set_errno` arm was never reached.
    Mutant::new(
        "calloc grant failure leaves errno stale",
        "calloc",
        "    if p.is_null() {\n        set_errno(ENOMEM);\n    }",
        "    if p.is_null() {\n        let _ = p;\n    }",
    ),
    // ---------------------------------------------------------------- realloc
    // Expected KILLED at §21b (not §21: `realloc(NULL, 64)` passes with this arm deleted, because `realloc_ptr`
    // carries its own null-means-allocate arm at lib.rs:486 and the two agree on every non-zero size).
    // `realloc(NULL, 0)` is the input they disagree on. The child had exercised only the
    // *opposite* direction - §3 asserts a foreign non-null pointer is refused - and never called `realloc` with a
    // null first argument, so returning null there instead of allocating was unobserved. This is a genuine hole, not
    // an equivalence: the edit changes the answer for real callers.
    Mutant::new(
        "realloc stopped treating null input as malloc",
        "realloc",
        "    if p.is_null() {",
        "    if false {",
    ),
    // Predicted GAP, MEASURED AS SURVIVED, and my first read of it was wrong in a way worth recording. I
    // claimed §13 kills this; the sweep says it does not. Disabling the `if size == 0` arm does NOT keep the
    // block alive the way the name says: the call falls through to `Allocator::realloc_ptr(p, layout)` with
    // `size == 0`, and `realloc_from_ptr` has its own `new.size() == 0` branch (`fibmalloc/src/lib.rs:489-494`)
    // that frees the block and returns null. So §13's two assertions, `zr.is_null()` and `usable(z) == 0`, both
    // still pass on the crust's answer - the block really is released and the return really is null.
    //
    // The arm is not decorative, though: it exists to leave `errno` alone, and the source comment on it says so
    // ("a caller that checks it after a null `realloc` cannot tell this path from an exhaustion without a stale
    // value in the way"). With the arm removed, the null from the crust re-enters the fall-through's
    // `if out.is_null() { set_errno(ENOMEM); }` and errno becomes 12 - so `realloc(p, 0)` that used to leave
    // errno untouched now reports ENOMEM for a request that succeeded. §13 asserts the pointer and the dead
    // block but reads no errno, so that real behavioural change is invisible to the child. That is a genuine
    // coverage gap on the errno channel, not an equivalence: the edit changes what a C caller sees.
    Mutant::new(
        "realloc zero size rewrites errno for a request that succeeded",
        "realloc",
        "    if size == 0 {",
        "    if false {",
    ),
    // Expected KILLED at §14. `posix_memalign(64, 32)` then `realloc(wide, 65536)` must stay 64-aligned; forcing
    // the C floor instead of the pointer-derived alignment hands back an under-aligned block and fails
    // `rewiden % 64 == 0`. This is the alignment carry-forward the helper exists for.
    Mutant::new(
        "realloc inferred the C floor instead of the pointer",
        "realloc",
        "preserved_align(p.cast::<u8>())",
        "C_ALIGN",
    ),
    // Expected KILLED at §23, but the arm WAS reached even before: §3 calls `realloc(foreign, 16)` on a stack address,
    // `realloc_ptr` refuses it and returns null, so this `set_errno(ENOMEM)` executes. §3 asserts only the null return
    // (`moved.is_null()`), never errno, so writing no errno survived. The gap is the unread channel, not an
    // unexecuted line.
    Mutant::new(
        "realloc grant failure leaves errno stale",
        "realloc",
        "    if out.is_null() {\n        set_errno(ENOMEM);\n    }",
        "    if out.is_null() {\n        let _ = out;\n    }",
    ),
    // ---------------------------------------------------------------- free
    // Expected EQUIV. Removing the null guard is behaviour-preserving because the crust refuses a null pointer
    // before reading through it: `libc_surface_sam.rs::p01` calls `Allocator::dealloc(null)` and observes no
    // fault, no write-through, and no live block disturbed. So `free(NULL)` reaches `dealloc(null)` either way.
    // The child never calls `free(NULL)` directly (so the edit survives there), and it survives for the honest
    // reason that the guard is redundant, which is why it is labelled, unlike the gaps above.
    Mutant::new(
        "free null guard removed",
        "free",
        "    if !p.is_null() {",
        "    if true {",
    )
    .equiv(),
    // Expected KILLED at §6. `cfree(r)` then `usable(r) == 0` asserts a real block is released; making `free`
    // accept a block and release nothing leaves it outstanding, so the assertion fails. Not equivalent: it
    // changes the observable state of a live grant.
    Mutant::new(
        "free accepted a block and released nothing",
        "free",
        "        unsafe { Allocator::dealloc(p.cast::<u8>()) };",
        "        let _ = p;",
    ),
    // ---------------------------------------------------------------- cfree
    // Expected KILLED at §6. The child resolves `cfree` through `dlsym` (this host's glibc exports no `cfree`, so
    // the lookup is itself the interposition proof), calls it on a live block, and asserts `usable(r) == 0`.
    // Severing the alias to `free` leaves the block outstanding and fails that assertion.
    Mutant::new(
        "cfree stopped being the alias",
        "cfree",
        "    unsafe { free(p) };",
        "    let _ = p;",
    ),
    // ---------------------------------------------------------------- memalign
    // Expected KILLED at §24. §8 pins the null answer for `memalign(24, 48)` and `memalign(0, 48)`, but read no errno
    // after either. The guard still returns null once the `set_errno(EINVAL)` is removed, so the null assertions
    // passed and only the `EINVAL` channel - which a real C caller can check - was lost silently.
    Mutant::new(
        "memalign bad alignment leaves errno stale",
        "memalign",
        "        set_errno(EINVAL);",
        "        let _ = alignment;",
    ),
    // ---------------------------------------------------------------- valloc
    // Expected KILLED at §9. `valloc(1025)` must come back page-aligned (`v % PAGE_SIZE == 0`). Passing the C
    // floor instead of a page yields a 16-aligned grant, so that assertion fails.
    Mutant::new(
        "valloc asked for the C floor, not a page",
        "valloc",
        "    allocate_aligned(size, fibmalloc::config::PAGE_SIZE)",
        "    allocate_aligned(size, C_ALIGN)",
    ),
    // ---------------------------------------------------------------- mallopt
    // Expected KILLED at §15. `mallopt` must reject every option with 0 (the arena has no runtime tunables); a
    // `1` return is glibc's "I know this option" answer, so §15's `mallopt(1, 1) == 0` and the
    // `M_MMAP_THRESHOLD` assertion both fail. Doubles as a load-order check.
    Mutant::new(
        "mallopt accepted every tunable",
        "mallopt",
        "    0\n}",
        "    1\n}",
    ),
    // ---------------------------------------------------------------- preserved_align
    // Expected GAP. The upper clamp is a cost decision (cap the alignment inferred from a pointer so a wide
    // boundary does not price an oversized grant), observable only through a `realloc` whose grant size would
    // change with the clamp. §14 reallocs a wide block but asserts `usable >= 65536` and `% 64 == 0`, both of
    // which hold with or without the clamp, so the current child cannot falsify it. Predicted survivor = gap.
    Mutant::new(
        "preserved_align clamp dropped",
        "preserved",
        "    lowest.clamp(C_ALIGN, ALIGN_PRESERVE_MAX)",
        "    lowest.max(C_ALIGN)",
    ),
    // ---------------------------------------------------------------- c_layout
    // Expected KILLED at §25. `c_layout` is `malloc`/`calloc`'s path to a layout, and its `.max(1)` is what makes
    // `malloc(0)` a block rather than the dangling address the Rust path returns. The child called `malloc`/`calloc`
    // only with nonzero sizes, so removing the floor was never exercised; §7c's `malloc(0)`-equivalent is
    // `aligned_alloc(64, 0)`, which goes through `allocate_aligned`, not `c_layout`.
    Mutant::new(
        "c layout served the caller's zero size",
        "clayout",
        "Layout::from_size_align(size.max(1), C_ALIGN)",
        "Layout::from_size_align(size, C_ALIGN)",
    ),
    // Expected KILLED at §16. `set_errno` is the single writer behind every failure convention. §16 poisons errno
    // to 0, refuses a grant via `memalign(isize::MAX-ish)`, and asserts errno became 12; a writer that computes the
    // value and stores nothing leaves the 0 and fails. This edit is the probe for whether the row's errno column
    // is measured at all - if it ever survives, §16 has stopped being the witness its comment claims.
    Mutant::new(
        "set_errno computed the value and wrote nothing",
        "seterrno",
        "    unsafe { *(__errno_location()) = value };",
        "    let _ = value;",
    ),
];

/// Sweeps, which for this row *is* the distinct-edit count: each edit is swept once, by the one oracle that can
/// see it. Pinned in the battery so the number cannot drift from the table.
pub const TOTAL: usize = LIBC_ABI_MUTANTS.len();

/// The survivors the oracle still cannot judge, named so the row's verdict is a coverage statement rather than a
/// kill count. These are gaps to close in the oracle, not equivalences: `free null guard removed` is a measured
/// equivalence (backed by `p01`) and is deliberately not listed here. The sweep's `gaps` bucket must contain
/// exactly these names, so a survivor that is *not* on this list is a new hole and a listed one that is suddenly
/// killed means the child grew a missing assertion. Nine of the ten gaps the first sweep measured are now killed;
/// each is annotated on its own mutant with the § that closes it, and those nine were dropped from this register
/// because leaving them here would make the register a guess rather than a statement about the current oracle.
pub const LIBC_GAP_NOTES: &[(&str, &str)] = &[
    (
        "preserved_align clamp dropped",
        "§26 grows a 4096-aligned block past the ceiling and reports the alignment delivered; its \
         `measured, not asserted:` line is carried into every report from this round. But the edit SURVIVES, \
         which is the honest evidence that nothing the child can see changes when the clamp goes: §14's checks \
         are clamp-invariant in both directions, and payload alignment also depends on where the grant landed in \
         the arena, which a caller cannot control. So this is a reported observation, not a demonstrated \
         equivalence - reading the arm, dropping it changes the grant size handed to the facade, and no oracle \
         here states an expected value for that size.",
    ),
];

/// The scopes no edit in this table touches, because rows 6 and 7 already own them. Named so the battery can
/// assert the split covers every published entry point without restating the full list here.
pub const OTHER_ROWS_SCOPES: &[&str] = &[
    "allocate_aligned",
    "aligned_alloc",
    "posix_memalign",
    "pvalloc",
    "malloc_usable_size",
    "malloc_trim",
];

/// The hand-authored row 12 rounds.
pub fn all() -> Vec<&'static Round> {
    vec![&LIBC_ABI]
}
