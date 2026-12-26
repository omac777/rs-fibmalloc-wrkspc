//! Dashboard integrity: the two README tables must agree with each other, with their own arithmetic, and with
//! the source.
//!
//! Rows 1-13 are closed by reading committed sweep reports, so their evidence is machine-checked. Rows 10 and 14
//! have no sweeps - they are the two rows that stay open on a scope decision, D3 and D4 - and that means nothing
//! currently tests them. Their cells are prose written by hand, and hand-written cells go stale. Two examples
//! from the same working session this file was added in:
//!
//! - Row 10 claimed the inbox had "0 call sites". True when written. After `arena: make the teardown U12 guard
//!   able to fire` it reads `inbox.reserved()` and `inbox.consumed()` inside `Arena::teardown`, so the count is
//!   wrong even though nothing about the row's *score* changed - which is exactly the kind of half-true claim
//!   that makes a reader distrust the rest of the table.
//! - Row 14 claimed "nothing" for its surfaces. Not true either before or after: `config::REDZONE`, `LAUNDER`,
//!   `FIB_RZ`, `REDZONE_SIZE` exist, two of them are pinned by `const _: () = assert!(...)`, and the stride
//!   formula at `runs::stride_for` carries the `FIB_RZ` term with a test asserting the header arithmetic. The
//!   *hardening behaviour* is unported, so the row's marks are right, but the cell said the port holds nothing,
//!   and a reader weighing "descope or port" would have been deciding on a false premise.
//!
//! So the table is checked three ways rather than trusted: marks against the stated percentage, the two copies
//! against each other, and the claims that can be resolved against the tree - resolved against the source, not
//! against a second copy of the prose, because a second copy of a wrong sentence only agrees with the first.

use fibmalloc_sam_tools::mutate::repo_root;
use std::path::{Path, PathBuf};

/// One parsed dashboard row.
struct Row {
    n: usize,
    m: Mark,
    e: Mark,
    s: Mark,
    b: Mark,
    pct: usize,
    /// The surfaces cell, when the table has one. The workspace table stops at the percentage, so this is empty
    /// there; the prose checks below run only on the copy that carries the column.
    surfaces: String,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum Mark {
    Yes,
    Half,
    No,
}

impl Mark {
    fn parse(t: &str) -> Option<Mark> {
        match t.trim() {
            "\u{2713}" | "x" => Some(Mark::Yes),
            "\u{00bd}" => Some(Mark::Half),
            "\u{2717}" => Some(Mark::No),
            _ => None,
        }
    }
    fn value(self) -> f64 {
        match self {
            Mark::Yes => 1.0,
            Mark::Half => 0.5,
            Mark::No => 0.0,
        }
    }
    fn glyph(self) -> &'static str {
        match self {
            Mark::Yes => "\u{2713}",
            Mark::Half => "\u{00bd}",
            Mark::No => "\u{2717}",
        }
    }
}

/// A name that tells the two dashboards apart. Both files are `README.md`, so a failure that quotes only the
/// file name is unreadable - and the row-by-row comparison is precisely the gate that reports between them.
fn label(path: &Path) -> String {
    let inside = path
        .parent()
        .and_then(|p| p.file_name())
        .map(|s| s.to_string_lossy().into_owned());
    match inside.as_deref() {
        Some("rs-fibmalloc") => "rs-fibmalloc/README.md (library)".to_string(),
        _ => "workspace README.md".to_string(),
    }
}

/// The workspace README and the library README. Both carry the table; the library one also carries surfaces.
fn dashboards() -> Vec<PathBuf> {
    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let ws = manifest.parent().expect("workspace dir").to_path_buf();
    vec![
        ws.join("README.md"),
        ws.join("rs-fibmalloc").join("README.md"),
    ]
}

/// The data rows of the capability table, skipping the header and the `|---|` rule.
fn parse_rows(path: &Path) -> Vec<Row> {
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("cannot read dashboard {}: {e}", path.display()));
    let mut out = Vec::new();
    for line in text.lines() {
        let t = line.trim();
        if !t.starts_with('|') {
            continue;
        }
        let cells: Vec<&str> = t.trim_matches('|').split('|').map(str::trim).collect();
        // The workspace table has 7 cells (#, capability, M, E, S, B, %); the library table appends surfaces and
        // the closing action, so accept any width at least 7 and read the marks by position.
        if cells.len() < 7 {
            continue;
        }
        let Ok(n) = cells[0].parse::<usize>() else {
            continue;
        };
        let (Some(m), Some(e), Some(s), Some(b)) = (
            Mark::parse(cells[2]),
            Mark::parse(cells[3]),
            Mark::parse(cells[4]),
            Mark::parse(cells[5]),
        ) else {
            continue;
        };
        let pct_raw = cells[6].replace('*', "").replace('%', "");
        let Ok(pct) = pct_raw.trim().parse::<usize>() else {
            continue;
        };
        out.push(Row {
            n,
            m,
            e,
            s,
            b,
            pct,
            surfaces: cells.get(7).copied().unwrap_or("").to_string(),
        });
    }
    out
}

