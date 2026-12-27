// Mutation engine: seeded source mutation, restore, and verdict classification.
//
// Compiled into this tools crate, not into `fibmalloc-core`: the engine needs `std::fs`, `std::process` and a
// regex engine, and an allocator cannot depend on an allocator. `fibmalloc-core` is `no_std` for everything that
// ships, so anything that reads the repository as source text lives here instead. One engine module is shared by
// the sweep test targets (`mutate_engine_sam`, `mutate_alloc_sam`, `mutate_free_sam`, `mutate_resize_sam`,
// `mutate_zeroed_sam`), so a mutant means the same thing in every round. Rounds whose oracle is the interpreter
// point `Runner::program` at the `fib-miri-sam` binary instead of `cargo`; that binary is a thin exec wrapper and
// does not link this crate, which is why the classifier and restore logic stay here rather than being duplicated
// there.
//
// # The properties this ports, and the bug class behind each
//
// The twelve retired harnesses differ in their mutant lists and agree on these. Each is a defect they were
// written against, so each is a contract here:
//
//   1. A mutant is scoped to one function body. The reason, measured on the real file: `self.hot =
//      HotSlot::default();` and `&& *slot == Some(p)` occur in BOTH `release_run` and `evict`, so an unscoped
//      first-occurrence `str.replace` edited `release_run` and reported a meaningless SURVIVED. A global
//      `true` -> `false` over a file corrupts unrelated code the same way and yields numbers that mean
//      nothing.
//   2. Coordinates are discovered, never hardcoded. Measured early on this tree: a pinned `[LO, HI]` range goes stale the
//      moment a doc comment grows, and then silently lets a mutant edit prose instead of code and report a
//      false survivor. The first scripted version of this sweep broke twice in one session exactly
//      this way. A span here is the signature line through the brace that closes it, found by parsing.
//   3. No mutation may land on a comment line, for the same reason as (2).
//   4. killed, survived and invalid are reported separately, and semantically equivalent mutants are labelled
//      and listed rather than deleted: the surviving line is the measured
//      proof of a claim made in prose, and keeping the mutant means a profile change that voids the claim
//      turns it into a visible gap instead of an invisible one.
//   5. Sources are restored even when the middle step fails or panics, and restoration is *verified* by
//      comparing bytes, because `restored=NO` invalidates every number printed above it.
//   6. A crash counts as a kill, not as an invalid mutant. Dropping a null guard dereferences null, the test
//      binary dies with a signal, and libtest never prints a `test result:` line. The only question that
//      separates that from an illegal edit is whether compilation succeeded.
//   7. A run that measured nothing is an error, not a pass. Every one of the retired scripts would score a
//     mutant whose filter matched no test as SURVIVED with `0 passed`, i.e. a green harness that tested
//      nothing. Here `0 passed` is `Status::Invalid` with the reason "vacuous run".
//
// # Parsing
//
// `nom` combinators give the grammar (an `fn` signature line, and a brace-balanced block that skips line and
// block comments, strings, raw strings and char literals); `regex` gives the token scans over command output
// (libtest summaries, `error[Exxxx]`, the file a diagnostic names, crash markers). No hand-rolled character
// loop, because hand-rolled scanning is what produced the parse bugs in the retired shell harness, see the
// `citation.rs` header for that history.
//
// # What this engine does not claim
//
// It cannot tell you a survivor is acceptable. A survivor with no `[equiv]` label is a gap in the *test
// battery*, and closing it means writing a test. Nor does it
// re-derive the equivalence claims: an `[equiv]` label records a measurement about a specific profile, carried
// over from the harness that made it, and the engine's job is to notice when it stops holding.

use nom::IResult;
use nom::Parser;
use nom::branch::alt;
use nom::bytes::complete::{tag, take_until, take_while, take_while1};
use nom::character::complete::{char as nchar, space0};
use nom::combinator::{map, opt};
use nom::multi::many0;
use nom::sequence::{pair, preceded};
/// The error type every parser here uses.
///
/// nom 8 leaves the error type as an unresolved parameter on the leaf parsers, and two `ParseError` impls match
/// `&str`, so a bare call site is ambiguous rather than defaulting to one. Naming it in the helper's signature
/// is what lets the call sites below read as ordinary parser applications.
type NomErr<'a> = nom::error::Error<&'a str>;
/// A parser result with the error type pinned.
type NomRes<'a, T> = IResult<&'a str, T, NomErr<'a>>;

/// Apply a parser, pinning the error type nom 8 leaves open.
///
/// Every combinator in nom 8 returns `impl Parser` instead of a closure, so derived parsers are called through
/// `Parser::parse` rather than `(input)`. Routing the call through one function also gives the whole grammar a
/// single error type, which is what makes the type parameter resolvable at each site.
fn run<'a, T>(
    mut p: impl Parser<&'a str, Output = T, Error = NomErr<'a>>,
    i: &'a str,
) -> NomRes<'a, T> {
    p.parse(i)
}

use regex::Regex;
use std::collections::BTreeSet;
use std::fmt;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex, OnceLock};

use crate::witness::{Scope, Witness};

// ---------------------------------------------------------------------------
// Errors
// ---------------------------------------------------------------------------

/// Anything that stops a sweep before it can produce a number. Surfaced as an `Result` rather than defaulted to
/// zero, because an unreadable input that reports "killed=43 survived=0" is the exact failure mode the retired
/// harnesses were afraid of: a clean run that tested nothing.
#[derive(Debug, Clone)]
pub enum EngineError {
    /// A file the round needs could not be read, decoded, or written.
    Io {
        path: PathBuf,
        action: &'static str,
        detail: String,
    },
    /// A target's signature was not found exactly once, or its closing brace could not be balanced.
    Scope { target: String, detail: String },
    /// A mutant's anchor is absent from its scope, ambiguous at the requested occurrence, or lands on prose.
    Anchor { mutant: String, detail: String },
    /// The test process could not be started at all.
    Spawn { program: String, detail: String },
}

impl fmt::Display for EngineError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            EngineError::Io {
                path,
                action,
                detail,
            } => {
                write!(f, "{action} {} failed: {detail}", path.display())
            }
            EngineError::Scope { target, detail } => write!(f, "cannot scope {target}: {detail}"),
            EngineError::Anchor { mutant, detail } => {
                write!(f, "invalid mutant {mutant}: {detail}")
            }
            EngineError::Spawn { program, detail } => {
                write!(f, "cannot start test runner '{program}': {detail}")
            }
        }
    }
}

impl std::error::Error for EngineError {}

impl EngineError {
    fn io(path: &Path, action: &'static str, e: io::Error) -> Self {
        EngineError::Io {
            path: path.to_path_buf(),
            action,
            detail: e.to_string(),
        }
    }
}

// ---------------------------------------------------------------------------
// Span discovery: nom grammar for a signature line and a brace-balanced block
// ---------------------------------------------------------------------------

/// What a signature line says, read by the parser rather than assumed.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FnSig {
    /// `pub`, `pub(crate)`, or empty for a private item.
    pub visibility: String,
    /// Whether the item is `const fn`. U5's `bin` round keys its second pass on this.
    pub is_const: bool,
    /// Whether the item is `unsafe fn`.
    pub is_unsafe: bool,
    /// The ABI clause, without its quotes: `C` for `extern "C" fn`, `system` for a bare `extern fn`, and empty
    /// for the ordinary Rust ABI. `fn_span` needs it because an interposed allocator's whole surface is
    /// `pub unsafe extern "C" fn`, and a scope that cannot name one cannot sweep an entry point.
    pub abi: String,
    /// The function name.
    pub name: String,
}

/// Optional literal that yields its text, or an empty slice when absent.
fn opt_lit(lit: &'static str) -> impl FnMut(&str) -> IResult<&str, &str> {
    move |i: &str| match tag::<&str, &str, nom::error::Error<&str>>(lit)(i) {
        Ok((rest, m)) => Ok((rest, m)),
        Err(nom::Err::Error(_)) => Ok((i, "")),
        Err(e) => Err(e),
    }
}

fn ident_char(c: char) -> bool {
    c == '_' || c.is_alphanumeric()
}

/// Parse one line as a function signature that opens a body.
///
/// Returns `None` for prose and comments. That is what stops a doc comment quoting a signature, which
/// `arena.rs:4193-4202` does for `temporal_key`, from being mistaken for the item itself.
pub fn parse_fn_sig(line: &str) -> Option<FnSig> {
    let (rest, ws) = run(space0, line).ok()?;
    let (rest, vis) = opt_lit("pub(crate)")(rest).ok()?;
    let (rest, vis_pub) = opt_lit("pub")(rest).ok()?;
    let visibility = if !vis.is_empty() {
        "pub(crate)"
    } else if !vis_pub.is_empty() {
        "pub"
    } else {
        ""
    };
    let (rest, _) = run(space0, rest).ok()?;
    let (rest, is_const) = opt_lit("const")(rest).ok()?;
    let (rest, _) = run(space0, rest).ok()?;
    let (rest, _async) = opt_lit("async")(rest).ok()?;
    let (rest, _) = run(space0, rest).ok()?;
    let (rest, is_unsafe) = opt_lit("unsafe")(rest).ok()?;
    let (rest, _) = run(space0, rest).ok()?;
    // The C ABI clause. `fibmalloc-abi`'s entry points are `pub unsafe extern "C" fn`, and a round that sweeps
    // an interposition contract has to scope them, so `extern` plus its optional quoted abi string are part of
    // what may precede `fn`. An `extern "C" {` block still fails below, because the next token must be `fn`.
    let (rest, is_extern) = opt_lit("extern")(rest).ok()?;
    let (rest, _) = run(space0, rest).ok()?;
    let (abi, rest) = if let Some(after_quote) = rest.strip_prefix('"') {
        match after_quote.find('"') {
            // `split_at` yields (before, after). The opening quote is already off `rest`, so the closing quote
            // sits at `end + 1` within it: splitting at `end + 2` keeps the whole quoted token in the consumed
            // prefix and leaves the whitespace for the `space0` below. No closing quote means the clause is not
            // a signature at all, and the `tag("fn")` after it will not match, so the whole parse fails.
            Some(end) => (
                Some(rest[..end + 2].trim_matches('"')),
                rest.split_at(end + 2).1,
            ),
            None => (Some(""), rest),
        }
    } else {
        (None, rest)
    };
    let (rest, _) = run(space0, rest).ok()?;
    let (rest, _) = run(tag("fn"), rest).ok()?;
    // The `fn` keyword must be a whole token. `tag("fn")` matches the first three bytes of `func`, and
    // `take_while1(ident_char)` then returns "unc", so a word starting with fn parsed as a signature naming a
    // function that does not exist. The generator's find_sig skips doc lines, which hides this on the happy
    // path; an engine that invents scopes from prose is not one to sweep a tree with.
    if rest.chars().next().is_some_and(ident_char) {
        return None;
    }
    let (rest, _) = run(space0, rest).ok()?;
    let (rest, name) = run(take_while1(ident_char), rest).ok()?;
    // Anything up to an opening brace: the parameter list and return type can be arbitrary Rust, and the only
    // thing the span search needs is the brace that starts the body. Requiring it is what rejects
    // `fn foo(&self);` prototypes and prose mentions.
    let (rest, _) = run(opt(take_while(|c| c != '{')), rest).ok()?;
    let (after, brace) = run(opt(nchar('{')), rest).ok()?;
    // The brace itself is the requirement, not what follows it. Testing `rest.is_empty()` here would reject
    // every signature whose line ends in `{`, which is the dominant shape in arena.rs.
    if brace.is_none() {
        let _ = (ws, after);
        return None;
    }
    Some(FnSig {
        visibility: visibility.to_string(),
        is_const: !is_const.is_empty(),
        is_unsafe: !is_unsafe.is_empty(),
        abi: if is_extern.is_empty() {
            String::new()
        } else {
            // `extern` with no quoted token is the system ABI; `extern "C"` names the target ABI.
            match abi {
                Some(name) if !name.is_empty() => name.to_string(),
                Some(_) => String::new(),
                None => "system".to_string(),
            }
        },
        name: name.to_string(),
    })
}

/// The line a signature's opening brace actually lands on, given the index of its `fn` line. rustfmt wraps a
/// long parameter list so `pub fn f(` and `) -> T {` sit on different lines; `ArenaState::release`
/// (`arena.rs:5167`-`:5173`) is that shape.
///
/// Walks the declaration forward to the first line carrying a `{`, and refuses anything that means the
/// declaration ended without a body: a `;` terminator (a prototype, which must not inherit the *next*
/// function's body), a blank line, a comment, or an `=` default. Returns the signature line itself when it
/// already has the brace, which is every single-line signature, so callers that only ever see one stay on the
/// path they were written against.
pub fn decl_brace_line(lines: &[String], idx: usize) -> Result<usize, String> {
    let mut n = idx;
    while n < lines.len() && !lines[n].contains('{') {
        let t = lines[n].trim();
        if t.ends_with(';') || t.is_empty() || t.starts_with('/') || t.contains('=') {
            return Err(format!(
                "no opening brace before the body starts (stopped on line {})",
                n + 1
            ));
        }
        n += 1;
    }
    if n >= lines.len() {
        return Err("no opening brace before the end of the file".to_string());
    }
    Ok(n)
}

/// The signature `parse_fn_sig` should be given for a target string: for a wrapped declaration that is the
/// `fn` line joined with the parameter lines up to the brace, because `parse_fn_sig` requires the brace on the
/// text it parses and a lone `pub fn f(` is not a signature it can read.
pub fn joined_sig(lines: &[String], idx: usize) -> Result<String, String> {
    let end = decl_brace_line(lines, idx)?;
    Ok(lines[idx..=end].join(" "))
}

/// The name a target string denotes, tolerant of a wrapped signature. `last_ident` returns the empty string for
/// `pub fn release(` because that line does not parse; this is the form scope validation should use when the
/// signature may span lines.
pub fn target_fn_name(lines: &[String], idx: usize) -> String {
    joined_sig(lines, idx)
        .ok()
        .and_then(|j| parse_fn_sig(&j))
        .map_or_else(String::new, |s| s.name)
}

/// Characters the lexical skipper treats as significant. Backtick is included so a stray one still consumes
/// exactly one character through the fallback branch instead of being swallowed by a run of plain text.
fn special(c: char) -> bool {
    matches!(c, '{' | '}' | '/' | '"' | '\'' | '`')
}

fn plain_run(input: &str) -> IResult<&str, usize> {
    run(map(take_while1(|c| !special(c)), |s: &str| s.len()), input)
}

/// `// ...` up to end of line. A line comment cannot contain a brace that counts.
fn line_comment(input: &str) -> IResult<&str, usize> {
    let (rest, _) = tag("//")(input)?;
    let (rest, _) = take_while(|c| c != '\n')(rest)?;
    Ok((rest, input.len() - rest.len()))
}

/// `/* ... */`, recursing through nested block comments, which Rust allows.
fn block_comment(input: &str) -> IResult<&str, usize> {
    let bytes = input.as_bytes();
    if !input.starts_with("/*") {
        return Err(nom::Err::Error(nom::error::Error::new(
            input,
            nom::error::ErrorKind::Tag,
        )));
    }
    // Depth counted byte by byte. A combinator loop cannot do this: `many0(one_of("/*"))` eats the `*` of the
    // terminator one character at a time, and a `take_until("*/")` restart matches the `/*` that just *opened* a
    // nested comment as if it closed the outer one. Both leak the comment's braces into the balance, which truncates
    // a span in a way that looks like an inapplicable mutant rather than a broken scanner.
    let mut i = 2usize;
    let mut depth = 1usize;
    while i + 1 < bytes.len() && depth > 0 {
        if bytes[i] == b'/' && bytes[i + 1] == b'*' {
            depth += 1;
            i += 2;
        } else if bytes[i] == b'*' && bytes[i + 1] == b'/' {
            depth -= 1;
            i += 2;
        } else {
            i += 1;
        }
    }
    if depth != 0 {
        return Err(nom::Err::Error(nom::error::Error::new(
            input,
            nom::error::ErrorKind::Tag,
        )));
    }
    Ok((&input[i..], i))
}

/// A `"..."` literal with backslash escapes. Braces inside it are data, not structure.
fn string_lit(input: &str) -> IResult<&str, usize> {
    let (rest, _) = nchar('"')(input)?;
    let (rest, _) = run(
        many0(alt((
            map(
                pair(nchar('\\'), nom::character::complete::anychar),
                |(_, _)| 2usize,
            ),
            map(take_while1(|c| c != '"' && c != '\\'), |s: &str| s.len()),
        ))),
        rest,
    )?;
    let (rest, _) = nchar('"')(rest)?;
    Ok((rest, input.len() - rest.len()))
}

/// `r"..."`, `r#"..."#`, and so on. The `#` count comes from the source, so a quote inside a raw string
/// cannot end it early.
fn raw_string_lit(input: &str) -> IResult<&str, usize> {
    let (rest, hashes) = run(preceded(nchar('r'), take_while(|c| c == '#')), input)?;
    let (rest, _) = nchar('"')(rest)?;
    let close = format!("\"{}", hashes);
    let (rest, _body) = run(take_until(close.as_str()), rest)?;
    let (rest, _) = run(tag(close.as_str()), rest)?;
    Ok((rest, input.len() - rest.len()))
}

/// A char or byte literal. Lifetimes fail this parser and fall through to the one-character fallback, which is
/// the point: `'a` in `&'a str` must not swallow the following text.
fn char_lit(input: &str) -> IResult<&str, usize> {
    let (rest, _) = nchar('\'')(input)?;
    // A literal's body must start at the next character with a closing quote two places on, or be a two-byte
    // escape. `take_while1` used to accept a whole lifetime-and-bound run (`'a, T>`), so the following
    // apostrophe closed a literal that never existed and the characters between them vanished from the brace
    // balance.
    match rest.chars().next() {
        // An escape is two characters wide, so only the plain case needs the closing-quote position checked.
        Some('\\') | None => {}
        Some(c) => {
            if c == '\'' || rest.chars().nth(1) != Some('\'') {
                return Err(nom::Err::Error(nom::error::Error::new(
                    input,
                    nom::error::ErrorKind::Char,
                )));
            }
        }
    }
    let (rest, _) = run(
        alt((
            map(
                pair(nchar('\\'), nom::character::complete::anychar),
                |(_, _)| 2usize,
            ),
            map(
                take_while1(|c| c != '\'' && c != '\\' && c != '\n'),
                |s: &str| s.len(),
            ),
        )),
        rest,
    )?;
    let (rest, _) = nchar('\'')(rest)?;
    Ok((rest, input.len() - rest.len()))
}

fn fallback(input: &str) -> IResult<&str, usize> {
    run(
        map(
            take_while1(|c| matches!(c, '/' | '"' | '\'' | '`')),
            |s: &str| s.len(),
        ),
        input,
    )
}

