//! The quote screen, ported from `scripts/check-citations-sam.sh`.
//!
//! # What this screen is
//!
//! The citation audit proves a cited line *number* is in range. It cannot prove the line still says what the
//! prose quotes, and that gap was paid for: a commit kept every citation in range while deleting the assertion
//! those citations quoted, and the pipeline stayed green. The quote screen is the content check that closes it.
//! For the one case where a backticked span and a single-line citation clearly belong together, it requires the
//! span's identifier to appear on the cited line, or within twelve lines of it, or the run reports
//! `QUOTE_MISMATCH`.
//!
//! # Why it is deliberately narrow
//!
//! A backtick beside a citation is a claim to be quoting code; a backtick beside a *range*, or beside two or
//! more numbered citations, is not, because then it is guesswork which coordinate the identifier came from. So
//! the screen runs only when the line holds exactly one numbered citation and that citation names one line. The
//! original comments in the retired `check-citations-sam.sh` state the measurements behind each
//! restriction, and those measurements are reproduced here rather than tidied away:
//!
//! * Table rows are skipped, because a cell's identifier is not a quotation of the row's single coordinate. The
//!   shell trims leading whitespace rather than matching an indentation wildcard, so that a prose line which
//!   merely contains a pipe is not also skipped. [`screen_applies`] keeps that distinction.
//! * C++ targets tokenise the span; Rust targets do not. Widening tokenisation to Rust took the tree from 128
//!   spans / 24 mismatches to 324 / 82, and almost all of it was junk: `runs.rs` yielded the token `runs`,
//!   `config::PAGE_SIZE` yielded `config`, `CLASS_SMALL/MEDIUM/LARGE` yielded `MEDIUM`. [`cxx_tokens`] and
//!   [`plain_identifier`] are the two rules.
//! * One report per span: the first accepted token that cannot be found is reported and the span is done. But a
//!   token that *is* found lets the walk continue, so a span can raise several symbol claims before one fails.
//!
//! # Parity, and the places this differs from the shell
//!
//! The shell extracts citations with `grep -oE`, which is POSIX leftmost-longest. A greedy-backtracking parser
//! is leftmost-*first*, and the two differ whenever a shorter spelling is reachable from the same start:
//! `foo.cxx` matches `foo.cc` if `cc` is tried before `cxx`, and `a.txt.bak` matches `a.txt`. [`cites`]
//! enumerates every parse and keeps the longest, so it agrees with `grep -oE` by construction rather than by
//! luck; the divergence is pinned by test.
//!
//! Two differences from the shell are deliberate, each pinned in `tests/quote_gate_sam.rs`:
//!
//! * The shell reads lines with `while IFS= read -r`, which keeps a carriage return as content; the port splits
//!   on `\n` the same way, so CRLF documents agree rather than needing a translation.
//! * The shell's candidate search for a bare name has no depth bound on the upstream subdirectories and a
//!   `-maxdepth 2` bound on ours; [`ShellCandidates`] reproduces those bounds literally rather than sharing
//!   `citation::Repo::candidates`, whose search is deliberately broader (it indexes the whole upstream tree and
//!   the tooling crate). Two tools that disagree about what a citation could mean would produce two sets of
//!   verdicts from one tree, so the screen's resolution is stated here and compared against the script's.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, OnceLock};

use crate::citation::Repo;
use crate::runner::newline_count;
use icu_collator::options::AlternateHandling;
use icu_collator::{Collator, CollatorBorrowed, CollatorPreferences};
use icu_locale::Locale;

/// How far from the cited line an identifier may sit and still count. Citing a member line while naming the
/// enclosing struct is normal prose; the shell's window is twelve lines each way (`:373-374`).
pub const QUOTE_WINDOW: i64 = 12;

/// The screen's contract, stated once so the module header, `--rule`, and any document can quote the same text
/// instead of each paraphrasing it and drifting.
///
/// This exists because the rule was previously only inferable from `screen_applies`, `numbered_count`,
/// `spec_is_range`, `plain_identifier`, and `contains_near` read together. A triage run that has to reconstruct
/// the conjunction from five functions cannot tell, from a report line reading `not on or near that line
/// (in_file)`, that the fix is to move the coordinate twelve lines rather than to change the prose. The wording
/// here is the wording the tool prints, so the tool and its documentation cannot disagree.
pub const RULE: &str = concat!(
    "The quote screen turns one backtick span into a symbol claim only when ALL of these hold:\n",
    "  1. the line holds exactly one numbered citation: a second `file:NN`, any unnumbered `file.rs`\n",
    "     mention, or a range `:a-b` / list `:a,b` disables the check for the whole line;\n",
    "  2. the line is not a table row (leading `|`) and carries no `citation-check:ignore`;\n",
    "  3. against a Rust target the whole span is one bare identifier of 4+ characters not starting with\n",
    "     a digit, so `foo`, `__x_bar`, `arena.rs:6109`, `a.b`, and `249d239` raise no claim while\n",
    "     `window_of` does; against a C++ target any 4+ character identifier counts if it starts `__`,\n",
    "     or is ALL_CAPS_WITH_UNDERSCORE standing in parenthesised position;\n",
    "  4. the identifier must then occur as a whole word (GNU `grep -Fqw`) on the cited line or\n",
    "     within +-12 lines of it.\n",
    "\n",
    "So a bare `release`, `push`, or `allocate` in backticks beside a single-line citation is a claim\n",
    "that the word appears at that coordinate, not that the prose names the function somewhere in the\n",
    "file. Three ways to satisfy it, in the order they should be preferred:\n",
    "  * cite a coordinate where the identifier really is, or move the existing citation toward it\n",
    "    by up to twelve lines;\n",
    "  * name it in a range (`file:100-102`), or add a second numbered citation to the line, which\n",
    "    makes the screen decline;\n",
    "  * drop the backticks, because prose about a concept is not a quotation of code.\n",
    "\n",
    "`in_file` means the identifier is elsewhere in that file, so the coordinate is probably wrong.\n",
    "`absent_from_file` means it is nowhere in that file, so the claim is wrong.\n",
);

/// The extensions `cite_re` accepts at the end of a filename. Order is irrelevant here because [`cites`] keeps
/// the longest parse rather than the first one tried, which is exactly where a shell-side alternation would
/// have to be ordered carefully.
const EXTENSIONS: &[&str] = &[
    "hpp", "h", "cpp", "cc", "cxx", "rs", "py", "toml", "txt", "sh", "md",
];

/// The extensions whose target gets the wider tokenising rule (the shell's `is_cxx`, `:227`).
const CXX_EXTENSIONS: &[&str] = &["hpp", "h", "cpp", "cc", "cxx"];

/// Separators that continue one citation's coordinate spec, so `:12-20` is a single citation naming several
/// lines. The en dash is included because the docs were written with typographic ranges.
const SEPARATORS: &[char] = &['+', '-', ',', '–'];

fn is_name_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || matches!(c, b'_' | b'.' | b'-')
}

fn is_name_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_' || c == '.' || c == '-'
}

fn is_ident_char(c: char) -> bool {
    c.is_ascii_alphanumeric() || c == '_'
}

fn is_word_byte(c: u8) -> bool {
    c.is_ascii_alphanumeric() || c == b'_'
}

fn ascii_upper_or_digit(c: u8) -> bool {
    c.is_ascii_uppercase() || c.is_ascii_digit()
}

/// Length of the leading run of ASCII digits, in bytes (which for digits is also the character count).
fn digit_run(i: &str) -> usize {
    i.as_bytes()
        .iter()
        .take_while(|c| c.is_ascii_digit())
        .count()
}

/// Length of the leading run of name characters.
fn name_run_len(i: &str) -> usize {
    i.char_indices()
        .find(|(_, c)| !is_name_char(*c))
        .map_or(i.len(), |(n, _)| n)
}

/// The byte length of the longest extension spelled at the start of `i`, or `None` if there is none. Trying
/// every extension and keeping the longest is what makes this POSIX: a shell alternation would silently prefer
/// `cc` over `cxx` for the same input.
fn extension_len(i: &str) -> Option<usize> {
    EXTENSIONS
        .iter()
        .filter_map(|e| i.starts_with(e).then_some(e.len()))
        .max()
}

/// The byte length of `(:NNN(sep NNN)*)` at the start of `i`, which may be zero when no coordinate follows.
/// Greedy over separators, which is what POSIX longest means for a `*` repetition.
fn coord_len(i: &str) -> usize {
    let Some(after_colon) = i.strip_prefix(':') else {
        return 0;
    };
    let n = digit_run(after_colon);
    if n == 0 {
        return 0;
    }
    let mut consumed = 1 + n;
    let mut s = &after_colon[n..];
    loop {
        let mut advanced = 0usize;
        for sep in SEPARATORS {
            let mut chars = s.chars();
            if chars.next() == Some(*sep) {
                let head = sep.len_utf8();
                let tail = &s[head..];
                let n = digit_run(tail);
                if n > 0 {
                    advanced = head + n;
                    break;
                }
            }
        }
        if advanced == 0 {
            return consumed;
        }
        consumed += advanced;
        s = &s[advanced..];
    }
}

/// The byte length of the longest citation starting exactly at byte `start`.
///
/// `[A-Za-z0-9_.-]+(/[A-Za-z0-9_.-]+)*` is a chain of name runs joined by slashes, and the `\.(EXT)` must be
/// carried by the run the chain ends in. Collecting the chain and then trying its runs deepest-first, and the
/// dots inside a run rightmost-first, enumerates every parse in descending length order, so the first hit is
/// the longest. That is how this matches a POSIX matcher without backtracking rules.
fn longest_cite_at(line: &str, start: usize) -> Option<usize> {
    let mut runs: Vec<(usize, usize)> = Vec::new();
    let mut pos = start;
    loop {
        let len = name_run_len(&line[pos..]);
        if len == 0 {
            break;
        }
        let end = pos + len;
        runs.push((pos, end));
        if line.as_bytes().get(end) == Some(&b'/') {
            pos = end + 1;
            continue;
        }
        break;
    }
    for (rs, re) in runs.iter().rev() {
        let seg = &line[*rs..*re];
        // Rightmost dot first, so the longest extension position wins.
        let mut dots: Vec<usize> = seg.match_indices('.').map(|(o, _)| o).collect();
        dots.sort_unstable_by(|a, b| b.cmp(a));
        for d in dots {
            // The extension's dot must be preceded by at least one name character *within its own run*, because
            // the leading `[A-Za-z0-9_.-]+` is what supplies it. A dot at position 0 of a run belongs to the
            // separator, not the name: `target/.harness-baseline-sam/` is a directory spelling and the shell
            // matches nothing in it, whereas testing only the first run would let `/.h:1` through as `.h`.
            if d == 0 {
                continue;
            }
            let Some(ext) = extension_len(&seg[d + 1..]) else {
                continue;
            };
            let abs = *rs + d + 1 + ext;
            return Some(abs + coord_len(&line[abs..]) - start);
        }
    }
    None
}

/// Every distinct citation spelling on one line, sorted, deduplicated: the shell's
/// `grep -oE "$cite_re" | sort -u` (`:243`).
///
/// Leftmost-longest, and scanning resumes after each match, so `a.rs:1.rs:2` yields `a.rs:1` and nothing else (citation-check:ignore).
pub fn cites(line: &str) -> Vec<String> {
    sort_unique(&cited_raw(line), ambient_collation())
}

/// The citations on a line in leftmost-longest discovery order, without the shell's sort. Kept separate from
/// [`cites`] so the extraction grammar can be tested on its own, since a sort that silently reordered would
/// otherwise hide a parser that missed a match.
pub fn cited_raw(line: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let b = line.as_bytes();
    let mut i = 0usize;
    while i < b.len() {
        if !is_name_byte(b[i]) {
            i += 1;
            continue;
        }
        let Some(len) = longest_cite_at(line, i) else {
            i += 1;
            continue;
        };
        let m = &line[i..i + len];
        if !out.iter().any(|c| c == m) {
            out.push(m.to_string());
        }
        i += len;
    }
    out
}

/// How many of these citations name a line number, i.e. the shell's `nnum` (`:250-251`). The screen requires
/// exactly one, and it is counted over numbered citations only: a line with one `arena.hpp:236` and one
/// unnumbered `README.md` still qualifies.
pub fn numbered_count(found: &[String]) -> usize {
    found
        .iter()
        .filter(|c| {
            let spec = &c[c.find(':').map(|i| i + 1).unwrap_or(c.len())..];
            spec.chars().next().is_some_and(|d| d.is_ascii_digit())
        })
        .count()
}

/// The path portion of a citation: the shell's `${cite%%:*}` (`:257`).
pub fn cited_file(cite: &str) -> &str {
    match cite.find(':') {
        Some(i) => &cite[..i],
        None => cite,
    }
}

/// The coordinate spec, or `None` when the citation spells no line number (the shell's
/// `[ "$spec" = "$cite" ] && spec=` then `[ -n "$spec" ] || continue`, `:258-259` and `:286`).
pub fn cited_spec(cite: &str) -> Option<&str> {
    let spec = &cite[cite.find(':')? + 1..];
    (!spec.is_empty()).then_some(spec)
}

/// True when the spec names more than one line, which disqualifies the citation: the shell skips the screen on
/// any `*[-,+–]*` match (`:309-310`). A comma is in that set as a literal, so a trailing `,` also counts.
pub fn spec_is_range(spec: &str) -> bool {
    spec.chars().any(|c| SEPARATORS.contains(&c))
}

/// The first number in a spec: the shell's `grep -oE '[0-9]+' | head -1` (`:312`).
pub fn first_line(spec: &str) -> Option<u32> {
    let digits: String = spec
        .chars()
        .skip_while(|c| !c.is_ascii_digit())
        .take_while(|c| c.is_ascii_digit())
        .collect();
    digits.parse().ok()
}