#[test]
fn dashboard_percentages_match_their_own_marks_sam() {
    // The README says "every number is checkable by hand from its row". Checkable means actually equal, and a
    // row whose percentage disagrees with its glyphs is a row a reader cannot trust even when the marks are right.
    let mut checked = 0usize;
    let mut wrong: Vec<String> = Vec::new();
    for path in dashboards() {
        let rows = parse_rows(&path);
        assert_eq!(
            rows.len(),
            14,
            "{}: expected 14 capability rows, found {}; a changed table shape means this gate has stopped \
             reading it",
            path.display(),
            rows.len()
        );
        for r in &rows {
            let calc = (r.m.value() + r.e.value() + r.s.value() + r.b.value()) / 4.0 * 100.0;
            // The table rounds halves up (0.5 -> 1 is 12.5, written as 13; 3.5/4 is 87.5, written as 88), which
            // is the one convention that makes both existing ½ rows self-consistent. Pin it so a future row
            // cannot pick the other direction and still look fine.
            let want = calc.round_ties_up();
            if want != r.pct {
                wrong.push(format!(
                    "{} row {}: {}{}{}{} says {}, marks give {calc:.1} -> {want}",
                    label(&path),
                    r.n,
                    r.pct,
                    r.m.glyph(),
                    r.e.glyph(),
                    r.s.glyph(),
                    r.b.glyph(),
                ));
            }
            checked += 1;
        }
    }
    assert_eq!(checked, 28, "expected 14 rows from each of two dashboards");
    assert!(
        wrong.is_empty(),
        "dashboard percentages that do not follow from their marks:\n{}",
        wrong.join("\n")
    );
}

/// Round to the nearest integer with .5 going up, which is what the table's `13` and `88` imply.
trait RoundTiesUp {
    fn round_ties_up(self) -> usize;
}
impl RoundTiesUp for f64 {
    fn round_ties_up(self) -> usize {
        // `f64::round` already sends .5 away from zero; named here so the intent is in the code and not a
        // comment, and so a change to the convention has to change this one line.
        self.round() as usize
    }
}

#[test]
fn the_two_dashboards_agree_row_by_row_sam() {
    // Two copies of one table drift independently; row 11's prose was wrong in both at once once already. The
    // marks must match, because the score is the claim the dashboard exists to make.
    let mut tables = dashboards().into_iter().map(|p| {
        let rows = parse_rows(&p);
        (p, rows)
    });
    let (p1, r1) = tables.next().unwrap();
    let (p2, r2) = tables.next().unwrap();
    let mut diffs: Vec<String> = Vec::new();
    for a in &r1 {
        let Some(b) = r2.iter().find(|b| b.n == a.n) else {
            diffs.push(format!("row {} missing from {}", a.n, p2.display()));
            continue;
        };
        for (col, x, y) in [
            ("M", a.m, b.m),
            ("E", a.e, b.e),
            ("S", a.s, b.s),
            ("B", a.b, b.b),
        ] {
            if x != y {
                diffs.push(format!(
                    "row {} {}: {} says {} but {} says {}",
                    a.n,
                    col,
                    label(&p1),
                    x.glyph(),
                    label(&p2),
                    y.glyph()
                ));
            }
        }
        if a.pct != b.pct {
            diffs.push(format!(
                "row {}: {} says {}% but {} says {}%",
                a.n,
                label(&p1),
                a.pct,
                label(&p2),
                b.pct
            ));
        }
    }
    assert!(
        diffs.is_empty(),
        "the two dashboards disagree:\n{}",
        diffs.join("\n")
    );
}