/// One lexical chunk of a body. Deliberately does *not* accept `}`: that is how `items` stops at the close and
/// lets `group` see it.
fn chunk(input: &str) -> IResult<&str, usize> {
    run(
        alt((
            plain_run,
            group,
            line_comment,
            block_comment,
            raw_string_lit,
            string_lit,
            char_lit,
            fallback,
        )),
        input,
    )
}

fn chunks(input: &str) -> IResult<&str, usize> {
    let (rest, ns) = run(many0(chunk), input)?;
    Ok((rest, ns.iter().sum()))
}

/// A brace-balanced block starting at `input[0] == '{'`. Recursive, so a nested block cannot end the outer one.
pub fn group(input: &str) -> IResult<&str, usize> {
    let (rest, _) = nchar('{')(input)?;
    let (rest, _) = chunks(rest)?;
    let (rest, _) = nchar('}')(rest)?;
    Ok((rest, input.len() - rest.len()))
}

/// Bytes consumed by the balanced block starting at `input[0]`, or 0 when the braces do not balance.
pub fn block_len(input: &str) -> usize {
    match group(input) {
        Ok((_, n)) => n,
        Err(_) => 0,
    }
}

/// Byte offset just past the brace that closes the block opening at `input[0]`.
pub fn block_end(input: &str) -> Result<usize, String> {
    let n = block_len(input);
    if n == 0 {
        Err("unbalanced braces: no matching close".to_string())
    } else {
        Ok(n)
    }
}

/// A 1-based, inclusive line range covering one function: signature line through the line holding the brace
/// that closes it.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Span {
    /// Signature line.
    pub start_line: usize,
    /// Closing brace line.
    pub end_line: usize,
}

impl Span {
    /// Lines covered.
    pub fn lines(&self) -> usize {
        self.end_line.saturating_sub(self.start_line) + 1
    }

    /// Whether a 1-based line is inside the span.
    pub fn contains(&self, line: usize) -> bool {
        line >= self.start_line && line <= self.end_line
    }
}

fn line_offsets(lines: &[String]) -> Vec<usize> {
    let mut offs = Vec::with_capacity(lines.len());
    let mut acc = 0usize;
    for l in lines {
        offs.push(acc);
        acc += l.len() + 1;
    }
    offs
}
/// Locate the body of the function whose signature line is `sig`.
///
/// The match is on the trimmed line: strict enough that a renamed or re-typed signature aborts the sweep
/// instead of silently mutating the wrong function, forgiving enough that rustfmt changing indentation does not
/// break a round. Uniqueness is required. The close comes from the brace-balancing parser, so a `}` inside a
/// string, a comment, or a nested block cannot end the span early.
pub fn fn_span(text: &str, sig: &str) -> Result<Span, String> {
    let lines: Vec<String> = text.lines().map(str::to_string).collect();
    let want = sig.trim();
    let hits: Vec<usize> = lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.trim() == want)
        .map(|(i, _)| i)
        .collect();
    match hits.len() {
        0 => return Err(format!("signature not found: {want}")),
        n if n > 1 => {
            return Err(format!(
                "signature found {n} times (lines {}), expected exactly one",
                hits.iter()
                    .map(|i| (i + 1).to_string())
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        _ => {}
    }
    let idx = hits[0];
    // A signature whose opening brace sits on a later line (`pub fn f(` / params / `) -> T {`) is the wrapped
    // form; `decl_brace_line` is the one rule for finding it, shared with the scope check in `dry_run` so the
    // two cannot disagree about whether a scope is real. A single-line signature returns `idx` unchanged, so
    // every existing round resolves exactly as before.
    let brace_line = decl_brace_line(&lines, idx)
        .map_err(|e| format!("signature {want:?} {e}"))?
        .min(lines.len() - 1);
    let parsed = parse_fn_sig(&lines[idx..=brace_line].join(" ")).ok_or_else(|| {
        format!(
            "line {} is not a parsable fn signature: {}",
            idx + 1,
            lines[idx]
        )
    })?;
    let brace = lines[brace_line]
        .rfind('{')
        .ok_or_else(|| "signature line has no opening brace".to_string())?;
    let offs = line_offsets(&lines);
    let abs = offs[brace_line] + brace;
    let n = block_len(&text[abs..]);
    if n == 0 {
        return Err(format!(
            "could not balance the braces of {} starting at line {}",
            parsed.name,
            idx + 1
        ));
    }
    let end_abs = abs + n - 1;
    let end_line = offs.partition_point(|o| *o <= end_abs);
    if end_line < idx + 1 {
        return Err(format!(
            "internal: computed end line {end_line} precedes signature line {}",
            idx + 1
        ));
    }
    Ok(Span {
        start_line: idx + 1,
        end_line,
    })
}

/// The span from the signature line of `from` through the closing brace of `to`, for a round that sweeps a
/// chain of adjacent functions. The retired scripts wrote these as pinned ranges (`LO, HI = 3061, 3315`);
/// here both ends are parsed, so the range cannot rot silently.
pub fn span_between(text: &str, from: &str, to: &str) -> Result<Span, String> {
    let a = fn_span(text, from)?;
    let b = fn_span(text, to)?;
    if b.start_line < a.start_line {
        return Err(format!(
            "scope order inverted: {to} (line {}) precedes {from} (line {})",
            b.start_line, a.start_line
        ));
    }
    Ok(Span {
        start_line: a.start_line,
        end_line: b.end_line,
    })
}

/// Whether a line is executable body text, so a mutant cannot be paid for by editing prose.
pub fn is_code_line(line: &str) -> bool {
    let s = line.trim_start();
    !s.is_empty() && !comment_re().is_match(s)
}

fn comment_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r###"^(?://|/\*)"###).expect("comment regex is valid"))
}

// ---------------------------------------------------------------------------
// Rounds: files, scopes, mutants
// ---------------------------------------------------------------------------

/// One source file a round may edit, addressed by a short key.
#[derive(Debug, Clone, Copy)]
pub struct FileSpec {
    /// Key, for messages.
    pub key: &'static str,
    /// Repository-relative path.
    pub path: &'static str,
}

/// How a scope's bounds are found.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ScopeKind {
    /// The named function's own body.
    Body,
    /// From the named signature's line through the closing brace of `until`.
    Chain,
}

/// A named scope inside one file.
#[derive(Debug, Clone, Copy)]
pub struct Target {
    /// Key referenced by `Mutant::target`.
    pub key: &'static str,
    /// Index into `Round::files`.
    pub file: usize,
    /// How the bounds are found.
    pub kind: ScopeKind,
    /// Signature line opening the scope.
    pub sig: &'static str,
    /// Signature line closing a `Chain` scope.
    pub until: Option<&'static str>,
}

impl Target {
    /// Scope to a single function body.
    pub const fn body(key: &'static str, file: usize, sig: &'static str) -> Self {
        Self {
            key,
            file,
            kind: ScopeKind::Body,
            sig,
            until: None,
        }
    }

    /// Scope across a chain of adjacent functions.
    pub const fn chain(
        key: &'static str,
        file: usize,
        from: &'static str,
        to: &'static str,
    ) -> Self {
        Self {
            key,
            file,
            kind: ScopeKind::Chain,
            sig: from,
            until: Some(to),
        }
    }

    /// Resolve this target against `text`.
    pub fn span(&self, text: &str) -> Result<Span, EngineError> {
        let r = match self.kind {
            ScopeKind::Body => fn_span(text, self.sig),
            ScopeKind::Chain => match self.until {
                Some(u) => span_between(text, self.sig, u),
                None => fn_span(text, self.sig),
            },
        };
        r.map_err(|detail| EngineError::Scope {
            target: self.key.to_string(),
            detail,
        })
    }
}

/// Why a mutant is expected to survive, or what kill path is expected instead.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Labels {
    /// Semantically identical on this profile. Expected to SURVIVE; an unexpected kill means the profile moved
    /// under the claim and the claim needs re-checking.
    pub equiv: bool,
    /// Expected not to typecheck: the port cannot express the mistake. A compile failure counts as a kill, and
    /// is reported as its own bucket so "the design prevents it" stays visible instead of being filed as an
    /// invalid edit.
    pub compile: bool,
    /// Expected not to terminate: the edit removes the condition a spin loop waits on, so the battery cannot
    /// return, only stop. A killed-by-timeout child is the designed answer to "does the protocol still make
    /// progress without this guard?", which is a detection the same way a rejected type is, so it counts as a
    /// KILL. A hang on a mutant *without* this label stays a surprise and still refuses a clean verdict.
    pub hangs: bool,
}

/// One single-edit wrong-logic change inside a scope.
///
/// `Copy`, because every field is a `&'static str` or a `usize`: the catalogue is static data, and a battery or a
/// test fixture that wants a modified copy of a mutant (a different occurrence index, one extra label) should
/// get one without spelling out a clone or a rebuild of the struct.
#[derive(Debug, Clone, Copy)]
pub struct Mutant {
    /// Name. The retired scripts read the token before the first `:` as the function, which is why the
    /// `ex:`/`rs:`/`wo:`/`wh:` prefixes survive here as `target`.
    pub name: &'static str,
    /// Target key this mutant is scoped to.
    pub target: &'static str,
    /// Text to find: a substring of one line, or several whole lines joined with `\n`.
    pub old: &'static str,
    /// Replacement.
    pub new: &'static str,
    /// Which in-scope occurrence to edit. Needed because the same token appears twice in one body, e.g. the two
    /// early `return 0;` arms of `extent` and the two `if found {` sites in `evict`'s walk.
    pub occ: usize,
    /// Expectation labels.
    pub labels: Labels,
}

impl Mutant {
    /// Construct an unlabelled mutant at occurrence 0.
    pub const fn new(
        name: &'static str,
        target: &'static str,
        old: &'static str,
        new: &'static str,
    ) -> Self {
        Self {
            name,
            target,
            old,
            new,
            occ: 0,
            labels: Labels {
                equiv: false,
                compile: false,
                hangs: false,
            },
        }
    }

    /// Edit the n-th occurrence instead of the first.
    pub const fn occ(mut self, n: usize) -> Self {
        self.occ = n;
        self
    }

    /// Mark a measured equivalence: expected to survive.
    pub const fn equiv(mut self) -> Self {
        self.labels.equiv = true;
        self
    }

    /// Mark a mutant the type system is expected to reject.
    pub const fn compile(mut self) -> Self {
        self.labels.compile = true;
        self
    }

    /// Mark a mutant expected to make the battery never return, so the sweep's wall-clock bound is the oracle.
    ///
    /// This exists because the alternative was to keep such edits out of the tables entirely: a round that
    /// cannot survive its own most interesting mutant is a round that quietly stops testing the progress
    /// property. See `RunBound` for why a timeout is knowable rather than a truncated guess.
    pub const fn hangs(mut self) -> Self {
        self.labels.hangs = true;
        self
    }

    /// How many of these are equivalence-labelled, for the report's asserted-equivalence tally.
    pub fn count_equiv(list: &[Mutant]) -> usize {
        list.iter().filter(|m| m.labels.equiv).count()
    }

    /// How many are compile-labelled.
    pub fn count_compile(list: &[Mutant]) -> usize {
        list.iter().filter(|m| m.labels.compile).count()
    }

    /// How many are expected not to terminate.
    pub fn count_hangs(list: &[Mutant]) -> usize {
        list.iter().filter(|m| m.labels.hangs).count()
    }
}

/// A patch to a second file, applied for a confirming pass. U5's `bin` round uses this: a mutant killed at
/// const-eval is re-run with the const oracles rewritten into runtime reads, which answers the question the
/// first pass cannot: would the runtime battery have caught this too?
#[derive(Debug, Clone, Copy)]
pub struct Neuter {
    /// Index into `Round::files`.
    pub file: usize,
    /// Replacements applied in order, each required to be present exactly once.
    pub edits: &'static [(&'static str, &'static str)],
}

impl Neuter {
    /// Apply the patch. A missing or duplicated anchor is an error: the second pass would otherwise answer a
    /// different question than the one it claims to answer.
    pub fn apply(&self, text: &str) -> Result<String, String> {
        let mut out = text.to_string();
        for (old, new) in self.edits {
            let n = out.matches(*old).count();
            if n != 1 {
                return Err(format!(
                    "neuter anchor found {n} times, expected exactly once: {old}"
                ));
            }
            out = out.replacen(old, new, 1);
        }
        if out == text {
            return Err("neuter patch changed nothing".to_string());
        }
        Ok(out)
    }
}

/// Which buckets a round's classifier uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Classify {
    /// KILLED-RUNTIME / SURVIVED / BAD-MUT, with a mid-run crash counted as a kill.
    Runtime,
    /// Runtime, plus KILLED-COMPILE for `[compile]`-labelled mutants.
    WithCompile,
    /// Runtime, plus KILLED-CONST / KILLED-NOTCONST split by the file a diagnostic names, for a `const fn` whose
    /// value reaches const-evaluated positions in the test file.
    ConstAware,
}

/// One sweep: the files it edits, the scopes it discovers, the filters that select the battery, and the
/// mutants.
#[derive(Debug, Clone)]
pub struct Round {
    /// Round label, e.g. `extent`.
    pub name: &'static str,
    /// Editable files, indexed by `Target::file`.
    pub files: &'static [FileSpec],
    /// Named scopes.
    pub targets: &'static [Target],
    /// libtest substring filters, ORed by the harness binary so one pass exercises a whole battery.
    /// Module-anchored where the retired scripts anchored them, so a test that
    /// merely mentions the unit in a message cannot stand in for one that calls it.
    pub filters: &'static [&'static str],
    /// Classification buckets.
    pub classify: Classify,
    /// Optional confirming pass.
    pub neuter: Option<Neuter>,
    /// Mutants.
    pub mutants: &'static [Mutant],
}

impl Round {
    /// Look up a scope by key.
    pub fn target(&self, key: &str) -> Option<&Target> {
        self.targets.iter().find(|t| t.key == key)
    }

    /// The path of a file index, resolved under `root`.
    pub fn path(&self, root: &Path, idx: usize) -> PathBuf {
        root.join(self.files[idx].path)
    }

    /// A view holding only the named scopes and their mutants, so a developer can sweep one function of a
    /// multi-target round without paying for the rest.
    pub fn select_targets(&self, keys: &[&str]) -> RoundView<'_> {
        let set: BTreeSet<&str> = keys.iter().copied().collect();
        RoundView {
            round: self,
            targets: self
                .targets
                .iter()
                .filter(|t| set.is_empty() || set.contains(t.key))
                .cloned()
                .collect(),
            mutants: self
                .mutants
                .iter()
                .filter(|m| set.is_empty() || set.contains(m.target))
                .cloned()
                .collect(),
        }
    }

    /// Equivalence-labelled mutant names.
    pub fn equivalence_names(&self) -> Vec<&'static str> {
        self.mutants
            .iter()
            .filter(|m| m.labels.equiv)
            .map(|m| m.name)
            .collect()
    }

    /// Compile-labelled mutant names.
    pub fn compile_names(&self) -> Vec<&'static str> {
        self.mutants
            .iter()
            .filter(|m| m.labels.compile)
            .map(|m| m.name)
            .collect()
    }

    /// One-line shape used in battery failure messages.
    pub fn describe(&self) -> String {
        format!(
            "round {} ({} mutants over {} scopes in {} file(s), {} equivalences, {} compile-labelled, filters {})",
            self.name,
            self.mutants.len(),
            self.targets.len(),
            self.files.len(),
            Mutant::count_equiv(self.mutants),
            Mutant::count_compile(self.mutants),
            self.filters.join("|")
        )
    }
}

/// A target-filtered view of a round.
#[derive(Debug, Clone)]
pub struct RoundView<'a> {
    /// The round this view came from.
    pub round: &'a Round,
    /// Scopes in the selection.
    pub targets: Vec<Target>,
    /// Mutants in the selection.
    pub mutants: Vec<Mutant>,
}

impl<'a> RoundView<'a> {
    /// Look up a scope by key.
    pub fn target(&self, key: &str) -> Option<&Target> {
        self.targets.iter().find(|t| t.key == key)
    }

    /// Files the selection touches, in `Round::files` order.
    pub fn used_files(&self) -> Vec<usize> {
        let mut v: Vec<usize> = self
            .targets
            .iter()
            .map(|t| t.file)
            .chain(self.round.neuter.iter().map(|n| n.file))
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    }
}

// ---------------------------------------------------------------------------
// Applying a mutant
// ---------------------------------------------------------------------------

/// Where a mutant's edit landed, and the resulting text.
#[derive(Debug, Clone)]
pub struct Applied {
    /// 1-based line the edit started on.
    pub line: usize,
    /// Whole file after the edit.
    pub text: String,
    /// The line as it read before the edit, so the report shows what was changed rather than implying it.
    pub before: String,
}