/// True when a line is a table row. The shell tests the leading-whitespace-trimmed line for a leading pipe
/// (`:241-242`), so an indented row is still a row while a prose line that merely contains a pipe is not.
pub fn is_table_row(line: &str) -> bool {
    line.trim_start().starts_with('|')
}

/// Whether the quote screen may consider this line at all: it must hold a claim span and must not be a table
/// row. A claim span is either a backtick span or a `fibquote:` tag line, so a tag line qualifies on its own even
/// though the marker text carries no backtick (the citation on it normally does, but the marker does not).
pub fn screen_applies(line: &str) -> bool {
    !is_table_row(line) && (line.contains('`') || has_tag(line, TAG_PREFIX))
}

/// The backticked spans of a line, in order.
///
/// Transcribed from the shell's parameter expansion (`:314-319`), whose two asymmetries are the reason this is
/// a loop rather than a split: `${inner%%BT*}` leaves the *entire remainder* as the span when no closing
/// backtick exists, so a final unterminated span is still examined; and an empty span is dropped by
/// `[ -n "$span" ] || continue`, so a doubled backtick yields nothing rather than a zero-length claim.
pub fn backtick_spans(line: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = line;
    // `inner=${rest#*"$BT"}`: drop through the first backtick. No backtick ends the walk.
    while let Some(first) = rest.find('`') {
        let inner = &rest[first + 1..];
        let (span, next) = match inner.find('`') {
            // `span=${inner%%BT*}`, `rest=${inner#*"$BT"}`.
            Some(i) => (&inner[..i], &inner[i + 1..]),
            // `${inner%%BT*}` matches nothing without a closing backtick, so the span is all of `inner`, and
            // `${inner#*"$BT"}` likewise leaves `rest` untouched, which ends the walk on the next pass.
            None => (inner, inner),
        };
        if !span.is_empty() {
            out.push(span);
        }
        rest = next;
    }
    out
}

/// The marker that opens a tag span. Chosen to be unreadable as a citation: it has letters before a colon and no
/// digit after one, so [`cites`] cannot mistake it for a coordinate, and it is not a shell word anyone would type
/// in prose by accident.
pub const TAG_PREFIX: &str = "fibquote:";

/// True when `line` begins with the marker, allowing leading whitespace and a comment leader.
fn has_tag(line: &str, prefix: &str) -> bool {
    tag_offset(line, prefix).is_some()
}

/// Byte offset just past the marker, if this line is a tag line.
///
/// A comment leader (`///`, `//!`, `//`, `/*`, `*`, `>`, `#`) is skipped in whole units so the tag reads naturally
/// inside a source comment as well as a Markdown paragraph. The leader is only ever stripped from the front, so a
/// line that merely mentions the word mid-sentence is not a tag line.
fn tag_offset(line: &str, prefix: &str) -> Option<usize> {
    let mut s = line.trim_start();
    for leader in ["///", "//!", "//", "/*", "*", ">", "#"] {
        if let Some(t) = s.strip_prefix(leader) {
            s = t.trim_start();
            break;
        }
    }
    s.strip_prefix(prefix)
        .map(|_| line.len() - s.len() + prefix.len())
}

/// Whether this line is a `fibquote:` tag line.
pub fn is_tag_line(line: &str) -> bool {
    has_tag(line, TAG_PREFIX)
}

/// One claim read off a line, with the text the screen judges and the coordinate it was written against.
///
/// Two fields carry the design:
///
/// - `content` says how the extent was chosen. A backtick span is false: the bytes between two marks are the claim,
///   and the shell's fallback makes an unterminated final mark capture the rest of the line. A tag span is true:
///   the extent is the token's own length, chosen by what is claimed rather than by delimiter positions.
/// - `cite` is the coordinate the author bound the claim to. A tag names one, so the screen does not have to guess
///   which citation a quotation belongs to, which is the ambiguity the single-coordinate gate exists to avoid. A
///   backtick span leaves it `None` and keeps the existing pairing rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TaggedSpan<'a> {
    /// The text to compare against the cited line.
    pub text: &'a str,
    /// True when this span came from a `fibquote:` tag rather than from backtick pairing.
    pub content: bool,
    /// The coordinate this claim binds to, when the author wrote one.
    pub cite: Option<&'a str>,
}

/// The `fibquote:` tag claim on a line: one value, plus the coordinate it names if the line carries one.
///
/// One tag line carries one value, taken as content rather than as a gap between delimiters: the first
/// whitespace-delimited token after the marker, with non-name punctuation trimmed from its edges. That is why a tag
/// needs no closing mark, and why backticks remain optional rather than load-bearing (`fibquote: `evict`` and
/// `fibquote: evict` claim the same thing).
///
/// The coordinate is whatever citation appears after the value, read by the same [`cites`] scanner, so
/// `fibquote: prepare_window arena.rs:1213` states both halves of the claim on one line and the screen never has to
/// pair spans against citations by counting occurrences. A tag with no coordinate falls back to the line's existing
/// single-coordinate rule, so writing a tag is never a way to escape that gate.
pub fn tagged_claim(line: &str) -> Option<(&str, Option<&str>)> {
    let after = tag_offset(line, TAG_PREFIX)?;
    let body = &line[after..];
    let rest = body.trim_start();
    let rest_at = after + (body.len() - rest.len());
    let end = rest.find(char::is_whitespace).unwrap_or(rest.len());
    let tok = rest[..end].trim_matches(|c: char| !c.is_alphanumeric() && c != '_');
    if tok.is_empty() {
        return None;
    }
    // Ask the citation scanner about what follows the value, using the same [`cites`] call the line-level scan
    // makes, so a coordinate a tag names is one the screen already knows how to read. Positions are carried
    // through as byte offsets into `line` rather than re-derived, because the borrowed cite has to point at the
    // document text and not at the temporary slice it was found in.
    let tail_at = rest_at + end;
    let cite = cites(&line[tail_at..]).into_iter().next().and_then(|c| {
        let at = line[tail_at..].find(&c)?;
        Some(&line[tail_at + at..tail_at + at + c.len()])
    });
    Some((tok, cite))
}

/// The tag value on a line, ignoring its coordinate. Present for callers that only want the claimed text.
pub fn tagged_spans(line: &str) -> Vec<&str> {
    tagged_claim(line).map(|(t, _)| vec![t]).unwrap_or_default()
}

/// Every claim a line makes: backtick spans first, then the tag span, each in the order they appear.
///
/// A tag span suppresses a backtick span of the same text on the same line, because a tag line may still quote its
/// value for readability and counting both would make one assertion produce two verdicts.
///
/// This is one entry point for the screen and for the parity liveness model on purpose. The two must agree span for
/// span, because if the screen read tag spans while liveness still read only backticks, a tag-only assertion would
/// come back as a lost finding. [`backtick_spans`] stays separate rather than folded in, since it models the
/// shell's delimiter pairing exactly and its unterminated-span behaviour is tested in its own right.
pub fn claim_spans(line: &str) -> Vec<TaggedSpan<'_>> {
    let tag = tagged_claim(line);
    let mut out: Vec<TaggedSpan<'_>> = backtick_spans(line)
        .into_iter()
        .filter(|text| tag.map(|(t, _)| t) != Some(*text))
        .map(|text| TaggedSpan {
            text,
            content: false,
            cite: None,
        })
        .collect();
    if let Some((text, cite)) = tag {
        out.push(TaggedSpan {
            text,
            content: true,
            cite,
        });
    }
    out
}

/// One line of a document, read and parsed once and then consulted many times.
///
/// This exists because the same corpus was being re-derived on every question about it. The screen walked each
/// line and called [`cites`] plus [`screen_applies`]; the parity model then walked *every* line of the document
/// again for each distinct (cite, ident) claim key, and each of those walks called [`cites`] and [`claim_spans`]
/// over text that had already been parsed moments earlier. Holding the per-line results means one read per
/// document per revision instead of one per claim.
#[derive(Clone, Debug)]
pub struct ParsedLine {
    /// The line text, without its newline.
    pub text: String,
    /// Citation spellings found on it, in the order the scanner finds them.
    pub cites: Vec<String>,
    /// How many of those carry a line coordinate.
    pub numbered: usize,
    /// Claims the line makes, from both span sources.
    pub spans: Vec<TaggedSpanOwned>,
    /// True for a `citation-check:ignore` line, which the screen skips entirely.
    pub exempt: bool,
    /// The line-level half of [`screen_applies`]: not a table row, and carries a span.
    pub applies: bool,
}

/// [`TaggedSpan`] with owned text, so a parsed line can outlive the buffer it came from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TaggedSpanOwned {
    pub text: String,
    pub content: bool,
    pub cite: Option<String>,
}

/// What identifies a revision of a file without reading it.
///
/// Size plus modification time, and on unix the inode as well. The inode matters for correctness of reuse rather
/// than as trivia: the gate's own tests create a scratch path, delete it, and create it again, and a fresh file
/// at a recycled path can easily have the same byte length as the one that was removed. Same length and same
/// nanosecond mtime would be needed to fool this, and an in-place rewrite changes the mtime while a recreated file
/// changes the inode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Stamp {
    len: u64,
    mtime: std::time::SystemTime,
    ino: u64,
}

impl Stamp {
    fn of(path: &Path) -> Option<Stamp> {
        let md = std::fs::metadata(path).ok()?;
        #[cfg(unix)]
        let ino = {
            use std::os::unix::fs::MetadataExt;
            md.ino()
        };
        #[cfg(not(unix))]
        let ino = 0u64;
        Some(Stamp {
            len: md.len(),
            mtime: md.modified().ok()?,
            ino,
        })
    }
}

/// A document held in its parsed form, valid for one revision of the file.
#[derive(Clone, Debug)]
pub struct DocParse {
    stamp: Stamp,
    lines: Vec<ParsedLine>,
}

/// Parses every line of a document. Kept private so the only way in is through the cache below, which is what
/// makes "read it once" a property of the code rather than of the caller's discipline.
///
/// Lines are numbered by [`numbered_lines`], which splits on `\n` and keeps a preceding `\r`. The parity model read
/// documents through `citation::read_lines`, which strips a trailing `\r`, so the two agree byte-for-byte only
/// while the corpus is LF. `crlf_free_corpus_sam` asserts exactly that over the screen's own `default_docs` list,
/// which is the scope that matters here: it is the set of files whose lines become claims. A CRLF document joining
/// that scope fails that test rather than surfacing as a claim that silently stops matching.
fn parse_lines(text: &str) -> Vec<ParsedLine> {
    numbered_lines(text)
        .into_iter()
        .map(|(_, line)| ParsedLine::scan(line))
        .collect()
}

/// The parsed-corpus cache, keyed by canonical path.
///
/// Shared process-wide because the gate suite asks the same questions about the same tree from a dozen tests, and
/// each of them used to start from a cold read. An entry is dropped by comparing the file's stamp, so a rewrite is
/// the only thing that forces a re-parse.
fn corpus() -> &'static std::sync::Mutex<HashMap<PathBuf, Arc<DocParse>>> {
    static CACHE: std::sync::OnceLock<std::sync::Mutex<HashMap<PathBuf, Arc<DocParse>>>> =
        std::sync::OnceLock::new();
    CACHE.get_or_init(|| std::sync::Mutex::new(HashMap::new()))
}

/// Drop every held parse. Called by a gate that has to prove its verdict came from the bytes on disk rather than
/// from a held answer, and by any caller that wants the cold path without changing the environment.
pub fn invalidate_corpus_cache() {
    corpus().lock().unwrap_or_else(|e| e.into_inner()).clear();
}

/// How many entries are held, for the tests that have to prove reuse and invalidation rather than assert them.
pub fn corpus_cache_len() -> usize {
    corpus()
        .lock()
        .map(|c| c.len())
        .unwrap_or_else(|e| e.into_inner().len())
}

/// The document at `path`, parsed once and reused until the file changes.
///
/// Handed back behind an `Arc` on purpose. A caller that asks the same question about one document a thousand times
/// (which is what the parity model does, once per claim key) must not pay a deep clone of every line, span, and
/// citation string per ask; a clone of the returned value is a refcount bump.
///
/// `None` when the file cannot be read or cannot be stamped, which the callers already treat as "skip this doc".
///
/// Reuse is decided by [`Stamp`], so a rewrite forces a re-parse. A caller that wants to rule the cache out
/// entirely (a gate that has to prove a verdict came from the bytes and not from a held answer) can set
/// `FIBMALLOC_NO_PARSE_CACHE`, which makes every ask take the cold path.
pub fn parse_doc(path: &Path) -> Option<Arc<DocParse>> {
    let key = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let stamp = Stamp::of(&key)?;
    let nocache = std::env::var_os("FIBMALLOC_NO_PARSE_CACHE").is_some();
    if !nocache {
        // A poisoned lock is recovered rather than treated as "no parse available". Returning None here would
        // make the screen skip the document, and a screen that screened nothing reports counts that read as a
        // clean tree, so the failure mode of an unrelated panic elsewhere in the process would be a silent pass.
        let cache = corpus().lock().unwrap_or_else(|e| e.into_inner());
        if let Some(hit) = cache.get(&key).filter(|hit| hit.stamp == stamp) {
            return Some(Arc::clone(hit));
        }
    }
    let text = std::fs::read_to_string(&key).ok()?;
    let doc = Arc::new(DocParse {
        stamp,
        lines: parse_lines(&text),
    });
    if !nocache {
        corpus()
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, Arc::clone(&doc));
    }
    Some(doc)
}

/// The document at a repository-relative path. The parity model keys its work by relative path, so this is the
/// form most callers inside this crate want.
pub fn parse_doc_at(root: &Path, rel: &str) -> Option<Arc<DocParse>> {
    parse_doc(&root.join(rel))
}

impl DocParse {
    /// The parsed line, one-based.
    pub fn line(&self, n: u32) -> Option<&ParsedLine> {
        self.lines.get(n as usize - 1)
    }

