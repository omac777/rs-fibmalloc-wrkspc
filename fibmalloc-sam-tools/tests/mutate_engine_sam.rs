//! Mutation check: does the test battery still catch the wrong-logic edits the twelve retired
//! `scripts/mutate-*.py` harnesses were written to measure?
//!
//! This file replaces those scripts. The reason is not language preference. Each script was a one-off: it pinned
//! a line range that silently went stale, or it took the first `str.replace` match anywhere in `arena.rs`, so a
//! mutant could be "killed" by an edit in the wrong function and the survivor count still printed green. Six of
//! them recorded that failure in their own headers. A Rust engine compiled into the test target means the scope
//! rules, the classifier, and the restore guarantee are all things the compiler and these tests check, rather
//! than things a shell invocation trusts.
//!
//! The engine lives in `../src/mutate.rs` and the catalogue in `../src/mutate_rounds.rs`, both
//! pulled in by path rather than through the library: `fibmalloc-core` is `no_std` for everything that ships,
//! because an allocator cannot depend on an allocator, and a harness that reads files with `std::fs` and spawns
//! a test runner must not change that. The catalogue refers to the engine as `super::mutate`, which resolves
//! because both modules are declared here, as siblings.
//!
//! # What is asserted here, and why each one is the interesting case
//!
//! The fast checks run on every test invocation and touch nothing on disk:
//!
//!   * engine mechanics: signature parsing, brace balancing, scope resolution, anchor application, output
//!     classification, restore guarantees, and the sweep loop's write/run/classify/restore order, driven with a
//!     scripted backend so the loop itself is proven without one rebuild per mutant.
//!   * catalogue integrity: counts, names, targets, filters, and every scope and anchor re-resolved against the
//!     current `arena.rs`. This is the check that matters day to day, because a stale anchor does not fail
//!     loudly, it edits prose and reports a false survivor.
//!
//! The live sweep is opt-in with `FIBMALLOC_MUTATE_FULL=1`, because it rewrites `arena.rs` between builds. A
//! normal test run in a shared tree must never do that to a concurrent run.
//!
//! Last measured on this engine (run_at round, 18 mutants, isolated worktree, release):
//! `killed=14 survived=4 bad=0 skipped=0 restored=yes`, `equivalences asserted: 4`, kill paths
//! `KILLED-RUNTIME=14 SURVIVED=4`, and `arena.rs` byte-identical to its pre-sweep md5 afterwards with no
//! `mutated:` marker left in the file. The four survivors are exactly the round's four labelled equivalences
//! (`clamp shadowed by assert`, `marker read relaxed`, `marker read seq_cst`, `zero test as le`), so the round
//! reports no unlabelled test-battery gap. Every printed line number was checkable against `arena.rs`: 3897 for
//! the offset arithmetic, 3899 for the bounds arm, 3903 for the marker read, 3906 for the zero-test arm. That is
//! the point of attributing an edit to a code line the engine discovered, rather than to a pinned range.
//!
//! # Selecting one set or the other
//!
//! Tests prefixed `check_` assert on the state of the repository; the rest are unit tests of the engine.
//!
//! ```text
//! cargo test -p fibmalloc-sam-tools --test mutate_engine_sam -- check
//! cargo test -p fibmalloc-sam-tools --test mutate_engine_sam -- --skip check
//! FIBMALLOC_MUTATE_FULL=1 FIBMALLOC_MUTATE_ROUND=extent \
//!     cargo test -p fibmalloc-sam-tools --test mutate_engine_sam -- check_full_sweep
//! ```

// The engines are modules of the tools crate now. `mutate_rounds` is the catalogue: it refers to
// `super::mutate`, which still resolves, because both are siblings of the same crate root.
use fibmalloc_sam_tools::mutate;

use fibmalloc_sam_tools::mutate_rounds as catalogue;

use mutate::{
    Baseline, Classify, FileGuard, FileSpec, Labels, Mutant, Neuter, Report, Round, RoundView,
    RunBound, Runner, Scripted, Session, Span, Status, SweepOptions, Target, apply_in_span,
    apply_mutant, block_end, check_block_anchor, classify_output, dry_run, failing_tests, fn_span,
    full_sweeps_enabled, is_code_line, last_ident, mask_against_baseline, options_from_env,
    parse_fn_sig, profile_args, repo_root, round_selected, rounds_from_env, span_between, sweep,
};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock};

// ---------------------------------------------------------------------------
// Engine: signature parsing
// ---------------------------------------------------------------------------

#[test]
fn parses_plain_signature_sam() {
    let s = parse_fn_sig("    pub fn whole(&mut self, rank: u8, size: usize) -> Chunk {")
        .expect("parses");
    assert_eq!(s.name, "whole");
    assert_eq!(s.visibility, "pub");
    assert!(!s.is_const);
    assert!(!s.is_unsafe);
}

#[test]
fn parses_const_unsafe_and_crate_visible_sam() {
    let c = parse_fn_sig("pub const fn bin(size: usize) -> u32 {").expect("const fn parses");
    assert_eq!(c.name, "bin");
    assert!(
        c.is_const,
        "const-ness is what the bin round's classifier depends on"
    );

    let u =
        parse_fn_sig("    pub unsafe fn extent(region: *const Region, p: *const u8) -> usize {")
            .expect("unsafe fn parses");
    assert_eq!(u.name, "extent");
    assert!(u.is_unsafe);

    let p = parse_fn_sig("pub(crate) fn publish_run(r: &mut Run) {").expect("pub(crate) parses");
    assert_eq!(p.name, "publish_run");
    assert_eq!(p.visibility, "pub(crate)");
}

/// The ABI clause, added for row 6: `fibmalloc-abi`'s whole surface is `pub unsafe extern "C" fn`, and a round
/// that attacks an interposition contract has to be able to scope one. A parser that stopped at `unsafe` made
/// every entry point look like prose, which reads as "signature not found" for a line that is plainly there.
#[test]
fn parses_extern_abi_signature_sam() {
    let c = parse_fn_sig(
        "pub unsafe extern \"C\" fn aligned_alloc(alignment: usize, size: usize) -> *mut c_void {",
    )
    .expect("extern \"C\" fn parses");
    assert_eq!(c.name, "aligned_alloc");
    assert!(c.is_unsafe);
    assert_eq!(c.abi, "C", "the quoted ABI is reported without its quotes");

    // A bare `extern` is the Rust ABI clause, not a quoted one, and must not swallow the `fn`.
    let bare = parse_fn_sig("extern fn shim() {").expect("bare extern parses");
    assert_eq!((bare.name.as_str(), bare.abi.as_str()), ("shim", "system"));

    // An `extern "C" {` block is a group of items, not a function definition: scoping it would splice mutants
    // into whatever brace-balanced region followed, spanning several entry points at once.
    assert!(parse_fn_sig("extern \"C\" {").is_none());
    assert!(parse_fn_sig("    pub extern \"C\" {").is_none());
    // An unterminated quote is not a signature either.
    assert!(parse_fn_sig("extern \"C fn broken() {").is_none());
    // And a name that merely starts with the keyword must still resolve through the real `fn` token.
    let near = parse_fn_sig("fn externator(n: usize) -> usize {").expect("parses");
    assert_eq!(near.name, "externator");
    assert!(near.abi.is_empty());
}

#[test]
fn parses_generic_and_lifetime_signature_sam() {
    // A lifetime apostrophe must not be read as a char literal, which is the bug the char-literal parser is
    // written around, and generics put brace-adjacent punctuation in the parameter list.
    let s = parse_fn_sig("    fn sync<'a, T: Ord>(&'a self, items: &[T]) -> Vec<&'a T> {")
        .expect("parses");
    assert_eq!(s.name, "sync");
}

#[test]
fn accepts_a_signature_whose_line_ends_in_the_brace_sam() {
    // The dominant shape in arena.rs is `... -> Chunk {` with nothing after. A rule that required trailing
    // content would reject every scope in the catalogue, and each round would then report "signature not
    // found" for a line that is plainly there.
    assert!(parse_fn_sig("    fn empty_body() {").is_some());
    // While a body on the same line must also parse, since one-liners exist in the file.
    assert!(parse_fn_sig("    fn rank(&self) -> u8 { self.rank }").is_some());
}

#[test]
fn rejects_prototypes_and_prose_sam() {
    // A declaration without a body is not a scope. Accepting one would let a mutant land on a trait method
    // signature, where the braces it edits belong to an entirely different function.
    assert!(parse_fn_sig("    fn size(&self) -> usize;").is_none());
    // Prose that merely mentions a function name, and a doc line, are not signatures either.
    assert!(parse_fn_sig("/// The `fn whole` entry point is measured by U6.").is_none());
    assert!(parse_fn_sig("// fn whole(&mut self) {").is_none());
    assert!(parse_fn_sig("").is_none());
    // A closure is not a function definition, so its braces must not become a scope.
    assert!(parse_fn_sig("    let f = fn(x: usize) -> usize { x };").is_none());
}

#[test]
fn last_ident_extracts_the_function_name_sam() {
    assert_eq!(
        last_ident("pub fn whole(&mut self, size: usize) -> Chunk {"),
        "whole"
    );
    assert_eq!(
        last_ident("    unsafe fn park(&mut self, rank: usize) {"),
        "park"
    );
    assert_eq!(last_ident("fn bin(size: usize) -> u32 {"), "bin");
    // Generics precede the parameter list, so a positional guess would answer `T` here.
    assert_eq!(last_ident("fn sync<'a, T>(&'a self) {"), "sync");
    // `pub(crate)` precedes the first paren, so a positional guess would answer `pub`.
    assert_eq!(
        last_ident("pub(crate) fn evict(&mut self, rank: u8) {"),
        "evict"
    );
    // A fragment with no body brace declares no name: a trait prototype and a prose mention must not produce a
    // string that could be mistaken for the function a scope claims to be.
    assert_eq!(last_ident("    fn size(&self) -> usize;"), "");
    assert_eq!(last_ident("/// the fn whole entry point is measured"), "");
}

// ---------------------------------------------------------------------------
// Engine: brace balancing
// ---------------------------------------------------------------------------

#[test]
fn balances_nested_braces_sam() {
    let src = "{ let a = { 1 }; if x { y(); } }";
    assert_eq!(block_end(src), Ok(src.len()));
    // The close of an inner block must not end the outer one, and an unclosed block must say so rather than
    // returning a truncated length that silently measures half a function.
    assert!(block_end("{ if x { y(); }").is_err());
}

#[test]
fn brace_in_string_or_char_is_not_structure_sam() {
    // The failure these cases exist for: a `}` inside a literal read as the body's close truncates the span,
    // and then every mutant anchored below it reports "not applicable" for a reason nobody can see.
    let src = "{ let s = \"a } b\"; let c = '}'; let t = format!(\"{{{}}}\", 1); }";
    assert_eq!(block_end(src), Ok(src.len()));
}

#[test]
fn brace_in_comment_is_not_structure_sam() {
    let src = "{\n    // } closing brace in a line comment\n    /* } in a block comment { */\n}";
    assert_eq!(block_end(src), Ok(src.len()));
    // A doc comment containing a brace fence, which arena.rs has in quantity.
    let doc = "{\n    /// ```text\n    /// a -> { b }\n    /// ```\n    fn inner() {}\n}";
    assert_eq!(block_end(doc), Ok(doc.len()));
}

#[test]
fn raw_string_with_hash_delimiters_sam() {
    let src = "{ let s = r#\"a \"quoted\" } brace\"#; let t = r\"plain\"; }";
    assert_eq!(block_end(src), Ok(src.len()));
}

#[test]
fn escape_in_a_literal_does_not_end_it_sam() {
    let src = "{ let s = \"a \\\" } still inside\"; let c = '\\''; }";
    assert_eq!(block_end(src), Ok(src.len()));
}

// ---------------------------------------------------------------------------
// Engine: scope resolution
// ---------------------------------------------------------------------------

/// A synthetic source with the shapes the real `arena.rs` has: a const fn, a closure whose braces could be
/// mistaken for the body's close, a string with a brace in it, and a signature that appears twice.
fn synth_source() -> String {
    String::from(
        "// leading comment with a brace }\n\
         pub mod arena {\n\
         \x20   pub struct S;\n\
         \n\
         \x20   /// Doc for bin. A brace in prose: { }\n\
         \x20   pub const fn bin(size: usize) -> u32 {\n\
         \x20       let f = |x: usize| { x + 1 };\n\
         \x20       if size < 4 { return 0; }\n\
         \x20       f(size)\n\
         \x20   }\n\
         \n\
         \x20   pub fn other() -> u32 {\n\
         \x20       let s = \"} not a close\";\n\
         \x20       bin(1)\n\
         \x20   }\n\
         \n\
         \x20   pub fn dup() -> u32 { 0 }\n\
         \x20   pub fn dup() -> u32 { 0 }\n\
         }\n",
    )
}

const BIN_SIG: &str = "pub const fn bin(size: usize) -> u32 {";
const OTHER_SIG: &str = "pub fn other() -> u32 {";

#[test]
fn fn_span_covers_signature_to_closing_brace_sam() {
    let text = synth_source();
    let sp = fn_span(&text, BIN_SIG).expect("found");
    assert_eq!(sp.start_line, 6);
    // Line 10 is the body's own close, not the closure's on line 7 or the `if`'s on line 8.
    assert_eq!(sp.end_line, 10);
    assert_eq!(text.lines().nth(sp.end_line - 1).unwrap().trim(), "}");
    assert!(sp.contains(sp.start_line) && sp.contains(sp.end_line));
    assert!(!sp.contains(sp.end_line + 1));
    assert_eq!(sp.lines(), 5);
}

#[test]
fn fn_span_accepts_different_indentation_sam() {
    // Matching on the trimmed line is deliberate: rustfmt changing indentation must not break a round, while
    // a renamed or re-typed signature still must.
    let text = format!("fn x() {{\n    {BIN_SIG}\n}}\n");
    assert!(fn_span(&text, &format!("    {BIN_SIG}")).is_ok());
}

#[test]
fn fn_span_rejects_ambiguous_signature_sam() {
    let text = synth_source();
    let e = fn_span(&text, "pub fn dup() -> u32 { 0 }").unwrap_err();
    assert!(
        e.contains("2 times"),
        "the error must say how many matches it found, got: {e}"
    );
}

#[test]
fn fn_span_rejects_absent_signature_sam() {
    let text = synth_source();
    let e = fn_span(&text, "pub fn renamed_away() {").unwrap_err();
    assert!(e.contains("not found"), "got: {e}");
}

#[test]
fn fn_span_resolves_wrapped_signature_sam() {
    // rustfmt wraps a long parameter list so the brace lands on a later line than `fn`. The span must still
    // start at the signature line (where an anchor is matched) and end at the body's closing brace.
    let text = String::from(
        "pub fn wrapped(\n    a: usize,\n    b: &str,\n) -> usize {\n    a + b.len()\n}\n",
    );
    let sp = fn_span(&text, "pub fn wrapped(").expect("wrapped signature resolves");
    assert_eq!(
        sp.start_line, 1,
        "span starts at the fn line, not the brace line"
    );
    assert_eq!(sp.end_line, 6, "span ends at the body's closing brace");
    // The first line the round sees is the declaration line it was written against.
    assert_eq!(
        text.lines().nth(sp.start_line - 1).unwrap().trim(),
        "pub fn wrapped("
    );
}

#[test]
fn fn_span_wrapped_prototype_still_rejected_sam() {
    // A body-less prototype has no brace before the next function. The walk must stop rather than swallow the
    // following function's body; `fn` on the stop line is not a parameter, so the joined parse rejects it.
    let text = String::from("pub fn proto(a: usize) -> bool;\npub fn real() -> bool { true }\n");
    assert!(
        fn_span(&text, "pub fn proto(a: usize) -> bool;").is_err(),
        "a prototype with no body must not resolve to a span"
    );
}

#[test]
fn fn_span_works_on_the_real_file_sam() {
    // The synthetic cases prove the parser; this proves the parser still agrees with the file the sweeps
    // actually edit, including its char literals and doc-comment brace fences.
    let root = repo_root();
    let text = std::fs::read_to_string(root.join("fibmalloc-core/src/arena.rs"))
        .expect("arena.rs readable");
    let lines: Vec<&str> = text.lines().collect();
    for sig in catalogue::all()
        .iter()
        .flat_map(|r| r.targets.iter())
        .map(|t| t.sig)
    {
        let sp = fn_span(&text, sig)
            .unwrap_or_else(|e| panic!("scope {sig:?} must resolve in arena.rs: {e}"));
        assert_eq!(lines[sp.start_line - 1].trim(), sig.trim());
        assert!(
            lines[sp.end_line - 1].trim_start().starts_with('}'),
            "span for {sig:?} ends on line {} which reads {:?}",
            sp.end_line,
            lines[sp.end_line - 1]
        );
    }
}

#[test]
fn fn_span_resolves_real_wrapped_release_sam() {
    // ArenaState::release is wrapped (`) -> bool {` sits six lines below `pub fn release(`) and is the central
    // free dispatch. Before the widening it was out of reach of Body scoping; this pins that it resolves now
    // and that the span covers the whole body, not just to the brace line.
    let root = repo_root();
    let text = std::fs::read_to_string(root.join("fibmalloc-core/src/arena.rs"))
        .expect("arena.rs readable");
    let lines: Vec<&str> = text.lines().collect();
    let sp = fn_span(&text, "pub fn release(").expect("release resolves");
    assert_eq!(
        lines[sp.start_line - 1].trim(),
        "pub fn release(",
        "release signature line"
    );
    assert!(
        lines[sp.end_line - 1].trim_start().starts_with('}'),
        "release span ends on line {} reading {:?}",
        sp.end_line,
        lines[sp.end_line - 1]
    );
    assert!(
        sp.end_line > sp.start_line + 200,
        "release body is long, got {} lines",
        sp.lines()
    );
}

#[test]
fn span_between_orders_and_extends_sam() {
    let text = synth_source();
    let sp = span_between(&text, BIN_SIG, OTHER_SIG).expect("chain resolves");
    assert_eq!(sp.start_line, 6);
    // `other` closes on line 15, so a chain reaches past `bin`'s own close at line 10.
    assert_eq!(
        sp.end_line, 15,
        "a chain must reach past the first function's close"
    );
    let bad = span_between(&text, OTHER_SIG, BIN_SIG).unwrap_err();
    assert!(
        bad.contains("inverted"),
        "reversed order must be an error: {bad}"
    );
}

#[test]
fn is_code_line_excludes_prose_sam() {
    assert!(is_code_line("    let x = 1;"));
    assert!(is_code_line("        }"));
    assert!(!is_code_line("   "));
    assert!(!is_code_line("    // a comment"));
    assert!(!is_code_line("    /// a doc comment"));
    assert!(!is_code_line("    //! a module doc comment"));
    assert!(!is_code_line("    /* block */"));
    // Trailing prose on a code line is still a code line, which is what lets a harness edit
    // `return 0; // note` without treating the whole line as untouchable.
    assert!(is_code_line("    return 0; // note"));
}

// ---------------------------------------------------------------------------
// Engine: applying a mutant
// ---------------------------------------------------------------------------

#[test]
fn applies_substring_anchor_within_scope_sam() {
    let text = synth_source();
    let sp = fn_span(&text, BIN_SIG).unwrap();
    let m = Mutant::new("floor", "bin", "if size < 4 {", "if false {");
    let a = apply_in_span(&text, sp, &m).expect("applicable");
    assert_eq!(a.line, 8);
    assert!(a.text.contains("if false { return 0; }"));
    assert!(!a.text.contains("if size < 4 {"));
    assert_eq!(a.before.trim(), "if size < 4 { return 0; }");
    // Everything above and below the edited line is untouched, byte for byte.
    assert_eq!(a.text.lines().count(), text.lines().count());
}

