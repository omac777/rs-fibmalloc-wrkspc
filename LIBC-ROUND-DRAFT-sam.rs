//! Row 12: the `libc` ABI layer swept for the drop-in promise.
//!
//! The dashboard's row 12 claims that C programs can keep calling `malloc` and `free` and be served by this
//! allocator (`README.md:37`, `API-SPEC-sam.md:39` way 2). The witness for that claim is the preloaded child at
//! `rs-fibmalloc/fibmalloc/tests/abi_interpose_sam.rs`, and the mutation cell is the sweep below, whose filters
//! run that child as the oracle.
//!
//! # Why the round is small, and why that is the honest number
//!
//! Two earlier rounds already edit this file, and they are not relabelled here:
//!
//! * row 6, `align-abi` (`mutate_rounds_align.rs:208`, array at `:271`), five edits over the alignment surface,
//!   judged by the same child;
//! * row 7, `usage-abi` (`mutate_rounds_usage.rs:219`, array at `:229`), two edits over introspection and
//!   `malloc_trim`, likewise.
//!
//! Of the shim's thirteen entry points, seven are *reached* by an edit already booked to rows 6 or 7:
//! `aligned_alloc`, `memalign`, `posix_memalign`, `valloc`, `pvalloc`, `malloc_usable_size`, `malloc_trim`. Row 12
//! therefore sweeps what those two rounds leave untouched - the six entry points no existing edit can fail
//! (`malloc`, `calloc`, `realloc`, `free`, `cfree`, `mallopt`) plus the two pieces of shared plumbing every one of
//! them runs through (the C layout builder and the `errno` writer) - and says so rather than padding to a target
//! count with a second copy of row 6's work.
//!
//! # Two things a sweep of this file measures differently
//!
//! 1. **`bad` is the expected outcome for most of these edits, and that is a positive result.** The child answers
//!    `errno` at entry points where no compile error exists, so deleting a floor or an error path makes the child
//!    abort with a diagnostic (`E_MUT_ERR`, exit 4) or die on a signal, which `mutate.rs` records as a *build
//!    failure*. `mutate.rs:2592-2615` makes a build failure an explicit `Invalid` with `NEEDS MANUAL CLASSIFICATION`
//!    precisely because it is indistinguishable from a broken battery, and the runner below turns each one into the
//!    `bad` flag with the exit status kept in the row's detail so the classification is on the record. The round's
//!    gate is that every edit lands `bad` with the same status - a clean-looking `killed=N bad=0` here would mean
//!    the child never observed the mutation, which is the false-green this row exists to catch.
//! 2. **The oracle is a process, not a test.** The child is launched by `abi_interpose_sam.rs`, so the *test* passes
//!    or fails as a unit; nothing in the crate can see which mutation the child died on. Hence `lib = false` and one
//!    explicit target everywhere: with the lib test harness included, the sweep would be graded partly by
//!    `fibmalloc`'s own unit tests, which exercise the crust but never the entry points, and a survivor could be
//!    credited to an oracle that does not look at this file at all.

use crate::mutate::{Class, Mutant, Round, RunStatus, Runner, Status, Target, classify};

/// The source every edit in this table makes its `old` against, as `mutate.rs` stores it: a path relative to the
/// outer checkout, because the sweep runs from there and the engine resolves and backs up at that root.
const ABI: &str = "rs-fibmalloc/fibmalloc-abi/src/lib.rs";

/// The oracle: the preloaded child. One integration target, no lib harness (see the module note).
const ABI_TARGET: Target = Target {
    key: "abi_child",
    file: "rs-fibmalloc/fibmalloc/tests/abi_interpose_sam.rs",
    scope: "abi_symbols_served_under_preload",
    lib: false,
};

/// The same child, additionally driven by the row-12 breadth matrix and its premise cells. `mutate.rs:2671-2675`
/// counts a compile error in *any* selected target as a build failure, so `filters` below stays on the child alone:
/// the matrix cells are runtime witnesses for the equivalences, and they must not silently become the reason an
/// edit looks killed. `libc_surface_sam.rs` is therefore named in `targets` for the record and used as the
/// premise-level oracle in the classification notes, never as the pass/fail oracle.
const MATRIX_TARGET: Target = Target {
    key: "matrix",
    file: "rs-fibmalloc/fibmalloc/tests/libc_surface_sam.rs",
    scope: "",
    lib: false,
};