/// Find the `occ`-th occurrence of `m.old` inside `span`, on code lines only, and return the file with exactly
/// that one edit applied. Nothing outside the span can change, which is property (1).
///
/// Two anchor shapes, because the retired harnesses used both and they mean different things:
///
///   * A single-line anchor is a *substring* of one line, and the edit rewrites that substring. Every scripted
///     scripted harness except the U3a probe used this, scanning
///     per line and taking the `occ`-th matching line, so a line with the token twice still counts once.
///   * An anchor containing `\n` is a *block*, matched verbatim including its newlines, and the edit splices the
///     bytes out. This is the U3a probe's shape: M01 drops a guard and its line
///     break, with `old` ending in `\n` and `new` empty. Matching it as a substring list would leave a blank
///     line behind where the block edit left none, and a mutant that changes line counts changes the spans of every
///     mutant measured after it.
pub fn apply_in_span(text: &str, span: Span, m: &Mutant) -> Result<Applied, String> {
    let lines: Vec<&str> = text.lines().collect();
    if m.old.is_empty() {
        // An empty anchor matches at every byte, so the edit is a no-op that always "survives" and the mutant is
        // counted as measured when nothing was measured. Refusing it is the difference between a gap report and a
        // quiet inventory of fakes.
        return Err(format!(
            "mutant {:?} has an empty anchor: it cannot change any code",
            m.name
        ));
    }
    if span.start_line == 0 || span.end_line > lines.len() || span.start_line > span.end_line {
        return Err(format!(
            "span {}-{} is outside a {}-line file",
            span.start_line,
            span.end_line,
            lines.len()
        ));
    }
    let offs = line_offsets_ref(text);
    let first = span.start_line - 1;
    let last = span.end_line - 1;
    // The span's byte window: up to and including the closing brace line, so a block anchor cannot reach past
    // the function it was scoped to.
    let win_end = offs.get(last + 1).copied().unwrap_or(text.len());
    let win_start = offs[first];

    let mut hits: Vec<(usize, usize)> = Vec::new();
    if m.old.contains('\n') {
        let mut from = win_start;
        while let Some(rel) = text[from..win_end].find(m.old) {
            let at = from + rel;
            from = at + 1;
            let Some(ln) = offs.iter().position(|o| *o == at) else {
                continue;
            };
            if !is_code_line(lines[ln]) {
                continue;
            }
            if at + m.old.len() > win_end {
                continue;
            }
            hits.push((at, ln));
        }
    } else {
        for i in first..=last {
            if !is_code_line(lines[i]) {
                continue;
            }
            if let Some(rel) = lines[i].find(m.old) {
                hits.push((offs[i] + rel, i));
            }
        }
    }
    if hits.is_empty() {
        return Err(format!(
            "anchor {:?} not found on a code line in scope {} (lines {}-{})",
            m.old, m.target, span.start_line, span.end_line
        ));
    }
    if hits.len() <= m.occ {
        return Err(format!(
            "want occurrence {} of {:?} in scope {} lines {}-{}, found {} (at lines {})",
            m.occ,
            m.old,
            m.target,
            span.start_line,
            span.end_line,
            hits.len(),
            hits.iter()
                .map(|(_, l)| (l + 1).to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    let (at, ln) = hits[m.occ];
    Ok(Applied {
        line: ln + 1,
        text: format!("{}{}{}", &text[..at], m.new, &text[at + m.old.len()..]),
        before: lines[ln].to_string(),
    })
}

// ---------------------------------------------------------------------------
// Anchor fitting
// ---------------------------------------------------------------------------

/// The verdict for one block anchor checked against a scope.
#[derive(Debug, Clone)]
pub struct AnchorFit {
    /// The anchor text that was checked.
    pub old: String,
    /// The replacement paired with `old`.
    pub new: String,
    /// 1-based line the accepted match edits.
    pub line: usize,
    /// Every code line the anchor matched, so a caller can see the ambiguity it refused to guess about.
    pub candidates: Vec<usize>,
    /// Leading separator bytes skipped when attributing the match to a line.
    pub separator: usize,
}

/// Start lines of the occurrences of `needle` that lie inside `span`.
///
/// Byte level, not line aligned: a block anchor's first component is usually `"\n    "`, which sits at the end of the
/// preceding line rather than at the start of the edited one, so the retired scripts' `match_start` could not see the
/// match at all. The generator worked around that by trimming leading newlines until a line-aligned match appeared;
/// here the position is exact, and a leading newline is skipped when attributing a match to a line because it is a
/// separator that both anchor halves keep identical, not content the mutant edits.
fn spanned_matches(text: &str, span: Span, needle: &str, code_only: bool) -> Vec<usize> {
    let lines: Vec<&str> = text.lines().collect();
    let offs = line_offsets_ref(text);
    let last_line = (span.end_line - 1).min(lines.len().saturating_sub(1));
    let win_end = offs.get(last_line + 1).copied().unwrap_or(text.len());
    let mut out = Vec::new();
    if needle.is_empty() {
        return out;
    }
    // Bytes of separator to skip before naming the edited line: a leading run of newlines plus the indentation that
    // follows it, which no anchor of either shape carries any meaning in.
    let skip = separator_len(needle);
    let mut from = 0usize;
    while let Some(rel) = text[from..].find(needle) {
        let at = from + rel;
        from = at + 1;
        if skip >= needle.len() {
            return out;
        }
        let ln = offs.partition_point(|o| *o <= at + skip) - 1;
        if ln + 1 < span.start_line || ln > last_line {
            continue;
        }
        if at + needle.len() > win_end {
            continue;
        }
        if code_only && !is_code_line(lines[ln]) {
            continue;
        }
        out.push(ln + 1);
    }
    out
}

/// Check a block anchor against `span` and report the single code line it edits.
///
/// Retired equivalent: `fit_anchor`, which trimmed a shared overhang because U3a's M21
/// was written as `"        }\n        true\n    }\n\n    /// Push a run onto the front"` — the bytes that made it
/// unique belonged to the *next* function's doc line. Trimming happened at generation time; this is the check that
/// the trimmed result is still honest about the live file: one match, inside scope, landing on code. An anchor that
/// resolves only onto prose is refused, because a mutant paid for by rewriting a comment measures nothing yet is
/// counted as measured.
///
/// Unequal lengths are legal. 6 of the catalogue's 16 block anchors delete their region outright (U3a's M01 removes
/// the `!listed` idempotence guard with an empty replacement), so an equal-length rule would reject mutants the
/// retired harness ran. The sweep resolves every span once against the base text and applies each mutant to that
/// base, so a shifted offset below an edit cannot misattribute a line.
pub fn check_block_anchor(
    text: &str,
    span: Span,
    old: &str,
    new: &str,
) -> Result<AnchorFit, String> {
    if old.is_empty() {
        return Err("empty anchor: it cannot change any code".to_string());
    }
    if old == new {
        return Err("anchor and replacement are identical: the edit is a no-op".to_string());
    }
    let code = spanned_matches(text, span, old, true);
    if code.len() == 1 {
        return Ok(AnchorFit {
            old: old.to_string(),
            new: new.to_string(),
            line: code[0],
            candidates: code,
            separator: separator_len(old),
        });
    }
    let anywhere = spanned_matches(text, span, old, false);
    if anywhere.is_empty() {
        return Err(format!(
            "anchor not found in scope lines {}-{}: {:?}",
            span.start_line,
            span.end_line,
            truncate(old, 70)
        ));
    }
    if code.is_empty() {
        return Err(format!(
            "anchor matches only comment or doc prose in scope lines {}-{} (lines {})",
            span.start_line,
            span.end_line,
            anywhere
                .iter()
                .map(|l| l.to_string())
                .collect::<Vec<_>>()
                .join(", ")
        ));
    }
    Err(format!(
        "anchor matches {} code lines in scope {}-{} (lines {}): the mutant cannot be attributed to one edit",
        code.len(),
        span.start_line,
        span.end_line,
        code.iter()
            .map(|l| l.to_string())
            .collect::<Vec<_>>()
            .join(", ")
    ))
}

/// Leading separator bytes in an anchor: a run of newlines and indentation that carries no meaning, because both
/// anchor halves keep it identical.
fn separator_len(needle: &str) -> usize {
    needle
        .char_indices()
        .take_while(|(_, c)| *c == '\n' || *c == ' ' || *c == '\t')
        .map(|(i, c)| i + c.len_utf8())
        .last()
        .unwrap_or(0)
}

/// Byte offset at which each line of `text` starts.
fn line_offsets_ref(text: &str) -> Vec<usize> {
    let mut offs = Vec::with_capacity(text.len() / 40 + 2);
    offs.push(0);
    for (i, b) in text.bytes().enumerate() {
        if b == b'\n' {
            offs.push(i + 1);
        }
    }
    offs
}

/// Resolve the mutant's scope and apply it. Errors carry the mutant's name, because an inapplicable mutant is a
/// harness defect that has to be attributable.
pub fn apply_mutant<'a>(view: &RoundView<'a>, text: &str, m: &Mutant) -> Result<Applied, String> {
    let target = view
        .target(m.target)
        .ok_or_else(|| format!("unknown target {:?}", m.target))?;
    let span = target.span(text).map_err(|e| e.to_string())?;
    apply_in_span(text, span, m)
}

// ---------------------------------------------------------------------------
// RAII restore
// ---------------------------------------------------------------------------

/// Restoration outcome, readable after the guard that produced it is gone.
#[derive(Debug, Clone, Default)]
pub struct GuardState {
    inner: Arc<Mutex<GuardInner>>,
}

#[derive(Debug, Default)]
struct GuardInner {
    verified: bool,
    failures: Vec<String>,
}

impl GuardState {
    /// A fresh verdict handle, shared by every guard a session captures under it.
    pub fn new() -> Self {
        Self {
            inner: Arc::new(Mutex::new(GuardInner::default())),
        }
    }

    /// True once a captured file has been written back byte-identically and no failure was recorded. Set by a
    /// successful explicit restore as well as by drop, because a sweep restores per mutant and only reports at the
    /// end: waiting for drop would ask a report whether files it already checked had been put back.
    pub fn verified(&self) -> bool {
        self.inner
            .lock()
            .map(|g| g.verified && g.failures.is_empty())
            .unwrap_or(false)
    }

    /// Record that a file was written back byte-identically. A lock poisoned by a panic elsewhere is ignored rather than propagated:
    /// losing the verdict is a reporting degradation, while panicking inside a `Drop` would abort the process and
    /// leave every captured file mutated on disk.
    fn mark_verified(&self) {
        if let Ok(mut g) = self.inner.lock() {
            g.verified = true;
        }
    }

    /// Record that a file could not be put back, or that its bytes differ.
    fn record_failure(&self, msg: String) {
        if let Ok(mut g) = self.inner.lock() {
            g.failures.push(msg);
        }
    }

    /// Files that could not be restored, or whose bytes differed.
    pub fn failures(&self) -> Vec<String> {
        self.inner
            .lock()
            .map(|g| g.failures.clone())
            .unwrap_or_default()
    }
}

/// One sweep's exclusive lease, removed on `Drop` whether the sweep passed, failed, or panicked.
///
/// The lease is a file, not a locked descriptor: writing the pid and closing the handle leaves it on disk, so a
/// sweep that aborts on an assertion strand it and every later sweep then refuses to start with "another
/// mutation sweep holds the lease". That happened for real - a row that failed one check blocked the whole family
/// until the file was deleted by hand. A guard makes the release unconditional, and takes over a lease whose
/// owner is provably dead rather than treating any existing file as an active claim.
pub struct SweepLease {
    path: PathBuf,
}

impl SweepLease {
    /// Claim the lease, or take over one whose recorded pid is no longer running.
    ///
    /// The pid inside the file is the only evidence of who owns it, so a lease we cannot parse is kept as held:
    /// guessing here would let two sweeps mutate one tree at once, which is the failure the lease exists to
    /// prevent and is much worse than a sweep that has to be started again.
    pub fn acquire(path: &Path, label: &str) -> Result<Self, String> {
        fs::create_dir_all(path.parent().expect("lease has a parent dir"))
            .map_err(|e| e.to_string())?;
        let write = |me: &Path| -> Result<(), std::io::Error> {
            use std::io::Write;
            let mut f = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(me)?;
            f.write_all(format!("pid {} {label} sweep\n", std::process::id()).as_bytes())
        };
        match write(path) {
            Ok(()) => {
                return Ok(Self {
                    path: path.to_path_buf(),
                });
            }
            Err(e) if e.kind() != std::io::ErrorKind::AlreadyExists => {
                return Err(format!("cannot claim the {label} sweep lease: {e}"));
            }
            Err(_) => {}
        }
        let owner = fs::read_to_string(path).ok().and_then(|t| {
            t.split_whitespace()
                .nth(1)
                .and_then(|p| p.parse::<u32>().ok())
        });
        match owner {
            Some(pid) if pid != 0 && !process_alive(pid) => {
                eprintln!("lease {label}: pid {pid} is dead, taking over the sweep lock");
                let _ = fs::remove_file(path);
                write(path).map_err(|e| format!("cannot reclaim a dead sweep's lease: {e}"))?;
                Ok(Self {
                    path: path.to_path_buf(),
                })
            }
            Some(pid) => Err(format!("pid {pid} holds the {label} sweep lease")),
            None => Err(format!(
                "{path:?} exists with no parsable owner pid; refusing to take it, because a second sweep \
                 against one tree is worse than a sweep that must be restarted"
            )),
        }
    }

    /// The path, for tests that assert on the release.
    pub fn path(&self) -> &Path {
        &self.path
    }
}

impl Drop for SweepLease {
    fn drop(&mut self) {
        // Only remove our own lease: a sweep that timed out and was reaped may have had its file replaced.
        if let Ok(t) = fs::read_to_string(&self.path)
            && t.contains(&format!("pid {} ", std::process::id()))
        {
            let _ = fs::remove_file(&self.path);
        }
    }
}

/// Whether a pid exists. `/proc` is the check on this Linux-only target; a missing entry is treated as dead.
fn process_alive(pid: u32) -> bool {
    std::path::Path::new(&format!("/proc/{pid}")).exists()
}

/// One file held for mutation, with its original bytes and a `Drop` that puts them back.
pub struct FileGuard {
    path: PathBuf,
    original: Vec<u8>,
    state: GuardState,
}

impl FileGuard {
    /// Read the file and remember its exact bytes.
    pub fn capture(path: &Path) -> Result<Self, EngineError> {
        Self::capture_with(path, GuardState::new())
    }

    /// Capture under a state handle the caller already owns, so several files can report one verdict. A sweep needs
    /// this: with a per-file state, `Session`'s aggregate could never see a guard's verified restore, and every
    /// report would claim the tree was left dirty.
    pub fn capture_with(path: &Path, state: GuardState) -> Result<Self, EngineError> {
        let original = fs::read(path).map_err(|e| EngineError::io(path, "read", e))?;
        Ok(Self {
            path: path.to_path_buf(),
            original,
            state,
        })
    }

    /// The captured bytes as text, without touching the disk.
    pub fn base_text(&self) -> Result<String, EngineError> {
        String::from_utf8(self.original.clone()).map_err(|e| EngineError::Io {
            path: self.path.clone(),
            action: "decode",
            detail: e.to_string(),
        })
    }

    /// Write mutated text. Failures are returned, never swallowed.
    pub fn write(&mut self, text: &str) -> Result<(), EngineError> {
        fs::write(&self.path, text).map_err(|e| EngineError::io(&self.path, "write", e))
    }

    /// Put the original bytes back now. The guard stays armed, so a later failure still restores on drop.
    pub fn restore(&mut self) -> Result<(), EngineError> {
        fs::write(&self.path, &self.original)
            .map_err(|e| EngineError::io(&self.path, "restore", e))?;
        match fs::read(&self.path) {
            Ok(now) if now == self.original => {
                self.state.mark_verified();
                Ok(())
            }
            Ok(_) => {
                self.state.record_failure(format!(
                    "{} changed under the harness: restored bytes differ from the originals",
                    self.path.display()
                ));
                Err(EngineError::Io {
                    path: self.path.clone(),
                    action: "verify restore",
                    detail: "restored bytes differ from the originals".to_string(),
                })
            }
            Err(e) => Err(EngineError::io(&self.path, "verify restore", e)),
        }
    }

    /// Whether the file on disk equals the captured bytes. Re-reads, so it also catches a concurrent writer.
    pub fn is_clean(&self) -> bool {
        match fs::read(&self.path) {
            Ok(now) => now == self.original,
            Err(_) => false,
        }
    }

    /// The path this guard owns.
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Handle to this file's restoration verdict.
    pub fn state(&self) -> GuardState {
        self.state.clone()
    }
}

impl Drop for FileGuard {
    fn drop(&mut self) {
        let result = fs::write(&self.path, &self.original)
            .map_err(|e| format!("restore of {} failed: {e}", self.path.display()))
            .and_then(|_| match fs::read(&self.path) {
                Ok(now) if now == self.original => Ok(()),
                Ok(_) => Err(format!(
                    "{} changed under the harness: restored bytes differ from the originals",
                    self.path.display()
                )),
                Err(e) => Err(format!(
                    "cannot re-read {} after restore: {e}",
                    self.path.display()
                )),
            });
        match result {
            Ok(()) => self.state.mark_verified(),
            Err(msg) => self.state.record_failure(msg),
        }
    }
}

/// Every file a sweep can touch, captured together, restored together.
pub struct Session {
    /// Round file index for each guard, so a narrowed view that skips a file still addresses guards correctly.
    idxs: Vec<usize>,
    guards: Vec<FileGuard>,
    /// Base text per file, captured before any mutation.
    texts: Vec<String>,
    state: GuardState,
    /// Files touched, for the report's notes.
    touched: BTreeSet<usize>,
}

impl Session {
    /// Capture the files a view touches. Fails if any is unreadable, which means the round cannot see its own
    /// input and has therefore measured nothing.
    pub fn open(view: &RoundView<'_>, root: &Path) -> Result<Self, EngineError> {
        let mut guards = Vec::new();
        let mut idxs = Vec::new();
        let agg = GuardState::new();
        for idx in view.used_files() {
            idxs.push(idx);
            guards.push(FileGuard::capture_with(
                &view.round.path(root, idx),
                agg.clone(),
            )?);
        }
        let mut texts = Vec::new();
        for g in &guards {
            texts.push(g.base_text()?);
        }
        Ok(Self {
            idxs,
            guards,
            texts,
            state: agg,
            touched: BTreeSet::new(),
        })
    }

    /// Base (unmutated) text of file index `idx`.
    pub fn base_text(&self, idx: usize) -> &str {
        &self.texts[self.position(idx)]
    }

    fn position(&self, file_idx: usize) -> usize {
        self.idxs
            .iter()
            .position(|i| *i == file_idx)
            .expect("a session only addresses files the view uses")
    }

    /// The verification handle: readable after the session is dropped.
    pub fn state(&self) -> GuardState {
        self.state.clone()
    }

    /// Whether every captured file is currently byte-identical to its original.
    pub fn is_clean(&self) -> bool {
        self.guards.iter().all(|g| g.is_clean())
    }

    /// Files this sweep wrote to.
    pub fn touched(&self) -> Vec<usize> {
        self.touched.iter().copied().collect()
    }

    /// Write a mutated file, remembering that it was touched.
    pub fn write(&mut self, file_idx: usize, text: &str) -> Result<(), EngineError> {
        let pos = self.position(file_idx);
        self.guards[pos].write(text)?;
        self.touched.insert(file_idx);
        Ok(())
    }

    /// Restore one file now.
    pub fn restore(&mut self, file_idx: usize) -> Result<(), EngineError> {
        let pos = self.position(file_idx);
        self.guards[pos].restore()
    }
}

/// Restore in reverse capture order, so a derived patch (a test file) goes back before the file it reads.
/// Byte-level verification is each `FileGuard`'s own `Drop` job, because trusting the write return code is not
/// the same question as the tree being clean; the session only records outright restore failures, and callers
/// ask `is_clean`.
impl Drop for Session {
    fn drop(&mut self) {
        for g in self.guards.iter_mut().rev() {
            if let Err(e) = g.restore()
                && let Ok(mut s) = self.state.inner.lock()
            {
                s.failures.push(e.to_string());
            }
        }
    }
}

// ---------------------------------------------------------------------------
// Running the battery
// ---------------------------------------------------------------------------

/// How to invoke the battery. The program is plain `cargo`, and `FIBMALLOC_MUTATE_CMD` can still select a
/// wrapper. No shell is involved: the program is spawned directly, so the harness cannot execute a `.sh` script
/// or a script of any kind even by accident.
#[derive(Debug, Clone)]
pub struct Runner {
    /// Program name.
    pub program: String,
    /// Package to test.
    pub pkg: String,
    /// Whether to pass `--lib`.
    pub lib: bool,
    /// Pass-through build arguments, e.g. `--all-features`.
    pub extra: Vec<String>,
}

impl Default for Runner {
    fn default() -> Self {
        Self {
            program: std::env::var("FIBMALLOC_MUTATE_CMD").unwrap_or_else(|_| "cargo".to_string()),
            pkg: "fibmalloc-core".to_string(),
            lib: true,
            extra: profile_args(&profile_from_env()),
        }
    }
}

impl Runner {
    /// The profile this Runner compiles the battery under, read back from `extra` so it can never disagree
    /// with what `args` will actually spawn. `test(dev)` is cargo's default `test` profile (which inherits
    /// `dev`), i.e. what every sweep in this repo has been measured under unless the note says otherwise.
    pub fn profile(&self) -> &str {
        if self.extra.iter().any(|a| a == "--release") {
            return "release";
        }
        if let Some(pos) = self.extra.iter().position(|a| a == "--profile")
            && let Some(name) = self.extra.get(pos + 1)
        {
            return name.as_str();
        }
        "test(dev)"
    }

    /// Name one test target, keeping whatever build arguments the Runner already carries.
    ///
    /// Build flags live in `extra`, so a round that names its target has to write that field too. Doing it with
    /// a struct literal *replaces* it and silently drops whatever was there, which is how a profile or an
    /// instrumentation flag disappears: the sweep then runs a build that does not match the label its report
    /// prints, and nothing fails. Pushing is the correct shape (`scenario_only` does it) and this makes it the
    /// easy one, so naming a target cannot cost a flag.
    pub fn with_target(mut self, target: &str) -> Self {
        self.extra.push("--test".to_string());
        self.extra.push(target.to_string());
        self
    }

    /// Build the argument vector. Exposed so a test can assert the shape without running anything.
    pub fn args(&self, filters: &[String]) -> Vec<String> {
        let mut a = vec!["test".to_string(), "-p".to_string(), self.pkg.clone()];
        if self.lib {
            a.push("--lib".to_string());
        }
        a.extend(self.extra.iter().cloned());
        if !filters.is_empty() {
            a.push("--".to_string());
            a.extend(filters.iter().cloned());
        }
        a
    }

    /// Run the battery, returning combined stdout and stderr.
    pub fn run(&self, root: &Path, filters: &[String]) -> Result<String, EngineError> {
        let out = Command::new(&self.program)
            .args(self.args(filters))
            .current_dir(root)
            .output()
            .map_err(|e| EngineError::Spawn {
                program: self.program.clone(),
                detail: e.to_string(),
            })?;
        let mut text = String::from_utf8_lossy(&out.stdout).to_string();
        text.push_str(&String::from_utf8_lossy(&out.stderr));
        Ok(text)
    }

    /// Run the battery with a wall-clock bound on the child, returning combined output plus whether the bound
    /// was hit.
    ///
    /// `run` uses `Command::output()`, which blocks until the child exits, so a mutant that turns a bounded
    /// loop into an unbounded one wedges an entire sweep rather than reporting. That hazard is real enough to
    /// have been written up as a scope limitation before (`mutate_rounds_prewarm.rs`: an infinite-loop mutant
    /// is excluded from that round because `Runner::run` has no timeout and no kill), and it is the reason an
    /// mpsc round cannot be swept at all by a plain `run` - `push`'s retry loop and `drain_snapshot`'s spin
    /// budget both sit one edited constant away from a very long wait.
    ///
    /// # How the bound is enforced
    ///
    /// The child is placed in its own process group before it is spawned, and on timeout the *group* is killed
    /// (`SIGKILL` to process id 0 of that group), not just the direct child. That distinction is the whole
    /// point: `cargo test` spawns a `rustc` farm and then the test binary, and killing only cargo leaves the
    /// hung test binary running on the board forever, which on this machine means a runaway process competing
    /// with the koji web server. `process_group(0)` makes the child a group leader, so the group id equals the
    /// child pid and one signal reaches the whole tree.
    ///
    /// # Why a thread is involved
    ///
    /// `Child::wait` has no timeout, so the bound is carried by the pipe readers instead: their channel receive
    /// *is* the wait. If stdout's EOF does not arrive before `limit`, the child is still running.
    ///
    /// # Failure modes this does not paper over
    ///
    /// On timeout this returns whatever the pipes yielded plus `true`; it does not invent a verdict. A child
    /// that wrote nothing before it was killed still reaches `classify_output`'s "no test result and no compile
    /// error parsed" branch and is graded `Invalid`, i.e. a visible bad row rather than a survivor. A mutant
    /// killed by its own infinite loop therefore reports, and reports as measured-nothing, which is the honest
    /// reading: the bound proves the process did not finish, not that a test failed.
    ///
    /// The one output shape that would read wrong is a *complete* run whose stdout reached EOF at the same
    /// moment the bound expired; the caller then sees `false` and grades the text on its contents, which is
    /// what it would have done anyway. A truncated run is the case where the flag matters, and a truncated
    /// run has no `test result:` line to sum.
    ///
    /// Killing the group can race a child that is mid-`waitpid`, so a non-zero or signal exit after the kill is
    /// expected and is not an error here: the caller decides what the run means from the text.
    pub fn run_timeout(
        &self,
        root: &Path,
        filters: &[String],
        limit: std::time::Duration,
    ) -> Result<(String, bool), EngineError> {
        run_capped(&self.program, &self.args(filters), root, limit)
    }
}

/// Spawn `program args` in `root` and read it under a wall-clock bound, in its own process group.
///
/// Split out of `Runner::run_timeout` so the group-kill claim is testable without a cargo build: a check can
/// point this at a shell that backgrounds a sleeper and then `exec`s, and confirm the grandchild dies too. That
/// is the property which keeps a hung mutant from leaving a runaway test binary on a board that also serves
/// koji, and it is exactly the property a `Runner` method cannot demonstrate without paying a build per run.
///
/// Returns combined stdout and stderr plus whether the bound was hit.
pub fn run_capped(
    program: &str,
    args: &[String],
    root: &Path,
    limit: std::time::Duration,
) -> Result<(String, bool), EngineError> {
    use std::os::unix::process::CommandExt;

    let mut cmd = Command::new(program);
    cmd.args(args)
        .current_dir(root)
        // stdout/stderr are taken by the child, so a test binary that blocks on a full pipe cannot wedge
        // the sweep on the pipe either: the reader threads below drain both continuously.
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::piped());
    // New process group, so the tree is killable as a unit. `CommandExt::process_group` is safe in this
    // toolchain (it replaced the older unsafe `process_group` setter), so no `unsafe` block is warranted.
    cmd.process_group(0);
    let mut child = cmd.spawn().map_err(|e| EngineError::Spawn {
        program: program.to_string(),
        detail: e.to_string(),
    })?;
    let stdout = child.stdout.take().expect("stdout piped");
    let stderr = child.stderr.take().expect("stderr piped");
    // Read both pipes off-thread: a child that fills the 64 KiB pipe buffer stops writing and waits, and a
    // caller that only reads after `wait` would be waiting on a child waiting on a full pipe. One thread per
    // pipe, so a chatty stderr cannot stall stdout and vice versa. The stdout channel is also the completion
    // signal: its EOF means every process holding the write end has exited (cargo passes it to its `rustc`
    // children and to the test binary), so it is a stronger "the run is over" marker than the direct child's
    // own status.
    let (otx, orx) = std::sync::mpsc::channel::<Vec<u8>>();
    let (etx, erx) = std::sync::mpsc::channel::<Vec<u8>>();
    std::thread::spawn(move || {
        use std::io::Read;
        let mut buf = Vec::new();
        let mut stdout = stdout;
        let _ = stdout.read_to_end(&mut buf);
        let _ = otx.send(buf);
    });
    std::thread::spawn(move || {
        use std::io::Read;
        let mut buf = Vec::new();
        let mut stderr = stderr;
        let _ = stderr.read_to_end(&mut buf);
        let _ = etx.send(buf);
    });
    // After the child is gone the readers see EOF almost at once, so this bound only has to cover the
    // wakeup, not the run.
    let settle = std::time::Duration::from_secs(10);
    let collect =
        |rx: &std::sync::mpsc::Receiver<Vec<u8>>| rx.recv_timeout(settle).unwrap_or_default();
    match orx.recv_timeout(limit) {
        // stdout reached EOF, so the child is on its way out: reap it, then take whatever stderr has.
        Ok(out) => {
            let _ = child.wait();
            let err = collect(&erx);
            let mut text = String::from_utf8_lossy(&out).to_string();
            text.push_str(&String::from_utf8_lossy(&err));
            Ok((text, false))
        }
        // The bound was hit with stdout still open. Kill the group, reap, and keep the partial output.
        Err(_) => {
            kill_process_group(child.id());
            let _ = child.wait();
            let out = collect(&orx);
            let err = collect(&erx);
            let mut text = String::from_utf8_lossy(&out).to_string();
            text.push_str(&String::from_utf8_lossy(&err));
            Ok((text, true))
        }
    }
}

/// Send `SIGKILL` to the whole process group led by `pgid`.
///
/// Best-effort by design: the group may already be gone (a mutant that aborts quickly), and `ESRCH` in that
/// case is not a harness failure. The caller has already decided the run timed out from the missing output.
fn kill_process_group(pgid: u32) {
    // `killpg(2)` takes a pid_t; a u32 pid above isize::MAX cannot occur for a real process id.
    let pgid = pgid as i32;
    // SAFETY: `killpg` on our own spawned child's group. The group id equals the child's pid because the
    // child was made a group leader via `process_group(0)`, so this reaches only processes this sweep started.
    unsafe {
        libc::killpg(pgid, libc::SIGKILL);
    }
}

/// A test backend. Injecting it lets a battery test drive the whole write/run/classify/restore loop with canned
/// output, which is how the loop's mechanics get proven without paying one rebuild per mutant.
pub trait Backend {
    /// Run the filters and return combined output.
    fn run(&mut self, root: &Path, filters: &[String]) -> Result<String, EngineError>;

    /// Run the filters under a wall-clock bound, returning combined output plus whether the bound was hit.
    ///
    /// The default delegates to `run` and reports the bound as never hit, i.e. it does not enforce anything. That
    /// is safe only because callers must ask `bounds_runs` first: `sweep` refuses to run a bounded round on a
    /// backend that cannot bound, rather than letting a fixture silently pretend a hang was measured. Overriding
    /// both methods is what makes a sweep hang-safe, which is what `Runner` does via `Runner::run_timeout`.
    fn run_bound(
        &mut self,
        root: &Path,
        filters: &[String],
        _bound: RunBound,
    ) -> Result<(String, bool), EngineError> {
        self.run(root, filters).map(|o| (o, false))
    }

    /// Whether `run_bound` really enforces its bound. A scripted or external backend that answers `false` gets
    /// unbounded runs, and a sweep that was asked for a timeout reports that plainly instead of grading a hung
    /// child on partial output.
    fn bounds_runs(&self) -> bool {
        false
    }

    /// Which build profile this backend compiles the battery under, or `None` when the backend does not say.
    /// The reason this is part of the report rather than left in the caller's shell is that an `[equiv]` label
    /// (`Labels::equiv`) and a "this kill is profile-conditional" annotation are both claims about one
    /// profile, as the header of this module and the doc on `Labels::equiv` already say. A recorded sweep
    /// number that does not name its profile cannot be reproduced or re-checked. A scripted fixture answers
    /// `None`, which keeps the canned-output suites in the original summary shape.
    fn profile_note(&self) -> Option<String> {
        None
    }
}

impl Backend for Runner {
    fn run(&mut self, root: &Path, filters: &[String]) -> Result<String, EngineError> {
        Runner::run(self, root, filters)
    }

    fn run_bound(
        &mut self,
        root: &Path,
        filters: &[String],
        bound: RunBound,
    ) -> Result<(String, bool), EngineError> {
        match bound {
            RunBound::None => Runner::run(self, root, filters).map(|o| (o, false)),
            RunBound::Seconds(secs) => {
                Runner::run_timeout(self, root, filters, std::time::Duration::from_secs(secs))
            }
        }
    }

    fn bounds_runs(&self) -> bool {
        true
    }

    fn profile_note(&self) -> Option<String> {
        Some(self.profile().to_string())
    }
}

/// What one mutant's run produced.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Status {
    /// Tests ran and at least one failed, or the process died mid-run.
    KilledRuntime,
    /// The edit does not typecheck and was labelled `[compile]`: the port cannot express the mistake.
    KilledCompile,
    /// Compile failed inside the test file's const-evaluated positions.
    KilledConst,
    /// Compile failed in the library because the mutant body cannot run in a `const fn`.
    KilledNotConst,
    /// The edit was labelled `[hangs]` and the run was killed for exceeding the sweep's wall-clock bound: the
    /// battery could not get past the missing guard, so the progress property that guard provides is dead. This is
    /// a detection, not a harness defect, which is why it is a kill bucket and not a `TimedOut` row.
    ///
    /// The distinction from `TimedOut` is deliberate and is the whole point of the status: `TimedOut` says a
    /// mutant stopped for a reason nobody predicted and must keep refusing a clean verdict, while `KilledHang`
    /// says the table asked in advance whether the run would ever return. Collapsing them would let a table
    /// launder an unexplained hang into a kill, so the label has to be on the mutant *before* the sweep runs.
    KilledHang,
    /// Compiled and passed.
    Survived,
    /// Not applicable, or the run measured nothing.
    Invalid,
    /// The run hit the sweep's wall-clock bound (`SweepOptions::timeout_secs`) and was killed for it. Distinct
    /// from `Invalid`: an invalid row means the harness could not judge the output, whereas this one states
    /// exactly what happened - the mutant did not finish. Conflating them would hide a hang inside the same
    /// bucket as a malformed edit, and a hang is the finding, not a harness defect.
    TimedOut,
    /// The only tests this mutant failed were already failing on the unmutated tree, so the run measured nothing
    /// about the mutant. Distinct from `Survived`: a survivor is evidence the battery missed the edit, whereas a
    /// masked row is evidence the baseline was broken, and grading the two alike would let a red test suite make
    /// a mutant look innocent.
    Masked,
}

impl Status {
    /// Whether this counts toward `killed`.
    pub fn is_kill(self) -> bool {
        matches!(
            self,
            Status::KilledRuntime
                | Status::KilledCompile
                | Status::KilledConst
                | Status::KilledNotConst
                | Status::KilledHang
        )
    }

    /// Column label, matching the retired harnesses so old and new numbers can be read side by side.
    pub fn label(self) -> &'static str {
        match self {
            Status::KilledRuntime => "KILLED-RUNTIME",
            Status::KilledCompile => "KILLED-COMPILE",
            Status::KilledConst => "KILLED-CONST",
            Status::KilledNotConst => "KILLED-NOTCONST",
            Status::KilledHang => "KILLED-HANG",
            Status::Survived => "SURVIVED",
            Status::Invalid => "BAD-MUT",
            Status::TimedOut => "TIMED-OUT",
            Status::Masked => "MASKED",
        }
    }
}

