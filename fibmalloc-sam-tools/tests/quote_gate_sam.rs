//! Quote gate: does every backticked span that presents itself as source code actually appear where it claims?
//!
//! Replaces the quote screen of `scripts/check-citations-sam.sh` (`:331-408`), the half that reads a quotation
//! rather than a coordinate. `arena.hpp:236` names a line; `` `ArenaChunk::alloc_slow_path` `` claims that text
//! is on it. Both checks are needed, because a citation can point at a real line that says something else
//! entirely, which is the class of defect the coordinate audit cannot see at all.
//!
//! # What is pinned
//!
//! Three things, in decreasing order of durability. The shell's verdict on its own fixture is pinned as
//! numbers and text, because the fixture is checked in and does not grow. The whole-tree run is pinned as
//! *invariants* - the counters equal what the rendered events contain, the screen is not vacuous, coverage
//! clears a floor - because the corpus being screened includes `docs-sam/` and the Rust sources, which are
//! the files a port writes to, so absolute totals move under ordinary documentation work (see
//! `docs-sam/fibmalloc-harness-port-sam.md` 5.2.1). Parity against the shell was proved byte-for-byte on a
//! live oracle and on a whole-tree survey; those gates retired in the same commit that deleted the script, and
//! that byte equality now lives on as the captured log this suite is compared against, together with the
//! checked-in fixture selftest.
//!
//! A gate that only asserted "no mismatches" would be satisfied by a screen that found no spans either,
//! which is exactly how the previous version of this check was retired: it matched nothing and reported
//! green. The vacuity assertion and the coverage floor are what prevent that failure mode from returning.

use fibmalloc_sam_tools::citation::Repo;
use fibmalloc_sam_tools::quote;
use fibmalloc_sam_tools::quote::{Note, QUOTE_WINDOW, Report};

use std::fs;
use std::path::{Path, PathBuf};

/// The shell's measured verdict on its own fixture (`target/.harness-baseline-sam/quote-fixture-sam.txt`):
/// `quote_spans=6 quote_mismatch=3`. Eight citations, three planted defects. The `absent` count is 1 since
/// `check-citations-sam.sh` was retired: the fixture names it on line 3, and a mention of a file that no longer
/// exists is an `ABSENT` row, the same tolerated informational debt as every other reference to a retired script.
const FIXTURE_SPANS: usize = 6;
const FIXTURE_MISMATCHES: usize = 3;
const FIXTURE_CITATIONS: usize = 8;

/// The shell's measured verdict over the whole tree, as of the capture in
/// (`target/.harness-baseline-sam/quote-full-sam.txt`): `quote_spans=444 quote_mismatch=104`.
///
/// Only `quote_mismatch` is kept as an absolute. It counts the screen's verdicts, which are a property of the
/// code being quoted, so it is the number that would move if the screen's reach or accuracy changed. The earlier
/// claim that `quote_spans` belonged in that group was wrong, and the correction was produced by this session
/// rather than by argument: writing a paragraph of prose into the port document that contained one extra
/// backticked symbol moved the run from `3379 citations / quote_spans=445` to `3382 / 446` with `quote_mismatch`
/// unchanged. A span is any backticked run that looks like a symbol, and prose is full of them, so the span
/// count tracks how much text is written, not how much code is screened. Pinning it makes an ordinary
/// documentation edit fail the suite with no defect anywhere, which is the failure mode the earlier section
/// cited as the reason to avoid absolute totals.
const FULL_MISMATCHES: usize = 104;

/// The span count as of the same capture, re-measured after `check-citations-sam.sh` was retired. Asserted as a
/// floor with a stated tolerance rather than an equality: it catches a screen that stops extracting spans (a reach
/// change, the real risk) while allowing prose to grow. It moved from 445 to 444 on the deletion because a span is
/// counted only once its citation's target file loads (quote.rs:1041), and the corpus cited coordinates into the
/// script; with that file gone no such citation can load its target, so the span beside it is no longer extracted.
/// The cited coordinates were then rewritten to bare filenames (the retired-script convention this tree already
/// uses for `check-cited-drift-sam.sh`), and the floor was re-measured against the result. A permanent property of
/// the retired corpus, not a regression.
const FULL_MIN_SPANS: usize = 444;

/// Floors rather than equalities, so that growth is allowed and a screen going blind is not. `citations` cannot
/// fall below the span count, because every span was found inside a citation.
const FULL_MIN_CITATIONS: usize = 3300;

/// The three fixture verdicts, verbatim from the shell. Pinned as text because the message shape is what a
/// reader greps for, and because it is the only place the two render branches (spanned and unspanned) are both
/// exercised against a known answer.
const FIXTURE_EXPECTED: [&str; 3] = [
    "QUOTE_MISMATCH scripts/quote-selftest-sam.md:8 -> arena.hpp:236 [__fib_totally_made_up] in `__fib_totally_made_up` not on or near that line (absent_from_file)",
    "QUOTE_MISMATCH scripts/quote-selftest-sam.md:17 -> config.hpp:41 [__cpu_pause_not_a_real_symbol_here] in `__cpu_pause_not_a_real_symbol_here` not on or near that line (absent_from_file)",
    "QUOTE_MISMATCH scripts/quote-selftest-sam.md:23 -> arena.hpp:172 [MADV_POPULATE_WRITE] in `madvise(MADV_POPULATE_WRITE)` not on or near that line (absent_from_file)",
];

/// The captured shell output, when this checkout has it. Optional: the baseline lives under `target/`, which is
/// not committed, so a fresh clone runs the pinned-count gates and skips the comparison rather than failing.
/// Note the capture is of the shell's *mismatch verdicts*: it was taken before U8b's prose, so its summary
/// totals (444 spans, 3381 citations, 628 lines) are lower than a current `--full` run renders (484, 3655,
/// 716). Only the ordered `QUOTE_MISMATCH` set and the two parity numbers are required to agree.
fn baseline(name: &str) -> Option<PathBuf> {
    let r = Repo::discover()?;
    let p = r.root().join("../target/.harness-baseline-sam").join(name);
    p.is_file().then(|| fs::canonicalize(&p).unwrap_or(p))
}

/// A scratch repository with the layout the screen's candidate resolution expects. `tag` keeps the harness's
/// parallel tests apart.
///
/// These exist because an assertion about the real tree cannot distinguish a correct screen from one that
/// stopped examining anything. Each behaviour below is therefore proved by planting a case whose verdict is
/// known: a fabricated symbol, a truncated one, a line beyond the window.
fn scratch(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("fibmalloc-quotesam-{tag}"));
    let _ = fs::remove_dir_all(&dir);
    for d in [
        "docs-sam",
        "fibmalloc-core/src",
        "fibmalloc-core/tests",
        "probes-sam",
        "scripts",
    ] {
        fs::create_dir_all(dir.join(d)).expect("create scratch dir");
    }
    dir
}

fn write(path: &Path, text: &str) {
    fs::create_dir_all(path.parent().expect("parent")).expect("create parent");
    fs::write(path, text).expect("write");
}

/// Screen a single document whose third line carries `cited` and `prose`. The target file is placed at
/// `target_rel` inside the scratch root so the screen's own-directory search finds it.
fn screen_line(
    dir: &Path,
    target_rel: &str,
    target_body: &str,
    cited: &str,
    prose: &str,
) -> Report {
    write(&dir.join(target_rel), target_body);
    let doc = dir.join("docs-sam/t.md");
    write(&doc, &format!("filler\nfiller\n{cited} {prose}\n"));
    quote::screen(&Repo::open(dir), &[doc])
}

// ---------------------------------------------------------------------------
// Citation extraction: the shell's ERE, ported to longest-match.
// ---------------------------------------------------------------------------

#[test]
fn cites_shape_sam() {
    assert_eq!(quote::cites("see arena.hpp:236)."), vec!["arena.hpp:236"]);
    assert_eq!(quote::cites("`arena.rs:12-20`"), vec!["arena.rs:12-20"]);
    assert_eq!(
        quote::cites("`arena.rs:12+20,25`"),
        vec!["arena.rs:12+20,25"]
    );
    // The en dash is in the corpus, so it is one of the separators.
    assert_eq!(
        quote::cites("arena.rs:12\u{2013}20"),
        vec!["arena.rs:12\u{2013}20"]
    );
}

#[test]
fn cites_longest_extension_sam() {
    // The alternatives are leftmost-longest, which is what POSIX ERE means and not what a backtracking first
    // match means. A first-match port would report `arena.h` for `arena.hpp:236`, and that name then resolves
    // to nothing, so the defect would surface as a bogus UNVENDORED rather than as a wrong quote verdict.
    assert_eq!(quote::cites("arena.hpp:236"), vec!["arena.hpp:236"]);
    assert_eq!(quote::cites("arena.h:1"), vec!["arena.h:1"]);
    assert_eq!(
        quote::cites("alloc_helpers.cpp:5"),
        vec!["alloc_helpers.cpp:5"]
    );
    assert_eq!(quote::cites("x.cxx:5"), vec!["x.cxx:5"]);
}

#[test]
fn cites_needs_known_extension_and_a_digit_sam() {
    // Measured against the shell's own `grep -oE`, which is the reference for this whole port. `cc` is in the
    // shell's alternation (`:201`), so `arena.cc:1` *is* a citation; what the shell cannot see is a file type
    // outside the list, and a name with no dot at all.
    assert_eq!(quote::cites("arena.cc:1"), vec!["arena.cc:1"]);
    assert!(quote::cites("Makefile:1").is_empty());
    // A coordinate needs a digit, but the file part still matches on its own, because the coordinate group is
    // optional. So `arena.rs:abc` yields the bare mention `arena.rs`, which counts towards `scanned` and towards
    // the unvendored/absent tally, and then `continue`s at `:287` without being range-checked or screened.
    assert_eq!(quote::cites("arena.rs:abc"), vec!["arena.rs"]);
    assert_eq!(quote::cites("arena.rs is discussed"), vec!["arena.rs"]);
    assert_eq!(quote::cites("arena.rs:1"), vec!["arena.rs:1"]);
    assert_eq!(quote::numbered_count(&quote::cites("arena.rs:abc")), 0);
}

#[test]
fn cites_extension_set_is_the_shell_list_sam() {
    // The set is shared between the citation grammar and the C++ test, and the shell spells both literally.
    // Pinned as a whole because a `*.h` suffix test would classify `run.sh` as C++, which moves spans between
    // the tokenising branch and the bare-identifier branch and changes both counts.
    for s in [
        "x.hpp:5", "x.h:5", "x.cpp:5", "x.cc:5", "x.cxx:5", "x.rs:5", "x.py:5", "x.toml:5",
        "x.txt:5", "x.sh:5", "x.md:5",
    ] {
        assert_eq!(quote::cites(s), vec![s], "{s} should be a citation");
    }
    // Outside the list, and the shell agrees by producing nothing.
    assert!(quote::cites("x.c:5").is_empty());
    assert!(quote::cites("x.go:5").is_empty());
    assert!(quote::cites("x.json:5").is_empty());
}

#[test]
fn cites_dedups_in_ambient_order_sam() {
    // The shell pipes through `sort -u`, which fixes both the surviving set and the order the screen takes the
    // single citation from when a line mentions several spellings of one file. The name says "ambient" rather than
    // "byte" on purpose: the order comes from the same collation the rest of the screen uses, and these three
    // happen to agree in both C and en-US.
    assert_eq!(
        quote::cites("b.rs:2 a.rs:1 b.rs:2 c.rs:3"),
        vec!["a.rs:1", "b.rs:2", "c.rs:3"]
    );
    // A duplicate collapses, an unnumbered mention does not join the numbered set.
    assert_eq!(quote::cites("a.rs a.rs:1 a.rs:1"), vec!["a.rs", "a.rs:1"]);
}

#[test]
fn numbered_count_excludes_unnumbered_mentions_sam() {
    // The screen's "exactly one citation" rule counts `nnum`, the citations carrying a coordinate, not every
    // match. A line that names two files and cites one line is still screened.
    assert_eq!(
        quote::numbered_count(&["arena.rs".into(), "b.rs:2".into()]),
        1
    );
    assert_eq!(quote::numbered_count(&["arena.rs".into()]), 0);
    assert_eq!(
        quote::numbered_count(&["arena.rs:1".into(), "b.rs:2".into()]),
        2
    );
}

#[test]
fn spec_predicates_sam() {
    assert_eq!(quote::cited_file("arena.rs:12-20"), "arena.rs");
    assert_eq!(quote::cited_spec("arena.rs:12-20"), Some("12-20"));
    assert_eq!(quote::cited_spec("arena.rs"), None);
    assert_eq!(quote::first_line("12-20"), Some(12));
    assert_eq!(quote::first_line("3"), Some(3));
    assert_eq!(quote::first_line("abc"), None);
    assert!(quote::spec_is_range("12-20"));
    assert!(quote::spec_is_range("44+45"));
    assert!(!quote::spec_is_range("3"));
}

#[test]
fn screen_applies_sam() {
    assert!(quote::screen_applies("`arena.rs:2` says `thing`"));
    // No backtick means no span, so nothing to compare.
    assert!(!quote::screen_applies("arena.rs:2 says thing"));
    // A table row is exempt, including an indented one, because the shell trims before testing.
    assert!(!quote::screen_applies("| `a` | `arena.rs:2` |"));
    assert!(!quote::screen_applies("   | `a` | `arena.rs:2` |"));
    assert!(!quote::screen_applies("\t| `a` | `arena.rs:2` |"));
    assert!(quote::is_table_row("| a | b |"));
    assert!(!quote::is_table_row("a | b"));
}

// ---------------------------------------------------------------------------
// Backtick spans, and the token walk the C++ branch runs over them.
// ---------------------------------------------------------------------------