#[test]
fn anchor_outside_scope_is_not_applied_sam() {
    // An anchor that only exists in another function must not be reachable from this scope. This is the
    // scoped-replacement property the first `str.replace` harnesses lacked, where a mutant aimed at `whole`
    // could be satisfied by an earlier identical token in `bin`.
    let text = synth_source();
    let sp = fn_span(&text, BIN_SIG).unwrap();
    let m = Mutant::new("not mine", "bin", "bin(1)", "bin(2)");
    let e = apply_in_span(&text, sp, &m).unwrap_err();
    assert!(e.contains("not found"), "got: {e}");
    // And the same anchor resolves against the scope that actually holds it.
    let sp2 = fn_span(&text, OTHER_SIG).unwrap();
    assert!(apply_in_span(&text, sp2, &m).is_ok());
}

#[test]
fn anchor_on_comment_line_is_refused_sam() {
    // Without this rule a mutant can be "killed" by editing the prose that describes the behaviour, and the
    // harness reports a survivor count that measures documentation quality.
    let text = "pub fn bin() {\n    /// bin(1) is small\n    let x = 1;\n}\n";
    let sp = fn_span(text, "pub fn bin() {").unwrap();
    let m = Mutant::new("doc edit", "bin", "bin(1) is small", "bin(9) is large");
    let e = apply_in_span(text, sp, &m).unwrap_err();
    assert!(
        e.contains("not found on a code line"),
        "an anchor that only appears in a doc comment must be refused: {e}"
    );
}

#[test]
fn anchor_in_a_trailing_comment_of_a_code_line_is_allowed_sam() {
    // The mirror of the rule above: the line is code, so the sweep may edit it. The retired scripts
    // relied on this to flip conditions that carry explanatory comments.
    let text = "pub fn c() {\n    return 0; // never small\n}\n";
    let sp = fn_span(text, "pub fn c() {").unwrap();
    let m = Mutant::new("trailing", "c", "// never small", "// now small");
    assert!(apply_in_span(text, sp, &m).is_ok());
}

#[test]
fn occurrence_index_selects_within_scope_sam() {
    // `evict` and `extent` both hold repeated anchors (`if found {`, `return 0;`) and the retired harnesses
    // disambiguated by occurrence. Occurrences must land on different lines, and an out-of-range occurrence
    // must say what it found, or a mutant silently measures the wrong branch.
    let text = "pub fn rep() {\n    let a = 1;\n    let a = 2;\n    let a = 3;\n}\n";
    let sp = fn_span(text, "pub fn rep() {").unwrap();
    for (occ, want) in [(0, "let a = 1;"), (1, "let a = 2;"), (2, "let a = 3;")] {
        let m = Mutant::new("x", "rep", "let a = ", "let b = ").occ(occ);
        let a = apply_in_span(text, sp, &m).unwrap_or_else(|e| panic!("occ {occ}: {e}"));
        assert_eq!(a.before.trim(), want, "occ {occ} hit the wrong line");
        assert_eq!(a.line, occ + 2);
    }
    let e = apply_in_span(
        text,
        sp,
        &Mutant::new("x", "rep", "let a = ", "let b = ").occ(3),
    )
    .unwrap_err();
    assert!(
        e.contains("found 3"),
        "the error must report the hit count: {e}"
    );
    assert!(e.contains("lines 2, 3, 4"), "and where they are: {e}");
}

#[test]
fn one_line_with_two_matches_counts_once_sam() {
    // Every scripted harness scanned per line (`for i in range(lo, hi+1) if old in lines[i]`), so a line
    // holding the token twice is one occurrence, not two. Matching the raw byte stream would double-count and
    // shift every later index, silently pointing mutants at the wrong line.
    let text = "pub fn two() {\n    let a = f() - g();\n    let b = f();\n}\n";
    let sp = fn_span(text, "pub fn two() {").unwrap();
    let m0 = Mutant::new("x", "two", "f()", "h()");
    assert_eq!(apply_in_span(text, sp, &m0).unwrap().line, 2);
    assert_eq!(apply_in_span(text, sp, &m0.occ(1)).unwrap().line, 3);
    assert!(
        apply_in_span(text, sp, &m0.occ(2)).is_err(),
        "line 2 contributed one hit, not two"
    );
}

#[test]
fn block_anchor_splices_bytes_sam() {
    // The U3a probe deleted a guard *with its line break* (`new` empty, `old` ending in `\n`). A line-based
    // rewrite would leave a blank line where the block edit left none, and a mutant that changes line counts
    // changes the spans of every mutant measured after it.
    let text = "pub fn g() {\n    if !r.listed {\n        return false;\n    }\n    do_work()\n}\n";
    let sp = fn_span(text, "pub fn g() {").unwrap();
    let m = Mutant::new(
        "drop guard",
        "g",
        "    if !r.listed {\n        return false;\n    }\n",
        "",
    );
    let a = apply_in_span(text, sp, &m).expect("applicable");
    assert_eq!(a.text, "pub fn g() {\n    do_work()\n}\n");
    assert_eq!(a.text.lines().count(), text.lines().count() - 3);
    assert_eq!(a.line, 2);
}

#[test]
fn block_anchor_cannot_reach_past_the_scope_sam() {
    // A block anchor is a byte splice, so without a window it could delete the gap between two functions and
    // the head of the next one's doc comment. The bytes below the closing-brace line are out of reach.
    let text = "pub fn a() {\n    x()\n}\n\n/// Doc for b.\npub fn b() { y() }\n";
    let sp = fn_span(text, "pub fn a() {").unwrap();
    let over = Mutant::new(
        "reach",
        "a",
        "    x()\n}\n\n/// Doc for b.",
        "    z()\n}\n\n/// Doc for b.",
    );
    assert!(
        apply_in_span(text, sp, &over).is_err(),
        "an anchor extending past the closing-brace line must be refused"
    );
    // The in-scope core of the same anchor is fine, which is the shape the generator trims it to.
    let core = Mutant::new("reach", "a", "    x()\n}", "    z()\n}");
    assert!(apply_in_span(text, sp, &core).is_ok());
}

#[test]
fn block_anchor_on_a_doc_line_is_refused_sam() {
    // The generator's `fit_anchor` trims a shared overhang for exactly this reason: U3a's M21 anchored through
    // part of the following doc comment. Trimming must land on a code line, and if it cannot, the mutant has to
    // be refused rather than paid for by editing prose.
    let text = "pub fn a() {\n    x()\n}\n\n/// Doc for b.\npub fn b() { y() }\n";
    let sp = fn_span(text, "pub fn a() {").unwrap();
    let doc = Mutant::new(
        "prose",
        "a",
        "\n/// Doc for b.\npub fn b() { y() }",
        "\n/// Doc for b.\npub fn b() { z() }",
    );
    assert!(apply_in_span(text, sp, &doc).is_err());
}

#[test]
fn empty_anchor_is_refused_sam() {
    // An empty `old` matches every byte position, which would make the "mutation" a no-op that always survives.
    let text = "pub fn e() {\n    x()\n}\n";
    let sp = fn_span(text, "pub fn e() {").unwrap();
    let m = Mutant::new("empty", "e", "", "y");
    assert!(apply_in_span(text, sp, &m).is_err());
}

#[test]
fn block_anchor_check_attributes_the_edited_code_line_sam() {
    // A block anchor begins with the newline that ends the previous line, so the byte offset of the match is not on
    // the line the mutant edits. The check has to name the edited line anyway, which is what makes a report readable
    // and what lets a check assert an anchor landed where its round claims.
    let text = "pub fn p() {\n    let v = 1;\n    let w = 2;\n}\n";
    let sp = fn_span(text, "pub fn p() {").unwrap();
    let old = "\n    let v = 1;";
    let new = "\n    let v = 2;";
    let fit = check_block_anchor(text, sp, old, new).expect("one code location");
    assert_eq!(fit.line, 2, "attributed past the leading newline separator");
    assert_eq!(fit.candidates, vec![2]);
    assert_eq!(fit.separator, 5, "the newline plus indent it skipped");
    assert_eq!(fit.old, old, "the checked anchor is returned unchanged");
    assert_eq!(
        fit.new, new,
        "the replacement is carried back for the caller's own diffing"
    );
}

#[test]
fn block_anchor_check_refuses_prose_absence_and_collisions_sam() {
    let text = "pub fn p() {\n    let v = 1;\n    // note: v is one\n    let w = 2;\n}\n";
    let sp = fn_span(text, "pub fn p() {").unwrap();
    // Only prose matches: refusing is the point, because a mutant paid for by rewriting a comment measures nothing
    // yet is still counted as measured. This is the U3a M21 shape, where the bytes that made an anchor unique
    // belonged to a doc line.
    let prose = check_block_anchor(
        text,
        sp,
        "    // note: v is one\n",
        "    // note: v is two\n",
    )
    .unwrap_err();
    assert!(prose.contains("prose"), "must name the reason: {prose}");
    // An anchor absent from the scope cannot be invented by trimming.
    let gone =
        check_block_anchor(text, sp, "\n    let z = 9;\n", "\n    let z = 8;\n").unwrap_err();
    assert!(gone.contains("not found"), "must say it is absent: {gone}");
    // Halves of unequal length are allowed, and that is a deliberate correction rather than a missing check:
    // U3a's M01 deletes the `!listed` idempotence guard outright with an empty replacement, so an equal-length rule
    // would reject a mutant the retired scripts ran. The sweep resolves every span once against the base text and
    // applies each mutant to that base, so a length change cannot misattribute the edited line.
    let grown = check_block_anchor(text, sp, "\n    let v = 1;", "\n    let v = 12;")
        .expect("a block anchor may change the region's length");
    assert_eq!(grown.line, 2);
    // A whole-block deletion, the actual U3a M01 shape.
    let del = "pub fn d() {\n    if !ok {\n        return false;\n    }\n    x()\n}\n";
    let dsp2 = fn_span(del, "pub fn d() {").unwrap();
    let fitted = check_block_anchor(del, dsp2, "    if !ok {\n        return false;\n    }", "")
        .unwrap_or_else(|e| panic!("a deleting block anchor must check out: {e}"));
    assert_eq!(
        fitted.line, 2,
        "the deleted block starts on its first body line"
    );
    // Ambiguous: both copies are code, and nothing separates them.
    let dup = "pub fn d() {\n    x()\n    x()\n}\n";
    let dsp = fn_span(dup, "pub fn d() {").unwrap();
    let e = check_block_anchor(dup, dsp, "x()", "y()").unwrap_err();
    assert!(e.contains("2 code lines"), "must count the collisions: {e}");
}

#[test]
fn a_span_outside_the_file_is_refused_sam() {
    let text = "pub fn s() {\n    x()\n}\n";
    let m = Mutant::new("m", "s", "x()", "y()");
    assert!(
        apply_in_span(
            text,
            Span {
                start_line: 1,
                end_line: 99
            },
            &m
        )
        .is_err()
    );
    assert!(
        apply_in_span(
            text,
            Span {
                start_line: 0,
                end_line: 3
            },
            &m
        )
        .is_err()
    );
}

#[test]
fn apply_mutant_names_the_mutant_and_target_sam() {
    static FILES: &[FileSpec] = &[FileSpec {
        key: "arena",
        path: "src/arena.rs",
    }];
    static TARGETS: &[Target] = &[Target::body("bin", 0, BIN_SIG)];
    static MUTANTS: &[Mutant] = &[Mutant::new("orphan", "nonexistent", BIN_SIG, BIN_SIG)];
    let round = synth_round("synth", FILES, TARGETS, MUTANTS, Classify::Runtime, None);
    let view = round.select_targets(&[]);
    let e = apply_mutant(&view, &synth_source(), &MUTANTS[0]).unwrap_err();
    assert!(
        e.contains("nonexistent"),
        "the error must name the mutant's target: {e}"
    );
    // A mutant whose target exists but whose anchor moved is attributable too.
    let moved = Mutant::new("moved", "bin", "if size < 99 {", "if false {");
    let e2 = apply_mutant(&view, &synth_source(), &moved).unwrap_err();
    assert!(
        e2.contains("if size < 99 {"),
        "the error must quote the anchor: {e2}"
    );
}

// ---------------------------------------------------------------------------
// Engine: classifying a run
// ---------------------------------------------------------------------------

const PASSED: &str =
    "running 12 tests\ntest result: ok. 12 passed; 0 failed; 0 ignored; measured\n";
const FAILED: &str =
    "running 12 tests\ntest alpha ... FAILED\ntest result: FAILED. 9 passed; 3 failed\n";
const VACUOUS: &str = "running 0 tests\ntest result: ok. 0 passed; 0 failed; 0 ignored; measured\n";
const PANIC: &str = "running 12 tests\ntest beta ...\nthread 'beta' panicked at src/arena.rs:680:13:\n\
                     index out of bounds: the len is 0 but the index is 4\n";
const SIGNAL: &str = "running 12 tests\nsignal: 11 (SIGSEGV), core dumped, Core Dumped\n";
const COMPILE: &str = "error[E0308]: mismatched types\n  --> src/arena.rs:681:17\n\
                       error: could not compile `fibmalloc-core` (lib test) due to 1 previous error\n";
const CONST_ERR: &str = "error[E0015]: cannot call non-const fn in constants\n\
                         --> fibmalloc-core/src/arena_test.rs:440:19\n";
const NOTCONST_ERR: &str = "error[E0015]: cannot use a non-const fn\n\
                            --> fibmalloc-core/src/arena.rs:4030:13\n";
/// Captured verbatim (message text, not whitespace) from `cargo +nightly miri test` on
/// `uc10_zeroed_miri_control_sam.rs` under `miri 0.1.0 (bd0fb336e8 2026-12-21)`, 2026-12-24 19:01Z. The shape
/// that matters is that a miri UB report prints `error:` lines with **no** `test result:` summary, because the
/// interpreter aborts the process before libtest finishes the run.
const MIRI_ABORT: &str = "running 1 test\ntest null_write_of_nonzero_length_is_diagnosed ... \
                          error: Undefined Behavior: memory access failed: attempting to access 1 byte, \
                          but got null pointer\n  --> fibmalloc-core/tests/uc10_zeroed_miri_control_sam.rs:56:18\
                          \nerror: aborting due to 1 previous error\n\
                          error: test failed, to rerun pass `-p fibmalloc-core --test uc10_zeroed_miri_control_sam`\n";

/// A run whose test binary died *and* whose build then failed: cargo prints its build banner, and because the
/// process aborted there is no `test result:` summary and no `error[E####]` code. The message text is
/// representative of cargo's wording rather than a captured transcript; what the fixture has to get right is the
/// markers the classifier reads, and it has exactly one crash marker, one banner, no summary, and no code.
const PANIC_AND_BUILD_BANNER: &str = "running 3 tests\ntest arena::arena_test::resize_grow_by_one_past_a_full_grant ... \n\
                                      thread 'main' panicked at library/core/src/panicking.rs:219:5:\n\
                                      memory allocation of 18446744073709551615 bytes failed\n\
                                      error: test failed, to rerun pass `-p fibmalloc-core --lib`\n\
                                      error: could not compile `fibmalloc-core` (lib test)\n";

#[test]
fn a_miri_ub_abort_classifies_as_a_kill_not_invalid_sam() {
    // This is what makes "add a miri round" a data change rather than a futility. A miri report has no
    // `test result:` line, so the summary path cannot see it, and `compile_re()` matches a bare `^error`, which
    // is the branch that would otherwise file a genuine kill as a compile failure. It has to land on the crash
    // arm instead: `crashed && !build_failed && codes.is_empty()`, where `build_failed` is cargo's build-failure
    // banner and `codes` are `error[E####]` numbers - a miri report has neither, because the
    // program compiled and then aborted at interpretation.
    let (s, d) = classify_output(MIRI_ABORT, Classify::Runtime, Labels::default());
    assert_eq!(s, Status::KilledRuntime, "detail was: {d}");
    assert!(d.contains("aborted"), "detail should say aborted: {d}");
    // And it must not be mistaken for a mutant that cannot be written.
    assert_ne!(
        classify_output(MIRI_ABORT, Classify::Runtime, Labels::default()).0,
        Status::Invalid
    );
}

#[test]
fn a_crash_alongside_the_build_banner_is_not_credited_as_a_kill_sam() {
    // The other half of `a_miri_ub_abort_classifies_as_a_kill_not_invalid_sam`. A run that both crashed and
    // printed cargo's build-failure banner is ambiguous about what the mutant proved: the process died, but the
    // build also refused, so no battery ever reported. That is INVALID, not a runtime kill, because crediting it
    // would let a row close on a run that measured nothing.
    //
    // The distinction rests on one literal in `classify_output`: `build_failed` is cargo's `could not compile`
    // banner specifically, *not* `compile_re().is_match`. Delete the literal and this run flips to a credited
    // KilledRuntime while the miri fixture keeps passing, which is why both cases are pinned and not one.
    let (s, d) = classify_output(PANIC_AND_BUILD_BANNER, Classify::Runtime, Labels::default());
    assert_eq!(
        s,
        Status::Invalid,
        "a crash plus a build failure measured nothing: {s:?} / {d}"
    );

    // With the `[compile]` label the same output is the designed kill, because the edit's illegality is exactly
    // what was predicted. This pins the ordering too: the label is consulted before the crash tie-break.
    let lab = Labels {
        equiv: false,
        compile: true,
        hangs: false,
    };
    let (s2, _) = classify_output(PANIC_AND_BUILD_BANNER, Classify::Runtime, lab);
    assert_eq!(
        s2,
        Status::KilledCompile,
        "labelled, the build banner is the answer, not a gap"
    );

    // And the shape stays distinguishable from a genuine abort: same crash markers, no banner, and that one
    // *is* a credited kill.
    let (s3, _) = classify_output(MIRI_ABORT, Classify::Runtime, Labels::default());
    assert_eq!(
        s3,
        Status::KilledRuntime,
        "without the banner the identical crash markers stay a credited kill"
    );
}

#[test]
fn a_miri_summary_line_still_reads_as_survived_sam() {
    // The other half of the same fact: the tier's baseline prints a normal summary (`1 passed; 0 failed`), and a
    // surviving mutant under miri looks exactly like that. Without this, a miri round could not tell "interpreter
    // agrees" from "interpreter never ran".
    let ok = "running 1 test\ntest zeroed_null_answer_writes_through_no_pointer ... ok\n\
              test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n";
    assert_eq!(
        classify_output(ok, Classify::Runtime, Labels::default()).0,
        Status::Survived
    );
}

#[test]
fn a_target_that_died_without_a_summary_is_not_a_survivor_sam() {
    // Captured shape from the 2026-12-24 release facade sweep, `null grant reported as a block`. cargo runs
    // several test binaries; one of them segfaulted before libtest could print its summary, so the output has
    // clean `ok` summaries from the earlier binaries and then cargo's own failure statement. The classifier used
    // to sum only what it could see and report `tests ran, 4 ok` - a survivor for a mutant that had in fact
    // killed the run, with cargo exiting 101. This is the false-survivor direction of the same bug that filed a
    // segfaulting core mutant as `BAD-MUT vacuous run`: a partial set of summaries read as the whole result.
    let aborted_target = "running 4 tests\n....\n\
        test result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 18 filtered out; finished in 0.00s\n\
        running 0 tests\n\
        test result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 0.00s\n\
        running 1 test\n\
        error: test failed, to rerun pass `-p fibmalloc --test facade_surface_sam`\n\
        Caused by:\n\
        process didn't exit successfully: `facade_surface_sam-9b1c (\"signal: 11\", SIGSEGV: invalid memory reference)`\n";
    let (s, d) = classify_output(aborted_target, Classify::Runtime, Labels::default());
    assert_eq!(
        s,
        Status::KilledRuntime,
        "a run cargo declared failed cannot be graded clean; detail was: {d}"
    );
    assert!(
        d.contains("without a summary"),
        "the row has to say the kill came from an aborted target, not from a counted failure: {d}"
    );
    // And a baseline carrying the same text must not be called clean, or masking would credit the mutant with a
    // failure the unmutated tree already had.
    let (bs, _) = classify_output(aborted_target, Classify::Runtime, Labels::default());
    assert_ne!(bs, Status::Survived);
}