#[test]
fn open_rows_state_claims_the_source_can_check_sam() {
    // Rows 10 and 14 are the two with no sweep evidence, so their cells are the only part of the dashboard
    // nothing verifies. Resolve what the cells assert against the tree. A cell that describes the source wrongly
    // is worse than a blank cell: it reads like a measured finding.
    let root = repo_root();
    let core = root.join("fibmalloc-core/src");
    let arena = std::fs::read_to_string(core.join("arena.rs")).expect("arena.rs");
    let config = std::fs::read_to_string(core.join("config.rs")).expect("config.rs");
    let mpsc = std::fs::read_to_string(core.join("mpsc.rs")).expect("mpsc.rs");

    // ---- row 10: cross-thread free -------------------------------------------------
    // The queue is ported and tested, but nothing in the library produces or consumes. That is the whole reason
    // the row is ½ rather than cleared, and it is a claim about call sites, so count them.
    let use_ = inbox_use(&core, false);
    assert!(
        use_.producers.is_empty(),
        "row 10 scores `free from another thread` as having no producer, but these library sites push into the \
         inbox: {:?}. Wiring a producer changes the row: re-score it before landing this.",
        use_.producers
    );
    assert!(
        use_.consumers.is_empty(),
        "row 10 says a remote driver is missing, but these library sites consume from the inbox: {:?}. A reclaim \
         path exists, so the row and the D3 decision need revisiting.",
        use_.consumers
    );
    // The guard reads the queue's counters, and that is the cell's only positive surface claim. If the guard
    // moved, the cell describes a tree this test no longer has - the exact way the old "0 call sites" cell went
    // stale, so pin the direction of the reads too, not just their presence.
    assert!(
        !use_.readers.is_empty(),
        "row 10 names `Arena::teardown`'s guard as the one library reader of the inbox; there are none, so the \
         cell is stale (and row 10's ½ has nothing left to justify it)"
    );
    for r in &use_.readers {
        assert!(
            r.starts_with("arena.rs:"),
            "row 10 attributes every inbox counter read to arena.rs; a reader at {r} means the cell's citation \
             is wrong"
        );
    }
    // And the count must be the one the cell states as prose, not merely non-zero: the sentence says the only
    // non-test readers are the guard's reserved/consumed pair.
    assert_eq!(
        use_.readers.len(),
        2,
        "row 10 says the guard is the only non-test reader of the inbox (reserved + consumed); the scan found \
         {:?}, so the table's sentence and the tree disagree",
        use_.readers
    );
    assert!(
        mpsc.contains("pub fn push") && mpsc.contains("pub unsafe fn pop"),
        "the queue's own API must exist for the mechanism column to read as anything other than absent"
    );

    // ---- row 14: hardening ---------------------------------------------------------
    // The marks say the capability is absent, and it is: no redzone write, no launder. But the switches are
    // ported and pinned, so "nothing" was wrong. Both halves are pinned here: the switches must exist, and the
    // behaviour must not, so a partial port moves the row instead of hiding inside an unmarked cell.
    for name in ["REDZONE", "LAUNDER", "FIB_RZ", "REDZONE_SIZE"] {
        assert!(
            config.contains(&format!("pub const {name}")),
            "row 14's cells name the hardening switches as ported-but-off; `pub const {name}` is gone, so the \
             row's surface cell no longer describes the tree"
        );
    }
    assert!(
        config.contains("assert!(!REDZONE") && config.contains("assert!(!LAUNDER"),
        "the switches are claimed to be pinned for this profile; without the const asserts they are a \
         suggestion, and the row should say so"
    );
    // The behaviour must stay absent, or the row's marks are wrong rather than its prose.
    assert!(
        !arena.contains("fn launder"),
        "row 14 scores hardening as absent, but `launder` now has a body in arena.rs: the row needs re-scoring"
    );
    assert!(
        arena.contains("no production caller yet"),
        "row 14 cites `Arena::forget_temporal` as the modelled-but-unwired laundering gate; if that note moved, \
         the citation in the table is stale"
    );
    assert!(
        !config.contains("pub const REDZONE: bool = true"),
        "redzones are enabled; row 14's M column and the FIB_RZ arithmetic tests both need updating"
    );
}

/// Inbox use in the library sources, split by direction.
///
/// `readers` are field accesses that consult the queue's counters (the teardown guard), `producers` are calls to
/// `push`, `consumers` are calls to `pop`/`drain`. Comments and string contents are blanked first: a doc comment
/// describing upstream's `inbox.pop` would otherwise count as a call site and report a consumer where the port
/// has none, and that is the exact failure this file exists to catch. The blanking helper is the one the sweep
/// gates use, copied per test binary the same way they do, so the scanner's correctness is not a new dependency.
struct InboxUse {
    producers: Vec<String>,
    consumers: Vec<String>,
    readers: Vec<String>,
}