    /// Every parsed line, in order.
    pub fn all(&self) -> &[ParsedLine] {
        &self.lines
    }

    /// The raw text of every line, for callers that only ever needed the bytes.
    pub fn raw_lines(&self) -> Vec<String> {
        self.lines.iter().map(|l| l.text.clone()).collect()
    }
}

impl ParsedLine {
    /// Parse one line. This is the only implementation of the line-level grammar, and [`line_is_screened`] and
    /// [`asserts_claim_count`] both route through it, so the screen and the parity model cannot disagree about what
    /// a line claims by having two copies of the rule that drift apart.
    pub fn scan(line: &str) -> ParsedLine {
        let found = cites(line);
        let numbered = numbered_count(&found);
        let spans = claim_spans(line)
            .into_iter()
            .map(|s| TaggedSpanOwned {
                text: s.text.to_string(),
                content: s.content,
                cite: s.cite.map(str::to_string),
            })
            .collect();
        ParsedLine {
            text: line.to_string(),
            cites: found,
            numbered,
            spans,
            exempt: line.contains("citation-check:ignore"),
            applies: screen_applies(line),
        }
    }

    /// Whether the quote branch would reach a span on this line for this citation.
    ///
    /// The cite argument is what cannot be precomputed: a line has one citation list but the range test belongs to
    /// whichever coordinate is being asked about. Everything else is already resolved in the parse.
    pub fn is_screened(&self, cite: &str) -> bool {
        if self.exempt || !self.applies || self.numbered != 1 {
            return false;
        }
        match cited_spec(cite) {
            None => false,
            Some(spec) => !spec_is_range(spec),
        }
    }

    /// The coordinate a tag binds its claim to, when this is a tag line.
    pub fn tag_cite(&self) -> Option<&str> {
        self.spans
            .iter()
            .find(|s| s.content)
            .and_then(|s| s.cite.as_deref())
    }

    /// How many claims this line makes for one identifier against one citation, from the stored spans.
    pub fn asserts_count(&self, cite: &str, ident: &str) -> usize {
        let cxx = is_cxx(cited_file(cite));
        self.spans
            .iter()
            .filter(|s| {
                if s.text == cite {
                    return false;
                }
                if cxx {
                    cxx_tokens(&s.text)
                        .into_iter()
                        .any(|t| t.id == ident && cxx_accepts_token(&s.text, &t))
                } else {
                    plain_identifier(&s.text) == Some(ident)
                }
            })
            .count()
    }
}

/// The extension of a cited name: the shell's `case "$file" in *.hpp|*.h|...)` tests a dotted suffix, so a
/// suffix test on the whole string would have to require the dot. `foo.sh` must not read as `*.h`.
fn extension_of(name: &str) -> Option<&str> {
    Path::new(name).extension().and_then(|e| e.to_str())
}

/// The shell's `is_cxx` (`:227`), applied to a *cited name*. The unvendored branch tests what the author wrote
/// rather than the file that was found, so a citation for `run.sh` is counted as absent, not unvendored.
fn is_cxx(name: &str) -> bool {
    extension_of(name).is_some_and(|e| CXX_EXTENSIONS.contains(&e))
}

/// A token taken from a span, carrying what the shell's filter chain needs to decide about it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Token<'a> {
    /// The run of non-identifier characters immediately before this identifier: the shell's `$lead`.
    ///
    /// It is the run, not everything from the start of the span, and that distinction is load-bearing. The shell
    /// recomputes it as `${tok%%[A-Za-z0-9_]*}` on the string that is left after earlier tokens were consumed, so
    /// in `pow2(NEXT_SIZE) and DIRECT_CACHE_BINS` the last token's lead is a single space. Taking the whole
    /// prefix instead would make the parenthesised-position test see the `(` from `pow2(` and report a
    /// fabrication against a citation whose prose merely names a macro, which is the false positive this screen
    /// has to avoid in order to stay trusted.
    pub lead: &'a str,
    /// The identifier itself.
    pub id: &'a str,
    /// The character immediately after the identifier, or `None` at end of span. The shell tests
    /// `"$lead${tok:0:1}"`, and `${tok:0:1}` of an empty string is empty, so end-of-span contributes no
    /// character rather than a placeholder one.
    pub after: Option<char>,
}

/// Split a span the way the shell's C++ branch does (`:342-348`): skip a run of non-identifier characters, take
/// an identifier run, repeat. A span with no identifier character left ends the walk.
pub fn cxx_tokens(span: &str) -> Vec<Token<'_>> {
    let mut out = Vec::new();
    let mut tok = span;
    loop {
        // `${tok%%[A-Za-z0-9_]*}`: the leading run of non-identifier characters, which is also what the shell
        // strips with `${tok#"$lead"}`. Measured, because the natural reading of "$lead" as the span's prefix is
        // wrong for every token after the first.
        let lead_len = tok
            .char_indices()
            .find(|(_, c)| is_ident_char(*c))
            .map_or(tok.len(), |(i, _)| i);
        let lead = &tok[..lead_len];
        tok = &tok[lead_len..];
        if tok.is_empty() {
            break;
        }
        let id_len = tok
            .char_indices()
            .find(|(_, c)| !is_ident_char(*c))
            .map_or(tok.len(), |(i, _)| i);
        let (id, rest) = tok.split_at(id_len);
        out.push(Token {
            lead,
            id,
            after: rest.chars().next(),
        });
        tok = rest;
    }
    out
}

/// The shell's `expr_span` (`:340-341`): the span holds punctuation, so it quotes code rather than naming a
/// thing. That distinction is load-bearing, because our Rust constants are SCREAMING_CASE too and accepting a
/// bare `FIB_GUARD` against a C++ line flagged prose as a fabrication.
pub fn is_expression_span(span: &str) -> bool {
    span.chars().any(|c| !is_ident_char(c))
}

/// The shell's `[A-Z]*[A-Z0-9]_*[A-Z0-9]`: an ASCII capital first, then a capital-or-digit immediately before
/// some underscore, then at least one character after that underscore ending in a capital or digit.
///
/// ASCII tests reproduce the glob because the ranges are ASCII-strict under the ambient UTF-8 locale, which was
/// measured here (`case abc in [A-Z]*)` does not match) rather than assumed.
fn all_caps_with_underscore(id: &str) -> bool {
    let b = id.as_bytes();
    let Some((first, rest)) = b.split_first() else {
        return false;
    };
    if !first.is_ascii_uppercase() || rest.is_empty() {
        return false;
    }
    if !ascii_upper_or_digit(*rest.last().unwrap()) {
        return false;
    }
    b.iter()
        .enumerate()
        .any(|(i, c)| *c == b'_' && i >= 1 && i + 1 < b.len() && ascii_upper_or_digit(b[i - 1]))
}

/// Decide whether one token of a span against a C++ target is a symbol claim worth comparing.
///
/// The order is the shell's (`:349-370`) and every test carries a reason measured there:
///
/// * fewer than four characters: too generic to mean anything;
/// * ending in `_`: a wildcard's join artefact, since `__default_*` tokenises to `__default_` and
///   `MEMBARRIER_CMD_*` to `MEMBARRIER_CMD_`, neither of which is a name anyone could find on a line;
/// * starting `__`: accepted outright, which is what makes a fabricated `__fib_*` symbol catchable;
/// * all-caps-with-underscore: accepted only in parenthesised position, because writing `madvise(MADV_POPULATE_WRITE)`
///   is a claim to be quoting code while a bare `DIRECT_CACHE_BINS == 8` names a concept the line relates to;
/// * anything else: not a symbol claim against C++.
pub fn cxx_accepts_token(span: &str, t: &Token<'_>) -> bool {
    if t.id.chars().count() < 4 {
        return false;
    }
    if t.id.ends_with('_') {
        return false;
    }
    if t.id.starts_with("__") {
        return true;
    }
    if !all_caps_with_underscore(t.id) {
        return false;
    }
    // Parenthesised position judged on `lead` plus the following character, as the shell does: the macro that
    // motivated this rule is an ARGUMENT, so testing only what follows would have missed it.
    if !is_expression_span(span) {
        return false;
    }
    let mut probe = t.lead.to_string();
    probe.extend(t.after);
    if !probe.contains('(') && !probe.contains(')') {
        return false;
    }
    !t.id.bytes().any(|c| c.is_ascii_lowercase())
}

/// Whether a span could be the name of anything in a Rust or C++ source tree.
///
/// One addition to the shell's text: a span cannot begin with a digit. Neither Rust nor C++ can declare such a
/// name, so a citation quoted beside a bare `249d239` cannot be a symbol claim at all, only a commit reference
/// the prose chose to put in backticks. The shell's bracket expression `[A-Za-z0-9_]` admitted a leading digit,
/// so the port inherited that and reported documentation commit references as fabricated symbols. Declining them
/// removes a class of verdict that could never have been true rather than tolerating drift.
///
/// The test is the leading character and nothing else. A letter-led hex run such as `a03e39e` has a legal
/// identifier shape and could genuinely name something, so it stays on the screen; that case is prose quoting an
/// id, and it is fixed by editing the prose. Going further and declining every hexadecimal-looking run would
/// silence a real symbol merely because its spelling happened to use six digits and a letter.
///
/// Both accept branches agree on this by construction: the C++ rule requires a leading `_` or an ASCII capital,
/// so it never accepted a digit-led token either. That is why [`claim_states`] can retire a captured claim on
/// this shape alone without knowing which branch produced it.
fn name_shaped(span: &str) -> bool {
    !span.starts_with(|c: char| c.is_ascii_digit())
}

/// The Rust-target rule, unchanged since before the C++ widening (`:386-389`): the whole span must be a bare
/// identifier of at least four characters, and not an internal symbol.
pub fn plain_identifier(span: &str) -> Option<&str> {
    if span.is_empty() || span.chars().any(|c| !is_ident_char(c)) {
        return None;
    }
    if !name_shaped(span) {
        return None;
    }
    if span.chars().count() < 4 {
        return None;
    }
    if span.starts_with("__") {
        return None;
    }
    Some(span)
}

/// GNU `grep -Fqw` semantics: a fixed-string occurrence bounded by non-word characters, word constituents being
/// `[A-Za-z0-9_]` (so underscores count, and `foo_bar` does not match `foo`).
pub fn word_matches(haystack: &str, needle: &str) -> bool {
    let n = needle.as_bytes();
    let h = haystack.as_bytes();
    // An empty pattern is not vacuously true. `grep -Fqw -- ""` needs a *word*, and a word has to have
    // characters in it, so it matches a line exactly when that line holds no word character at all: measured
    // over `anything` (no match), `a b` (no match), and `!`, ` `, `!!!`, and the empty line (all match). The
    // screen cannot reach this with a real identifier, since every accepted token is four characters or more,
    // but the rule is reproduced rather than left as a silent `true` because this function is also the one a
    // future caller will trust.
    if n.is_empty() {
        return !h.iter().any(|b| is_word_byte(*b));
    }
    if n.len() > h.len() {
        return false;
    }
    h.windows(n.len()).enumerate().any(|(i, w)| {
        w == n
            && match i.checked_sub(1) {
                Some(j) => !is_word_byte(h[j]),
                None => true,
            }
            && match h.get(i + n.len()) {
                Some(c) => !is_word_byte(*c),
                None => true,
            }
    })
}

/// Why an identifier was not allowed at that coordinate, reported verbatim as the shell reports it, because a
/// reader triaging a mismatch needs to know whether to fix the citation or the claim.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Note {
    /// The identifier occurs in the file, just not on or near the cited line.
    InFile,
    /// The identifier does not occur in the file at all.
    AbsentFromFile,
}

impl Note {
    pub fn label(self) -> &'static str {
        match self {
            Note::InFile => "in_file",
            Note::AbsentFromFile => "absent_from_file",
        }
    }
}

/// One reported fabrication.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Mismatch {
    /// The citing document, relative to the repository root, as the shell prints it.
    pub doc: String,
    /// The citing line.
    pub line: u32,
    /// The citation as written.
    pub cite: String,
    /// The identifier that could not be found.
    pub ident: String,
    /// The span it came from. `None` for the bare-identifier branch, whose message does not name a span because
    /// the span and the identifier are the same text (`:397` versus `:379`).
    pub span: Option<String>,
    pub note: Note,
}

impl Mismatch {
    /// Byte-identical to the shell's `echo`. The two branches spell the message differently and both spellings
    /// are reproduced, because a downstream grep for `QUOTE_MISMATCH .* in .` distinguishes them.
    pub fn render(&self) -> String {
        match &self.span {
            Some(s) => format!(
                "QUOTE_MISMATCH {}:{} -> {} [{}] in `{}` not on or near that line ({})",
                self.doc,
                self.line,
                self.cite,
                self.ident,
                s,
                self.note.label()
            ),
            None => format!(
                "QUOTE_MISMATCH {}:{} -> {} [{}] not on or near that line ({})",
                self.doc,
                self.line,
                self.cite,
                self.ident,
                self.note.label()
            ),
        }
    }
}

/// What the screen found over a set of documents.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Report {
    /// Spans that raised a checkable symbol claim. This is the denominator that makes `quote_mismatch=0` mean
    /// something: `quote_spans=0` is a screen that matched nothing, not a clean tree, which is the exact failure
    /// the self-test was written to catch (`check-citations-sam.sh`).
    pub spans: usize,
    pub mismatch: usize,
    /// Every line the shell would have printed, in the order it prints them. The four verdict kinds interleave,
    /// because they come from one pass over one document list, so preserving the interleaving is what makes a
    /// byte diff against the shell's log meaningful rather than just a count comparison.
    pub events: Vec<Event>,
    /// Citation spellings seen, which is the shell's `scanned`.
    pub citations: usize,
    /// Citations naming a C++ file that is not in the vendored tree. Informational: the vendoring is partial.
    pub unvendored: usize,
    /// Citations naming a file of any other kind that could not be found. Informational for the same reason.
    pub absent: usize,
    /// Out-of-range coordinates found by this screen's own pass. The citation audit does a wider range check
    /// over whole clusters, which finds coordinates this screen's grammar ignores; its count is what the runner
    /// reports, and this one is what the shell reported, so both exist rather than one standing in for the other.
    pub out_of_range: usize,
    /// Lines skipped by `citation-check:ignore`.
    pub ignored: usize,
}