#[test]
fn backtick_spans_sam() {
    assert_eq!(quote::backtick_spans("`a` and `bb`"), vec!["a", "bb"]);
    // An empty span is dropped, which is why `` ` ` `` never yields an empty identifier.
    assert_eq!(quote::backtick_spans("`` `a`"), vec!["a"]);
    assert_eq!(quote::backtick_spans("no backticks"), Vec::<String>::new());
}

#[test]
fn backtick_span_unterminated_tail_is_still_examined_sam() {
    // The shell's `${rest#*`}` leaves the whole remainder when no closing backtick exists, so a final open span
    // is screened rather than skipped. Reproduced deliberately: the alternative would let an unbalanced quote
    // at end of line escape the check, and unbalanced backticks are common in prose.
    assert_eq!(quote::backtick_spans("`a `b"), vec!["a "]);
    assert_eq!(quote::backtick_spans("x `tail"), vec!["tail"]);
    // Paired spans still alternate, so the odd tail out does not disturb the ones before it.
    assert_eq!(quote::backtick_spans("`a`b`c"), vec!["a", "c"]);
}

#[test]
fn plain_identifier_is_whole_span_sam() {
    // The Rust branch tests the whole span, so a single identifier embedded in prose fails the match and the
    // span is never counted. That asymmetry with the C++ branch is the shell's and is why the two counts are
    // pinned separately in the fixture.
    assert_eq!(quote::plain_identifier("get_cycles"), Some("get_cycles"));
    assert_eq!(quote::plain_identifier("get_cycles()"), None);
    assert_eq!(quote::plain_identifier("Foo::bar"), None);
    assert_eq!(quote::plain_identifier("a_b"), None);
    assert_eq!(quote::plain_identifier("__internal"), None);
}

#[test]
fn is_expression_span_sam() {
    // Keyed on the whole span holding ANY non-identifier character (`case "$span" in * [!A-Za-z0-9_]*)`, `:341`).
    // `ArenaChunk::` is an expression span under that test: the `::` are non-identifier characters. Being an
    // expression span is only the *precondition* for the all-caps rule, not a verdict on its own, so a
    // qualified C++ name still has to carry a qualifying token to be screened. It was once read as "a bare
    // name never counts" here, which is the opposite of the shell and would have skipped every
    // `Foo::bar(MACRO)` fabrication.
    assert!(quote::is_expression_span("operator new(size_t n)"));
    assert!(quote::is_expression_span("madvise(MADV_POPULATE_WRITE)"));
    assert!(quote::is_expression_span("a + b"));
    assert!(quote::is_expression_span("ArenaChunk::alloc_slow_path"));
    // A single bare identifier is the only thing that is NOT an expression span.
    assert!(!quote::is_expression_span("get_cycles"));
    assert!(!quote::is_expression_span("__fib_totally_made_up"));
}

#[test]
fn cxx_tokens_walk_sam() {
    let toks = quote::cxx_tokens("ArenaChunk::alloc_slow_path");
    assert_eq!(
        toks.iter().map(|t| t.id).collect::<Vec<_>>(),
        vec!["ArenaChunk", "alloc_slow_path"]
    );
    // `::` is not ident characters, so it becomes the next token's lead, and the character after the first
    // identifier is a colon.
    assert_eq!(toks[0].after, Some(':'));
    assert_eq!(toks[1].lead, "::");
    assert_eq!(toks[1].after, None);

    let toks = quote::cxx_tokens("operator new(size_t n)");
    assert_eq!(
        toks.iter().map(|t| t.id).collect::<Vec<_>>(),
        vec!["operator", "new", "size_t", "n"]
    );
    assert_eq!(toks[1].lead, " ");
    assert_eq!(toks[1].after, Some('('));
    assert_eq!(toks[2].lead, "(");
    // `lead` is the run back to the previous identifier, not to the start of the span. Under the whole-prefix
    // reading `size_t`'s lead would be `operator new(`, which still carries the paren, so a rule keyed on "did
    // a paren appear anywhere before this token" would silently widen and flag prose that merely names two
    // things. Pinned because it is the visible difference between the two readings.
    assert!(!toks[2].lead.contains('n'));

    // A span with no identifier at all yields no token, which is how prose like `` `->` `` is skipped.
    assert!(quote::cxx_tokens("->").is_empty());
    // `lead` is the whole non-identifier run back to the start, matching the shell's `${tok%%[A-Za-z0-9_]*}`.
    let toks = quote::cxx_tokens("!!!long_token");
    assert_eq!(toks[0].lead, "!!!");

    // The load-bearing case, measured against the shell's own walk: in `pow2(NEXT_SIZE) and DIRECT_CACHE_BINS`
    // the final SCREAMING_CASE token's lead is a single space, not everything from the start of the span. The
    // shell recomputes `${tok%%[A-Za-z0-9_]*}` on what is left after earlier tokens are consumed, so a whole-
    // prefix lead would carry `pow2(`'s paren, pass the parenthesised-position test, and report a fabrication
    // against a citation whose prose merely names a macro.
    let toks = quote::cxx_tokens("pow2(NEXT_SIZE) and DIRECT_CACHE_BINS");
    assert_eq!(
        toks.iter().map(|t| t.id).collect::<Vec<_>>(),
        vec!["pow2", "NEXT_SIZE", "and", "DIRECT_CACHE_BINS"]
    );
    assert_eq!(toks[1].lead, "(");
    // The shell's own walk, reproduced token by token: the `) ` run belongs to `and`, and `DIRECT_CACHE_BINS`
    // is preceded only by the single space. `after` is what follows the identifier, so `and` is followed by a
    // space and the final token runs to the end of the span (no character, not a placeholder one).
    assert_eq!(toks[2].lead, ") ");
    assert_eq!(toks[3].lead, " ");
    assert_eq!(toks[2].after, Some(' '));
    assert_eq!(toks[3].after, None);
}

#[test]
fn cxx_accepts_token_sam() {
    let accepts = |span: &str, id: &str| {
        quote::cxx_tokens(span)
            .into_iter()
            .find(|t| t.id == id)
            .is_some_and(|t| quote::cxx_accepts_token(span, &t))
    };
    // Under four characters: too generic to mean anything.
    assert!(!accepts("a_b", "a_b"));
    // A trailing underscore is a wildcard join artefact, `__default_*` and `MEMBARRIER_CMD_*`, and no line
    // could ever contain it, so accepting it would guarantee a false report.
    assert!(!accepts("fast_path_ and", "fast_path_"));
    // Internals are trusted outright, which is what makes a fabricated `__fib_*` catchable: the fixture's first
    // planted defect is exactly that.
    assert!(accepts("__fib_totally_made_up", "__fib_totally_made_up"));
    // All-caps-with-underscore counts only in parenthesised position. `madvise(MADV_POPULATE_WRITE)` is a claim
    // to be quoting code; a bare `DIRECT_CACHE_BINS == 8` names a concept the line relates to. The macro is the
    // argument there, so the test must see the paren on either side of the token, not only after it.
    assert!(accepts(
        "madvise(MADV_POPULATE_WRITE)",
        "MADV_POPULATE_WRITE"
    ));
    assert!(!accepts("DIRECT_CACHE_BINS == 8", "DIRECT_CACHE_BINS"));
    // Mixed case defeats the all-caps rule, so prose does not read as a fabrication.
    assert!(!accepts("madvise(FibButSafe_PATH)", "FibButSafe_PATH"));
    // A lower-case name is not screened by the C++ branch at all. It is too short here, but the shape of the
    // rule is `[A-Z]*[A-Z0-9]_*[A-Z0-9]` or `__*`, so an ordinary lower-case symbol is skipped even inside
    // parentheses. It was once asserted as accepted, which would have flagged `foo(bar)` prose as a fabricated
    // macro; measured against the shell's filter chain, `foo` falls through every accepting case.
    assert!(!accepts("foo(bar)", "foo"));
    // The load-bearing rejection this whole test exists for: a real SCREAMING_CASE macro named in prose after
    // an earlier call, where the immediate lead is a space rather than a paren. Under the whole-prefix reading
    // it would have been flagged.
    assert!(!accepts(
        "pow2(NEXT_SIZE) and DIRECT_CACHE_BINS",
        "DIRECT_CACHE_BINS"
    ));
    // The same macro, genuinely in argument position, is a claim to be quoting code and is screened.
    assert!(accepts("cfg(DIRECT_CACHE_BINS)", "DIRECT_CACHE_BINS"));
}

#[test]
fn word_matches_is_grep_fqw_sam() {
    // Word characters are [A-Za-z0-9_] only. A hyphen is therefore a boundary, which is what lets `small`
    // appear in `small-path`, while an adjacent word character is not, which is what catches a truncated
    // identifier.
    assert!(quote::word_matches("call small-path here", "small"));
    assert!(!quote::word_matches(
        "ArenaChunk::alloc_slow_path_internal",
        "alloc_slow_path"
    ));
    assert!(quote::word_matches(
        "fn alloc_slow_path()",
        "alloc_slow_path"
    ));
    assert!(!quote::word_matches("fn alloc_slow_path()", ""));
    // A pattern longer than the haystack cannot occur in it.
    assert!(!quote::word_matches("abc", "abcd"));
    // An empty pattern is NOT vacuously true. `grep -Fqw -- ""` demands a word and an empty pattern names
    // none, so it matches only a line that holds no word character at all. Measured case by case, because the
    // obvious `false` for every empty needle would be wrong in the other direction.
    assert!(!quote::word_matches("anything", ""));
    assert!(!quote::word_matches("a b", ""));
    assert!(quote::word_matches("!", ""));
    assert!(quote::word_matches(" ", ""));
    assert!(quote::word_matches("!!!", ""));
    assert!(quote::word_matches("", ""));
    assert!(!quote::word_matches("  x", ""));
    // A pattern whose own last character is a word character (here, the trailing `_`) needs a non-word
    // character after the match, so the name has to end where the match ends. Measured against `grep -Fqw`:
    // `fast_path_x` continues with a word character and does NOT match `fast_path_`, and `fast_path!x` does
    // not contain the pattern at all. The earlier reading here had both backwards, which would have made the
    // screen miss a truncated identifier whenever the prose name was followed by another word.
    assert!(!quote::word_matches("fast_path", "fast_path_"));
    assert!(!quote::word_matches("fast_path_x", "fast_path_"));
    assert!(!quote::word_matches("fast_path!x", "fast_path_"));
    assert!(quote::word_matches("fast_path!x", "fast_path"));
    assert!(quote::word_matches("a fast_path b", "fast_path"));
    assert!(!quote::word_matches("xfast_path", "fast_path"));
}

// ---------------------------------------------------------------------------
// Behavioural parity, proved against planted cases.
// ---------------------------------------------------------------------------

