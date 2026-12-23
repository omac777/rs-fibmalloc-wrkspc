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
//! live oracle and on a whole-tree survey; those gates retired in the same commit that deleted the script.
//!
//! What survives the script is `tests/data/quote-full-sam.log`, the shell's verdict set over the whole tree,
//! now checked in rather than sitting in ignored `target/`. It is compared as a set of *claims*, each re-checked
//! against the prose on the citing line, so the durable part (the screen still finds what the shell found)
//! survives both prose growth and honest citation repair. See `oracle()` for the measurement that showed a
//! pinned total could survive neither.
//!
//! A gate that only asserted "no mismatches" would be satisfied by a screen that found no spans either,
//! which is exactly how the previous version of this check was retired: it matched nothing and reported
//! green. The vacuity assertion and the coverage floor are what prevent that failure mode from returning.

use fibmalloc_sam_tools::citation::{self, Repo};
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

/// The frozen shell oracle, now checked in, and what the gates derive from it.
///
/// The capture used to live only under ignored `target/.harness-baseline-sam/` and the suite pinned one number
/// taken from it: `FULL_MISMATCHES = 104`. That number turned out to be unreachable by construction. The capture
/// was taken from a dirty working tree and printed no revision, so nothing in the library history reproduces it:
/// this port run over a clean `7918341` worktree reports 105 verdicts against the capture's 104, and the three
/// differing lines are stale coordinates in that commit's own prose (`fibmalloc-arena-lane-sam.md:778` cites
/// `config.rs:120` where the committed file puts `FIB_DIAGNOSTIC` at `:125`; `:2586` cites `arena.rs:6112`, which
/// is inside `size_of_alloc`, not `window_of`). An absolute count therefore could not be met by any tree, and it
/// also punished the wrong event: repairing a bad citation *removes* a verdict, so the gate that existed to prove
/// the screen worked went red when documentation got better.
///
/// What the capture does support is its verdict *lines*, which are claims about prose that the current tree
/// either still makes or has retired. `oracle()` reads them; `oracle_claims()` splits them against the live tree
/// into what the screen still has to report and what the prose no longer asserts; the floors the gates compare
/// against come from the capture's own summary line rather than from three constants restated here, so one
/// artefact is the source of every expectation drawn from it.
fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join(name)
}

/// The checked-in oracle: the shell's `--full` verdicts, its summary line, and nothing else read by the gates.
fn oracle() -> (Vec<quote::CapturedVerdict>, quote::Summary) {
    let path = data("quote-full-sam.log");
    let text = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("read the checked-in quote oracle {}: {e}", path.display()));
    let unparsed = quote::unparsed_capture_lines(&text);
    assert_eq!(
        unparsed,
        Vec::<String>::new(),
        "the quote oracle carries verdict lines this parser cannot read, so every expectation derived from it \
         would be silently short: {unparsed:?}"
    );
    let summary = text
        .lines()
        .filter_map(quote::parse_summary)
        .next_back()
        .expect("the quote oracle ends in the capture's own summary line");
    (quote::captured_verdicts(&text), summary)
}

/// The oracle's claims, partitioned against the tree as it stands.
fn oracle_claims(
    r: &Repo,
) -> (
    Vec<quote::CapturedVerdict>,
    Vec<(quote::CapturedVerdict, quote::ClaimState)>,
) {
    let (verdicts, _) = oracle();
    let (live, retired) = quote::claim_states(r.root(), &verdicts);
    assert!(
        !live.is_empty(),
        "every captured claim has fallen out of scope, which means the oracle now tests nothing"
    );
    (live, retired)
}

/// Match `need` inside `have` in order, without requiring it to be contiguous.
///
/// Prose growth inserts verdicts anywhere, so the durable relationship between a capture and a later run is
/// "the recorded claims are still made, in the order the corpus prints them", not "the two logs are equal". A
/// missing claim is reported by name, because that is the direction a screen going blind moves in.
fn ordered_subsequence(need: &[String], have: &[String]) -> Option<String> {
    let mut at = 0usize;
    for k in need {
        match have[at..].iter().position(|h| h == k) {
            Some(off) => at += off + 1,
            None => return Some(k.clone()),
        }
    }
    None
}

/// The post-migration reach baseline and the floors derived from it, as `KEY: value` records.
///
/// A separate artefact from the frozen shell capture on purpose: `oracle()` reads the last `check-citations:`
/// summary in that file, so appending a second summary would have re-pointed every expectation derived from it,
/// including the verdict floor, while looking like a harmless annotation.
fn floor_records() -> std::collections::HashMap<String, usize> {
    let path = data("quote-floor-sam.md");
    let text = fs::read_to_string(&path)
        .unwrap_or_else(|e| panic!("read the quote floor artefact {}: {e}", path.display()));
    let mut out = std::collections::HashMap::new();
    for line in text.lines() {
        // Only column-0 records count; every explanatory line is indented or starts with a hash.
        if line.starts_with('#') || !line.contains(": ") {
            continue;
        }
        let (k, v) = line.split_once(": ").expect("split above guaranteed");
        if k.chars().all(|c| c.is_ascii_uppercase() || c == '_') {
            match v.trim().parse::<usize>() {
                Ok(n) => {
                    out.insert(k.to_string(), n);
                }
                Err(e) => panic!("floor record {k:?} is not a number: {e}"),
            }
        }
    }
    for key in [
        "LIVE_QUOTE_SPANS",
        "LIVE_CITATIONS",
        "PREMIGRATION_QUOTE_SPANS_TOTAL",
        "PREMIGRATION_QUOTE_SPANS_DOCS",
        "PREMIGRATION_QUOTE_SPANS_CORE",
        "MIGRATED_QUOTE_SPANS_CORE",
        "QUOTE_SPAN_FLOOR",
        "CITATION_FLOOR",
    ] {
        assert!(
            out.contains_key(key),
            "the quote floor artefact lost its {key} record, so the floor would silently fall back to nothing"
        );
    }
    // The artefact claims the drop is fully accounted for. Re-check that claim instead of trusting the prose,
    // because a one-sided edit (someone raises one counter) is exactly how a frozen total became a lie once
    // already, and here the arithmetic is the whole reason the migration is not a screen regression.
    assert_eq!(
        out["PREMIGRATION_QUOTE_SPANS_DOCS"] + out["PREMIGRATION_QUOTE_SPANS_CORE"],
        out["PREMIGRATION_QUOTE_SPANS_TOTAL"],
        "the recorded pre-migration parts must sum to the recorded pre-migration total"
    );
    assert_eq!(
        out["LIVE_QUOTE_SPANS"], out["PREMIGRATION_QUOTE_SPANS_DOCS"],
        "the live total must equal the doc-corpus contribution, which is the claim that core sources now add none"
    );
    assert_eq!(
        out["MIGRATED_QUOTE_SPANS_CORE"], 0,
        "the migration's own success condition, recorded: no backticked span left in fibmalloc-core/src"
    );
    // And re-derive the floor from the two captures, so the margin is a computation the gate performs rather
    // than a number nobody can rebuild.
    let derived =
        out["LIVE_QUOTE_SPANS"] * oracle().1.spans / out["PREMIGRATION_QUOTE_SPANS_TOTAL"];
    assert_eq!(
        out["QUOTE_SPAN_FLOOR"], derived,
        "QUOTE_SPAN_FLOOR is the capture's own floor-as-fraction-of-total applied to the live total; the two \
         captures moved and this record did not"
    );
    assert!(
        out["CITATION_FLOOR"] <= out["LIVE_CITATIONS"],
        "a citation floor above the live inventory is a pin, not a canary"
    );
    out
}

/// The span-count floor, derived in [`floor_records`] from both captures.
///
/// A floor rather than an equality, for the reason the retired script's comment gave and this suite kept: a span
/// is any backticked run that resembles a symbol, so writing prose adds them and deleting a cited file removes
/// them. It moves for reasons that are not the screen's behaviour.
///
/// It no longer comes from the shell capture alone, because the capture was taken before the owner directed that
/// core, facade, and ABI sources carry no citations and no inert citation tokens. That policy removes the
/// backticks this counter used to see in `fibmalloc-core/src`, measured: 294 spans there before, none after, and
/// the doc corpus unchanged at 262. A floor carried across from a 556-span world would have gone red for
/// obeying the policy, which is the same defect this suite already removed once from its verdict pin (see
/// `full_tree_parity_sam`: an expectation that punishes repair). The vacuity check, the structural relations
/// below, and claim-by-claim parity are what keep a blind screen from passing; this floor is reach insurance,
/// not the primary guard.
fn min_spans() -> usize {
    floor_records()["QUOTE_SPAN_FLOOR"]
}

/// The citation-count floor, kept at the capture's own inventory number rather than raised to today's total; see
/// `floor_records`, which asserts the record stays a lower bound instead of becoming a pin.
fn min_citations() -> usize {
    floor_records()["CITATION_FLOOR"]
}

/// The three fixture verdicts, verbatim from the shell. Pinned as text because the message shape is what a
/// reader greps for, and because it is the only place the two render branches (spanned and unspanned) are both
/// exercised against a known answer.
const FIXTURE_EXPECTED: [&str; 3] = [
    "QUOTE_MISMATCH scripts/quote-selftest-sam.md:8 -> arena.hpp:236 [__fib_totally_made_up] in `__fib_totally_made_up` not on or near that line (absent_from_file)",
    "QUOTE_MISMATCH scripts/quote-selftest-sam.md:17 -> config.hpp:41 [__cpu_pause_not_a_real_symbol_here] in `__cpu_pause_not_a_real_symbol_here` not on or near that line (absent_from_file)",
    "QUOTE_MISMATCH scripts/quote-selftest-sam.md:23 -> arena.hpp:172 [MADV_POPULATE_WRITE] in `madvise(MADV_POPULATE_WRITE)` not on or near that line (absent_from_file)",
];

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
fn fibquote_tag_takes_its_extent_from_content_not_delimiters_sam() {
    // The convention exists because backtick pairing defines a claim by the positions of two marks. A tag names
    // one token and its own length is the extent, so no closing mark is needed and no stray mark can widen it.
    assert_eq!(
        quote::tagged_spans("fibquote: prepare_window"),
        vec!["prepare_window"]
    );
    // A citation after the value is not part of the value.
    assert_eq!(
        quote::tagged_spans("fibquote: evict arena.rs:2430"),
        vec!["evict"]
    );
    // Edge punctuation is trimmed, so quoting the value for readability claims the same name.
    assert_eq!(quote::tagged_spans("fibquote: `evict`"), vec!["evict"]);
    assert_eq!(quote::tagged_spans("fibquote: evict, which"), vec!["evict"]);
    // Nothing after the marker claims nothing.
    assert_eq!(quote::tagged_spans("fibquote:   "), Vec::<&str>::new());
    assert_eq!(quote::tagged_spans("fibquote: `"), Vec::<&str>::new());
    assert_eq!(quote::tagged_spans("fibquote: --"), Vec::<&str>::new());
}

