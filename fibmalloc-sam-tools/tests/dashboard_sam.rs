//! Dashboard integrity: the two README tables must agree with each other, with their own arithmetic, and with
//! the source.
//!
//! Rows 1-9, 11, 12 and 13 are closed by reading committed sweep reports, so their evidence is machine-checked.
//! Row 10 has no sweep - it is the row that stays open on a scope decision, D3 - and that means nothing
//! currently tests it. Its cells are prose written by hand, and hand-written cells go stale. Two examples
//! from the same working session this file was added in:
//!
//! - Row 10 claimed the inbox had "0 call sites". True when written. After `arena: make the teardown U12 guard
//!   able to fire` it reads `inbox.reserved()` and `inbox.consumed()` inside `Arena::teardown`, so the count is
//!   wrong even though nothing about the row's *score* changed - which is exactly the kind of half-true claim
//!   that makes a reader distrust the rest of the table.
//! - The former row 14 (hardening) claimed "nothing" for its surfaces, which was not true either: the switches
//!   were ported and pinned off. That row has since been **descoped by owner ruling on 2026-12-26** and removed
//!   from both tables, so the dashboard no longer scores redzones, laundering, `mark_at`/`unmark_at` side
//!   metadata, or `freeze_sheet` windows in either direction. It is not to be re-added; the row-count asserts
//!   below are the guard that catches it happening quietly.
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
        let pct_raw = cells[6].replace(['*', '%'], "");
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
            13,
            "{}: expected 13 capability rows, found {}; a changed table shape means this gate has stopped \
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
    assert_eq!(checked, 26, "expected 13 rows from each of two dashboards");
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
    // Row 10 is the only row with no sweep evidence, so its cells are the part of the dashboard nothing
    // verifies. Resolve what the cells assert against the tree. A cell that describes the source wrongly
    // is worse than a blank cell: it reads like a measured finding. (The former row 14, hardening, was
    // descoped by owner ruling on 2026-12-26 and is no longer tracked, so it has no cell to check.)
    let root = repo_root();
    let core = root.join("fibmalloc-core/src");
    let mpsc = std::fs::read_to_string(core.join("mpsc.rs")).expect("mpsc.rs");

    // ---- row 10: cross-thread free -------------------------------------------------
    // Row 10 is wired now: `RemoteFree::free` pushes into the inbox and overflow rings, the owner's
    // drain consumes both, and teardown reads both queues' reserved/consumed counters. Count the
    // library sites so the closed row's surface claims stay tied to the tree.
    let use_ = inbox_use(&core, false);
    assert_eq!(
        use_.producers.len(),
        1,
        "row 10's producer line is the inbox push with its overflow fallback in arena.rs: {:?}",
        use_.producers
    );
    for p in &use_.producers {
        assert!(
            p.starts_with("arena.rs:"),
            "a producer outside arena.rs: {p}"
        );
    }
    assert_eq!(
        use_.consumers.len(),
        2,
        "row 10's owner drain consumes the inbox and the overflow ring: {:?}",
        use_.consumers
    );
    for c in &use_.consumers {
        assert!(
            c.starts_with("arena.rs:"),
            "a consumer outside arena.rs: {c}"
        );
    }
    assert_eq!(
        use_.readers.len(),
        4,
        "teardown's guard reads reserved and consumed on both queues: {:?}",
        use_.readers
    );
    for r in &use_.readers {
        assert!(r.starts_with("arena.rs:"), "a reader outside arena.rs: {r}");
    }
    let arena = std::fs::read_to_string(core.join("arena.rs")).expect("arena.rs");
    for needle in [
        "pub struct RemoteFree",
        "unsafe impl Send for RemoteFree",
        "unsafe impl Sync for RemoteFree",
        "pub fn remote_free_handle",
        "fn drain_remote_pass",
        "pub fn reclaim_remote",
    ] {
        assert!(
            arena.contains(needle),
            "row 10's cell names the cross-thread mechanism, but arena.rs no longer contains {needle:?}"
        );
    }
    assert!(
        mpsc.contains("pub fn push") && mpsc.contains("pub unsafe fn pop"),
        "the queue's own API must exist for the mechanism column to read as anything other than absent"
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
            if !line.contains("inbox") && !line.contains("overflow") {
                continue;
            }
            let at = format!("{}:{}", name, i + 1);
            if line.contains("inbox.push(") || line.contains("overflow.push(") {
                u.producers.push(at.clone());
            }
            if line.contains("inbox.pop(")
                || line.contains("inbox.drain(")
                || line.contains("inbox.drain_snapshot(")
                || line.contains("overflow.pop(")
                || line.contains("overflow.drain(")
                || line.contains("overflow.drain_snapshot(")
            {
                u.consumers.push(at.clone());
            }
            if line.contains("inbox.reserved()")
                || line.contains("inbox.consumed()")
                || line.contains("overflow.reserved()")
                || line.contains("overflow.consumed()")
            {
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
    // none. That is precisely the row 10 `0 call sites` failure (and the former row 14 `nothing`, before that row
    // was descoped on 2026-12-26), so the open rows' cells are read and required to agree with what the scan shows.
    let core = repo_root().join("fibmalloc-core/src");
    let use_ = inbox_use(&core, false);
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
                assert!(
                    r.surfaces.contains("teardown"),
                    "row 10: the inbox has {} non-test counter reads ({:?}) but the cell in {} never names \
                     where they are, so a reader cannot tell the field is in use",
                    use_.readers.len(),
                    use_.readers,
                    path.display()
                );
                for needle in ["RemoteFree", "reclaim_remote"] {
                    assert!(
                        r.surfaces.contains(needle),
                        "row 10 in {} is closed on the cross-thread path but its cell never names {needle:?}",
                        path.display()
                    );
                }
                assert!(
                    !r.surfaces.contains("no producer") && !r.surfaces.contains("0 call sites"),
                    "row 10 in {} still describes the pre-wiring tree; library producers and consumers exist",
                    path.display()
                );
            }
        }
        per_file.push((label(&path), checked));
    }
    // Each dashboard either carries a surfaces column (so it contributes the open row) or does not (so it
    // contributes none). Anything else means the column moved or a row was dropped, and this gate would be
    // reading a table it no longer understands while still reporting green.
    let total: usize = per_file.iter().map(|(_, c)| c).sum();
    assert!(
        total >= 1 && per_file.iter().all(|(_, c)| *c == 0 || *c == 1),
        "expected 0 or 1 open-row prose checks per dashboard, got {per_file:?}; the row 10 cell is \
         unverified if a surfaces column moved or the row disappeared"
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
        all.producers.len() >= 2,
        "the inbox scan found no `push` site anywhere, including arena.rs and arena_test.rs; the scanner \
         is broken, so row 10's producer claims are unmeasured: {:?}",
        all.producers
    );
    assert!(
        all.consumers.len() >= 2,
        "the inbox scan found no consumer site anywhere, including arena.rs and arena_test.rs; the scanner \
         is broken: {:?}",
        all.consumers
    );
    assert!(
        all.readers.len() >= 4,
        "the scan must see at least teardown's four counter reads plus the test reads; found {:?}",
        all.readers
    );
    // Sites it attributes to tests really are in test files, and the rest are the library's arena.rs.
    for s in all.producers.iter().chain(all.consumers.iter()) {
        assert!(
            s.contains("_test") || s.ends_with("_sam.rs") || s.starts_with("arena.rs:"),
            "inbox push/consume at {s} is neither a test file nor arena.rs; row 10's producer/consumer claims \
             need rewording to say where it lives"
        );
    }
    // The library-only scan (tests excluded) still finds the wiring, so the exclusion cannot be hiding all
    // live sites and leaving the closed row's claims vacuous.
    let lib = inbox_use(&core, false);
    assert_eq!(
        lib.producers.len(),
        1,
        "library producers (inbox push + overflow fallback share one line): {:?}",
        lib.producers
    );
    assert_eq!(
        lib.consumers.len(),
        2,
        "library consumers: {:?}",
        lib.consumers
    );
}