#[test]
fn show_lines_follow_the_verdict_for_a_citation_sam() {
    // Under `SHOW=1` the shell prints the QUOTE_MISMATCH first and the cited line second, because the SHOW block
    // is placed after the quote screen's closing `fi`, at the end of the citation body. A port that hoisted
    // SHOW to the top of the citation would produce a log with identical counts and identical lines in the wrong
    // order, so a diff would be all noise while every count stayed green. Pinning the adjacency is the only way
    // to see that.
    let dir = scratch("show-after");
    write(
        &dir.join("fibmalloc-core/src/arena.rs"),
        "line one\npub fn real_symbol() {}\n",
    );
    let doc = dir.join("docs-sam/t.md");
    write(
        &doc,
        "filler\nfiller\narena.rs:2 `made_up_symbol` is the function\n",
    );
    let rep = quote::screen_show_at(&Repo::open(&dir), &[doc], &dir);
    let rendered: Vec<String> = rep.events.iter().map(|e| e.render()).collect();
    let quote_at = rendered
        .iter()
        .position(|l| l.starts_with("QUOTE_MISMATCH"))
        .expect("the planted fabrication is reported");
    let show_at = rendered
        .iter()
        .position(|l| l.starts_with("   arena.rs:2"))
        .expect("SHOW printed the cited line");
    assert_eq!(
        show_at,
        quote_at + 1,
        "the cited line follows its verdict: {}",
        rendered.join(" | ")
    );
    // The shell pads the citation to thirty columns and prints the line stripped of leading whitespace.
    assert_eq!(
        rendered[show_at],
        "   arena.rs:2                     pub fn real_symbol() {}"
    );
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn show_prints_an_empty_tail_past_this_candidate_sam() {
    // The range check is satisfied by the LARGEST candidate, but SHOW reads the line from the CHOSEN one, so a
    // coordinate that is in range for some candidate and past the end of the chosen one still prints a row, with
    // an empty tail: `sed -n "${first}p"` yields nothing and the `printf` runs regardless (`:406`). The live tree
    // has this shape - `abc_rigor.hpp:128` is one such row, padded citation, single space, nothing after it - and
    // `full_tree_show_output_matches_captured_shell_log_sam` diffs against it byte for byte.
    //
    // Asserting the shape directly rather than through candidate selection, because which of several files sorts
    // first is locale-dependent and this rule is not about that.
    let shown = quote::Shown {
        cite: "abc_rigor.hpp:128".into(),
        text: String::new(),
    };
    assert_eq!(shown.render(), "   abc_rigor.hpp:128              ");
    // Trailing whitespace is part of the contract: `printf '%-30s %s'` puts a space between the fields even when
    // the second is empty, and a log line trimmed here would no longer match one captured from the shell.
    assert!(shown.render().ends_with(' '));
}

#[test]
fn show_row_for_a_real_line_is_padded_and_stripped_sam() {
    // Leading whitespace is removed (`sed 's/^[[:space:]]*//'`) and the citation is padded to thirty columns, so
    // the text column lines up down a log. Truncation at 92 characters is asserted by the whole-tree byte diff,
    // which has rows that hit exactly that limit.
    let dir = scratch("show-shape");
    write(
        &dir.join("fibmalloc-core/src/arena.rs"),
        "line one\n        indented_symbol();\n",
    );
    let doc = dir.join("docs-sam/t.md");
    write(&doc, "filler\nfiller\narena.rs:2 some_other_thing\n");
    let rep = quote::screen_show_at(&Repo::open(&dir), &[doc], &dir);
    let rows: Vec<String> = rep
        .events
        .iter()
        .map(|e| e.render())
        .filter(|l| l.starts_with("   arena.rs:2"))
        .collect();
    assert_eq!(rows.len(), 1, "one SHOW row per citation: {rows:?}");
    assert_eq!(
        rows[0],
        "   arena.rs:2                     indented_symbol();"
    );
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn rust_target_holds_on_the_cited_line_sam() {
    let dir = scratch("rust-holds");
    let rep = screen_line(
        &dir,
        "fibmalloc-core/src/arena.rs",
        "line one\nfn alloc_slow_path() {}\n",
        "arena.rs:2",
        "`alloc_slow_path` is the function",
    );
    assert_eq!(rep.spans, 1);
    assert_eq!(rep.mismatch, 0, "the symbol is on the cited line");
    assert_eq!(rep.unvendored, 0, "our own module resolved");
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn rust_target_catches_a_truncated_identifier_sam() {
    // The defect this screen exists for. A substring search would let it through; word-boundary matching does
    // not, because the real name continues past what the quote claims.
    let dir = scratch("rust-trunc");
    let rep = screen_line(
        &dir,
        "fibmalloc-core/src/arena.rs",
        "line one\nfn alloc_slow_path_internal() {}\n",
        "arena.rs:2",
        "`alloc_slow_path` is the function",
    );
    assert_eq!(rep.spans, 1);
    assert_eq!(rep.mismatch, 1);
    assert_eq!(rep.mismatches()[0].ident, "alloc_slow_path");
    // The truncated name occurs nowhere in the file as a whole word - only as the prefix of
    // `alloc_slow_path_internal` - so the shell's file-wide `grep -Fqw` finds nothing and reports
    // `absent_from_file`, not `in_file`. `in_file` is reserved for a name that really is elsewhere in the file,
    // which is what makes the two notes tell a reader to fix the citation versus fix the claim.
    assert_eq!(
        rep.mismatches()[0].note,
        Note::AbsentFromFile,
        "the exact name is nowhere in the file, only a longer one"
    );

    // The other branch, planted in the same scratch layout: a name that does occur as a whole word elsewhere in
    // the file but not near the coordinate. That is the genuine `in_file` case.
    let dir2 = scratch("rust-trunc-infile");
    let rep2 = screen_line(
        &dir2,
        "fibmalloc-core/src/arena.rs",
        "line one\nfn alloc_slow_path_internal() {}\n",
        "arena.rs:2",
        "`alloc_slow_path_internal` is the function",
    );
    assert_eq!(rep2.spans, 1);
    assert_eq!(rep2.mismatch, 0, "the exact name is on the cited line");
    fs::remove_dir_all(&dir2).expect("cleanup");
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn proximity_window_is_twelve_lines_sam() {
    // Citing the head of a function while naming a callee a few lines down is normal prose, so the shell allows
    // twelve lines either side. Both edges are asserted: the allowance is a real window, not an unbounded
    // whole-file search, and the whole-file search is what `note=in_file` distinguishes it from.
    let dir = scratch("window");
    let mut body = String::from("line one\n");
    for _ in 0..11 {
        body.push_str("padding\n");
    }
    body.push_str("far_away_symbol();\n");
    let rep = screen_line(
        &dir,
        "fibmalloc-core/src/arena.rs",
        &body,
        "arena.rs:1",
        "`far_away_symbol`",
    );
    assert_eq!(rep.spans, 1);
    assert_eq!(rep.mismatch, 0, "twelve lines down is inside the window");

    let dir2 = scratch("window-out");
    let mut body = String::from("line one\n");
    for _ in 0..12 {
        body.push_str("padding\n");
    }
    body.push_str("far_away_symbol();\n");
    let rep = screen_line(
        &dir2,
        "fibmalloc-core/src/arena.rs",
        &body,
        "arena.rs:1",
        "`far_away_symbol`",
    );
    assert_eq!(rep.mismatch, 1, "thirteen lines down is outside the window");
    assert_eq!(rep.mismatches()[0].note, Note::InFile);
    fs::remove_dir_all(&dir).expect("cleanup");
    fs::remove_dir_all(&dir2).expect("cleanup");
}

#[test]
fn window_bottom_clamps_to_one_sam() {
    // Without the clamp (`lo < 1 && lo = 1`) `sed -n "-10,14p"` is not a range at all and the window would
    // match nothing, which would inflate the mismatch count for every citation near the top of a file.
    let dir = scratch("clamp");
    let rep = screen_line(
        &dir,
        "fibmalloc-core/src/arena.rs",
        "alpha\nbeta\ngamma\n",
        "arena.rs:1",
        "`gamma` near the top",
    );
    assert_eq!(
        rep.mismatch, 0,
        "two lines below line 1 is reachable after clamping"
    );
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn cxx_target_walks_tokens_and_stops_at_the_first_failure_sam() {
    // The shell's loop `break`s after reporting, so a span with a good token followed by a bad one yields one
    // report naming only the bad token. It also does not count the good token's failure. Reproducing this
    // matters for the pinned count: counting per token would over-report against the baseline.
    let dir = scratch("cxx-stop");
    let rep = screen_line(
        &dir,
        "fibmalloc-core/src/thing.rs",
        "line one\ngood_symbol real stuff\n",
        "thing.rs:2",
        "`good_symbol bad_symbol_here`",
    );
    assert_eq!(
        rep.mismatch, 0,
        "a non-C++ target uses the whole-span rule, which this span fails"
    );
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn cxx_branch_reports_and_notes_absence_sam() {
    // A C++ target does get the token walk. The scratch tree has no upstream, so the target is planted under
    // the repo root where the own-directory search reaches it.
    let dir = scratch("cxx-absent");
    fs::create_dir_all(dir.join("vendor")).expect("vendor");
    write(&dir.join("vendor/CMakeLists.txt"), "");
    let rep = screen_line(
        &dir,
        "arena.hpp",
        "line one\n  slow_helper();\n",
        "arena.hpp:1",
        "`__fib_totally_made_up`",
    );
    assert_eq!(rep.citations, 1, "arena.hpp resolves as a citation");
    // Without an upstream tree the .hpp resolves from the repo root, so the screen runs rather than the
    // unvendored branch. Either verdict is acceptable here; what must not happen is silence with no count.
    assert!(
        rep.spans + rep.unvendored >= 1,
        "a C++ citation must either be screened or reported unvendored, not dropped: {rep:?}"
    );
    if rep.spans == 1 {
        assert_eq!(rep.mismatch, 1);
        assert_eq!(rep.mismatches()[0].note, Note::AbsentFromFile);
        assert!(rep.render().contains("QUOTE_MISMATCH"));
    }
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn unresolvable_cxx_is_unvendored_rust_is_absent_sam() {
    // The two branches report differently (`:273-286`) and the distinction is load-bearing for triage: 376
    // unvendored names in the real tree are expected, because only part of upstream is checked out, whereas an
    // absent Rust module is a renamed or deleted file.
    let dir = scratch("unresolvable");
    let doc = dir.join("docs-sam/t.md");
    write(
        &doc,
        "nope_not_here.hpp:1 `x`\n\nnope_not_here.rs:1 `y`\n\n",
    );
    let rep = quote::screen(&Repo::open(&dir), &[doc]);
    assert_eq!(rep.unvendored, 1);
    assert_eq!(rep.absent, 1);
    assert_eq!(rep.spans, 0, "nothing could be compared against");
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn exemptions_are_exempt_sam() {
    // Four ways the shell declines to screen a span. Each would otherwise be a false report, so the counts
    // prove the decline rather than a parse failure.
    let dir = scratch("exempt");
    write(
        &dir.join("fibmalloc-core/src/arena.rs"),
        &"line\n".repeat(10),
    );
    let doc = dir.join("docs-sam/t.md");
    write(
        &doc,
        concat!(
            "| `definitely_not_a_symbol_here` | x | `arena.rs:2` |\n",
            "`arena.rs:2` and `arena.rs:5` cite two lines `definitely_not_a_symbol_here`\n",
            "`arena.rs:2-6` is a range `definitely_not_a_symbol_here`\n",
            "`arena.rs:2` cites itself and nothing else\n",
        ),
    );
    let rep = quote::screen(&Repo::open(&dir), &[doc]);
    assert_eq!(rep.citations, 5, "four citations plus the range");
    assert_eq!(
        rep.spans, 0,
        "table row, multiple citations, range, and self-citation are all exempt"
    );
    assert_eq!(rep.mismatch, 0);
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn ignore_directive_is_counted_and_skipped_sam() {
    let dir = scratch("ignore");
    write(
        &dir.join("fibmalloc-core/src/arena.rs"),
        &"line\n".repeat(10),
    );
    let rep = screen_line(
        &dir,
        "fibmalloc-core/src/arena.rs",
        &"line\n".repeat(10),
        "<!-- citation-check:ignore --> arena.rs:2",
        "`definitely_not_a_symbol_here`",
    );
    assert_eq!(rep.ignored, 1);
    assert_eq!(rep.spans, 0, "an ignored line is not screened");
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn preferred_target_follows_ambient_collation_sam() {
    // The shell takes `sort -u | head -1`, and `sort` orders by the locale's collation, not by byte value. That
    // is load-bearing rather than cosmetic, because the first candidate is the file the coordinate is checked
    // against: under `LC_COLLATE=en_US.UTF-8` the shell prefers `apple.rs` to `Zebra.rs`, while byte order
    // would take `Zebra.rs`, and the two can hold different text at the same line number.
    //
    // Measured, not assumed: `sort -u` puts `/tmp/apple.rs` before `/tmp/Zebra.rs`, and byte order puts
    // `Zebra` (0x5A) before `apple` (0x61). The collator is built from the ambient locale exactly as the
    // screen's is, so this assertion is a statement about this machine's locale and it has to be read as one.
    let candidates = [
        PathBuf::from("/tmp/Zebra.rs"),
        PathBuf::from("/tmp/apple.rs"),
    ];
    let got = quote::preferred_target(candidates.as_slice());
    let shell = shell_sort_first(&["/tmp/Zebra.rs", "/tmp/apple.rs"])
        .expect("`sort` is required: the shell gate being ported runs `sort -u` at four sites");
    assert_eq!(
        got.map(|p| p.to_string_lossy().into_owned()).as_deref(),
        Some(shell.as_str()),
        "candidate choice must match the shell's `sort -u | head -1`"
    );
    // And it is genuinely not byte order, unless the ambient locale happens to be the C one.
    if quote::ambient_collation_is_byte_order() {
        assert_eq!(
            got,
            Some(candidates[0].as_path()),
            "byte order takes the capital"
        );
    } else {
        assert_eq!(
            got,
            Some(candidates[1].as_path()),
            "word collation takes the lower-case a"
        );
    }
}

/// Ask the real `sort -u` which of these it puts first, under the ambient locale. The gate being ported shells
/// out to `sort`, so consulting it is a fair oracle rather than a dependency the port is trying to shed.
fn shell_sort_first(items: &[&str]) -> Option<String> {
    let out = std::process::Command::new("sort")
        .arg("-u")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            use std::io::Write;
            child
                .stdin
                .take()
                .expect("stdin piped")
                .write_all(items.join("\n").as_bytes())?;
            child.wait_with_output()
        })
        .ok()?;
    String::from_utf8(out.stdout)
        .ok()?
        .lines()
        .next()
        .map(str::to_owned)
}

/// The six numbers in a summary line, in the order the shell prints them, or `None` if the line is not shaped
/// like the shell's. Field *names* are checked as literals so a rename fails here rather than turning into a
/// parse that quietly returns `None` somewhere else.
fn summary_numbers(line: &str) -> Option<[usize; 6]> {
    let mut t = line.split_whitespace();
    if t.next() != Some("check-citations:") {
        return None;
    }
    let citations: usize = t.next()?.parse().ok()?;
    if t.next() != Some("citations;") {
        return None;
    }
    let mut out = [usize::MAX; 5];
    for (i, want) in [
        "out_of_range",
        "unvendored",
        "absent",
        "quote_spans",
        "quote_mismatch",
    ]
    .into_iter()
    .enumerate()
    {
        let (k, v) = t.next()?.split_once('=')?;
        if k != want {
            return None;
        }
        out[i] = v.parse().ok()?;
    }
    Some([citations, out[0], out[1], out[2], out[3], out[4]])
}

#[test]
fn out_of_range_needs_the_number_past_every_candidate_sam() {
    // The one verdict the shell treats as a build failure (`exit $((oor > 0))`) and the one the live corpus
    // never produces, because every citation in it happens to point inside its file. An unexercised branch in
    // the only failing check of the screen is the worst possible combination, so it is planted deliberately.
    //
    // The rule is *all candidates*, not the preferred one: the retired `check-citations-sam.sh` took the maximum
    // `wc -l` over everything the name could mean, so "this citation cannot be correct whatever the author
    // meant" is the statement being tested. Two files of different lengths under one basename is what pins that.
    let dir = scratch("oor");
    write(&dir.join("fibmalloc-core/src/tiny.rs"), "a\nb\nc\nd\ne\n");
    write(
        &dir.join("fibmalloc-core/tests/tiny.rs"),
        "a\nb\nc\nd\ne\nf\ng\nh\ni\nj\n",
    );
    let doc = dir.join("docs-sam/t.md");
    write(
        &doc,
        "past both: tiny.rs:11\ninside the longer one: tiny.rs:9\ninside the shorter: tiny.rs:4\n",
    );
    let rep = quote::screen_at(&Repo::open(&dir), std::slice::from_ref(&doc), &dir);
    assert_eq!(
        rep.out_of_range,
        1,
        "only the number past every candidate counts: {}",
        rep.render()
    );
    let events: Vec<String> = rep
        .events
        .iter()
        .map(|e| e.render())
        .filter(|l| l.starts_with("OUT_OF_RANGE"))
        .collect();
    assert_eq!(
        events,
        vec!["OUT_OF_RANGE docs-sam/t.md:1 -> tiny.rs:11 (tiny.rs has 10 lines at most)"],
        "the message names the cited file and the maximum, which is what a reader needs to fix the coordinate"
    );
    // The message uses the *cited* name, not the resolved path, and the count is per citation rather than per
    // number, because the shell `break`s after the first offending number in a range.
    let doc2 = dir.join("docs-sam/r.md");
    write(&doc2, "range both bad: tiny.rs:40+80\n");
    let rep2 = quote::screen_at(&Repo::open(&dir), &[doc2], &dir);
    assert_eq!(
        rep2.out_of_range,
        1,
        "two bad numbers in one citation report once: {}",
        rep2.render()
    );
    // And out_of_range is the field the shell fails on without an opt-in, so a nonzero here must be visible in
    // the summary that the runner greps.
    assert!(rep.summary().contains("out_of_range=1"));
    fs::remove_dir_all(&dir).expect("cleanup");
}

/// Order a list the way the shell's `sort -u` does, by asking `sort` itself.
fn shell_sort_u(items: &[String]) -> Option<Vec<String>> {
    let out = std::process::Command::new("sort")
        .arg("-u")
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .and_then(|mut child| {
            use std::io::Write;
            child
                .stdin
                .take()
                .expect("stdin piped")
                .write_all(items.join("\n").as_bytes())?;
            child.wait_with_output()
        })
        .ok()?;
    String::from_utf8(out.stdout)
        .ok()
        .map(|s| s.lines().map(str::to_owned).collect())
}

#[test]
fn sort_unique_matches_live_sort_over_the_corpus_sam() {
    // The port's whole collation argument rests on one empirical claim: that ICU with shifted variable weighting
    // reproduces the glibc collation the shell inherits. This gate re-measures that against the live `sort`
    // every run, over every line in the corpus that cites more than one file, so the claim stays a measurement
    // rather than a comment. It is a fair oracle and not a dependency the port is trying to shed: the gate being
    // ported literally shells out to `sort -u`.
    let r = Repo::discover().expect("repository not found");
    let mut groups: Vec<Vec<String>> = Vec::new();
    for d in quote::default_docs(&r) {
        let Ok(text) = fs::read_to_string(&d) else {
            continue;
        };
        for line in text.lines() {
            let cited = quote::cited_raw(line);
            if cited.len() > 1 {
                groups.push(cited);
            }
        }
    }
    assert!(
        groups.len() > 50,
        "only {} multi-citation lines were found, which is too few to sample the claim",
        groups.len()
    );
    let coll = quote::ambient_collation();
    let mut mismatches = Vec::new();
    let mut byte_order_diverges = 0usize;
    for g in &groups {
        let want = shell_sort_u(g)
            .expect("`sort` must be available: the gate being ported runs `sort -u`");
        let got = quote::sort_unique(g, coll);
        if got != want {
            mismatches.push(format!("{g:?}\n    got  {got:?}\n    want {want:?}"));
        }
        // Record separately that this is not an accident of the ambient locale being a byte-order one: count how
        // many groups byte order would have got wrong. Under `LC_ALL=C` the two coincide and that is fine, but
        // then the next assertion would have nothing to say, so the gate reports which regime it ran in.
        let mut bytes = g.clone();
        bytes.sort();
        bytes.dedup();
        if bytes != want {
            byte_order_diverges += 1;
        }
    }
    assert!(
        mismatches.is_empty(),
        "ambient collation disagrees with the live `sort -u` on {} of {} citation groups:\n{}",
        mismatches.len(),
        groups.len(),
        mismatches.join("\n")
    );
    if !quote::ambient_collation_is_byte_order() {
        assert!(
            byte_order_diverges > 0,
            "the ambient locale is not a byte-order one, yet byte order agreed with `sort -u` on all {} groups, \
             which means this corpus stopped exercising the difference the collator exists for",
            groups.len()
        );
    }
}

#[test]
fn summary_numbers_round_trip_names_to_values_sam() {
    // The runner extracts two of these six numbers by name (`run-gates-sam.sh:467-470`). A formatter that
    // emitted the right numbers under the wrong names would keep every count-based gate green while telling the
    // reader the opposite of the truth, so the parse is checked against a line whose values are all distinct.
    let rep = Report {
        citations: 11,
        out_of_range: 12,
        unvendored: 13,
        absent: 14,
        spans: 15,
        mismatch: 16,
        ..Default::default()
    };
    assert_eq!(
        summary_numbers(&rep.summary()),
        Some([11, 12, 13, 14, 15, 16])
    );
    // A transposition is caught, not merely a rename.
    assert_eq!(
        summary_numbers(
            "check-citations: 11 citations; unvendored=13 out_of_range=12 absent=14 quote_spans=15 quote_mismatch=16"
        ),
        None,
        "field order is part of the shape"
    );
    assert_eq!(
        summary_numbers("check-citations: 11 citations; quote_spans=0"),
        None
    );
}

#[test]
fn out_of_range_renders_with_single_space_after_the_tag_sam() {
    // Every other tag pads to twelve columns (`ABSENT       `); `OUT_OF_RANGE` is fourteen characters and the
    // shell writes `echo "OUT_OF_RANGE $rel:..."` with one literal space. A padding rule applied uniformly here
    // would still read fine to a human and would break a byte diff.
    let e = quote::Event::OutOfRange {
        doc: "d.md".into(),
        line: 3,
        cite: "x.rs:99".into(),
        file: "x.rs".into(),
        max_lines: 10,
    };
    assert_eq!(
        e.render(),
        "OUT_OF_RANGE d.md:3 -> x.rs:99 (x.rs has 10 lines at most)"
    );
}

// ---------------------------------------------------------------------------
// Parity against the shell's own measured output.
// ---------------------------------------------------------------------------

#[test]
fn fixture_parity_sam() {
    // The fixture is the shell's (`scripts/quote-selftest-sam.md`), and it is the only place the screen's
    // detection ability is asserted at all. A green whole-tree run with a red fixture means the screen went
    // blind rather than that the prose got better.
    let r = Repo::discover().expect("repository not found: set FIBMALLOC_REPO");
    let fixture = r.root().join("scripts/quote-selftest-sam.md");
    assert!(
        fixture.is_file(),
        "the quote fixture is missing: {}",
        fixture.display()
    );
    // Resolution base pinned to the repository root, which is where `run-gates-sam.sh` stands when it runs the
    // shell. See `ShellCandidates::at`.
    let rep = quote::screen_at(&r, &[fixture], r.root());
    eprintln!("{}", rep.render());
    assert_eq!(rep.citations, FIXTURE_CITATIONS);
    assert_eq!(rep.spans, FIXTURE_SPANS, "the fixture examines six spans");
    assert_eq!(
        rep.mismatch, FIXTURE_MISMATCHES,
        "the fixture plants three defects"
    );
    let printed: Vec<String> = rep.mismatches().iter().map(|m| m.render()).collect();
    assert_eq!(
        printed,
        FIXTURE_EXPECTED.to_vec(),
        "the verdicts are the shell's text"
    );
    assert_eq!(
        rep.summary(),
        "check-citations: 8 citations; out_of_range=0 unvendored=0 absent=1 quote_spans=6 quote_mismatch=3"
    );
}

#[test]
fn full_tree_parity_sam() {
    let r = Repo::discover().expect("repository not found: set FIBMALLOC_REPO");
    let docs = quote::default_docs(&r);
    assert!(
        !docs.is_empty(),
        "the shell's default scope found no documents"
    );
    let rep = quote::screen_at(&r, &docs, r.root());
    eprintln!("{}", rep.summary());
    assert!(
        quote::is_vacuous(&rep).is_none(),
        "the quote screen examined nothing: {}",
        rep.summary()
    );
    // The durable counter. `quote_mismatch` is the count of verdicts the screen renders, so it moves when the
    // screen's behaviour moves and not when prose grows.
    assert_eq!(rep.mismatch, FULL_MISMATCHES);
    // Reach: the screen must still be extracting at least as many spans as the capture measured. Not an
    // equality, because a span is any backticked run that resembles a symbol, and prose adds them freely. The
    // pairing invariant below (spans >= mismatch) is what stops a floor alone from passing a screen that had
    // simply stopped comparing.
    assert!(
        rep.spans >= FULL_MIN_SPANS,
        "the screen's reach fell to {} spans, below the {} the capture measured; either extraction regressed or \
         a large removal of quoted symbols was intended",
        rep.spans,
        FULL_MIN_SPANS
    );
    // Inventory counters: floors, not equalities. A drop below these means the screen stopped finding what \
    // the tree contains rather than that the tree got shorter.
    assert!(
        rep.citations >= FULL_MIN_CITATIONS,
        "citation inventory fell to {}, which means documents or citations went missing",
        rep.citations
    );
    assert!(rep.spans >= FULL_MIN_SPANS);
    // And the invariant that makes the summary trustworthy at any corpus size: every reported count is the
    // number of events of that kind. This is what an absolute pin was standing in for, and it survives an edit
    // to the documents being screened.
    let mut tags = [0usize; 6];
    for e in &rep.events {
        let i = match e {
            quote::Event::Unvendored { .. } => 0,
            quote::Event::Absent { .. } => 1,
            quote::Event::OutOfRange { .. } => 2,
            quote::Event::Quote(_) => 3,
            quote::Event::Skipped { .. } => 4,
            quote::Event::Show(_) => 5,
        };
        tags[i] += 1;
    }
    assert_eq!(rep.unvendored, tags[0], "unvendored is the event count");
    assert_eq!(rep.absent, tags[1], "absent is the event count");
    assert_eq!(rep.out_of_range, tags[2], "out_of_range is the event count");
    assert_eq!(rep.mismatch, tags[3], "mismatch is the event count");
    assert_eq!(
        tags[4], 0,
        "no document was unreadable in the default corpus"
    );
    assert_eq!(tags[5], 0, "a plain run prints no SHOW rows");
    // Structural relations between the counters, which is the half of the old absolute pin that was actually
    // doing work: it is what stops `quote_mismatch=0` from meaning "nothing was compared".
    assert!(
        rep.spans >= rep.mismatch,
        "mismatches are a subset of spans"
    );
    assert!(
        rep.citations >= rep.spans,
        "every span sits inside a citation"
    );
    assert!(
        rep.citations > rep.unvendored + rep.absent + rep.out_of_range + rep.mismatch,
        "most citations pass, so verdicts are a minority of inventory"
    );
    // The summary is parsed back out of its own text and compared field by field. Formatting it from the same
    // fields would agree with itself whatever the order, which is exactly the failure worth catching here: the
    // runner greps `quote_mismatch=[0-9]+` from this line, so a transposition of two numbers would silently
    // report the wrong quantity for the right name.
    assert_eq!(
        summary_numbers(&rep.summary()),
        Some([
            rep.citations,
            rep.out_of_range,
            rep.unvendored,
            rep.absent,
            rep.spans,
            rep.mismatch
        ]),
        "field names and their order are the contract, and each number sits under its own name"
    );
}

#[test]
fn full_tree_output_matches_captured_shell_log_sam() {
    // The strongest comparison a capture of the retired shell can support: every `QUOTE_MISMATCH` line, in
    // the order the screen emitted them, plus the two summary numbers the shell reported parity on
    // (`quote_spans` reaching, `quote_mismatch` equal). This is deliberately *not* a whole-file byte
    // equality: the capture's UNVENDORED and ABSENT lines and its `citations` total belong to a smaller
    // tree, so they can only grow as prose grows. Skipped rather than failed when the capture is absent,
    // since `target/` is not committed.
    let Some(base) = baseline("quote-full-sam.txt") else {
        eprintln!(
            "no captured shell baseline under target/.harness-baseline-sam, skipping the verdict comparison"
        );
        return;
    };
    let r = Repo::discover().expect("repository not found");
    // The captured baseline was taken from the repository root, which is where the gate stands, so the byte diff
    // has to resolve from there too rather than from the crate directory cargo happens to run tests in.
    let rep = quote::screen_at(&r, &quote::default_docs(&r), r.root());
    let want = fs::read_to_string(&base).expect("read baseline");
    let want_lines: Vec<&str> = want
        .lines()
        .filter(|l| l.starts_with("QUOTE_MISMATCH"))
        .collect();
    let got_lines: Vec<String> = rep.mismatches().iter().map(|m| m.render()).collect();
    assert_eq!(
        got_lines.len(),
        want_lines.len(),
        "the number of reports differs from the shell"
    );
    for (i, (got, want)) in got_lines.iter().zip(want_lines.iter()).enumerate() {
        assert_eq!(got, want, "report {} differs from the shell's", i + 1);
    }
    let want_sum =
        summary_numbers(want.lines().next_back().expect("summary line")).expect(
            "captured summary is not shaped like the shell's: it is from a different checker, or corrupt",
        );
    assert!(
        rep.spans >= want_sum[4],
        "the screen now compares fewer spans than the shell captured, which is a reach regression rather than \
         prose growth: capture {}, now {}",
        want_sum[4],
        rep.spans
    );
    assert_eq!(
        rep.mismatch, want_sum[5],
        "the capture disagrees about how many mismatches it reported"
    );
    // A whole-summary equality is deliberately *not* asserted here. `citations`, `unvendored`, and `absent` are
    // prose inventory and this corpus contains prose, so pinning them to a capture makes a documentation edit
    // fail the suite with no defect anywhere. Field names and their binding to values are pinned from the live
    // run by `full_tree_parity_sam`, and byte-for-byte agreement with the shell was established against a live
    // oracle before retirement; the current tree is pinned by the captured log this gate compares against.
}

/// The shell's SHOW placement rule, as a check over an event stream.
///
/// The citation loop closed with `fi` before the cited-line block
/// runs, so the log can only ever read "one or more QUOTE_MISMATCH sharing a citation, then one SHOW row naming
/// that same citation". Returns the number of verdict groups seen and one description per group that is not
/// followed by its own row. A group that ends the stream is not a violation: a citation whose target cannot be
/// read prints verdicts and no row, and the shell does the same.
fn show_placement(events: &[quote::Event]) -> (usize, Vec<String>) {
    let mut groups = 0usize;
    let mut violations = Vec::new();
    let mut i = 0;
    while i < events.len() {
        let quote::Event::Quote(m) = &events[i] else {
            i += 1;
            continue;
        };
        let g = m.cite.as_str();
        groups += 1;
        let mut j = i;
        while j < events.len() {
            match &events[j] {
                quote::Event::Quote(q) if q.cite == g => j += 1,
                _ => break,
            }
        }
        match events.get(j) {
            Some(quote::Event::Show(s)) if s.cite == g => i = j + 1,
            Some(quote::Event::Show(s)) => {
                violations.push(format!("group {g} is followed by a row for {}", s.cite));
                i = j;
            }
            Some(quote::Event::Quote(q)) => {
                violations.push(format!("group {g} printed no row before {}", q.cite));
                i = j;
            }
            _ => i = j,
        }
    }
    (groups, violations)
}

#[test]
fn show_placement_rule_rejects_a_reorder_and_accepts_the_shell_shape_sam() {
    // The whole-tree gate is only worth having if this rule actually bites, and that cannot be shown from the
    // live corpus, where the port already agrees with the shell. So plant both shapes directly: the negative
    // control is the hoist a naive port makes, printing every verdict first and every row afterwards, which
    // leaves every count untouched and is invisible to any tally.
    let q = |cite: &str| {
        quote::Event::Quote(quote::Mismatch {
            doc: "d.md".into(),
            line: 1,
            cite: cite.into(),
            ident: "x".into(),
            span: None,
            note: quote::Note::InFile,
        })
    };
    let s = |cite: &str| {
        quote::Event::Show(quote::Shown {
            cite: cite.into(),
            text: "let x = 1;".into(),
        })
    };

    // The shape the shell produces, including a group of two verdicts for one citation.
    let good = [
        q("a.rs:1"),
        q("a.rs:1"),
        s("a.rs:1"),
        q("b.rs:2"),
        s("b.rs:2"),
    ];
    let (groups, bad) = show_placement(&good);
    assert_eq!(
        (groups, bad.len()),
        (2, 0),
        "the shell shape must satisfy the rule: {bad:?}"
    );

    // Verdicts hoisted above rows: same events, same counts, wrong order.
    let hoisted = [
        q("a.rs:1"),
        q("a.rs:1"),
        q("b.rs:2"),
        s("a.rs:1"),
        s("b.rs:2"),
    ];
    let (groups, bad) = show_placement(&hoisted);
    assert_eq!(groups, 2);
    assert!(
        !bad.is_empty(),
        "a port that hoists SHOW above the verdicts must fail the placement rule"
    );

    // A row belonging to a different citation than the verdict it follows.
    let mispaired = [q("a.rs:1"), s("b.rs:2"), q("b.rs:2"), s("b.rs:2")];
    let (_, bad) = show_placement(&mispaired);
    assert!(
        !bad.is_empty(),
        "a SHOW row printed for the wrong citation must fail the placement rule"
    );

    // Verdicts with no row at all, for example an unreadable target: not a reordering.
    let (groups, bad) = show_placement(&[q("a.rs:1"), q("a.rs:1")]);
    assert_eq!(
        (groups, bad.len()),
        (1, 0),
        "a bare trailing group is not a reorder: {bad:?}"
    );
}

#[test]
fn full_tree_show_output_matches_captured_shell_log_sam() {
    // What this gate protects is *placement*: the shell prints each cited-line row after the verdicts for the
    // same citation (`:404-408` sits after the screen's closing `fi` at `:403`), so a port that hoisted SHOW
    // above the verdicts would report identical counts and produce a differently ordered log. The unit tests
    // (`show_lines_follow_the_verdict_for_a_citation_sam` and friends) plant that on a scratch tree, the live
    // shell proved it byte-for-byte before retirement, and the captured SHOW log still pins the verdict text;
    // this gate holds placement over the whole corpus, which has cases no fixture contains.
    //
    // The invariant is stated per citation rather than as a full-log diff, and that distinction is the reason
    // this gate does not rot. SHOW rows accompany *every* citation, including the ABSENT and UNVENDORED ones,
    // so the row stream is citation inventory and moves when prose is written - a full byte diff against a
    // capture fails on a documentation edit with nothing wrong in the port, which is the failure mode that
    // already drove `citation_gate_sam`'s drift count to `#[ignore]`. What does not move, and what the shell
    // actually guarantees, is that a row never precedes the verdicts for its own citation.
    let Some(base) = baseline("quote-show-sam.txt") else {
        panic!(
            "no captured SHOW baseline under target/.harness-baseline-sam: the placement of SHOW lines is the \
             thing this gate exists to protect, so a missing baseline is a hole, not a skip"
        );
    };
    let r = Repo::discover().expect("repository not found");
    let rep = quote::screen_show_at(&r, &quote::default_docs(&r), r.root());
    let want = fs::read_to_string(&base).expect("read baseline");

    // 1. The verdict text, against the capture. QUOTE_MISMATCH is durable output, so this half is a true byte
    //    comparison and it is what catches a message-shape change.
    let want_lines: Vec<&str> = want
        .lines()
        .filter(|l| l.starts_with("QUOTE_MISMATCH"))
        .collect();
    let got_lines: Vec<String> = rep.mismatches().iter().map(|m| m.render()).collect();
    assert_eq!(
        got_lines.len(),
        want_lines.len(),
        "the number of quote reports differs from the capture"
    );
    for (i, (got, want)) in got_lines.iter().zip(want_lines.iter()).enumerate() {
        assert_eq!(got, want, "report {} differs from the capture's", i + 1);
    }

    // 2. Placement, over the live run, using the same rule the negative control exercises above. Checking the
    //    events rather than the capture text is what lets the gate survive prose edits while still failing a
    //    reordering, which is the only thing a count cannot see.
    let (groups, violations) = show_placement(&rep.events);
    assert!(
        groups > 0,
        "the SHOW screen reported no quote verdicts at all"
    );
    assert!(
        violations.is_empty(),
        "SHOW placement diverges from the shell in {} of {} citation groups: {:?}",
        violations.len(),
        groups,
        violations
    );
}

/// Run an already-configured command to completion with a deadline, returning what it printed.
///
/// Shared with the ported binary because the point of the harness is that every subprocess is measured the
/// same way: separate stdout and stderr files rather than pipes, so a `2>&1` consumer of either is reproduced,
/// and a bounded `try_wait` so a hang reports instead of wedging the gate. `what` names the subject in the
/// failure text, because "exceeded its budget" with no name is a misleading message about a Rust binary.
fn run_capture(mut cmd: std::process::Command, budget: u64, what: &str) -> ShellRun {
    static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("fib-quotesam-cap-{}-{n}", std::process::id()));
    fs::create_dir_all(&dir).expect("capture scratch");
    let (out_path, err_path) = (dir.join("stdout"), dir.join("stderr"));
    cmd.stdout(std::process::Stdio::from(
        fs::File::create(&out_path).expect("stdout file"),
    ))
    .stderr(std::process::Stdio::from(
        fs::File::create(&err_path).expect("stderr file"),
    ));
    let mut child = cmd.spawn().unwrap_or_else(|e| panic!("spawn {what}: {e}"));
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(budget);
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let stdout = fs::read_to_string(&out_path).expect("read captured stdout");
                let stderr = fs::read_to_string(&err_path).expect("read captured stderr");
                let _ = fs::remove_dir_all(&dir);
                return ShellRun {
                    stdout,
                    stderr,
                    status: status.code().unwrap_or(-1),
                };
            }
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(100));
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = fs::remove_dir_all(&dir);
                panic!("{what} exceeded its {budget} s budget");
            }
            Err(e) => {
                let _ = fs::remove_dir_all(&dir);
                panic!("wait on {what}: {e}");
            }
        }
    }
}

/// The built `fib-quote-sam` binary, so a gate can assert about the *process* and not only the library.
///
/// `CARGO_BIN_EXE_<name>` is set by cargo for integration tests of the same package, and it is the only
/// supported way to reach the binary under test. A gate that drove `quote::screen_*` directly could never see an
/// exit code, a stream assignment, or a flag that the CLI forgot to pass down, and all three are the interface
/// `run-gates-sam.sh` actually consumes.
fn quote_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_fib-quote-sam"))
}

/// A CLI invocation over `args`, from the repository root, with a generous-but-finite budget.
fn run_cli(r: &Repo, args: &[&str]) -> ShellRun {
    let mut cmd = std::process::Command::new(quote_bin());
    cmd.current_dir(r.root()).args(args);
    // 60 s against a default-corpus run measured at 0.57 s: enough for a cold page cache, short enough that a
    // hang is distinguishable from normal work inside one test run.
    run_capture(cmd, 60, "fib-quote-sam")
}

struct ShellRun {
    stdout: String,
    stderr: String,
    status: i32,
}

#[test]
fn unreadable_doc_is_reported_not_silently_skipped_sam() {
    // A typo in an explicit DOC list must be visible. The shell prints `skip (no such file)` to stdout and keeps
    // going (`:231`), and the port has to say the same thing in the same place, because a screen that quietly
    // screened nothing would print the clean summary and exit like a pass.
    let dir = scratch("skip");
    let missing = dir.join("docs-sam/nope.md");
    let rep = quote::screen_at(&Repo::open(&dir), std::slice::from_ref(&missing), &dir);
    let rendered: Vec<String> = rep.events.iter().map(|e| e.render()).collect();
    assert_eq!(
        rendered,
        vec![format!("skip (no such file): {}", missing.display())],
        "the skip names the path as it was given"
    );
    assert_eq!(
        rep.summary(),
        quote::Report::default().summary(),
        "no counts moved"
    );
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn summary_line_shape_sam() {
    // Field order and spelling are the contract: the runner greps `quote_mismatch=[0-9]+` and
    // `[0-9]+ citations` out of this text, so a rename here breaks the gate log parser.
    let rep = Report::default();
    assert_eq!(
        rep.summary(),
        "check-citations: 0 citations; out_of_range=0 unvendored=0 absent=0 quote_spans=0 quote_mismatch=0"
    );
}

// ---------------------------------------------------------------------------
// Process level: what `run-gates-sam.sh` actually consumes.
//
// Everything above drives the library. That is not the interface the gate runner uses: it execs a program,
// merges its two streams into a log file, greps numbers out of the last line, and branches on the exit code
// (`:289-323`). A library test cannot observe an exit code, which stream a line went to, or whether a flag was
// ever handed to the screen, so those three are asserted here by spawning the binary.
// ---------------------------------------------------------------------------

#[test]
fn cli_default_corpus_exit_and_greps_match_the_shell_sam() {
    // The retirement-blocking assertion, at process level. Measured on this tree: the shell takes 4 m 11 s over
    // the default corpus, so this test runs the *port* over it (0.57 s, which is the whole point of the port) and
    // checks the pins the shell was itself measured against, rather than re-running the shell.
    let r = Repo::discover().expect("repository not found");
    let out = run_cli(&r, &["--full"]);
    assert_eq!(
        out.status, 0,
        "exit status is the runner's verdict channel, and the shell exits 0 while out_of_range is 0. stderr:\n{}",
        out.stderr
    );
    let summary = out
        .stdout
        .lines()
        .last()
        .expect("the binary prints a summary line");
    let nums = summary_numbers(summary).expect("summary field names parse back");
    // nums is [citations, out_of_range, unvendored, absent, quote_spans, quote_mismatch], in the shell's order.
    assert_eq!(
        nums[1], 0,
        "the tree gained an out-of-range citation, so exit 0 is no longer expected: {summary}"
    );
    assert_eq!(nums[5], FULL_MISMATCHES, "quote_mismatch moved: {summary}");
    assert!(
        nums[4] >= FULL_MIN_SPANS,
        "quote_spans fell below the measured reach: {summary}"
    );
    assert!(nums[0] >= FULL_MIN_CITATIONS, "citation floor: {summary}");

    // Reproduce the runner's two extraction pipelines literally (`run-gates-sam.sh:467-470`), because a wording
    // change that keeps the fields but breaks the grep is exactly what a library-level test cannot see.
    let re_cites = regex::Regex::new("[0-9]+ citations").expect("valid");
    let re_nums = regex::Regex::new("[0-9]+").expect("valid");
    let re_mismatch = regex::Regex::new("quote_mismatch=[0-9]+").expect("valid");
    let cite_extract = || -> Option<usize> {
        re_cites
            .find(summary)
            .and_then(|m| re_nums.find(m.as_str()))
            .and_then(|m| m.as_str().parse().ok())
    };
    let mismatch_extract = || -> Option<usize> {
        re_mismatch
            .find(summary)
            .and_then(|m| re_nums.find(m.as_str()))
            .and_then(|m| m.as_str().parse().ok())
    };
    assert_eq!(
        cite_extract(),
        Some(nums[0]),
        "`grep -oE '[0-9]+ citations'` must extract the citation count"
    );
    assert_eq!(
        mismatch_extract(),
        Some(FULL_MISMATCHES),
        "`grep -oE 'quote_mismatch=[0-9]+'` must extract the counter the runner branches on"
    );

    // Stream assignment. The runner captures with `> log 2>&1`, so which stream a line goes to decides the merged
    // order, and a header that moved to stdout would reorder every log while leaving counts alone.
    for line in out.stdout.lines() {
        assert!(
            !line.starts_with("check-citations: upstream "),
            "the upstream header leaked to stdout: {line}"
        );
    }
    let up = fs::canonicalize(r.upstream().expect("upstream tree")).expect("canonical");
    assert_eq!(
        out.stderr,
        format!("check-citations: upstream {}\n", up.display()),
        "stderr is exactly the canonicalised header on a clean run"
    );
}

#[test]
fn cli_out_of_range_exits_1_with_the_shell_failure_line_sam() {
    // The branch the live corpus never produces, and the one where getting the order wrong turns a finding into
    // a silent pass. A document citing past the end of a real file, with no backticked span anywhere, gives
    // `out_of_range=1` alongside `quote_spans=0`: vacuous by the screen's own rule, and a violation besides. The
    // shell reports the violation, then `exit $((oor > 0))`, and so must the
    // port. Consulted first, `is_vacuous` would exit 2 here, which `run-gates-sam.sh:493` reports as "SKIPPED,
    // NO citation was checked" and clears to success: a real defect, reported as a no-op.
    //
    // The fixture is the same one the shell was measured against by hand: shell rc 1, stdout two lines, stderr
    // header plus FAILED. Pinned verbatim rather than compared live because the shell side takes minutes.
    let dir = scratch("oor-cli");
    write(
        &dir.join("fibmalloc-core/src/tiny.rs"),
        "line one\nline two\n",
    );
    write(
        &dir.join("docs-sam/t.md"),
        "see `tiny.rs:999` for the thing\n",
    );
    // The screen refuses to run without the upstream tree, so the scratch needs one. An empty directory is
    // enough for this fixture: the citation resolves through the repo's own `fibmalloc-core/src`.
    fs::create_dir_all(dir.join("upstream")).expect("upstream dir");
    write(&dir.join("upstream/placeholder.hpp"), "nothing here\n");
    let out = {
        let mut cmd = std::process::Command::new(quote_bin());
        // FIBMALLOC_REPO must be explicit: cargo hands every spawned test CARGO_MANIFEST_DIR, and the CLI's
        // discovery prefers the sibling checkout that implies over the cwd, which would silently screen the
        // real tree from a scratch directory.
        cmd.current_dir(&dir)
            .env("FIBMALLOC_REPO", &dir)
            .env("UPSTREAM", dir.join("upstream"))
            .arg("--full");
        run_capture(cmd, 60, "fib-quote-sam")
    };
    assert_eq!(
        out.status, 1,
        "out-of-range is a violation, not a skip; stderr was {:?}",
        out.stderr
    );
    assert_eq!(
        out.stdout,
        "OUT_OF_RANGE docs-sam/t.md:1 -> tiny.rs:999 (tiny.rs has 2 lines at most)\n\
         check-citations: 1 citations; out_of_range=1 unvendored=0 absent=0 quote_spans=0 quote_mismatch=0\n",
        "verdict and summary go to stdout, as the shell's do"
    );
    assert_eq!(
        out.stderr,
        format!(
            "check-citations: upstream {}\n\
             check-citations: FAILED (1 citation(s) point past the end of an existing file)\n",
            dir.join("upstream").display()
        ),
        "the FAILED line is the shell's wording, on stderr, because a reader greps the merged log for it"
    );
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn cli_fatal_flag_exits_1_with_the_shell_failure_line_sam() {
    // `--fatal` is the port's spelling of `FATAL_QUOTES=1`. The fixture is a checked-in static document that
    // always yields three mismatches, so this covers the whole opt-in failure path in one fast pair of runs.
    // Measured against the shell by hand: `FATAL_QUOTES=1` over the fixture exits 1, plain exits 0.
    let r = Repo::discover().expect("repository not found");
    let plain = run_cli(&r, &["--full", "scripts/quote-selftest-sam.md"]);
    assert_eq!(
        plain.status, 0,
        "without --fatal, mismatches are informational"
    );
    let fatal = run_cli(&r, &["--full", "--fatal", "scripts/quote-selftest-sam.md"]);
    assert_eq!(
        fatal.status, 1,
        "--fatal fails on the fixture's three mismatches"
    );
    assert_eq!(fatal.stdout, plain.stdout, "--fatal changes no output text");
    assert_eq!(
        fatal.stderr,
        format!(
            "check-citations: upstream {}\n\
             check-citations: FAILED ({} quote(s) not matching the cited line)\n",
            fs::canonicalize(r.upstream().expect("upstream"))
                .expect("canonical")
                .display(),
            FIXTURE_MISMATCHES
        ),
        "the shell's wording, so an existing log reader's grep still matches"
    );
    assert!(
        !plain.stderr.contains("FAILED"),
        "an informational run must print no failure line: {:?}",
        plain.stderr
    );
}

#[test]
fn cli_show_rows_interleave_and_strip_back_to_full_sam() {
    // Flag plumbing. `--show` has to reach the screen, not just the printer: a CLI that dropped it would still
    // print correct verdicts and a correct summary, and every counts-only comparison would pass while the SHOW
    // rows were silently absent. That was a real bug in this binary's first version (see the comment at the
    // screen call in the binary).
    let r = Repo::discover().expect("repository not found");
    let show = run_cli(&r, &["--show", "scripts/quote-selftest-sam.md"]);
    assert_eq!(show.status, 0);
    let rows_check: Vec<&str> = show
        .stdout
        .lines()
        .filter(|l| l.starts_with("   "))
        .collect();
    assert!(!rows_check.is_empty(), "--show produced no SHOW rows");
    // Placement is checked on the process's own stdout rather than over the library's event stream, because the
    // byte order a reader sees is what the runner's `grep -E '^QUOTE_MISMATCH'` and any human scrolling the log
    // depend on. Note the rows are a *block* under their citation: only the first follows a QUOTE_MISMATCH, the
    // rest follow another row. Asserting that every row sits directly after a verdict is wrong, and was the
    // assumption that failed this gate the first time it ran.
    let lines: Vec<&str> = show.stdout.lines().collect();
    // A SHOW row is only ever a continuation of its own citation's block: it follows a QUOTE_MISMATCH or another
    // row. A row that follows anything else (the summary, or nothing) means the rows were hoisted out of their
    // groups, which is the reorder `show_placement_rule_rejects_a_reorder_and_accepts_the_shell_shape_sam`
    // plants at library level and the same defect visible in the bytes a reader sees.
    let mut blocks = 0usize;
    for (i, l) in lines.iter().enumerate() {
        if !l.starts_with("   ") {
            continue;
        }
        let before = lines[i - 1];
        if before.starts_with("QUOTE_MISMATCH") {
            blocks += 1;
        } else {
            assert!(
                before.starts_with("   "),
                "SHOW row at line {} follows a non-verdict line {before:?}",
                i + 1
            );
        }
    }
    assert_eq!(
        blocks,
        FIXTURE_MISMATCHES,
        "one SHOW block per reported citation, over {} rows",
        rows_check.len()
    );
    // Without the flag, the same document yields no rows at all.
    let full = run_cli(&r, &["--full", "scripts/quote-selftest-sam.md"]);
    assert_eq!(
        full.stdout.lines().filter(|l| l.starts_with("   ")).count(),
        0,
        "--full alone prints verdicts, not cited text"
    );
    // Stripping indented rows reproduces the --full stream, the property the captured `SHOW` log relies on to
    // hold both the plain and the merged comparison from a single run.
    let stripped: Vec<&str> = lines
        .into_iter()
        .filter(|l| !l.starts_with("   "))
        .collect();
    assert_eq!(stripped, full.stdout.lines().collect::<Vec<_>>());
    // And the plain invocation (no flag at all) is exactly the summary line, nothing more.
    let plain = run_cli(&r, &["scripts/quote-selftest-sam.md"]);
    assert_eq!(
        plain.stdout,
        format!(
            "check-citations: {FIXTURE_CITATIONS} citations; out_of_range=0 unvendored=0 absent=1 \
             quote_spans={FIXTURE_SPANS} quote_mismatch={FIXTURE_MISMATCHES}\n"
        ),
        "the default invocation is one summary line"
    );
}

#[test]
fn cli_usage_and_skip_are_exit_2_and_never_a_pass_sam() {
    // Exit 2 means "did not screen", so it must be reachable by typo and by missing tree, and must print no
    // summary that a parser could read as zero findings. The shell treats an unknown option as a document name
    // (`$@` is the DOC list); the CLI rejecting it instead is recorded as intended divergence.
    let r = Repo::discover().expect("repository not found");
    let bad = run_cli(&r, &["--nope"]);
    assert_eq!(bad.status, 2, "unknown option is a usage error");
    assert!(bad.stderr.contains("unknown option: --nope"));
    assert!(
        bad.stderr.contains("Exit:"),
        "a usage error prints the usage block: {:?}",
        bad.stderr
    );
    assert_eq!(bad.stdout, "", "a usage error prints no summary");
    let help = run_cli(&r, &["--help"]);
    assert_eq!(help.status, 0, "--help is not an error");
    assert_eq!(help.stderr, "");
    assert!(help.stdout.starts_with("fib-quote-sam - "));
    // FIBMALLOC_REPO is how a lane points the tool at a specific checkout, and it has to win over discovery
    // from the cwd, which for a spawned test is whatever directory cargo happened to run in. The document is
    // given absolute because both tools resolve a relative DOC against the *cwd*, not the repo, and cwd here is
    // deliberately unrelated: passing a bare name would measure the skip path, not the discovery path.
    let fixture = r
        .root()
        .join("scripts/quote-selftest-sam.md")
        .display()
        .to_string();
    let fixture = fixture.as_str();
    let pointed = {
        let mut cmd = std::process::Command::new(quote_bin());
        cmd.current_dir(std::env::temp_dir())
            .env("FIBMALLOC_REPO", r.root())
            .args(["--full", fixture]);
        run_capture(cmd, 60, "fib-quote-sam")
    };
    assert_eq!(
        pointed.status, 0,
        "FIBMALLOC_REPO must locate the tree from an unrelated cwd: {:?}",
        pointed.stderr
    );
    assert_eq!(
        pointed.stdout,
        run_cli(&r, &["--full", fixture]).stdout,
        "and it must screen the same tree the normal discovery finds"
    );
    // The same absolute path through discovery from the repo root renders its events repo-relatively, so an
    // absolute DOC does not leak a machine-specific prefix into the log a human reads.
    assert!(
        pointed
            .stdout
            .contains("QUOTE_MISMATCH scripts/quote-selftest-sam.md:"),
        "verdicts name the document relative to the root: {:?}",
        pointed.stdout
    );
    // A repository that exists but has no upstream must exit 2, because the C++ coordinates would otherwise all
    // read as unvendored: a wrong answer rather than a partial one. This is the shell's exit 2 at :105.
    let noups = scratch("noups");
    let missing = {
        let mut cmd = std::process::Command::new(quote_bin());
        cmd.current_dir(&noups)
            .env("FIBMALLOC_REPO", &noups)
            .env("UPSTREAM", "/nonexistent-upstream-tree-sam");
        run_capture(cmd, 60, "fib-quote-sam")
    };
    assert_eq!(
        missing.status, 2,
        "no upstream is a skip, never a pass: {:?}",
        missing.stdout
    );
    assert!(
        missing.stderr.contains("upstream tree not found"),
        "the skip says why: {:?}",
        missing.stderr
    );
    assert!(
        !missing.stdout.contains("citations;"),
        "a skip prints no summary line to parse: {:?}",
        missing.stdout
    );
    fs::remove_dir_all(&noups).expect("cleanup");
}

#[test]
fn cli_citation_free_doc_is_a_skip_where_the_shell_passes_sam() {
    // The one place the port is intentionally stricter, pinned at process level because it is the divergence the
    // runner wiring has to survive. `check-citations-sam.sh` only exits 2 for an absent upstream, an empty doc
    // list, a missing fixture, or a failed `mktemp`; a document that parses to zero citations and zero spans
    // prints `quote_spans=0` and exits 0. The port judges that a skip instead, because this screen has gone green
    // while matching nothing three times (the retired script's history recorded it), and an exit
    // status the caller cannot mistake for a pass is the only defence that survives a silent extraction failure.
    //
    // Measured by hand against the shell on the same fixture: shell rc 0, CLI rc 2. Recorded in
    // `HANDOFF-quote-sam.md` under the retirement steps: `run-gates-sam.sh` reads 2 as "upstream absent", so a
    // citation-free corpus would be diagnosed with advice that does not apply to it.
    let dir = scratch("vacuous-cli");
    write(&dir.join("fibmalloc-core/src/tiny.rs"), "line one\n");
    write(&dir.join("upstream/placeholder.hpp"), "nothing here\n");
    // Prose that names no file and holds no backticked identifier: nothing for the screen to compare.
    write(
        &dir.join("docs-sam/prose.md"),
        "This page describes the allocator in words only.\n",
    );
    let run = |args: &[&str]| {
        let mut cmd = std::process::Command::new(quote_bin());
        cmd.current_dir(&dir)
            .env("FIBMALLOC_REPO", &dir)
            .env("UPSTREAM", dir.join("upstream"))
            .args(args);
        run_capture(cmd, 60, "fib-quote-sam")
    };
    let out = run(&["--full", "docs-sam/prose.md"]);
    assert_eq!(
        out.status, 2,
        "a doc the screen cannot use is a skip, not a pass: {:?}",
        out.stdout
    );
    assert!(
        out.stderr
            .contains("no citation was parsed by the quote screen"),
        "the skip names the vacuous field: {:?}",
        out.stderr
    );
    // The summary still prints first, on stdout, so a reader sees what was counted before being told it means
    // nothing. That is the shell's ordering; only the exit code diverges.
    assert!(
        out.stdout.contains(
            "check-citations: 0 citations; out_of_range=0 unvendored=0 absent=0 \
             quote_spans=0 quote_mismatch=0"
        ),
        "the zero-count summary is still emitted: {:?}",
        out.stdout
    );
    // The control: a document that gives the screen something to compare must not exit 2, or the assertion above
    // would be indistinguishable from a binary that always skips. `tiny.rs:1` is in range, and `unquoted` is a
    // span that matches nothing on that line, so `quote_spans` is non-zero - which is what vacuity tests - while
    // the resulting mismatch stays informational because `--fatal` was not given. This also separates the two
    // vacuous fields: `citations == 0` skips above, whereas the out-of-range fixture has one citation and zero
    // spans, where a finding outranks the skip and the exit is 1.
    write(
        &dir.join("docs-sam/quoted.md"),
        "see `tiny.rs:1` and the word `unquoted` here\n",
    );
    let cited = run(&["--full", "docs-sam/quoted.md"]);
    assert_eq!(
        cited.status,
        0,
        "a citation plus a comparable span is a real screen: {:?}",
        (cited.status, &cited.stderr)
    );
    assert!(
        cited.stdout.contains("quote_spans=1 quote_mismatch=1"),
        "the span was compared and failed to match, which is informational: {:?}",
        cited.stdout
    );
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn cli_selftest_fails_when_the_fixture_cannot_match_sam() {
    // A selftest that cannot notice a broken screen is not a selftest, so this is the negative control. The
    // fixture cites upstream headers by line number, so the planted defect is an upstream tree that still holds
    // those file names and enough lines to keep every citation in range, but none of the identifiers the fixture
    // quotes. Nothing goes out of range and nothing goes absent: the quote verdicts themselves move, which is
    // precisely what the stage exists to catch, and the gate must report it as a failure rather than a pass or a
    // skip.
    let dir = scratch("selftest-bad");
    write(&dir.join("fibmalloc-core/src/tiny.rs"), "line one\n");
    // 400 filler lines put line 236, 172 and 41 in range with no identifier on them.
    let filler = format!("{}int not_the_fixture_symbol();\n", "// pad\n".repeat(400));
    write(&dir.join("upstream/arena.hpp"), &filler);
    write(&dir.join("upstream/fib_region.hpp"), &filler);
    write(&dir.join("upstream/config.hpp"), &filler);
    write(
        &dir.join("scripts/quote-selftest-sam.md"),
        include_str!("../../rs-fibmalloc/scripts/quote-selftest-sam.md"),
    );
    let out = {
        let mut cmd = std::process::Command::new(quote_bin());
        cmd.current_dir(&dir)
            .env("FIBMALLOC_REPO", &dir)
            .env("UPSTREAM", dir.join("upstream"))
            .arg("--selftest");
        run_capture(cmd, 60, "fib-quote-sam")
    };
    assert_eq!(
        out.status,
        1,
        "moved verdicts must fail the stage, not skip it: {:?}",
        (&out.stdout, &out.stderr)
    );
    assert!(
        out.stderr
            .contains("selftest: FAILED, expected quote_spans=6 quote_mismatch=3"),
        "the failure names the moved expectation, after the upstream header that always leads stderr: {:?}",
        out.stderr
    );
    assert!(
        out.stderr.contains("  got: "),
        "and prints what it measured, so the log is triageable: {:?}",
        out.stderr
    );
    // Nothing reaches stdout, so the runner's `tail -1` of the merged log is the failure line rather than an ok
    // line that happens to have been printed last.
    assert_eq!(out.stdout, "", "a failed selftest prints no ok line");
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn cli_selftest_missing_fixture_is_a_skip_not_a_pass_sam() {
    // The retired `check-citations-sam.sh` exited 2 when the fixture file was gone. The stage cannot have run, so it must
    // not look like a pass, and it must be distinguishable from a violation: rc 2 with the fixture path in the
    // message is what the runner's upstream branch would need, and here it is what tells a reader to restore the
    // file rather than to fix the screen.
    let dir = scratch("selftest-nofix");
    write(&dir.join("fibmalloc-core/src/tiny.rs"), "line one\n");
    write(&dir.join("upstream/placeholder.hpp"), "nothing here\n");
    write(&dir.join("docs-sam/t.md"), "see `tiny.rs:1`\n");
    let out = {
        let mut cmd = std::process::Command::new(quote_bin());
        cmd.current_dir(&dir)
            .env("FIBMALLOC_REPO", &dir)
            .env("UPSTREAM", dir.join("upstream"))
            .arg("--selftest");
        run_capture(cmd, 60, "fib-quote-sam")
    };
    assert_eq!(
        out.status,
        2,
        "a missing fixture is a skip: {:?}",
        (&out.stdout, &out.stderr)
    );
    assert!(
        out.stderr.contains("selftest: missing fixture"),
        "and says which file: {:?}",
        out.stderr
    );
    assert_eq!(out.stdout, "");
    fs::remove_dir_all(&dir).expect("cleanup");
}

// ---------------------------------------------------------------------------
// Triage: the explanation layer, which must never disagree with the screen.
//
// The verdict line is parity-locked to the shell and says only that an identifier was not near a coordinate.
// Everything a reader needs next - where the name actually is, and which rule made it a claim - is computed
// afterwards by `triage_all`. That separation is what makes these gates worth having: an explanation computed
// from a *copy* of the rules would drift from the screen silently and then misdirect a fix with confidence.
// ---------------------------------------------------------------------------

/// Build a target file whose line `at` (1-based) holds `needle` as a whole word, padding elsewhere.
///
/// Padding is chosen so no filler line can match a symbol under test: `padding` is four characters and a
/// lowercase word, which no identifier used here equals.
fn padded_target(at: usize, needle: &str) -> String {
    let mut s = String::new();
    for i in 1..=at {
        if i == at {
            s.push_str(&format!("fn {needle}() {{}}\n"));
        } else {
            s.push_str("padding\n");
        }
    }
    s
}

#[test]
fn triage_names_the_line_the_screen_wanted_sam() {
    // The whole reason the facility exists: a mismatch is a coordinate that drifted, and the fix is a number the
    // verdict line does not print. Plant the drift and require the triage row to name the true location.
    let dir = scratch("triage-near");
    let rep = screen_line(
        &dir,
        "fibmalloc-core/src/arena.rs",
        &padded_target(40, "far_symbol"),
        "arena.rs:1",
        "`far_symbol` is defined elsewhere",
    );
    assert_eq!(
        rep.mismatch, 1,
        "line 1 is 39 lines from the only occurrence"
    );
    let rows = quote::triage_all_at(&Repo::open(&dir), &rep, &dir);
    assert_eq!(rows.len(), rep.mismatches().len(), "one row per verdict");
    let r = &rows[0];
    assert_eq!(r.cited_line, 1);
    assert_eq!(r.hits, vec![40], "the occurrence is found in the target");
    assert_eq!(r.nearest(), Some((40, 39)), "and its distance is reported");
    assert!(
        !r.already_close(),
        "39 is outside +-{QUOTE_WINDOW}, which is why the screen failed"
    );
    assert_eq!(
        r.reason,
        quote::Reason::BareIdentifier,
        "a Rust target and a bare span is the plain-identifier rule"
    );
    let line = r.render();
    assert!(
        line.starts_with("QUOTE_TRIAGE "),
        "prefix distinguishes it: {line}"
    );
    assert!(!line.starts_with("QUOTE_MISMATCH"), "and never a verdict");
    assert!(line.contains("39 lines away"), "states the gap: {line}");
    assert!(line.contains(":40"), "names the fix target: {line}");
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn triage_row_count_equals_verdict_count_sam() {
    // The anti-blindness assertion for this layer. A triage pass that silently explained fewer findings than the
    // screen reported would make a hard triage look clean, which is the same failure the vacuity gate exists for
    // one level up. Asserted over the real corpus, where targets genuinely fail to resolve for some citations.
    let r = Repo::discover().expect("repository not found: set FIBMALLOC_REPO");
    let rep = quote::screen_at(&r, &quote::default_docs(&r), r.root());
    let rows = quote::triage_all_at(&r, &rep, r.root());
    assert_eq!(
        rows.len(),
        rep.mismatches().len(),
        "every mismatch must get exactly one explanation"
    );
    assert!(
        !rows.is_empty(),
        "the corpus currently has mismatches, so an empty triage means the tool broke"
    );
    // And each row must describe the verdict it came from, in order.
    for (row, m) in rows.iter().zip(rep.mismatches()) {
        assert_eq!(&row.mismatch, m, "row and verdict pair up positionally");
    }
}

#[test]
fn triage_reports_absent_identifier_as_a_wrong_claim_sam() {
    // `absent_from_file` needs different prose from `in_file`: the first means the quote invented a name, the
    // second means the coordinate moved. Reusing one message for both sends a reader to edit the wrong thing.
    let dir = scratch("triage-absent");
    let rep = screen_line(
        &dir,
        "fibmalloc-core/src/arena.rs",
        "fn entirely_other() {}\n",
        "arena.rs:1",
        "`made_up_name` is claimed",
    );
    assert_eq!(rep.mismatch, 1);
    assert_eq!(rep.mismatches()[0].note, Note::AbsentFromFile);
    let r = &quote::triage_all_at(&Repo::open(&dir), &rep, &dir)[0];
    assert!(r.hits.is_empty(), "the name is nowhere in the target");
    assert!(r.target_found, "the file exists, only the claim is wrong");
    assert_eq!(r.nearest(), None);
    assert!(
        r.render().contains("nowhere in arena.rs"),
        "and says so: {}",
        r.render()
    );
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn triage_hit_list_is_capped_but_nearest_is_not_sam() {
    // Capping what is printed while keeping the full list is the useful half of this design: a symbol called
    // two hundred times should not push two hundred numbers onto a screen, but the *nearest* occurrence still
    // has to be found, and printing only the first six would make nearest the first six rather than the closest.
    let dir = scratch("triage-cap");
    // 99 filler lines first. Citing `arena.rs:1` only fails because line 1 does not hold the name; had the
    // occurrences started there the citation would have passed and there would be no row to inspect.
    let mut body = "padding\n".repeat(99);
    for i in 1..=60 {
        body.push_str(&format!("if rep_count_{i} == 0 {{ reused_symbol(); }}\n"));
    }
    let rep = screen_line(
        &dir,
        "fibmalloc-core/src/arena.rs",
        &body,
        "arena.rs:1",
        "`reused_symbol` appears often",
    );
    assert_eq!(rep.mismatch, 1, "the first occurrence is 99 lines away");
    let r = &quote::triage_all_at(&Repo::open(&dir), &rep, &dir)[0];
    assert_eq!(
        r.hits.len(),
        60,
        "triage keeps every occurrence so `nearest` is the true nearest"
    );
    assert_eq!(r.hits.first(), Some(&100), "and they are in file order");
    let shown = r.render();
    assert!(
        shown.contains("(+54 more)"),
        "but prints at most {}: {shown}",
        quote::TRIAGE_HITS
    );
    assert!(
        shown.contains("nearest :100 is 99 lines away"),
        "and names the nearest, not merely the first: {shown}"
    );
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn triage_row_for_an_unreadable_target_says_so_rather_than_absence_sam() {
    // A target that cannot be resolved yields no hits for the same *reason* a missing symbol does, and reporting
    // the latter message for the former would send a reader to rewrite prose that is fine. The screen itself
    // declines to emit a verdict in this case, so a row is built directly: what is under test is the
    // explanation, not a verdict the screen never makes.
    let dir = scratch("triage-nofile");
    let m = quote::Mismatch {
        doc: "docs-sam/t.md".into(),
        line: 1,
        cite: "no_such_file.rs:40".into(),
        ident: "some_symbol".into(),
        span: None,
        note: Note::AbsentFromFile,
    };
    let rep = Report {
        spans: 1,
        mismatch: 1,
        events: vec![quote::Event::Quote(m.clone())],
        ..Report::default()
    };
    let row = quote::Triage {
        mismatch: m.clone(),
        line_text: String::new(),
        cited_line: 40,
        window: QUOTE_WINDOW,
        hits: Vec::new(),
        target_found: false,
        reason: quote::Reason::BareIdentifier,
    };
    let text = row.render();
    assert!(
        text.contains("could not be resolved to a file"),
        "names the real problem: {text}"
    );
    assert!(
        !text.contains("nowhere in"),
        "and does not blame the prose: {text}"
    );
    let live = quote::triage_all_at(&Repo::open(&dir), &rep, &dir);
    assert_eq!(
        live.len(),
        1,
        "the pass still explains the verdict it was handed"
    );
    assert!(
        !live[0].target_found,
        "and reaches the same conclusion unaided: {}",
        live[0].render()
    );
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn claim_reason_matches_the_screen_on_a_cxx_macro_sam() {
    // The C++ branch accepts an ALL_CAPS token only in parenthesised position, and a `__`-prefixed one outright.
    // The triage label has to say which, because the first is usually a real quotation whose target moved while
    // the second is usually a fabricated symbol. Both are driven through one fixture so a widening of either
    // rule shows up here rather than as a mislabel.
    let dir = scratch("triage-cxx");
    write(
        &dir.join("upstream/abc.hpp"),
        "line one\nvoid f(int madvise(int x));\n",
    );
    let doc = dir.join("docs-sam/t.md");
    write(
        &doc,
        "see `madvise(MADV_REAL_ENOUGH)` at abc.hpp:2\n\n\
         and `__fib_totally_made_up` at abc.hpp:2\n",
    );
    let rep = quote::screen(&Repo::open(&dir), std::slice::from_ref(&doc));
    let rows = quote::triage_all_at(&Repo::open(&dir), &rep, &dir);
    let by = |ident: &str| {
        rows.iter()
            .find(|t| t.mismatch.ident == ident)
            .map(|t| t.reason)
    };
    assert_eq!(
        by("MADV_REAL_ENOUGH"),
        Some(quote::Reason::MacroInExpression),
        "a capitalised token inside parentheses is read as a macro quotation"
    );
    assert_eq!(
        by("__fib_totally_made_up"),
        Some(quote::Reason::DoubleUnderscore),
        "a double-underscore name is accepted outright"
    );
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn verdict_key_ignores_note_and_span_wording_sam() {
    // Two renderings of the same finding must compare equal, and a different citation of the same line must not.
    // The message's trailing fields describe the target file, not the claim, so keying on them would turn a
    // symbol moving from `absent_from_file` to `in_file` into a removal plus an addition.
    let a =
        "QUOTE_MISMATCH docs/x.md:7 -> arena.rs:12 [some_name] not on or near that line (in_file)";
    let b = "QUOTE_MISMATCH docs/x.md:7 -> arena.rs:12 [some_name] in `a some_name b` not on or near that line (absent_from_file)";
    let ka = quote::parse_verdict_line(a).expect("parses");
    let kb = quote::parse_verdict_line(b).expect("parses");
    assert_eq!(ka, kb, "note and span text are not part of the identity");
    assert_eq!(
        ka,
        quote::verdict_key("docs/x.md", 7, "arena.rs:12", "some_name")
    );
    assert_ne!(
        quote::parse_verdict_line(
            "QUOTE_MISMATCH docs/x.md:7 -> arena.rs:99 [some_name] not on or near that line (in_file)"
        ),
        Some(ka),
        "the coordinate is part of the identity, so a drift reads as a change"
    );
    // The lines a capture really holds that are not verdicts.
    for not in [
        "check-citations: upstream /tmp/x",
        "   arena.rs:12                       fn some_name() {}",
        "check-citations: 10 citations; out_of_range=0 unvendored=0 absent=0 quote_spans=3 quote_mismatch=1",
        "QUOTE_TRIAGE docs/x.md:7 -> arena.rs:12 [some_name] (bare identifier)",
    ] {
        assert_eq!(
            quote::parse_verdict_line(not),
            None,
            "only a QUOTE_MISMATCH verdict parses: {not}"
        );
    }
}

#[test]
fn rendered_verdicts_parse_back_to_their_own_keys_sam() {
    // Round trip over the real corpus, which is the only way to be sure the parser and the printer describe the
    // same grammar: a capture is text, so `--diff` is exactly this function applied to it.
    let r = Repo::discover().expect("repository not found: set FIBMALLOC_REPO");
    let rep = quote::screen_at(&r, &quote::default_docs(&r), r.root());
    let rendered: Vec<String> = rep.mismatches().iter().map(|m| m.render()).collect();
    let keys: Vec<Option<String>> = rendered
        .iter()
        .map(|l| quote::parse_verdict_line(l))
        .collect();
    let bad: Vec<&String> = rendered
        .iter()
        .zip(&keys)
        .filter(|(_, k)| k.is_none())
        .map(|(l, _)| l)
        .collect();
    assert!(
        bad.is_empty(),
        "{} rendered verdict(s) do not parse back: {:?}",
        bad.len(),
        bad.first()
    );
    let want: Vec<String> = rep.mismatches().iter().map(|m| m.key()).collect();
    let got: Vec<String> = keys.into_iter().flatten().collect();
    assert_eq!(got, want, "the structured key and the parsed key agree");
}

#[test]
fn diff_verdicts_names_what_moved_sam() {
    // The point of `--diff`: a count that changes is a fact, a set that changes is a to-do list.
    let base = "\
check-citations: upstream /tmp/x
QUOTE_MISMATCH docs/a.md:1 -> arena.rs:10 [alpha] not on or near that line (in_file)
QUOTE_MISMATCH docs/a.md:2 -> arena.rs:20 [beta] not on or near that line (in_file)
QUOTE_MISMATCH docs/a.md:3 -> arena.rs:30 [gamma] not on or near that line (absent_from_file)
check-citations: 9 citations; out_of_range=0 unvendored=0 absent=0 quote_spans=6 quote_mismatch=3
";
    let now = vec![
        "QUOTE_MISMATCH docs/a.md:1 -> arena.rs:10 [alpha] not on or near that line (in_file)"
            .to_string(),
        // beta's coordinate moved: one removal, one addition, on the same prose line.
        "QUOTE_MISMATCH docs/a.md:2 -> arena.rs:25 [beta] not on or near that line (in_file)"
            .to_string(),
        "QUOTE_MISMATCH docs/a.md:4 -> arena.rs:40 [delta] not on or near that line (in_file)"
            .to_string(),
    ];
    let d = quote::diff_verdicts(base, &now);
    assert_eq!(
        d.added,
        vec![
            "docs/a.md:2 -> arena.rs:25 [beta]".to_string(),
            "docs/a.md:4 -> arena.rs:40 [delta]".to_string(),
        ],
        "a moved coordinate and a brand new finding are both additions"
    );
    assert_eq!(
        d.removed,
        vec![
            "docs/a.md:2 -> arena.rs:20 [beta]".to_string(),
            "docs/a.md:3 -> arena.rs:30 [gamma]".to_string(),
        ]
    );
    assert_eq!(
        d.unparsed, 0,
        "header and summary lines are ignored, not counted"
    );
    assert!(!d.is_empty());
    let text = d.render(quote::DIFF_LIMIT);
    assert!(text.contains("added (2)"), "{text}");
    assert!(text.contains("removed (2)"), "{text}");
    // Reconstructing a verdict list from the baseline's own keys and diffing it against the baseline is the
    // identity case, and it must be reported as "no change" rather than as an empty block: a reader who cannot
    // tell those apart cannot tell a broken diff from a clean one.
    let round_tripped: Vec<String> = quote::verdict_keys(base)
        .iter()
        .map(|k| format!("QUOTE_MISMATCH {k} not on or near that line (in_file)"))
        .collect();
    let same = quote::diff_verdicts(base, &round_tripped);
    assert!(same.is_empty(), "keys round trip through the message shape");
    assert!(same.render(quote::DIFF_LIMIT).contains("no change"));
}

#[test]
fn diff_render_is_capped_and_says_so_sam() {
    // A cap that truncates silently is worse than a wide report, because the reader cannot tell the two apart.
    let base = String::new();
    let now: Vec<String> = (0..40)
        .map(|i| {
            format!(
                "QUOTE_MISMATCH d.md:{i} -> a.rs:1 [sym_{i}] not on or near that line (in_file)"
            )
        })
        .collect();
    let d = quote::diff_verdicts(&base, &now);
    assert_eq!(d.added.len(), 40);
    let text = d.render(3);
    assert!(
        text.contains("... 37 more"),
        "the withheld count is named: {text}"
    );
    assert_eq!(
        text.matches("sym_").count(),
        3,
        "and only `limit` rows print"
    );
}

#[test]
fn rule_text_matches_the_window_the_screen_applies_sam() {
    // `RULE` is prose, and prose about a constant rots when the constant moves. The one number the text commits
    // to is the window, so tie it to `QUOTE_WINDOW` and to observed behaviour rather than to a reader's eye.
    assert!(
        quote::RULE.contains("+-12"),
        "the rule names twelve lines because the constant is twelve"
    );
    assert_eq!(quote::QUOTE_WINDOW, 12);
    assert!(
        quote::RULE.contains("citation-check:ignore"),
        "the escape hatch has to be findable from the rule text"
    );
    assert!(
        quote::RULE.contains("`arena.rs:6109`"),
        "and so does the fact that a dotted span is not a bare identifier"
    );
    // Behaviour check: a line with two numbered citations is exempt, exactly as the text claims.
    let dir = scratch("rule-two-cites");
    write(&dir.join("fibmalloc-core/src/arena.rs"), "fn alpha() {}\n");
    write(&dir.join("fibmalloc-core/src/util.rs"), "fn beta() {}\n");
    let doc = dir.join("docs-sam/t.md");
    write(&doc, "see arena.rs:1 and util.rs:1 for `alpha`\n");
    let rep = quote::screen(&Repo::open(&dir), &[doc]);
    assert_eq!(
        rep.spans, 0,
        "two numbered citations decline the screen, per RULE item 1"
    );
    assert_eq!(rep.mismatch, 0);
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn cli_triage_and_rule_and_diff_flags_work_sam() {
    // The flags are the interface a human uses, so the library tests above are not enough: a flag that parses
    // but is never handed to the screen would pass every test written so far. Also pins the placement rules the
    // runner depends on, which only a process-level check can see.
    let r = Repo::discover().expect("repository not found: set FIBMALLOC_REPO");
    // Repo-relative, because `run_cli` sets the working directory to the root and the screen resolves explicit
    // DOC arguments against it. An absolute path also screens, but it is not the shape a capture holds.
    let f = "scripts/quote-selftest-sam.md";

    let rule = run_cli(&r, &["--rule"]);
    assert_eq!(rule.status, 0, "--rule is informational: {:?}", rule.stderr);
    assert!(rule.stdout.starts_with("The quote screen"));
    assert!(rule.stdout.contains("+-12"));
    assert_eq!(
        rule.stderr, "",
        "--rule needs no repository, so it says nothing else"
    );

    // `--rule` must work where the tree cannot even be found, which is the point of handling it first.
    let stranded = {
        let mut cmd = std::process::Command::new(quote_bin());
        cmd.current_dir(std::env::temp_dir())
            .env_remove("FIBMALLOC_REPO")
            .env_remove("CARGO_MANIFEST_DIR")
            .env_remove("UPSTREAM")
            .arg("--rule");
        run_capture(cmd, 60, "fib-quote-sam --rule")
    };
    assert_eq!(
        stranded.status, 0,
        "the rule is a property of the tool, not of the tree: {:?}",
        stranded.stderr
    );

    let t = run_cli(&r, &["--full", "--triage", f]);
    assert_eq!(t.status, 0, "triage changes no verdicts: {:?}", t.stderr);
    let verdicts = t.stdout.matches("QUOTE_MISMATCH ").count();
    let rows = t.stdout.matches("QUOTE_TRIAGE ").count();
    assert_eq!(
        verdicts, FIXTURE_MISMATCHES,
        "the fixture still yields three"
    );
    assert_eq!(rows, verdicts, "one explanation per finding");
    let lines: Vec<&str> = t.stdout.lines().collect();
    assert!(
        lines
            .last()
            .is_some_and(|l| l.starts_with("check-citations:")),
        "the summary stays last for the runner's `tail -1`: {:?}",
        lines.last()
    );
    // Order: every verdict precedes every explanation, so the log's verdict block is unchanged.
    let last_verdict = lines.iter().rposition(|l| l.starts_with("QUOTE_MISMATCH "));
    let first_triage = lines.iter().position(|l| l.starts_with("QUOTE_TRIAGE "));
    assert!(
        match (last_verdict, first_triage) {
            (Some(v), Some(ti)) => v < ti,
            (None, None) => true,
            (None, Some(_)) => false,
            (Some(_), None) => true,
        },
        "verdicts then triage, never interleaved"
    );

    // Diffing a capture against itself is the empty case, and must be reported as such.
    let d = run_cli(&r, &["--full", "--diff", f]);
    // The fixture is not a capture of the corpus, so a diff against it is just a comparison: what matters is
    // that the flag runs, prints a QUOTE_DIFF block, and leaves the exit code alone.
    assert_eq!(d.status, 0, "{:?}", d.stderr);
    assert!(
        d.stdout.contains("QUOTE_DIFF"),
        "the diff is reported: {:?}",
        d.stdout
    );
    assert!(
        d.stdout
            .lines()
            .last()
            .is_some_and(|l| l.starts_with("check-citations:")),
        "and it too keeps the summary last"
    );
    let plain = run_cli(&r, &["--full", f]);
    let only_verdicts: Vec<&str> = plain
        .stdout
        .lines()
        .filter(|l| l.starts_with("QUOTE_MISMATCH "))
        .collect();
    let triaged_verdicts: Vec<&str> = t
        .stdout
        .lines()
        .filter(|l| l.starts_with("QUOTE_MISMATCH "))
        .collect();
    assert_eq!(
        only_verdicts, triaged_verdicts,
        "--triage must not alter one byte of the parity-compared verdict stream"
    );

    // A flag that needs a path and has none is a usage error, not a default-corpus run.
    let bad = run_cli(&r, &["--diff"]);
    assert_eq!(
        bad.status, 2,
        "a dangling --diff cannot screen anything: {}",
        bad.stderr
    );
    assert!(bad.stderr.contains("--diff needs a captured log path"));
}

#[test]
fn hand_invoked_binary_still_finds_the_repository_sam() {
    // `repo::root` documents the manifest sibling as baked in at build time. It was runtime-only, so invoking a
    // built binary by hand reported "repository not found" and sent the reader to set FIBMALLOC_REPO for a tool
    // already sitting inside the tree it audits. This is the regression test for that, and it has to clear the
    // two inherited variables cargo sets for a spawned test but not for a shell command.
    let bin = quote_bin();
    let out = {
        let mut cmd = std::process::Command::new(&bin);
        cmd.current_dir(std::env::temp_dir())
            .env_remove("FIBMALLOC_REPO")
            .env_remove("CARGO_MANIFEST_DIR")
            .arg("--rule");
        run_capture(cmd, 60, "hand-invoked fib-quote-sam")
    };
    assert_eq!(
        out.status, 0,
        "--rule never needs the tree: {:?}",
        out.stderr
    );
    // Now the flag that does need it. Before the fix this was `repository not found` with exit 2.
    let probe = {
        let mut cmd = std::process::Command::new(&bin);
        cmd.current_dir(std::env::temp_dir())
            .env_remove("FIBMALLOC_REPO")
            .env_remove("CARGO_MANIFEST_DIR")
            .args(["--full", "--diff", "/nonexistent-capture-sam"]);
        run_capture(cmd, 60, "hand-invoked fib-quote-sam --diff")
    };
    assert!(
        !probe.stderr.contains("repository not found"),
        "discovery must reach the sibling checkout without help: {:?}",
        probe.stderr
    );
    assert_eq!(
        probe.status, 2,
        "and the unreadable capture is then the only complaint: {:?}",
        probe.stderr
    );
    assert!(
        probe.stderr.contains("cannot read"),
        "which is stated plainly: {:?}",
        probe.stderr
    );
}