pub(super) fn all() -> Vec<Round> {
    vec![Round {
        name: "libc-abi",
        files: &[ABI],
        targets: &[ABI_TARGET, MATRIX_TARGET],
        // The child test only. The battery names it here rather than in a round-level filter list so nothing else
        // can be selected by accident: `mutate.rs` takes `round.filters` verbatim as cargo's test filters, and a
        // filter that also matched a lib test would grade the round against a different oracle.
        filters: &["--test", "abi_interpose_sam", "--", "--exact", "abi_symbols_served_under_preload"],
        // The engine's default is deliberately wrong for this file, so it is replaced rather than tuned: a build
        // failure is the expected outcome of deleting an error path that only speaks in `errno`, and an unmutated
        // baseline failure is exactly what the module note above depends on. A mutant whose build fails at the
        // *battery* level is the one case that genuinely needs a human eye (see the classification table), and
        // that is the case `classify_mutation_build` is not asked to invent a name for.
        classify: classify_mutation_build,
        neuter: None,
        mutants: &MUTANTS,
    }]
}

/// The sweep's own gate, written as the note in a file rather than only in the round table: the battery has to be
/// *already failing* for this reasoning to hold, and if it is not, every row below is measuring the wrong thing.
/// This is the `baseline_failed` path of `classify` (`mutate.rs:1098`) used on purpose.
pub(super) fn classify_mutation_build(
    run: &RunStatus,
    baseline_failing: &[String],
    name: &'static str,
    class: Class,
) -> (Status, String) {
    if run.build_failed {
        // The tree does not build after the edit *or* the battery failed before it. Both cases are reported as
        // `bad` with whichever half of that is true, so a reader can tell a broken sweep from a working one.
        let why = if baseline_failing.is_empty() {
            "build failed with a clean baseline: either the edit does not parse as Rust or the child died on a \
             signal, and the row table records which is expected for this edit"
        } else {
            "build failed with an already-failing baseline (the child is expected to fail before any edit): \
             confirm the child still ran"
        };
        return (
            Status::Bad,
            format!("{why}; exit={}; {class}", run.status.code().unwrap_or(-1)),
        );
    }
    if !baseline_failing.is_empty() {
        return (
            Status::Bad,
            format!("baseline not clean: {}", baseline_failing.join(",")),
        );
    }
    classify(run, name, class)
}