impl fmt::Display for Status {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

fn test_result_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r###"(?m)^test result:\s*\S*\s*(\d+) passed;\s*(\d+) failed"###)
            .expect("test result regex is valid")
    })
}

/// A rustc error code, in the one form cargo writes: `error[E0499]`.
fn error_code_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| Regex::new(r###"(?m)^error\[E(\d{4})\]"###).expect("error code regex"))
}

/// The file a diagnostic points at, in cargo's `--> path.rs:12:3` form. An empty result here is what routes a
/// `Classify::ConstAware` row to "no diagnostic file parsed", so the pattern has to match every file the
/// crate-under-test can name in a diagnostic.
fn diag_file_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r###"(?:-->\s+)(?:\S*/)?([\w.-]+\.rs)"###)
            .expect("diagnostic file regex is valid")
    })
}

fn crash_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r###"(?m)(panicked at |^signal: |SIGSEGV|SIGABRT|core dumped|test failed)"###)
            .expect("crash regex is valid")
    })
}

/// The markers cargo writes when a build fails: `error: could not compile ...`, plus the leading `error` of
/// any other fatal it prints before that summary.
///
/// This used to carry a third alternative, `Failed to compile`, which was the build wrapper `Runner::default`
/// used to name: `bb76ad0` added it after a RESIZE sweep filed a real borrow-check kill as BAD-MUT, and
/// `5eede9e` finished the conversion to plain cargo, which made the program string `cargo` and left the
/// alternative matching nothing in this repo. Every recorded sweep now on disk says `runner: cargo test ...`,
/// so the pattern matches cargo alone. A future `FIBMALLOC_MUTATE_CMD` wrapper needs a real fixture taken from
/// its own output before another alternative is added here, rather than a remembered one.
///
/// Keeping both alternatives is deliberate redundancy, and it was measured: dropping `could not compile` from
/// the pattern leaves the whole engine and resize suite green, because cargo's banner is always written
/// `error: could not compile`, which the `^error` alternative already matches. The two spell the same fact
/// twice so a future change to one of cargo's phrasings still trips the other.
fn compile_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r###"(?m)(could not compile|^error)"###).expect("compile failure regex is valid")
    })
}

/// libtest's failure line, tolerant of the annotation slot.
///
/// The shape is `test NAME ... STATUS`, but for a test carrying `#[should_panic]` libtest inserts an annotation
/// between the name and the dots: `test NAME - should panic ... FAILED`. A pattern anchored on `NAME ...` skips
/// those. Two consequences, of different weight. The visible one is a row whose count and name list disagree:
/// `failing_tests` supplies the names while the count comes from summing `test result:` lines, so the same mutant
/// reads `30 test(s) failed` followed by 29 names. Measured on `arena.rs` with `owner guard always refuses`
/// reproduced by hand: the summary says `30 failed`, the old pattern found 29, and the one it dropped is
/// `release_refuses_a_cache_bin_outside_the_array`, whose attribute is `#[cfg_attr(debug_assertions,
/// should_panic)]`, so it fails in dev only. That is exactly where the two recorded rows disagreed and the release
/// rows agreed with themselves.
///
/// The second consequence needs a dirty baseline to bite, because `mask_against_baseline` returns early when
/// `failing` is empty. If the tree already fails a plain test and a mutant additionally fails only an annotated
/// one, the annotated failure is absent from `fresh`, `fresh` comes back empty once the plain name is covered, and
/// the row is graded MASKED, which `is_kill` does not count. An annotated test is invisible on both sides, since
/// `read_baseline` uses this same function, so it can neither be credited to a mutant nor recorded as pre-existing.
/// Neither sweep that produced the recorded numbers was hit by it: both baselines ran clean (`baseline: SURVIVED
/// (tests ran, 58 ok)`) and neither log contains a MASKED row, so the damage was confined to two detail strings.
///
/// The slot is matched up to a newline, not a dot, so annotation text containing a period cannot reintroduce the
/// blind spot. Measured rather than assumed: the corpus logs show ` - should panic` as the only annotation before
/// the dots, and a scratch probe showed `#[ignore]` does not use that slot at all. It prints
/// `test NAME ... ignored, reason. with a period`, with the reason after the status, and an ignored test cannot
/// fail, so no FAILED line carries it (forcing them with `--include-ignored` runs them as plain tests). The captured
/// name stays bare because `mask_against_baseline` compares names against the baseline list by equality.
fn failed_line_re() -> &'static Regex {
    static R: OnceLock<Regex> = OnceLock::new();
    R.get_or_init(|| {
        Regex::new(r###"(?m)^test (\S+)(?: - [^\n]+?)? \.\.\. FAILED"###)
            .expect("failed test regex is valid")
    })
}