fn inbox_use(dir: &Path, include_tests: bool) -> InboxUse {
    let mut u = InboxUse {
        producers: vec![],
        consumers: vec![],
        readers: vec![],
    };
    let mut files: Vec<PathBuf> = Vec::new();
    collect_rs(dir, &mut files);
    files.sort();
    for f in files {
        let name = f.file_name().unwrap().to_string_lossy().into_owned();
        // The unit tests push into the inbox on purpose; they are the queue's battery, not its wiring.
        if !include_tests && (name.contains("_test") || name.ends_with("_sam.rs")) {
            continue;
        }
        let Ok(text) = std::fs::read_to_string(&f) else {
            continue;
        };
        let code = blank_out_non_code(&text);
        for (i, line) in code.lines().enumerate() {
            if !line.contains("inbox") {
                continue;
            }
            let at = format!("{}:{}", name, i + 1);
            if line.contains("inbox.push(") {
                u.producers.push(at.clone());
            }
            if line.contains("inbox.pop(") || line.contains("inbox.drain(") {
                u.consumers.push(at.clone());
            }
            if line.contains("inbox.reserved()") || line.contains("inbox.consumed()") {
                u.readers.push(at);
            }
        }
    }
    u
}

fn collect_rs(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect_rs(&p, out);
        } else if p.extension().is_some_and(|x| x == "rs") {
            out.push(p);
        }
    }
}

/// Blank out everything that is not code, without moving a single line.
///
/// Comment text and the contents of string and char literals are replaced by spaces; delimiters, newlines and
/// all other characters are kept exactly, so the result has the same number of lines as the input and a hit on
/// line *n* of the output is a hit on line *n* of the file a reader will open. That property is why this is not
/// the `blank_comments_and_strings` shared by the sweep gates: those only compare extracted labels and never
/// report positions, whereas a scanner whose whole value is naming a file and line cannot afford to lose one.
/// (A first attempt did reuse it and reported the guard at 7430 instead of 7447: skipping an escape sequence
/// silently swallows the newline after a backslash line continuation. Caught here rather than believed.)
fn blank_out_non_code(src: &str) -> String {
    // Work over a char vector so positions stay char indices throughout: `String::replace_range` takes byte
    // offsets, and this tree is full of non-ASCII (the dashboards' marks, boxed glyphs in doc prose), so mixing
    // the two either panics on a non-boundary or shreds the text.
    let chars: Vec<char> = src.chars().collect();
    let mut out = chars.clone();
    let blank = |out: &mut Vec<char>, from: usize, to: usize| {
        for o in &mut out[from..to] {
            if *o != '\n' {
                *o = ' ';
            }
        }
    };
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        let next = chars.get(i + 1).copied();
        if c == '/' && next == Some('/') {
            while i < chars.len() && chars[i] != '\n' {
                out[i] = ' ';
                i += 1;
            }
            continue;
        }
        if c == '/' && next == Some('*') {
            let mut depth = 1usize;
            out[i] = ' ';
            out[i + 1] = ' ';
            i += 2;
            while i < chars.len() && depth > 0 {
                if chars[i] == '/' && chars.get(i + 1) == Some(&'*') {
                    depth += 1;
                    out[i] = ' ';
                    out[i + 1] = ' ';
                    i += 2;
                } else if chars[i] == '*' && chars.get(i + 1) == Some(&'/') {
                    depth -= 1;
                    out[i] = ' ';
                    out[i + 1] = ' ';
                    i += 2;
                } else {
                    if chars[i] != '\n' {
                        out[i] = ' ';
                    }
                    i += 1;
                }
            }
            continue;
        }
        if c == '"' {
            // A raw string is written `r"..."` or `r#"..."#`; the preceding `r` and `#`s decide how many `#` must
            // follow the closing quote, and an interior quote cannot end it. Detect that before blanking, or a
            // raw literal's body leaks code-looking text into the scan and its terminating quotes get read as
            // the start of another literal.
            let mut hashes = 0usize;
            let mut k = i;
            while k > 0 && chars[k - 1] == '#' {
                hashes += 1;
                k -= 1;
            }
            let raw = k > 0 && chars[k - 1] == 'r';
            if raw {
                // Blank from the opening quote to the quote that closes the literal.
                i += 1;
                while i < chars.len() {
                    if chars[i] == '"'
                        && (hashes == 0
                            || chars[i + 1..].iter().take_while(|x| **x == '#').count() == hashes)
                    {
                        if hashes == 0 {
                            i += 1;
                            break;
                        }
                        out[i] = ' ';
                        for h in 1..=hashes {
                            out[i + h] = ' ';
                        }
                        i += 1 + hashes;
                        break;
                    }
                    if chars[i] != '\n' {
                        out[i] = ' ';
                    }
                    i += 1;
                }
                continue;
            }
            // Ordinary string: keep the delimiters, blank the body, stop at the closing quote or a bare newline
            // (a literal cannot span lines unless escaped, and treating an unterminated one as ending at the
            // line keeps any damage to the line that already has the syntax error).
            i += 1;
            while i < chars.len() && chars[i] != '"' && chars[i] != '\n' {
                if chars[i] == '\\' {
                    // Blank the escape and its target together; the target may legitimately be a newline in a
                    // line-continuation, which stays a newline so the count is preserved.
                    blank(&mut out, i, (i + 2).min(chars.len()));
                    i += 2;
                    continue;
                }
                if chars[i] != '\n' {
                    out[i] = ' ';
                }
                i += 1;
            }
            i += 1;
            continue;
        }
        // A `'` opens a char literal only when the next character cannot continue an identifier, so lifetimes
        // such as `&'static str` pass through untouched.
        if c == '\''
            && let Some(n) = next
            && !(n.is_alphanumeric() || n == '_')
        {
            let start = i;
            i += 1;
            while i < chars.len() && chars[i] != '\'' && chars[i] != '\n' {
                if chars[i] == '\\' {
                    i += 2;
                    continue;
                }
                i += 1;
            }
            if i < chars.len() && chars[i] == '\'' {
                blank(&mut out, start, (i + 1).min(chars.len()));
                i += 1;
            }
            continue;
        }
        i += 1;
    }
    let out: String = out.into_iter().collect();
    debug_assert_eq!(
        out.lines().count(),
        src.lines().count(),
        "blanking changed the line count, which makes every reported position wrong"
    );
    out
}