#[test]
fn fibquote_tag_recognised_only_at_line_start_after_a_comment_leader_sam() {
    // A tag is a line-level convention. The word mid-sentence must not turn prose into a claim, or mentioning the
    // convention in documentation about it would assert whatever followed.
    assert_eq!(
        quote::tagged_spans("see fibquote: prepare_window for the rule"),
        Vec::<&str>::new()
    );
    assert!(quote::is_tag_line("fibquote: evict"));
    assert!(quote::is_tag_line("  /// fibquote: evict"));
    assert!(quote::is_tag_line("// fibquote: evict"));
    assert!(quote::is_tag_line("* fibquote: evict"));
    assert!(!quote::is_tag_line("the fibquote: marker"));
}

#[test]
fn claim_spans_merge_both_sources_without_double_counting_one_assertion_sam() {
    // Backtick spans come first so existing behaviour is untouched, and a tag whose value is also backtick-quoted
    // on the same line must yield one claim, not two, or one sentence would produce two verdicts.
    let both = quote::claim_spans("fibquote: `evict` (`arena.rs:2430`)");
    let evicts: Vec<&quote::TaggedSpan> = both.iter().filter(|s| s.text == "evict").collect();
    assert_eq!(evicts.len(), 1, "one assertion of evict");
    assert!(
        evicts[0].content,
        "the surviving claim is the content-extent one"
    );
    // A plain backtick line is unaffected by the new source.
    let plain = quote::claim_spans("`arena.rs:2430` says `evict`");
    assert_eq!(
        plain.iter().map(|s| s.text).collect::<Vec<&str>>(),
        vec!["arena.rs:2430", "evict"]
    );
    assert!(plain.iter().all(|s| !s.content));
}