/// One citation and the text its coordinate named.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Shown {
    /// The citation as written.
    pub cite: String,
    /// The cited line, whitespace-trimmed and truncated the way the shell truncates it: leading whitespace
    /// removed via `sed 's/^[[:space:]]*//'` and cut to 92 characters via `cut -c1-92`.
    pub text: String,
}

impl Shown {
    /// The shell's `printf '   %-30s %s\n'`, which pads the citation to thirty columns.
    pub fn render(&self) -> String {
        format!("   {:<30} {}", self.cite, self.text)
    }
}

/// The shell's presentation of a cited line: trim leading whitespace, then cut to 92 characters.
fn shown_text(line: &str) -> String {
    let trimmed = line.trim_start_matches(|c: char| c.is_whitespace());
    trimmed.chars().take(92).collect()
}

/// Why a span became a symbol claim, which decides which fix from [`RULE`] applies.
///
/// The screen's own message names the identifier and says it was not near the coordinate, and that is all the
/// shell ever said. It is not enough to act on: moving the citation and deleting the backticks both satisfy a
/// `in_file` mismatch for different reasons, and only the rule that produced the claim tells you which is true.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// A Rust target whose span is one bare identifier, the [`plain_identifier`] rule.
    BareIdentifier,
    /// A C++ target and an identifier starting `__`, which [`cxx_accepts_token`] accepts outright.
    DoubleUnderscore,
    /// A C++ target and an ALL_CAPS token in parenthesised position, accepted as a macro quotation.
    MacroInExpression,
    /// Neither rule, as reconstructed here, produces this claim.
    ///
    /// Reachable only when the caller hands in a span the screen would not have accepted, or when a future
    /// third accept rule is added without extending this enum. It is a variant rather than an unreachable
    /// `unreachable!()` because a mislabelled reason sends a reader to the wrong fix, which is the same harm
    /// as no reason at all, and this one is at least loud in the output.
    Unknown,
}

impl Reason {
    /// The label used in triage rows and `--rule` examples.
    pub fn label(self) -> &'static str {
        match self {
            Reason::BareIdentifier => "bare identifier",
            Reason::DoubleUnderscore => "__ identifier",
            Reason::MacroInExpression => "macro in parentheses",
            Reason::Unknown => "unclassified",
        }
    }
}

/// How many occurrence lines one triage row prints. A symbol defined once and called forty times should not
/// put forty numbers on the screen, but the *nearest* one is still chosen from the full list.
pub const TRIAGE_HITS: usize = 6;

/// How many added/removed verdict names a `--diff` report prints per side before saying how many it withheld.
/// Sized to a screen: the purpose is to notice *which* citation drifted, not to reprint the corpus.
pub const DIFF_LIMIT: usize = 25;

/// Everything needed to resolve one mismatch without reading the checker's source.
///
/// Computed after screening, from the same primitives the screen applied, so it cannot alter a verdict. The
/// motivation is arithmetic: the commonest mismatch is a coordinate that drifted when an earlier unit inserted
/// lines above it, and the fix is a number that the verdict line does not contain. Printing the occurrences
/// turns that lookup from "write a script or re-read the file" into one glance.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Triage {
    /// The mismatch this row explains.
    pub mismatch: Mismatch,
    /// The citing line, trimmed and truncated exactly like a `--show` row.
    pub line_text: String,
    /// The line the citation names, as the screen computed it (`0` when no coordinate parses).
    pub cited_line: u32,
    /// The half-window the screen applied, carried so a test can assert the row agrees with [`QUOTE_WINDOW`].
    pub window: i64,
    /// Every line of the target holding the identifier as a whole word, in file order.
    pub hits: Vec<u32>,
    /// Whether the cited target file was resolved and read.
    ///
    /// Without this a row cannot tell "the name is not in that file" from "there was no such file", and the two
    /// have opposite fixes: one is an edit to the prose, the other an edit to the citation path.
    pub target_found: bool,
    /// Why the span counted as a claim.
    pub reason: Reason,
}

impl Triage {
    /// The occurrence nearest the cited line, or `None` when the identifier is nowhere in the target.
    pub fn nearest(&self) -> Option<(u32, i64)> {
        self.hits
            .iter()
            .map(|h| (*h, (i64::from(*h) - i64::from(self.cited_line)).abs()))
            .min_by_key(|(_, d)| *d)
    }

    /// Whether the nearest occurrence already sits inside the window.
    ///
    /// True only for a hand-built value: the screen passes whenever that is possible, so a live report never
    /// shows it. Used by [`Triage::render`] rather than restated there, because the window predicate is the one
    /// thing the verdict and the explanation must agree about.
    pub fn already_close(&self) -> bool {
        self.nearest().is_some_and(|(_, d)| d <= self.window)
    }

    /// A one-line explanation. Prefixed `QUOTE_TRIAGE`, never `QUOTE_MISMATCH`, so a grep for verdicts counts
    /// exactly what the screen reported and cannot double-count its own explanations.
    pub fn render(&self) -> String {
        let mut s = format!(
            "QUOTE_TRIAGE {}:{} -> {} [{}] ({})",
            self.mismatch.doc,
            self.mismatch.line,
            self.mismatch.cite,
            self.mismatch.ident,
            self.reason.label(),
        );
        if !self.target_found {
            // Stated first, because it invalidates everything else the row could say about this citation.
            s.push_str(&format!(
                "; {} could not be resolved to a file, so no text was checked; fix the path or add it to \
                 --ignore-file",
                self.cite_file()
            ));
        } else if self.hits.is_empty() {
            s.push_str(&format!(
                "; `{}` is nowhere in {}, so the claim is wrong rather than the coordinate",
                self.mismatch.ident,
                self.cite_file()
            ));
        } else {
            let shown: Vec<String> = self
                .hits
                .iter()
                .take(TRIAGE_HITS)
                .map(|h| h.to_string())
                .collect();
            let over = self.hits.len().saturating_sub(TRIAGE_HITS);
            let tail = match self.nearest() {
                Some((line, d)) if self.already_close() => format!(
                    "nearest :{line} is {d} lines away, already inside +-{}",
                    self.window
                ),
                Some((line, d)) => format!(
                    "nearest :{line} is {d} lines away; move the citation there, or drop the backticks \
                     if the prose names a concept rather than quoting that line"
                ),
                None => String::new(),
            };
            s.push_str(&format!(
                "; {} at {}{}; {}",
                self.cite_file(),
                shown.join(", "),
                if over > 0 {
                    format!(" (+{over} more)")
                } else {
                    String::new()
                },
                tail
            ));
        }
        if !self.line_text.is_empty() {
            s.push_str(&format!(" | {}", self.line_text));
        }
        s
    }

    /// The cited file without its coordinate, for rows that name the target rather than a position in it.
    fn cite_file(&self) -> &str {
        cited_file(&self.mismatch.cite)
    }
}

/// The part of a verdict line that identifies *which* finding it is, independent of the wording around it.
///
/// Used for baseline comparison. The whole rendered line cannot be the key, because two of the message's
/// fields are facts about the target file rather than about the claim: a symbol that moves from
/// `absent_from_file` to `in_file` has not changed what the prose asserts, only where the name now lives, and
/// diffing on the full text would report that as one finding removed and another added.
pub fn verdict_key(doc: &str, line: u32, cite: &str, ident: &str) -> String {
    format!("{doc}:{line} -> {cite} [{ident}]")
}

impl Mismatch {
    /// This finding's identity for diffing, from [`verdict_key`].
    pub fn key(&self) -> String {
        verdict_key(&self.doc, self.line, &self.cite, &self.ident)
    }
}

/// What changed between a captured set of verdicts and a fresh run, as line identities rather than counts.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Delta {
    /// Present now, absent in the baseline: regressions, or findings the capture never covered.
    pub added: Vec<String>,
    /// Present in the baseline, gone now: fixes, or findings a screen went blind to.
    pub removed: Vec<String>,
    /// Baseline lines that did not parse as verdicts, so a malformed capture is visible instead of silent.
    pub unparsed: usize,
}

impl Delta {
    /// Whether the two sets agree.
    pub fn is_empty(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty()
    }

    /// A reader-facing summary, capped so a large divergence still fits on a screen and says it was capped.
    pub fn render(&self, limit: usize) -> String {
        let mut out = String::new();
        for (tag, list) in [("added", &self.added), ("removed", &self.removed)] {
            if list.is_empty() {
                continue;
            }
            out.push_str(&format!("{tag} ({}):\n", list.len()));
            for k in list.iter().take(limit) {
                out.push_str(&format!("  {k}\n"));
            }
            if list.len() > limit {
                out.push_str(&format!("  ... {} more\n", list.len() - limit));
            }
        }
        if self.unparsed > 0 {
            out.push_str(&format!(
                "unparsed baseline lines: {} (not every line was a verdict)\n",
                self.unparsed
            ));
        }
        if out.is_empty() {
            out.push_str("no change in the set of verdicts\n");
        }
        out
    }
}

/// Diff a rendered verdict stream against a captured one, by [`verdict_key`].
///
/// Both sides are reduced to their keys first, so a baseline carrying the shell's header, `SHOW`, and summary
/// lines compares equal to a stream that omits them. Order-insensitive by design: the screen's emission order
/// is fixed by the document list, and a change of that list is a different question from a change of findings.
/// Duplicates collapse, which is deliberate for triage but means a count comparison is still the thing that
/// catches "the same defect reported twice".
pub fn diff_verdicts(baseline: &str, now: &[String]) -> Delta {
    let mut unparsed = 0usize;
    let mut base = std::collections::BTreeSet::new();
    for l in baseline.lines() {
        if !l.starts_with("QUOTE_MISMATCH ") {
            continue;
        }
        match parse_verdict_line(l) {
            Some(k) => {
                base.insert(k);
            }
            None => unparsed += 1,
        }
    }
    let cur: std::collections::BTreeSet<String> =
        now.iter().filter_map(|l| parse_verdict_line(l)).collect();
    Delta {
        added: cur.difference(&base).cloned().collect(),
        removed: base.difference(&cur).cloned().collect(),
        unparsed,
    }
}

/// Baseline verdict keys, ignoring every other line a capture may hold.
pub fn verdict_keys(text: &str) -> std::collections::BTreeSet<String> {
    text.lines()
        .filter(|l| l.starts_with("QUOTE_MISMATCH "))
        .filter_map(parse_verdict_line)
        .collect()
}

/// Extract the key from one rendered verdict line, for either producer's output.
///
/// Parses rather than requires the caller's structured values because a baseline is text read off disk, and
/// the shape that text has is the shell's, which the port must not redefine in order to diff against it.
pub fn parse_verdict_line(line: &str) -> Option<String> {
    let rest = line.strip_prefix("QUOTE_MISMATCH ")?;
    // `<doc>:<line> -> <cite> [<ident>] ...`, and the three parts are delimited by strings the message
    // itself fixes. ` -> ` cannot appear in a path or a citation, and ` [` opens the identifier.
    let (loc, tail) = rest.split_once(" -> ")?;
    let (cite, after) = tail.split_once(" [")?;
    let ident = after.split_once(']')?.0;
    let (doc, num) = loc.rsplit_once(':')?;
    if num.parse::<u32>().is_err() {
        return None;
    }
    Some(verdict_key(doc, num.parse().ok()?, cite, ident))
}

/// One verdict line, parsed into the parts a comparison needs, including the two the key deliberately drops.
///
/// [`verdict_key`] identifies *which* finding a line is, which is the right granularity for a set diff but the
/// wrong one for a text diff: two verdicts can share a key and differ in the quoted span or the note. This type
/// keeps the whole line, so a gate can be strict about the message and still reason about identity.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CapturedVerdict {
    pub doc: String,
    pub line: u32,
    pub cite: String,
    pub ident: String,
    /// The backticked span, present only in the spanned message shape (see [`Mismatch::render`]).
    pub span: Option<String>,
    /// The trailing note label, `in_file` or `absent_from_file`, as written. Kept as text rather than [`Note`]
    /// because a capture is somebody's log and an unrecognised label should surface in a diff, not be dropped.
    pub note: String,
    /// The line exactly as read, so a failure can quote the artefact rather than a reconstruction of it.
    pub raw: String,
}

impl CapturedVerdict {
    /// This verdict's identity, matching [`verdict_key`] and so matching [`Mismatch::key`].
    pub fn key(&self) -> String {
        verdict_key(&self.doc, self.line, &self.cite, &self.ident)
    }

    /// The rendered line with its note label removed.
    ///
    /// This is the text comparison a capture can sustain. The note answers "does this name occur *somewhere* in
    /// the target file", which is a fact about the target's other lines rather than about the claim being
    /// checked, and it is the one field a port that found the same defect in the same prose can legitimately
    /// disagree about when the target moved. Every other field describes the claim itself.
    pub fn text_without_note(&self) -> &str {
        strip_note(&self.raw)
    }
}

/// Drop a trailing ` (in_file)` or ` (absent_from_file)` label from a rendered verdict.
pub fn strip_note(line: &str) -> &str {
    for label in ["(in_file)", "(absent_from_file)"] {
        let suffix = format!(" {label}");
        if let Some(head) = line.strip_suffix(suffix.as_str()) {
            return head.trim_end();
        }
    }
    line
}