#[test]
fn open_row_prose_does_not_contradict_the_tree_sam() {
    // The measurement gates above check the tree; this one checks the *sentence*. A cell can be written either way
    // and still leave the assertions green: the source can hold the surfaces while the table says the port holds
    // none. That is precisely the row 14 `nothing` and the row 10 `0 call sites` failure, so the two open rows'
    // cells are read and required to agree with what the scan and the config actually show.
    let core = repo_root().join("fibmalloc-core/src");
    let use_ = inbox_use(&core, false);
    let config = std::fs::read_to_string(core.join("config.rs")).expect("config.rs");
    let mut per_file: Vec<(String, usize)> = Vec::new();
    for path in dashboards() {
        let mut checked = 0usize;
        for r in parse_rows(&path) {
            if r.surfaces.is_empty() {
                continue;
            }
            if r.n == 10 {
                checked += 1;
                // `readers` is non-empty the moment the teardown guard counts, which is what made the old cell
                // wrong. Rather than forbid one phrase, require the cell to name the use it is claiming absent.
                if !use_.readers.is_empty() {
                    assert!(
                        r.surfaces.contains("teardown"),
                        "row 10: the inbox has {} non-test counter reads ({:?}) but the cell in {} never names \
                         where they are, so a reader cannot tell the field is in use",
                        use_.readers.len(),
                        use_.readers,
                        path.display()
                    );
                }
                assert!(
                    !r.surfaces.contains("0 call sites"),
                    "row 10 in {} still asserts a zero call-site count; the guard reads the queue, so the cell \
                     must say which sites exist and which do not",
                    path.display()
                );
            }
            if r.n == 14 {
                checked += 1;
                // Whole-cell absence claims only. A substring test on words such as "absent" would fire on the
                // corrected cell, which says the switches are "not absent"; the claim that contradicts the tree
                // is a cell that offers no surfaces at all, which is what `nothing` in that column meant.
                let claims_absent = r.surfaces.trim() == "nothing"
                    || r.surfaces.trim().is_empty()
                    || r.surfaces.contains("no surface");
                let has_switches =
                    config.contains("pub const REDZONE") && config.contains("pub const LAUNDER");
                if claims_absent {
                    assert!(
                        !has_switches,
                        "row 14 in {} says the port holds nothing for hardening, but config.rs defines REDZONE \
                         and LAUNDER; the cell and the tree disagree (the marks can stay as they are - it is the \
                         sentence that is wrong)",
                        path.display()
                    );
                }
                // Positive half: the switches named in the cell must exist.
                for name in ["REDZONE", "LAUNDER", "FIB_RZ", "REDZONE_SIZE"] {
                    if r.surfaces.contains(name) {
                        assert!(
                            config.contains(&format!("pub const {name}")),
                            "row 14 in {} names {name} as a ported switch, which config.rs no longer defines",
                            path.display()
                        );
                    }
                }
            }
        }
        per_file.push((label(&path), checked));
    }
    // Each dashboard either carries a surfaces column (so it contributes both open rows) or does not (so it
    // contributes none). Anything else means the column moved or a row was dropped, and this gate would be
    // reading a table it no longer understands while still reporting green.
    let total: usize = per_file.iter().map(|(_, c)| c).sum();
    assert!(
        total >= 2 && per_file.iter().all(|(_, c)| *c == 0 || *c == 2),
        "expected 0 or 2 open-row prose checks per dashboard, got {per_file:?}; the row 10 and row 14 cells are \
         unverified if a surfaces column moved or a row disappeared"
    );
}

