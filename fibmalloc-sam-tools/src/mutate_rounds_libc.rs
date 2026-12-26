//! Row 12 (spec UC-16): the hand-authored LIBC rounds over the `fibmalloc-abi` C entry points - the
//! interposed symbols, their `NULL`/errno returns, and the zeroing paths that differ from the Rust facade.
//!
//! Kept out of the generated `mutate_rounds` catalogue like every other hand-authored row, for the reason
//! recorded there: the generated `TOTAL` is a contract with that module's own battery, and a hand table whose
//! length changes with the row must not move it.
//!
//! STUB: registered by the coordinator so two row lanes cannot both edit `lib.rs`. The row lane owns the
//! contents and replaces this file wholesale.

use crate::mutate::Round;

/// Empty until the row table lands, so the crate compiles for the other lane.
pub fn all() -> Vec<&'static Round> {
    Vec::new()
}