/// The test names a run reported as failing, so a report can say *which* assertion bit.
///
/// Names only, without the annotation, so a name collected here compares equal to the same name collected from
/// the baseline run and `Baseline::covers` matches on string equality.
pub fn failing_tests(out: &str) -> Vec<String> {
    failed_line_re()
        .captures_iter(out)
        .map(|c| c[1].to_string())
        .collect()
}

/// Turn libtest or cargo output into a verdict.
///
/// The order mirrors the retired scripts and matters: a `test result:` line means the tests ran, so
/// its numbers decide. No summary plus a compile error means the edit was illegal, unless it carried the
/// `[compile]` label. No summary plus a crash marker means the mutant killed the process, which is a runtime
/// kill and not an invalid mutant, because "did it compile" is the only question that separates the two.
///
/// One case the original ordering got wrong, measured 2026-12-24 on the release facade sweep: cargo runs several
/// test binaries, stops at the first one that dies, and a binary that dies by crashing prints no `test result:`
/// line of its own. Summing the lines that *did* appear then reported `tests ran, 4 ok` and graded the mutant a
/// survivor, while the same output ended in `error: test failed` plus `process didn't exit successfully` and
/// cargo's own exit status was 101. A run the toolchain declared failed is not a clean run, so those markers are
/// checked before the totals are trusted. The same class already had the opposite direction recorded (a
/// segfaulting mutant classified `BAD-MUT vacuous run` because other targets still printed zero-count summaries);
/// both come from the same mistake, which is reading a partial set of summaries as the whole result.
pub fn classify_output(out: &str, mode: Classify, labels: Labels) -> (Status, String) {
    let summaries: Vec<(u32, u32)> = test_result_re()
        .captures_iter(out)
        .map(|c| (c[1].parse().unwrap_or(0), c[2].parse().unwrap_or(0)))
        .collect();
    if !summaries.is_empty() {
        let passed: u32 = summaries.iter().map(|s| s.0).sum();
        let failed: u32 = summaries.iter().map(|s| s.1).sum();
        if failed > 0 {
            let names = failing_tests(out);
            let detail = if names.is_empty() {
                format!("{failed} test(s) failed, {passed} passed")
            } else {
                format!("{failed} test(s) failed: {}", names.join(", "))
            };
            return (Status::KilledRuntime, detail);
        }
        // A target that died mid-run contributes no summary, so `failed == 0` over the summaries that exist does
        // not mean nothing failed. cargo says so directly, and it says it whether or not any summary was printed.
        if let Some(marker) = aborted_target_marker(out) {
            return (
                Status::KilledRuntime,
                format!(
                    "{passed} passed in the targets that reported, but a test binary failed without a summary ({marker})"
                ),
            );
        }
        if passed == 0 {
            return (
                Status::Invalid,
                "vacuous run: no test matched the filters, so nothing was measured".to_string(),
            );
        }
        return (Status::Survived, format!("tests ran, {passed} ok"));
    }

    let codes: Vec<String> = error_code_re()
        .captures_iter(out)
        .map(|c| format!("error[E{}]", &c[1]))
        .take(2)
        .collect();
    let crashed = crash_re().is_match(out);
    let compile_failed = !codes.is_empty() || compile_re().is_match(out);
    let detail = if codes.is_empty() {
        "compile failure".to_string()
    } else {
        codes.join("; ")
    };

    if mode == Classify::ConstAware && compile_failed {
        // Which file the diagnostics name separates "the const oracle caught it" from "the body cannot be a
        // const fn". Same split as the retired scripts.
        let files: Vec<String> = diag_file_re()
            .captures_iter(out)
            .filter_map(|c| c.get(1).map(|m| m.as_str().to_string()))
            .collect();
        if files.iter().any(|f| f.contains("test")) {
            return (Status::KilledConst, detail);
        }
        if !files.is_empty() {
            return (Status::KilledNotConst, detail);
        }
        return (
            Status::Invalid,
            format!("{detail}; no diagnostic file parsed"),
        );
    }
    if compile_failed {
        if labels.compile {
            return (
                Status::KilledCompile,
                format!("{detail} (type system refuses the edit)"),
            );
        }
        // A crash and a compile error together is ambiguous; the retired scripts resolve it in favour
        // of the crash only when there is no compile error at all, so that ordering is kept. The literal is
        // cargo's build-failure banner and deliberately *not* `compile_re().is_match`: that pattern
        // also matches any line beginning `error`, which a panicking test can print, and using it here would
        // reclassify genuine null-dereference kills as compile failures.
        let build_failed = out.contains("could not compile");
        if crashed && !build_failed && codes.is_empty() {
            return (
                Status::KilledRuntime,
                "test process aborted (null/UB dereference or panic)".to_string(),
            );
        }
        return (Status::Invalid, detail);
    }
    if crashed {
        return (
            Status::KilledRuntime,
            "test process aborted (null/UB dereference or panic)".to_string(),
        );
    }
    (
        Status::Invalid,
        "no test result and no compile error parsed".to_string(),
    )
}

// ---------------------------------------------------------------------------
// Reporting
// ---------------------------------------------------------------------------

/// One mutant's outcome.
#[derive(Debug, Clone)]
pub struct Row {
    /// Mutant name.
    pub name: &'static str,
    /// Scope key.
    pub target: &'static str,
    /// Verdict.
    pub status: Status,
    /// Line the edit landed on, when it landed.
    pub line: Option<usize>,
    /// Mechanism, from the classifier or the applicability check.
    pub detail: String,
    /// `GAP`, `expected`, `UNEXPECTED KILL`, `INVALID EDIT`, `SKIPPED`.
    pub flag: String,
    /// Confirming-pass note, e.g. `runtime alone: KILLED-RUNTIME`.
    pub second: String,
    /// Code evidence from [`crate::witness`]: `code=IDENTICAL`, `code=CHANGED(n/m)`,
    /// `code=INCONCLUSIVE(unmeasured=n)`, or a `code=none(...)` refusal. Empty when the sweep had no
    /// [`SweepOptions::code_scope`], which is the overwhelming majority of rows in every committed report.
    pub code: String,
}

impl fmt::Display for Row {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let mut s = format!("{:<15} {}", self.status.label(), self.name);
        if let Some(l) = self.line {
            s.push_str(&format!(" (line {l})"));
        }
        if !self.detail.is_empty() {
            s.push(' ');
            s.push_str(&self.detail);
        }
        if !self.second.is_empty() {
            s.push_str(&format!(" | {}", self.second));
        }
        // Before the flag, which stays the row's last token as it is in every committed report: a reader scanning
        // old rounds and new ones sees the verdict, then the detail segments, then the marker. The order of
        // authority is unchanged by it - the witness can close a survivor, it cannot overturn a kill - and the
        // behavioural verdict still leads the line.
        if !self.code.is_empty() {
            s.push_str(&format!(" | {}", self.code));
        }
        if !self.flag.is_empty() {
            s.push_str(&format!(" {}", self.flag));
        }
        f.write_str(&s)
    }
}

/// The aggregate a round summary asserts on. Shaped like the old captured-run lines so a number can be
/// compared against a current one: the extent sweep reported `killed=43 survived=9 bad=0 restored=yes` with
/// `equivalences asserted: 9`.
#[derive(Debug, Clone, Default)]
pub struct Report {
    /// Round name.
    pub round: String,
    /// Rows, in application order.
    pub rows: Vec<Row>,
    /// Tests that were already failing on the unmutated tree, so their failure was not credited to any mutant.
    pub pre_existing: Vec<String>,
    /// What the baseline run said, verbatim enough to act on: `clean`, or the classification that made the tree's
    /// own failure visible before any edit was attempted.
    pub baseline_note: String,
    /// Killed, across every kill path.
    pub killed: usize,
    /// Survived.
    pub survived: usize,
    /// Invalid: unappliable edits, unclassified runs, vacuous runs.
    pub invalid: usize,
    /// Mutants whose only failed tests were already failing before the edit, so the run proved nothing.
    pub masked: usize,
    /// Mutants skipped because a file write failed.
    pub skipped: usize,
    /// Runs that hit the sweep's wall-clock bound and were killed, counting the baseline pass as well as mutant
    /// runs. Non-zero means the round was not fully measured on this machine, which is a different finding from
    /// `invalid` (bad edits) and from `masked`.
    pub timed_out: usize,
    /// Mutants labelled [`Labels::hangs`] whose run hit the bound: the deadlock or livelock the edit was written
    /// to produce, observed. These are *verdicts*, not unmeasured rows, so they are counted in `killed` and listed
    /// under `kill paths:` as `KILLED-HANG`. `timed_out` keeps the opposite meaning - an *unlabelled* mutant that
    /// hit the bound, where the round has an ungraded claim in it.
    pub hangs: usize,
    /// Equivalences asserted by this run, i.e. `[equiv]` mutants that survived as labelled.
    pub equivalences: Vec<String>,
    /// `[equiv]` mutants that were killed: the claim no longer holds.
    pub unexpected_kills: Vec<String>,
    /// Survivors with no `[equiv]` label: real gaps in the battery.
    pub gaps: Vec<String>,
    /// Whether every touched file is byte-identical to its original now.
    pub restored: bool,
    /// Mutants in the selection.
    pub total: usize,
    /// Count per bucket.
    pub kill_paths: Vec<(Status, usize)>,
    /// Which build profile the battery ran under, e.g. `test(dev)` or `release`. Empty when the backend does not
    /// say, which is the scripted-fixture case. A verdict is a measurement about one profile, so a recorded
    /// number needs this line to stay checkable.
    pub profile_note: String,
    /// Set when a caller asked for a per-run bound that this backend cannot enforce, so a report never reads as
    /// hang-safe when it is not. Empty in the normal case.
    pub bound_note: String,
}

impl Report {
    /// The profile line, or nothing when the backend was silent about its profile.
    pub fn profile_line(&self) -> String {
        if self.profile_note.is_empty() {
            String::new()
        } else {
            format!("profile: {}", self.profile_note)
        }
    }

    /// The retired harnesses' summary line.
    pub fn summary_line(&self) -> String {
        format!(
            "killed={} survived={} bad={} skipped={} restored={}",
            self.killed,
            self.survived,
            self.invalid,
            self.skipped,
            if self.restored { "yes" } else { "NO" }
        )
    }

    /// The equivalence tally line.
    pub fn equivalence_line(&self) -> String {
        format!("equivalences asserted: {}", self.equivalences.len())
    }

    /// The timeout tally line, printed only when a run was killed for exceeding the bound or a requested bound
    /// could not be enforced. Kept out of `summary_line` because that string is asserted byte-for-byte by the
    /// recorded round harnesses, and a new bucket must not silently change a historical comparison.
    pub fn timeout_line(&self) -> String {
        let mut parts = Vec::new();
        // Printed ahead of `timed_out` because it is a verdict count: a reader scanning this line for trouble
        // must not take expected hang kills for unmeasured rows.
        if self.hangs > 0 {
            parts.push(format!("hangs_killed={}", self.hangs));
        }
        if self.timed_out > 0 {
            parts.push(format!("timed_out={}", self.timed_out));
        }
        if !self.bound_note.is_empty() {
            parts.push(self.bound_note.clone());
        }
        if parts.is_empty() {
            String::new()
        } else {
            parts.join(" ")
        }
    }

    /// Per-bucket counts, in the retired `kill paths:` shape.
    pub fn kill_path_line(&self) -> String {
        format!(
            "kill paths: {}",
            self.kill_paths
                .iter()
                .map(|(k, n)| format!("{k}={n}"))
                .collect::<Vec<_>>()
                .join(" ")
        )
    }

    /// Nothing needing attention.
    pub fn passes(&self) -> bool {
        self.total > 0
            && self.restored
            && self.invalid == 0
            && self.skipped == 0
            && self.gaps.is_empty()
            && self.unexpected_kills.is_empty()
            // A masked mutant was not measured, so a round that masked anything cannot claim a clean result even
            // though nothing survived: the honest reading is "we do not know about these".
            && self.masked == 0
            // Same reasoning for a hung mutant: the bound stopped the run, so that edit was never graded. A round
            // with a hang in it has an unmeasured claim in it, however clean the other rows look.
            && self.timed_out == 0
    }

    /// What the unmutated tree did, which is the number every other verdict in this report depends on. Empty when
    /// no baseline pass ran, so a scripted or `--no-baseline` sweep prints the retired summary shape unchanged.
    pub fn baseline_line(&self) -> String {
        if self.baseline_note.is_empty() {
            String::new()
        } else {
            let mut s = format!("baseline: {}", self.baseline_note);
            if !self.pre_existing.is_empty() {
                s.push_str(&format!(
                    " (pre-existing failures: {})",
                    self.pre_existing.join(", ")
                ));
            }
            if self.masked > 0 {
                s.push_str(&format!(
                    " [{} mutant(s) masked, i.e. not measured]",
                    self.masked
                ));
            }
            s
        }
    }

    /// Full listing: rows, the two summary lines, and anything that needs attention.
    pub fn text(&self) -> String {
        let mut s = String::new();
        for r in &self.rows {
            s.push_str(&r.to_string());
            s.push('\n');
        }
        s.push('\n');
        s.push_str(&self.summary_line());
        s.push('\n');
        s.push_str(&self.equivalence_line());
        s.push('\n');
        let tl = self.timeout_line();
        if !tl.is_empty() {
            s.push_str(&tl);
            s.push('\n');
        }
        s.push_str(&self.kill_path_line());
        s.push('\n');
        let pl = self.profile_line();
        if !pl.is_empty() {
            s.push_str(&pl);
            s.push('\n');
        }
        let bl = self.baseline_line();
        if !bl.is_empty() {
            s.push_str(&bl);
            s.push('\n');
        }
        if !self.gaps.is_empty()
            || !self.unexpected_kills.is_empty()
            || self.invalid > 0
            || self.masked > 0
            || self.timed_out > 0
        {
            s.push_str("needs attention:\n");
            for g in &self.gaps {
                s.push_str(&format!("  GAP {g}\n"));
            }
            for u in &self.unexpected_kills {
                s.push_str(&format!("  UNEXPECTED KILL {u}\n"));
            }
            for r in self.rows.iter().filter(|r| r.status == Status::Masked) {
                s.push_str(&format!("  MASKED {} : {}\n", r.name, r.detail));
            }
            for r in self.rows.iter().filter(|r| r.status == Status::Invalid) {
                s.push_str(&format!("  INVALID {} : {}\n", r.name, r.detail));
            }
            // A hung mutant is listed too: the round was not fully measured, and a reader needs the name to know
            // which claim is missing evidence.
            for r in self.rows.iter().filter(|r| r.status == Status::TimedOut) {
                s.push_str(&format!("  HUNG {} : {}\n", r.name, r.detail));
            }
        }
        if !self.restored {
            s.push_str("SOURCE NOT RESTORED: the tree may be mutated on disk\n");
        }
        s
    }

    /// Count per bucket, exposed so the battery can pin the ordering of the buckets a report prints. `tally`
    /// is the private implementation the sweeps use; the distinction that matters here is that a new status
    /// must land in a known position, because a reader compares `kill paths:` lines across recorded runs.
    pub fn tally_for(rows: &[Row]) -> Vec<(Status, usize)> {
        Self::tally(rows)
    }

    fn tally(rows: &[Row]) -> Vec<(Status, usize)> {
        let mut order = vec![
            Status::KilledRuntime,
            Status::KilledCompile,
            Status::KilledConst,
            Status::KilledNotConst,
            // After the other kill paths and before SURVIVED: `kill paths:` lines are compared across recorded
            // sweeps, so a new bucket joins its group rather than going at the end.
            Status::KilledHang,
            Status::Survived,
            Status::Masked,
            Status::TimedOut,
            Status::Invalid,
        ];
        order.retain(|s| rows.iter().any(|r| &r.status == s));
        order
            .into_iter()
            .map(|s| (s, rows.iter().filter(|r| r.status == s).count()))
            .collect()
    }
}

/// Options for a sweep.
#[derive(Debug, Clone, Default)]
pub struct SweepOptions {
    /// Only sweep these scope keys; empty means all of the round's scopes.
    pub targets: Vec<String>,
    /// Only sweep mutants whose name contains one of these substrings; empty means all.
    pub names: Vec<String>,
    /// Stop after this many mutants per round, so a live probe can be bounded. 0 means no limit.
    pub limit: usize,
    /// Run the battery once on the unmutated tree first, and attribute a failure only to tests that were passing
    /// before the edit. Without this, one broken test in the filtered set makes every mutant of that round look
    /// killed, which is the false-positive version of the defect the retired harnesses were written to prevent.
    /// Off by default because the scripted fixtures want one call per mutant; `options_from_env` turns it on.
    pub baseline: bool,
    /// Wall-clock bound per child run, in seconds.
    ///
    /// The default, `0`, means *derive it*: the sweep times its own baseline run and gives each mutant
    /// [`derive_bound`] that many seconds. Not spawning a child without a deadline used to be the default, and
    /// it is the defect this replaces: one mutant that removes a spin loop's exit condition wedges the whole
    /// sweep with no way to resume, and it is the reason protocol rounds had to keep their most interesting
    /// edits out of the table (see the prewarm round's note on `Runner::run`). Deriving from a run of the same
    /// command on the same tree is what makes the number safe rather than a guess, and the floor plus margins in
    /// [`derive_bound`] are what stop a slow build from reading as a hang.
    ///
    /// A non-zero value is an explicit override and is used verbatim. [`UNBOUNDED`] restores the old
    /// wait-forever behaviour, which is only correct when reproducing a recorded sweep on a tree that cannot
    /// loop.
    pub timeout_secs: u64,
    /// Fingerprints the scoped function bytes of each artifact a run executed, and records the comparison on the
    /// row. Off when empty, because it is the only opt-in part of a sweep: it needs a needle list that only the
    /// round's author knows, and it reads the binary cargo just built.
    ///
    /// What it buys is the one distinction a behavioural verdict cannot make. A survivor says the battery passed;
    /// it does not say the mutant's code differed from the baseline's, which is the difference between an edit the
    /// optimiser folded away (no test could ever have killed it) and an edit that produced different code the suite
    /// slept through. Empty needles or a scope that matches nothing stops the witness with a note rather than
    /// producing a green, and see [`crate::witness`] for why only the identical direction is a finding.
    pub code_scope: Vec<String>,
}