/// Parse one verdict line completely, accepting both message shapes.
///
/// Written against the shell's grammar rather than [`Mismatch::render`]'s output so that a capture taken from
/// the retired script parses with the same code the port's own rendering uses; the two agree because both
/// descend from the same transcription of the script.
pub fn parse_captured_verdict(line: &str) -> Option<CapturedVerdict> {
    let rest = line.strip_prefix("QUOTE_MISMATCH ")?;
    let (loc, tail) = rest.split_once(" -> ")?;
    let (cite, after) = tail.split_once(" [")?;
    let (ident, msg) = after.split_once(']')?;
    let (doc, num) = loc.rsplit_once(':')?;
    let line_no: u32 = num.parse().ok()?;
    // The spanned shape reads `... [id] in `<span>` not on or near that line (<note>)`; the bare shape omits
    // the ` in ` part entirely. Splitting on ` not on or near that line` separates both from their note.
    let (body, note) = msg.rsplit_once(" not on or near that line")?;
    let body = body.trim_start();
    let span = body
        .strip_prefix("in `")
        .and_then(|s| s.strip_suffix('`'))
        .map(str::to_string);
    if !body.is_empty() && span.is_none() {
        return None;
    }
    // A line that stops at the phrase is a truncated capture, not a verdict with an unusual label, and reading it
    // as the latter would compare a claim against a shorter version of itself. The label has to be there; whether
    // its contents are one of the two known notes is deliberately not checked, so an unfamiliar spelling survives
    // into the text diff instead of silently vanishing here.
    let note = note.trim();
    let note = note
        .strip_prefix('(')
        .and_then(|n| n.strip_suffix(')'))
        .filter(|n| !n.is_empty())?
        .to_string();
    Some(CapturedVerdict {
        doc: doc.to_string(),
        line: line_no,
        cite: cite.to_string(),
        ident: ident.to_string(),
        span,
        note,
        raw: line.trim_end().to_string(),
    })
}

/// Every verdict line in a capture, in file order, ignoring headers, `SHOW` rows, comments and the summary.
///
/// Paired with [`unparsed_capture_lines`]: this returns what could be read, and that returns the lines that
/// could not, so a truncated or hand-edited capture surfaces as a named gap rather than as a silently smaller
/// obligation set. Deriving expectations from a capture means the cost of the capture being incomplete has to be
/// paid somewhere visible.
pub fn captured_verdicts(text: &str) -> Vec<CapturedVerdict> {
    let mut out = Vec::new();
    for l in text.lines() {
        if !l.starts_with("QUOTE_MISMATCH ") {
            continue;
        }
        if let Some(v) = parse_captured_verdict(l) {
            out.push(v);
        }
    }
    out
}

/// `QUOTE_MISMATCH` lines in a capture that [`captured_verdicts`] could not parse.
///
/// Only lines that *claim* to be verdicts are considered, so a capture carrying the shell's other output (the
/// `check-citations: upstream` header, `UNVENDORED`/`ABSENT` rows, `SHOW` rows, the summary) is clean.
pub fn unparsed_capture_lines(text: &str) -> Vec<String> {
    text.lines()
        .filter(|l| l.starts_with("QUOTE_MISMATCH "))
        .filter(|l| parse_captured_verdict(l).is_none())
        .map(str::to_string)
        .collect()
}

/// Why a recorded claim is or is not something the current tree still asks the screen to prove.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ClaimState {
    /// The site line still literally makes this claim, so the screen must still report it.
    Written,
    /// The site file, or that line of it, is gone.
    SiteGone,
    /// The line survives but no longer names the cited coordinate.
    CitationGone,
    /// The line still cites the coordinate but no longer quotes the claimed identifier.
    SymbolGone,
    /// The claimed span cannot be the name of anything, so the screen no longer treats it as a symbol claim.
    ///
    /// Distinct from [`ClaimState::SymbolGone`], which means the prose moved. Here the prose is unchanged and the
    /// screen's rule got narrower, and saying so keeps a rule change reviewable instead of showing up as
    /// unexplained vanishing claims. See [`plain_identifier`].
    NotAName,
    /// The line is one the quote branch declines before it looks at any span, whatever the claim inside it.
    ///
    /// The screen gates the whole line first: an ignore marker, a table row, no numbered citation, more than one
    /// numbered citation, or a citation whose spec is a range all end the quote branch before it reaches a
    /// backtick. Those are properties of the line rather than of the span, so a liveness model that checked only
    /// the span could hold a claim live on a line the screen refuses to screen, and the only prose that settles
    /// it is prose that no longer makes the claim at all. See [`line_is_screened`].
    NotScreened,
}

impl ClaimState {
    pub fn is_live(self) -> bool {
        matches!(self, ClaimState::Written)
    }
}

/// Split a capture's claims into the ones this tree still asserts and the ones it has retired, with a reason.
///
/// A recorded verdict is a claim about two pieces of text: the prose on the citing line, and the code at the
/// coordinate. Only the first is a precondition of the second being checked, so the obligations a capture
/// places on the screen are derived from what the prose *still says* rather than from what it said when the log
/// was taken. That is what lets the gate survive an honest repair: rewrite the sentence so the quoted symbol
/// really is on the cited line and the claim drops out of the obligation set on its own, with no constant to
/// edit and no exemption to declare.
///
/// Two things a naive version of that gets wrong, both found by measurement rather than by reading, and both
/// reachable by ordinary doc repair:
///
/// * **A moved sentence reads as a retired claim.** Liveness keyed on the captured line number means inserting
///   one line anywhere above a claim detaches it from its site, and the gate reports it as prose that moved.
///   Measured: adding a single comment line near the top of one document retired 5 unrelated claims and the
///   parity test still passed. So a claim whose recorded site no longer supports it is *re-anchored* to a line
///   in the same document that does, and the returned claim carries that line, which is the line the screen
///   will report. Re-anchoring can only ever move a claim back into the obligation set, so it cannot be used to
///   hide a finding: it turns the silent-green case above into a demand that the new site be reported.
/// * **One quotation vouching for two claims.** A line may assert the same identifier twice (`` `unlink_run`
///   and `unlink_run` ``), and the screen reports it twice, so the capture holds two claims with one key.
///   A boolean per line lets either of them be satisfied by the same span and cannot notice the difference.
///   Liveness therefore counts assertions and spends them: a group of claims can be satisfied only up to the
///   number of assertions the document makes for that citation and identifier, and the surplus retires.
///
/// The test stays literal and deliberately weak on the safe side: the citation has to appear as written, and the
/// identifier as a whole word inside a span the accept path would read ([`asserts_claim_count`]). Anything looser
/// would let a paraphrase count as a retired claim, which is how a screen going blind reads as prose having
/// moved.
pub fn claim_states(
    root: &Path,
    claims: &[CapturedVerdict],
) -> (Vec<CapturedVerdict>, Vec<(CapturedVerdict, ClaimState)>) {
    let mut live = Vec::new();
    let mut retired = Vec::new();
    // One parse per document, shared across every claim that names it. This used to be
    // `HashMap<String, Option<Vec<String>>>`, which read each document once per call but then re-parsed every line
    // of it for every claim key inside `line_is_screened` and `asserts_claim`. Holding the parse is what makes the
    // corpus cost one read per revision instead of one per claim.
    let mut cache: HashMap<String, Option<Arc<DocParse>>> = HashMap::new();
    // Remaining assertions per (doc, cite, ident), in line order. Built on first use, spent on each claim that
    // consumes it. `usize::MAX` is never used as a capacity, so a zero here means spent rather than absent.
    let mut spare: HashMap<(String, String, String), Vec<usize>> = HashMap::new();
    for c in claims {
        let parsed = cache
            .entry(c.doc.clone())
            .or_insert_with(|| parse_doc_at(root, &c.doc))
            .as_ref();
        let site = parsed.as_ref().and_then(|p| p.line(c.line));
        let state = match site {
            None => ClaimState::SiteGone,
            // The citation test stays a substring test on the line text, exactly as it was: a captured coordinate
            // can appear inside a longer spec on the line (`arena.rs:14` within `` `arena.rs:14-20` ``), and the
            // extracted citation list would not contain it. Narrowing this to the parse's own cites would retire
            // live claims, which is the direction that hides a finding.
            Some(site) if !site.text.contains(&c.cite) => ClaimState::CitationGone,
            Some(site) if !site.is_screened(&c.cite) => ClaimState::NotScreened,
            // The screen would decline this span today whatever the prose says, because the span names nothing
            // that either language could declare. Retiring it here rather than leaving it live is what keeps the
            // accept path and the obligation set in step: a rule narrowed in the screen has to narrow the
            // capture's demands by the same amount, in the same direction, or parity becomes a demand to
            // reproduce a finding the screen no longer believes in. It is tested before the quoting rule below
            // because that rule runs the accept path too, so a digit-led span would fail it and be reported as
            // prose that moved when in fact the rule narrowed.
            Some(_) if !name_shaped(&c.ident) => ClaimState::NotAName,
            Some(site) if site.asserts_count(&c.cite, &c.ident) == 0 => ClaimState::SymbolGone,
            Some(_) => ClaimState::Written,
        };
        if !state.is_live() {
            // Re-anchoring is tried only for a site that fails, and a claim whose span the screen has stopped
            // reading as a name is never re-anchored: no line in any document asserts it, so searching would
            // cost a scan to reach the same answer and would blur the reason it retired.
            if matches!(state, ClaimState::NotAName) {
                retired.push((c.clone(), state));
                continue;
            }
            match spend(&mut spare, parsed, c) {
                Some(line) => live.push(at_line(c, line)),
                None => retired.push((c.clone(), state)),
            }
            continue;
        }
        // A live site still has to be able to pay for the claim, because the capture may hold two claims with
        // this key and the document may only make one assertion of it. The line spend returns is used rather than
        // the recorded one, since a claim that has already had its own line spent by an earlier twin is satisfied
        // at whichever assertion it actually landed on, and the key parity matches has to name that line.
        match spend(&mut spare, parsed, c) {
            Some(line) => live.push(at_line(c, line)),
            None => retired.push((c.clone(), ClaimState::SymbolGone)),
        }
    }
    (live, retired)
}

/// This claim with its site line replaced by the line that now satisfies it.
fn at_line(c: &CapturedVerdict, line: u32) -> CapturedVerdict {
    let mut moved = c.clone();
    moved.line = line;
    moved
}

/// Spend one assertion of this claim from the document, preferring the line the capture recorded.
///
/// Returns the line the claim was satisfied at, one-based, or `None` when the document has no unspent assertion
/// for it. Preferring the recorded line keeps a claim in place whenever it really is still where it was logged,
/// so re-anchoring only ever fires for prose that actually moved.
fn spend(
    spare: &mut HashMap<(String, String, String), Vec<usize>>,
    parsed: Option<&Arc<DocParse>>,
    c: &CapturedVerdict,
) -> Option<u32> {
    let key = (c.doc.clone(), c.cite.clone(), c.ident.clone());
    if !spare.contains_key(&key) {
        let counts: Vec<usize> = match parsed {
            None => Vec::new(),
            Some(doc) => doc
                .all()
                .iter()
                .map(|l| {
                    // The citation has to be on the line for that line to be *this* claim's site. Without this
                    // test a line screened for some other coordinate, which happens to quote the same word, would
                    // pay for a claim it never made.
                    if !l.text.contains(&c.cite) || !l.is_screened(&c.cite) {
                        0
                    } else {
                        l.asserts_count(&c.cite, &c.ident)
                    }
                })
                .collect(),
        };
        spare.insert(key.clone(), counts);
    }
    let counts = spare.get_mut(&key).expect("just populated");
    let recorded = (c.line as usize)
        .checked_sub(1)
        .filter(|i| *i < counts.len());
    let at = recorded
        .filter(|i| counts[*i] > 0)
        .or_else(|| counts.iter().position(|n| *n > 0))?;
    counts[at] -= 1;
    Some(at as u32 + 1)
}

/// Whether the quote branch would reach a span on this line at all.
///
/// Mirrors the screen's own line-level gates in the order it applies them (see the `'quote` block): `screen_applies`
/// for the table-row and backtick tests, `numbered_count` for the one-citation test, and `spec_is_range` for the
/// range test. It is text-only by necessity and by design: a capture records the citing line and nothing else, so
/// anything that needs the target file would be a second opinion rather than a mirror.
///
/// The single-citation gate is the one that changes what is repairable. A line with two numbered coordinates is
/// declined because the screen cannot tell which one a quotation belongs to, which means the honest fix for a
/// claim anchored by a bare continuation coordinate (`` `new_small` `` lands at `` `arena.rs:3470` `` and
/// `` `:3561` ``) is to write the second coordinate out in full. That makes the line declined rather than
/// satisfied, so liveness has to know the gate or the repair reads as a lost finding.
pub fn line_is_screened(line: &str, cite: &str) -> bool {
    ParsedLine::scan(line).is_screened(cite)
}

/// Whether a doc line still *quotes* a claim the way the screen would recognise it.
///
/// This is the screen's own accept path run over one line: a backtick span, other than the citation span itself,
/// that yields the identifier under the rule for the cited target's language. A claim the screen cannot re-derive
/// is not a claim the screen owes a verdict on, so liveness has to be judged by this and not by whether the two
/// strings merely occur somewhere on the line.
///
/// The weaker form agreed with the screen only while the screen had found a finding, because a `QuoteMismatch`
/// report is produced from a span that passed these gates. It parts company on the other two verdict kinds. An
/// `AbsentFromTarget` claim never saw a span gate at all, so its line can keep the identifier as unquoted prose
/// while the quoted form is gone. Both readings keep the citation and the name on the line, so a substring test
/// calls the claim live forever and parity demands a verdict no screen run can produce, which would make the
/// documented remedy of dropping the backticks a way to fail the gate rather than a way to settle a claim.
///
/// No pairing between span and citation is required, matching the screen: it runs every span on the line against
/// every citation on the line. For C++ the question is whether the token is accepted *somewhere* in a span rather
/// than whether it leads one. The screen does stop at the first accepted token that fails proximity, so an
/// earlier accepted token in the same span can suppress a later one from the count, but that is an ordering
/// effect about which verdict the line yields, not evidence that the prose stopped asserting the name.
/// Restricting liveness to the leading token retired a live claim whose verdict the current screen still
/// prints, turning a silent-drop bug into a gate failure.
///
/// The target language is read from the cited name rather than the resolved file, unlike the screen, because a
/// capture records only what the author wrote.
pub fn asserts_claim(line: &str, cite: &str, ident: &str) -> bool {
    asserts_claim_count(line, cite, ident) > 0
}