#[test]
fn a_clean_multi_target_run_still_survives_sam() {
    // The other half: the fix must not turn every multi-binary run into a kill. Transcribed from the unmutated
    // release baseline for the same filters on 2026-12-24 - ten target summaries, 4+0+0+0+1+1+0+6+1+0 = 13
    // passed, and no cargo failure statement. The same 13 is what the sweep's `grant extent assertion reversed`
    // row reported, and that row was a genuine survivor rather than a truncated read: reversing a
    // `debug_assert!` comparison cannot fail a release build, because the assertion is not compiled into it, so
    // every target ran to completion.
    let clean = "running 4 tests\ntest result: ok. 4 passed; 0 failed; 0 ignored; 0 measured; 18 filtered out; finished in 0.00s\n\
                 running 0 tests\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 0.00s\n\
                 running 0 tests\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 10 filtered out; finished in 0.00s\n\
                 running 0 tests\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 5 filtered out; finished in 0.00s\n\
                 running 1 test\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 7 filtered out; finished in 0.00s\n\
                 running 1 test\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 8 filtered out; finished in 0.00s\n\
                 running 0 tests\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 2 filtered out; finished in 0.00s\n\
                 running 6 tests\ntest result: ok. 6 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.02s\n\
                 running 1 test\ntest result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n\
                 running 0 tests\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.00s\n";
    let (s, d) = classify_output(clean, Classify::Runtime, Labels::default());
    assert_eq!(s, Status::Survived, "detail was: {d}");
    assert!(d.contains("13 ok"), "sums every target that reported: {d}");
}

#[test]
fn a_battery_printing_cargo_wording_does_not_fabricate_a_kill_sam() {
    // The markers are anchored at line start on purpose. A check test that echoes cargo output inside a passing
    // run's stdout must not read as an aborted target, or the classifier would manufacture kills from prose.
    let quoted = "running 2 tests\ntest echoes_cargo_wording ... ok\n\
                  note: captured report said: error: test failed, to rerun pass `-p fibmalloc --test x`\n\
                  test result: ok. 2 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n";
    assert_eq!(
        classify_output(quoted, Classify::Runtime, Labels::default()).0,
        Status::Survived,
        "an indented mention inside a test's own output is not cargo's failure line"
    );
}

#[test]
fn classifies_pass_fail_and_panic_sam() {
    let l = Labels::default();
    assert_eq!(
        classify_output(PASSED, Classify::Runtime, l).0,
        Status::Survived
    );
    assert_eq!(
        classify_output(FAILED, Classify::Runtime, l).0,
        Status::KilledRuntime
    );
    // A panic with no summary is a kill, not an invalid mutant. Whether the edit compiled is the only question
    // that separates the two, and a panic proves it compiled. Scoring UB crashes as BAD-MUT would have thrown
    // away the extent round's most interesting kills.
    assert_eq!(
        classify_output(PANIC, Classify::Runtime, l).0,
        Status::KilledRuntime
    );
    assert_eq!(
        classify_output(SIGNAL, Classify::Runtime, l).0,
        Status::KilledRuntime
    );
    // And the detail says so, rather than just "invalid".
    assert!(
        classify_output(PANIC, Classify::Runtime, l)
            .1
            .contains("aborted")
    );
}

#[test]
fn a_summary_line_beats_a_crash_marker_sam() {
    // A failing test prints both. The summary is the stronger evidence, so the ordering in `classify_output`
    // matters and is what this pins.
    let both = format!("{FAILED}thread 'alpha' panicked at src/arena.rs:1:1:\n");
    let (s, d) = classify_output(&both, Classify::Runtime, Labels::default());
    assert_eq!(s, Status::KilledRuntime);
    assert!(d.contains("alpha"), "should name the failing test: {d}");
}

#[test]
fn classifies_vacuous_run_as_invalid_sam() {
    // `0 passed` used to be scored SURVIVED, which is a green harness that measured nothing.
    let (s, d) = classify_output(VACUOUS, Classify::Runtime, Labels::default());
    assert_eq!(s, Status::Invalid);
    assert!(d.contains("vacuous"), "detail should say why: {d}");
}

#[test]
fn unlabelled_compile_failure_is_invalid_not_a_kill_sam() {
    // The mutant is not a mutant if the edit cannot be written. Counting it as a kill would let a typo in the
    // catalogue masquerade as test coverage.
    let (s, _) = classify_output(COMPILE, Classify::Runtime, Labels::default());
    assert_eq!(s, Status::Invalid);
    // The same failure with the `[compile]` label is the designed outcome: the port cannot express the mistake.
    let lab = Labels {
        equiv: false,
        compile: true,
        // Not a hang witness. An unlabelled mutant whose run hits the bound has to stay TIMED-OUT (an
        // unmeasured row), which is the half of the `hangs` rule this fixture keeps on the negative side.
        hangs: false,
    };
    let (s2, d2) = classify_output(COMPILE, Classify::WithCompile, lab);
    assert_eq!(s2, Status::KilledCompile);
    assert!(
        d2.contains("type system"),
        "detail should explain the mechanism: {d2}"
    );
    assert!(d2.contains("E0308"), "and quote the error code: {d2}");
}

#[test]
fn const_aware_splits_by_diagnostic_file_sam() {
    let l = Labels::default();
    let (c, _) = classify_output(CONST_ERR, Classify::ConstAware, l);
    assert_eq!(c, Status::KilledConst, "arena_test.rs is the const oracle");
    let (n, _) = classify_output(NOTCONST_ERR, Classify::ConstAware, l);
    assert_eq!(
        n,
        Status::KilledNotConst,
        "arena.rs is the body not being const-callable"
    );
    // An error with no file attribution cannot be assigned to a mechanism.
    let (u, d) = classify_output(
        "error[E0004]: non-exhaustive patterns\n",
        Classify::ConstAware,
        l,
    );
    assert_eq!(u, Status::Invalid);
    assert!(d.contains("no diagnostic file"), "got: {d}");
}

#[test]
fn classifies_unparseable_output_as_invalid_sam() {
    // Silence is not a pass. A runner that died before building anything has to show up as a bad measurement.
    assert_eq!(
        classify_output("", Classify::Runtime, Labels::default()).0,
        Status::Invalid
    );
    assert_eq!(
        classify_output(
            "warning: unused variable: x\n",
            Classify::Runtime,
            Labels::default()
        )
        .0,
        Status::Invalid
    );
}

#[test]
fn failing_tests_names_the_ones_that_bit_sam() {
    assert_eq!(failing_tests(FAILED), vec!["alpha".to_string()]);
    assert!(failing_tests(PASSED).is_empty());
}

#[test]
fn status_labels_match_the_retired_harnesses_sam() {
    // Historical numbers must be readable against new ones, so the column labels are part of the contract.
    let all = [
        Status::KilledRuntime,
        Status::KilledCompile,
        Status::KilledConst,
        Status::KilledNotConst,
        Status::Survived,
        Status::Invalid,
    ];
    let labels: Vec<&str> = all.iter().map(|s| s.label()).collect();
    assert_eq!(
        labels,
        vec![
            "KILLED-RUNTIME",
            "KILLED-COMPILE",
            "KILLED-CONST",
            "KILLED-NOTCONST",
            "SURVIVED",
            "BAD-MUT"
        ]
    );
    for s in all {
        assert_eq!(s.to_string(), s.label());
        assert_eq!(
            s.is_kill(),
            !matches!(s, Status::Survived | Status::Invalid)
        );
    }
    // KILL is not a status of its own; every kill keeps the mechanism that produced it.
    assert_eq!(Status::KilledRuntime.label(), "KILLED-RUNTIME");
}

// ---------------------------------------------------------------------------
// Engine: restore guarantees
// ---------------------------------------------------------------------------

/// Scratch dir unique per caller, because the harness runs tests in parallel and a shared path would mean one
/// test's file is visible to another's.
fn scratch_sam(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!(
        "mutate-sam-{}-{}-{}",
        std::process::id(),
        tag,
        unique_sam()
    ));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).expect("scratch dir");
    d
}

fn unique_sam() -> u64 {
    use std::hash::{BuildHasher, Hasher};
    std::collections::hash_map::RandomState::new()
        .build_hasher()
        .finish()
}