/// `SweepOptions::timeout_secs` value meaning "never kill a child, wait as long as it takes".
///
/// This used to be `0`, which is now the *derived* default. A caller who genuinely wants the old unbounded
/// behaviour - reproducing a recorded sweep byte-for-byte on a tree that cannot hang - has to ask for it by
/// name, because the accidental version of that setting is what let one looping mutant wedge an entire sweep.
pub const UNBOUNDED: u64 = u64::MAX;

/// Smallest bound the derivation will ever choose, in seconds.
///
/// A baseline measured at a few seconds (warm, one test target) cannot by itself justify a bound short enough to
/// cut a mutant run that happens to relink a whole crate, so the floor, not the multiplier, is what protects a
/// fast round from false hangs. Measured on this board: one filtered rebuild-plus-run of `mpsc_test` is ~10s warm.
pub const MIN_BOUND_SECS: u64 = 120;

/// Multiplicative margin applied to the measured baseline when deriving a mutant bound.
pub const BOUND_MARGIN_MULT: u64 = 6;

/// Additive margin applied to the measured baseline when deriving a mutant bound, in seconds.
pub const BOUND_MARGIN_SECS: u64 = 120;

/// Largest bound the derivation will ever choose, in seconds.
///
/// The multiplier is what protects a *warm* round, and a floor already covers a fast one; this protects the
/// opposite case. A baseline measured while the crate has to be rebuilt from scratch can cost tens of minutes on
/// this board, and six times that is a bound so large it no longer guarantees the sweep terminates in a useful
/// session - a hang would have to sit for hours before the engine noticed. A derived value that hits this ceiling
/// is recorded in `bound_note` as capped, so a reader can tell "the baseline was slow" apart from "the bound was
/// tight".
pub const MAX_BOUND_SECS: u64 = 3 * 60 * 60;

/// How much longer a confirmation re-run gets when an *unlabelled* mutant hits a bound the engine derived for
/// itself. A derived bound is an estimate of what normal costs on this tree, so one surprise hit on it does not
/// distinguish a slow relink from an edit that never returns; a single run at this multiple settles it. Bounded
/// by [`BASELINE_CEILING_SECS`] rather than run open-ended, because past that point a confirmation wait costs a
/// sweep as much as no bound at all.
pub const CONFIRM_BOUND_MULT: u64 = 4;

/// Ceiling on the *baseline* run itself, in seconds. The baseline is the one run that cannot be derived from
/// an earlier measurement, so it gets a deliberately generous fixed ceiling: it exists to stop a wedged sweep,
/// not to grade a mutant, and exceeding it means the round is unmeasurable rather than that an edit hung.
pub const BASELINE_CEILING_SECS: u64 = 6 * 60 * 60;

/// Bound used for mutant runs when the sweep has no baseline timing to derive one from, i.e. a live backend
/// plus `SweepOptions::baseline == false`. Deliberately far above any real mutant run rather than tight: with no
/// measurement of what normal costs on this machine, a small number would be a guess that reports slow builds as
/// hangs, and the whole point of the bound is to guarantee a sweep *terminates*, not to make it fast. Recorded in
/// the report's `bound_note` so a reader knows the number was a fallback and not a derivation.
pub const NO_BASELINE_BOUND_SECS: u64 = 4 * 60 * 60;

/// Derive a per-mutant wall-clock bound from how long the unmutated baseline actually took.
///
/// The reason a fixed number is the wrong knob is that the right number is not knowable from outside the run:
/// it depends on the target, the cache state, and how loaded the board is (this machine also serves koji). The
/// baseline is the same command on the same tree one step earlier, so it *is* the measurement of what normal
/// costs here. A mutant run that takes a large multiple of it is not a slow build, it is a loop.
pub fn derive_bound(baseline_secs: u64) -> u64 {
    let scaled = baseline_secs
        .saturating_mul(BOUND_MARGIN_MULT)
        .saturating_add(BOUND_MARGIN_SECS);
    // `clamp` states the order explicitly: the floor protects a warm round from a false hang and the ceiling
    // protects a cold one from a sweep that never terminates.
    scaled.clamp(MIN_BOUND_SECS, MAX_BOUND_SECS)
}

/// How to run one child: unbounded, or bounded and killed on expiry. `Backend::run_timeout` maps this to
/// `Some(Duration)` / `None`, so a scripted backend can count the calls without owning a process.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunBound {
    /// No bound: the call may wait forever, as `run` does.
    None,
    /// Kill the child's process group after this many seconds.
    Seconds(u64),
}

/// What the battery says about the tree before any mutant is applied.
#[derive(Debug, Clone, Default)]
pub struct Baseline {
    /// Tests already failing, so their failure cannot be credited to a mutant.
    pub failing: Vec<String>,
    /// Whether the unmutated tree failed at all: a crash, a vacuous selection, or a failing test.
    pub unclean: bool,
    /// Whether the unmutated run already carried a crash marker. A mutant that introduces a crash must stay a
    /// kill even when the only `... FAILED` line belongs to a pre-existing failure: masking is about named tests,
    /// and silently grading a newly crashing mutant as a survivor is a worse error than over-crediting a kill.
    pub crashed: bool,
    /// Whether the baseline is unusable rather than merely red: the tree does not build, or the round's filters
    /// select no test. No mutant can be measured against such a tree, so the sweep stops instead of printing a
    /// compile kill for every row it runs.
    pub unusable: bool,
    /// Whether the baseline itself was killed for exceeding the sweep's wall-clock bound. The sweep has to be
    /// able to say "this round hung before anything was measured" rather than "this round's edits are bad", and
    /// the row status is the first place a reader looks.
    pub timed_out: bool,
    /// Wall-clock seconds the baseline run took, rounded up. This is the measurement `derive_bound` turns into
    /// the per-mutant bound: the same command on the same tree one step earlier is what "normal" costs on this
    /// machine, which no outside constant can know. Zero when the backend did not run anything.
    pub elapsed_secs: u64,
}

impl Baseline {
    /// Whether `name` was already failing before the mutation.
    pub fn covers(&self, name: &str) -> bool {
        self.failing.iter().any(|f| f == name)
    }

    /// Split a mutant run's failing tests into ones the mutant caused and ones the tree already had.
    fn attribute(&self, names: &[String]) -> (Vec<String>, Vec<String>) {
        let mut fresh = Vec::new();
        let mut masked = Vec::new();
        for n in names {
            if self.covers(n) {
                masked.push(n.clone())
            } else {
                fresh.push(n.clone())
            }
        }
        (fresh, masked)
    }
}

/// Fingerprint the code a run actually executed, from the combined output of that run.
///
/// A witness failure is never an error path out of a sweep: it yields a `code=none(reason)` note on the row and the
/// behavioural verdict stands alone. That asymmetry is deliberate. The only claim the witness can make is to close
/// a survivor as inert, and it cannot overturn a kill, so a missing fingerprint costs evidence and nothing else,
/// while failing the round over it would turn a measurement gap into a fabricated verdict.
fn witness_from_run(out: &str, root: &Path, scope: &Scope) -> Result<Witness, String> {
    let artifacts = crate::witness::artifacts_from_output(out, root);
    if artifacts.is_empty() {
        // A scripted fixture, or a run whose build never got as far as linking, prints no `Running` line. There is
        // no binary to fingerprint, and saying so beats inventing a path by mtime.
        return Err("no artifact path in the run output".to_string());
    }
    Witness::fingerprint_all(&artifacts, scope).map_err(|e| e.to_string())
}

/// Run the battery on the unmutated tree and record what it already fails.
///
/// This exists because the retired harnesses had no such pass and so could not tell a mutant kill from a broken
/// baseline: with one failing test inside a round's filter, every mutant of that round fails the same test, so the
/// round prints `killed=N survived=0` and reads as if the battery were airtight. `whole_refuses_a_rank_past_the_tables`
/// (`arena_test.rs:6224`) was exactly that case: it failed at HEAD in release, so all 44 of the `whole` round's
/// mutants would have been credited to that one red test had the baseline pass been skipped. It is green now - the
/// failure was the `drain_windows` test helper discarding a window without evicting it first, which left a dangling
/// `hot` (see the helper's header at `arena_test.rs:762`), not a defect in the `whole` guard. The baseline pass
/// stays, because the next such case is a matter of *when*, not *if*.
fn read_baseline<B: Backend>(
    backend: &mut B,
    root: &Path,
    filters: &[String],
    round: &Round,
    bound: RunBound,
) -> Result<(Baseline, String, String), String> {
    // Timed because this run doubles as the calibration for every mutant bound in the sweep (see
    // `Baseline::elapsed_secs`). Measured around the call rather than read from the child's own report, since
    // what matters is the wall-clock cost of build-plus-run on this tree at this moment.
    let started = std::time::Instant::now();
    let (out, timed_out) = backend
        .run_bound(root, filters, bound)
        .map_err(|e| e.to_string())?;
    let elapsed_secs = {
        let e = started.elapsed().as_secs();
        // Round up, and never report zero: a scripted fixture whose baseline returns instantly would otherwise
        // derive a bound from a zero measurement, and a bound of 0 is the value that means "derive it again".
        e.max(1)
    };
    let (status, detail) = classify_output(&out, round.classify, Labels::default());
    let failing = failing_tests(&out);
    // A baseline that was killed for running too long is unusable in the strongest sense: the unmutated tree did
    // not finish, so there is no "what was already failing" list to attribute mutants against, and every verdict
    // downstream would rest on truncated output. It also has to be *named*, because "the round timed out before
    // measuring anything" and "the round's edits are all bad" look the same otherwise.
    let (status, detail) = if timed_out {
        (
            Status::TimedOut,
            format!("{} (run bound of {}s hit)", detail, secs_of(bound)),
        )
    } else {
        (status, detail)
    };
    let note = format!("{} ({detail})", status.label());
    let unusable = timed_out
        || matches!(
            status,
            Status::Invalid | Status::KilledCompile | Status::KilledConst | Status::KilledNotConst
        );
    Ok((
        Baseline {
            failing,
            unclean: status != Status::Survived,
            crashed: crash_re().is_match(&out),
            unusable,
            timed_out,
            elapsed_secs,
        },
        note,
        // Handed back so the sweep can fingerprint the artifact this very run executed. The baseline witness has to
        // come from the same pass that produced the "what was already failing" list, or a row would be compared
        // against a build of a different tree.
        out,
    ))
}

/// The bound as a number of seconds, for detail text. `RunBound::None` prints 0, which no caller uses because
/// the timeout branches are only reached when a bound exists.
fn secs_of(bound: RunBound) -> u64 {
    match bound {
        RunBound::None => 0,
        RunBound::Seconds(s) => s,
    }
}

/// The row's code evidence when there is no fingerprint to compare, spelled as a refusal.
///
/// Only produced for a sweep that asked for code evidence: an unconfigured sweep leaves `code` empty so every
/// committed report keeps the shape it has today. A refusal is never a blank, because a blank on a row the reader
/// expected to be measured is indistinguishable from a measurement that found nothing.
fn code_refusal(want: bool, reason: &str) -> String {
    if want {
        format!("code=none({reason})")
    } else {
        String::new()
    }
}

/// Grade a child run that was killed for exceeding the sweep's wall-clock bound.
///
/// `code` is the evidence token, which every caller passes as a refusal here: the run was stopped before it
/// finished, so an artifact named by truncated output would be a fingerprint of a build whose tests never ran.
///
/// The same observation - "this run did not finish" - is two opposite findings depending on what the table
/// predicted, and collapsing them is the failure this splits. A mutant labelled [`Labels::hangs`] exists to
/// remove a protocol edge (a release store on the wrong side of a payload write, a spin loop whose exit
/// condition is deleted); a run that never finishes *is* the proof the claim wanted, so it grades as
/// [`Status::KilledHang`], a kill that closes a row. An unlabelled mutant that hangs is a harness or machine
/// problem: the edit was never graded, so it stays [`Status::TimedOut`] and keeps blocking `passes()`.
///
/// `equiv` is the mutant's own equivalence label: a labelled-equivalent edit that hangs cannot also be a
/// measured equivalence, so the row is flagged for attention the way an unexpected runtime kill is.
fn hang_row(
    m: &Mutant,
    line: usize,
    bound: RunBound,
    out: &str,
    where_: &str,
    code: String,
) -> Row {
    let note = output_tail(out);
    let second = if note.is_empty() {
        "no output before the kill".to_string()
    } else {
        format!("last output: {note}")
    };
    let detail = format!(
        "run bound of {}s hit{where_}; child killed{}",
        secs_of(bound),
        if m.labels.hangs {
            " - expected deadlock/livelock"
        } else {
            ""
        }
    );
    let status = if m.labels.hangs {
        Status::KilledHang
    } else {
        Status::TimedOut
    };
    let flag = if status == Status::KilledHang {
        "KILLED-HANG".to_string()
    } else {
        "HUNG".to_string()
    };
    Row {
        name: m.name,
        target: m.target,
        status,
        line: Some(line),
        detail,
        flag,
        second,
        code,
    }
}

/// Credit a hang row to the report, so the first-pass and retry paths cannot tally it differently.
fn apply_hang_row(report: &mut Report, row: Row, equiv: bool) {
    if row.status == Status::KilledHang {
        report.hangs += 1;
        // A verdict: counted as a kill so `killed=`, `passes()` and the closure tally all see a graded row
        // rather than a missing measurement.
        report.killed += 1;
        if equiv {
            report.unexpected_kills.push(row.name.to_string());
        }
    } else {
        report.timed_out += 1;
    }
    report.rows.push(row);
}

/// Take a pre-existing failure out of a runtime kill's evidence.
///
/// Only the runtime bucket is maskable. A compile or const failure is a property of the edited file rather than a
/// test that happened to be broken, and the baseline compiled, so such a failure is genuinely the mutant's.
///
/// `pub` so the battery can assert the attribution rule directly instead of only through a whole sweep. Returns the
/// verdict plus (newly failing tests, tests that were already failing).
pub fn mask_against_baseline(
    b: &Baseline,
    status: Status,
    out: &str,
) -> (Status, Vec<String>, Vec<String>) {
    if status != Status::KilledRuntime || b.failing.is_empty() {
        return (status, Vec::new(), Vec::new());
    }
    // A crash the baseline did not have is new behaviour regardless of which test lines are present.
    if !b.crashed && crash_re().is_match(out) {
        return (status, Vec::new(), Vec::new());
    }
    let names = failing_tests(out);
    if names.is_empty() {
        // A crash or a summary without test lines cannot be attributed to a named test, so nothing is masked; the
        // caller keeps the kill and the row says the attribution was impossible.
        return (status, Vec::new(), Vec::new());
    }
    let (fresh, masked) = b.attribute(&names);
    if fresh.is_empty() {
        (Status::Masked, fresh, masked)
    } else {
        (status, fresh, masked)
    }
}