/// How many separate claims a line makes for one identifier against one citation.
///
/// A count rather than a yes/no, because the screen's obligation is per *claim*, not per line: the prose
/// `` `unlink_run` and `unlink_run` do not agree (`arena.rs:1840`) `` makes the same claim twice and the screen
/// reports it twice, once from each span. A liveness model that could only answer "does this line assert it" has
/// no way to notice that two captured claims were satisfied by one line, so it lets one surviving quotation
/// vouch for a claim the prose dropped.
///
/// An upper bound for C++, not an equality: [`screen_cxx_span`] breaks after its first mismatching token, so one
/// span yields at most one verdict however many identifiers it carries, which is why this counts spans. It cannot
/// see which token broke, because a capture records no target file, so a span holding two mismatching names is
/// counted once per name it mentions. That over-counts in the direction that keeps a claim owed, which is the
/// safe side: it cannot retire a finding the screen still reports.
pub fn asserts_claim_count(line: &str, cite: &str, ident: &str) -> usize {
    ParsedLine::scan(line).asserts_count(cite, ident)
}

/// Verdicts that the tree does not explain, as rendered lines.
///
/// The screen's rule is about the *target* file: report when the identifier is absent from the cited line and
/// from the twelve lines around it. This function asks the independent question of the *citing* line: does that
/// line still literally carry both the citation and the quoted symbol? Every honest verdict has to answer yes,
/// because the verdict is a statement about that prose. A no therefore means the finding was produced by
/// something other than the text it names, which is the invention direction a count cannot see: stale state, a
/// replayed report, or a screen that matched a line it then moved on from.
///
/// Measured over the whole tree: all 125 current verdicts and all 104 captured ones pass, so this is a
/// constraint the real corpus satisfies rather than an allowance written to fit it.
///
/// Deliberately weaker than [`asserts_claim`], which the parity partition uses. This is the one check that does
/// not consult the screen's own accept grammar, so a screen that misparses a span can still be caught asserting a
/// symbol that is nowhere on the line it names. Folding the two together would remove a failure mode from view by
/// making the checker inherit the checked rule's mistakes.
pub fn unexplained_verdicts(root: &Path, rendered: &[String]) -> Vec<String> {
    let mut out = Vec::new();
    let mut cache: HashMap<String, Option<Vec<String>>> = HashMap::new();
    for line in rendered {
        let Some(v) = parse_captured_verdict(line) else {
            out.push(format!("{line}  [not a verdict this parser reads]"));
            continue;
        };
        let lines = cache
            .entry(v.doc.clone())
            .or_insert_with(|| crate::citation::read_lines(&root.join(&v.doc)).ok());
        let site = lines.as_ref().and_then(|l| l.get(v.line as usize - 1));
        match site {
            None => out.push(format!("{}  [site line gone]", v.raw)),
            Some(s) if !s.contains(&v.cite) => {
                out.push(format!("{}  [citation not on site line]", v.raw))
            }
            Some(s) if !word_matches(s, &v.ident) => {
                out.push(format!("{}  [symbol not a word on site line]", v.raw))
            }
            Some(_) => {}
        }
    }
    out
}

/// The six counters of a summary line, in the shell's field order.
///
/// The field *names* are matched, not just the positions, because the gate runner extracts two of these numbers
/// by name out of a log. A line whose fields are transposed fails to parse rather than returning the wrong
/// quantity under the right name, which is the failure this ordering contract exists to prevent.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Summary {
    pub citations: usize,
    pub out_of_range: usize,
    pub unvendored: usize,
    pub absent: usize,
    pub spans: usize,
    pub mismatch: usize,
}

/// Parse a `check-citations:` summary line back into its counters.
pub fn parse_summary(line: &str) -> Option<Summary> {
    let mut it = line.split_whitespace();
    if it.next() != Some("check-citations:") {
        return None;
    }
    let citations: usize = it.next()?.parse().ok()?;
    if it.next() != Some("citations;") {
        return None;
    }
    let mut v = [usize::MAX; 5];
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
        let (k, got) = it.next()?.split_once('=')?;
        if k != want {
            return None;
        }
        v[i] = got.parse().ok()?;
    }
    Some(Summary {
        citations,
        out_of_range: v[0],
        unvendored: v[1],
        absent: v[2],
        spans: v[3],
        mismatch: v[4],
    })
}

/// Classify which accept rule turned `span` into a claim for `ident`.
///
/// Derived by re-running [`cxx_accepts_token`] and [`plain_identifier`] instead of recording the decision during
/// screening. That costs a little repeated work and buys the property that matters here: the classification
/// cannot drift from the rule, because it is the same code path the rule runs.
pub fn claim_reason(target_is_cxx: bool, span: &str, ident: &str) -> Reason {
    if target_is_cxx {
        for t in cxx_tokens(span) {
            if t.id != ident || !cxx_accepts_token(span, &t) {
                continue;
            }
            if t.id.starts_with("__") {
                return Reason::DoubleUnderscore;
            }
            return Reason::MacroInExpression;
        }
        Reason::Unknown
    } else if plain_identifier(span) == Some(ident) {
        Reason::BareIdentifier
    } else {
        Reason::Unknown
    }
}

/// The span a mismatch came from. The bare-identifier branch stores no span because there the span *is* the
/// identifier, which is the shell's distinction between its two message shapes.
fn span_of(m: &Mismatch) -> String {
    m.span.clone().unwrap_or_else(|| m.ident.clone())
}

/// Read a document by its report-relative name, trying the repo root and then the path as written.
fn read_doc_lines(repo: &Repo, rel: &str) -> Vec<String> {
    let direct = repo.root().join(rel);
    let text = std::fs::read_to_string(&direct)
        .or_else(|_| std::fs::read_to_string(rel))
        .unwrap_or_default();
    text.split('\n').map(str::to_string).collect()
}

/// Explain every mismatch of a report, resolving each target exactly as the screen resolved it.
///
/// Resolution goes through the same [`ShellCandidates`] list and the same [`preferred_target`] pick, because a
/// triage row that names occurrences in a *different* file than the one that produced the verdict is worse than
/// no row: it points a reader at the wrong file's line numbers with total confidence. Note that
/// [`preferred_target`] returns the *last* candidate the shell's sort yields, not the first.
///
/// A mismatch whose target cannot be loaded yields a row with no hits rather than being dropped, so the row
/// count always equals the verdict count and a caller can assert it.
pub fn triage_all(repo: &Repo, rep: &Report) -> Vec<Triage> {
    triage_all_at(
        repo,
        rep,
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
    )
}

/// [`triage_all`] with the resolution base stated.
///
/// It has to be a parameter for the same reason `screen_with_at` takes one: candidate resolution is
/// CWD-sensitive by inheritance from the shell, so a triage pass run from a different directory than the screen
/// it explains can resolve `arena.rs` to another file and print line numbers from the wrong tree. A gate that
/// asserts the two agree must therefore be able to pin both to the same base.
pub fn triage_all_at(repo: &Repo, rep: &Report, cwd: impl Into<PathBuf>) -> Vec<Triage> {
    let mut cands = ShellCandidates::at(repo, cwd);
    let mut cache: HashMap<PathBuf, Option<Target>> = HashMap::new();
    let mut docs: HashMap<String, Vec<String>> = HashMap::new();
    rep.mismatches()
        .into_iter()
        .cloned()
        .map(|m| {
            let chosen = {
                let list = cands.get(cited_file(&m.cite));
                preferred_target(&list).map(Path::to_path_buf)
            };
            let cited_line = cited_spec(&m.cite).and_then(first_line).unwrap_or(0);
            let mut hits = Vec::new();
            let mut is_cxx = is_cxx(cited_file(&m.cite));
            // `target_found` is whether a file could be *read*, which is a different failure from the name not
            // being in it, and the two need opposite fixes. A resolved-but-unreadable path arrives here too,
            // because `preferred_target` only knows the candidate list, not whether the bytes are there.
            // The borrow of `cache` ends at the close of this block, which is why the flags are set inside it.
            let target_found = {
                let t = chosen
                    .as_deref()
                    .and_then(|path| load_target(path, &mut cache));
                if let Some(t) = t {
                    is_cxx = t.is_cxx;
                    hits = t
                        .lines
                        .iter()
                        .enumerate()
                        .filter(|(_, l)| word_matches(l, &m.ident))
                        .map(|(i, _)| (i + 1) as u32)
                        .collect();
                    true
                } else {
                    false
                }
            };
            let line_text = docs
                .entry(m.doc.clone())
                .or_insert_with(|| read_doc_lines(repo, &m.doc))
                .get((m.line as usize).saturating_sub(1))
                .map(|l| shown_text(l))
                .unwrap_or_default();
            let reason = claim_reason(is_cxx, &span_of(&m), &m.ident);
            Triage {
                mismatch: m,
                line_text,
                cited_line,
                window: QUOTE_WINDOW,
                hits,
                target_found,
                reason,
            }
        })
        .collect()
}

/// One printed verdict, of the kinds the shell interleaves in one pass.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A citation naming a C++ file with nothing vendored to match.
    Unvendored {
        doc: String,
        line: u32,
        cite: String,
    },
    /// A citation naming a file of any other kind that could not be found.
    Absent {
        doc: String,
        line: u32,
        cite: String,
    },
    /// A coordinate past the end of every file the cited name could mean.
    OutOfRange {
        doc: String,
        line: u32,
        cite: String,
        /// The cited name, as `${cite%%:*}`, which is what the message names.
        file: String,
        /// The largest `wc -l` over all candidates, which is the bound the shell tested.
        max_lines: u32,
    },
    Quote(Mismatch),
    /// A named document that could not be read. The shell prints this to stdout (`:231`) rather than treating it
    /// as an error, because the default corpus is a `find` result that can race a deletion, and a vanished file is
    /// a fact about the walk rather than a verdict about the tree. Recorded here so an explicit `DOC...` list with
    /// a typo in it cannot silently screen nothing.
    Skipped {
        doc: String,
    },
    /// The cited line itself, for triage. The shell prints these only under `SHOW=1` (`:404-409`) and they
    /// interleave with the verdicts, because both come from the same pass over the same citation. Carrying them
    /// as events rather than a side list is what keeps the ordering right without a second traversal.
    Show(Shown),
}

impl Event {
    /// Byte-identical to the shell's `echo` for each kind, including the padding after the verdict word, which
    /// is what makes the columns line up in a log and therefore part of the interface.
    pub fn render(&self) -> String {
        match self {
            Event::Unvendored { doc, line, cite } => {
                format!("UNVENDORED   {doc}:{line} -> {cite}")
            }
            Event::Absent { doc, line, cite } => format!("ABSENT       {doc}:{line} -> {cite}"),
            Event::OutOfRange {
                doc,
                line,
                cite,
                file,
                max_lines,
            } => format!(
                "OUT_OF_RANGE {doc}:{line} -> {cite} ({file} has {max_lines} lines at most)"
            ),
            Event::Quote(m) => m.render(),
            Event::Skipped { doc } => format!("skip (no such file): {doc}"),
            Event::Show(s) => s.render(),
        }
    }
}

impl Report {
    /// The quote mismatches, in the order they were found.
    pub fn mismatches(&self) -> Vec<&Mismatch> {
        self.events
            .iter()
            .filter_map(|e| match e {
                Event::Quote(m) => Some(m),
                _ => None,
            })
            .collect()
    }

    /// The shell's summary line (`check-citations-sam.sh`). Field names and their order are load-bearing:
    /// the gate runner greps `quote_mismatch=[0-9]+` and `[0-9]+ citations` out of this exact text.
    pub fn summary(&self) -> String {
        format!(
            "check-citations: {} citations; out_of_range={} unvendored={} absent={} quote_spans={} quote_mismatch={}",
            self.citations,
            self.out_of_range,
            self.unvendored,
            self.absent,
            self.spans,
            self.mismatch
        )
    }

    /// Every verdict in the order the shell would print it, then the summary line. This is the text the parity
    /// gate diffs against the captured shell log, so the interleaving of verdict kinds is part of the contract.
    pub fn render(&self) -> String {
        let mut out = String::new();
        for e in &self.events {
            out.push_str(&e.render());
            out.push('\n');
        }
        out.push_str(&self.summary());
        out.push('\n');
        out
    }
}

/// One target file, with both counts the shell uses.
struct Target {
    lines: Vec<String>,
    is_cxx: bool,
    /// Whole-file text, for the `in_file` versus `absent_from_file` distinction (`:378`).
    all: String,
}

impl Target {
    fn line(&self, n: u32) -> Option<&str> {
        if n == 0 {
            return None;
        }
        self.lines.get((n as usize) - 1).map(String::as_str)
    }

    /// The shell's proximity allowance: `sed -n "${lo},${hi}p" | grep -Fqw`, with `lo` clamped up to 1 and `hi`
    /// clamped down to `$max_lines`.
    ///
    /// `bound` is the shell's variable of that name, which is the largest `wc -l` over *every* candidate the
    /// cited name could mean, not the length of the one file being read. That is a quirk of the script, since
    /// the sed runs against `$target` alone, but it is the measured behaviour and a shorter bound would report
    /// mismatches the shell did not.
    fn contains_near(&self, first: u32, bound: u32, id: &str) -> bool {
        let lo = (i64::from(first) - QUOTE_WINDOW).max(1);
        let hi = (i64::from(first) + QUOTE_WINDOW).min(i64::from(bound));
        (lo..=hi).any(|n| self.line(n as u32).is_some_and(|l| word_matches(l, id)))
    }
}