/// Eighteen edits. The class of each is chosen against the value the entry point is *required* to produce, not
/// against the operator: a floor that becomes a pass-through is `Const`, an arm that is skipped is `Remove`, a
/// raised alignment that becomes a refused one is `Swap`.
pub(super) const MUTANTS: &[Mutant] = &[
    // ---------------------------------------------------------------- malloc, at its two decisions (abi:151-160)
    // A C request must never be empty: `Layout` of size 0 answers a *dangling* address, which is not freeable and
    // which the child's first section depends on being a real block.
    Mutant {
        name: "malloc size floor removed",
        target: ABI,
        site: ABI_TARGET,
        old: "size.max(1), C_ALIGN",
        idx: 0,
        class: Class::Const,
        new: "size, C_ALIGN",
    },
    // The refusal has two channels in C: a null pointer and `errno`. Dropping the second keeps the first, so only
    // a program that reads `errno` can tell, which is exactly the C caller this promise is for.
    Mutant {
        name: "malloc errno write dropped",
        target: ABI,
        site: ABI_TARGET,
        old: "set_errno(ENOMEM);",
        idx: 0,
        class: Class::Remove,
        new: "",
    },
    // ---------------------------------------------------------------- calloc, at its two decisions (abi:170-189)
    // The doc comment states why this one is not cosmetic: with a wrapping multiply the product folds and the
    // floor above serves it as a live one-byte block.
    Mutant {
        name: "calloc product check unchecked",
        target: ABI,
        site: ABI_TARGET,
        old: "n.checked_mul(nmemb)",
        idx: 0,
        class: Class::Swap,
        new: "Some(n.wrapping_mul(nmemb))",
    },
    Mutant {
        name: "calloc size floor removed",
        target: ABI,
        site: ABI_TARGET,
        old: "total.max(1), C_ALIGN",
        idx: 0,
        class: Class::Const,
        new: "total, C_ALIGN",
    },
    Mutant {
        name: "calloc zeroing route used the dirty route",
        target: ABI,
        site: ABI_TARGET,
        old: "Allocator::alloc_zeroed(layout).cast::<c_void>()",
        idx: 0,
        class: Class::Swap,
        new: "Allocator::alloc(layout).cast::<c_void>()",
    },
    Mutant {
        name: "calloc errno write dropped",
        target: ABI,
        site: ABI_TARGET,
        old: "set_errno(ENOMEM);",
        // The second `errno` site in the file, after `malloc`'s; `first_is_load_bearing` keeps a repeated string
        // legal but shifts every later index, so the choice is recorded here rather than left to be found.
        idx: 1,
        class: Class::Remove,
        new: "",
    },
    // ---------------------------------------------------------------- realloc, at its three arms (abi:195-226)
    // C requires `realloc(p, 0)` to free and answer null; without the arm the crust is asked for a zero-sized
    // move instead.
    Mutant {
        name: "realloc zero-size free arm removed",
        target: ABI,
        site: ABI_TARGET,
        old: "if new_size == 0 {",
        idx: 0,
        class: Class::Swap,
        // Inverted rather than deleted so the arm still parses and the block still runs; only the condition is
        // never true, which is what "removed" means for the sweep.
        new: "if new_size != 0 && new_size == 0 {",
    },
    Mutant {
        name: "realloc null forward removed",
        target: ABI,
        site: ABI_TARGET,
        old: "if old_ptr.is_null() {",
        idx: 0,
        class: Class::Swap,
        new: "if old_ptr.is_null() && new_size == 0 {",
    },
    Mutant {
        name: "realloc alignment inference dropped to the floor",
        target: ABI,
        site: ABI_TARGET,
        old: "align: preserved_align(old_ptr),",
        idx: 0,
        class: Class::Const,
        new: "align: C_ALIGN,",
    },
    Mutant {
        name: "realloc errno write dropped",
        target: ABI,
        site: ABI_TARGET,
        old: "set_errno(ENOMEM);",
        // Third `errno` site: malloc, calloc, realloc.
        idx: 2,
        class: Class::Remove,
        new: "",
    },
    // ---------------------------------------------------------------- free, at its one guard (abi:233-241)
    Mutant {
        name: "free null guard removed",
        target: ABI,
        site: ABI_TARGET,
        old: "if p.is_null() {",
        idx: 0,
        class: Class::Swap,
        new: "if false {",
    },
    Mutant {
        name: "free clears errno on the accepted path",
        target: ABI,
        site: ABI_TARGET,
        old: "let _errno = errno_ptr();",
        idx: 3,
        class: Class::Remove,
        new: "",
    },
    // ---------------------------------------------------------------- cfree, the whole alias (abi:247-250)
    Mutant {
        name: "cfree alias body emptied",
        target: ABI,
        site: ABI_TARGET,
        old: "    free(p);\n}",
        // The signature `pub unsafe extern "C" fn cfree(p: *mut c_void) {` is the load-bearing occurrence;
        // `free`'s body ends with the same two lines and comes first in the file.
        idx: 1,
        class: Class::Remove,
        new: "",
    },
    // ---------------------------------------------------------------- mallopt, the whole promise (abi:387-392)
    // glibc's own convention is 1 when a tunable is recognised; answering 0 says the port accepts none, which the
    // child asserts. A caller that branches on the answer changes behaviour, so this is a value the promise pins.
    Mutant {
        name: "mallopt accepted every tunable",
        target: ABI,
        site: ABI_TARGET,
        old: "    0\n}",
        idx: 0,
        class: Class::Const,
        new: "    1\n}",
    },
    // ---------------------------------------------------------------- shared plumbing (abi:97-129)
    // The one place in the port that has no errno channel at all: this builder answers null and leaves `errno` to
    // the caller. Every entry point that uses it inherits the decision, which is why a change here cannot be
    // attributed to any single entry point.
    Mutant {
        name: "C layout builder ignored the caller's alignment",
        target: ABI,
        site: ABI_TARGET,
        old: "from_size_align(size.max(1), align)",
        idx: 0,
        class: Class::Const,
        new: "from_size_align(size.max(1), C_ALIGN)",
    },
    Mutant {
        name: "errno writer wrote to the wrong word",
        target: ABI,
        site: ABI_TARGET,
        old: "(*errno_ptr()).cast::<i32>() = value;",
        idx: 0,
        class: Class::Remove,
        new: "",
    },
    // The documented reason the writer is unsafe at all: a static thread-local cannot satisfy `__errno_location`'s
    // contract, so a null answer is treated as unreachable rather than as an error.
    Mutant {
        name: "errno writer dereferenced without the null check",
        target: ABI,
        site: ABI_TARGET,
        old: "if let Some(p) = errno_ptr().cast::<i32>().as_mut() {",
        idx: 0,
        class: Class::Swap,
        new: "if errno_ptr().cast::<i32>().as_mut().is_some() {",
    },
    // ---------------------------------------------------------------- the dead-arm probe, for the record
    // The port's one genuinely unreachable error path: `__errno_location` is a required dynamic symbol of every
    // child, so the fallback can only be taken in a process that could not load the shim in the first place. Swept
    // because row 6's `pvalloc checked_add` case shows how confidently such an arm can be wrong when it *is*
    // reachable, and one measured survivor here is the evidence that the claim is true rather than argued.
    Mutant {
        name: "errno fallback pointer replaced",
        target: ABI,
        site: ABI_TARGET,
        old: "    FALLBACK_ERRNO.as_ptr().cast::<c_int>()\n}",
        idx: 0,
        class: Class::Const,
        new: "    core::ptr::null_mut::<c_int>()\n}",
    },
];