#[test]
fn guard_restores_and_verifies_bytes_sam() {
    let dir = scratch_sam("guard");
    let path = dir.join("f.rs");
    let original = "fn a() { 1 }\n";
    std::fs::write(&path, original).unwrap();
    let state;
    {
        let mut g = FileGuard::capture(&path).unwrap();
        state = g.state();
        g.write("fn a() { 2 }\n").unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "fn a() { 2 }\n");
        assert!(!g.is_clean());
        assert_eq!(g.base_text().unwrap(), original);
    } // drop restores
    assert_eq!(std::fs::read_to_string(&path).unwrap(), original);
    assert!(
        state.verified(),
        "restored bytes must be checked, not assumed"
    );
    assert!(state.failures().is_empty(), "{:?}", state.failures());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn guard_rewrites_after_another_writer_clobbers_it_sam() {
    // The realistic hazard: a concurrent sweep writes the same file mid-run. `is_clean` re-reads from disk
    // rather than trusting the guard's own last write, and drop restores the original, so a number produced
    // against a clobbered file cannot silently ship.
    let dir = scratch_sam("clobber");
    let path = dir.join("f.rs");
    std::fs::write(&path, "original\n").unwrap();
    {
        let g = FileGuard::capture(&path).unwrap();
        std::fs::write(&path, "someone else\n").unwrap();
        assert!(
            !g.is_clean(),
            "a file changed under the guard must not look clean"
        );
        let state = g.state();
        // Nothing has been written back yet, so there is no restoration to have verified. A guard that reported
        // itself verified before restoring would let a sweep claim a clean tree it had not produced.
        assert!(
            !state.verified(),
            "verification belongs to a restore, not to a capture"
        );
        assert!(
            state.failures().is_empty(),
            "a clobber is not a restore failure"
        );
    }
    assert_eq!(std::fs::read_to_string(&path).unwrap(), "original\n");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn guard_records_a_failure_when_restore_is_impossible_sam() {
    let dir = scratch_sam("unrestorable");
    let path = dir.join("f.rs");
    std::fs::write(&path, "original\n").unwrap();
    let state;
    {
        let g = FileGuard::capture(&path).unwrap();
        state = g.state();
        // Remove the directory so the restore's write cannot succeed.
        std::fs::remove_dir_all(&dir).unwrap();
        drop(g);
    }
    assert!(!state.verified());
    assert!(
        state.failures().iter().any(|f| f.contains("f.rs")),
        "the failure must name the file: {:?}",
        state.failures()
    );
}

#[test]
fn session_restores_every_file_it_touched_sam() {
    static FILES: &[FileSpec] = &[
        FileSpec {
            key: "arena",
            path: "src/arena.rs",
        },
        FileSpec {
            key: "test",
            path: "src/arena_test.rs",
        },
    ];
    static TARGETS: &[Target] = &[
        Target::body("bin", 0, BIN_SIG),
        Target::body("test", 1, "fn main() {"),
    ];
    static MUTANTS: &[Mutant] = &[Mutant::new("m", "bin", "if size < 4 {", "if false {")];
    let dir = write_synth_tree("session");
    let a = dir.join("src").join("arena.rs");
    let t = dir.join("src").join("arena_test.rs");
    let abefore = std::fs::read_to_string(&a).unwrap();
    let tbefore = std::fs::read_to_string(&t).unwrap();
    {
        let round = synth_round("synth", FILES, TARGETS, MUTANTS, Classify::Runtime, None);
        let view = round.select_targets(&[]);
        let mut s = Session::open(&view, &dir).unwrap();
        s.write(0, "mutated\n").unwrap();
        s.write(1, "mutated too\n").unwrap();
        assert_eq!(std::fs::read_to_string(&a).unwrap(), "mutated\n");
        assert!(!s.is_clean());
        assert_eq!(s.touched(), vec![0, 1]);
        assert_eq!(s.base_text(0), abefore);
        s.restore(0).unwrap();
        assert_eq!(std::fs::read_to_string(&a).unwrap(), abefore);
        // drop must still restore the file that was never explicitly restored.
    }
    assert_eq!(std::fs::read_to_string(&a).unwrap(), abefore);
    assert_eq!(std::fs::read_to_string(&t).unwrap(), tbefore);
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// Engine: sweep loop mechanics, with a scripted backend
// ---------------------------------------------------------------------------

/// A temp tree holding the synthetic source, so loop mechanics can be proven without touching the repository:
/// a sweep writes its files, and the real ones must stay untouched by a unit test.
fn write_synth_tree(tag: &str) -> PathBuf {
    let dir = scratch_sam(tag);
    std::fs::create_dir_all(dir.join("src")).unwrap();
    std::fs::write(dir.join("src").join("arena.rs"), synth_source()).unwrap();
    std::fs::write(
        dir.join("src").join("arena_test.rs"),
        "// tests\n    const ORACLE: u32 = bin(8);\n    fn main() {\n        let x = 1;\n    }\n",
    )
    .unwrap();
    dir
}

fn synth_round(
    name: &'static str,
    files: &'static [FileSpec],
    targets: &'static [Target],
    mutants: &'static [Mutant],
    classify: Classify,
    neuter: Option<Neuter>,
) -> Round {
    Round {
        name,
        files,
        targets,
        filters: &["bin_"],
        classify,
        neuter,
        mutants,
    }
}

const SWEEP_FILES: &[FileSpec] = &[
    FileSpec {
        key: "arena",
        path: "src/arena.rs",
    },
    FileSpec {
        key: "test",
        path: "src/arena_test.rs",
    },
];
const SWEEP_TARGETS: &[Target] = &[
    Target::body("bin", 0, BIN_SIG),
    Target::body("test", 1, "fn main() {"),
];
/// Three mutants chosen so each row exercises a different path: a kill, an unlabelled survivor (a gap), and a
/// survivor whose anchor is a substring of another's, which is how a scoped harness is told apart from a
/// `str.replace` that edits the first match anywhere.
const SWEEP_MUTANTS: &[Mutant] = &[
    Mutant::new("kill me", "bin", "if size < 4 {", "if false {"),
    Mutant::new("survives", "bin", "f(size)", "f(size + 0)"),
    Mutant::new("gap", "bin", "let f = |x: usize|", "let f = |y: usize|"),
];

/// One mutant labelled `[hangs]`, so the hang-grading paths can be driven without a live child. `Copy` mutants
/// let a fixture build a labelled variant of an existing anchor rather than inventing a second anchor that might
/// not exist in `SWEEP_FILES`.
const HANG_MUTANTS: &[Mutant] = &[Mutant::new("survives", "bin", "f(size)", "f(size + 0)").hangs()];

/// The same edit with no label: the identical observation ("the run did not finish") that must grade the other
/// way. Keeping the anchor identical between the two tables is the point, because it makes the label the only
/// variable the test is measuring.
const SURPRISE_MUTANTS: &[Mutant] = &[Mutant::new("survives", "bin", "f(size)", "f(size + 0)")];

fn sweep_round() -> Round {
    synth_round(
        "synth",
        SWEEP_FILES,
        SWEEP_TARGETS,
        SWEEP_MUTANTS,
        Classify::Runtime,
        None,
    )
}

#[test]
fn sweep_classifies_writes_runs_and_restores_sam() {
    let dir = write_synth_tree("sweep");
    let before = std::fs::read_to_string(dir.join("src").join("arena.rs")).unwrap();
    let round = sweep_round();
    let view: RoundView<'_> = round.select_targets(&[]);
    // Mutant 1 fails a test, mutants 2 and 3 pass without a label, so they are gaps.
    let mut backend = Scripted::new(&[FAILED, PASSED, PASSED]);
    let report: Report = sweep(&view, &dir, &SweepOptions::default(), &mut backend);

    assert_eq!(report.total, 3);
    assert_eq!(report.killed, 1, "{}", report.text());
    assert_eq!(report.survived, 2);
    assert_eq!(report.invalid, 0);
    assert_eq!(report.gaps, vec!["survives".to_string(), "gap".to_string()]);
    assert!(report.restored);
    assert_eq!(
        std::fs::read_to_string(dir.join("src").join("arena.rs")).unwrap(),
        before,
        "the tree must be byte-identical after a sweep"
    );
    // One run per mutant, each with the round's filters, and no shell in the argument list.
    assert_eq!(backend.calls.len(), 3);
    assert_eq!(backend.calls[0], vec!["bin_".to_string()]);
    assert_eq!(
        report.summary_line(),
        "killed=1 survived=2 bad=0 skipped=0 restored=yes"
    );
    assert_eq!(report.equivalence_line(), "equivalences asserted: 0");
    assert_eq!(
        report.kill_path_line(),
        "kill paths: KILLED-RUNTIME=1 SURVIVED=2"
    );
    assert_eq!(
        report.rows[0].line,
        Some(8),
        "the row records the edited line"
    );
    assert_eq!(report.rows[0].detail, "3 test(s) failed: alpha");
    // `passes()` is false because an unlabelled survivor is a finding about the battery.
    assert!(!report.passes());
    let text = report.text();
    assert!(text.contains("GAP"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn baseline_mask_moves_only_pre_existing_failures_out_of_the_kill_sam() {
    // The rule the retired harnesses never had: a mutant is killed by tests the unmutated tree passed. This pins
    // all four quadrants so a future edit cannot quietly widen the mask into a survivor factory.
    let b = Baseline {
        failing: vec!["alpha".into()],
        unclean: true,
        crashed: false,
        unusable: false,
        timed_out: false,
        // The masking rule does not read the baseline's wall-clock; it only exists so `sweep` can derive the
        // mutant bound from a real measurement.
        elapsed_secs: 0,
    };
    // Only the pre-existing test failed: not a kill, and not a survivor either.
    let one_old = "test alpha ... FAILED\ntest result: FAILED. 9 passed; 1 failed\n";
    let (s, fresh, masked) = mask_against_baseline(&b, Status::KilledRuntime, one_old);
    assert_eq!(
        s,
        Status::Masked,
        "a failure the baseline already had proves nothing about the mutant"
    );
    assert!(fresh.is_empty());
    assert_eq!(masked, vec!["alpha".to_string()]);
    // One pre-existing plus one new: still a genuine kill, attributed to the new test alone.
    let mixed =
        "test alpha ... FAILED\ntest beta ... FAILED\ntest result: FAILED. 8 passed; 2 failed\n";
    let (s, fresh, masked) = mask_against_baseline(&b, Status::KilledRuntime, mixed);
    assert_eq!(s, Status::KilledRuntime, "a new failure is still a kill");
    assert_eq!(fresh, vec!["beta".to_string()]);
    assert_eq!(masked, vec!["alpha".to_string()]);
    // A crash the baseline did not have outranks the mask, because silently grading a newly crashing mutant as
    // unmeasured is the worse direction of error.
    let crashed_now = "test alpha ... FAILED\nthread 'beta' panicked at src/arena.rs:1:1\n";
    let (s, _, _) = mask_against_baseline(&b, Status::KilledRuntime, crashed_now);
    assert_eq!(
        s,
        Status::KilledRuntime,
        "a new crash is a kill even beside an old FAILED line"
    );
    // A compile kill is never maskable: the baseline compiled, so the edit is what broke the build.
    let compile = "error[E0308]: mismatched types\n--> src/arena.rs:681:17\n";
    let (s, _, _) = mask_against_baseline(&b, Status::KilledCompile, compile);
    assert_eq!(
        s,
        Status::KilledCompile,
        "compile failures belong to the mutant"
    );
    // With no pre-existing failure the mask is inert and keeps the classifier's own text.
    let clean = Baseline::default();
    let (s, fresh, masked) = mask_against_baseline(&clean, Status::KilledRuntime, mixed);
    assert_eq!(s, Status::KilledRuntime);
    assert!(
        fresh.is_empty() && masked.is_empty(),
        "nothing to attribute"
    );
    let (s, _, _) = mask_against_baseline(&clean, Status::Survived, PASSED);
    assert_eq!(s, Status::Survived);
}

#[test]
fn annotated_failure_lines_are_not_invisible_to_the_name_list_sam() {
    // A `#[should_panic]` test that fails prints `test NAME - should panic ... FAILED`, with the annotation in a
    // slot between the name and the dots. The count of failures comes from the `test result:` summary while the
    // names come from the per-test lines, so skipping the annotated shape made one row claim `30 test(s) failed`
    // and then list 29 names. Captured shape reproduced from a hand-applied `owner guard always refuses`.
    const ANNOTATED: &str = "running 12 tests\n\
        test plain_one ... FAILED\n\
        test annotated_one - should panic ... FAILED\n\
        test annotated_ok - should panic ... ok\n\
        test skipped_one - should panic ... ignored\n\
        test result: FAILED. 8 passed; 2 failed; 1 ignored; measured\n";
    let names = failing_tests(ANNOTATED);
    assert_eq!(
        names,
        vec!["plain_one".to_string(), "annotated_one".to_string()],
        "the annotated FAILED line must be listed, and neither an annotated pass nor an ignore"
    );

    // The slot is delimited by the newline rather than by a dot, because a reason carrying a period must not
    // reintroduce the blind spot. Verified shape: libtest prints the ignore reason AFTER the status
    // (`test NAME ... ignored, reason. with a period`), so it never lands on a FAILED line; `should panic` is the
    // annotation that occupies the slot before the dots. The tolerant arm is still written to survive a period
    // there, so if libtest ever moves that text the name does not silently disappear again.
    assert_eq!(
        failing_tests(
            "test dotted_one - should panic. yes ... FAILED\ntest result: FAILED. 0 passed; 1 failed\n"
        ),
        vec!["dotted_one".to_string()],
        "annotation text containing a period still yields the bare name"
    );

    // The name must come back bare. `mask_against_baseline` matches names against the baseline by equality, so
    // returning `annotated_one - should panic` would never line up with the same test on either side.
    assert!(
        failing_tests(ANNOTATED)
            .iter()
            .all(|n| !n.contains("should panic") && !n.contains("...")),
        "the annotation is not part of the test path"
    );

    // A dirty baseline is where an invisible annotated failure could change a verdict rather than just a detail
    // string: the annotated mutant failure is absent from `fresh`, the plain one is covered, and an empty `fresh`
    // means MASKED, which `is_kill` does not count. With the annotated line visible the same input stays a kill.
    let dirty = Baseline {
        failing: vec!["plain_one".to_string()],
        ..Baseline::default()
    };
    let (status, fresh, masked) = mask_against_baseline(&dirty, Status::KilledRuntime, ANNOTATED);
    assert_eq!(
        status,
        Status::KilledRuntime,
        "a new annotated failure is a kill, not a masked pre-existing one"
    );
    assert_eq!(fresh, vec!["annotated_one".to_string()]);
    assert_eq!(masked, vec!["plain_one".to_string()]);
}

#[test]
fn sweep_with_baseline_reports_pre_existing_failures_instead_of_killing_on_them_sam() {
    // End to end through the loop: call 1 is the baseline, so the canned sequence shifts by one. With every
    // mutant run failing only `alpha`, a no-baseline sweep would report a fully killed round while the round
    // actually measured nothing.
    let dir = write_synth_tree("baseline");
    let round = sweep_round();
    let view: RoundView<'_> = round.select_targets(&[]);
    let mut backend = Scripted::new(&[FAILED, FAILED, FAILED, FAILED]);
    let opts = SweepOptions {
        baseline: true,
        ..Default::default()
    };
    let report: Report = sweep(&view, &dir, &opts, &mut backend);

    assert_eq!(
        backend.calls.len(),
        4,
        "one baseline run plus one per mutant"
    );
    assert_eq!(
        report.killed, 0,
        "a pre-existing failure cannot be credited to any mutant"
    );
    assert_eq!(report.survived, 0, "masked is not survived");
    assert_eq!(report.masked, 3, "{}", report.text());
    assert_eq!(report.pre_existing, vec!["alpha".to_string()]);
    assert_eq!(
        report.gaps,
        Vec::<String>::new(),
        "an unmeasured mutant is not a battery gap"
    );
    assert_eq!(
        report.equivalences.len(),
        0,
        "a masked run asserts no equivalence"
    );
    assert!(
        !report.passes(),
        "a round that measured nothing must not read as clean"
    );
    assert!(report.restored, "the baseline run writes nothing");
    let text = report.text();
    assert!(text.contains("baseline: KILLED-RUNTIME"), "{text}");
    assert!(text.contains("MASKED"), "{text}");
    assert!(text.contains("needs attention"), "{text}");
    assert!(
        text.contains("MASKED=3"),
        "kill paths must tally the bucket: {text}"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sweep_without_baseline_reproduces_the_retired_arithmetic_sam() {
    // The escape hatch has to be real: with `baseline: false` the numbers match what the retired scripts printed
    // for the same evidence, including the false kills. That is exactly why the flag defaults to on.
    let dir = write_synth_tree("nobaseline");
    let round = sweep_round();
    let view: RoundView<'_> = round.select_targets(&[]);
    let mut backend = Scripted::new(&[FAILED, FAILED, FAILED]);
    let report = sweep(&view, &dir, &SweepOptions::default(), &mut backend);
    assert_eq!(backend.calls.len(), 3, "no extra baseline call");
    assert_eq!(
        report.killed, 3,
        "the retired harnesses would call all three killed"
    );
    assert_eq!(report.masked, 0);
    assert!(
        report.baseline_line().is_empty(),
        "an omitted baseline prints no line"
    );
    assert!(
        report.summary_line() == "killed=3 survived=0 bad=0 skipped=0 restored=yes",
        "{}",
        report.summary_line()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sweep_with_clean_baseline_still_kills_normally_sam() {
    // The common case must be untouched: a green baseline means every runtime failure is the mutant's, and the
    // baseline line still prints so a reader knows the check ran.
    let dir = write_synth_tree("cleanbase");
    let round = sweep_round();
    let view: RoundView<'_> = round.select_targets(&[]);
    // PASSED, then FAILED for mutant 1, PASSED for the other two.
    let mut backend = Scripted::new(&[PASSED, FAILED, PASSED, PASSED]);
    let opts = SweepOptions {
        baseline: true,
        ..Default::default()
    };
    let report = sweep(&view, &dir, &opts, &mut backend);
    assert_eq!(report.killed, 1, "{}", report.text());
    assert_eq!(report.survived, 2);
    assert_eq!(report.masked, 0);
    assert!(report.pre_existing.is_empty());
    assert!(
        report.baseline_line().contains("baseline: SURVIVED"),
        "{}",
        report.baseline_line()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sweep_with_an_unbuildable_baseline_runs_no_mutants_sam() {
    // If the tree cannot build, a sweep would report a compile kill for every mutant and read as a perfect score.
    // The baseline pass turns that into one invalid row and zero runs.
    let dir = write_synth_tree("redbase");
    let round = sweep_round();
    let view: RoundView<'_> = round.select_targets(&[]);
    let mut backend = Scripted::new(&[COMPILE]);
    let opts = SweepOptions {
        baseline: true,
        ..Default::default()
    };
    let report = sweep(&view, &dir, &opts, &mut backend);
    assert_eq!(
        backend.calls.len(),
        1,
        "no mutant may run against an unusable baseline"
    );
    assert_eq!(report.killed, 0);
    assert_eq!(report.invalid, 3, "{}", report.text());
    assert_eq!(report.rows.len(), 1, "one aggregate row");
    assert_eq!(report.rows[0].name, "baseline");
    assert!(report.restored, "nothing was written");
    assert!(
        report.baseline_note.contains("BAD-MUT"),
        "{}",
        report.baseline_note
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sweep_marks_unexpected_kill_of_an_equivalence_sam() {
    static MUTANTS: &[Mutant] =
        &[Mutant::new("claimed equal", "bin", "if size < 4 {", "if false {").equiv()];
    let dir = write_synth_tree("unexpected");
    let round = synth_round(
        "synth",
        SWEEP_FILES,
        SWEEP_TARGETS,
        MUTANTS,
        Classify::Runtime,
        None,
    );
    let view = round.select_targets(&[]);
    let mut backend = Scripted::new(&[FAILED]);
    let report = sweep(&view, &dir, &SweepOptions::default(), &mut backend);
    // A killed mutant labelled an equivalence means the claim stopped holding. It still counts as a kill, and
    // as a finding, because the label is a measurement about a profile rather than a licence to ignore the row.
    assert_eq!(report.killed, 1);
    assert_eq!(report.unexpected_kills, vec!["claimed equal".to_string()]);
    assert!(report.equivalences.is_empty());
    assert!(report.gaps.is_empty());
    assert!(!report.passes());
    assert!(
        report.rows[0].flag == "UNEXPECTED KILL",
        "flag was {:?}",
        report.rows[0].flag
    );
    assert!(report.text().contains("UNEXPECTED KILL"));
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sweep_counts_expected_equiv_survivor_as_asserted_not_a_gap_sam() {
    static MUTANTS: &[Mutant] =
        &[Mutant::new("equal here", "bin", "f(size)", "f(size + 0)").equiv()];
    let dir = write_synth_tree("asserted");
    let round = synth_round(
        "synth",
        SWEEP_FILES,
        SWEEP_TARGETS,
        MUTANTS,
        Classify::Runtime,
        None,
    );
    let view = round.select_targets(&[]);
    let mut backend = Scripted::new(&[PASSED]);
    let report = sweep(&view, &dir, &SweepOptions::default(), &mut backend);
    assert_eq!(report.equivalences, vec!["equal here".to_string()]);
    assert!(
        report.gaps.is_empty(),
        "a labelled survivor is an assertion, not a hole: {:?}",
        report.gaps
    );
    assert_eq!(report.equivalence_line(), "equivalences asserted: 1");
    assert!(report.passes(), "{}", report.text());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sweep_of_a_vacuous_run_is_invalid_not_survived_sam() {
    let dir = write_synth_tree("vacuous");
    let round = sweep_round();
    let view = round.select_targets(&[]);
    let mut backend = Scripted::new(&[VACUOUS]);
    let report = sweep(&view, &dir, &SweepOptions::default(), &mut backend);
    assert_eq!(
        report.invalid,
        3,
        "a run that selected nothing measures nothing: {}",
        report.text()
    );
    assert_eq!(report.survived, 0);
    assert_eq!(report.killed, 0);
    assert_eq!(
        report.gaps,
        Vec::<String>::new(),
        "an invalid row is not a battery gap"
    );
    assert!(!report.passes());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn const_aware_round_runs_the_confirming_pass_sam() {
    static TARGETS: &[Target] = SWEEP_TARGETS;
    static MUTANTS: &[Mutant] = &[Mutant::new(
        "const caught",
        "bin",
        "if size < 4 {",
        "if false {",
    )];
    static NEUTER_EDITS: &[(&str, &str)] =
        &[("const ORACLE: u32 = bin(8);", "let oracle: u32 = bin(8);")];
    let dir = write_synth_tree("neuter");
    let neuter = Neuter {
        file: 1,
        edits: NEUTER_EDITS,
    };
    let round = synth_round(
        "synth",
        SWEEP_FILES,
        TARGETS,
        MUTANTS,
        Classify::ConstAware,
        Some(neuter),
    );
    let tbefore = std::fs::read_to_string(dir.join("src").join("arena_test.rs")).unwrap();
    let view = round.select_targets(&[]);
    // First pass: the const oracle rejects it. Confirming pass with the oracle rewritten as a runtime read: the
    // battery also fails, so the const mechanism was not the only thing between this mutant and detection.
    let mut backend = Scripted::new(&[CONST_ERR, FAILED]);
    let report = sweep(&view, &dir, &SweepOptions::default(), &mut backend);
    assert_eq!(report.rows[0].status, Status::KilledConst);
    assert_eq!(
        backend.calls.len(),
        2,
        "the confirming pass must actually run"
    );
    assert!(
        report.rows[0]
            .second
            .contains("runtime alone: KILLED-RUNTIME"),
        "row should record the second pass, got {:?}",
        report.rows[0].second
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("src").join("arena_test.rs")).unwrap(),
        tbefore,
        "the patched test file must be restored too"
    );
    assert!(report.restored);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn neuter_patch_fails_closed_on_a_moved_anchor_sam() {
    static EDITS: &[(&str, &str)] = &[("    const X: u32 = 1;", "    let x: u32 = 1;")];
    let n = Neuter {
        file: 1,
        edits: EDITS,
    };
    // Absent: a second pass that silently did not happen would be reported as a confirmed const kill.
    assert!(n.apply("fn main() {}").is_err());
    // Ambiguous: a half-applied patch answers a different question than the one the round claims.
    assert!(
        n.apply("    const X: u32 = 1;\n    const X: u32 = 1;")
            .is_err()
    );
    // Present once.
    assert!(n.apply("    const X: u32 = 1;\n").is_ok());
    // A patch that changes nothing is an error too, so a stale no-op cannot masquerade as a confirming pass.
    static NOOP: &[(&str, &str)] = &[("a", "a")];
    assert!(
        Neuter {
            file: 1,
            edits: NOOP
        }
        .apply("abc")
        .is_err()
    );
}

#[test]
fn sweep_respects_target_name_and_limit_selection_sam() {
    let dir = write_synth_tree("select");
    let round = sweep_round();
    let view = round.select_targets(&["bin"]);
    assert_eq!(view.mutants.len(), 3);
    // A narrowed view touching one file must not capture the other, and used_files must not claim it: capturing
    // both would make every sweep re-verify and restore a file it never edited.
    assert_eq!(view.used_files(), vec![0]);
    let view2 = round.select_targets(&["nothing"]);
    assert!(view2.mutants.is_empty() && view2.targets.is_empty());

    let before = std::fs::read_to_string(dir.join("src").join("arena.rs")).unwrap();
    let mut backend = Scripted::new(&[PASSED]);
    let opts = SweepOptions {
        targets: vec![],
        names: vec![],
        limit: 1,
        baseline: false,
        timeout_secs: 0,
        code_scope: Vec::new(),
    };
    let report = sweep(&view, &dir, &opts, &mut backend);
    assert_eq!(
        backend.calls.len(),
        1,
        "limit must bound the number of runs"
    );
    assert_eq!(report.rows.len(), 1);
    assert_eq!(
        report.total, 3,
        "total is the selection size, not the run size"
    );
    assert_eq!(
        std::fs::read_to_string(dir.join("src").join("arena.rs")).unwrap(),
        before
    );

    // Name filter selects by substring, which is how a single mutant is re-measured after a fix.
    let mut b2 = Scripted::new(&[FAILED]);
    let opts2 = SweepOptions {
        targets: vec![],
        names: vec!["kill me".into()],
        limit: 0,
        baseline: false,
        timeout_secs: 0,
        code_scope: Vec::new(),
    };
    let r2 = sweep(&view, &dir, &opts2, &mut b2);
    assert_eq!(b2.calls.len(), 1);
    assert_eq!(r2.rows.len(), 1);
    assert_eq!(r2.rows[0].name, "kill me");
    assert_eq!(r2.killed, 1);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sweep_reports_a_scope_that_cannot_resolve_instead_of_running_nothing_sam() {
    // A round whose signature is gone must not print `killed=0 survived=0` as though it had run. The retired
    // harnesses could do exactly that when a pinned range went stale.
    static TARGETS: &[Target] = &[Target::body("gone", 0, "pub fn renamed_away() -> u32 {")];
    static MUTANTS: &[Mutant] = &[Mutant::new("m", "gone", "x", "y")];
    let dir = write_synth_tree("badscope");
    let round = synth_round(
        "synth",
        SWEEP_FILES,
        TARGETS,
        MUTANTS,
        Classify::Runtime,
        None,
    );
    let view = round.select_targets(&[]);
    let mut backend = Scripted::new(&[PASSED]);
    let report = sweep(&view, &dir, &SweepOptions::default(), &mut backend);
    // This round holds one mutant, and one aggregate NOT RUN row stands for the whole unresolvable scope.
    assert_eq!(report.total, 1);
    assert_eq!(
        report.invalid, 1,
        "an unresolvable scope makes the mutant unmeasurable, not survived"
    );
    assert_eq!(report.survived, 0);
    assert_eq!(report.killed, 0);
    assert!(
        backend.calls.is_empty(),
        "nothing should run when no scope resolved"
    );
    assert!(
        report.rows.iter().any(|r| r.flag == "NOT RUN"),
        "{}",
        report.text()
    );
    assert!(!report.passes());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn sweep_restores_even_when_the_backend_panics_sam() {
    // The restore is owned by the session, not by the code after the run, so a panic in the classifier or the
    // backend cannot leave a mutant on disk. This is the property that makes it safe to point a sweep at a
    // working tree at all.
    struct Panicking;
    impl mutate::Backend for Panicking {
        fn run(
            &mut self,
            _root: &Path,
            _filters: &[String],
        ) -> Result<String, mutate::EngineError> {
            panic!("backend died mid-sweep")
        }
    }
    let dir = write_synth_tree("panic");
    let path = dir.join("src").join("arena.rs");
    let before = std::fs::read_to_string(&path).unwrap();
    let round = sweep_round();
    let view = round.select_targets(&[]);
    let r = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let mut b = Panicking;
        sweep(&view, &dir, &SweepOptions::default(), &mut b)
    }));
    assert!(r.is_err(), "the backend is supposed to panic");
    assert_eq!(
        std::fs::read_to_string(&path).unwrap(),
        before,
        "a panic mid-sweep must not leave arena.rs mutated"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dry_run_touches_nothing_and_reports_applicability_sam() {
    let dir = write_synth_tree("dry");
    let round = sweep_round();
    let view = round.select_targets(&[]);
    let path = dir.join("src").join("arena.rs");
    let before = std::fs::read(&path).unwrap();
    let report = dry_run(&view, &dir).expect("dry run succeeds");
    assert_eq!(report.total, 3);
    assert_eq!(report.invalid, 0, "{}", report.text());
    assert_eq!(report.killed, 0, "a dry run cannot kill anything");
    assert_eq!(report.survived, 3, "survived means applicable in a dry run");
    assert!(report.restored);
    assert_eq!(
        std::fs::read(&path).unwrap(),
        before,
        "a dry run must not write"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dry_run_reports_a_stale_or_noop_mutant_as_invalid_sam() {
    static TARGETS: &[Target] = &[Target::body("bin", 0, BIN_SIG)];
    static MUTANTS: &[Mutant] = &[
        Mutant::new("fine", "bin", "if size < 4 {", "if false {"),
        Mutant::new("stale", "bin", "if size < 99 {", "if false {"),
        Mutant::new("noop", "bin", "if size < 4 {", "if size < 4 {"),
        Mutant::new("wrong scope", "elsewhere", "if size < 4 {", "if false {"),
    ];
    let dir = write_synth_tree("drybad");
    let round = synth_round(
        "synth",
        SWEEP_FILES,
        TARGETS,
        MUTANTS,
        Classify::Runtime,
        None,
    );
    let view = round.select_targets(&[]);
    let report = dry_run(&view, &dir).unwrap();
    assert_eq!(report.invalid, 3, "{}", report.text());
    assert_eq!(report.survived, 1, "only the applicable edit counts");
    let stale = report.rows.iter().find(|r| r.name == "stale").unwrap();
    assert!(stale.detail.contains("not found"), "got {}", stale.detail);
    let noop = report.rows.iter().find(|r| r.name == "noop").unwrap();
    assert!(
        noop.detail.contains("no change"),
        "a mutation that changes nothing must say so: {}",
        noop.detail
    );
    let orphan = report
        .rows
        .iter()
        .find(|r| r.name == "wrong scope")
        .unwrap();
    assert!(orphan.detail.contains("elsewhere"), "got {}", orphan.detail);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn dry_run_reports_a_missing_scope_as_an_error_not_a_zero_sam() {
    // A signature that is gone is a hard error, so a round cannot quietly measure nothing and report green.
    static TARGETS: &[Target] = &[Target::body("gone", 0, "pub fn renamed_away() -> u32 {")];
    static MUTANTS: &[Mutant] = &[Mutant::new("m", "gone", "x", "y")];
    let dir = write_synth_tree("drymissing");
    let round = synth_round(
        "synth",
        SWEEP_FILES,
        TARGETS,
        MUTANTS,
        Classify::Runtime,
        None,
    );
    let view = round.select_targets(&[]);
    let e = dry_run(&view, &dir).unwrap_err();
    assert!(e.to_string().contains("not found"), "{e}");
    let _ = std::fs::remove_dir_all(&dir);
}

// ---------------------------------------------------------------------------
// Runner: how the battery is invoked
// ---------------------------------------------------------------------------

#[test]
fn runner_args_match_the_retired_invocation_sam() {
    // `cargo test -p fibmalloc-core --lib <extra> -- <filters>`: the shape every harness used, and the reason
    // one Runner spec covers both cargo and a wrapper driver.
    let r = Runner {
        program: "cargo".into(),
        pkg: "fibmalloc-core".into(),
        lib: true,
        extra: vec!["--release".into()],
    };
    let a = r.args(&["bin_".into(), "whole_".into()]);
    assert_eq!(
        a,
        vec![
            "test",
            "-p",
            "fibmalloc-core",
            "--lib",
            "--release",
            "--",
            "bin_",
            "whole_"
        ]
    );
    // No filters means no trailing `--`, which cargo would read as an empty selector.
    assert!(!r.args(&[]).iter().any(|a| a == "--"));
    // libtest ORs positional filters, which is what lets a round with four batteries be one pass rather than
    // four rebuilds.
    assert_eq!(r.args(&["a".into(), "b".into(), "c".into()]).len(), 9);
}

#[test]
fn engine_never_shells_out_sam() {
    // The retired checks were shell-driven and could invoke anything. The engine spawns the runner directly, so
    // it cannot reach a `.sh` check or a script harness even by accident. Asserted against the engine's own
    // source, which is the only way to assert a negative about a whole module.
    const ENGINE: &str = include_str!("../src/mutate.rs");
    for forbidden in [
        "Command::new(\"sh\")",
        "Command::new(\"bash\")",
        "Command::new(\"python",
        "args([\"-c\"",
        ".py\"",
        ".sh\"",
    ] {
        assert!(
            !ENGINE.contains(forbidden),
            "the engine must not reference {forbidden:?}: a check that shells out cannot be trusted to restore"
        );
    }
    // `Command` appears at the runner's spawn sites only, and every one takes the program from a variable
    // rather than a literal. There are two: `Runner::run`'s unbounded spawn and `run_capped`'s bounded one.
    // The count is asserted exactly rather than permissively, because a third spawn site is precisely what this
    // check exists to make someone stop and justify. Note the boundary this asserts: the *battery* spawns
    // `/bin/sh` in `run_capped_kills_the_whole_group_sam`, to prove a bound reaches a whole process group, and
    // that is deliberately outside this ban - the claim is that nothing the engine runs on a tree goes through
    // a shell, not that no test file ever names one.
    assert_eq!(
        ENGINE.matches("Command::new").count(),
        2,
        "the engine has exactly the unbounded and the bounded spawn site"
    );
    assert!(
        !ENGINE.contains("Command::new(\""),
        "no spawn site may name a program literal: a check that shells out cannot be trusted to restore"
    );
    assert!(ENGINE.contains("Command::new(&self.program)"));
    assert!(ENGINE.contains("Command::new(program)"));
}

#[test]
fn catalogue_never_hardcodes_a_line_number_sam() {
    // Coordinates come from signatures and brace balance. A literal line range in the catalogue would mean the
    // generated file kept a stale pinned `LO, HI` from a script, which is the failure this port exists to end.
    for r in catalogue::all() {
        for t in r.targets {
            assert!(
                t.sig.contains("fn "),
                "round {} scope {:?} is not signature-shaped: {:?}",
                r.name,
                t.key,
                t.sig
            );
        }
        for m in r.mutants {
            for s in [m.old, m.new] {
                assert!(
                    !s.contains("lines 3118-3315"),
                    "round {} mutant {:?} carries a pinned range",
                    r.name,
                    m.name
                );
            }
        }
    }
}

// ---------------------------------------------------------------------------
// check: catalogue integrity
// ---------------------------------------------------------------------------

/// The retired harnesses, by name and by the numbers they carried. Pinned here so a port that quietly drops
/// mutants shows up as a coverage failure rather than a greener run: the easy way to make a mutation harness
/// pass is to delete the mutants it cannot kill.
const RETIRED: &[(&str, usize, usize, usize)] = &[
    // (round, mutants, [equiv], [compile])
    ("bin", 27, 3, 0),
    ("extent", 52, 9, 2),
    ("narrow", 26, 4, 0),
    ("run_at", 18, 4, 0),
    ("temporal_key", 26, 4, 0),
    ("evict", 23, 0, 0),
    ("reclaim", 17, 0, 0),
    ("reserve", 28, 2, 0),
    ("whole", 44, 5, 0),
    ("new_small", 46, 5, 0),
    ("take_parked", 40, 1, 0),
    ("u3a", 30, 0, 0),
];

#[test]
fn check_catalogue_covers_every_retired_round_sam() {
    let rounds = catalogue::all();
    assert_eq!(
        rounds.len(),
        RETIRED.len(),
        "one round per retired harness ({} of them, found {})",
        RETIRED.len(),
        rounds.len()
    );
    let mut total = 0usize;
    let mut eq = 0usize;
    let mut cmp = 0usize;
    for (name, n, e, c) in RETIRED {
        let r = rounds
            .iter()
            .find(|r| r.name == *name)
            .unwrap_or_else(|| panic!("round {name:?} is missing from the catalogue"));
        assert_eq!(r.mutants.len(), *n, "round {name:?} mutant count");
        assert_eq!(
            Mutant::count_equiv(r.mutants),
            *e,
            "round {name:?} equivalence count: the labels are measurements, and dropping one hides a claim"
        );
        assert_eq!(
            Mutant::count_compile(r.mutants),
            *c,
            "round {name:?} compile-labelled count"
        );
        total += r.mutants.len();
        eq += Mutant::count_equiv(r.mutants);
        cmp += Mutant::count_compile(r.mutants);
    }
    assert_eq!(
        total,
        catalogue::TOTAL,
        "the stated total must match the sum of the rounds"
    );
    assert_eq!(eq, catalogue::EQUIVALENCES);
    assert_eq!(cmp, catalogue::COMPILE_LABELLED);
    assert_eq!(catalogue::TOTAL, 377, "the port must carry all 377 mutants");
    assert_eq!(catalogue::EQUIVALENCES, 37);
    assert_eq!(catalogue::COMPILE_LABELLED, 2);
    // And the equivalence names must be reachable, since a claim nobody can list cannot be audited.
    let named: usize = rounds.iter().map(|r| r.equivalence_names().len()).sum();
    assert_eq!(named, catalogue::EQUIVALENCES);
    let compiled: usize = rounds.iter().map(|r| r.compile_names().len()).sum();
    assert_eq!(compiled, catalogue::COMPILE_LABELLED);
}

#[test]
fn check_round_shape_is_sane_sam() {
    for r in catalogue::all() {
        assert!(!r.name.is_empty());
        assert!(!r.mutants.is_empty(), "round {} has no mutants", r.name);
        assert!(!r.files.is_empty());
        assert!(!r.targets.is_empty(), "round {} has no scopes", r.name);
        assert!(!r.describe().is_empty());
        for t in r.targets {
            assert!(
                t.file < r.files.len(),
                "round {}: scope {:?} indexes file {}",
                r.name,
                t.key,
                t.file
            );
        }
        if let Some(n) = &r.neuter {
            assert!(
                n.file < r.files.len(),
                "round {}: neuter indexes file {} of {}",
                r.name,
                n.file,
                r.files.len()
            );
            assert_eq!(
                r.classify,
                Classify::ConstAware,
                "round {}: only a const-aware round may carry a neuter patch",
                r.name
            );
        }
        // A round with no filter runs the whole library battery, which the U3a probe did and which is recorded
        // as a cost, not a correctness property. Every other round must name its batteries.
        if r.filters.is_empty() {
            assert_eq!(
                r.name, "u3a",
                "only the u3a round may run unfiltered; {} would be a sweep-shaped waste",
                r.name
            );
        }
    }
}

#[test]
fn check_mutant_names_targets_and_anchors_are_well_formed_sam() {
    let mut seen: Vec<(&str, &str)> = Vec::new();
    for r in catalogue::all() {
        for m in r.mutants {
            assert!(!m.name.is_empty(), "round {} has an unnamed mutant", r.name);
            assert!(
                r.target(m.target).is_some(),
                "round {}: mutant {:?} targets unknown scope {:?}",
                r.name,
                m.name,
                m.target
            );
            assert!(
                !m.old.is_empty(),
                "round {}: mutant {:?} has an empty anchor, which matches every byte position",
                r.name,
                m.name
            );
            assert_ne!(
                m.old, m.new,
                "round {}: mutant {:?} changes nothing",
                r.name, m.name
            );
            assert!(
                !seen.contains(&(r.name, m.name)),
                "round {}: mutant name {:?} is duplicated, so a report row would be ambiguous",
                r.name,
                m.name
            );
            seen.push((r.name, m.name));
        }
        // Every scope must be used, or the round is claiming a function it does not measure.
        for t in r.targets {
            assert!(
                r.mutants.iter().any(|m| m.target == t.key),
                "round {}: scope {:?} has no mutants",
                r.name,
                t.key
            );
        }
    }
    assert_eq!(seen.len(), catalogue::TOTAL);
}

#[test]
fn check_scope_signatures_resolve_in_the_current_source_sam() {
    // The coordinates are the fragile half of a mutation harness. Each target's signature must still be a
    // unique line, must parse as an fn, and must name the function the round claims it measures.
    let root = repo_root();
    let mut checked = 0;
    for r in catalogue::all() {
        for t in r.targets {
            let path = r.path(&root, t.file);
            let text = std::fs::read_to_string(&path).unwrap_or_else(|e| {
                panic!("round {}: cannot read {}: {e}", r.name, path.display())
            });
            let sp = t.span(&text).unwrap_or_else(|e| {
                panic!("round {}: scope {:?} does not resolve: {e}", r.name, t.key)
            });
            let sig_line = text.lines().nth(sp.start_line - 1).unwrap_or_default();
            let parsed = parse_fn_sig(sig_line).unwrap_or_else(|| {
                panic!(
                    "round {}: line {} is not an fn: {sig_line}",
                    r.name, sp.start_line
                )
            });
            assert_eq!(
                parsed.name,
                last_ident(t.sig),
                "round {}: scope {:?} resolved to {} at line {}",
                r.name,
                t.key,
                parsed.name,
                sp.start_line
            );
            // A two-line scope means brace balancing stopped at the body's own close, which would make every
            // anchor unappliable and the whole round a wall of false BAD-MUT rows.
            assert!(
                sp.lines() > 2,
                "round {}: degenerate {}-line scope for {:?}",
                r.name,
                sp.lines(),
                t.key
            );
            checked += 1;
        }
    }
    assert!(
        checked >= 12,
        "expected a scope per round, checked {checked}"
    );
}

#[test]
fn check_filters_select_tests_that_exist_sam() {
    // A filter that matches nothing makes every mutant in the round vacuously SURVIVED. The engine catches that
    // at run time by refusing `0 passed`, but catching it here names the round before a sweep is paid for.
    let root = repo_root();
    let tests =
        std::fs::read_to_string(root.join("fibmalloc-core/src/arena_test.rs")).expect("test file");
    let names: Vec<String> = tests
        .lines()
        .filter_map(|l| {
            let t = l.trim();
            let rest = t
                .strip_prefix("pub fn ")
                .or_else(|| t.strip_prefix("fn "))?;
            Some(rest.split('(').next()?.to_string())
        })
        .collect();
    assert!(
        names.len() > 100,
        "expected the real battery, found {} test fns",
        names.len()
    );
    // libtest matches a filter as a substring of the *full* test path, and the catalogue stores that path
    // (`arena::arena_test::extent` for U3, a bare `bin_` for U5) because the retired scripts passed both shapes to
    // cargo. Comparing against the qualified name is what the runner actually does; comparing against the bare
    // function name would reject a filter that selects fifteen tests.
    let qualified: Vec<String> = names
        .iter()
        .map(|n| format!("arena::arena_test::{n}"))
        .collect();
    for r in catalogue::all() {
        if r.filters.is_empty() {
            // U3a sweeps the whole battery by passing no filter, which runs every test in the binary. That is
            // stronger than any substring selection, so an empty list here is a deliberate shape and not a hole.
            continue;
        }
        for f in r.filters {
            let hits = qualified.iter().filter(|p| p.contains(*f)).count();
            assert!(
                hits > 0,
                "round {} filter {:?} selects no test in arena_test.rs; the sweep would measure nothing",
                r.name,
                f
            );
        }
    }
}

#[test]
fn check_file_paths_exist_sam() {
    let root = repo_root();
    let mut seen = 0;
    for r in catalogue::all() {
        for f in r.files {
            let p = root.join(f.path);
            assert!(
                p.is_file(),
                "round {}: {} does not exist",
                r.name,
                p.display()
            );
            seen += 1;
        }
    }
    assert!(
        seen >= 12,
        "expected every round to name its files, saw {seen}"
    );
}

#[test]
fn check_all_anchors_apply_to_the_current_source_sam() {
    // The headline fast check: all 377 mutants, every scope discovered from signatures, every anchor found on a
    // code line inside its scope, no edit that changes nothing. The cost is parsing one file rather than one
    // rebuild per mutant, so this belongs in every normal test run.
    let root = repo_root();
    let arena_path = root.join("fibmalloc-core/src/arena.rs");
    let arena_before = std::fs::read(&arena_path).expect("arena.rs readable");
    let mut reports = Vec::new();
    for r in catalogue::all() {
        let view = r.select_targets(&[]);
        let rep = dry_run(&view, &root)
            .unwrap_or_else(|e| panic!("round {} dry run failed: {e}", r.name));
        assert_eq!(
            rep.total,
            r.mutants.len(),
            "round {}: dry run saw {} of {} mutants",
            r.name,
            rep.total,
            r.mutants.len()
        );
        if rep.invalid > 0 {
            let detail: Vec<String> = rep
                .rows
                .iter()
                .filter(|row| row.status == Status::Invalid)
                .map(|row| format!("  {:?} (scope {:?}): {}", row.name, row.target, row.detail))
                .collect();
            panic!(
                "round {}: {} mutant(s) are not applicable against the current source:\n{}\n\
                 Fix the listed anchors in src/mutate_rounds*.rs after edits to arena.rs.",
                rep.round,
                rep.invalid,
                detail.join("\n")
            );
        }
        assert_eq!(rep.killed, 0);
        assert!(rep.restored);
        assert_eq!(rep.survived, r.mutants.len(), "round {}", r.name);
        reports.push(rep);
    }
    let applied: usize = reports.iter().map(|r| r.survived).sum();
    assert_eq!(applied, catalogue::TOTAL, "every mutant must be applicable");
    assert_eq!(
        std::fs::read(&arena_path).unwrap(),
        arena_before,
        "the dry check must leave arena.rs byte-identical"
    );
    // A leftover marker means a sweep is editing this tree right now, and any number produced next is fiction.
    assert!(
        !arena_before
            .windows(b"// mutated:".len())
            .any(|w| w == b"// mutated:"),
        "arena.rs carries a mutation marker: another sweep is running in this tree"
    );
}

#[test]
fn check_block_anchors_agree_with_apply_in_span_sam() {
    // The catalogue's multi-line anchors are the ones that can overhang a scope, and the line a report prints for
    // them is the only number a reader can check against arena.rs. This asserts the independent block-anchor check
    // agrees with the applicability path for every mutant, so a green dry run cannot hide a misattributed line.
    let root = repo_root();
    let mut blocks = 0usize;
    let mut checked = 0usize;
    for r in catalogue::all() {
        let view = r.select_targets(&[]);
        for m in &view.mutants {
            let Some(t) = view.target(m.target) else {
                continue;
            };
            let path = r.path(&root, t.file);
            let text = std::fs::read_to_string(&path).unwrap();
            let span = t.span(&text).expect("scope resolves");
            let applied = apply_in_span(&text, span, m).unwrap_or_else(|e| {
                panic!("round {}: mutant {:?} must apply: {e}", r.name, m.name)
            });
            checked += 1;
            if m.old.contains('\n') {
                blocks += 1;
                let fit = check_block_anchor(&text, span, m.old, m.new).unwrap_or_else(|e| {
                    panic!("round {}: block anchor {:?} refused: {e}", r.name, m.name)
                });
                assert_eq!(
                    fit.line, applied.line,
                    "round {}: block anchor {:?} attributes line {} but the edit landed on {}",
                    r.name, m.name, fit.line, applied.line
                );
                assert_eq!(
                    fit.candidates.len(),
                    1,
                    "round {}: {:?} is ambiguous",
                    r.name,
                    m.name
                );
            }
        }
    }
    assert_eq!(checked, catalogue::TOTAL, "every mutant must be applicable");
    // Counted exactly rather than asserted as `> 0`. Block anchors are the class whose bytes can overhang a scope
    // onto a neighbour's doc line, so a silent loss of them (a truncated emit, or an anchor that was never
    // multi-line to begin with) is the failure mode worth pinning here.
    assert_eq!(blocks, 16, "the catalogue has 16 block anchors");
}

#[test]
fn check_every_resolved_anchor_lands_on_a_code_line_sam() {
    // The one property the retired scripts each half-implemented. It is asserted over the whole catalogue here,
    // line by line, because a single comment edit passing `apply_in_span` for the wrong reason (an empty
    // comment_re, say) would otherwise look identical to a green check.
    let root = repo_root();
    let mut lines = std::collections::BTreeSet::new();
    let mut n = 0;
    for r in catalogue::all() {
        let view = r.select_targets(&[]);
        let rep = dry_run(&view, &root).unwrap();
        for row in &rep.rows {
            let Some(line) = row.line else { continue };
            n += 1;
            lines.insert((r.name, line));
        }
    }
    assert_eq!(n, catalogue::TOTAL);
    let text = std::fs::read_to_string(root.join("fibmalloc-core/src/arena.rs")).unwrap();
    let owned = std::fs::read_to_string(root.join("fibmalloc-core/src/arena_test.rs")).unwrap();
    for (round, line) in &lines {
        // Both edited files are Rust sources; a doc line in either means the mutant edits prose.
        let arena = text.lines().nth(line - 1).unwrap_or_default();
        let test = owned.lines().nth(line - 1).unwrap_or_default();
        assert!(
            is_code_line(arena) || is_code_line(test),
            "round {round:?} mutant at line {line} edits a non-code line: {arena:?}"
        );
    }
}

#[test]
fn check_scope_keys_map_to_the_named_functions_sam() {
    // Scope keys are abbreviations the retired scripts used (`ex`, `rs`, `wo`, `do`, `ra`, `tk`, `pub`,
    // `small`). Mapping them to real function names here means a rename in arena.rs breaks a named expectation
    // rather than a string nobody reads.
    let want: &[(&str, &[(&str, &str)])] = &[
        ("bin", &[("bin", "bin")]),
        ("extent", &[("ex", "extent"), ("rs", "run_at_shared")]),
        ("narrow", &[("wo", "window_of"), ("do", "direct_of")]),
        ("run_at", &[("ra", "run_at")]),
        ("temporal_key", &[("tk", "temporal_key")]),
        ("evict", &[("evict", "evict")]),
        ("reclaim", &[("reclaim", "reclaim_for")]),
        ("reserve", &[("reserve", "reserve_run")]),
        ("whole", &[("whole", "whole")]),
        (
            "new_small",
            &[("pub", "publish_run"), ("small", "new_small")],
        ),
        ("take_parked", &[("chain", "release_run_for")]),
        (
            "u3a",
            &[
                ("unlink_run", "unlink_run"),
                ("list_run", "list_run"),
                ("park", "park"),
                ("can_reclaim", "can_reclaim"),
            ],
        ),
    ];
    assert_eq!(
        want.len(),
        catalogue::all().len(),
        "this table must list one row per round"
    );
    for (round, keys) in want {
        let r = catalogue::all()
            .into_iter()
            .find(|x| x.name == *round)
            .unwrap_or_else(|| panic!("round {round:?} missing"));
        for (key, fname) in *keys {
            let t = r
                .target(key)
                .unwrap_or_else(|| panic!("round {round:?} has no scope {key:?}"));
            assert!(
                t.sig.contains(&format!("fn {fname}(")) || t.sig.contains(&format!("fn {fname}<")),
                "round {round:?} scope {key:?} should name {fname}, signature reads {:?}",
                t.sig
            );
            if let Some(u) = t.until {
                assert!(
                    u.contains("fn "),
                    "round {round:?} chain end should be a signature: {u:?}"
                );
            }
        }
        // Every scope must be claimed by the table, so adding one requires thinking about it here.
        for t in r.targets {
            assert!(
                keys.iter().any(|(k, _)| *k == t.key),
                "round {round:?} has scope {:?} not covered by this test",
                t.key
            );
        }
    }
}

#[test]
fn check_chain_scope_spans_the_functions_it_claims_sam() {
    // take_parked sweeps `release_run_for` through `take_parked` because its mutants move a run between the
    // free and parked lists across several functions. The span must therefore be wider than either body alone,
    // and must contain each function the round's mutants name.
    let root = repo_root();
    let r = catalogue::all()
        .into_iter()
        .find(|x| x.name == "take_parked")
        .unwrap();
    let t = r.target("chain").unwrap();
    // The chain's far end is a signature, not a line number, so a rename that breaks it breaks here loudly.
    assert!(
        t.until.is_some_and(|u| u.contains("fn take_parked")),
        "take_parked chain should end at take_parked, got {:?}",
        t.until
    );
    let text = std::fs::read_to_string(r.path(&root, t.file)).unwrap();
    let sp = t.span(&text).unwrap();
    let from = fn_span(&text, t.sig).unwrap();
    let to = fn_span(&text, t.until.unwrap()).unwrap();
    assert_eq!(sp.start_line, from.start_line);
    assert_eq!(sp.end_line, to.end_line);
    assert!(
        sp.lines() > from.lines() + to.lines(),
        "the chain must cover what lies between too"
    );
    // Every mutant in the round resolves inside this one scope, which is the point of declaring a chain.
    for m in r.mutants {
        assert_eq!(
            m.target, "chain",
            "take_parked mutants must all target the chain scope"
        );
        let a = apply_in_span(&text, sp, m).expect("in-chain anchor applies");
        assert!(
            sp.contains(a.line),
            "mutant {:?} landed on line {} outside the chain",
            m.name,
            a.line
        );
    }
}

#[test]
fn check_bin_round_carries_the_const_oracle_neuter_sam() {
    // The bin round's second pass is the only place where "the const oracle caught it" and "the runtime battery
    // would have caught it" are distinguished. If the patch's anchors move, the round silently stops answering
    // that question, so it is checked here rather than mid-sweep.
    let r = catalogue::all()
        .into_iter()
        .find(|x| x.name == "bin")
        .unwrap();
    assert_eq!(r.classify, Classify::ConstAware);
    let n = r.neuter.expect("the bin round must carry a neuter patch");
    let root = repo_root();
    let path = r.path(&root, n.file);
    assert!(
        path.ends_with("arena_test.rs"),
        "the patch targets the test file, got {}",
        path.display()
    );
    let text = std::fs::read_to_string(&path).unwrap();
    let out = n
        .apply(&text)
        .unwrap_or_else(|e| panic!("bin neuter patch does not apply: {e}"));
    assert_ne!(out, text);
    // Every edit must actually remove a const position, which is the whole mechanism.
    assert!(out.matches("let ").count() > text.matches("let ").count());
    assert_eq!(
        n.edits.len(),
        5,
        "the retired harness carried a 5-edit patch"
    );
    // Only the bin round may edit the test file: any other round claiming a const oracle would be claiming a
    // mechanism that file does not exercise for it.
    for other in catalogue::all().iter().filter(|x| x.name != "bin") {
        assert!(
            other.neuter.is_none(),
            "round {} should not carry a neuter patch",
            other.name
        );
    }
}

#[test]
fn check_compile_labelled_mutants_are_the_extent_pair_sam() {
    // Exactly two mutants were expected to be rejected by the type system rather than by a test: swapping the
    // window and direct arms of the extent lookup, where the two arms read different pointer types. Naming them
    // here means a third one appearing is a change in what the port can express, not a quiet relabel.
    let labelled: Vec<(&str, &str)> = catalogue::all()
        .iter()
        .flat_map(|r| {
            r.mutants
                .iter()
                .filter(|m| m.labels.compile)
                .map(move |m| (r.name, m.name))
        })
        .collect();
    assert_eq!(labelled.len(), catalogue::COMPILE_LABELLED);
    for (round, _) in &labelled {
        assert_eq!(
            *round, "extent",
            "only the extent round has compile-labelled mutants"
        );
    }
    // A `[compile]` mutant in a Runtime round is still honoured, because labels are per-mutant: check that the
    // classifier does exactly what the label says for one of these and not for its unlabelled neighbours.
    let m = catalogue::EXTENT
        .mutants
        .iter()
        .find(|x| x.labels.compile)
        .expect("extent has a compile-labelled mutant");
    assert!(
        m.name.contains("window") || m.name.contains("direct"),
        "{}",
        m.name
    );
    let (s, _) = classify_output(COMPILE, Classify::Runtime, m.labels);
    assert_eq!(s, Status::KilledCompile);
    let unlabelled = catalogue::EXTENT
        .mutants
        .iter()
        .find(|x| !x.labels.compile)
        .expect("extent has unlabelled mutants");
    assert_eq!(
        classify_output(COMPILE, Classify::Runtime, unlabelled.labels).0,
        Status::Invalid
    );
}

#[test]
fn check_equivalence_labels_are_per_round_as_the_scripts_had_them_sam() {
    // The equivalence counts came from measurements on a specific build profile, so they are kept as claims
    // that can be re-tested rather than as mutants deleted for being inconvenient. Each round's share is
    // pinned, so a claim cannot move between rounds unnoticed.
    let per_round: Vec<(&str, Vec<&str>)> = catalogue::all()
        .iter()
        .map(|r| (r.name, r.equivalence_names()))
        .collect();
    let nonzero: Vec<&str> = per_round
        .iter()
        .filter(|(_, v)| !v.is_empty())
        .map(|(n, _)| *n)
        .collect();
    for name in [
        "bin",
        "extent",
        "narrow",
        "reserve",
        "run_at",
        "temporal_key",
        "take_parked",
        "whole",
        "new_small",
    ] {
        assert!(
            nonzero.contains(&name),
            "round {name:?} used to assert equivalences and now asserts none"
        );
    }
    // Every equivalence name must be unique within its round, or a report row cannot be attributed.
    for (round, names) in &per_round {
        let uniq: std::collections::BTreeSet<&str> = names.iter().copied().collect();
        assert_eq!(
            uniq.len(),
            names.len(),
            "round {round:?} repeats an equivalence name"
        );
    }
}

#[test]
fn check_env_selection_helpers_agree_with_the_catalogue_sam() {
    // With no selector set, every round is selected, which is what a full sweep means.
    if rounds_from_env().is_empty() {
        for r in catalogue::all() {
            assert!(
                round_selected(r.name),
                "{} should be selected by default",
                r.name
            );
        }
    }
    // An unknown round name must not silently select nothing.
    let opts = options_from_env();
    assert_eq!(opts.names, Vec::<String>::new(), "names are not env-driven");
}

#[test]
fn check_repo_root_finds_the_workspace_sam() {
    let root = repo_root();
    assert!(
        root.join("fibmalloc-core/Cargo.toml").is_file(),
        "repo_root() must locate the workspace, got {}",
        root.display()
    );
    assert!(root.join("fibmalloc-core/src/arena.rs").is_file());
    assert!(root.join("fibmalloc-core/src/arena_test.rs").is_file());
}

// ---------------------------------------------------------------------------
// check: the live sweep, opt-in
// ---------------------------------------------------------------------------

/// Serialises sweeps inside this process. Two rounds rewriting `arena.rs` at once would each restore the other's
/// mutant, so the numbers would be real and meaningless.
fn sweep_lock() -> &'static Mutex<()> {
    static L: OnceLock<Mutex<()>> = OnceLock::new();
    L.get_or_init(|| Mutex::new(()))
}

/// The live sweep, opt-in.
///
/// It takes the shared `mutate::SweepLease` rather than a local copy of the mechanism. The version that used to
/// live here could not tell a live owner from a dead one: it returned `None` on any existing file, so a sweep
/// killed by the harness or by `cargo` left a lock that blocked every later sweep until it was deleted by hand.
/// The shared guard parses the recorded pid, takes over when that process is gone, and refuses to steal a file it
/// cannot read a pid from, because two sweeps on one tree is worse than a sweep that has to be restarted.
#[test]
fn check_full_sweep_sam() {
    // A real sweep rewrites arena.rs between builds and cannot share a tree with another sweep or with a
    // concurrent build of the same crate. Opt-in is therefore the safety property, not a convenience.
    if !full_sweeps_enabled() {
        eprintln!(
            "skipped: set FIBMALLOC_MUTATE_FULL=1 to run the live sweep ({} mutants, one rebuild each).\n\
             Use FIBMALLOC_MUTATE_ROUND to narrow it, e.g. FIBMALLOC_MUTATE_ROUND=extent.",
            catalogue::TOTAL
        );
        return;
    }
    let root = repo_root();
    let arena = root.join("fibmalloc-core/src/arena.rs");
    let test_file = root.join("fibmalloc-core/src/arena_test.rs");
    let before = std::fs::read(&arena).expect("arena.rs readable");
    let tbefore = std::fs::read(&test_file).expect("arena_test.rs readable");
    assert!(
        !before
            .windows(MUTATED_MARKER.len())
            .any(|w| w == MUTATED_MARKER),
        "arena.rs already carries a mutation marker; another sweep owns this tree"
    );
    let lease = mutate::SweepLease::acquire(&root.join("target/mutate-sweep-sam.lock"), "engine")
        .unwrap_or_else(|e| panic!("{e}: these sweeps must not run in parallel"));
    let _guard = sweep_lock().lock().unwrap_or_else(|e| e.into_inner());

    let opts = options_from_env();
    let selected: Vec<&Round> = catalogue::all()
        .into_iter()
        .filter(|r| round_selected(r.name))
        .collect();
    assert!(!selected.is_empty(), "no round matches the selector");

    let mut all = Vec::new();
    let mut attention = Vec::new();
    for r in selected {
        let keys: Vec<&str> = opts.targets.iter().map(|s| s.as_str()).collect();
        let view = r.select_targets(&keys);
        assert!(
            !view.mutants.is_empty(),
            "round {}: no mutant matches the target filter",
            r.name
        );
        eprintln!("sweeping {}", r.describe());
        let mut runner = Runner::default();
        let report = sweep(&view, &root, &opts, &mut runner);
        eprint!("{}", report.text());
        attention.extend(
            report
                .gaps
                .iter()
                .map(|g| format!("GAP {} : {}", report.round, g))
                .chain(
                    report
                        .unexpected_kills
                        .iter()
                        .map(|g| format!("UNEXPECTED KILL {} : {}", report.round, g)),
                )
                .chain(
                    report
                        .rows
                        .iter()
                        .filter(|row| row.status == Status::Invalid)
                        .map(|row| {
                            format!("INVALID {} : {} : {}", report.round, row.name, row.detail)
                        }),
                ),
        );
        assert!(
            report.restored,
            "round {} did not restore the tree",
            report.round
        );
        assert_eq!(
            std::fs::read(&arena).unwrap(),
            before,
            "arena.rs must be byte-identical after each round"
        );
        assert_eq!(std::fs::read(&test_file).unwrap(), tbefore);
        all.push(report);
    }

    let killed: usize = all.iter().map(|r| r.killed).sum();
    let survived: usize = all.iter().map(|r| r.survived).sum();
    let invalid: usize = all.iter().map(|r| r.invalid).sum();
    let ran: usize = all
        .iter()
        .map(|r| r.rows.iter().filter(|w| w.line.is_some()).count())
        .sum();
    eprintln!("\ncatalogue sweep: {ran}/{} mutants run", catalogue::TOTAL);
    eprintln!("killed={killed} survived={survived} bad={invalid}");
    eprintln!(
        "equivalences asserted: {}",
        all.iter().map(|r| r.equivalences.len()).sum::<usize>()
    );
    for r in &all {
        eprintln!("  {}: {}", r.round, r.kill_path_line());
    }
    if ran > 0 {
        eprintln!("kill rate: {:.1}%", killed as f64 * 100.0 / ran as f64);
    }

    // Restoration is non-negotiable, and an invalid mutant means the harness measured something other than the
    // allocator. A gap is a finding about the test battery, exactly as in the retired scripts, whose main()
    // returned non-zero for the same three conditions.
    assert_eq!(invalid, 0, "{attention:#?}");
    assert_eq!(
        ran,
        killed + survived,
        "every mutant that ran must be classified"
    );
    if !attention.is_empty() {
        panic!(
            "{} finding(s) need attention:\n{}\n\
             A gap means the battery does not test that behaviour; closing it means writing a test, or \
             measuring an equivalence and labelling it.",
            attention.len(),
            attention.join("\n")
        );
    }
    drop(lease);
}

const MUTATED_MARKER: &[u8] = b"// mutated:";

#[test]
fn check_full_sweep_is_off_unless_asked_for_sam() {
    // The point of the flag is that an ordinary test run in a shared tree never rewrites arena.rs. If someone
    // exports it in a profile, this test says so instead of mutating the tree mid-build.
    if full_sweeps_enabled() {
        let root = repo_root();
        let arena = std::fs::read(root.join("fibmalloc-core/src/arena.rs")).unwrap();
        assert!(
            !arena
                .windows(MUTATED_MARKER.len())
                .any(|w| w == MUTATED_MARKER),
            "FIBMALLOC_MUTATE_FULL is set and arena.rs is mid-mutation; a sweep already owns this tree"
        );
    }
    // The check is the replacement, not a wrapper: it must not be able to reach the scripts it retires.
    const SELF: &str = include_str!("mutate_engine_sam.rs");
    for forbidden in ["Command::new(\"sh\")", "Command::new(\"python"] {
        assert!(
            !SELF.contains(forbidden),
            "the check must not invoke {forbidden:?}"
        );
    }
    // And the engine must not either, which is asserted over there; here it is the check's own text.
    assert!(
        SELF.contains("FIBMALLOC_MUTATE_FULL"),
        "opt-in must be stated where it is read"
    );
}

// ---------------------------------------------------------------------------
// The profile knob: which build profile a sweep measured
// ---------------------------------------------------------------------------

#[test]
fn profile_args_map_names_to_runner_flags_sam() {
    // The mapping the sweep backend depends on. `dev`/`test`/empty all mean "build what cargo builds by
    // default", so they must add nothing: a recorded `test(dev)` number has to stay reproducible with the
    // knob unset, which is every check run this repo has ever done.
    assert!(profile_args("").is_empty());
    assert!(profile_args("dev").is_empty());
    assert!(profile_args("test").is_empty());
    assert_eq!(profile_args("release"), vec!["--release".to_string()]);
    // An unknown name passes through as a named profile rather than silently becoming dev, because a
    // `[profile.NAME]` with `inherits` is exactly the case the knob has to reach.
    assert_eq!(
        profile_args("bench-ish"),
        vec!["--profile".to_string(), "bench-ish".to_string()]
    );
    // Trimming happens at the read (`profile_from_env`), not here, so `profile_args` is a pure name->argv map:
    // `"release "` would fall through to the named-profile arm. Asserted as behaviour, not as a bug, because a
    // caller that hands in an untrimmed name gets a `--profile release ` the runner would reject loudly rather
    // than a silent dev build.
    assert_eq!(
        profile_args("release "),
        vec!["--profile".to_string(), "release ".to_string()]
    );
}

#[test]
fn runner_profile_reads_back_its_own_args_sam() {
    // The label a report prints is read from the argv the Runner would spawn, never from a second copy of
    // the environment, so the note cannot disagree with the build.
    let plain = Runner {
        program: "cargo".into(),
        pkg: "fibmalloc-core".into(),
        lib: true,
        extra: Vec::new(),
    };
    assert_eq!(plain.profile(), "test(dev)");
    assert_eq!(
        plain.args(&[]).iter().filter(|a| *a == "--release").count(),
        0
    );

    let rel = Runner {
        extra: vec!["--release".into()],
        ..plain.clone()
    };
    assert_eq!(rel.profile(), "release");
    assert!(
        rel.args(&["release_".into()])
            .iter()
            .any(|a| a == "--release")
    );

    let named = Runner {
        extra: vec!["--profile".into(), "instrumented".into()],
        ..plain.clone()
    };
    assert_eq!(named.profile(), "instrumented");

    // `--profile` with no value falls back to the default label rather than panicking on a short argv.
    let dangling = Runner {
        extra: vec!["--profile".into()],
        ..plain
    };
    assert_eq!(dangling.profile(), "test(dev)");
}

/// Naming a test target must not discard the build arguments the runner already carries.
///
/// The bug this pins is silent in both directions, which is why it survived being measured. Build flags live in
/// `extra`, so a round that writes `extra: vec!["--test", "name"]` in a struct literal *replaces* the field and
/// drops whatever was there: the sweep then runs a build that does not match the label its own report prints,
/// and nothing fails. Two row-5 rounds were written that way, `zeroed-edge` and `zeroed-miri`, which is why the
/// miri round was observed reporting `profile: test(dev)` under a profile override.
///
/// The flags that matter most here are the ones that change what the battery can see. `--all-features` selects
/// the batch `Magazine` type (`runs.rs`), a different data-structure shape the full sweep covers
/// separately; a runner that loses the flag silently tests only the default shape. A profile flag likewise
/// decides whether `debug_assert!` bodies and std's UB preconditions are compiled in at all. Dropping either
/// makes a clean sweep mean less than the report says it means.
///
/// Written against an explicitly supplied `extra` rather than by setting `FIBMALLOC_MUTATE_PROFILE`, because
/// the profile is read once by `default` from the environment and the check suite runs test threads in parallel:
/// mutating the process env here would race with every other test in the binary. The composition property under
/// test is independent of where the flags came from.
#[test]
fn naming_a_target_keeps_the_build_flags_that_precede_it_sam() {
    let base = Runner {
        program: "cargo".into(),
        pkg: "fibmalloc".into(),
        lib: false,
        extra: vec!["--all-features".into()],
    };

    let named = base.clone().with_target("uc10_calloc_matrix_sam");
    let argv = named.args(&["some_filter".into()]);

    assert!(
        argv.iter().any(|a| a == "--all-features"),
        "naming a target dropped a build flag, so the sweep runs a build that does not match what the report \
         claims to have tested: {argv:?}"
    );
    assert!(
        argv.windows(2)
            .any(|w| w[0] == "--test" && w[1] == "uc10_calloc_matrix_sam"),
        "naming a target must still name it: {argv:?}"
    );

    // Same composition when the flag is a profile, which is the case that was actually hit.
    let profiled = Runner {
        extra: profile_args("release"),
        ..base.clone()
    }
    .with_target("uc10_calloc_matrix_sam");
    assert_eq!(
        profiled.profile(),
        "release",
        "naming a target must not reset the profile"
    );

    // A build flag has to precede the `--` filter separator, or cargo reads it as a test name and the
    // instrumentation is silently not applied.
    let sep = profiled
        .args(&["some_filter".into()])
        .iter()
        .position(|a| a == "--")
        .expect("filters follow a separator");
    let argv = profiled.args(&["some_filter".into()]);
    let rel = argv.iter().position(|a| a == "--release").unwrap();
    assert!(
        rel < sep,
        "--release after the filter separator is not a cargo flag: {argv:?}"
    );
}

#[test]
fn report_carries_profile_and_dry_run_does_not_sam() {
    // A profile line only appears when a live sweep could have compiled the battery. The scripted backend
    // (the `impl Backend` the checks inject) keeps the original summary shape because it asserts nothing
    // about profiles.
    let mut r = Report {
        round: "free".into(),
        total: 2,
        killed: 2,
        restored: true,
        profile_note: "release".into(),
        ..Default::default()
    };
    assert_eq!(r.profile_line(), "profile: release");
    assert!(r.text().contains("profile: release"));
    r.profile_note = String::new();
    assert!(r.profile_line().is_empty());
    assert!(!r.text().contains("profile:"));

    // The dry check checks anchors without building, so it leaves the field empty by construction.
    const ENGINE: &str = include_str!("../src/mutate.rs");
    let dry = ENGINE
        .split("pub fn dry_run(")
        .nth(1)
        .and_then(|s| s.split("pub fn ").next())
        .expect("dry_run is defined");
    assert!(
        !dry.contains("profile_note:"),
        "dry_run compiles nothing and must not claim a profile"
    );
    let live = ENGINE
        .split("pub fn sweep<B: Backend>(")
        .nth(1)
        .and_then(|s| s.split("\n}").next())
        .expect("sweep is defined");
    assert!(
        live.contains("profile_note: backend.profile_note()"),
        "a live sweep must record the profile it built under"
    );
}

#[test]
fn default_runner_is_plain_cargo_sam() {
    // The harness converted from a build wrapper to plain cargo, and the wrapper is no longer a dependency of
    // any stage. This pins the default so a silent revert cannot come back through `Default`: a wrapper changes
    // which wordforms `compile_re` has to recognise, so the program name is load-bearing, not cosmetic.
    // Skipped rather than forced if the environment names its own runner or profile, because then the assertion
    // would be measuring the caller's overrides, not the defaults this pin is about.
    if std::env::var("FIBMALLOC_MUTATE_CMD").is_ok()
        || std::env::var("FIBMALLOC_MUTATE_PROFILE").is_ok()
    {
        eprintln!("skipped: FIBMALLOC_MUTATE_CMD/PROFILE is set, so default() is not the default");
        return;
    }
    let r = Runner::default();
    assert_eq!(
        r.program, "cargo",
        "the mutate battery must run under cargo"
    );
    // And the dev profile stays the default, since sweep verdicts are recorded per profile.
    assert_eq!(r.profile(), "test(dev)", "default profile must stay dev");
}

/// The sweep lease must be released whatever the sweep does. It is a file, not a locked descriptor, so the
/// original shape (write the pid, `drop(handle)`) left it on disk whenever a sweep failed an assertion, and
/// every later sweep then refused to start. That cost two blocked sweeps while row 12 was being closed.
#[test]
fn sweep_lease_is_released_and_reclaimed_sam() {
    let dir = std::env::temp_dir().join(format!(
        "fibmalloc-lease-sam-{}-{}",
        std::process::id(),
        fibmalloc_sam_tools::evidence::utc_stamp()
    ));
    let path = dir.join("mutate-sweep-sam.lock");

    // Acquired, then released by `Drop` on a normal scope exit.
    {
        let lease = mutate::SweepLease::acquire(&path, "engine")
            .expect("claim the lease in a fresh directory");
        assert!(
            lease.path().exists(),
            "an acquired lease must exist on disk"
        );
    }
    assert!(
        !path.exists(),
        "the lease must be gone once the guard drops"
    );

    // A panicked sweep releases it too - the case that actually broke the workflow.
    let panicked = std::panic::catch_unwind(|| {
        let _l = mutate::SweepLease::acquire(&path, "engine").expect("claim again");
        panic!("a sweep assertion failing mid-run");
    });
    assert!(panicked.is_err(), "the fixture must actually unwind");
    assert!(
        !path.exists(),
        "a sweep that panicked left its lease behind, which blocks every later sweep"
    );

    // A lease whose owner is dead is taken over rather than treated as a live claim...
    std::fs::write(&path, "pid 4294967295 stale sweep\n").expect("plant a dead owner");
    {
        let _l = mutate::SweepLease::acquire(&path, "engine")
            .expect("a lease held by a pid that is not running must be reclaimable");
    }
    assert!(!path.exists(), "the reclaimed lease must also be released");

    // ...and one we cannot parse is kept as held: guessing here would let two sweeps mutate one tree.
    std::fs::write(&path, "no pid here\n").expect("plant garbage");
    let refused = mutate::SweepLease::acquire(&path, "engine");
    assert!(
        refused.is_err(),
        "an unparseable lease must not be treated as abandoned"
    );
    assert!(
        path.exists(),
        "refusing the lease must leave the file for a human"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// `is_build_flake` gates a retry that changes a recorded verdict, so both directions have to be pinned: a real
/// compile failure must NOT be retried (that would turn a genuine `KILLED-COMPILE` into a flake claim), and a run
/// whose build died must be. The false case is the one that matters most, because a wrongly-skipped retry leaves
/// the flake in the report exactly as it is today.
#[test]
fn build_flake_signature_is_narrow_sam() {
    // The resize round's actual flake: cargo died with a bare `error` and printed no summary, no code.
    let flake = "   Compiling fibmalloc v0.1.0\nerror: could not parse input\n";
    assert!(
        mutate::is_build_flake(flake),
        "an interrupted build carries no test result and no error code, so it must be retryable"
    );

    // A mutation that genuinely does not build: `error[E0308]` is present, so this is a verdict, not a flake.
    let real_compile = "error[E0308]: mismatched types\n  --> fibmalloc/src/arena.rs:120:9\n";
    assert!(
        !mutate::is_build_flake(real_compile),
        "a compile failure with an error code is a real measurement; retrying it would launder a kill"
    );

    // A completed run, whatever it concluded, is never a flake.
    let ran = "test arena::zeroed_ok ... ok\n\ntest result: ok. 42 passed; 0 failed\n";
    assert!(
        !mutate::is_build_flake(ran),
        "a run that printed a summary finished, so there is nothing to retry"
    );

    // An aborting mutant prints neither, but it is classified as a crash before the flake path is consulted -
    // assert the classifier still resolves it, so the new retry cannot swallow a legitimate kill.
    let crash = "test arena_test::push_zeroed_null ... \nthread 'main' (123) panicked at arena.rs:9:5:\n\
                 signal: 6 (SIGABRT)\n";
    let (status, _) =
        mutate::classify_output(crash, mutate::Classify::Runtime, mutate::Labels::default());
    assert_eq!(
        status,
        mutate::Status::KilledRuntime,
        "a runtime abort is a kill, not a flake - the retry must not be reachable for it"
    );
}

// ---------------------------------------------------------------------------
// Engine: the wall-clock bound (SweepOptions::timeout_secs, run_capped)
// ---------------------------------------------------------------------------

/// Whether a pid still has a `/proc` entry. Used to confirm a backgrounded grandchild died with its group.
/// `stat` rather than `exists()` on the directory, because a zombie keeps its directory entry until reaped and
/// `kill(pid, 0)` would answer for a process this harness has no claim on.
fn process_alive_sam(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok()
}

/// `run_capped` must both report the bound as hit and take the whole process group with it. Killing only the
/// direct child is the failure this exists to prevent: `cargo test` leaves a hung test binary, and on this board
/// that is a runaway process competing with the koji web server long after the sweep "finished".
#[test]
fn run_capped_kills_the_whole_group_sam() {
    let dir = scratch_sam("capped");
    let marker = dir.join("pgrp-sam.txt");
    // The leader backgrounds a `sleep` and records *that* pid, then waits. So the sleeper is the process a
    // harness that kills only its direct child would leave behind, and its disappearance is the evidence that
    // the whole group went. `pgid == the spawned pid`, so nothing outside this call's own tree is signalled.
    let script = format!("sleep 300 & echo $! > {}; wait", marker.display());
    let started = std::time::Instant::now();
    let (_out, timed_out) = mutate::run_capped(
        "/bin/sh",
        &["-c".to_string(), script],
        &dir,
        std::time::Duration::from_secs(2),
    )
    .expect("spawn sh");
    let elapsed = started.elapsed();

    assert!(
        timed_out,
        "a 300s sleep under a 2s bound must report the bound hit"
    );
    assert!(
        elapsed < std::time::Duration::from_secs(20),
        "the call returned after {elapsed:?}"
    );

    let sleeper = std::fs::read_to_string(&marker)
        .ok()
        .and_then(|s| s.trim().parse::<u32>().ok())
        .expect("the child recorded the backgrounded sleep's pid");
    // Poll: after SIGKILL the entry goes away once init reaps the reparented process.
    let mut still_alive = true;
    for _ in 0..50 {
        still_alive = process_alive_sam(sleeper);
        if !still_alive {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    assert!(
        !still_alive,
        "the backgrounded sleep (pid {sleeper}) survived the timeout: only the direct child was killed, so a \
         hung mutant would leave a runaway test binary on the board"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A run that finishes well inside the bound must be reported as not timed out, and its output must be intact.
/// Without this, a bound that fires early - a slow board, a cold target directory - would be indistinguishable
/// from a genuine hang, which is the one reading a timeout must never produce silently.
#[test]
fn run_capped_returns_a_fast_child_intact_sam() {
    let dir = scratch_sam("capped-ok");
    let (out, timed_out) = mutate::run_capped(
        "/bin/sh",
        &[
            "-c".to_string(),
            "echo to-stdout; echo to-stderr >&2; exit 0".to_string(),
        ],
        &dir,
        std::time::Duration::from_secs(30),
    )
    .expect("spawn sh");
    assert!(!timed_out, "a child that finished was not timed out");
    assert!(out.contains("to-stdout"), "stdout captured: {out:?}");
    assert!(out.contains("to-stderr"), "stderr captured: {out:?}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// A child that writes more than a pipe buffer must not deadlock the harness against its own bound. The failure
/// mode is specific: `Command::output`-style code that waits before draining lets the child block on a full
/// pipe, so the run "hangs" while doing nothing wrong, and a sweep records a build as a hung mutant.
#[test]
fn run_capped_drains_a_child_louder_than_a_pipe_buffer_sam() {
    let dir = scratch_sam("capped-pipe");
    // ~162 KiB, i.e. more than twice the 64 KiB pipe buffer, so a harness that does not read while waiting
    // blocks. The assertion below re-checks the byte count rather than trusting this comment, because a loop
    // that silently printed less would make the check vacuous - the exact failure shape this engine is built to
    // catch.
    let (out, timed_out) = mutate::run_capped(
        "/bin/sh",
        &[
            "-c".to_string(),
            "i=0; while [ $i -lt 2000 ]; do \
               echo '01234567890123456789012345678901234567890123456789012345678901234567890123456789'; \
               i=$((i+1)); done; echo MARKER-END".to_string(),
        ],
        &dir,
        std::time::Duration::from_secs(30),
    )
    .expect("spawn sh");
    assert!(
        !timed_out,
        "a chatty child is not a hung child: pipe backpressure must not cost the bound"
    );
    assert!(
        out.contains("MARKER-END"),
        "the tail of a large output must survive, got {} bytes",
        out.len()
    );
    assert!(
        out.len() > 64 * 1024,
        "the child must actually have overflowed a pipe buffer for this to test anything, got {} bytes",
        out.len()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

/// A hung mutant is a result, not a harness defect: it gets its own status and its own count, the tree is
/// restored, the sweep carries on to the next mutant, and `passes()` refuses to call the round clean. Grading
/// truncated output through the classifier instead would let a hang read as a `SURVIVED` whenever an earlier
/// target had already printed a passing summary, which is the false-green direction this whole engine exists to
/// block.
#[test]
fn sweep_records_a_hung_mutant_and_keeps_going_sam() {
    let dir = write_synth_tree("hung");
    let round = sweep_round();
    let view: RoundView<'_> = round.select_targets(&[]);
    // Call 0 is the baseline (clean), call 1 is the first mutant (hangs), calls 2 and 3 pass.
    let mut backend = Scripted::bounded(&[PASSED, "", PASSED, PASSED], &[1]);
    let opts = SweepOptions {
        baseline: true,
        timeout_secs: 5,
        ..Default::default()
    };
    let report: Report = sweep(&view, &dir, &opts, &mut backend);

    assert_eq!(
        backend.calls.len(),
        4,
        "the sweep must not abandon a round at the first hang: {}",
        report.text()
    );
    assert_eq!(report.timed_out, 1, "{}", report.text());
    assert_eq!(report.invalid, 0, "a hang is not a bad edit");
    assert_eq!(
        report.survived, 2,
        "the other two mutants are still measured"
    );
    let hung = report
        .rows
        .iter()
        .find(|r| r.status == Status::TimedOut)
        .expect("one TIMED-OUT row");
    assert_eq!(hung.flag, "HUNG");
    assert!(
        hung.detail.contains("run bound of 5s hit"),
        "the row names the bound: {:?}",
        hung.detail
    );
    assert!(
        report.text().contains("timed_out=1"),
        "the timeout line is printed: {}",
        report.text()
    );
    assert!(
        report.text().contains("needs attention:"),
        "a hung round is not a clean one: {}",
        report.text()
    );
    assert!(
        !report.passes(),
        "an unmeasured mutant blocks a clean verdict"
    );
    assert!(
        report.restored,
        "the hung edit must be put back: {}",
        report.text()
    );
    for f in round.files {
        assert!(
            !std::fs::read_to_string(dir.join(f.path))
                .unwrap()
                .contains("if false {"),
            "{} still carries the mutant that timed out",
            f.path
        );
    }
    let _ = std::fs::remove_dir_all(&dir);
}

/// A hung *baseline* stops the round rather than starting it: with no unmutated-tree run there is no
/// pre-existing-failure list, so every mutant verdict would rest on nothing. And it must be reported as a
/// timeout, not as `view.mutants.len()` invalid edits, which is the reading a reader would otherwise take.
#[test]
fn sweep_stops_at_a_hung_baseline_and_says_so_sam() {
    let dir = write_synth_tree("hungbase");
    let round = sweep_round();
    let view: RoundView<'_> = round.select_targets(&[]);
    let mut backend = Scripted::bounded(&[""], &[0]);
    let opts = SweepOptions {
        baseline: true,
        timeout_secs: 7,
        ..Default::default()
    };
    let report: Report = sweep(&view, &dir, &opts, &mut backend);

    assert_eq!(
        backend.calls.len(),
        1,
        "no mutant may run after a hung baseline"
    );
    assert_eq!(report.timed_out, 1, "{}", report.text());
    assert_eq!(
        report.invalid, 3,
        "the unmeasured mutants are still counted"
    );
    let row = report
        .rows
        .iter()
        .find(|r| r.name == "baseline")
        .expect("a baseline row");
    assert_eq!(
        row.status,
        Status::TimedOut,
        "the row must say the run was killed, not that the tree is bad"
    );
    assert!(
        row.detail.contains("run bound of 7s hit"),
        "{:?}",
        row.detail
    );
    assert!(report.restored, "nothing was written, so the tree is clean");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Asking for a bound from a backend that cannot enforce one must be visible in the report. Silently running
/// unbounded would let a scripted or third-party fixture produce a sweep that reads hang-safe and is not, which
/// is the same class of false green as a vacuous run.
#[test]
fn a_labelled_hang_grades_as_a_kill_and_closes_the_row_sam() {
    let dir = write_synth_tree("killedhang");
    let round = synth_round(
        "hanground",
        SWEEP_FILES,
        SWEEP_TARGETS,
        HANG_MUTANTS,
        Classify::Runtime,
        None,
    );
    let view: RoundView<'_> = round.select_targets(&[]);
    // Call 0 is the baseline (passes), call 1 is the labelled mutant (hung).
    let mut backend = Scripted::bounded(&[PASSED, ""], &[1]);
    let opts = SweepOptions {
        baseline: true,
        timeout_secs: 7,
        ..Default::default()
    };
    let report: Report = sweep(&view, &dir, &opts, &mut backend);

    assert_eq!(report.hangs, 1, "{}", report.text());
    assert_eq!(report.timed_out, 0, "an expected hang is not a surprise");
    assert_eq!(report.killed, 1, "the verdict counts as a kill");
    assert_eq!(report.survived, 0);
    assert_eq!(
        report.gaps,
        Vec::<String>::new(),
        "a verdict is not an unlabelled gap"
    );
    assert_eq!(backend.calls.len(), 2, "no confirmation retry for a label");
    let row = &report.rows[0];
    assert_eq!(row.status, Status::KilledHang);
    assert_eq!(row.flag, "KILLED-HANG");
    assert!(
        row.detail.contains("expected deadlock/livelock"),
        "the row says the hang was the prediction: {:?}",
        row.detail
    );
    assert!(
        report
            .kill_paths
            .iter()
            .any(|(s, _)| *s == Status::KilledHang),
        "KILLED-HANG appears in the path tally: {:?}",
        report.kill_paths
    );
    assert_eq!(
        report.summary_line(),
        "killed=1 survived=0 bad=0 skipped=0 restored=yes",
        "the historical summary string must not change: a hang kill rides in `killed`"
    );
    assert!(
        report.timeout_line().contains("hangs_killed=1"),
        "the verdict is on the timeout line: {:?}",
        report.timeout_line()
    );
    assert!(
        report.passes(),
        "an expected hang must close a row, not block a round: {}",
        report.text()
    );
    assert!(report.restored, "the hung edit is still put back");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_unlabelled_hang_stays_a_surprise_and_blocks_closure_sam() {
    let dir = write_synth_tree("surprise");
    let round = synth_round(
        "surpriseround",
        SWEEP_FILES,
        SWEEP_TARGETS,
        SURPRISE_MUTANTS,
        Classify::Runtime,
        None,
    );
    let view: RoundView<'_> = round.select_targets(&[]);
    // Unlabelled, derived bound, and the child never finishes even on the wider confirmation run.
    let mut backend = Scripted::bounded(&[PASSED, "", ""], &[1, 2]);
    let opts = SweepOptions {
        baseline: true,
        ..Default::default()
    };
    let report: Report = sweep(&view, &dir, &opts, &mut backend);

    assert_eq!(
        report.hangs, 0,
        "nothing was labelled, so nothing is credited"
    );
    assert_eq!(report.killed, 0, "a surprise is not a kill");
    assert_eq!(report.timed_out, 1, "{}", report.text());
    assert_eq!(report.rows[0].status, Status::TimedOut);
    assert_eq!(report.rows[0].flag, "HUNG");
    assert_eq!(
        backend.calls.len(),
        3,
        "baseline, first attempt, one confirmation: {}",
        report.text()
    );
    assert!(
        !report.passes(),
        "an ungraded row cannot close a round: {}",
        report.text()
    );
    assert!(report.restored, "the tree is clean despite the hang");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_slow_build_is_confirmed_and_graded_normally_sam() {
    let dir = write_synth_tree("confirm");
    let round = synth_round(
        "confirmround",
        SWEEP_FILES,
        SWEEP_TARGETS,
        SURPRISE_MUTANTS,
        Classify::Runtime,
        None,
    );
    let view: RoundView<'_> = round.select_targets(&[]);
    // Hit the derived bound once, then finish when given more room.
    let mut backend = Scripted::bounded(&[PASSED, "", PASSED], &[1]);
    let opts = SweepOptions {
        baseline: true,
        ..Default::default()
    };
    let report: Report = sweep(&view, &dir, &opts, &mut backend);

    assert_eq!(
        backend.bounds.len(),
        3,
        "one retry, not a retry loop: {:?}",
        backend.bounds
    );
    let derived = match backend.bounds[1] {
        RunBound::Seconds(s) => s,
        RunBound::None => panic!("mutant runs must be bounded by default"),
    };
    assert_eq!(
        backend.bounds[0],
        RunBound::Seconds(mutate::BASELINE_CEILING_SECS),
        "the baseline is bounded too, by a deliberately loose ceiling rather than by itself"
    );
    assert_eq!(
        backend.bounds[2],
        RunBound::Seconds(derived * mutate::CONFIRM_BOUND_MULT),
        "the confirmation run is wider by the documented multiple"
    );
    assert_eq!(report.timed_out, 0, "{}", report.text());
    assert_eq!(report.hangs, 0);
    // A scripted baseline returns instantly, so the timing is floored at one second and the derived mutant
    // bound is what one second calibrates to - not zero, which is the derive-again sentinel.
    assert_eq!(
        backend.bounds[1],
        RunBound::Seconds(mutate::derive_bound(1)),
        "mutant runs get the bound derived from the baseline measurement"
    );
    assert_eq!(
        report.rows[0].second,
        format!(
            "completed on a confirmation run after a derived-bound timeout at {}s",
            mutate::derive_bound(1)
        ),
        "the row carries its provenance"
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn an_explicit_bound_reaches_the_child_and_is_not_second_guessed_sam() {
    let dir = write_synth_tree("explicit");
    let round = synth_round(
        "explicitround",
        SWEEP_FILES,
        SWEEP_TARGETS,
        SURPRISE_MUTANTS,
        Classify::Runtime,
        None,
    );
    let view: RoundView<'_> = round.select_targets(&[]);
    let mut backend = Scripted::bounded(&[PASSED, ""], &[1]);
    let opts = SweepOptions {
        baseline: true,
        timeout_secs: 42,
        ..Default::default()
    };
    let report: Report = sweep(&view, &dir, &opts, &mut backend);

    assert_eq!(
        backend.bounds[1],
        RunBound::Seconds(42),
        "the caller's number reaches the child verbatim"
    );
    assert_eq!(
        backend.calls.len(),
        2,
        "an explicit bound is policy, so a hit on it is already the answer"
    );
    assert_eq!(report.timed_out, 1, "{}", report.text());
    assert!(
        !report.bound_note.contains("derived"),
        "an explicit bound must not claim to be derived: {:?}",
        report.bound_note
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn unbounded_passes_no_bound_to_any_child_sam() {
    let dir = write_synth_tree("unbounded");
    let round = synth_round(
        "unboundedround",
        SWEEP_FILES,
        SWEEP_TARGETS,
        HANG_MUTANTS,
        Classify::Runtime,
        None,
    );
    let view: RoundView<'_> = round.select_targets(&[]);
    let mut backend = Scripted::bounded(&[PASSED, PASSED], &[]);
    let opts = SweepOptions {
        baseline: true,
        timeout_secs: mutate::UNBOUNDED,
        ..Default::default()
    };
    let _report: Report = sweep(&view, &dir, &opts, &mut backend);
    assert!(
        backend.bounds.iter().all(|b| *b == RunBound::None),
        "the opt-out must not hand a bound to any child: {:?}",
        backend.bounds
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn no_baseline_still_bounds_children_with_a_named_fallback_sam() {
    let dir = write_synth_tree("nobaseline");
    let round = synth_round(
        "nobaselineround",
        SWEEP_FILES,
        SWEEP_TARGETS,
        HANG_MUTANTS,
        Classify::Runtime,
        None,
    );
    let view: RoundView<'_> = round.select_targets(&[]);
    let mut backend = Scripted::bounded(&[""], &[0]);
    let opts = SweepOptions {
        baseline: false,
        ..Default::default()
    };
    let report: Report = sweep(&view, &dir, &opts, &mut backend);
    assert_eq!(
        backend.bounds[0],
        RunBound::Seconds(mutate::NO_BASELINE_BOUND_SECS),
        "with no measurement the child still cannot wait forever"
    );
    assert_eq!(
        backend.calls.len(),
        1,
        "no baseline run was asked for, so nothing else was spawned"
    );
    assert!(
        report.bound_note.contains("fallback"),
        "the note distinguishes an unmeasured number from a derived one: {:?}",
        report.bound_note
    );
    assert_eq!(
        report.hangs,
        1,
        "a label is graded even with no baseline pass: {}",
        report.text()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
// The ordering check at the end is a constant-value assertion on purpose; the allow is here rather than on a
// block because an attribute is not permitted on a labeled block expression statement.
#[allow(clippy::assertions_on_constants)]
fn derive_bound_floors_caps_and_scales_sam() {
    // A baseline measured at 0s still gets the floor: an unmeasured round must not produce a tight bound.
    assert_eq!(mutate::derive_bound(0), mutate::MIN_BOUND_SECS);
    // Past that, the baseline scales, so a genuinely slow round gets a genuinely slow bound.
    assert_eq!(
        mutate::derive_bound(1),
        mutate::MIN_BOUND_SECS + mutate::BOUND_MARGIN_MULT
    );
    assert_eq!(
        mutate::derive_bound(1000),
        1000 * mutate::BOUND_MARGIN_MULT + mutate::BOUND_MARGIN_SECS
    );
    // A cold from-scratch baseline is capped, or the sweep would sit for hours before noticing a hang.
    assert_eq!(mutate::derive_bound(100_000), mutate::MAX_BOUND_SECS);
    assert_eq!(
        mutate::derive_bound(u64::MAX),
        mutate::MAX_BOUND_SECS,
        "the arithmetic must saturate, not wrap"
    );
    // Deliberately a constant-value assertion (see the `allow` on this test): if a future edit inverts one of
    // the bound constants, the ceilings contradict each other and this must fail rather than pass vacuously.
    assert!(
        mutate::MIN_BOUND_SECS < mutate::MAX_BOUND_SECS
            && mutate::MAX_BOUND_SECS < mutate::BASELINE_CEILING_SECS
            && mutate::NO_BASELINE_BOUND_SECS < mutate::BASELINE_CEILING_SECS,
        "the constants must be ordered or the ceilings contradict each other"
    );
}

#[test]
fn parse_timeout_kw_separates_keywords_numbers_and_garbage_sam() {
    for kw in ["unbounded", "UNBOUNDED", " none ", "Off"] {
        assert_eq!(
            mutate::parse_timeout_kw(Some(kw.into())),
            mutate::UNBOUNDED,
            "{kw:?} must opt out of the bound"
        );
    }
    assert_eq!(mutate::parse_timeout_kw(Some("45".into())), 45);
    assert_eq!(mutate::parse_timeout_kw(Some("".into())), 0);
    assert_eq!(mutate::parse_timeout_kw(None), 0);
    assert_eq!(
        mutate::parse_timeout_kw(Some("soon".into())),
        0,
        "garbage falls back to the derived default rather than to unbounded"
    );
}

#[test]
fn killedhang_is_a_kill_between_the_other_paths_and_survived_sam() {
    assert!(
        Status::KilledHang.is_kill(),
        "a verdict must ride in killed"
    );
    assert!(!Status::TimedOut.is_kill(), "an unmeasured row must not");
    assert_eq!(Status::KilledHang.label(), "KILLED-HANG");
    let rows = vec![
        mutate::Row {
            name: "h",
            target: "bin",
            status: Status::KilledHang,
            line: Some(1),
            detail: String::new(),
            flag: String::new(),
            second: String::new(),
            code: String::new(),
        },
        mutate::Row {
            name: "t",
            target: "bin",
            status: Status::TimedOut,
            line: Some(1),
            detail: String::new(),
            flag: String::new(),
            second: String::new(),
            code: String::new(),
        },
        mutate::Row {
            name: "s",
            target: "bin",
            status: Status::Survived,
            line: Some(1),
            detail: String::new(),
            flag: String::new(),
            second: String::new(),
            code: String::new(),
        },
    ];
    let tally = Report::tally_for(&rows);
    let statuses: Vec<Status> = tally.iter().map(|(s, _)| *s).collect();
    assert_eq!(
        statuses,
        vec![Status::KilledHang, Status::Survived, Status::TimedOut],
        "the hang kill joins the kill group, ahead of SURVIVED, so recorded sweeps stay comparable"
    );
}

#[test]
fn a_backend_that_cannot_bound_says_so_instead_of_pretending_sam() {
    let dir = write_synth_tree("unbounded");
    let round = sweep_round();
    let view: RoundView<'_> = round.select_targets(&[]);
    // `Scripted::new` does not claim to bound, so the sweep must fall back rather than grade a fake hang.
    let mut backend = Scripted::new(&[PASSED, PASSED, PASSED, PASSED]);
    let opts = SweepOptions {
        baseline: true,
        timeout_secs: 30,
        ..Default::default()
    };
    let report: Report = sweep(&view, &dir, &opts, &mut backend);

    assert_eq!(report.timed_out, 0, "nothing hung, nothing was killed");
    assert_eq!(report.survived, 3);
    assert!(
        report
            .bound_note
            .contains("timeout_secs=30 ignored: this backend cannot bound"),
        "{:?}",
        report.bound_note
    );
    assert!(
        report.text().contains("timeout_secs=30 ignored"),
        "the ignored bound is printed: {}",
        report.text()
    );
    // And the fallback really is the unbounded path: `run` was used, so the child would have been waited on
    // forever had a real mutant hung. That is what the note exists to warn about.
    assert_eq!(backend.calls.len(), 4);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The default is *derived*, not absent: `timeout_secs == 0` means the sweep times its own baseline run and
/// bounds every mutant from that measurement (see `SweepOptions::timeout_secs` and `derive_bound`). This is the
/// change that makes a live sweep guaranteed to terminate, so a recorded number is no longer hostage to one
/// hang-inducing mutant. The word `unbounded` restores the old wait-forever path for reproducing a sweep recorded
/// before the bound existed. The env knob is checked through `parse_timeout` rather than by setting
/// `FIBMALLOC_MUTATE_TIMEOUT`, because `set_var` is `unsafe` in edition 2024 and these tests run in parallel, so
/// mutating a variable another test may be reading would be undefined behaviour, not merely a flake.
#[test]
fn timeout_is_derived_unless_asked_otherwise_sam() {
    assert_eq!(
        SweepOptions::default().timeout_secs,
        0,
        "0 is the derived-bound sentinel: a live sweep must not spawn an unbounded child by default"
    );
    assert_eq!(mutate::parse_timeout(None), 0, "unset means derive");
    assert_eq!(
        mutate::parse_timeout(Some("".into())),
        0,
        "empty means derive"
    );
    assert_eq!(mutate::parse_timeout(Some("1830".into())), 1830);
    assert_eq!(
        mutate::parse_timeout(Some(" 45 ".into())),
        45,
        "surrounding spaces"
    );
    assert_eq!(
        mutate::parse_timeout(Some("not-a-number".into())),
        0,
        "unparsable falls back to the derived bound rather than to a guess that could cut a slow build short"
    );
    assert_eq!(
        mutate::parse_timeout(Some("-5".into())),
        0,
        "a negative value is not a bound, it is a mistake"
    );
    // And the value reaches the options the harnesses actually use.
    let opts = options_from_env();
    assert_eq!(
        opts.timeout_secs,
        mutate::timeout_from_env(),
        "options_from_env must read the same knob it advertises"
    );
}

/// TIMED-OUT must be its own column label and its own kill-path bucket. A harness that reads recorded reports
/// matches on the label text, so reusing `BAD-MUT` would make a hang indistinguishable from a malformed edit in
/// the archived evidence, which is the difference between "the battery missed this" and "the edit never built".
#[test]
fn timed_out_has_its_own_label_and_bucket_sam() {
    assert_eq!(Status::TimedOut.label(), "TIMED-OUT");
    assert!(
        !Status::TimedOut.is_kill(),
        "a killed-by-the-harness process is not evidence the battery caught the edit"
    );
    let rows = vec![
        mutate::Row {
            name: "a",
            target: "t",
            status: Status::TimedOut,
            line: None,
            detail: String::new(),
            flag: String::new(),
            second: String::new(),
            code: String::new(),
        },
        mutate::Row {
            name: "b",
            target: "t",
            status: Status::Invalid,
            line: None,
            detail: String::new(),
            flag: String::new(),
            second: String::new(),
            code: String::new(),
        },
    ];
    let tally = Report::tally_for(&rows);
    assert_eq!(
        tally,
        vec![(Status::TimedOut, 1), (Status::Invalid, 1)],
        "both buckets appear, TIMED-OUT before BAD-MUT"
    );
}

// ---------------------------------------------------------------------------
// The code witness, wired through the sweep loop.
//
// `src/witness.rs` proves the fingerprinting on its own. What is checked here is the engine's half: that a scope
// is turned on only by request, that the reference is taken from the baseline's own build rather than whatever
// the cache holds, and that a row which cannot be fingerprinted prints a refusal instead of a blank. The last one
// matters most: `code=` is evidence, and a missing piece of evidence that renders like an unremarkable field is
// indistinguishable from a round that never asked for it.
// ---------------------------------------------------------------------------

/// The tool's own test binary, as cargo prints it: `Running tests/x.rs (dir/name-hash)`. It is an ELF with the
/// `fibmalloc_sam_tools` symbols the witness scopes over, so the sweep reads real bytes rather than a fixture.
fn self_artifact_line() -> String {
    format!(
        "running 12 tests\ntest result: ok. 12 passed; 0 failed; 0 ignored; measured\n\
         Running tests/selftest.rs ({})\n",
        std::env::current_exe().unwrap().display()
    )
}

#[test]
fn code_scope_is_off_unless_asked_and_leaves_the_field_empty_sam() {
    let dir = write_synth_tree("codescope-off");
    let round = sweep_round();
    let view: RoundView<'_> = round.select_targets(&[]);
    let mut backend = Scripted::new(&[PASSED]);
    // The default options carry no scope, which is every committed round in this tree.
    let report = sweep(&view, &dir, &SweepOptions::default(), &mut backend);
    assert!(report.rows.iter().all(|r| r.code.is_empty()));
    // And the printed rows are byte-what they were before the field existed: an empty code adds no segment, so
    // reports written before this feature still read the same as reports written after it.
    assert!(!report.text().contains("code="), "{}", report.text());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_requested_scope_fingerprints_the_baseline_and_closes_a_survivor_sam() {
    let dir = write_synth_tree("codescope-on");
    let round = sweep_round();
    let view: RoundView<'_> = round.select_targets(&[]);
    let line = self_artifact_line();
    // Both the baseline and the mutant name the same artifact, which is the inert case: the mutant's source edit
    // is never compiled, so the executed bytes cannot differ, and the witness is the only evidence available.
    let mut backend = Scripted::new(&[&line]);
    let opts = SweepOptions {
        baseline: true,
        code_scope: vec!["fibmalloc_sam_tools::witness".to_string()],
        ..SweepOptions::default()
    };
    let report = sweep(&view, &dir, &opts, &mut backend);
    assert!(
        !report.baseline_note.contains("code witness unavailable"),
        "the baseline fingerprint should have worked: {}",
        report.baseline_note
    );
    let survivor = report
        .rows
        .iter()
        .find(|r| r.status == Status::Survived)
        .expect("the scripted round yields a survivor");
    assert_eq!(survivor.code, "code=IDENTICAL");
    // `proves_inert` additionally requires that no scoped name was left unmeasured, so this asserts the digest
    // covered every symbol in scope rather than only the ones with a size.
    assert!(
        !survivor.code.contains("unmeasured"),
        "an unmeasured symbol would block the inert claim: {}",
        survivor.code
    );
    // The token renders, and renders as a trailing detail segment before the flag: the behavioural verdict leads
    // the line and the machine evidence qualifies it, which is the correct order of authority - the witness can
    // close a survivor, it cannot overturn a kill.
    let text = report.text();
    assert!(text.contains("| code=IDENTICAL"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_run_that_names_no_artifact_refuses_rather_than_going_blank_sam() {
    let dir = write_synth_tree("codescope-noart");
    let round = sweep_round();
    let view: RoundView<'_> = round.select_targets(&[]);
    let mut backend = Scripted::new(&[PASSED]);
    // A scripted fixture prints no `Running` line, so there is no binary to fingerprint. The row has to say that
    // rather than print a field a reader would otherwise take for a passed check.
    let opts = SweepOptions {
        baseline: true,
        code_scope: vec!["fibmalloc_sam_tools::witness".to_string()],
        ..SweepOptions::default()
    };
    let report = sweep(&view, &dir, &opts, &mut backend);
    assert!(
        report
            .baseline_note
            .contains("code witness unavailable: no artifact path in the run output"),
        "{}",
        report.baseline_note
    );
    assert!(
        report.rows.iter().all(|r| r.code.starts_with("code=none(")),
        "every row says why it has no fingerprint, not nothing: {:?}",
        report.rows.iter().map(|r| &r.code).collect::<Vec<_>>()
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_needle_matching_no_symbol_refuses_instead_of_claiming_an_empty_pass_sam() {
    let dir = write_synth_tree("codescope-nomatch");
    let round = sweep_round();
    let view: RoundView<'_> = round.select_targets(&[]);
    // A real artifact this time, so the refusal comes from the scope, not from a missing file: the witness found
    // thousands of function symbols and not one of them matched. A digest over no names is the degenerate case
    // where "identical" is vacuously true, and printing `code=IDENTICAL` there would close a survivor on nothing.
    let line = self_artifact_line();
    let mut backend = Scripted::new(&[&line]);
    let opts = SweepOptions {
        baseline: true,
        code_scope: vec!["no_such_crate::no_such_mod".to_string()],
        ..SweepOptions::default()
    };
    let report = sweep(&view, &dir, &opts, &mut backend);
    assert!(
        report.baseline_note.contains("matched none of the ")
            && report
                .baseline_note
                .contains("function symbols in the artifact"),
        "the refusal should name the scope, not just say unavailable: {}",
        report.baseline_note
    );
    let survivor = report
        .rows
        .iter()
        .find(|r| r.status == Status::Survived)
        .expect("the scripted round yields a survivor");
    assert!(
        survivor.code.starts_with("code=none(") && !survivor.code.contains("IDENTICAL"),
        "an unscoped witness must not read as inert: {}",
        survivor.code
    );
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_hung_run_refuses_a_fingerprint_because_it_never_finished_sam() {
    let dir = write_synth_tree("codescope-hang");
    // One mutant, labelled `[hangs]`, so the timeout is the expected verdict and the row comes from `hang_row`.
    let round = synth_round(
        "synth",
        SWEEP_FILES,
        SWEEP_TARGETS,
        HANG_MUTANTS,
        Classify::Runtime,
        None,
    );
    let view: RoundView<'_> = round.select_targets(&[]);
    // A baseline that completes, then the mutant run that is killed for exceeding the bound.
    let mut backend = Scripted::bounded(&[PASSED], &[1]);
    let opts = SweepOptions {
        baseline: true,
        timeout_secs: 5,
        code_scope: vec!["fibmalloc_sam_tools::witness".to_string()],
        ..SweepOptions::default()
    };
    let report = sweep(&view, &dir, &opts, &mut backend);
    let row = report
        .rows
        .iter()
        .find(|r| r.name == "survives")
        .expect("the hang mutant's row");
    // No fingerprint, whatever the artifact on disk happens to be: the child was stopped mid-run, so a digest of
    // the binary cargo named in truncated output would be a claim about a build whose tests never completed.
    assert_eq!(row.code, "code=none(run bound hit)");
    let _ = std::fs::remove_dir_all(&dir);
}