/// The candidate set for one cited name, using the shell's search bounds rather than the audit's.
///
/// `resolve_candidates_uncached` (`check-citations-sam.sh`) is what the verdicts were measured against,
/// so its directory list and depth bounds are transcribed here: a path-qualified name resolves against the repo
/// root, the upstream root, and the working directory only; a bare name additionally searches the upstream
/// subdirectories without a depth bound and our own bases with `-maxdepth 2`. Deliberately *not* a recursive
/// search of the upstream root itself, because that pulls in build output and duplicates every hit the named
/// subdirectories already report, which is the script's stated reason and is kept.
pub struct ShellCandidates<'a> {
    root: &'a Path,
    upstream: Option<&'a Path>,
    cwd: PathBuf,
    memo: HashMap<String, Vec<PathBuf>>,
}

impl<'a> ShellCandidates<'a> {
    /// Resolve against the process's present working directory, which is what the shell does.
    pub fn new(repo: &'a Repo) -> Self {
        Self::at(
            repo,
            std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
        )
    }

    /// Resolve against an explicitly named working directory.
    ///
    /// The shell tests `[ -f "$file" ]` against wherever it happens to be standing, not against its own root,
    /// so the screen is genuinely CWD-sensitive and the count of `absent` verdicts moves with it. That is
    /// inherited behaviour, kept rather than quietly normalised away: measured on the live tree, a run from the
    /// repository root reports `absent=122` and a run from `fibmalloc-sam-tools` reports `absent=119`, the
    /// difference being three citations that name files of the tooling crate by crate-relative path
    /// (`tests/runner_gate_sam.rs`, `src/bin/fib-citation-sam.rs`, `src/citation.rs`). `run-gates-sam.sh` does
    /// `cd "$PROJECT_DIR"` first, so the root figure is the canonical one and gates pin this argument to it.
    pub fn at(repo: &'a Repo, cwd: impl Into<PathBuf>) -> Self {
        Self {
            root: repo.root(),
            upstream: repo.upstream(),
            cwd: cwd.into(),
            memo: HashMap::new(),
        }
    }

    /// Every file the name could mean, deduplicated. The shell sorts; that only affects print order here, since
    /// [`preferred_target`] takes the minimum.
    pub fn get(&mut self, name: &str) -> Vec<PathBuf> {
        if let Some(hit) = self.memo.get(name) {
            return hit.clone();
        }
        let out = self.search(name);
        self.memo.insert(name.to_string(), out.clone());
        out
    }

    fn search(&self, name: &str) -> Vec<PathBuf> {
        let mut out: Vec<PathBuf> = Vec::new();
        if name.contains('/') {
            push_file(&mut out, self.root.join(name));
            if let Some(up) = self.upstream {
                push_file(&mut out, up.join(name));
            }
            push_file(&mut out, self.cwd.join(name));
            return out;
        }
        // The upstream bases, in the shell's order (`:165`), with the root itself first and deliberately not
        // walked recursively: that pulls in build output and duplicates every hit the named subdirectories
        // already report, which is the script's stated reason and is kept.
        if let Some(up) = self.upstream {
            let mut bases: Vec<(PathBuf, bool)> = vec![(up.to_path_buf(), false)];
            bases.extend(
                ["src", "tests", "benches", "scripts", "external"].map(|sub| (up.join(sub), true)),
            );
            for (base, recurse) in bases {
                if !base.is_dir() {
                    continue;
                }
                push_file(&mut out, base.join(name));
                if recurse {
                    collect_named(&base, name, None, &mut out);
                }
            }
        }
        // Our own bases are searched whether or not an upstream tree exists. Returning early when it does not
        // would mean that a checkout without `fibmalloc-upstream-sam` resolved none of our own modules, so
        // every `arena.rs:NNN` in the docs would read as unvendored and nothing would be screened at all.
        let src = self.root.join("fibmalloc-core").join("src");
        let tests = self.root.join("fibmalloc-core").join("tests");
        for base in [
            src.clone(),
            tests,
            self.root.join("probes-sam"),
            self.root.join("scripts"),
            self.root.to_path_buf(),
        ] {
            push_file(&mut out, base.join(name));
            collect_named(&base, name, Some(2), &mut out);
        }
        out
    }
}

fn push_file(out: &mut Vec<PathBuf>, p: PathBuf) {
    if p.is_file() && !out.contains(&p) {
        out.push(p);
    }
}

/// Files named exactly `name` under `dir` at depth 1..=max (the shell's `find -name`).
fn collect_named(dir: &Path, name: &str, max: Option<usize>, out: &mut Vec<PathBuf>) {
    let mut walker = walkdir::WalkDir::new(dir).follow_links(false);
    if let Some(m) = max {
        walker = walker.max_depth(m);
    }
    for e in walker.into_iter().filter_map(Result::ok) {
        if e.file_type().is_file() && e.file_name().to_string_lossy() == name {
            push_file(out, e.into_path());
        }
    }
}

/// The file the shell would have compared against: its `sort -u | head -1`, using the same collation.
///
/// This is the one place ordering changes what is *checked*, not just what is printed, because a name that
/// resolves to several files is screened against whichever sorts first. Using the ambient collation rather than
/// byte order keeps the port's verdict identical to the script's on the machine the script's logs were captured
/// on; [`Collation`] records why a hand-written byte key was measured and rejected.
pub fn preferred_target(candidates: &[PathBuf]) -> Option<&Path> {
    match ambient_collation() {
        Collation::Bytes => candidates
            .iter()
            .min_by_key(|p| p.as_os_str().as_encoded_bytes())
            .map(PathBuf::as_path),
        Collation::Shifted(c) => candidates
            .iter()
            .min_by(|p, q| c.compare(&p.to_string_lossy(), &q.to_string_lossy()))
            .map(PathBuf::as_path),
    }
}

/// The largest `wc -l` over all candidates, which is the bound the shell tested against for both the range
/// check and the window clamp. Cached per path, since the same dozen files are cited thousands of times.
fn max_over_candidates(cands: &[PathBuf], bounds: &mut HashMap<PathBuf, u32>) -> u32 {
    let mut max = 0u32;
    for c in cands {
        let n = *bounds
            .entry(c.clone())
            .or_insert_with(|| newline_count(c).unwrap_or(0) as u32);
        if n > max {
            max = n;
        }
    }
    max
}

/// The numbers in a spec, in order: `grep -oE '[0-9]+'` over the spec (`:296`).
fn spec_numbers(spec: &str) -> Vec<u32> {
    let mut out = Vec::new();
    let b = spec.as_bytes();
    let mut i = 0usize;
    while i < b.len() {
        if !b[i].is_ascii_digit() {
            i += 1;
            continue;
        }
        let n = digit_run(&spec[i..]);
        if let Ok(v) = spec[i..i + n].parse() {
            out.push(v);
        }
        i += n;
    }
    out
}

/// Run the quote screen over `docs` against the tree `repo` describes.
///
/// The pass follows the script's own structure: one loop over documents, one over lines, one over the line's
/// citations, with verdicts appended as they are found. The shell prints as it goes and the four verdict kinds
/// interleave, so keeping them in one ordered list is what makes a diff against its log meaningful.
///
/// `docs` is passed in rather than taken from [`Repo::scan_files`], because the shell's default scope is
/// narrower than the audit's: `docs-sam/**.md` plus `fibmalloc-core/src/**.rs`, with no `probes-sam`, no
/// `scripts/`, and no tooling crate. Screening a wider corpus would report mismatches the script never saw,
/// which reads as a regression in the port when it is a change of scope. [`default_docs`] produces the shell's
/// list.
/// Screen `docs`, optionally recording the cited line for every resolvable citation.
///
/// `show` corresponds to the shell's `SHOW=1` (`:404-409`). It is a parameter rather than an environment
/// variable so that a gate run and a triage run cannot silently differ: the shell's verdicts were measured with
/// the variable unset, and a screen that read the environment would let a stray `SHOW=1` in a caller's shell
/// change what a gate reported.
pub fn screen(repo: &Repo, docs: &[PathBuf]) -> Report {
    screen_with(repo, docs, false)
}

/// Screen with the resolution base and the `SHOW` flag both stated. See
/// [`ShellCandidates::at`] for why the base is a parameter: the screen is CWD-sensitive by inheritance from the
/// shell, and a parity gate has to say which directory it is claiming parity *from*.
pub fn screen_at(repo: &Repo, docs: &[PathBuf], cwd: impl Into<PathBuf>) -> Report {
    screen_with_at(repo, docs, false, cwd)
}

/// `screen_at` with `SHOW` on, for a gate that has to pin both the resolution base and the placement of the
/// cited-line lines relative to the verdicts.
pub fn screen_show_at(repo: &Repo, docs: &[PathBuf], cwd: impl Into<PathBuf>) -> Report {
    screen_with_at(repo, docs, true, cwd)
}

pub fn screen_with(repo: &Repo, docs: &[PathBuf], show: bool) -> Report {
    screen_with_at(
        repo,
        docs,
        show,
        std::env::current_dir().unwrap_or_else(|_| PathBuf::from(".")),
    )
}

fn screen_with_at(repo: &Repo, docs: &[PathBuf], show: bool, cwd: impl Into<PathBuf>) -> Report {
    let mut rep = Report::default();
    let mut targets = ShellCandidates::at(repo, cwd);
    let mut cache: HashMap<PathBuf, Option<Target>> = HashMap::new();
    let mut bounds: HashMap<PathBuf, u32> = HashMap::new();
    for doc in docs {
        // One read and one parse per document per revision. The lines below used to call `cites`,
        // `screen_applies`, and `claim_spans` themselves, and the parity model re-derived the same three for
        // every claim key over the same file, so the corpus was parsed many times per gate run rather than once.
        let Some(parsed) = parse_doc(doc) else {
            // The shell prints `skip (no such file): $doc` and continues (`:231`), using the path exactly as it
            // was given rather than a root-relative form, so the message is readable however the doc was named.
            rep.events.push(Event::Skipped {
                doc: doc.display().to_string(),
            });
            continue;
        };
        let rel = shell_relative(doc, repo.root());
        for (idx, pl) in parsed.all().iter().enumerate() {
            let lineno = idx as u32 + 1;
            if pl.exempt {
                rep.ignored += 1;
                continue;
            }
            let applies = pl.applies;
            let found = &pl.cites;
            let nnum = pl.numbered;
            rep.citations += found.len();
            // One pass per citation, in the shell's order, printing whatever it prints. Citations are few per
            // line so the interleaving of verdict kinds falls out of the same loop structure rather than being
            // reassembled afterwards, which is what lets the rendered output be diffed byte for byte.
            for cite in found.iter() {
                let file = cited_file(cite);
                let cands = targets.get(file);
                if cands.is_empty() {
                    // The unvendored/absent split is on the *cited* name, so a doc citing `run.sh:1` that is
                    // nowhere counts as absent even though the author may have meant a shell script.
                    if is_cxx(file) {
                        rep.unvendored += 1;
                        rep.events.push(Event::Unvendored {
                            doc: rel.clone(),
                            line: lineno,
                            cite: cite.clone(),
                        });
                    } else {
                        rep.absent += 1;
                        rep.events.push(Event::Absent {
                            doc: rel.clone(),
                            line: lineno,
                            cite: cite.clone(),
                        });
                    }
                    continue;
                }
                // A filename with no line number has nothing to check. The shell continues here (`:287`) before
                // it computes any line count, so a bare `README.md` mention costs one resolution and no reads.
                let Some(spec) = cited_spec(cite) else {
                    continue;
                };
                let max_lines = max_over_candidates(&cands, &mut bounds);
                let target = preferred_target(&cands).map(|p| p.to_path_buf());
                for n in spec_numbers(spec) {
                    if n > max_lines {
                        rep.out_of_range += 1;
                        rep.events.push(Event::OutOfRange {
                            doc: rel.clone(),
                            line: lineno,
                            cite: cite.clone(),
                            file: file.to_string(),
                            max_lines,
                        });
                        // The shell `break`s out of the number loop: one report per citation, not per number.
                        break;
                    }
                }
                // The quote screen runs first, then SHOW, in that order. The shell's `SHOW=1` block was
                // *after* the quote screen's closing `fi`, so in a captured `--show` log a
                // QUOTE_MISMATCH is followed by the line it claims to quote rather than preceded by it. Getting
                // this backwards is invisible in a counts-only comparison and obvious in a diff, which is the only
                // reason the two orderings are worth arguing about.
                'quote: {
                    if !(applies && nnum == 1) {
                        break 'quote;
                    }
                    // A range or list anchors several lines, so the coordinate cannot name the line a quotation
                    // belongs to, and the shell declines before ever looking for a target.
                    if spec_is_range(spec) {
                        break 'quote;
                    }
                    let Some(first) = first_line(spec) else {
                        break 'quote;
                    };
                    let Some(path) = target.as_deref() else {
                        break 'quote;
                    };
                    let Some(target) = load_target(path, &mut cache) else {
                        break 'quote;
                    };
                    for span in pl.spans.iter() {
                        // The citation itself is not a quotation of it.
                        if span.text == cite.as_str() {
                            continue;
                        }
                        // A tag states which coordinate it claims, so only that one weighs it. This is the part
                        // the pairing rule cannot do: it runs every span against every citation on the line and
                        // declines the whole line when there is more than one coordinate, which is why prose
                        // citing two files could never assert anything. A backtick span has no bound coordinate
                        // and keeps the existing behaviour.
                        if span.content && span.cite.as_deref().is_some_and(|c| c != cite.as_str())
                        {
                            continue;
                        }
                        let text = span.text.as_str();
                        if target.is_cxx {
                            screen_cxx_span(
                                text,
                                At {
                                    doc: &rel,
                                    line: lineno,
                                    cite,
                                },
                                target,
                                first,
                                max_lines,
                                &mut rep,
                            );
                            continue;
                        }
                        let Some(id) = plain_identifier(text) else {
                            continue;
                        };
                        rep.spans += 1;
                        if target.line(first).is_some_and(|l| word_matches(l, id))
                            || target.contains_near(first, max_lines, id)
                        {
                            continue;
                        }
                        rep.mismatch += 1;
                        rep.events.push(Event::Quote(Mismatch {
                            doc: rel.clone(),
                            line: lineno,
                            cite: cite.clone(),
                            ident: id.to_string(),
                            // The bare-identifier branch prints no span: the span is the identifier.
                            span: None,
                            note: if word_matches(&target.all, id) {
                                Note::InFile
                            } else {
                                Note::AbsentFromFile
                            },
                        }));
                    }
                }
                if show {
                    // The shell prints for any citation with a coordinate and a resolvable target, ranges
                    // included, which is what makes it useful for triaging an out-of-range line. `sed -n "${first}p"`
                    // prints nothing but still runs the `printf` when the coordinate is past the end of *this*
                    // candidate (the range check above is satisfied by the largest candidate, not the chosen one),
                    // so the line is emitted with an empty tail rather than skipped.
                    if let (Some(path), Some(first)) = (target.as_deref(), first_line(spec)) {
                        let text = load_target(path, &mut cache)
                            .and_then(|t| t.line(first).map(str::to_owned))
                            .map(|l| shown_text(&l))
                            .unwrap_or_default();
                        rep.events.push(Event::Show(Shown {
                            cite: cite.clone(),
                            text,
                        }));
                    }
                }
            }
        }
    }
    rep
}