#[test]
fn inbox_scan_finds_the_sites_it_claims_are_absent_sam() {
    // Anti-vacuity. The row 10 assertions above pass when the scan finds nothing, which is also what a broken
    // scan does. So prove the scanner works on the same tree, by including the test sources it normally excludes:
    // `arena_test.rs` pushes and pops the inbox deliberately, so a scan that cannot see those cannot be trusted
    // to report their absence in the library either. Same failure class as the citation scan that passed green
    // while reading no files.
    let core = repo_root().join("fibmalloc-core/src");
    let all = inbox_use(&core, true);
    assert!(
        !all.producers.is_empty(),
        "the inbox scan found no `push` site anywhere, including arena_test.rs which is known to push; the \
         scanner is broken, so row 10's `no producer in library code` claim is unmeasured"
    );
    assert!(
        !all.consumers.is_empty(),
        "the inbox scan found no `pop` site anywhere, including arena_test.rs; the scanner is broken"
    );
    assert!(
        all.readers.len() >= 2,
        "the scan must see at least the guard's two counter reads plus the test reads; found {:?}",
        all.readers
    );
    // And the sites it attributes to tests really are in test files, or the exclusion it relies on is fiction.
    for s in all.producers.iter().chain(all.consumers.iter()) {
        assert!(
            s.contains("_test") || s.ends_with("_sam.rs"),
            "inbox push/pop at {s} is neither a test file nor a library site; row 10's producer/consumer claims \
             need rewording to say where it lives"
        );
    }
}

#[test]
fn dashboard_gate_reads_both_tables_not_just_one_sam() {
    // Self-check on this file. Every gate in this crate has been bitten by a scan that silently covered nothing,
    // so the parser is proved on its own inputs rather than trusted: a table this test cannot read is a table
    // whose errors the tests above cannot report.
    let mut seen = 0;
    for p in dashboards() {
        let rows = parse_rows(&p);
        if rows.len() == 14 {
            seen += 1;
        }
    }
    assert_eq!(
        seen, 2,
        "both dashboards must parse to 14 rows; one of them changed shape and the gates went quiet"
    );
}

/// The canonical reports on disk, as stems without `.txt`, derived from the directory.
///
/// A canonical name is exactly `<round>-<YYYYMMDD>-<HHMMSS>.txt`, which is what
/// [`evidence::matches_report_name`] accepts, and a labelled record can never satisfy it because a
/// label puts letters where digits are required. So this is the set of sweeps a closure claim may
/// rest on, and it excludes every `SUPERSEDED`, `NOIDENTITY` and `DIRTYSOURCE` record without
/// naming those labels here.
///
/// Whole stems, not round names, because a closure claim has to cite the file it rests on. Matching
/// on the round alone was wrong in a way only a negative run found: `alloc-` is a substring of
/// `fibmalloc-core`, so row 10 looked closed on the strength of a path inside its own cell.
fn canonical_reports() -> Vec<String> {
    let dir = fibmalloc_sam_tools::evidence::evidence_dir();
    let mut out = Vec::new();
    let Ok(entries) = std::fs::read_dir(&dir) else {
        panic!(
            "cannot read the evidence directory {}; a closure claim has nothing to check against",
            dir.display()
        );
    };
    for e in entries.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let Some(stem) = name.strip_suffix(".txt") else { continue };
        // The stamp is the last 15 characters, preceded by the separator.
        if stem.len() < 17 {
            continue;
        }
        let split = stem.len() - 16;
        if stem.as_bytes()[split] != b'-' {
            continue;
        }
        let (round, stamp) = stem.split_at(split);
        if fibmalloc_sam_tools::evidence::is_sweep_stamp(&stamp[1..]) && !round.is_empty() {
            out.push(stem.to_string());
        }
    }
    out.sort();
    out
}

/// The round a canonical report stem belongs to: everything before `-<YYYYMMDD>-<HHMMSS>`.
fn round_of(stem: &str) -> &str {
    &stem[..stem.len() - 16]
}

