//! Gating tools for the `rs-fibmalloc` port, as a library crate.
//!
//! # Why these are modules here and not `#[path]` includes there
//!
//! Each engine used to live in `fibmalloc-core/src/tools/` and be pulled into its gate test with `#[path]`,
//! because `fibmalloc-core` is `no_std` for everything that ships and a tool needs `std`, `process`, and a
//! regex engine. That constraint was real; the arrangement it forced was not the only way to satisfy it. The
//! cost of `#[path]` was that one engine source was compiled into two separate crate roots (the gate test and
//! the CLI binary), so neither root could see what the other used, `dead_code` had to be silenced wholesale or
//! genuine dead code hid among the allows, and a signature change could compile in one includer and not the
//! other. Declaring the engines as modules of this crate removes all three: one compilation, one set of
//! `pub` boundaries, and a lint that reports the truth.
//!
//! # Why the split keeps the library clean
//!
//! `fibmalloc-core` depends on `libc` and nothing else, and that is the property worth protecting: an
//! allocator that drags a regex engine into a production build is an allocator nobody can ship. The tools need
//! `regex`, `nom`, and `walkdir`. Those dependencies now belong to this crate, so the audit can walk the tree
//! without the walk ever appearing in the allocator's dependency graph.
//!
//! # What each module is
//!
//! * [`citation`] - the audit engine: parse coordinates from the corpus, resolve them to files, range-check
//!   them, and diff line content against a git baseline.
//! * [`quote`] - the quote screen: the content check that the range check cannot make, verifying that a
//!   backticked identifier beside a single-line citation actually appears on or near that line.
//! * [`bare`] - the bare-citation sweep: what a citation written without a path qualifier could mean, and how
//!   often the answer is ambiguous.
//! * [`disasm`] - disassembly reading: fence decoding and the ordering census the gate asserts against.
//! * [`mutate`] and [`mutate_rounds`] - the mutation harness and its catalogue of rounds.
//! * [`mutate_rounds_resize`] - a hand-authored round that has no retired Python ancestor and so is not
//!   part of that generated catalogue.
//! * [`mutate_rounds_alloc`] - the other hand-authored round, over `Arena::allocate`'s dispatch arms, likewise
//!   outside the generated catalogue.
//! * [`mutate_rounds_free`] - the third, over `ArenaState::release` and the `pop`/`ts_pop` wrappers: the first
//!   round whose target has a wrapped signature, which is what the `fn_span` widening was added for.
//! * [`topology`] - ELF and archive inspection for the published topology tables.
//! * [`repo`] - where the tree under audit is, and where its build artefacts are. The engines use this rather
//!   than each walking upwards from the working directory, because the repository is now a sibling of this
//!   crate instead of an ancestor, and four copies of that rule is four ways to get it wrong.
//! * [`runner`] - the gate runner's decisions, as pure functions over the text a stage writes. Split out because
//!   the decisions are the capability being ported from `scripts/run-gates-sam.sh`, and they can be checked
//!   against the logs a real shell run left behind without running a build.
//!
//! The gate tests in `tests/` are the assertions. This crate is the machinery they assert about, so that the
//! CLI binary and the gates cannot disagree about what a citation is.

pub mod bare;
pub mod citation;
pub mod disasm;
pub mod mutate;
pub mod mutate_rounds;
/// The hand-authored ALLOC round over `Arena::allocate`, kept out of the generated catalogue for the same
/// reason as `mutate_rounds_resize`. See the module docs.
pub mod mutate_rounds_alloc;
/// The hand-authored FREE round over `ArenaState::release`, `pop` and `ts_pop`, kept out of the generated
/// catalogue for the same reason as the other two. See the module docs.
pub mod mutate_rounds_free;
/// U10b: the hand-authored RESIZE round, kept out of the generated catalogue so the parity gate
/// stays a check on the port. See the module docs.
pub mod mutate_rounds_resize;
pub mod quote;
pub mod repo;
pub mod runner;
pub mod topology;