#[test]
fn dashboard_gate_reads_both_tables_not_just_one_sam() {
    // Self-check on this file. Every gate in this crate has been bitten by a scan that silently covered nothing,
    // so the parser is proved on its own inputs rather than trusted: a table this test cannot read is a table
    // whose errors the tests above cannot report.
    let mut seen = 0;
    for p in dashboards() {
        let rows = parse_rows(&p);
        if rows.len() == 13 {
            seen += 1;
        }
    }
    assert_eq!(
        seen, 2,
        "both dashboards must parse to 13 rows; one of them changed shape and the gates went quiet"
    );
}

/// The canonical reports on disk, as stems without `.txt`, derived from the directory.
///
/// "Canonical" here means exactly what [`evidence::matches_report_name`] means, because that is the
/// rule `newest_report` uses to pick the sweep that closes a row, and a closure gate that defines the
/// set any differently is checking its own invention rather than the thing that scores the dashboard.
/// The round is taken from each report's own `round:` field, which is what makes the predicate
/// decidable: `matches_report_name` needs the round name to know where the stamp starts.
///
/// Two ways this was wrong before both were found by negative-proving the gate rather than by reading
/// it. Slicing the last 15 characters as the stamp counted `galloc-crust-INHERITED-20261226-114343` as
/// canonical, because a labelled record also ends in a real stamp - that rule admitted 158 of 158
/// files, so a row citing only superseded or inherited evidence still read as closed. And matching on
/// the round prefix alone closed row 10 on the strength of `fibmalloc-core`, since `alloc-` occurs
/// inside that path. So: the round comes from the file, the citation has to name the whole file.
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
        let Some(stem) = name.strip_suffix(".txt") else {
            continue;
        };
        // Only the header is needed, and `round:` is always in it, so do not read whole batteries
        // into memory just to ask one question of the first few lines.
        let Ok(text) = std::fs::File::open(e.path()).and_then(|mut f| {
            use std::io::Read;
            let mut buf = vec![0u8; 4096];
            let n = f.read(&mut buf)?;
            Ok(String::from_utf8_lossy(&buf[..n]).into_owned())
        }) else {
            continue;
        };
        let Some(line) = text.lines().find(|l| l.trim_start().starts_with("round:")) else {
            continue;
        };
        let round = line.trim_start().trim_start_matches("round:").trim();
        if round.is_empty() {
            continue;
        }
        if fibmalloc_sam_tools::evidence::matches_report_name(&name, round) {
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
        if cells
            .first()
            .map(|c| c.parse::<usize>() == Ok(n))
            .unwrap_or(false)
        {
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

    let lib = dashboards()
        .into_iter()
        .find(|p| p.ends_with("rs-fibmalloc/README.md"))
        .expect("library dashboard in the list");
    let rows = parse_rows(&lib);
    assert_eq!(
        rows.len(),
        13,
        "the library table must have 13 rows for this gate to mean anything"
    );
    let reports = canonical_reports();
    assert!(
        reports.len() >= 30,
        "only {} canonical reports on disk; the gate would be comparing a closure claim against an \
         almost-empty evidence set and passing for the wrong reason",
        reports.len()
    );
    // Anti-vacuity, and the check that the bug above stays fixed: labelled records also end in a real
    // stamp, so any rule that only looks at the tail admits all of them and the set silently becomes
    // "every file in the directory". 37 canonical out of 158 is the actual ratio on this tree; if a
    // labelled stem shows up the count has drifted back to 158 and every citation arm below is void.
    let all_files = std::fs::read_dir(fibmalloc_sam_tools::evidence::evidence_dir())
        .map(|d| d.count())
        .unwrap_or(0);
    assert!(
        reports.len() * 2 < all_files,
        "{} of {} reports in the evidence directory counted as canonical; labelled records are \
         leaking in, which makes every closure citation in this gate vacuous",
        reports.len(),
        all_files
    );
    for leak in [
        "SUPERSEDED",
        "NOIDENTITY",
        "INHERITED",
        "FULLBATTERY",
        "DIRTYSOURCE",
    ] {
        let hits: Vec<&String> = reports.iter().filter(|s| s.contains(leak)).collect();
        assert!(
            hits.is_empty(),
            "{leak} records are being treated as canonical sweeps: {hits:?}"
        );
    }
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
        .expect(
            "the library README must state which rows are closed, in a sentence starting 'Rows '",
        );
    let head = line.split(" are closed").next().unwrap();
    let mut stated: BTreeSet<usize> = BTreeSet::new();
    for tok in head
        .trim_start_matches("Rows")
        .split([',', ' ', 'a', 'n', 'd'])
        .filter(|t| !t.is_empty())
    {
        if let Some((a, b)) = tok.split_once('-') {
            let (Ok(a), Ok(b)) = (a.parse::<usize>(), b.parse::<usize>()) else {
                continue;
            };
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
    // Every tracked row is closed now: rows 1-9 and 13 on complete marks, rows 11 and 12 on cited
    // canonical reports with registered gaps. A row dropping out means its evidence went missing.
    let open: Vec<usize> = (1..=13).filter(|n| !derived.contains(n)).collect();
    assert!(
        open.is_empty(),
        "every row 1-13 is closed; these rows no longer resolve to complete marks or cited canonical \
         reports: {open:?}"
    );
}

/// A row may not lean on a decision the spec has already settled, and a settled decision may not
/// stay unsettled in the prose.
///
/// Row 10 is open on D3. That is only honest while the spec still records D3 as open. Without this
/// check a ruling would land in one place and the dashboard would keep citing the decision forever,
/// which is how an open row survives a decision that closed it.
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
        let Some(rest) = line.strip_prefix("|§3.2 Decision D") else {
            continue;
        };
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
        let Some(rest) = line.strip_prefix("- **D") else {
            continue;
        };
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
    let lib = dashboards()
        .into_iter()
        .find(|p| p.ends_with("rs-fibmalloc/README.md"))
        .expect("library dashboard");
    let mut cited: BTreeSet<String> = Default::default();
    for r in parse_rows(&lib) {
        for cell in row_cells(&lib, r.n).iter().skip(7) {
            for b in cell.split(|c: char| !c.is_ascii_alphanumeric()) {
                if b.len() != 2
                    || !b.starts_with('D')
                    || !b[1..].bytes().all(|d| d.is_ascii_digit())
                {
                    continue;
                }
                if let Ok(1..=4) = b[1..].parse::<usize>() {
                    cited.insert(b.to_string());
                }
            }
        }
    }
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
    // All four decisions are settled now, and the dashboard no longer leans on any of them.
    assert!(open.is_empty(), "the spec still leaves {open:?} unresolved");
    assert!(
        cited.is_empty(),
        "closed rows still cite a decision as a blocker: {cited:?}"
    );
}