/// Where a verdict is reported from: the document, the line, and the citation that anchored the comparison.
///
/// Carried as one value because the screening helpers otherwise need a positional argument per field, and the
/// order of three same-typed arguments is exactly the kind of mistake a compiler cannot catch for you.
#[derive(Clone, Copy)]
struct At<'a> {
    doc: &'a str,
    line: u32,
    cite: &'a str,
}

/// The C++ branch: tokenise the span and compare each accepted claim, continuing past the ones that hold so a
/// span can make several claims, and stopping at the first that does not.
fn screen_cxx_span(
    span: &str,
    at: At<'_>,
    target: &Target,
    first: u32,
    bound: u32,
    rep: &mut Report,
) {
    for t in cxx_tokens(span) {
        if !cxx_accepts_token(span, &t) {
            continue;
        }
        rep.spans += 1;
        if target.line(first).is_some_and(|l| word_matches(l, t.id)) {
            continue;
        }
        if target.contains_near(first, bound, t.id) {
            continue;
        }
        rep.mismatch += 1;
        rep.events.push(Event::Quote(Mismatch {
            doc: at.doc.to_string(),
            line: at.line,
            cite: at.cite.to_string(),
            ident: t.id.to_string(),
            span: Some(span.to_string()),
            note: if word_matches(&target.all, t.id) {
                Note::InFile
            } else {
                Note::AbsentFromFile
            },
        }));
        // A backtick is a single claim, so one line must not yield two reports from one span.
        break;
    }
}

/// Read a target once per run. A file that cannot be read is treated as unresolved rather than as empty, so a
/// permission error cannot turn into a fabricated `absent_from_file` report.
fn load_target<'c>(
    path: &Path,
    cache: &'c mut HashMap<PathBuf, Option<Target>>,
) -> Option<&'c Target> {
    let key = path.to_path_buf();
    if !cache.contains_key(&key) {
        let read = std::fs::read_to_string(&key).ok().map(|text| {
            // The shell tests `is_cxx "$target"`, the file it found, not the name the author wrote
            // (`:334`), so the decision comes from the resolved path.
            let is_cxx = is_cxx(&key.display().to_string());
            Target {
                lines: text.split('\n').map(str::to_string).collect(),
                is_cxx,
                all: text,
            }
        });
        cache.insert(key.clone(), read);
    }
    cache.get(&key)?.as_ref()
}

/// Number the lines the way `while IFS= read -r line || [ -n "$line" ]` does: a file ending in a newline has no
/// extra final line, and a file not ending in one still gets its last partial line counted.
fn numbered_lines(text: &str) -> Vec<(u32, &str)> {
    let mut out = Vec::new();
    let mut n = 0u32;
    let mut rest = text;
    while !rest.is_empty() {
        n += 1;
        match rest.find('\n') {
            Some(i) => {
                out.push((n, &rest[..i]));
                rest = &rest[i + 1..];
            }
            None => {
                out.push((n, rest));
                break;
            }
        }
    }
    out
}

/// The path as the shell prints it: `${doc#"$root/"}`, which leaves a path outside the root untouched.
fn shell_relative(doc: &Path, root: &Path) -> String {
    match doc.strip_prefix(root) {
        Ok(rel) => rel.display().to_string(),
        Err(_) => doc.display().to_string(),
    }
}

/// The documents the shell screens when called with no arguments: `find docs-sam -name '*.md'` and
/// `find fibmalloc-core/src -name '*.rs'`, concatenated and sorted (`:204-220`).
///
/// An empty result is the shell's exit-2 case: a tree that does not look like this project. Screening nothing and
/// reporting `quote_spans=0` is the green-from-checking-nothing defect the script was rewritten to remove, so a
/// caller must distinguish it, which [`is_vacuous`] exists for.
pub fn default_docs(repo: &Repo) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    collect_ext(&repo.root().join("docs-sam"), "md", &mut out);
    collect_ext(
        &repo.root().join("fibmalloc-core").join("src"),
        "rs",
        &mut out,
    );
    // The shell sorts this list under the ambient collation (`scripts/check-citations-sam.sh`), and the list
    // order is the order verdict lines print in, so a byte-order sort here would show up as a diff against the
    // script's log even with identical content. Measured on this tree the two agree, but agreement by accident is
    // not a parity argument.
    let coll = ambient_collation();
    let mut strs: Vec<String> = out
        .into_iter()
        .map(|p| p.to_string_lossy().into_owned())
        .collect();
    strs = sort_unique(&strs, coll);
    strs.into_iter().map(PathBuf::from).collect()
}

fn collect_ext(dir: &Path, ext: &str, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut entries: Vec<PathBuf> = rd.flatten().map(|e| e.path()).collect();
    entries.sort();
    for p in entries {
        if p.is_dir() {
            collect_ext(&p, ext, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some(ext) {
            // The citation register's generated macro surface is inert by contract: it exists to hold
            // coordinates outside the sources under cfg(test), so screening it as prose would report the
            // register as a corpus of bad citations (owner directive, 23 Dec 2026).
            if p.file_name().and_then(|n| n.to_str()) == Some(crate::register::MACRO_FILE_NAME) {
                continue;
            }
            out.push(p);
        }
    }
}

/// Whether a run checked nothing it could have. Same reasoning as the citation audit's `is_vacuous`: a screen
/// that matched no citation is not a pass.
pub fn is_vacuous(rep: &Report) -> Option<String> {
    if rep.citations == 0 {
        return Some("no citation was parsed by the quote screen".to_string());
    }
    if rep.spans == 0 {
        return Some("no backticked span was compared by the quote screen".to_string());
    }
    None
}
/// The ordering the shell's `sort -u` imposes, reproduced in-process.
///
/// This is load-bearing, not cosmetic. The reference implementation pipes candidates through `sort -u`
/// (`scripts/check-citations-sam.sh`) and takes `head -1` as the file a citation is compared against
/// (`:277`), so the order decides a verdict whenever a name resolves to more than one file, and it also decides
/// the order verdict lines print in. Replacing it with byte order was measured to move verdict lines and to
/// reorder a substantial fraction of the lines that cite more than one file on this tree, which breaks the
/// byte-exact comparison against the log `scripts/run-gates-sam.sh:514` captures.
///
/// So the order is taken from the same environment `sort` reads. glibc uses two regimes here, both measured on
/// this machine:
///
/// * `C`, `POSIX`, and `C.UTF-8` collate by codepoint, which for UTF-8 text is byte order. `LC_ALL=C sort -u`
///   over `Foo foo _a atomic.hpp:9 atomic.hpp:10` gives `Foo|_a|atomic.hpp:10|atomic.hpp:9|foo` (citation-check:ignore): uppercase
///   first, underscore before letters, and `:10` before `:9` because digits compare one at a time.
/// * A named locale such as `en_US.UTF-8`, which is this box's `LANG`, ignores punctuation at the primary level.
///   That is why `sort -u` puts `atomic.hpp:10` before `__backoff.hpp:9` and `_a` before `ya` (citation-check:ignore). It is the Unicode
///   collation algorithm with shifted variable weighting, so it is reproduced by running that algorithm rather
///   than by inventing a key that happens to agree today.
///
/// Agreement is measured, not assumed, and `sort_unique_matches_live_sort_over_the_corpus_sam` re-measures it on
/// every run: over every corpus line that cites more than one file, ICU with `AlternateHandling::Shifted`
/// produces exactly the order the live `sort -u` does, while byte order diverges on some of them. The collator
/// also reproduces the pairs a naive key gets wrong, `foo` before `Foo` (both kept, lowercase first) and
/// `atomic.hpp:10` before `__backoff.hpp:9` (citation-check:ignore: this line names an ordering example, not a file)
///
/// One divergence from glibc is known and is deliberately left unfixed. When two names are equal once
/// punctuation is ignored, glibc puts the punctuated spelling first (`a-b.hpp` before `ab.hpp`, and
/// `a--b|a-b|a_b|ab` in general) while ICU ranks on the unshifted spelling first. It cannot be patched with a
/// byte-order fallback, because glibc does not use one either: `axyz` sorts before `a-z-y-x` there, where bytes
/// would reverse them. No such pair exists in this corpus, so the choice is the measured-correct algorithm with
/// the residual case pinned by test rather than a heuristic that trades a known divergence for an unmeasured one.
#[derive(Clone, Copy)]
pub enum Collation {
    /// Codepoint order: what `sort` does under `C`, `POSIX`, and `C.UTF-8`.
    Bytes,
    /// The Unicode collation algorithm with variable weighting shifted, as a UTF-8 locale's glibc runs it.
    Shifted(&'static CollatorBorrowed<'static>),
}

static COLLATION: OnceLock<Collation> = OnceLock::new();

/// Convert a POSIX locale name to the BCP-47 spelling ICU wants, so the collation follows the environment
/// rather than being hardcoded.
///
/// This matters because `LANG` on this machine is `en_US.UTF-8`, which is not a tag. ICU rejects it outright;
/// parsing it as `en_US.UTF-8` fails, and the first version of this function silently fell back to byte order on
/// that error, which reproduced the bug it was written to fix. POSIX spells the same locale as
/// `language[_territory][.codeset][@modifier]`. The codeset is not part of collation for the locales that occur
/// here and ICU takes it as a separate concept, so it is dropped; a modifier such as `@euro` is dropped too,
/// because ICU carries those as a keyword rather than a subtag, and honouring half a locale silently would be
/// worse than using the base ordering it names.
fn locale_tag(name: &str) -> Option<String> {
    let base = name.split('@').next()?.split('.').next()?;
    let mut parts = base.split(['_', '-']);
    let lang = parts.next()?.trim();
    if lang.is_empty() {
        return None;
    }
    let region = parts.next().map(str::trim).filter(|r| !r.is_empty());
    Some(match region {
        Some(r) => format!("{lang}-{r}"),
        None => lang.to_string(),
    })
}

/// Build a shifted collator for the POSIX locale name `name`, or `None` when it cannot be parsed or the locale
/// has no collation data compiled in. Returning `None` is what lets the caller fall back to byte order, which is
/// deterministic and is what `sort` does under `C`; guessing at an ordering would not be.
fn shifted_collator(name: &str) -> Option<&'static CollatorBorrowed<'static>> {
    let tag = locale_tag(name)?;
    let loc: Locale = Locale::try_from_str(&tag).ok()?;
    let prefs = CollatorPreferences::from(&loc);
    let mut opts = icu_collator::options::CollatorOptions::default();
    opts.alternate_handling = Some(AlternateHandling::Shifted);
    Some(Box::leak(Box::new(Collator::try_new(prefs, opts).ok()?)))
}

/// The ambient collation, resolved on first use and then fixed for the process.
///
/// Cached because the screen sorts on every citing line, and because an ordering that changed part-way through a
/// run would be worse than a consistently wrong one: verdicts would depend on which line triggered the change.
pub fn ambient_collation() -> Collation {
    *COLLATION.get_or_init(|| {
        // glibc's precedence, and an empty value counts as unset at each step.
        let name = ["LC_ALL", "LC_COLLATE", "LANG"]
            .iter()
            .find_map(|v| std::env::var(v).ok().filter(|s| !s.is_empty()))
            .unwrap_or_default();
        if name.is_empty() || name == "C" || name == "POSIX" || name.starts_with("C.") {
            return Collation::Bytes;
        }
        match shifted_collator(&name) {
            Some(c) => Collation::Shifted(c),
            None => Collation::Bytes,
        }
    })
}

/// Whether the ambient locale resolves to plain byte order. Exposed so a gate can state which of the two
/// orderings it is asserting against instead of silently passing under both.
pub fn ambient_collation_is_byte_order() -> bool {
    matches!(ambient_collation(), Collation::Bytes)
}

/// Order and deduplicate exactly as `printf '%s\n' ... | sort -u`: the sort is by collation, but `-u` removes
/// only byte-identical lines, which is what keeps `foo` and `Foo` both present even though they tie until the
/// tertiary level.
pub fn sort_unique(items: &[String], coll: Collation) -> Vec<String> {
    let mut out = items.to_vec();
    match coll {
        Collation::Bytes => out.sort(),
        Collation::Shifted(c) => out.sort_by(|a, b| c.compare(a, b)),
    }
    out.dedup();
    out
}