/// cargo's own statement that a test binary failed, independent of libtest's summary lines.
///
/// A test binary that dies before libtest can print a summary contributes no `test result:` line at all, so the
/// totals over the lines that *do* exist can read clean while cargo still exits non-zero. These markers are how
/// the run says so. Both are anchored at the start of a line (with cargo's own `Caused by:` indent allowed) so a
/// battery test that prints cargo output as part of its own report cannot manufacture a kill: `mutate_engine_sam.rs`
/// carries fixture strings that contain this wording, and an unanchored match would read such a test's stdout as
/// an aborted target. Build failure is deliberately absent - `could not compile` and `error[E..]` belong to the
/// compile branch below, which has to stay reachable, and cargo compiles every test target before running any of
/// them, so a build failure never leaves summaries behind to confuse the two.
fn aborted_target_marker(out: &str) -> Option<&str> {
    static R: OnceLock<Regex> = OnceLock::new();
    let re = R.get_or_init(|| {
        Regex::new(r###"(?m)^(error: test failed|\s*process didn't exit successfully)"###)
            .expect("aborted target regex is valid")
    });
    re.captures(out)
        .map(|c| c.get(1).expect("group 1 exists").as_str())
}

/// Verify every scope and every anchor against the text on disk, without writing anything.
///
/// This is the fast check, and it is the one that matters day to day: it catches the failure mode the retired
/// harnesses feared most (a stale coordinate that turns a mutant into a no-op and reports a false survivor) for
/// the cost of parsing one file, instead of one rebuild per mutant. Because nothing is written, it is safe to
/// run while other agents are building the crate.
pub fn dry_run(view: &RoundView<'_>, root: &Path) -> Result<Report, EngineError> {
    let round = view.round;
    let mut report = Report {
        round: round.name.to_string(),
        total: view.mutants.len(),
        ..Default::default()
    };
    for t in &view.targets {
        let path = round.path(root, t.file);
        let text = fs::read_to_string(&path).map_err(|e| EngineError::io(&path, "read", e))?;
        let span = t.span(&text)?;
        if span.lines() < 2 {
            return Err(EngineError::Scope {
                target: t.key.to_string(),
                detail: format!("degenerate span of {} line(s)", span.lines()),
            });
        }
        // Parse the declaration as a whole: a wrapped signature does not parse line by line, and rejecting it
        // here would make a real, resolvable scope look like prose. `target_fn_name` uses the same
        // `decl_brace_line` rule the span came from, so the two agree on where the signature ends.
        let name_lines: Vec<String> = text.lines().map(str::to_string).collect();
        let got = target_fn_name(&name_lines, span.start_line - 1);
        let want = last_ident(t.sig);
        let want = if want.is_empty() {
            t.sig.trim_end_matches('(').trim()
        } else {
            &want
        };
        match (got.is_empty(), got == want || t.sig.contains(&got)) {
            (true, _) => {
                return Err(EngineError::Scope {
                    target: t.key.to_string(),
                    detail: "signature line does not parse as an fn".to_string(),
                });
            }
            (false, true) => {}
            (false, false) => {
                return Err(EngineError::Scope {
                    target: t.key.to_string(),
                    detail: format!("span resolves to {got}, not the named function"),
                });
            }
        }
    }
    if let Some(n) = round.neuter {
        let path = round.path(root, n.file);
        let text = fs::read_to_string(&path).map_err(|e| EngineError::io(&path, "read", e))?;
        n.apply(&text).map_err(|detail| EngineError::Anchor {
            mutant: format!("{}:neuter", round.name),
            detail,
        })?;
    }
    for m in &view.mutants {
        let t = match view.target(m.target) {
            Some(t) => t,
            None => {
                push_invalid(
                    &mut report,
                    m.name,
                    m.target,
                    format!("unknown target {:?}", m.target),
                );
                continue;
            }
        };
        let path = round.path(root, t.file);
        let text = fs::read_to_string(&path).map_err(|e| EngineError::io(&path, "read", e))?;
        match apply_mutant(view, &text, m) {
            Ok(a) if a.text == text => push_invalid(
                &mut report,
                m.name,
                m.target,
                "edit produced no change: the mutant is not a mutation".to_string(),
            ),
            Ok(a) => report.rows.push(Row {
                name: m.name,
                target: m.target,
                status: Status::Survived,
                line: Some(a.line),
                detail: format!("applicable, edits {:?}", truncate(&a.before, 60)),
                flag: if m.labels.equiv {
                    "equiv".to_string()
                } else if m.labels.compile {
                    "compile".to_string()
                } else {
                    String::new()
                },
                second: String::new(),
                code: String::new(),
            }),
            Err(d) => push_invalid(&mut report, m.name, m.target, d),
        }
    }
    report.invalid = report
        .rows
        .iter()
        .filter(|r| r.status == Status::Invalid)
        .count();
    report.killed = 0;
    report.survived = report.rows.len() - report.invalid;
    report.equivalences = view
        .mutants
        .iter()
        .filter(|m| m.labels.equiv)
        .map(|m| m.name.to_string())
        .collect();
    report.kill_paths = Report::tally(&report.rows);
    report.restored = true;
    Ok(report)
}

/// The function name a signature line declares, used to check that a scope resolved where it claims to.
///
/// Parsing is what makes this correct for the shapes the catalogue actually holds: `pub(crate) fn evict(...)` has
/// `pub` before its first paren, and `fn sync<'a, T>(&'a self)` has `T` before its first angle bracket, so a
/// positional guess returns the wrong token for both. Prose declares no name and yields an empty string, which makes
/// a scope that resolved onto a comment fail its check instead of matching the function it merely mentions.
pub fn last_ident(sig: &str) -> String {
    parse_fn_sig(sig).map_or_else(String::new, |parsed| parsed.name)
}

fn truncate(s: &str, n: usize) -> String {
    if s.len() <= n {
        s.trim().to_string()
    } else {
        format!("{}...", s[..n].trim_end())
    }
}

fn push_invalid(report: &mut Report, name: &'static str, target: &'static str, detail: String) {
    report.rows.push(Row {
        name,
        target,
        status: Status::Invalid,
        line: None,
        detail,
        flag: "INVALID EDIT".to_string(),
        second: String::new(),
        code: String::new(),
    });
}

/// Whether an unjudgable run looks like the toolchain dying rather than the edit being wrong.
///
/// The signature is measured, not assumed: no `test result:` summary printed *and* no `error[E...]` code
/// anywhere. A real compile failure from a mutation always carries a code (that is what `KILLED-COMPILE` and
/// `KILLED-CONST` rows are built from), so the absence of both means the build was interrupted - the resize
/// round's flake produced a bare `error` line and nothing else, and the same edit compiled clean standalone.
/// Deliberately narrower than "something went wrong": a mutant that aborts at runtime is a legitimate kill in
/// this repo, and a crash is classified before this is ever consulted.
pub fn is_build_flake(out: &str) -> bool {
    !test_result_re().is_match(out) && error_code_re().captures(out).is_none()
}

/// The last few non-empty lines, for preserving what a toolchain said when a run cannot be judged.
fn output_tail(out: &str) -> String {
    out.lines()
        .rev()
        .filter(|l| !l.trim().is_empty())
        .take(3)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .map(|l| l.trim().to_string())
        .collect::<Vec<_>>()
        .join(" | ")
}

/// Run a round for real: for each mutant, write the file, run the selected filters, classify, restore.
///
/// Restoration is owned by `Session`, so a panic inside the backend still leaves the tree clean, and the
/// returned `Report` carries the verified verdict. Failures to write are counted as skips rather than aborting,
/// because a partial sweep is still evidence as long as it says how much of it ran.
pub fn sweep<B: Backend>(
    view: &RoundView<'_>,
    root: &Path,
    opts: &SweepOptions,
    backend: &mut B,
) -> Report {
    let round = view.round;
    let mut report = Report {
        round: round.name.to_string(),
        total: view.mutants.len(),
        // Only a live sweep compiles the battery, so only its report can carry a profile: `dry_run` checks
        // anchors without building, which is why it leaves this field empty.
        profile_note: backend.profile_note().unwrap_or_default(),
        ..Default::default()
    };
    let filters: Vec<String> = round.filters.iter().map(|s| s.to_string()).collect();
    let session = match Session::open(view, root) {
        Ok(s) => s,
        Err(e) => {
            report.invalid = view.mutants.len();
            report.rows.push(Row {
                name: "capture",
                target: round.name,
                status: Status::Invalid,
                line: None,
                detail: e.to_string(),
                flag: "NOT RUN".to_string(),
                second: String::new(),
                code: String::new(),
            });
            report.kill_paths = Report::tally(&report.rows);
            return report;
        }
    };
    let mut session = session;
    let mut ran = 0usize;
    let mut baseline = Baseline::default();
    // A bound is honoured only on a backend that enforces one. Asking a scripted fixture to kill a child it never
    // spawned would report a hang that was never measured, so a caller who set `timeout_secs` on such a backend
    // gets the unbounded path plus a line in the report saying the bound was ignored.
    //
    // Two numbers, because the baseline run has a different job from a mutant run. The baseline measures what
    // normal costs here, so it gets the deliberately loose [`BASELINE_CEILING_SECS`]: exceeding that means the
    // round is unmeasurable, not that an edit hung. Mutants then get a bound derived from that measurement.
    let explicit = opts.timeout_secs != 0 && opts.timeout_secs != UNBOUNDED;
    let calibration_bound = if opts.timeout_secs == UNBOUNDED || !backend.bounds_runs() {
        // Two different reasons, one value: the caller opted out, or this backend cannot enforce a bound at all
        // (and asking it to kill a child it never spawned would invent a hang). The second case is reported in
        // `bound_note` below so a reader can tell them apart.
        RunBound::None
    } else if explicit {
        RunBound::Seconds(opts.timeout_secs)
    } else {
        RunBound::Seconds(BASELINE_CEILING_SECS)
    };
    // The mutant bound, set once the baseline has been timed. Left unbounded until then so a sweep that never
    // reaches a baseline run cannot silently grade mutants against a bound derived from nothing.
    let mut bound = RunBound::None;
    // Whether `bound` came from this sweep's own baseline timing rather than from the caller. This is what makes a
    // surprise timeout re-runnable for confirmation: a derived number is an estimate of cost, so exceeding it is
    // ambiguous between "this edit is slow to build" and "this edit never returns", and one longer run settles
    // it. An explicit `timeout_secs` is a chosen policy, so hitting it is already the answer and there is nothing
    // to confirm.
    let mut bound_derived = false;
    // The reference fingerprint, taken from the baseline pass's own artifact when the round asked for code evidence.
    // `None` means no scope was configured or the baseline could not be fingerprinted, and every row then carries
    // `code=none(...)` rather than a claim.
    let mut base_witness: Option<Witness> = None;
    let code_scope = Scope::new(
        &opts
            .code_scope
            .iter()
            .map(String::as_str)
            .collect::<Vec<_>>(),
    );
    let want_code = !opts.code_scope.is_empty();
    if opts.timeout_secs > 0 && opts.timeout_secs != UNBOUNDED && !backend.bounds_runs() {
        report.bound_note = format!(
            "timeout_secs={} ignored: this backend cannot bound a child run",
            opts.timeout_secs
        );
    }
    // Spans are resolved once against the base text rather than per mutant, both for speed and so a mutant
    // cannot be measured against coordinates a previous mutant shifted.
    let spans: std::collections::HashMap<&'static str, Span> = match view
        .targets
        .iter()
        .map(|t| -> Result<(&'static str, Span), String> {
            let text = session.base_text(t.file);
            let text = text.to_string();
            t.span(&text).map(|s| (t.key, s)).map_err(|e| e.to_string())
        })
        .collect::<Result<Vec<_>, _>>()
    {
        Ok(v) => v.into_iter().collect(),
        Err(e) => {
            report.invalid = view.mutants.len();
            report.rows.push(Row {
                name: "scope",
                target: round.name,
                status: Status::Invalid,
                line: None,
                detail: e,
                flag: "NOT RUN".to_string(),
                second: String::new(),
                code: String::new(),
            });
            // Nothing was written, but the report still has to say whether the tree is clean, because a caller
            // that checks `restored` would otherwise see the default `false` and hunt for a leak that never
            // happened — or, worse, a caller that ignored it would miss a real one.
            let clean = session.is_clean();
            drop(session);
            report.restored = clean;
            report.kill_paths = Report::tally(&report.rows);
            return report;
        }
    };

    // Measure the tree before touching it. Every status the round can print depends on this one number: a test
    // that already fails would otherwise be credited to each mutant in turn, and a round whose baseline cannot
    // even build or select nothing has no battery to measure against.
    if opts.baseline {
        match read_baseline(backend, root, &filters, round, calibration_bound) {
            Ok((b, note, _bout)) if b.unusable => {
                // The tree cannot build, or the filters selected nothing. Running mutants would grade each one
                // against a baseline that never worked, so the round reports one row and stops. The baseline's own
                // output is discarded rather than fingerprinted: an unusable run has no build to be a reference
                // for, and a witness taken from it would make every later mutant look changed against nothing.
                report.invalid = view.mutants.len();
                report.baseline_note = note.clone();
                report.pre_existing = b.failing.clone();
                // Counted in the same bucket as a hung mutant so `timeout_line`, the `needs attention:` header,
                // and `passes()` all see it: a round that never got past its baseline is not a measured round.
                if b.timed_out {
                    report.timed_out += 1;
                }
                report.rows.push(Row {
                    name: "baseline",
                    target: round.name,
                    status: if b.timed_out {
                        Status::TimedOut
                    } else {
                        Status::Invalid
                    },
                    line: None,
                    detail: format!("unmutated tree is not measurable: {note}"),
                    flag: "NOT RUN".to_string(),
                    second: String::new(),
                    code: String::new(),
                });
                let clean = session.is_clean();
                drop(session);
                report.restored = clean;
                report.kill_paths = Report::tally(&report.rows);
                return report;
            }
            Ok((b, note, bout)) => {
                report.baseline_note = note;
                // Fingerprint the tree this very pass measured, before any edit exists, so each mutant row is
                // compared against the build its own verdict came from. Appended rather than assigned so a
                // baseline note that already says something is not lost, and never fatal: the behavioural sweep
                // still runs, the rows just carry `code=none(...)`.
                if want_code {
                    match witness_from_run(&bout, root, &code_scope) {
                        Ok(w) => base_witness = Some(w),
                        Err(e) => {
                            report.baseline_note =
                                format!("{}; code witness unavailable: {e}", report.baseline_note)
                        }
                    }
                }
                report.pre_existing = b.failing.clone();
                // The sweep's own calibration: every mutant run from here is bounded by what this baseline took.
                // `UNBOUNDED` opts out even though a timing now exists, and an explicit `timeout_secs` overrides
                // the derivation rather than being second-guessed by it.
                if backend.bounds_runs() {
                    bound = if opts.timeout_secs == UNBOUNDED {
                        RunBound::None
                    } else if explicit {
                        RunBound::Seconds(opts.timeout_secs)
                    } else {
                        RunBound::Seconds(derive_bound(b.elapsed_secs))
                    };
                    bound_derived = !explicit && opts.timeout_secs != UNBOUNDED;
                    if !explicit && opts.timeout_secs != UNBOUNDED {
                        report.bound_note = format!(
                            "bound={}s derived from a baseline run of {}s",
                            secs_of(bound),
                            b.elapsed_secs
                        );
                    }
                }
                baseline = b;
            }
            Err(e) => {
                report.invalid = view.mutants.len();
                report.baseline_note = format!("baseline run failed: {e}");
                report.rows.push(Row {
                    name: "baseline",
                    target: round.name,
                    status: Status::Invalid,
                    line: None,
                    detail: e,
                    flag: "NOT RUN".to_string(),
                    second: String::new(),
                    code: String::new(),
                });
                let clean = session.is_clean();
                drop(session);
                report.restored = clean;
                report.kill_paths = Report::tally(&report.rows);
                return report;
            }
        }
    } else if backend.bounds_runs() && bound == RunBound::None && explicit {
        bound = RunBound::Seconds(opts.timeout_secs);
    } else if backend.bounds_runs() && bound == RunBound::None && opts.timeout_secs != UNBOUNDED {
        // No baseline pass ran, so there is nothing to derive from. Still bounded: a sweep that cannot terminate
        // is the defect this whole change exists to remove, so the fallback is a generous constant plus a note
        // saying the number was not measured.
        bound = RunBound::Seconds(NO_BASELINE_BOUND_SECS);
        report.bound_note = format!(
            "bound={NO_BASELINE_BOUND_SECS}s fallback: no baseline pass to derive from \
             (set SweepOptions::baseline or timeout_secs)"
        );
    }

    for m in &view.mutants {
        if opts.limit != 0 && ran >= opts.limit {
            break;
        }
        if !opts.names.is_empty() && !opts.names.iter().any(|n| m.name.contains(n.as_str())) {
            continue;
        }
        let t = match view.target(m.target) {
            Some(t) => t,
            None => {
                push_invalid(&mut report, m.name, m.target, "unknown target".to_string());
                continue;
            }
        };
        let Some(span) = spans.get(t.key) else {
            push_invalid(
                &mut report,
                m.name,
                m.target,
                "scope unresolved".to_string(),
            );
            continue;
        };
        let base = session.base_text(t.file).to_string();
        let applied = match apply_in_span(&base, *span, m) {
            Ok(a) if a.text == base => {
                push_invalid(
                    &mut report,
                    m.name,
                    m.target,
                    "edit produced no change".to_string(),
                );
                continue;
            }
            Ok(a) => a,
            Err(d) => {
                push_invalid(&mut report, m.name, m.target, d);
                continue;
            }
        };
        if let Err(e) = session.write(t.file, &applied.text) {
            report.skipped += 1;
            report.rows.push(Row {
                name: m.name,
                target: m.target,
                status: Status::Invalid,
                line: Some(applied.line),
                detail: e.to_string(),
                flag: "SKIPPED".to_string(),
                second: String::new(),
                code: String::new(),
            });
            continue;
        }
        ran += 1;
        // Set when the first pass hit a derived bound and a confirmation run finished, recording the bound it
        // exceeded. The shared tail grades the output like any other run; this only annotates the row, so a
        // reader can see the verdict came from a re-run rather than the first attempt.
        let mut confirmed_from: Option<u64> = None;
        // `bound` is `RunBound::None` only when the caller asked for `UNBOUNDED` or this backend says it cannot
        // enforce one; the default is the bound derived from this sweep's own baseline timing.
        let mut out = match backend.run_bound(root, &filters, bound) {
            Ok((o, false)) => o,
            Ok((o, true)) => {
                // The child was killed for exceeding the bound. Grading truncated output through `classify_output`
                // would let a hang read as a survivor whenever some earlier target printed a passing summary, so
                // the bound hit itself is the verdict - which verdict depends on whether the table predicted a
                // hang (see `hang_row`).
                //
                // A surprise hit on a bound the engine derived for itself is ambiguous, though: this board also
                // serves koji, so a mutant that merely triggers an expensive relink can exceed an estimate built
                // from a warm baseline. One confirmation run at a wider bound settles it. The mutated file must
                // stay on disk for that run - restoring first would re-measure the unmutated tree and turn every
                // real hang into a false survivor - so the restore happens on each exit from this arm.
                //
                // An explicit `timeout_secs` is chosen policy rather than an estimate, and a labelled `hangs`
                // mutant already has its expected verdict, so neither case pays for a second child.
                let mut confirmation: Option<String> = None;
                if bound_derived && !m.labels.hangs {
                    let confirm = secs_of(bound)
                        .saturating_mul(CONFIRM_BOUND_MULT)
                        .min(BASELINE_CEILING_SECS);
                    eprintln!(
                        "retry: {} hit the derived {}s bound, confirming once at {}s",
                        m.name,
                        secs_of(bound),
                        confirm
                    );
                    match backend.run_bound(root, &filters, RunBound::Seconds(confirm)) {
                        Ok((o2, false)) => {
                            // Slow, not stuck: keep the confirmation output and let the shared tail grade it.
                            confirmed_from = Some(secs_of(bound));
                            confirmation = Some(o2);
                        }
                        Ok((o2, true)) => {
                            // Hung at the wider bound too, so the original bound was not the problem.
                            let _ = session.restore(t.file);
                            let row = hang_row(
                                m,
                                applied.line,
                                RunBound::Seconds(confirm),
                                &o2,
                                "",
                                // A child killed for exceeding the bound never completed, so the artifact cargo
                                // named in this truncated output belongs to a run whose tests did not finish.
                                // There is no fingerprint worth claiming, and saying so beats a blank.
                                code_refusal(want_code, "run bound hit"),
                            );
                            apply_hang_row(&mut report, row, m.labels.equiv);
                            continue;
                        }
                        Err(e) => {
                            let _ = session.restore(t.file);
                            push_invalid(&mut report, m.name, m.target, e.to_string());
                            continue;
                        }
                    }
                }
                match confirmation {
                    Some(text) => text,
                    None => {
                        let _ = session.restore(t.file);
                        let row = hang_row(
                            m,
                            applied.line,
                            bound,
                            &o,
                            "",
                            code_refusal(want_code, "run bound hit"),
                        );
                        apply_hang_row(&mut report, row, m.labels.equiv);
                        continue;
                    }
                }
            }
            Err(e) => {
                let _ = session.restore(t.file);
                push_invalid(&mut report, m.name, m.target, e.to_string());
                continue;
            }
        };
        let (mut status, mut detail) = classify_output(&out, round.classify, m.labels);
        // One bounded retry, and only for the signature a build flake produces: the run reported no test result
        // *and* carried no `error[E...]` code, which is how a toolchain that died mid-compile looks (measured on
        // the resize round, where the same edit compiled clean standalone and three quiet re-runs then gave
        // bad=0). Without this, a flake is written into a committed report as a permanent invalid mutant with no
        // way for a later reader to tell it apart from an edit that genuinely does not build - and the raw output
        // is discarded, so there is nothing left to adjudicate against. A mutant that aborts at runtime is
        // deliberately NOT retried: that is a legitimate kill in this repo, not a flake.
        if status == Status::Invalid && is_build_flake(&out) {
            eprintln!(
                "retry: {} reported {detail:?} with no test result and no error code, running once more",
                m.name
            );
            if let Ok((o2, retry_hung)) = backend.run_bound(root, &filters, bound) {
                if retry_hung {
                    // The first pass looked like a flake and the retry hung instead. The hang is the finding: an
                    // edit whose rerun does not finish has not been graded by the tests, and reporting the first
                    // pass's "unjudgable" verdict would bury that under a build-failure reading. Graded by the same
                    // `hang_row` rule as a first-pass hang, so a labelled edit is a KILLED-HANG verdict and an
                    // unlabelled one is still an unmeasured row. Kept distinct from the non-`Invalid` branches
                    // below by counting here rather than re-entering the early-continue path, so a hung mutant is
                    // counted exactly once either way.
                    let hang = hang_row(
                        m,
                        applied.line,
                        bound,
                        &o2,
                        " on the retry",
                        code_refusal(want_code, "run bound hit on the retry"),
                    );
                    status = hang.status;
                    detail = format!("{} (first pass reported {detail})", hang.detail);
                    out = o2;
                } else {
                    let (s2, d2) = classify_output(&o2, round.classify, m.labels);
                    if s2 != Status::Invalid {
                        status = s2;
                        detail =
                            format!("{d2} (after one retry: the first pass reported {detail})");
                        out = o2;
                    } else {
                        // Still unjudgable: keep the verdict but preserve what the toolchain actually said.
                        detail = format!("{detail}; raw tail: {}", output_tail(&out));
                    }
                }
            }
        }
        // Fingerprint the code this run executed, while the artifact on disk is still the mutant's. This has to
        // happen before the neuter pass below, because that runs cargo again and the linked binary at the same
        // path becomes the neutered build; fingerprinting after it would compare the wrong code and report a
        // machine claim that never existed. `out` is the text that produced the verdict being recorded, including
        // the retry case, where the first pass was discarded.
        let code = if want_code {
            match witness_from_run(&out, root, &code_scope) {
                Err(e) => format!("code=none({e})"),
                Ok(w) => match &base_witness {
                    None => format!(
                        "code=none(no baseline witness; {} scoped names measured)",
                        w.scoped()
                    ),
                    Some(b) => w.code_token(Some(b)),
                },
            }
        } else {
            String::new()
        };
        // Remove failures the tree already had, then rewrite the row so it states what was actually measured.
        let (masked, fresh, _masked_names) = mask_against_baseline(&baseline, status, &out);
        if masked != status {
            status = masked;
            detail = format!(
                "only pre-existing failures; masked: {}",
                baseline.failing.join(", ")
            );
        } else if status == Status::KilledRuntime
            && !fresh.is_empty()
            && !baseline.failing.is_empty()
        {
            detail = format!("{} new test(s) failed: {}", fresh.len(), fresh.join(", "));
            detail.push_str(&format!(
                " ({} pre-existing excluded)",
                baseline.failing.len()
            ));
        }
        let mut second = String::new();
        if let Some(prev) = confirmed_from {
            // Say so on the row: this verdict came from a confirmation run that finished after the derived bound
            // was exceeded, which is the difference between "this edit is slow to build" and "this edit hung and
            // the report graded a truncated run as a survivor".
            second =
                format!("completed on a confirmation run after a derived-bound timeout at {prev}s");
        }
        if let Some(n) = round.neuter
            && round.classify == Classify::ConstAware
            && matches!(status, Status::KilledConst | Status::KilledNotConst)
        {
            let ntext = session.base_text(n.file).to_string();
            match n.apply(&ntext) {
                Ok(neutered) => {
                    if session.write(n.file, &neutered).is_ok() {
                        if let Ok((o2, false)) = backend.run_bound(root, &filters, bound) {
                            let (s2, d2) = classify_output(&o2, Classify::Runtime, m.labels);
                            // Append rather than assign: a confirmed row already carries its provenance note and
                            // losing it would hide that the verdict came from a re-run.
                            if second.is_empty() {
                                second = format!("runtime alone: {s2} ({d2})");
                            } else {
                                second = format!("{second}; runtime alone: {s2} ({d2})");
                            }
                        }
                        let _ = session.restore(n.file);
                    }
                }
                Err(d) => second = format!("neuter patch failed: {d}"),
            }
        }
        let _ = session.restore(t.file);

        let mut flag = String::new();
        if status.is_kill() {
            report.killed += 1;
            if status == Status::KilledHang {
                // Reached only from the retry-hung path; a first-pass hang leaves by the `continue` above after
                // `apply_hang_row` already counted it. A hang kill is a verdict on the protocol, so it is not a
                // `timed_out` row and does not block `passes()` on its own.
                report.hangs += 1;
                flag = "KILLED-HANG".to_string();
            }
            if m.labels.equiv {
                flag = "UNEXPECTED KILL".to_string();
                report.unexpected_kills.push(m.name.to_string());
            }
        } else if status == Status::Survived {
            report.survived += 1;
            if m.labels.equiv {
                flag = "expected".to_string();
                report.equivalences.push(m.name.to_string());
            } else {
                flag = "GAP".to_string();
                report.gaps.push(m.name.to_string());
            }
        } else if status == Status::Masked {
            // Not a survivor, and not an equivalence asserted by this run: the battery never got to answer the
            // question. A labelled equivalence must not be banked as evidence from a run that measured nothing.
            report.masked += 1;
            flag = "BASELINE".to_string();
        } else if status == Status::TimedOut {
            // Only reachable from the retry-hung path above; a first-pass hang leaves by the `continue` before
            // classification. Counted, not credited as an equivalence, and not an invalid edit.
            report.timed_out += 1;
            flag = "HUNG".to_string();
        } else {
            report.invalid += 1;
            flag = "INVALID EDIT".to_string();
        }
        report.rows.push(Row {
            name: m.name,
            target: m.target,
            status,
            line: Some(applied.line),
            detail,
            flag,
            second,
            code,
        });
    }

    let clean = session.is_clean();
    let state = session.state();
    let wrote_anything = !session.touched().is_empty();
    drop(session);
    // A sweep that never wrote cannot have leaked a mutation, so demanding a verified restore from it would report
    // the tree as dirty when every mutant turned out to be invalid. Once anything was written, the byte comparison
    // from the restore path is what the verdict rests on.
    report.restored =
        clean && (!wrote_anything || (state.verified() && state.failures().is_empty()));
    if !report.restored {
        for f in state.failures() {
            report.rows.push(Row {
                name: "restore",
                target: round.name,
                status: Status::Invalid,
                line: None,
                detail: f,
                flag: "SOURCE NOT RESTORED".to_string(),
                second: String::new(),
                code: String::new(),
            });
        }
    }
    report.kill_paths = Report::tally(&report.rows);
    report
}

// ---------------------------------------------------------------------------
// Selection helpers used by the batteries
// ---------------------------------------------------------------------------

/// Read `FIBMALLOC_MUTATE_ROUND`, so one round can be swept without a rebuild.
pub fn rounds_from_env() -> Vec<String> {
    std::env::var("FIBMALLOC_MUTATE_ROUND")
        .unwrap_or_default()
        .split([' ', ','])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// Read `FIBMALLOC_MUTATE_TARGET`, so one function inside a multi-target round can be swept alone.
pub fn targets_from_env() -> Vec<String> {
    std::env::var("FIBMALLOC_MUTATE_TARGET")
        .unwrap_or_default()
        .split([' ', ','])
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
        .collect()
}

/// Read `FIBMALLOC_MUTATE_LIMIT`, the per-round mutant cap for a bounded live probe.
pub fn limit_from_env() -> usize {
    std::env::var("FIBMALLOC_MUTATE_LIMIT")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0)
}

/// Read `FIBMALLOC_MUTATE_PROFILE`. Unset, empty, `dev`, or `test` means the default `test` profile every
/// recorded sweep has used; `release` forces the release profile. Any other value is passed through as a named
/// profile, which is how a `[profile.NAME]` with `inherits` gets swept without a wrapper binary.
///
/// Why a knob here instead of the wrapper the RESIZE release re-run used: that run set
/// `FIBMALLOC_MUTATE_CMD` to a shell script that appended `--release`, and the script lived in disposable
/// scratch, so the release numbers recorded in the `mutate_rounds_resize` header are not reproducible from
/// the tree. It also ran a `.sh` through the engine's own program slot, which is the shape `AGENTS.md`
/// section 2 forbids. `cargo test` takes the profile flags directly, so the argument belongs on
/// the Runner.
pub fn profile_from_env() -> String {
    match std::env::var("FIBMALLOC_MUTATE_PROFILE") {
        Ok(v) => v.trim().to_string(),
        Err(_) => String::new(),
    }
}

/// The `extra` arguments that select a profile. Empty for the default, so a run under no override builds
/// exactly what it built before this knob existed.
pub fn profile_args(profile: &str) -> Vec<String> {
    match profile {
        "" | "dev" | "test" => Vec::new(),
        "release" => vec!["--release".to_string()],
        other => vec!["--profile".to_string(), other.to_string()],
    }
}

/// Whether full live sweeps are enabled. `FIBMALLOC_MUTATE_FULL` unset means dry checks only, which is what a
/// shared tree needs: a live sweep rewrites `arena.rs` between builds, so it must never run as a side effect of
/// someone else's `cargo test`.
pub fn full_sweeps_enabled() -> bool {
    match std::env::var("FIBMALLOC_MUTATE_FULL") {
        Ok(v) => !v.is_empty() && v != "0",
        Err(_) => false,
    }
}

/// Whether `name` is selected by `FIBMALLOC_MUTATE_ROUND`. An empty selector means every round, which is what
/// `FIBMALLOC_MUTATE_FULL=1` implies.
pub fn round_selected(name: &str) -> bool {
    let sel = rounds_from_env();
    sel.is_empty() || sel.iter().any(|r| r == name)
}

/// Repository root for the batteries: `FIBMALLOC_REPO`, else the nearest ancestor holding `fibmalloc-core`,
/// else the sibling `rs-fibmalloc` beside this crate, else the current directory.
pub fn repo_root() -> PathBuf {
    if let Some(v) = std::env::var_os("FIBMALLOC_REPO") {
        let p = PathBuf::from(v);
        if is_repo(&p) {
            return p;
        }
    }
    if let Some(manifest) = std::env::var_os("CARGO_MANIFEST_DIR")
        .map(PathBuf::from)
        .or_else(|| option_env!("CARGO_MANIFEST_DIR").map(PathBuf::from))
    {
        let sibling = manifest.join("..").join("rs-fibmalloc");
        if is_repo(&sibling) {
            return sibling.canonicalize().unwrap_or(sibling);
        }
    }
    let mut d = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
    loop {
        if is_repo(&d) {
            return d;
        }
        if !d.pop() {
            return std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));
        }
    }
}