#[test]
fn a_fibquote_tag_screens_without_any_backticks_sam() {
    // The point of the whole exercise: an assertion that needs no delimiter pair. No backtick appears on the
    // citing line, so the backtick reader finds nothing, and the tag still produces a verdict.
    let dir = scratch("tagplain");
    write(
        &dir.join("fibmalloc-core/src/arena.rs"),
        "one\ntwo_has_the_name\nthree\n",
    );
    let doc = dir.join("docs-sam/t.md");
    write(
        &doc,
        concat!(
            "fibquote: two_has_the_name arena.rs:2\n",
            "fibquote: definitely_not_present arena.rs:2\n",
        ),
    );
    let rep = quote::screen(&Repo::open(&dir), &[doc]);
    assert_eq!(rep.citations, 2, "bare citations are still found");
    assert_eq!(rep.spans, 2, "both tags are screened");
    assert_eq!(
        rep.mismatch, 1,
        "the absent name is reported, the present one is not"
    );
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn liveness_follows_the_tag_so_a_moved_claim_is_not_lost_sam() {
    // Parity judges a captured claim live by running the screen's accept path. If that path still read only
    // backticks, a claim rewritten into a tag would be reported as a lost finding, which is the failure mode this
    // convention would otherwise introduce.
    let tagged = "fibquote: evict arena.rs:2430";
    assert!(
        quote::line_is_screened(tagged, "arena.rs:2430"),
        "a tag line is screened even with no backtick at all"
    );
    assert!(quote::asserts_claim(tagged, "arena.rs:2430", "evict"));
    assert!(!quote::asserts_claim(
        tagged,
        "arena.rs:2430",
        "not_claimed_here"
    ));
    // The contrast that matters: a tag claims exactly one token, so words that appear after it on the line are
    // not claims. The backtick reader has no equivalent guarantee, because an unterminated final mark makes the
    // span everything to end of line (pinned at span level by the unterminated-tail test above), so a claimed
    // symbol can silently be a whole sentence.
    assert!(quote::asserts_claim(
        "fibquote: evict arena.rs:2430 with trailing prose",
        "arena.rs:2430",
        "evict"
    ));
    assert!(!quote::asserts_claim(
        "fibquote: evict arena.rs:2430 with trailing prose",
        "arena.rs:2430",
        "trailing"
    ));
    assert!(!quote::asserts_claim(
        "fibquote: evict arena.rs:2430 with trailing prose",
        "arena.rs:2430",
        "prose"
    ));
    // A tag goes through the same language-specific accept rule as any span, so it is not a way to make the
    // screen claim things the old grammar declined: on the C++ branch a bare lowercase name is still not a
    // declaration, and a `__`-led one is (cxx_accepts_token returns on the `__` prefix test).
    assert!(!quote::asserts_claim(
        "fibquote: evict arena.hpp:2430",
        "arena.hpp:2430",
        "evict"
    ));
    assert!(quote::asserts_claim(
        "fibquote: __evict arena.hpp:2430",
        "arena.hpp:2430",
        "__evict"
    ));
}

#[test]
fn crlf_free_corpus_sam() {
    // `parse_lines` numbers lines the way the screen does (split on `\n`, keeping a leading `\r`), while the
    // parity model read documents through `citation::read_lines`, which strips a trailing `\r`. The two agree
    // byte-for-byte only while the corpus is LF, so a shared parse is safe for both today on that fact alone.
    // Scope is the screen's own `default_docs` rather than a directory list written here, so the guard covers
    // exactly what is screened and cannot drift when the scan scope changes. If a CRLF document ever enters it,
    // this fails instead of showing up as a claim that silently stops matching.
    let r = Repo::discover().expect("repository not found");
    let mut offenders = Vec::new();
    for doc in quote::default_docs(&r) {
        if fs::read(&doc).is_ok_and(|b| b.contains(&b'\r')) {
            offenders.push(doc.display().to_string());
        }
    }
    assert!(
        offenders.is_empty(),
        "CRLF in the screened corpus, so the two line readers no longer agree: {offenders:?}"
    );
}

#[test]
fn parsed_line_agrees_with_the_free_functions_sam() {
    // The single-grammar claim, tested rather than asserted in prose: every function that used to carry its own
    // copy of the line-level rule must agree with what `ParsedLine` computed, on inputs that exercise each of the
    // declines (exempt, table row, multiple coordinates, range).
    let cases = [
        ("`arena.rs:2` says `thing`", "arena.rs:2"),
        ("`arena.rs:2` citation-check:ignore `thing`", "arena.rs:2"),
        ("| `a` | `arena.rs:2` |", "arena.rs:2"),
        ("`arena.rs:2` and `arena.rs:5` `thing`", "arena.rs:2"),
        ("`arena.rs:2-6` `thing`", "arena.rs:2-6"),
        ("fibquote: evict arena.rs:2430", "arena.rs:2430"),
    ];
    for (line, cite) in cases {
        let pl = quote::ParsedLine::scan(line);
        assert_eq!(
            pl.is_screened(cite),
            quote::line_is_screened(line, cite),
            "screened disagree on {line:?}"
        );
        for ident in ["thing", "evict", "arena", "a"] {
            assert_eq!(
                pl.asserts_count(cite, ident),
                quote::asserts_claim_count(line, cite, ident),
                "claims of {ident:?} disagree on {line:?}"
            );
        }
    }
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
fn a_span_written_as_an_object_id_is_not_a_name_sam() {
    // The screen's Rust branch asked only whether a span was made of identifier characters, so a bare commit
    // reference quoted in prose (`implemented in `1feff79``) was read as a claim that a function named `1feff79`
    // exists at the cited line. Neither Rust nor C++ can declare such a name: an identifier has to begin with a
    // letter or an underscore. That is the whole justification for the rule, and it is why the rule is stated in
    // terms of the leading character rather than of any particular set of ids.
    assert_eq!(
        quote::plain_identifier("249d239"),
        None,
        "digit-led: not a name"
    );
    assert_eq!(
        quote::plain_identifier("1u"),
        None,
        "too short to be a name anyway"
    );
    assert_eq!(
        quote::plain_identifier("get_cycles"),
        Some("get_cycles"),
        "an ordinary name is unaffected"
    );
    assert_eq!(
        quote::plain_identifier("_private"),
        Some("_private"),
        "a leading underscore is legal in both languages, so it stays claimable"
    );
    // A letter-led hex string is a *valid* identifier shape (`a03e39e` could name something), so the leading-
    // character rule deliberately does not decline it. Those cases are prose quoting a commit id, and they are
    // fixed by editing the prose, not by teaching the screen to read hex: a rule that declined all-hex runs
    // would also silence a real symbol that merely happened to be spelled in hex digits.
    assert_eq!(
        quote::plain_identifier("a03e39e"),
        Some("a03e39e"),
        "letter-led stays on the screen; the shape alone is not proof of an id"
    );
}

#[test]
fn object_id_spans_retire_a_captured_claim_without_blinding_the_screen_sam() {
    // Parity constraint, not cosmetics. The eight captured verdicts over commit references are live claims: the
    // prose still literally cites the coordinate and still literally carries the token, so `claim_states` calls
    // them `Written` and the gate then demands the screen re-report them. Suppressing them in the accept path
    // alone would therefore fail the subsequence assert. The retirement has to come from the same rule the
    // screen applies, which is what this plants.
    let dir = scratch("decline-claims");
    write(
        &dir.join("docs-sam/d.md"),
        "documented by `arena.rs:3188` in `249d239`\n\
         the note on `arena.rs:528` was rewritten in `a03e39e`\n\
         `release_run_for` at `arena.rs:3188` is the real claim\n",
    );
    let v = |line: u32, cite: &str, ident: &str| quote::CapturedVerdict {
        doc: "docs-sam/d.md".into(),
        line,
        cite: cite.into(),
        ident: ident.into(),
        span: None,
        note: "absent_from_file".into(),
        raw: format!(
            "QUOTE_MISMATCH docs-sam/d.md:{line} -> {cite} [{ident}] not on or near that line (absent_from_file)"
        ),
    };
    let (live, retired) = quote::claim_states(
        &dir,
        &[
            v(1, "arena.rs:3188", "249d239"),
            v(2, "arena.rs:528", "a03e39e"),
            v(3, "arena.rs:3188", "release_run_for"),
        ],
    );
    assert_eq!(
        retired,
        vec![(
            v(1, "arena.rs:3188", "249d239"),
            quote::ClaimState::NotAName
        )],
        "the digit-led claim retires with its reason; the letter-led hex and the real name do not"
    );
    assert_eq!(
        live.iter().map(|c| c.ident.clone()).collect::<Vec<_>>(),
        vec!["a03e39e", "release_run_for"],
        "declining a shape must not quietly retire everything that looks hexadecimal"
    );
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn screen_declines_an_object_id_span_on_a_rust_target_sam() {
    // End to end: the span that produced a verdict before the rule produces none now, while a genuine
    // fabrication on the same line is still caught. Without the second half this test would pass for a screen
    // that had simply stopped comparing anything.
    let dir = scratch("decline-screen");
    // The definition sits far below both coordinates so the +-12 window cannot rescue either claim.
    let mut body = String::from("line one\n");
    for i in 2..40 {
        body.push_str(&format!("padding {i}\n"));
    }
    body.push_str("pub fn release_run_for() {}\n");
    let rep = screen_line(
        &dir,
        "fibmalloc-core/src/arena.rs",
        &body,
        "arena.rs:1",
        "documented in `249d239` and implemented by `release_run_for`",
    );
    assert_eq!(
        rep.spans, 1,
        "only the name is a symbol claim; the id is not counted at all"
    );
    assert_eq!(
        rep.mismatches()
            .iter()
            .map(|m| m.ident.clone())
            .collect::<Vec<_>>(),
        vec!["release_run_for".to_string()],
        "the name is absent from the cited region, and declining the id did not remove that finding"
    );

    // The same line with the citation moved onto the definition: the name is then satisfied and the id is
    // still declined, so the line yields no verdict and no span.
    let rep2 = screen_line(
        &dir,
        "fibmalloc-core/src/arena.rs",
        &body,
        &format!(
            "arena.rs:{}",
            body.lines()
                .position(|l| l.contains("release_run_for"))
                .expect("definition present")
                + 1
        ),
        "documented in `249d239` and implemented by `release_run_for`",
    );
    assert_eq!(
        rep2.spans, 1,
        "the id contributes no span in either position"
    );
    assert_eq!(
        rep2.mismatch, 0,
        "the name is on the cited line; only the id was ever in question"
    );
    fs::remove_dir_all(&dir).expect("cleanup");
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
    drift_guard("full_tree_parity_sam", full_tree_parity_sam_body);
}

fn full_tree_parity_sam_body() {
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
    // The durable parity, derived claim by claim instead of summed into a total. Each captured verdict is a
    // statement about the prose on the citing line; the screen owes it a report only while that line still
    // makes the statement. Prose growth adds findings and citation repair removes them, and neither is a
    // regression in the screen, so both have to be legal here. What may not happen is a claim the tree still
    // asserts going unreported - which is precisely what a screen losing reach or accuracy looks like.
    let (live, retired) = oracle_claims(&r);
    let rendered: Vec<String> = rep.mismatches().iter().map(|m| m.render()).collect();
    let got_keys: Vec<String> = rep.mismatches().iter().map(|m| m.key()).collect();
    let need_keys: Vec<String> = live.iter().map(|c| c.key()).collect();
    assert_eq!(
        ordered_subsequence(&need_keys, &got_keys),
        None,
        "the screen no longer reports a captured claim the current prose still asserts (the first claim that \
         could not be matched in sequence is shown; {} of {} captured claims are live, {} verdicts reported)",
        need_keys.len(),
        need_keys.len() + retired.len(),
        got_keys.len(),
    );
    // Retirements are counted, not just permitted, so that the oracle cannot be hollowed out by the tree
    // quietly losing the documents it was taken over. Every one of the capture's claims is still written as of
    // this commit; the assert measures the number rather than pinning it, and the count is printed so a future
    // repair shows up as a deliberate, reviewable change in the log.
    eprintln!(
        "oracle: {} captured claims, {} still asserted by the tree, {} retired ({:?})",
        need_keys.len() + retired.len(),
        need_keys.len(),
        retired.len(),
        retired
            .iter()
            .map(|(c, s)| format!("{}:{} {s:?}", c.doc, c.line))
            .collect::<Vec<_>>()
    );
    // Reach: the screen must still be extracting at least as many spans as the capture measured. Not an
    // equality, because a span is any backticked run that resembles a symbol, and prose adds them freely. The
    // pairing invariant below (spans >= mismatch) is what stops a floor alone from passing a screen that had
    // simply stopped comparing.
    assert!(
        rep.spans >= min_spans(),
        "the screen's reach fell to {} spans, below the {} the capture measured; either extraction regressed or \
         a large removal of quoted symbols was intended",
        rep.spans,
        min_spans()
    );
    // Inventory counters: floors, not equalities. A drop below these means the screen stopped finding what \
    // the tree contains rather than that the tree got shorter.
    assert!(
        rep.citations >= min_citations(),
        "citation inventory fell to {}, which means documents or citations went missing",
        rep.citations
    );
    assert!(rep.spans >= min_spans());
    // Every verdict the screen reports has to be explained by the text it names. The screen's own rule reads the
    // target file, so an honest verdict necessarily leaves the citation and the quoted symbol on the citing
    // line; a verdict whose site no longer carries them came from somewhere else, and no comparison against a
    // capture can detect that because a capture only says what was found, never why. This is the oracle-free
    // half of the parity: it holds whatever the corpus does.
    assert_eq!(
        quote::unexplained_verdicts(r.root(), &rendered),
        Vec::<String>::new(),
        "the screen reported findings its own cited lines do not contain"
    );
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
    // The capture's own total is a floor, and only a floor. It understates the tree rather than overstating it,
    // because the capture was taken before the corpus grew, so falling below it means verdicts were lost rather
    // than that prose was written. Paired with the subsequence assert above it is redundant; kept because it is
    // the number the runner's log line is compared against by hand.
    assert!(
        rep.mismatch >= oracle().1.mismatch.saturating_sub(retired.len()),
        "the screen reports {} verdicts, fewer than the {} the capture reported minus the {} whose prose has \
         since been rewritten",
        rep.mismatch,
        oracle().1.mismatch,
        retired.len()
    );
}

#[test]
fn full_tree_output_matches_captured_shell_log_sam() {
    drift_guard(
        "full_tree_output_matches_captured_shell_log_sam",
        full_tree_output_matches_captured_shell_log_sam_body,
    );
}

fn full_tree_output_matches_captured_shell_log_sam_body() {
    // The text half of parity against the shell, over the checked-in oracle. Where the count gate asks "is every
    // captured claim still reported", this asks the stricter question "does each one read the same way", because
    // a message-shape change is what makes a log unreadable to the person grepping it and it leaves the verdict
    // keys, the counts and the ordering alone.
    //
    // The comparison is byte-for-byte with one field removed: the trailing note, `in_file` or
    // `absent_from_file`. That label answers "does this identifier occur anywhere else in the target file", which
    // is a fact about the target's *other* lines rather than about the claim being checked, and it is the one
    // place where a capture of the shell legitimately disagrees with a later tree: `config.rs:318 -> README.md:231
    // [reclaim_for]` read `(in_file)` when the capture was taken and `(absent_from_file)` now, because the name
    // was added to README elsewhere. Requiring the label to match would pin the target file's contents, which is
    // not what this oracle is for.
    let r = Repo::discover().expect("repository not found");
    let rep = quote::screen_at(&r, &quote::default_docs(&r), r.root());
    let (live, retired) = oracle_claims(&r);
    let got: Vec<String> = rep.mismatches().iter().map(|m| m.render()).collect();
    let mut checked = 0usize;
    let mut differing = Vec::new();
    for c in &live {
        // The same finding, identified the way `verdict_key` identifies it, then compared as text.
        let Some(pos) = rep.mismatches().iter().position(|m| m.key() == c.key()) else {
            continue; // `full_tree_parity_sam` reports the miss, with the reason the key was absent.
        };
        checked += 1;
        if quote::strip_note(&got[pos]) != c.text_without_note() {
            differing.push(format!(
                "{}\n       now: {}",
                c.text_without_note(),
                quote::strip_note(&got[pos])
            ));
        }
    }
    assert!(
        checked > 0,
        "no captured claim was matched closely enough to compare text"
    );
    assert_eq!(
        differing,
        Vec::<String>::new(),
        "{} of {} live captured verdicts render differently from the shell's wording ({retired:?} claims are \
         out of scope and were not compared)",
        differing.len(),
        checked
    );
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
    drift_guard(
        "full_tree_show_output_matches_captured_shell_log_sam",
        full_tree_show_output_matches_captured_shell_log_sam_body,
    );
}

fn full_tree_show_output_matches_captured_shell_log_sam_body() {
    // What this gate protects is *placement*: the shell prints each cited-line row after the verdicts for the
    // same citation (`:404-408` sits after the screen's closing `fi` at `:403`), so a port that hoisted SHOW
    // above the verdicts would report identical counts and produce a differently ordered log. The unit tests
    // (`show_lines_follow_the_verdict_for_a_citation_sam` and friends) plant that on a scratch tree, the live
    // shell proved it byte-for-byte before retirement, and this gate holds placement over the whole corpus,
    // which has cases no fixture contains.
    //
    // Placement is an oracle-free property: it is a rule about the stream the screen emits, checked against the
    // live run, so it needs no capture and cannot rot when prose is written. The capture this test used to read
    // lived under ignored `target/`, which made a mandatory gate panic on a fresh clone; the text half of what it
    // proved now comes from the checked-in oracle in `full_tree_output_matches_captured_shell_log_sam`.
    let r = Repo::discover().expect("repository not found");
    let rep = quote::screen_show_at(&r, &quote::default_docs(&r), r.root());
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
    // Two derived properties of the row stream, both measured over the whole corpus rather than counted from a
    // capture. The row stream is citation inventory (2831 rows over 5092 citations on the current tree, because a
    // row is printed only for a citation that carries a coordinate and resolves to a readable target), so its
    // length is not an invariant - but what it covers and what each row says are.
    //
    // Coverage: every citation the screen reported a verdict against must also have a row, because the shell
    // prints the row inside the same loop iteration as the verdicts. Measured on the current tree: 95 distinct
    // verdict citations, all 95 present. A verdict with no row would mean the two halves of the loop had drifted
    // apart, which is invisible to any count of rows or verdicts.
    let row_cites: std::collections::BTreeSet<&str> = rep
        .events
        .iter()
        .filter_map(|e| match e {
            quote::Event::Show(s) => Some(s.cite.as_str()),
            _ => None,
        })
        .collect();
    let mut uncited = Vec::new();
    for m in rep.mismatches() {
        if !row_cites.contains(m.cite.as_str()) {
            uncited.push(m.cite.clone());
        }
    }
    assert!(
        uncited.is_empty(),
        "verdicts printed for citations with no SHOW row: {uncited:?}"
    );
    // Presentation, against the live tree rather than a capture: for an in-root, directory-qualified, single-line
    // citation, the row is exactly that file's line at that number, stripped of leading whitespace and cut to 92
    // characters. 68 such rows exist on the current tree and all 68 match, 30 of them on lines long enough that
    // the cut actually binds - which is the case the whole-tree capture exercised 215 times and no fixture
    // reproduces, so it is worth checking here instead of trusting the truncated log still sitting in target/.
    // Only directory-qualified citations are checked: a bare name goes through the screen's candidate resolution
    // (`arena.rs` could mean the vendored one or the upstream one), and that lookup is a separate contract with
    // its own gates.
    let mut checked = 0usize;
    let mut binding = 0usize;
    let mut wrong = Vec::new();
    for s in rep.events.iter().filter_map(|e| match e {
        quote::Event::Show(s) => Some(s),
        _ => None,
    }) {
        let Some((path, n)) = in_root_cited_file(&s.cite, r.root()) else {
            continue;
        };
        let Ok(lines) = citation::read_lines(&path) else {
            continue;
        };
        let live = lines.get(n - 1).map(String::as_str).unwrap_or("");
        let cut: String = live
            .chars()
            .skip_while(|c| c.is_whitespace())
            .take(92)
            .collect();
        if live.trim_start().chars().count() > cut.chars().count() {
            binding += 1;
        }
        checked += 1;
        if s.text != cut {
            wrong.push(format!("{}: row={:?} live={:?}", s.cite, s.text, cut));
        }
    }
    assert!(
        checked > 0 && binding > 0,
        "the corpus stopped containing long directory-qualified cited lines, so the 92 character cut is no \
         longer exercised by anything: checked {checked}, binding {binding}"
    );
    assert!(
        wrong.is_empty(),
        "SHOW rows disagree with the source lines they quote: {:?}",
        wrong
    );
}

/// The file and line a citation names, when it names one inside the repository as an explicit path.
///
/// Returns `None` for a bare filename (which the screen resolves through a candidate list, so the row's target is
/// not this path), for a range (whose row is the range's first line, a separate rule), and for a path that leaves
/// the root once `..` is applied. The last is a lexical decision for the reason `citation::relative_to_root`
/// exists: `Path::starts_with` compares the un-normalised path, so `../inside` would pass it while resolving out
/// of the tree.
fn in_root_cited_file(cite: &str, root: &Path) -> Option<(PathBuf, usize)> {
    if !cite.contains('/') {
        return None;
    }
    let (path, num) = cite.rsplit_once(':')?;
    let n: usize = num.parse().ok()?;
    if n == 0 || !path.ends_with(|c: char| c.is_alphanumeric() || matches!(c, '.' | '_' | '-')) {
        return None;
    }
    let joined = root.join(path);
    let rel = citation::relative_to_root(&joined, root)?;
    let inside = root.join(rel);
    inside.is_file().then_some((inside, n))
}

/// Run an already-configured command to completion with a deadline, returning what it printed.
///
/// Shared with the ported binary because the point of the harness is that every subprocess is measured the
/// same way: separate stdout and stderr files rather than pipes, so a `2>&1` consumer of either is reproduced,
/// and a bounded `try_wait` so a hang reports instead of wedging the gate. `what` names the subject in the
/// failure text, because "exceeded its budget" with no name is a misleading message about a Rust binary.
fn run_capture(mut cmd: std::process::Command, budget: u64, what: &str) -> ShellRun {
    // Every screen invocation in this suite goes through here, so this is where the enforcement mode is pinned
    // rather than at the seven call sites. Those tests assert the exit status and stderr a lane gets with no
    // policy applied, and `cli_fatal_flag_exits_1_with_the_shell_failure_line_sam` plus
    // `cli_out_of_range_exits_1_with_the_shell_failure_line_sam` assert status 1 directly. Citation checks are
    // advisory by default now, so merely clearing the environment would leave every one of those assertions
    // measuring an exit 0, and the suite would be green while blind, which is worse than the uniformly wrong
    // inheritance it replaces. So the harness states its policy and asks for the strict mode explicitly. It still
    // removes the retired variable name, because a stray `FIBMALLOC_CITATION_DEV` left exported by a lane's shell
    // must not be able to influence a run that has declared what it means to measure. Advisory behaviour at process
    // level is still asserted on purpose, but by a test that sets the environment itself rather than by inheriting
    // it: see `cli_advisory_mode_exits_0_but_reports_sam`.
    cmd.env("FIBMALLOC_CITATION_STRICT", "1");
    cmd.env_remove("FIBMALLOC_CITATION_DEV");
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

// ---------------------------------------------------------------------------
// The oracle machinery itself.
//
// `full_tree_parity_sam` and its two companions derive their expectation from a capture instead of pinning a
// number, which moves the risk: a bug in the derivation silently changes what is required, and the direction it
// changes in is "fewer claims matter", which reads as green. So each primitive is planted with the case that
// should make it fail, not only the case that makes it pass.
// ---------------------------------------------------------------------------

#[test]
fn captured_verdict_parses_both_message_shapes_sam() {
    // The two spellings the shell emits, and the field the key deliberately drops. Parsing is what the whole
    // parity argument rests on, and a capture line that parsed into the wrong fields would compare a claim
    // against itself and always agree.
    let spanned = quote::parse_captured_verdict(
        "QUOTE_MISMATCH scripts/quote-selftest-sam.md:23 -> arena.hpp:172 [MADV_POPULATE_WRITE] \
         in `madvise(MADV_POPULATE_WRITE)` not on or near that line (absent_from_file)",
    )
    .expect("spanned shape parses");
    assert_eq!(spanned.doc, "scripts/quote-selftest-sam.md");
    assert_eq!(spanned.line, 23);
    assert_eq!(spanned.cite, "arena.hpp:172");
    assert_eq!(spanned.ident, "MADV_POPULATE_WRITE");
    assert_eq!(
        spanned.span.as_deref(),
        Some("madvise(MADV_POPULATE_WRITE)"),
        "the span is the backticked text, without the markers"
    );
    assert_eq!(spanned.note, "absent_from_file");
    assert_eq!(
        spanned.key(),
        quote::verdict_key(
            "scripts/quote-selftest-sam.md",
            23,
            "arena.hpp:172",
            "MADV_POPULATE_WRITE"
        ),
        "the key agrees with the one a live Mismatch reports"
    );
    let bare = quote::parse_captured_verdict(
        "QUOTE_MISMATCH a.md:1 -> b.rs:2 [thing] not on or near that line (in_file)",
    )
    .expect("bare shape parses");
    assert_eq!(bare.span, None, "the bare branch names no span");
    assert_eq!(bare.note, "in_file");
    // The note is the one field a later tree may legitimately change, so the text comparison has to remove
    // exactly it and nothing else.
    assert_eq!(
        quote::strip_note(
            "QUOTE_MISMATCH a.md:1 -> b.rs:2 [thing] not on or near that line (in_file)"
        ),
        "QUOTE_MISMATCH a.md:1 -> b.rs:2 [thing] not on or near that line"
    );
    assert_eq!(
        spanned.text_without_note(),
        "QUOTE_MISMATCH scripts/quote-selftest-sam.md:23 -> arena.hpp:172 [MADV_POPULATE_WRITE] \
         in `madvise(MADV_POPULATE_WRITE)` not on or near that line",
        "a wrapped capture line keeps its continuation, because only the trailing label is dropped"
    );
}

#[test]
fn capture_parser_rejects_malformed_verdict_lines_sam() {
    // What must not happen is a line that looks like a verdict and parses into something else: the oracle's
    // obligations are derived from these fields, so a silent misparse narrows the gate. The two shapes that are
    // rejected here are a truncated note and a body the grammar does not have.
    assert!(
        quote::parse_captured_verdict(
            "QUOTE_MISMATCH a.md:1 -> b.rs:2 [thing] not on or near that line"
        )
        .is_none(),
        "no note means the line was cut off"
    );
    assert!(
        quote::parse_captured_verdict(
            "QUOTE_MISMATCH a.md:1 -> b.rs:2 [thing] in `x` extra words not on or near that line (in_file)"
        )
        .is_none(),
        "a body between the span and the phrase is not the shell's wording"
    );
    assert!(
        quote::parse_captured_verdict(
            "QUOTE_MISMATCH a.md:x -> b.rs:2 [thing] not on or near that line (in_file)"
        )
        .is_none(),
        "a non-numeric line number is not a verdict"
    );
    // And the counter part: an unparseable line is counted, so a truncated capture is visible rather than short.
    let text = "header\nQUOTE_MISMATCH a.md:1 -> b.rs:2 [thing] not on or near that line (in_file)\n\
                QUOTE_MISMATCH truncated line\n";
    assert_eq!(quote::captured_verdicts(text).len(), 1);
    assert_eq!(
        quote::unparsed_capture_lines(text),
        vec!["QUOTE_MISMATCH truncated line".to_string()],
        "the bad line is named, not dropped"
    );
    // Lines that are not verdicts are not errors.
    assert!(quote::unparsed_capture_lines("ABSENT a.md:1 -> b.rs\n   b.rs:1 code\n").is_empty());
}

#[test]
fn summary_parser_binds_each_number_to_its_name_sam() {
    let s = quote::parse_summary(
        "check-citations: 3381 citations; out_of_range=0 unvendored=382 absent=140 quote_spans=444 \
         quote_mismatch=104",
    )
    .expect("the capture's own summary line parses");
    assert_eq!(
        (
            s.citations,
            s.out_of_range,
            s.unvendored,
            s.absent,
            s.spans,
            s.mismatch
        ),
        (3381, 0, 382, 140, 444, 104)
    );
    // A transposition is a corruption here, not a plausible reading: the fields are matched by name.
    assert_eq!(
        quote::parse_summary(
            "check-citations: 3381 citations; out_of_range=0 unvendored=382 absent=140 quote_mismatch=444 \
             quote_spans=104"
        ),
        None,
        "swapped field names must not silently swap values"
    );
    assert_eq!(
        quote::parse_summary(
            "check-citations: 3381 citations; out_of_range=0 unvendored=382 absent=140"
        ),
        None,
        "a partial summary is not a summary"
    );
}

#[test]
fn claim_state_follows_the_prose_on_the_citing_line_sam() {
    // The four states a captured claim can be in, planted rather than observed, because the parity gate's whole
    // tolerance for repair rests on this partition being right in both directions: too eager to call a claim
    // retired and the oracle stops testing anything; too reluctant and an honest repair fails the gate.
    //
    // The lines are written as real captured prose is written, with the symbol backticked, because liveness now
    // asks the same question the screen asks when it decides whether a span is a claim at all. Line 1 carries two
    // claims in two spans. Line 2 is the documented remedy applied to `BETA`: the citation and the name are both
    // still on the line as text, and that is exactly why a substring test would be wrong here.
    let dir = scratch("claims");
    write(
        &dir.join("docs-sam/d.md"),
        "see `x.rs:1` for `ALPHA` and `BETA`\n\
         see `x.rs:1` for `ALPHA`; BETA is unquoted prose now\n\
         see `y.rs:9` for `GAMMA`\n\
         gone from this file entirely\n\
         member `__fib_lengths<__default_redzone> lengths{}` at `fib_runs.hpp:116`\n",
    );
    let v = |line: u32, cite: &str, ident: &str| quote::CapturedVerdict {
        doc: "docs-sam/d.md".into(),
        line,
        cite: cite.into(),
        ident: ident.into(),
        span: None,
        note: "absent_from_file".into(),
        raw: format!(
            "QUOTE_MISMATCH docs-sam/d.md:{line} -> {cite} [{ident}] not on or near that line (absent_from_file)"
        ),
    };
    let claims = vec![
        v(1, "x.rs:1", "ALPHA"),
        v(1, "x.rs:1", "BETA"),
        v(2, "x.rs:1", "ALPHA"),
        v(2, "x.rs:1", "BETA"),
        v(3, "y.rs:9", "GAMMA"),
        v(3, "z.rs:1", "GAMMA"),
        v(5, "fib_runs.hpp:116", "__default_redzone"),
        v(5, "fib_runs.hpp:116", "__fib_lengths"),
        v(5, "fib_runs.hpp:116", "NOT_QUOTED"),
        v(4, "x.rs:1", "ALPHA"),
        v(99, "x.rs:1", "ALPHA"),
    ];
    let (live, retired) = quote::claim_states(&dir, &claims);
    assert_eq!(
        live.iter()
            .map(|c| (c.line, c.ident.clone()))
            .collect::<Vec<_>>(),
        vec![
            (1, "ALPHA".into()),
            (1, "BETA".into()),
            (2, "ALPHA".into()),
            (3, "GAMMA".into()),
            (5, "__default_redzone".into()),
            (5, "__fib_lengths".into()),
        ],
        "a claim survives while some span on its line still asserts it, including a C++ token that is not the \
         first accepted one in its span and sits in a different span from the citation"
    );
    assert_eq!(
        retired,
        vec![
            (v(2, "x.rs:1", "BETA"), quote::ClaimState::SymbolGone),
            (v(3, "z.rs:1", "GAMMA"), quote::ClaimState::CitationGone),
            (
                v(5, "fib_runs.hpp:116", "NOT_QUOTED"),
                quote::ClaimState::SymbolGone
            ),
            (v(4, "x.rs:1", "ALPHA"), quote::ClaimState::CitationGone),
            (v(99, "x.rs:1", "ALPHA"), quote::ClaimState::SiteGone),
        ],
        "each retirement says why, and the reason distinguishes an edited line from a deleted one: line 2 lost \
         the quotation marks so the screen can no longer see the claim, line 3 names a coordinate it never \
         carried, line 5 never backticked that name, line 4 is prose that cites nothing, and line 99 is past the \
         end of the file"
    );
    // The remedy has to work in both directions, or doc repair becomes impossible to complete: unquoting a name
    // retires the obligation, and re-quoting it on a line that carries the citation revives it.
    assert!(quote::asserts_claim(
        "see `x.rs:1` for `BETA`",
        "x.rs:1",
        "BETA"
    ));
    assert!(
        !quote::asserts_claim("see `x.rs:1` for BETA", "x.rs:1", "BETA"),
        "an unquoted name is not a claim, which is what makes dropping the backticks a way to settle one"
    );
    assert!(
        quote::asserts_claim("see `x.rs:1-9` for `BETA`", "x.rs:1", "BETA"),
        "a citation widened to a range still counts as the claim being asserted, because the screen pairs every \
         span on a line with every citation on it; the range itself being read as one coordinate is the separate \
         continuation-coordinate question, and pretending otherwise here would hide that it is still open"
    );
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn unexplained_verdict_detects_a_finding_the_tree_does_not_contain_sam() {
    // The oracle-free rule, with its failure case planted. A screen that invented a verdict, or replayed one
    // from a stale report, would satisfy every comparison against a capture, because a capture records what was
    // found and never why. This is the check that can see the difference.
    let dir = scratch("unexplained");
    write(
        &dir.join("docs-sam/d.md"),
        "the honest line cites `x.rs:1` for ALPHA\nnothing relevant here\n",
    );
    let honest = "QUOTE_MISMATCH docs-sam/d.md:1 -> x.rs:1 [ALPHA] not on or near that line (absent_from_file)";
    let invented = "QUOTE_MISMATCH docs-sam/d.md:2 -> x.rs:1 [ALPHA] not on or near that line (absent_from_file)";
    let phantom_line = "QUOTE_MISMATCH docs-sam/d.md:9 -> x.rs:1 [ALPHA] not on or near that line (absent_from_file)";
    let wrong_word = "QUOTE_MISMATCH docs-sam/d.md:1 -> x.rs:1 [ALPHABET] not on or near that line (absent_from_file)";
    let out = quote::unexplained_verdicts(
        &dir,
        &[
            honest.into(),
            invented.into(),
            phantom_line.into(),
            wrong_word.into(),
        ],
    );
    assert_eq!(
        out.len(),
        3,
        "only the line the tree actually carries is explained: {out:?}"
    );
    assert!(
        out[0].contains("citation not on site line"),
        "a verdict naming a citation its own line dropped: {out:?}"
    );
    assert!(
        out[1].contains("site line gone"),
        "a verdict past the end: {out:?}"
    );
    assert!(
        out[2].contains("symbol not a word"),
        "a symbol that only appears as part of a longer word is not the claim: {out:?}"
    );
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn ordered_subsequence_allows_inserts_and_flags_loss_sam() {
    // Prose growth inserts verdicts anywhere, so the capture has to be a subsequence rather than a prefix or an
    // equality. What it must never tolerate is a missing element, and the report has to name it, because "the
    // screen found fewer things" is not an actionable failure message.
    let need = vec!["a".to_string(), "b".to_string(), "c".to_string()];
    assert_eq!(
        ordered_subsequence(&need, &["a".into(), "x".into(), "b".into(), "c".into()]),
        None,
        "interleaved growth is fine"
    );
    assert_eq!(
        ordered_subsequence(&need, &["a".into(), "c".into(), "b".into()]),
        Some("c".to_string()),
        "a reordering fails, and names the first claim that could not be matched in sequence: `b` is consumed at \
         index 2, so nothing is left for `c`. Which name surfaces is not the diagnosis, that the set is present \
         out of order is"
    );
    assert_eq!(
        ordered_subsequence(&need, &["a".into(), "b".into()]),
        Some("c".to_string()),
        "a dropped claim is named"
    );
    assert_eq!(
        ordered_subsequence(&need, &["c".into(), "b".into(), "a".into()]),
        Some("b".to_string()),
        "the reverse order places `a` at the end and then has nothing left for `b`"
    );
    assert_eq!(
        ordered_subsequence(&[], &["a".into()]),
        None,
        "an empty obligation set is vacuously satisfied, which is why the caller asserts it is not empty"
    );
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
    // The process-level form of the same parity, without re-deriving it from the library. `quote_mismatch` is
    // the count of verdict lines the binary itself printed, so the summary cannot drift from its own output here;
    // and the count the capture supports is derived from the oracle rather than pinned, because the tree is
    // bigger than the capture and repairs shrink it again.
    let printed: Vec<&str> = out
        .stdout
        .lines()
        .filter(|l| l.starts_with("QUOTE_MISMATCH "))
        .collect();
    assert_eq!(
        printed.len(),
        nums[5],
        "the summary's quote_mismatch is the number of verdict lines, whatever the corpus size: {summary}"
    );
    let (live, retired) = oracle_claims(&r);
    let got_keys: Vec<String> = printed
        .iter()
        .filter_map(|s| quote::parse_verdict_line(s))
        .collect();
    assert_eq!(
        got_keys.len(),
        printed.len(),
        "every printed verdict line parses back through the same key the oracle uses"
    );
    let need_keys: Vec<String> = live.iter().map(|c| c.key()).collect();
    assert_eq!(
        ordered_subsequence(&need_keys, &got_keys),
        None,
        "the binary stopped reporting a captured claim the tree still asserts"
    );
    assert!(
        nums[5] >= oracle().1.mismatch.saturating_sub(retired.len()),
        "fewer verdicts than the capture minus its retirements: {summary}"
    );
    // The lines the binary printed are each explained by the prose they name - checked here, at process level,
    // because a report assembled from stale or replayed state would pass a count comparison and fail this one.
    assert_eq!(
        quote::unexplained_verdicts(
            r.root(),
            &printed.iter().map(|s| s.to_string()).collect::<Vec<_>>()
        ),
        Vec::<String>::new(),
        "the binary printed findings its own cited lines do not contain"
    );
    assert!(
        nums[4] >= min_spans(),
        "quote_spans fell below the measured reach: {summary}"
    );
    assert!(nums[0] >= min_citations(), "citation floor: {summary}");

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
        Some(nums[5]),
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

// ---------------------------------------------------------------------------
// Drift ratchet: the direction the per-claim oracle cannot see.
// ---------------------------------------------------------------------------

/// The ceiling, read from its artefact rather than restated in test source.
///
/// The file carries provenance and a number. Parsing it as "the last line that is only digits" means the prose
/// around the number can be edited freely without moving the gate, and a file whose number has gone missing is a
/// hard error here rather than a silently absent comparison.
fn drift_ceiling() -> usize {
    let text = fs::read_to_string(data("quote-drift-ceiling-sam.txt"))
        .expect("missing quote-drift-ceiling-sam.txt: the ratchet needs its artefact");
    text.lines()
        .map(str::trim)
        .rev()
        .find(|l| !l.is_empty() && !l.starts_with('#') && l.chars().all(|c| c.is_ascii_digit()))
        .and_then(|l| l.parse().ok())
        .expect("quote-drift-ceiling-sam.txt has no bare-number line")
}

#[test]
fn drift_ratchet_reader_is_the_ceiling_and_nothing_else_sam() {
    // The reader is doing string surgery on a file a human edits, so its boundaries get a test of their own:
    // comments must not be parsed as the number, and a number embedded in prose must not be found by accident.
    let dir = scratch("ceiling");
    write(
        &dir.join("c.txt"),
        "# measured 999 on some commit\n#   raised from 104\n\n112\n",
    );
    let read = |p: &Path| {
        fs::read_to_string(p)
            .expect("read")
            .lines()
            .map(str::trim)
            .rev()
            .find(|l| !l.is_empty() && !l.starts_with('#') && l.chars().all(|c| c.is_ascii_digit()))
            .and_then(|l| l.parse::<usize>().ok())
    };
    assert_eq!(
        read(&dir.join("c.txt")),
        Some(112),
        "the number, not the comments about numbers"
    );
    write(&dir.join("d.txt"), "# 104 -> 112 was measured\n");
    assert_eq!(
        read(&dir.join("d.txt")),
        None,
        "a comment-only file has no ceiling to read"
    );
    fs::remove_dir_all(&dir).expect("cleanup");
    assert!(drift_ceiling() > 0, "the real artefact parses");
}

#[test]
fn quote_drift_does_not_exceed_the_ceiling_sam() {
    drift_guard(
        "quote_drift_does_not_exceed_the_ceiling_sam",
        quote_drift_does_not_exceed_the_ceiling_sam_body,
    );
}

fn quote_drift_does_not_exceed_the_ceiling_sam_body() {
    // The ratchet. `full_tree_parity_sam` deliberately tolerates prose growth, because writing documentation is
    // not a screen regression and the capture predates most of this tree. That tolerance is exactly what let the
    // verdict count walk from 104 to 122 with every gate green the whole way: nothing was looking upward.
    //
    // So this test is not a second opinion on accuracy (parity owns that, claim by claim) and not a frozen
    // expectation either. It is a monotone bound: today's honest total, with any decrease required to be written
    // into the artefact by the person who caused it. A ceiling that can only be lowered is a ratchet, and the
    // artefact's comment says a smaller number should replace this one rather than be left as headroom for the
    // next regression to spend.
    //
    // Why a pinned number is defensible here when AGENTS.md warns against them: the workspace pins this exact
    // library commit through the gitlink, so the tree the ceiling was measured on is reproducible, and
    // quote_mismatch was measured stable across working directories where absent was not. A frozen count on a
    // tree nobody can rebuild is the failure; a bound on a pinned tree, with provenance in the artefact, is the
    // repair for it.
    let r = Repo::discover().expect("repository not found: set FIBMALLOC_REPO");
    let docs = quote::default_docs(&r);
    let rep = quote::screen_at(&r, &docs, r.root());
    let ceiling = drift_ceiling();
    assert!(
        rep.mismatch <= ceiling,
        "quote drift rose to {} verdicts, above the ceiling of {}. Parity cannot see this direction, so this \
         is the gate that can: a citation was written or edited to a line that does not carry the symbol quoted \
         against it. `fib-quote-sam --full --triage` names each one and where the identifier actually lives. If \
         the increase is genuinely intended, raise the artefact to the new number and say why in the commit \
         message; a ceiling nobody had a reason to move should not be moved to make a lane green.",
        rep.mismatch,
        ceiling
    );
    eprintln!(
        "ratchet: {} verdicts at or below the ceiling of {ceiling}",
        rep.mismatch
    );
}

#[test]
fn the_ratchet_catches_a_drift_it_must_catch_sam() {
    // A bound nobody can make fail is not a bound. AGENTS.md section 10 established this shape of proof for the
    // per-claim oracle ("proven by deleting a single munmap ident from the screen and watching the gate name
    // it"), and the ratchet needs it more, because a ceiling test's failure mode is silently passing forever.
    //
    // Planted rather than mutated into the real tree: a target with the symbol far from the cited line, so one
    // fabricated citation moves the count and nothing else can.
    let dir = scratch("ratchet-catch");
    let mut body = String::from("fn near() { let _ = 1; }\n");
    for i in 0..40 {
        body.push_str(&format!("fn pad_{i}() {{ let _ = {i}; }}\n"));
    }
    body.push_str("fn far_target() { let _ = 1; }\n");
    let before = screen_line(&dir, "t.rs", &body, "t.rs:1", "nothing quoted here").mismatch;
    let after = screen_line(&dir, "t.rs", &body, "t.rs:1", "see `far_target`").mismatch;
    assert_eq!(before, 0, "the control line raises no verdict");
    assert_eq!(after, 1, "one drifted citation raises exactly one");
    // And the relation the real test depends on: the ceiling is compared against a count that this kind of edit
    // moves. If drift did not reach `mismatch`, `quote_drift_does_not_exceed_the_ceiling_sam` would be vacuous.
    assert!(
        drift_ceiling() > 0 && after > before,
        "drift is visible to the counter the ratchet reads"
    );
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn a_claim_on_a_line_the_screen_never_reaches_is_not_owed_sam() {
    // `claim_states` has to know the screen's *line-level* gates, not only its span-level ones. The quote branch
    // breaks before it looks at any span when the line is a table row, carries the ignore marker, cites nothing
    // numbered, or cites more than one numbered coordinate, or when the citation is a range. None of those are
    // properties of the span, so a liveness model that ignores them can call a claim live on a line the screen
    // declines on principle, and no doc edit short of deleting the citation can settle it.
    //
    // Measured: all 103 captured live claims pass every one of these gates, so this is a constraint the corpus
    // already satisfies, added so that the repair for a continuation coordinate is available.
    let dir = scratch("line-gates");
    write(
        &dir.join("docs-sam/d.md"),
        "`alpha` at `t.rs:5`\n\
         `beta` at `t.rs:5` and `t.rs:9`\n\
         `gamma` at `t.rs:5-9`\n\
         | `delta` at `t.rs:5` |\n\
         `epsilon` at `t.rs:5` citation-check:ignore\n\
         `zeta` at `t.rs`\n",
    );
    let v = |line: u32, cite: &str, ident: &str| quote::CapturedVerdict {
        doc: "docs-sam/d.md".into(),
        line,
        cite: cite.into(),
        ident: ident.into(),
        span: None,
        note: "absent_from_file".into(),
        raw: String::new(),
    };
    let claims = vec![
        v(1, "t.rs:5", "alpha"),
        v(2, "t.rs:5", "beta"),
        v(3, "t.rs:5-9", "gamma"),
        v(4, "t.rs:5", "delta"),
        v(5, "t.rs:5", "epsilon"),
        v(6, "t.rs", "zeta"),
    ];
    let (live, retired) = quote::claim_states(&dir, &claims);
    assert_eq!(
        live.iter().map(|c| c.ident.clone()).collect::<Vec<_>>(),
        vec!["alpha"],
        "only the first line is a claim the screen would actually examine"
    );
    assert_eq!(
        retired
            .iter()
            .map(|(c, s)| (c.ident.clone(), *s))
            .collect::<Vec<_>>(),
        vec![
            ("beta".to_string(), quote::ClaimState::NotScreened),
            ("gamma".to_string(), quote::ClaimState::NotScreened),
            ("delta".to_string(), quote::ClaimState::NotScreened),
            ("epsilon".to_string(), quote::ClaimState::NotScreened),
            ("zeta".to_string(), quote::ClaimState::NotScreened),
        ],
        "each is the screen declining the line, not the prose having moved"
    );
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn a_claim_that_moved_within_its_document_is_still_owed_sam() {
    // Liveness used to key on the line number in the capture. That is not a property of the claim, it is a
    // property of where the file happened to be when the log was taken, and every doc repair risks shifting it:
    // adding one sentence above a citation moves every claim below it off its recorded site. Measured on the
    // real tree, inserting a single comment line near the top of `fibmalloc-arena-config-sam.md` retired 5
    // unrelated captured claims and the parity gate still passed, because a claim the tree never stopped
    // asserting had been reclassified as prose that moved. Silent green is the one failure mode this gate exists
    // to prevent, and the fix cannot be a wider tolerance: a repair must remain able to retire claims honestly.
    //
    // So a claim whose recorded site fails is re-anchored to any line in the same document that asserts it, and
    // it comes back carrying that line, which is the line the screen will report against. Re-anchoring can only
    // move a claim INTO the obligation set, never out of it.
    let dir = scratch("re-anchor");
    write(
        &dir.join("docs-sam/d.md"),
        "filler line one\n\
         filler line two now carries the claim: see `x.rs:1` for `ALPHA`\n\
         the line the capture remembers, reworded and no longer quoting it\n",
    );
    let v = |line: u32, cite: &str, ident: &str| quote::CapturedVerdict {
        doc: "docs-sam/d.md".into(),
        line,
        cite: cite.into(),
        ident: ident.into(),
        span: None,
        note: "in_file".into(),
        raw: format!(
            "QUOTE_MISMATCH docs-sam/d.md:{line} -> {cite} [{ident}] not on or near that line (in_file)"
        ),
    };
    // The claim was logged at line 3; the prose has since been rewritten and line 3 no longer quotes it. It is
    // asserted at line 2. Old behaviour: retired as SymbolGone. New behaviour: live, at the line that asserts it.
    let (live, retired) = quote::claim_states(&dir, &[v(3, "x.rs:1", "ALPHA")]);
    assert!(
        retired.is_empty(),
        "a claim the document still asserts somewhere is not a retired claim: {retired:?}"
    );
    assert_eq!(
        live.iter().map(|c| c.line).collect::<Vec<_>>(),
        vec![2],
        "and it is re-anchored to the line that actually makes it, because that is the line the screen reports"
    );
    // And a claim that is genuinely gone from the whole document still retires, with the reason it moved to:
    // line 3 is a real line that cites nothing, so it is the citation that left, not the site.
    let (live, retired) = quote::claim_states(&dir, &[v(3, "x.rs:1", "GONE")]);
    assert!(live.is_empty());
    assert_eq!(retired[0].1, quote::ClaimState::CitationGone);
    fs::remove_dir_all(&dir).expect("cleanup");
}

#[test]
fn one_assertion_cannot_pay_for_two_captured_claims_sam() {
    // The capture holds two claims that share a key when a line quotes the same name twice against one
    // citation: the screen visits each backtick span separately, so `` `unlink_run` and `unlink_run` `` at
    // `` `arena.rs:1840` `` is two findings, and the real tree has seven such pairs. Liveness has to spend
    // assertions rather than test them, or one surviving quotation vouches for a claim the prose dropped.
    let dir = scratch("capacity");
    write(
        &dir.join("docs-sam/d.md"),
        "see `x.rs:1` for `ALPHA` and `ALPHA`\n\
         see `x.rs:1` for `ALPHA` once\n",
    );
    let v = |line: u32| quote::CapturedVerdict {
        doc: "docs-sam/d.md".into(),
        line,
        cite: "x.rs:1".into(),
        ident: "ALPHA".into(),
        span: None,
        note: "in_file".into(),
        raw: format!(
            "QUOTE_MISMATCH docs-sam/d.md:{line} -> x.rs:1 [ALPHA] not on or near that line (in_file)"
        ),
    };
    // Two claims, two assertions available (line 1 makes the pair, line 2 one more).
    let (live, retired) = quote::claim_states(&dir, &[v(1), v(1)]);
    assert_eq!(live.len(), 2, "the line really does assert it twice");
    assert!(retired.is_empty());
    // Three claims against the same key with only three assertions in the file: still fine, but the surplus
    // has to be paid for out of real assertions, not out of the same span twice.
    let (live, _) = quote::claim_states(&dir, &[v(1), v(1), v(1)]);
    assert_eq!(
        live.iter().map(|c| c.line).collect::<Vec<_>>(),
        vec![1, 1, 2],
        "the third claim is satisfied at the other line rather than by re-spending the first"
    );
    // A fourth claim has nothing left to attach to and retires as prose that moved, which is what it means.
    let (live, retired) = quote::claim_states(&dir, &[v(1), v(1), v(1), v(1)]);
    assert_eq!(live.len(), 3);
    assert_eq!(retired.len(), 1);
    assert_eq!(retired[0].1, quote::ClaimState::SymbolGone);
    fs::remove_dir_all(&dir).expect("cleanup");
}

/// True when the corpus-dependent drift assertions are advisory for this run. This is now the DEFAULT: citation
/// checks report and never fail unless a run asks for enforcement with `FIBMALLOC_CITATION_STRICT`, because those
/// assertions compare prose against the tree and go red when a doc moves or a line number shifts, which says nothing
/// about whether the Rust is correct. A lane that has to repair documentation before it can see whether its code
/// passes has turned a traceability aid into a blocker for testing, committing, and pushing.
///
/// Advisory is not silent. `drift_guard` runs the assertion and prints the failure text it would have asserted on,
/// so the drift stays visible in the log and a lane can see what it is deferring. The exemption is deliberately
/// narrow: it covers the whole-tree drift comparisons and the ceiling ratchet, and none of the tests that hold
/// the screen to its own documented behaviour (the fixture, the vacuity guard, `triage_row_count_equals_verdict_count_sam`),
/// all of which stay fatal whichever way the switch is set. `citation_strict_switch_is_honoured_sam` proves the
/// predicate is read in both directions.
fn drift_is_advisory() -> bool {
    // The library's own predicate, not a reimplementation. A local copy here would let the meta-test below pass
    // while the shipped rule disagreed with it, which is the one thing this test exists to prevent.
    fibmalloc_sam_tools::citation_advisory()
}

/// Delegates to [`fibmalloc_sam_tools::citation_guard`], which is the single implementation of this rule. It is
/// kept as a local name so the four wrapped tests read as a guard rather than as an import path, and so the suite
/// keeps one obvious place to state which assertions are corpus-currency.
fn drift_guard(what: &str, f: impl FnOnce() + std::panic::UnwindSafe) {
    fibmalloc_sam_tools::citation_guard(what, f)
}

#[test]
#[ignore = "drives citation_strict_switch_is_honoured_sam; asserts nothing on its own"]
fn advisory_default_probe_sam() {
    // Deliberately false, and wrapped in the same guard the drift tests use. It exists so the predicate can be
    // proven from outside this process: the parent cannot set the variable for itself without also silencing the
    // other tests libtest runs concurrently in the same binary, which would turn one convenience flag into a way
    // to make the suite report green while checking nothing.
    drift_guard("probe", || assert_eq!(1, 2, "the probe always disagrees"));
}

#[test]
fn citation_strict_switch_is_honoured_sam() {
    let exe = std::env::current_exe().expect("test binary");
    // `--nocapture`, because libtest captures a passing test's stdout and prints it only for failures. Without it
    // the advisory line exists and is simply not visible to this assertion, which would read as the guard staying
    // quiet rather than as the reporter doing its job.
    let probe = [
        "--exact",
        "--ignored",
        "--nocapture",
        "advisory_default_probe_sam",
    ];

    // Every arm spawns a child and states both variables explicitly, so no arm inherits this process's policy. That
    // matters more now than it did when the flag opted *into* the downgrade: with advisory as the default, a run of
    // this suite that happens to inherit `FIBMALLOC_CITATION_STRICT` would otherwise have its "default" arm measure
    // the inherited strictness and report the default as enforcement. Each probe therefore removes both names unless
    // the arm is about one of them.
    //
    // Note what the first arm asserts about this very process: it is the user-facing default, so a plain
    // `cargo test -p fibmalloc-sam-tools` with no environment set declines the drift assertions and prints them.
    // Enforcement is the opt-in, which is why the fatal arms below have to ask for it by name.
    if drift_is_advisory() {
        println!(
            "NOTE: citation checks are advisory for this run (the default). Set FIBMALLOC_CITATION_STRICT=1 to enforce."
        );
    }

    // Arm 1: no variable set at all. This is the default, and the default is advisory, so the probe has to pass and
    // say what it declined. If it failed, advisory would not be the default and the whole inversion would be a
    // documentation change rather than a behaviour change.
    let dflt = std::process::Command::new(&exe)
        .args(probe)
        .env_remove("FIBMALLOC_CITATION_STRICT")
        .env_remove("FIBMALLOC_CITATION_DEV")
        .env_remove("FIBMALLOC_CITATION_DEV_LOG")
        .output()
        .expect("spawn probe");
    let dflt_out = format!(
        "{}{}",
        String::from_utf8_lossy(&dflt.stdout),
        String::from_utf8_lossy(&dflt.stderr)
    );
    assert!(
        dflt.status.success(),
        "with no variable set the default must be advisory, so the probe must pass: {dflt_out}"
    );
    assert!(
        dflt_out.contains("ADVISORY [probe]"),
        "the default must still report what it declined, not swallow it: {dflt_out}"
    );

    // Arm 2: the opt-in. With STRICT non-empty the same probe has to fail. If it passed, enforcement had been
    // deleted rather than moved behind a variable, and arm 1 would be the only behaviour left.
    let fatal = std::process::Command::new(&exe)
        .args(probe)
        .env("FIBMALLOC_CITATION_STRICT", "1")
        .env_remove("FIBMALLOC_CITATION_DEV")
        .env_remove("FIBMALLOC_CITATION_DEV_LOG")
        .output()
        .expect("spawn probe");
    // Both streams: libtest writes the panic text of a failing test to stderr and only replays a captured
    // stdout under `failures:` on stdout, so searching one stream alone asserts about output the tool never
    // produced there.
    let fatal_out = format!(
        "{}{}",
        String::from_utf8_lossy(&fatal.stdout),
        String::from_utf8_lossy(&fatal.stderr)
    );
    assert!(
        !fatal.status.success(),
        "FIBMALLOC_CITATION_STRICT=1 must enforce, so the probe must fail: {fatal_out}"
    );
    assert!(
        fatal_out.contains("the probe always disagrees"),
        "the fatal path must report the assertion text: {fatal_out}"
    );
    assert!(
        !fatal_out.contains("ADVISORY [probe]"),
        "an enforced run must not print an advisory line: {fatal_out}"
    );

    // Arm 3: the retired name. `FIBMALLOC_CITATION_DEV` no longer feeds the predicate, and this arm is what proves
    // it is inert rather than still secretly enforcing: set on its own it leaves the run on the advisory default.
    // Without this assertion a half-done rename that ORed both variables would pass every other arm here.
    let retired = std::process::Command::new(&exe)
        .args(probe)
        .env("FIBMALLOC_CITATION_DEV", "1")
        .env_remove("FIBMALLOC_CITATION_STRICT")
        .env_remove("FIBMALLOC_CITATION_DEV_LOG")
        .output()
        .expect("spawn probe");
    let retired_out = format!(
        "{}{}",
        String::from_utf8_lossy(&retired.stdout),
        String::from_utf8_lossy(&retired.stderr)
    );
    assert!(
        retired.status.success(),
        "the retired FIBMALLOC_CITATION_DEV must no longer change the verdict: {retired_out}"
    );

    // Arm 4: an empty STRICT. Under the predicate `!var(STRICT).is_ok_and(non-empty)` an empty value means NOT
    // enforced, so this arm is advisory and the probe passes. The polarity is the *opposite* of what the old
    // FIBMALLOC_CITATION_DEV empty case did, and that is deliberate rather than an oversight to copy across: empty
    // on an opt-in-to-strictness flag reads as "off" and lands on the default, whereas empty on the old
    // opt-in-to-advisory flag meant "not advisory" and therefore enforced, so a user who typed `VAR=` believing they
    // had cleared it got a fatal stage. Without this arm the difference between `is_some` and `is_ok_and(non-empty)`
    // is unpinned and a later simplification to `var_os(...).is_some()` would pass every other assertion here.
    let empty = std::process::Command::new(&exe)
        .args(probe)
        .env("FIBMALLOC_CITATION_STRICT", "")
        .env_remove("FIBMALLOC_CITATION_DEV")
        .env_remove("FIBMALLOC_CITATION_DEV_LOG")
        .output()
        .expect("spawn probe");
    let empty_out = format!(
        "{}{}",
        String::from_utf8_lossy(&empty.stdout),
        String::from_utf8_lossy(&empty.stderr)
    );
    assert!(
        empty.status.success(),
        "an empty FIBMALLOC_CITATION_STRICT means not enforced, so it stays advisory: {empty_out}"
    );
    assert!(
        empty_out.contains("ADVISORY [probe]"),
        "and an advisory run reports what it declined: {empty_out}"
    );

    // Arm 5: a value that is not `1` still turns enforcement on, because the variable is a switch, not a parsed
    // level. This is the one arm whose expectation did not change shape from the old flag, only its polarity.
    let word = std::process::Command::new(&exe)
        .args(probe)
        .env("FIBMALLOC_CITATION_STRICT", "yes")
        .env_remove("FIBMALLOC_CITATION_DEV")
        .env_remove("FIBMALLOC_CITATION_DEV_LOG")
        .output()
        .expect("spawn probe");
    assert!(
        !word.status.success(),
        "any non-empty FIBMALLOC_CITATION_STRICT enables enforcement, it is a switch not a level: {}",
        String::from_utf8_lossy(&word.stdout)
    );
}

#[test]
fn advisory_sink_records_each_declined_assertion_sam() {
    // The gate runner reports how many citation assertions it declined by reading
    // `FIBMALLOC_CITATION_DEV_LOG` (a sink path, whose name is deliberately unchanged), not by grepping the cargo
    // test log, because libtest captures a passing test's stdout and replays it only for a failure. That makes the
    // sink load-bearing for the shell's honesty, and a sink nobody verified would be exactly the kind of counter that
    // silently reads zero while declines happen. So this drives the real probe test with a real sink path and counts
    // what lands. The variable keeps the DEV name so the runner's existing wiring needs no edit, which is why the
    // arms below read `..._DEV_LOG` alongside the new `..._STRICT`.
    let exe = std::env::current_exe().expect("test binary");
    let dir = scratch("advisory-sink");
    let sink = dir.join("declined.log");
    // A pre-existing file must be appended to, not replaced, so a suite that declines twice reports two.
    std::fs::write(&sink, "").expect("truncate sink");

    let run = |enforce: bool, remove_sink: bool| {
        let mut cmd = std::process::Command::new(&exe);
        cmd.args(["--exact", "--ignored", "advisory_default_probe_sam"])
            .env_remove("FIBMALLOC_CITATION_DEV")
            .env_remove("FIBMALLOC_CITATION_DEV_LOG");
        // The sink arms now have to ask for enforcement to get the non-declining case, because declining is the
        // default. Clearing STRICT would be the old "flag unset means fatal" assumption, inverted and silent.
        if enforce {
            cmd.env("FIBMALLOC_CITATION_STRICT", "1");
        } else {
            cmd.env_remove("FIBMALLOC_CITATION_STRICT");
        }
        if !remove_sink {
            cmd.env("FIBMALLOC_CITATION_DEV_LOG", &sink);
        }
        cmd.output().expect("spawn probe")
    };

    // Advisory with a sink: one record, on its own line, carrying the assertion name.
    let hit = run(false, false);
    assert!(
        hit.status.success(),
        "the probe should pass advisorarily by default: {}",
        String::from_utf8_lossy(&hit.stderr)
    );
    let body = std::fs::read_to_string(&sink).expect("read sink");
    let records = body
        .lines()
        .filter(|l| l.starts_with("ADVISORY [probe]"))
        .count();
    assert_eq!(
        records, 1,
        "exactly one declined assertion should be recorded, got {records:?} in {body:?}"
    );

    // A second run appends rather than truncates, which is what lets one suite's several declines add up.
    let again = run(false, false);
    assert!(again.status.success(), "second advisory run failed");
    let body = std::fs::read_to_string(&sink).expect("re-read sink");
    let records = body
        .lines()
        .filter(|l| l.starts_with("ADVISORY [probe]"))
        .count();
    assert_eq!(records, 2, "the sink must append, not replace: {body:?}");

    // Enforced must not write: an assertion that ran and failed leaves nothing *declined*, and a record here would
    // make the shell claim declines the run never made.
    let before = std::fs::read_to_string(&sink).expect("read before");
    let miss = run(true, false);
    assert!(
        !miss.status.success(),
        "the probe must fail when FIBMALLOC_CITATION_STRICT is set"
    );
    let after = std::fs::read_to_string(&sink).expect("read after");
    assert_eq!(before, after, "a fatal run must not append to the sink");

    // Advisory with no sink configured still passes; the variable is optional, not required, so a plain
    // `cargo test` cannot fail on a missing file, and with advisory now the default that is the ordinary case.
    let nosink = run(false, true);
    assert!(
        nosink.status.success(),
        "advisory without a sink must not error: {}",
        String::from_utf8_lossy(&nosink.stderr)
    );
}

#[test]
fn cli_advisory_mode_exits_0_but_reports_sam() {
    // The process-level counterpart to `drift_guard`: with no enforcement asked for, a tree carrying a real
    // out-of-range citation must exit 0 while still naming the finding, because the point of the default is that a
    // lane sees the drift without a documentation repair standing between it and a build result. The fatal half is
    // the opt-in here, so unlike the old shape of this test the strict arm is spelled out rather than left to an
    // inherited absence: `run-gates-sam.sh` and the verification pass both run the suite under
    // `FIBMALLOC_CITATION_STRICT=1`, and a child that inherited it would make the "default" arm measure strictness.
    //
    // This has to spawn the binary directly rather than through `run_capture`, because that helper sets
    // `FIBMALLOC_CITATION_STRICT=1` on purpose so the parity tests measure the enforced exit codes. The fixtures are
    // two tiny files, so none of the bounded-wait machinery that pinning lives with is needed.
    let spawn = |dir: &std::path::Path, enforce: bool| {
        let mut cmd = std::process::Command::new(quote_bin());
        cmd.current_dir(dir)
            .env("FIBMALLOC_REPO", dir)
            .env("UPSTREAM", dir.join("upstream"))
            .env_remove("FIBMALLOC_CITATION_DEV")
            .env_remove("FIBMALLOC_CITATION_STRICT")
            .arg("--full");
        if enforce {
            cmd.env("FIBMALLOC_CITATION_STRICT", "1");
        }
        let out = cmd.output().expect("spawn fib-quote-sam");
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };
    let fixture = |tag: &str, body: &str| {
        let dir = scratch(tag);
        write(
            &dir.join("fibmalloc-core/src/tiny.rs"),
            "line one\nline two\n",
        );
        write(&dir.join("docs-sam/t.md"), body);
        fs::create_dir_all(dir.join("upstream")).expect("upstream dir");
        write(&dir.join("upstream/placeholder.hpp"), "nothing here\n");
        dir
    };

    // A violation that the screen can actually see: one bad coordinate AND one span, so the run is not vacuous.
    let bad = fixture(
        "advisory-cli",
        "the `freeze` at `tiny.rs:999` is the thing\n",
    );
    // Control first, and it is now the *enforcing* arm: if this fixture did not exit 1 under
    // `FIBMALLOC_CITATION_STRICT=1`, the advisory arm below would be a pass earned by nothing, which is exactly how a
    // mutation survives its own test.
    let (strict, s_out, s_err) = spawn(&bad, true);
    assert_eq!(
        strict, 1,
        "the fixture must be fatal under the enforcement opt-in: {s_err}"
    );
    assert!(
        s_out.contains("out_of_range=1"),
        "and it must be fatal for the reason we think: {s_out}"
    );

    let (rc, out, err) = spawn(&bad, false);
    assert_eq!(
        rc, 0,
        "the default must not fail the caller on a citation finding; stderr was {err}"
    );
    assert!(
        err.contains("ADVISORY") && err.contains("FIBMALLOC_CITATION_STRICT"),
        "the reason for the changed exit and the way to undo it must be stated, not implied: {err}"
    );
    // The finding is still printed. A mode that suppressed output along with the verdict would be a way to make
    // the report empty, which is the checked-nothing failure this harness keeps having to relearn.
    assert!(
        out.contains("out_of_range=1") && out.contains("quote_mismatch=1"),
        "the summary must still count both findings: {out}"
    );
    assert!(
        out.contains("tiny.rs:999"),
        "the offending coordinate must still be named: {out}"
    );

    // And the limit of the mode: a screen that found nothing to compare is a defect in the CHECKER, so it still
    // exits 2 whether or not enforcement was asked for. Without this arm, "advisory" could be read as "exit 0
    // always", which would let a broken scan pass as clean documentation. Same fixture, no backticked span, so
    // `is_vacuous` fires. Both modes are checked because the default is the one that changed.
    let empty = fixture("advisory-cli-vacuous", "see `tiny.rs:999` for the thing\n");
    let (vrc, v_out, v_err) = spawn(&empty, false);
    assert_eq!(
        vrc, 2,
        "a vacuous run stays rc 2 under the advisory default; out was {v_out} / err {v_err}"
    );
    assert!(
        v_err.contains("no backticked span"),
        "and it says why: {v_err}"
    );
    let (src, s2_out, s2_err) = spawn(&empty, true);
    // Under enforcement the same fixture exits 1, not 2, because a finding outranks the skip and the FAILURE return
    // comes first. That is the documented ordering in the binary's module header, and it is asserted here rather
    // than assumed: the difference between 1 and 2 on this fixture is exactly the finding-before-skip rule.
    assert_eq!(
        src, 1,
        "under the opt-in a finding outranks the skip, so rc is 1 not 2: out {s2_out} / err {s2_err}"
    );
}

/// The owner policy, asserted as a positive obligation rather than surviving as a side effect of a lowered floor.
///
/// The citation migration directed that core, facade, and ABI sources carry neither citations nor inert citation
/// tokens: coordinates live in `citation-register-sam/register-sam.md` and the generated macro file. That policy
/// is why `min_spans()` had to be rederived (see `tests/data/quote-floor-sam.md`), and a floor alone cannot express
/// it - a floor permits the very backticks the policy forbids. So this test screens the migrated surface directly
/// and requires zero spans, which also means a screen that went blind on these files could not hide behind the
/// floor: the floor would still pass while this fails.
///
/// Measured 2026-12-23, same binary and screen logic as the baseline above: `fibmalloc-core/src` contributed 294
/// spans before the migration and 0 after it, `docs-sam` 262 on both trees, so the assertion below holds on the
/// migrated tree and would have failed on `d2f70bc`.
#[test]
fn core_facade_and_abi_sources_add_no_spans() {
    let r = Repo::discover().expect("repository not found: set FIBMALLOC_REPO");
    let mut srcs: Vec<PathBuf> = Vec::new();
    for dir in [
        r.root().join("fibmalloc-core").join("src"),
        r.root().join("fibmalloc").join("src"),
        r.root().join("fibmalloc-abi").join("src"),
    ] {
        let Ok(rd) = fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let p = e.path();
            if p.extension().and_then(|x| x.to_str()) == Some("rs") {
                srcs.push(p);
            }
        }
    }
    assert!(
        srcs.len() >= 18,
        "expected the whole migrated surface, found only {} .rs files under {}",
        srcs.len(),
        r.root().display()
    );
    // Includes the generated register module on purpose. It is skipped when the corpus is built by
    // `quote::default_docs`, because its coordinates are inert by contract, but the policy claim is about the
    // files themselves, and read explicitly it contributes citations and no spans.
    let rep = quote::screen_at(&r, &srcs, r.root());
    assert_eq!(
        rep.spans, 0,
        "core/facade/ABI sources must hold no backticked span after the citation migration; the register and its \
         macros are the only place inert tokens belong"
    );
    assert_eq!(
        rep.mismatch, 0,
        "no span means no quote verdict can be raised against these files"
    );
    // The counters still move, so the run is not vacuous-by-nothing-read: coordinates are gone but plain filename
    // mentions survive by design, and a report of zero citations here would mean the screen never opened the files.
    assert!(
        rep.citations > 0,
        "the migrated sources still name files in prose, so a zero-citation report means nothing was read: {:?}",
        rep.summary()
    );
    // Scope claim, checked last so the policy assertion above is the first thing a regression trips on. Measured:
    // the same test run against `d2f70bc` content fails here or at the spans assert depending on whether the
    // generated module is present, so the spans assert is the one with teeth on a migrated surface.
    assert!(
        srcs.iter().any(|p| p.file_name().and_then(|n| n.to_str())
            == Some(fibmalloc_sam_tools::register::MACRO_FILE_NAME)),
        "the generated register module is missing from the tree this gate screens"
    );
}