/// One row's trailing cells, by index, from the library table.
///
/// `parse_rows` keeps the marks and the surfaces cell, which is enough for the arithmetic checks.
/// The closure and decision gates need the closing-action cell too, so this returns the raw cells
/// rather than widening `Row` for two tests.
fn row_cells(path: &Path, n: usize) -> Vec<String> {
    let text = std::fs::read_to_string(path)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", path.display()));
    for line in text.lines() {
        let t = line.trim();
        if !t.starts_with('|') {
            continue;
        }
        let cells: Vec<&str> = t.trim_matches('|').split('|').map(str::trim).collect();
        if cells.first().map(|c| c.parse::<usize>() == Ok(n)).unwrap_or(false) {
            return cells.iter().map(|c| c.to_string()).collect();
        }
    }
    panic!("row {n} not found in {}", path.display());
}

/// The prose that says which rows are closed must agree with the table and with the evidence.
///
/// This exists because the library README said "Rows 1-9 and row 13 are closed. The work now is
/// rows 10-12 and 14" long after rows 11 and 12 had canonical sweeps and registered gaps. The
/// sentence was written when it was true and never revisited, which is the same failure the row 10
/// and row 14 cells had: nobody was checking the prose, so the prose drifted from the tree. The
/// closed set here is not hand-written twice - it is derived from the marks and from the reports on
/// disk - so a row that gains evidence forces the sentence to change.
#[test]
fn closed_rows_match_the_table_and_the_evidence_sam() {
    use std::collections::BTreeSet;

    let lib = dashboards().into_iter().find(|p| p.ends_with("rs-fibmalloc/README.md")).expect("library dashboard in the list");
    let rows = parse_rows(&lib);
    assert_eq!(rows.len(), 14, "the library table must have 14 rows for this gate to mean anything");
    let reports = canonical_reports();
    assert!(
        reports.len() >= 30,
        "only {} canonical reports on disk; the gate would be comparing a closure claim against an \
         almost-empty evidence set and passing for the wrong reason",
        reports.len()
    );
    // Three rounds are load-bearing for this gate's shape: rows 11 and 12 are the closed-but-not-100
    // cases, so if their sweeps vanished the gate would prove nothing about the citation arm.
    for need in ["galloc-crust", "galloc-inherent", "libc-abi"] {
        assert!(
            reports.iter().any(|s| round_of(s) == need),
            "{need} has no canonical report on disk, so the arm that scores rows 11 and 12 closed \
             on cited evidence would be deriving that from nothing"
        );
    }

    // Derived closure: a row is closed if its marks are complete, or if its own trailing cells cite
    // a committed sweep by its exact file name. The second arm is what puts rows 11 and 12 in the set
    // at 88, and it cannot be satisfied by naming a round with no report behind it.
    let mut derived: BTreeSet<usize> = BTreeSet::new();
    let mut cited_by: std::collections::BTreeMap<usize, Vec<String>> = Default::default();
    for r in &rows {
        let cells = row_cells(&lib, r.n);
        let tail = cells[7..].join(" ");
        let hits: Vec<String> = reports
            .iter()
            .filter(|stem| tail.contains(stem.as_str()))
            .cloned()
            .collect();
        if !hits.is_empty() {
            cited_by.insert(r.n, hits.clone());
        }
        if r.pct == 100 || !hits.is_empty() {
            derived.insert(r.n);
        }
    }

    // The sentence under test: "Rows 1-9, 11, 12 and 13 are closed on committed sweeps."
    let text = std::fs::read_to_string(&lib).unwrap();
    let line = text
        .lines()
        .find(|l| l.starts_with("Rows ") && l.contains("are closed"))
        .expect("the library README must state which rows are closed, in a sentence starting 'Rows '");
    let head = line.split(" are closed").next().unwrap();
    let mut stated: BTreeSet<usize> = BTreeSet::new();
    for tok in head
        .trim_start_matches("Rows")
        .split([',', ' ', 'a', 'n', 'd'])
        .filter(|t| !t.is_empty())
    {
        if let Some((a, b)) = tok.split_once('-') {
            let (Ok(a), Ok(b)) = (a.parse::<usize>(), b.parse::<usize>()) else { continue };
            for n in a..=b {
                stated.insert(n);
            }
        } else if let Ok(n) = tok.parse::<usize>() {
            stated.insert(n);
        }
    }
    assert!(
        !stated.is_empty(),
        "parsed no row numbers out of {line:?}; the gate is vacuous, so fix the parser before \
         trusting the comparison"
    );

    assert_eq!(
        stated, derived,
        "the README sentence and the derived closed set disagree: the sentence names {stated:?} but \
         the table and the reports give {derived:?}. Rows cited to a sweep: {cited_by:?}. A row \
         belongs in the sentence only if its marks are complete or a canonical report named in its \
         own cells still resolves on disk."
    );

    // The open rows must stay open for a reason the table can show, not by omission.
    for r in rows.iter().filter(|r| !derived.contains(&r.n)) {
        assert!(
            r.pct < 100,
            "row {} is not in the closed set but scores {}, so the table contradicts itself",
            r.n,
            r.pct
        );
    }
    // And the two rows this file exists to police must be the open ones.
    let open: Vec<usize> = (1..=14).filter(|n| !derived.contains(n)).collect();
    assert_eq!(
        open, vec![10, 14],
        "rows 10 and 14 were the open rows; anything else moving means either the evidence landed \
         (good, update the sentence) or a canonical report went missing (bad, find out which)"
    );
}