/// Whether `p` is the tree these batteries read.
fn is_repo(p: &Path) -> bool {
    p.join("fibmalloc-core").join("src").is_dir() && p.join("docs-sam").is_dir()
}

/// Build sweep options from the environment, for a battery that sweeps one round.
pub fn options_from_env() -> SweepOptions {
    SweepOptions {
        targets: targets_from_env(),
        names: Vec::new(),
        limit: limit_from_env(),
        // On unless asked off. A live sweep is the only place the retired harnesses could mistake a broken test
        // for a kill, and one extra build per round is cheap against a whole round of false kills: `whole` alone
        // has 44 mutants that would all be credited to `whole_refuses_a_rank_past_the_tables`.
        baseline: baseline_from_env(),
        // Derived unless asked otherwise. `0` used to mean "no bound", which is how every recorded sweep in this
        // repo was measured, and it is the defect: a mutant that removes a spin loop's exit condition wedged the
        // sweep with no way to resume. `0` now means "time the baseline and derive from it" (see
        // `SweepOptions::timeout_secs`); FIBMALLOC_MUTATE_TIMEOUT overrides the derived number, and
        // FIBMALLOC_MUTATE_TIMEOUT=unbounded restores the old wait-forever behaviour.
        timeout_secs: timeout_from_env(),
        // Off unless the round asks for it. A witness needs a needle list, and a wrong needle has to fail as
        // `code=none(...)` on the row rather than silently fingerprint the wrong code, so this is not something an
        // environment variable should invent. The mpsc harness sets it explicitly.
        code_scope: Vec::new(),
    }
}

/// Read `FIBMALLOC_MUTATE_TIMEOUT`: the wall-clock bound in seconds for each child run. 0 (the default) means
/// derive it from this sweep's own baseline timing rather than leave the child unbounded. The words
/// `unbounded`, `none` or `off` restore the old wait-forever path, which is what reproducing a sweep recorded
/// before the bound needs. A board that also serves koji can take a very long time on one build, which is why
/// the number is derived rather than guessed: the correct bound is a measurement of this tree on this machine.
pub fn timeout_from_env() -> u64 {
    parse_timeout_kw(std::env::var("FIBMALLOC_MUTATE_TIMEOUT").ok())
}

/// The keyword half of `timeout_from_env`, split out so a test can drive `unbounded`/`none`/`off` without
/// setting a process variable (`set_var` is `unsafe` from edition 2024 and these tests run multi-threaded).
/// Anything that is not a keyword goes to `parse_timeout`, so a number still means that many seconds and
/// garbage still means the derived default.
pub fn parse_timeout_kw(raw: Option<String>) -> u64 {
    if matches!(
        raw.as_deref()
            .map(|s| s.trim().to_ascii_lowercase())
            .as_deref(),
        Some("unbounded") | Some("none") | Some("off")
    ) {
        return UNBOUNDED;
    }
    parse_timeout(raw)
}

/// The parse half of `timeout_from_env`, split out so a test can drive it without mutating the process's
/// environment (`std::env::set_var` is `unsafe` from edition 2024, and this crate's tests run multi-threaded,
/// so racing a variable another test is reading would be undefined rather than merely flaky).
pub fn parse_timeout(raw: Option<String>) -> u64 {
    raw.and_then(|v| v.trim().parse::<u64>().ok()).unwrap_or(0)
}

/// Read `FIBMALLOC_MUTATE_NO_BASELINE`. Set it to a non-zero value to skip the pre-mutation run, which is the
/// escape hatch for a tree that is deliberately red: with no baseline the sweep reproduces the retired harnesses'
/// arithmetic exactly, false kills included.
pub fn baseline_from_env() -> bool {
    match std::env::var("FIBMALLOC_MUTATE_NO_BASELINE") {
        Ok(v) => v.is_empty() || v == "0",
        Err(_) => true,
    }
}

/// A backend that returns canned output in order, and records the filters it was called with. Used by the
/// engine's own unit tests and by the loop-shape check.
///
/// Not `#[cfg(test)]`: this module reaches the compiler through `#[path]` from an integration test, and cargo
/// does not set `cfg(test)` for `tests/` targets. Gating it that way would make the loop-shape test the only
/// thing in the repository that cannot run, which is a confusing way to discover the bug.
#[derive(Debug, Default)]
pub struct Scripted {
    /// Canned outputs, repeated if exhausted.
    pub outs: Vec<String>,
    /// Calls made.
    pub calls: Vec<Vec<String>>,
    /// Zero-based call numbers that report "the bound was hit" from `run_bound`, i.e. act as hung runs.
    pub hung: Vec<usize>,
    /// Whether this fixture claims to enforce a bound at all. `Scripted::bounded` sets it; the plain
    /// constructors leave it false so `sweep` exercises the ignore-the-timeout path too.
    pub enforcing: bool,
    /// The bound each `run_bound` call was handed, in call order. Without this the fixture would discard the
    /// number, so a test could prove a hang was graded but not that the sweep derived the bound it claims to
    /// have derived - which is the difference between a bound policy and a bound that merely exists.
    pub bounds: Vec<RunBound>,
}

impl Scripted {
    /// New scripted backend.
    pub fn new(outs: &[&str]) -> Self {
        Self {
            outs: outs.iter().map(|s| s.to_string()).collect(),
            calls: Vec::new(),
            hung: Vec::new(),
            enforcing: false,
            bounds: Vec::new(),
        }
    }

    /// A scripted backend that both claims to bound its runs and reports a timeout on the given call numbers.
    /// Without the claim `sweep` would fall back to `run` and the hang would never be visible, so the two fields
    /// have to move together.
    pub fn bounded(outs: &[&str], hung: &[usize]) -> Self {
        Self {
            hung: hung.to_vec(),
            enforcing: true,
            ..Self::new(outs)
        }
    }
}

impl Backend for Scripted {
    fn run(&mut self, _root: &Path, filters: &[String]) -> Result<String, EngineError> {
        let i = self.calls.len();
        self.calls.push(filters.to_vec());
        Ok(self
            .outs
            .get(i % self.outs.len().max(1))
            .cloned()
            .unwrap_or_default())
    }

    fn run_bound(
        &mut self,
        root: &Path,
        filters: &[String],
        bound: RunBound,
    ) -> Result<(String, bool), EngineError> {
        let i = self.calls.len();
        self.bounds.push(bound);
        let hung = self.hung.contains(&i);
        Ok((self.run(root, filters)?, hung))
    }

    fn bounds_runs(&self) -> bool {
        self.enforcing
    }
}

/// Checks over the sweep machinery itself, kept with the code it guards.
mod sweep_lease_test {

    /// Every sweep tier must claim the tree through the `SweepLease` defined here.
    ///
    /// The engine's own copy of this mechanism used to be local, and it was weaker than the shared one in the way that
    /// matters: it returned `None` on any existing lock file, so it could not distinguish a live owner from a sweep the
    /// harness killed. A leaked lock then blocked every later sweep in the worktree until someone deleted the file by
    /// hand, which is a routine event here because an aborting mutant is a legitimate kill and an aborted test binary
    /// runs no cleanup. Eleven tier bodies had the same shape written out by hand.
    ///
    /// Scanning the sources rather than asserting behaviour, because the failure mode is a tier writing its own copy,
    /// which is exactly what happened here: this file grew the mechanism, eleven tiers copied the shape by hand, and
    /// the copies drifted in the direction that leaks a lock on any mid-run failure. A behaviour test cannot catch an
    /// added duplicate, so this reads the tier sources. The list lives in this module rather than in a tier file so the
    /// banned literals do not appear inside the set being scanned - `evidence.rs` hosts its own naming scan for the
    /// same reason.
    #[test]
    fn no_tier_reimplements_the_sweep_lease_sam() {
        use std::path::{Path, PathBuf};
        let tests_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
        let entries: Vec<PathBuf> = std::fs::read_dir(&tests_dir)
            .expect("tests dir")
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with("mutate_"))
            })
            .collect();
        assert!(entries.len() >= 10, "found {} sweep tiers", entries.len());
        // Signatures, not prose: a comment about the history of the divergence must not trip the check.
        let banned = [
            "struct SweepLease",
            "impl Drop for SweepLease",
            "remove_file(&lease)",
            "let lease = root.join(\"target/mutate-sweep-sam.lock\");",
        ];
        let mut users = 0usize;
        for path in &entries {
            let src = std::fs::read_to_string(path).expect("tier source readable");
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            for b in banned {
                assert!(
                    !src.contains(b),
                    "{name} contains {b:?}. The lease belongs to `mutate::SweepLease`, which releases it in `Drop`, \
                     reclaims one whose pid is gone, and refuses one it cannot parse; a local copy drifts, and the \
                     engine's drifted by losing the lock on any mid-run failure"
                );
            }
            if src.contains("mutate-sweep-sam.lock") {
                users += 1;
                assert!(
                    src.contains("SweepLease::acquire"),
                    "{name} touches the sweep lock without acquiring it through `mutate::SweepLease`"
                );
            }
        }
        // The point of the scan: the tiers really were converted, not just made warn-free. If a refactor dropped every
        // lease call this test would still pass on an empty set, so the count is pinned.
        assert!(
            users >= 10,
            "expected at least ten tiers to take the shared sweep lease, found {users}"
        );
    }
}