/// A row may not lean on a decision the spec has already settled, and a settled decision may not
/// stay unsettled in the prose.
///
/// Rows 10 and 14 are open on D3 and D4. That is only honest while the spec still records those as
/// open. Without this check a ruling would land in one place and the dashboard would keep citing the
/// decision forever, which is how an open row survives a decision that closed it.
#[test]
fn open_rows_lean_only_on_decisions_the_spec_still_leaves_open_sam() {
    use std::collections::BTreeSet;

    let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    let ws = manifest.parent().expect("workspace dir").to_path_buf();
    let spec_path = ws.join("API-SPEC-sam.md");
    let spec = std::fs::read_to_string(&spec_path)
        .unwrap_or_else(|e| panic!("cannot read {}: {e}", spec_path.display()));

    // The review table's marks for the four decisions.
    let mut open: BTreeSet<String> = Default::default();
    let mut settled: BTreeSet<String> = Default::default();
    for line in spec.lines() {
        let Some(rest) = line.strip_prefix("|§3.2 Decision D") else { continue };
        let id = format!("D{}", rest.chars().next().expect("a digit after D"));
        let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
        match cells.get(1).copied() {
            Some("☑") => {
                settled.insert(id.clone());
            }
            Some("☐") => {
                open.insert(id.clone());
            }
            other => panic!("{id}: the decision table's status cell is {other:?}, not ☐ or ☑"),
        }
    }
    assert_eq!(
        open.len() + settled.len(),
        4,
        "expected four decision rows in the spec table, found {} open and {} settled",
        open.len(),
        settled.len()
    );

    // The prose says a decision is resolved only where it is written RESOLVED.
    let mut resolved_prose: BTreeSet<String> = Default::default();
    for line in spec.lines() {
        let Some(rest) = line.strip_prefix("- **D") else { continue };
        let id = format!("D{}", rest.chars().next().expect("a digit after D"));
        if line.contains("RESOLVED") {
            resolved_prose.insert(id);
        }
    }
    assert_eq!(
        resolved_prose, settled,
        "the §3.2 prose marks {resolved_prose:?} as RESOLVED while the review table marks \
         {settled:?}: a ruling has to be recorded in both places or a reader finds them disagreeing"
    );

    // Every decision the dashboards cite as the reason a row is open.
    let lib = dashboards().into_iter().find(|p| p.ends_with("rs-fibmalloc/README.md")).expect("library dashboard");
    let mut cited: BTreeSet<String> = Default::default();
    for r in parse_rows(&lib) {
        for cell in row_cells(&lib, r.n).iter().skip(7) {
            for b in cell.split(|c: char| !c.is_ascii_alphanumeric()) {
                if b.len() == 2 && b.starts_with('D') && b[1..].bytes().all(|d| d.is_ascii_digit()) {
                    if let Ok(n) = b[1..].parse::<usize>() {
                        if (1..=4).contains(&n) {
                            cited.insert(format!("D{n}"));
                        }
                    }
                }
            }
        }
    }
    assert!(
        !cited.is_empty(),
        "no dashboard cell cites any decision, which means rows 10 and 14 stopped naming what \
         blocks them - either they were scored without a ruling or the cells went vague"
    );
    let stale: Vec<&String> = cited.iter().filter(|d| settled.contains(*d)).collect();
    assert!(
        stale.is_empty(),
        "the dashboards cite {stale:?} as what keeps a row open, but the spec records those as \
         settled: the rows must be re-scored or the cells re-worded, not left pointing at a \
         decision that no longer gates anything"
    );
    let unowned: Vec<&String> = open.iter().filter(|d| !cited.contains(*d)).collect();
    assert!(
        unowned.is_empty(),
        "the spec leaves {unowned:?} open but no dashboard row names it as a blocker, so an \
         unanswered human decision exists in one document only"
    );
}
