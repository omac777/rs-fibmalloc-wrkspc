// Rust replacement for the retired `scripts/check-bare-citations-sam.sh`.
//
// The engine lives in `src/bare.rs` and is pulled in by path rather than through the library, because it
// uses `std::fs` and `std::process` while the shipped crate is `no_std`. Same convention as the landed qualified
// citation gate in `tests/citation_gate_sam.rs`.
//
// Individual assertions are selectable by name:
//
//     cargo test -p fibmalloc-sam-tools --test bare_gate_sam -- bare_scanner_finds_every_cluster_on_a_line_sam
//
// # Why this gate exists
//
// The shell gate it replaces gave false confidence in three separate ways, each asserted apart below so a
// regression names itself:
//
// 1. It examined the first citation on a line and reported the whole line as checked. A line reading
//    ``arena.rs:100`, `:200` and `:300` `` was judged once, twice was unexamined.
// 2. Its per-line citation pattern held at most one coordinate, so a dash span `x.rs:642-647` contributed only the
//    near end. A span running past end of file could not be seen.
// 3. It exited 0 when its file list was empty, so a gate that scanned nothing reported success.
//
// The engine therefore assigns exactly one verdict to every coordinate it finds, and reports the population that
// was exempted, unresolved, or unanchored, so a green run always states what it proved.

// The engine is a module of the tools crate, so this gate asserts against the same compilation the CLI links.
use fibmalloc_sam_tools::bare;

use bare::{
    Repo, Scanner, Sweeper, Verdict, accounting_gaps, count_lines, findings, gap,
    multi_cluster_lines, verify_accounted,
};
use std::path::PathBuf;

/// A line number that cannot exist in any candidate file, used where a test needs a coordinate that is out of
/// range by construction rather than by luck. Held as a number rather than written next to a filename in this
/// file's prose, so the whole-tree sweep does not mistake the fixture's own text for a citation it must judge.
const IMPOSSIBLE: u32 = 999_999;

/// The two ends of the span fixture, named so the reversed case reads as an intent rather than two bare numbers.
const SPAN_HIGH: u32 = 400;
const SPAN_LOW: u32 = 12;

/// The repository this gate reads, resolved explicitly so a verdict cannot silently belong to another tree.
fn repo() -> Repo {
    Repo::discover().expect(
        "bare citation gate: no repository found. Set FIBMALLOC_REPO or run inside the rs-fibmalloc checkout; the \
         gate will not fall back to a guessed tree.",
    )
}

/// Coordinate-bearing lines the file still carries on disk, judged by the register's own coordinate grammar (the
/// same test that decides what `migrate` is allowed to rewrite).
///
/// The oracle capture is frozen from a shell run taken before the citation register landed (owner directive,
/// 23 Dec 2026), and that migration deliberately emptied coordinate text out of the API sources:
/// `fibmalloc-core/src/config.rs` recorded 209 citations in the capture and now holds none. For those files the
/// capture is an over-count of a change the policy required, not a scanner regression, so their floor comes from
/// the tree instead (AGENTS.md section 10: derive the expectation, do not freeze a number).
///
/// Only `API_FILES` take the derived floor. Measured on the migrated tree: 15 such lines remain across all 20
/// files (10 in `fibmalloc-core/src/arena.rs`, 5 in `arena_test.rs`), each of which the port does report, and
/// zero files violate it. Everywhere else the capture keeps authority, because the sweep's own per-file count is
/// narrower than a regex over raw text: `scripts/locks-sam.sh` holds 22 coordinate-shaped lines while both the
/// shell and the port record 1, so a raw residual floor there would fail a faithful port.
fn residual_lines(r: &Repo, name: &str) -> usize {
    let path = r.root().join(name);
    let Ok(text) = std::fs::read_to_string(&path) else {
        return 0;
    };
    text.lines()
        .filter(|l| fibmalloc_sam_tools::register::carries_coordinate(l))
        .count()
}

/// The floor for one swept file: for a file the register migrated, whatever coordinate text is still on disk;
/// for every other file, presence (0 or 1). The aggregate built from it is therefore deliberately weak, and the
/// teeth live in the per-file loop that uses the same function: a frozen count cannot be a floor once the corpus
/// has been edited, and a raw coordinate-line count overshoots what the sweep's own line filter can report
/// (`scripts/locks-sam.sh` holds 22 coordinate-shaped lines and both the shell and the port record 1).
fn file_floor(r: &Repo, name: &str, shell_cites: usize) -> usize {
    if is_register_migrated(name) {
        residual_lines(r, name)
    } else if shell_cites > 0 {
        1
    } else {
        0
    }
}

/// Is this one of the API surface files the citation register migrated? Those are precisely the files whose
/// capture counts are stale by design; every other swept row keeps the frozen expectation.
fn is_register_migrated(name: &str) -> bool {
    fibmalloc_sam_tools::register::API_FILES.contains(&name)
}

/// The whole-tree sweep. Several assertions need it, and each calls it rather than sharing hidden state, so each
/// can be run alone with a name filter.
fn tree() -> (bare::Sweep, Vec<(bare::FileTally, Vec<bare::LineScan>)>) {
    let r = repo();
    let files = match r.sweep_files() {
        Ok(f) => f,
        Err(e) => panic!(
            "bare citation gate: could not enumerate the sweep set, so nothing was checked: {e}. The retired script \
             exited 0 on exactly this condition."
        ),
    };
    assert!(
        !files.is_empty(),
        "bare citation gate: the sweep set is empty, so nothing was checked. A zero-file sweep is not a pass."
    );
    let mut s = Sweeper::new(&r);
    let (sw, swept) = s.sweep(&files);
    assert_eq!(
        sw.files_scanned, sw.files_listed,
        "the sweep listed {} files but opened {}; a file that could not be read is a blind spot, not a pass",
        sw.files_listed, sw.files_scanned
    );
    (sw, swept)
}

/// A synthetic sweep over lines that are not on disk, addressed as one file.
fn synth(lines: &[&str]) -> (bare::Sweep, Vec<(bare::FileTally, Vec<bare::LineScan>)>) {
    let r = repo();
    let owned: Vec<String> = lines.iter().map(|s| (*s).to_string()).collect();
    Sweeper::new(&r).sweep_texts(&owned, "synthetic-sam.md")
}

// ------------------------------------------------------- the cluster coverage the retired gate lacked

/// The defect the retired gate had, reproduced and shown fixed: every citation cluster on a line is classified, not
/// only the first.
#[test]
fn bare_scanner_finds_every_cluster_on_a_line_sam() {
    let sc = Scanner::new();
    let hits = sc.scan("see `arena.rs:100`, `:200` and `:300`");
    let anchored = hits
        .iter()
        .find(|c| !c.bare)
        .expect("the qualified anchor must be found");
    assert!(
        anchored.coord() == 100,
        "anchor coordinate: got {} from {:?}",
        anchored.coord(),
        anchored.raw
    );
    let mut bare_coords: Vec<u32> = hits.iter().filter(|c| c.bare).map(|c| c.coord()).collect();
    bare_coords.sort_unstable();
    assert_eq!(
        bare_coords,
        vec![200, 300],
        "both bare continuations must be found; the retired gate saw the first and reported the line done"
    );
    // A single coordinate per token is what the retired pattern could hold; three clusters here proves otherwise.
    assert!(
        hits.len() >= 3,
        "expected at least 3 citation clusters on the line, got {}: {:?}",
        hits.len(),
        hits.iter().map(|c| &c.raw).collect::<Vec<_>>()
    );
}

/// Four continuations in a row must all be found, so the count is not off by one in either direction.
#[test]
fn bare_scanner_finds_fourth_cluster_on_one_line_sam() {
    let sc = Scanner::new();
    let hits = sc.scan("`arena.rs:1` `:2` `:3` `:4` `:5`");
    let mut coords: Vec<u32> = hits
        .iter()
        .filter(|c| c.coord() > 0)
        .map(|c| c.coord())
        .collect();
    coords.sort_unstable();
    assert_eq!(
        coords,
        vec![1, 2, 3, 4, 5],
        "every coordinate on the line must be found"
    );
}

/// A path-qualified citation keeps its directory prefix, since `docs-sam/x.md` and `x.md` are different files and
/// the retired script threw the directory away.
#[test]
fn bare_scanner_keeps_written_path_sam() {
    let sc = Scanner::new();
    let hits = sc.scan("see `docs-sam/notes.md:25` and `fibmalloc-core/src/arena.rs:1234`");
    let written: Vec<&str> = hits.iter().map(|c| c.written.as_str()).collect();
    assert!(
        written
            .iter()
            .any(|w| w.contains('/') && w.ends_with("notes.md")),
        "a directory-qualified name lost its prefix: {written:?}"
    );
    assert!(
        written.iter().any(|w| w.ends_with("src/arena.rs")),
        "a crate-qualified name lost its prefix: {written:?}"
    );
}

/// A time of day is not a citation. The shell tool used a lookbehind the Rust `regex` crate does not support, so
/// the engine blanks clock shapes instead; blanking preserves byte length, keeping every offset usable.
#[test]
fn bare_scanner_blanks_time_of_day_sam() {
    let sc = Scanner::new();
    let src = "run at 07:36 then 14:30:05 and 7:05";
    let (blanked, changed) = sc.blank_times(src);
    assert!(changed, "clock readings must be detected");
    assert_eq!(
        blanked.len(),
        src.len(),
        "blanking must preserve byte length"
    );
    assert!(
        !blanked.contains("07:36") && !blanked.contains("14:30:05") && !blanked.contains("7:05"),
        "the clock digits must be gone: {blanked}"
    );
    let hits = sc.scan(src);
    let coords: Vec<u32> = hits
        .iter()
        .filter(|c| c.coord() > 0)
        .map(|c| c.coord())
        .collect();
    assert!(
        coords.is_empty(),
        "a clock reading produced a citation coordinate: {coords:?}"
    );
    // A real citation sharing the line must survive the blanking.
    let hits = sc.scan("at 07:36 we touched arena.rs:40");
    assert!(
        hits.iter().any(|c| c.coord() == 40),
        "blanking removed a real citation along with the time: {hits:?}"
    );
}

/// A digit-prefixed coordinate is a ratio or a version, not a line reference. It is counted as suppressed rather
/// than dropped, so the exemption is visible in the census.
#[test]
fn bare_scanner_records_ratio_suppression_sam() {
    let sc = Scanner::new();
    let hits = sc.scan("a 12:1 ratio");
    let bare: Vec<&bare::Citation> = hits.iter().filter(|c| c.bare).collect();
    assert!(
        !bare.is_empty(),
        "the shape should still be tokenized: {hits:?}"
    );
    assert!(
        bare.iter().all(|c| c.suppressed),
        "a digit-prefixed bare coordinate must be flagged suppressed, not silently skipped: {bare:?}"
    );
    // And the suppression is not allowed to swallow a genuine citation on the same line.
    let hits = sc.scan("a 12:1 ratio at arena.rs:44");
    assert!(
        hits.iter().any(|c| c.coord() == 44 && !c.suppressed),
        "ratio suppression must not hide a real citation: {hits:?}"
    );
}

/// The dash-span shape the retired pattern could not hold: both ends become coordinates, so a span that runs past
/// end of file is detectable at all.
#[test]
fn bare_scanner_splits_dash_span_into_two_coordinates_sam() {
    let sc = Scanner::new();
    let hits = sc.scan("see arena.rs:642-647 for the drain loop");
    let coords: Vec<u32> = hits.iter().flat_map(|c| c.values()).collect();
    assert!(
        coords.contains(&642) && coords.contains(&647),
        "a dash span must yield both ends, got {coords:?}"
    );
    // The retired form held one coordinate, so the far end was never range-checked.
    assert_eq!(
        sc.script_count("see arena.rs:642-647 for the drain loop"),
        1,
        "the transcribed retired pattern should find exactly one coordinate in a span"
    );
}

/// Two citations separated by prose must be two clusters, and both must be found.
#[test]
fn bare_scanner_separates_clusters_from_continuations_sam() {
    let sc = Scanner::new();
    // Two sentences, two independent claims.
    let two = sc.scan("`arena.rs:10` explains the head. `drain.rs:20` explains the tail.");
    assert_eq!(
        two.iter().filter(|c| c.coord() > 0).count(),
        2,
        "two named citations must both appear: {two:?}"
    );
    let clusters: std::collections::BTreeSet<usize> = two.iter().map(|c| c.cluster).collect();
    assert!(
        clusters.len() >= 2,
        "prose between citations must end a cluster, got clusters {clusters:?}"
    );
    // A comma list stays inside one cluster, since it is one sentence about several places.
    let one = sc.scan("sites `arena.rs:75`, `:412` and `:1014`");
    let list_clusters: std::collections::BTreeSet<usize> = one
        .iter()
        .filter(|c| c.coord() > 0)
        .map(|c| c.cluster)
        .collect();
    assert!(
        list_clusters.len() >= 2,
        "each coordinate is its own citation record, found {list_clusters:?}"
    );
    assert!(
        one.coords().contains(&412),
        "the list must include its continuation: {one:?}"
    );
}

/// nom classification of the separators this corpus writes, which decides one claim from two.
///
/// The joining set is taken from a survey of the corpus, not invented: between two coordinates this tree writes a
/// dash, a comma, a slash, a backtick wrapper, or whitespace, and nothing else. No word such as `and` or `or`
/// occurs between two coordinates anywhere in `fibmalloc-core` or `docs-sam`, so words are prose here.
#[test]
fn bare_gap_classifier_matches_corpus_forms_sam() {
    for sep in ["-", "-`", " `-`", " - "] {
        assert_eq!(
            gap(sep),
            Some(bare::GapKind::Dash),
            "a dash gap must read as a span, got {sep:?}"
        );
    }
    for sep in [", ", ",  ", "/", " ", "` , `", "`, `", "`"] {
        assert_eq!(
            gap(sep),
            Some(bare::GapKind::Join),
            "separator {sep:?} must join one cluster"
        );
    }
    // Prose and sentence punctuation end the cluster: a new citation begins.
    for sep in [" and the ", "; ", " - the ", " or ", " then ", ". "] {
        assert_ne!(
            gap(sep),
            Some(bare::GapKind::Join),
            "prose {sep:?} must not join clusters"
        );
    }
}

// ------------------------------------------------------- the sweep cannot hide an empty run

/// A sweep over nothing, or over files that do not exist, is reported as vacuous. This is the retired script's
/// `exit 0` on an empty file list, asserted directly.
#[test]
fn bare_gate_fails_loudly_when_it_scans_nothing_sam() {
    let r = repo();
    let mut s = Sweeper::new(&r);
    let (sw, swept) = s.sweep(&[]);
    assert!(
        sw.is_vacuous(),
        "an empty sweep must report itself vacuous: {sw:?}"
    );
    assert_eq!(sw.files_scanned, 0);
    assert_eq!(sw.atoms_checked, 0);
    assert!(swept.is_empty());
    // Names that are not files are also vacuous, not silently empty.
    let (sw2, _) = s.sweep(&[PathBuf::from("/nonexistent/nope-sam.rs")]);
    assert!(
        sw2.is_vacuous(),
        "a sweep over unreadable files must be vacuous: {sw2:?}"
    );
    // Citations that exist but yield no verdict is also unusable, which is why vacuity counts checked atoms.
    let (sw3, _) = s.sweep_texts(&["nothing cites a file here".to_string()], "empty-sam.md");
    assert!(
        sw3.is_vacuous(),
        "a file with no citations must not look like a pass: {sw3:?}"
    );
}

/// Every coordinate must land in exactly one bucket. The assertion is on the identity rather than on recorded
/// numbers, so narrowing the pattern in future fails here instead of quietly reducing coverage.
#[test]
fn bare_gate_citation_census_covers_every_coordinate_sam() {
    let (sw, swept) = tree();
    assert!(
        !sw.is_vacuous(),
        "the tree sweep found nothing to check: {sw:?}"
    );
    let gaps = accounting_gaps(&swept);
    assert_eq!(
        gaps.len(),
        0,
        "{} line(s) had coordinates the scanner found but did not classify. First offenders (path, line, found, \
         explained): {:?}",
        gaps.len(),
        &gaps[..gaps.len().min(5)]
    );
    verify_accounted(&sw, &swept);
    assert_eq!(
        sw.atoms_found,
        sw.atoms_checked + sw.atoms_suppressed,
        "coordinate census does not add up: {sw:?}"
    );
    assert_eq!(
        sw.atoms_checked,
        sw.in_range
            + sw.anchor_miss
            + sw.unresolved
            + sw.unanchored
            + sw.ignored
            + sw.reversed_span
            + sw.range_fail,
        "verdict buckets do not equal the checked population: {sw:?}"
    );
    // The tokenizer and the parser must agree everywhere; a disagreement means unexamined coordinates.
    assert_eq!(
        sw.atoms_dropped, 0,
        "the citation pattern matched {} coordinate-shaped token(s) the parser could not read, so the sweep is not \
         complete: {sw:?}",
        sw.atoms_dropped
    );
    assert!(
        !sw.has_scanner_defect(),
        "scanner defect, sweep cannot be read as clean: {sw:?}"
    );
}

/// The engine must see at least as many coordinates as the retired pattern did, and must see strictly more, since
/// the retired token could not hold a span's far end. Equality would mean the superseding rationale is wrong.
#[test]
fn bare_gate_sees_more_than_the_retired_script_saw_sam() {
    let (sw, _swept) = tree();
    assert!(
        sw.atoms_found >= sw.script_atoms,
        "the replacement sees fewer citation coordinates than the retired pattern: engine={} script={}",
        sw.atoms_found,
        sw.script_atoms
    );
    assert!(
        sw.atoms_found > sw.script_atoms,
        "engine and retired pattern found the same {} coordinates, so this gate's claim that the old tokenizer was \
         structurally blind to a class of citation is not demonstrated on this tree; re-read the corpus before \
         repeating it",
        sw.atoms_found
    );
    println!(
        "bare citation gate coverage: engine={} retired-pattern={} (+{} coordinates the old gate could not hold)",
        sw.atoms_found,
        sw.script_atoms,
        sw.atoms_found - sw.script_atoms
    );
}

/// Lines carrying more than one cluster must exist and must be judged. A zero count means the corpus stopped using
/// bare continuations, which would make this gate the wrong tool, and that is worth failing on rather than finding
/// out by accident.
#[test]
fn bare_gate_multi_cluster_lines_are_present_and_judged_sam() {
    let (sw, swept) = tree();
    let multi = multi_cluster_lines(&swept);
    assert!(
        !multi.is_empty(),
        "no line in the tree carries more than one citation cluster, which contradicts the corpus this gate was \
         written for: {sw:?}"
    );
    let deepest = multi.iter().map(|(_, _, n)| *n).max().unwrap_or(0);
    assert!(
        deepest >= 2,
        "expected at least one line with 2 or more clusters, deepest was {deepest}"
    );
    // Every multi-cluster line must have a verdict for each of its coordinates, which the census above proves
    // globally and this proves for the specific population the retired gate under-checked. Suppressed coordinates
    // are counted as explained: they were examined and classified, which is exactly what the old gate failed to do.
    let judged: usize = swept
        .iter()
        .flat_map(|(_, ls)| ls.iter())
        .filter(|l| l.clusters() >= 2)
        .map(|l| l.atoms_checked() + l.atoms_suppressed())
        .sum();
    let found: usize = swept
        .iter()
        .flat_map(|(_, ls)| ls.iter())
        .filter(|l| l.clusters() >= 2)
        .map(|l| l.atoms_found())
        .sum();
    assert_eq!(
        judged, found,
        "multi-cluster lines lost coordinates: found {found}, judged {judged}"
    );
    println!(
        "bare citation gate: {} lines carry multiple clusters, deepest {} clusters, {} coordinates on those lines \
         all judged",
        multi.len(),
        deepest,
        found
    );
}

// ------------------------------------------------------- the tree's actual state

/// The assertion the retired gate existed to make: no citation points past the end of the file it names, and no
/// span runs backwards. Failures print both sides so the report is actionable, not a count.
#[test]
fn bare_citation_gate_sam() {
    let root = repo().root().to_path_buf();
    let (sw, swept) = tree();
    let bad = findings(&swept, Verdict::RangeFail);
    let rev = findings(&swept, Verdict::ReversedSpan);
    if !bad.is_empty() || !rev.is_empty() {
        let mut msg = String::new();
        for c in bad.iter().take(40) {
            msg.push_str(&format!(
                "\n  RANGE_FAIL {} cites line {} of a {}-line file\n    wrote: {}\n    line:    {}",
                c.shows(&root),
                c.atom.value,
                c.target_lines,
                c.citation.written,
                c.site.text.trim()
            ));
        }
        for c in rev.iter().take(20) {
            msg.push_str(&format!(
                "\n  REVERSED_SPAN {} span end {} precedes its start\n    line: {}",
                c.shows(&root),
                c.atom.value,
                c.site.text.trim()
            ));
        }
        panic!(
            "bare citation gate: {} out-of-range and {} reversed-span citation(s).{}{}",
            bad.len(),
            rev.len(),
            sw.describe(),
            msg
        );
    }
    assert!(!sw.is_vacuous(), "bare citation gate swept nothing: {sw:?}");
    assert!(!sw.has_scanner_defect(), "scanner defect: {sw:?}");
    println!(
        "bare citation gate clean: {} coordinates checked, {} range-checked, {} exempted by marker, {} unresolved, \
         {} unanchored",
        sw.atoms_checked,
        sw.atoms_range_checked(),
        sw.ignored,
        sw.unresolved,
        sw.unanchored
    );
}

/// Unanchored and unresolved coordinates must be counted, never skipped. Both are reported rather than fatal: a
/// bare `:NNN` with no preceding name, or a name not in the tree, was not checked, and the point is that the
/// summary says so instead of being silent.
#[test]
fn bare_gate_reports_every_denominator_sam() {
    let (sw, _swept) = tree();
    let d = sw.describe();
    for k in [
        "files_scanned",
        "lines_read",
        "lines_ignored",
        "citations",
        "bare",
        "qualified",
        "mentions",
        "clusters_found",
        "multi_cluster_lines",
        "atoms_found",
        "atoms_checked",
        "atoms_suppressed",
        "atoms_dropped",
        "in_range",
        "anchor_miss",
        "unresolved",
        "unanchored",
        "ignored",
        "reversed_span",
        "range_fail",
        "names_resolved",
        "names_unresolved",
        "script_equivalent_atoms",
        "time_blanked_lines",
    ] {
        assert!(
            d.contains(k),
            "the summary is missing the denominator {k}: {d}"
        );
    }
    // The counts that matter for interpreting a green run must be readable without re-deriving them.
    assert!(
        sw.atoms_checked > 0,
        "nothing was checked, so the summary cannot be read as clean: {d}"
    );
    println!("bare citation gate census: {d}");
}

// ------------------------------------------------------- the marker and the exemptions

/// The corpus convention for a line that is about a citation instead of making one. The marker must suppress
/// exactly its own line and must not leak, because a leaking exemption silently clears whole regions, which is the
/// same false confidence in a new costume.
#[test]
fn bare_gate_ignore_marker_suppresses_exactly_one_line_sam() {
    let (sw, swept) = synth(&[
        "a first one here `arena.rs:3`",
        // The marker travels inside the line's own text, because it suppresses the line carrying it and nothing
        // else. A Rust comment on the preceding line would not reach this synthetic line at all.
        &format!(
            "a marked line `arena.rs:{}` {}",
            IMPOSSIBLE,
            bare::IGNORE_MARKER
        ),
        "a third one here `arena.rs:4`",
    ]);
    let ignored = findings(&swept, Verdict::Ignored);
    assert_eq!(
        ignored.len(),
        1,
        "the marker must suppress exactly the one line carrying it, got {:?}",
        ignored
            .iter()
            .map(|c| (c.site.line, c.atom.value))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        ignored[0].site.line, 2,
        "the suppressed citation is not on the marked line"
    );
    // The marked line cites a line number that cannot exist, so if the marker ever stopped working this test would
    // see a RANGE_FAIL instead of an IGNORED row. That is the point of using an impossible number.
    assert_eq!(
        ignored[0].atom.value, IMPOSSIBLE,
        "the marker test relies on an out-of-range number"
    );
    // Neighbours are untouched.
    let judged: Vec<u32> = swept
        .iter()
        .flat_map(|(_, ls)| ls.iter())
        .flat_map(|l| l.checks.iter())
        .filter(|c| c.verdict != Verdict::Ignored)
        .map(|c| c.site.line)
        .collect();
    assert!(
        judged.contains(&1) && judged.contains(&3),
        "neighbouring lines must still be judged, got {judged:?}"
    );
    // An exemption leaves a trace in the census rather than reducing it.
    assert_eq!(
        sw.ignored, 1,
        "the ignored bucket must be populated: {sw:?}"
    );
    assert_eq!(
        sw.atoms_found,
        sw.atoms_checked + sw.atoms_suppressed,
        "census broke: {sw:?}"
    );
    verify_accounted(&sw, &swept);
}

/// A citation to a file that is not in the tree was not checked, and must never be read as a pass. The retired
/// gate was silent on this class.
#[test]
fn bare_gate_unresolved_name_is_not_a_pass_sam() {
    let (sw, swept) = synth(&[
        "see `definitely-not-a-real-file-sam.md:900`",
        "nor `another-fake-name-sam.rs:1200`",
    ]);
    let un = findings(&swept, Verdict::Unresolved);
    assert_eq!(
        un.len(),
        2,
        "a citation to a file that does not exist must be counted as unchecked, not passed: {sw:?}"
    );
    assert_eq!(sw.in_range, 0, "nothing here could be in range: {sw:?}");
    assert_eq!(
        sw.range_fail, 0,
        "an unresolved name must not be reported as a range failure, that would blame the number: {sw:?}"
    );
    // The sweep is not vacuous, it saw and reported citations; but it proved nothing about their targets.
    assert!(!sw.is_vacuous(), "the sweep did see citations: {sw:?}");
    assert!(
        sw.atoms_range_checked() > 0,
        "an unresolved target still means a comparison was attempted and could not be made: {sw:?}"
    );
    verify_accounted(&sw, &swept);
}

/// A bare coordinate before any name has nothing to inherit. It must appear in the census as UNANCHORED rather
/// than vanish, which is how a blind spot becomes visible.
#[test]
fn bare_gate_unanchored_coordinate_is_counted_sam() {
    let (sw, swept) = synth(&["leading `:42` has no file to inherit", "then `arena.rs:7`"]);
    let un = findings(&swept, Verdict::Unanchored);
    assert_eq!(
        un.len(),
        1,
        "a bare coordinate above any name must be counted, not dropped: {sw:?}"
    );
    assert_eq!(un[0].atom.value, 42);
    assert_eq!(
        un[0].target, "",
        "an unanchored coordinate has no target to name"
    );
    assert!(
        sw.unanchored > 0,
        "the unanchored bucket must be populated: {sw:?}"
    );
    verify_accounted(&sw, &swept);
}

/// A span whose end precedes its start is its own verdict: both numbers can be in range and the claim is still
/// wrong. The retired script could not see the pair at all.
#[test]
fn bare_gate_reversed_span_is_caught_sam() {
    // The coordinates are interpolated from named constants rather than written next to a filename, because a
    // literal reversed span in this file's prose would be a real finding for the whole-tree sweep. That keeps the
    // fixture assertive without needing an exemption, and the text handed to the scanner is unchanged.
    let (sw, swept) = synth(&[
        "the anchor `arena.rs:400`",
        &format!("a reversed span `arena.rs:{}-{}`", SPAN_HIGH, SPAN_LOW),
        &format!("a forward span `arena.rs:{}-{}`", SPAN_LOW, SPAN_HIGH),
    ]);
    let rev = findings(&swept, Verdict::ReversedSpan);
    assert_eq!(
        rev.len(),
        1,
        "a span end below its start must be caught once and only once: {sw:?} offenders: {:?}",
        rev.iter()
            .map(|c| c.shows(repo().root()))
            .collect::<Vec<_>>()
    );
    assert_eq!(
        rev[0].site.line, 2,
        "the reversed verdict landed on the wrong line"
    );
    assert_eq!(
        rev[0].atom.value, 12,
        "the span end is the coordinate being flagged"
    );
    // The forward span must not be flagged, so the check is not simply "second number is smaller than some line".
    let fwd = findings(&swept, Verdict::InRange)
        .into_iter()
        .filter(|c| c.site.line == 3)
        .count();
    assert!(fwd >= 1, "a forward span must pass cleanly: {sw:?}");
    verify_accounted(&sw, &swept);
}

/// Range failure must be reported when a coordinate exceeds its target, and must not be reported when it is inside.
/// `arena.rs` is long enough to give both cases in one tree.
#[test]
fn bare_gate_range_verdict_uses_max_candidate_length_sam() {
    let arena = {
        let r = repo();
        r.resolve("arena.rs")
            .expect("arena.rs must be in the sweep set for this gate to mean anything")
    };
    assert!(
        arena.lines > 10,
        "arena.rs is unexpectedly short ({} lines), the fixture numbers below would not exercise the boundary",
        arena.lines
    );
    let (sw, swept) = synth(&[
        "in range `arena.rs:1`",
        &format!("at the end `arena.rs:{}`", arena.lines),
        &format!("past the end `arena.rs:{}`", arena.lines + 1),
    ]);
    let ok = findings(&swept, Verdict::InRange);
    assert!(
        ok.iter().any(|c| c.site.line == 1 && c.atom.value == 1),
        "line 1 of a real file must be in range: {sw:?}"
    );
    assert!(
        ok.iter()
            .any(|c| c.site.line == 2 && c.atom.value == arena.lines),
        "the last line of a file must be in range, so the comparison is <= and not <: {sw:?}"
    );
    let bad = findings(&swept, Verdict::RangeFail);
    assert_eq!(
        bad.len(),
        1,
        "exactly one coordinate is past end of file: {sw:?}"
    );
    assert_eq!(
        bad[0].site.line, 3,
        "the range failure landed on the wrong line"
    );
    assert_eq!(
        bad[0].target_lines, arena.lines,
        "the failure must report the length it was compared against"
    );
    assert!(
        sw.failures() >= 1,
        "a range failure must be counted as a failure: {sw:?}"
    );
    verify_accounted(&sw, &swept);
}

/// The bare continuation of a qualified citation must be judged against the anchored file, not the file the
/// continuation happens to be near in the candidate list.
#[test]
fn bare_gate_bare_continuation_judges_against_anchor_sam() {
    let arena = repo()
        .resolve("arena.rs")
        .expect("arena.rs must resolve for the bare continuation case");
    let (sw, swept) = synth(&[&format!(
        "`arena.rs:1` then `:{}` and `:{}`",
        arena.lines,
        arena.lines + 50
    )]);
    let ok = findings(&swept, Verdict::InRange);
    assert!(
        ok.iter()
            .any(|c| c.atom.value == arena.lines && c.target == "arena.rs"),
        "the first continuation must be judged against the anchored file: {sw:?}"
    );
    let bad = findings(&swept, Verdict::RangeFail);
    assert!(
        bad.iter().any(|c| c.atom.value == arena.lines + 50),
        "the second continuation must fail against the same anchored file: {sw:?}"
    );
    assert!(
        sw.bare_citations >= 2,
        "both continuations are bare citations: {sw:?}"
    );
    verify_accounted(&sw, &swept);
}

// ------------------------------------------------------- supporting behaviour

/// Range checks must compare against the longest candidate for a basename, matching the landed qualified gate. A
/// basename that appears twice in the tree is a legitimate citation to either copy, and picking the shorter one
/// would invent failures.
#[test]
fn bare_gate_max_candidate_semantics_sam() {
    let r = repo();
    let mut tested = 0usize;
    for name in [
        "README.md",
        "build.rs",
        "Cargo.toml",
        "main.rs",
        "mod.rs",
        "lib.rs",
    ] {
        let cands = r.candidates(name);
        if cands.len() < 2 {
            continue;
        }
        let max = cands.iter().map(|c| c.lines).max().unwrap();
        let min = cands.iter().map(|c| c.lines).min().unwrap();
        let got = r
            .resolve(name)
            .unwrap_or_else(|| panic!("{name} should resolve"))
            .lines;
        assert_eq!(
            got, max,
            "{name}: resolution must take the longest candidate, not the shortest"
        );
        assert!(max >= min, "{name}: candidate lengths are inconsistent");
        tested += 1;
    }
    assert!(
        tested > 0,
        "no duplicated basename found, so max-candidate semantics are untested; either the corpus changed or the \
         candidate walk is broken"
    );
    println!(
        "bare citation gate: max-candidate semantics verified on {tested} duplicated basename(s)"
    );
}

/// Line counts must agree with the numbering the sweep uses, or every range check is off by one. The specific
/// failure is a trailing newline counted as an extra line, which would make a citation to a non-existent final
/// line look valid.
#[test]
fn bare_count_lines_has_no_trailing_newline_phantom_sam() {
    // Scoped to this process, the way the citation gate's scratch directories are. A fixed name would be shared
    // with any other concurrently running copy of this harness, and the `remove_dir_all` at the end of a passing
    // run would then delete a directory another process is still writing into - which turns a green test into an
    // unrelated one failing on a missing file.
    let dir = std::env::temp_dir().join(format!("bare-count-lines-sam-{}", std::process::id()));
    std::fs::create_dir_all(&dir).expect("scratch dir is creatable");
    let with = dir.join("with-newline-sam.txt");
    let without = dir.join("without-newline-sam.txt");
    let empty = dir.join("empty-sam.txt");
    std::fs::write(&with, "a\nb\nc\n").unwrap();
    std::fs::write(&without, "a\nb\nc").unwrap();
    std::fs::write(&empty, "").unwrap();
    assert_eq!(
        count_lines(&with),
        3,
        "a trailing newline must not add a phantom line"
    );
    assert_eq!(
        count_lines(&without),
        3,
        "a final partial line must still count"
    );
    assert_eq!(count_lines(&empty), 0, "an empty file has no lines to cite");
    let _ = std::fs::remove_dir_all(&dir);
}

/// The engine must read the tree through the same scope the retired script enumerated: version-controlled sources,
/// docs, and scripts, and not the probe scratch area. A scope change here changes what a green run means.
#[test]
fn bare_gate_sweep_scope_is_the_declared_one_sam() {
    let r = repo();
    let files = r.sweep_files().expect("the sweep set must be enumerable");
    assert!(
        !files.is_empty(),
        "the sweep set is empty, so the gate proves nothing"
    );
    let exts = ["rs", "md", "sh", "toml"];
    for f in &files {
        let e = f.extension().and_then(|x| x.to_str()).unwrap_or("");
        assert!(
            exts.contains(&e),
            "{} is outside the declared file types {exts:?}",
            f.display()
        );
        let s = f.to_string_lossy().replace('\\', "/");
        assert!(
            !s.contains("probes-sam"),
            "probe scratch files are not citations to gate, and they inflate the census: {s}"
        );
    }
    // Both a source tree and a documentation tree must be represented, or the scope silently narrowed.
    let has_rs = files
        .iter()
        .any(|f| f.extension().is_some_and(|e| e == "rs"));
    let has_md = files
        .iter()
        .any(|f| f.extension().is_some_and(|e| e == "md"));
    assert!(
        has_rs && has_md,
        "the sweep set must cover both code and docs (rs present: {has_rs}, md present: {has_md})"
    );
    println!(
        "bare citation gate scope: {} files across {} type(s)",
        files.len(),
        exts.len()
    );
}

// ---------------------------- the exemptions and denominators a green run reports must be attributable

/// Every verdict class, listed here rather than derived, so that adding a verdict to the engine without deciding
/// whether it is fatal is a compile failure in this file instead of a silent gap in the census.
const ALL_VERDICTS: [Verdict; 7] = [
    Verdict::InRange,
    Verdict::AnchorMiss,
    Verdict::Unresolved,
    Verdict::Unanchored,
    Verdict::Ignored,
    Verdict::ReversedSpan,
    Verdict::RangeFail,
];

/// What the gate refuses must be a closed, stated set.
///
/// `is_failure` is the definition of fatal, and it is only reachable through the counters today: the headline gate
/// asks for zero RANGE_FAIL and zero REVERSED_SPAN rows by name. If `is_failure` ever disagreed with those two
/// variants, the census would still print, the buckets would still add up, and a class of broken citation would
/// stop being fatal without any test noticing. Pinning the equivalence per variant makes that a failure.
#[test]
fn bare_gate_fatal_set_is_exactly_the_two_refused_verdicts_sam() {
    for v in ALL_VERDICTS {
        let expected = matches!(v, Verdict::RangeFail | Verdict::ReversedSpan);
        assert_eq!(
            v.is_failure(),
            expected,
            "{v:?} must be fatal if and only if it is a range failure or a reversed span"
        );
        // Each class has a distinct report label, so a reviewer can tell the buckets apart in a recorded run.
        assert!(!v.label().is_empty(), "{v:?} has no label for the report");
    }
    let mut labels: Vec<&str> = ALL_VERDICTS.iter().map(|v| v.label()).collect();
    labels.sort_unstable();
    let unique = labels.len();
    assert_eq!(
        unique,
        ALL_VERDICTS.len(),
        "two verdicts share a label, so a recorded census cannot be read back: {labels:?}"
    );
}

/// The collector of fatal rows and the counters of fatal rows must describe one population.
///
/// Two independent paths reach the same number: the sweep increments RANGE_FAIL per verdict, and `failures()`
/// filters every check by `is_failure`. They are written separately, so they can drift.
#[test]
fn bare_gate_failure_collector_agrees_with_the_counters_sam() {
    let (sw, swept) = tree();
    let collected = bare::failures(&swept);
    assert_eq!(
        collected.len(),
        sw.failures(),
        "failures() collected {} check(s) while the counters report {} ({} range + {} reversed)",
        collected.len(),
        sw.failures(),
        sw.range_fail,
        sw.reversed_span
    );
    for c in &collected {
        assert!(
            c.verdict.is_failure(),
            "failures() yielded a non-fatal row: {c}"
        );
    }
    // The per-verdict retriever must be able to produce every row the collector found, so a fatal verdict can
    // never be counted without also being reportable with its site and written form.
    let by_class =
        findings(&swept, Verdict::RangeFail).len() + findings(&swept, Verdict::ReversedSpan).len();
    assert_eq!(
        by_class,
        collected.len(),
        "the fatal rows reachable per verdict differ from the fatal population"
    );
    // The headline gate's own claim, restated so this test fails for the same reason the gate would.
    assert!(
        collected.is_empty(),
        "{} fatal citation(s): {:?}",
        collected.len(),
        collected
            .iter()
            .take(5)
            .map(|c| c.to_string())
            .collect::<Vec<_>>()
    );
}

/// The per-line exemption flags must be the source of the aggregate denominators, not a parallel guess.
///
/// `time_blanked_lines` and `lines_ignored` appear in the summary so a green run states what it exempted. An
/// aggregate cannot show whether the exemption fired on the line that caused it. A clock reading is
/// coordinate-shaped, and a marker line is deliberately exempt: both must be attributable, and a widening of
/// either pattern must be visible per line rather than as an unexplained dip in coverage.
#[test]
fn bare_gate_line_exemptions_are_attributable_sam() {
    let sc = Scanner::new();
    // A time of day is blanked before matching, so it yields no coordinate at all.
    let plain = sc.scan("deployed at 07:15 and again at 07:15:31");
    assert!(
        plain.time_blanked,
        "a clock reading must be recorded as blanked: {plain:?}"
    );
    assert_eq!(
        plain.atoms(),
        0,
        "a blanked time of day must yield no coordinate: {:?}",
        plain.iter().map(|c| &c.raw).collect::<Vec<_>>()
    );
    assert!(
        plain.is_empty(),
        "no citation survives the blanking: {plain:?}"
    );
    // A citation line without a time must not pick up the flag.
    let cited = sc.scan("see `arena.rs:12`");
    assert!(
        !cited.time_blanked,
        "a plain citation line is not time-blanked: {cited:?}"
    );
    assert_eq!(cited.len(), 1, "one citation on the fixture line");
    assert_eq!(cited.atoms(), 1, "one coordinate on the fixture line");
    assert_eq!(
        cited.coords(),
        vec![12],
        "the coordinate is readable in document order"
    );
    // Blanking preserves length, which is what makes an offset into the blanked text an offset into the original.
    // If that broke, every citation offset and the anchor walk would point at the wrong bytes.
    let src = "at 07:15 see `arena.rs:12`";
    let (blanked, changed) = sc.blank_times(src);
    assert!(changed);
    assert_eq!(
        blanked.len(),
        src.len(),
        "blanking must not change the line's byte length"
    );
    assert_eq!(
        &blanked[3..8],
        "     ",
        "the five bytes of the time become spaces"
    );
    assert_eq!(
        &blanked[8..],
        &src[8..],
        "text after the time is preserved byte for byte"
    );

    // Through a sweep, the per-line flags must be exactly the aggregate they feed.
    let (sw, swept) = synth(&[
        "deployed at 07:15",
        "see `arena.rs:1`",
        &format!("again 09:30 plus `arena.rs:2` {}", bare::IGNORE_MARKER),
    ]);
    let blanked_lines: Vec<u32> = swept
        .iter()
        .flat_map(|(_, ls)| ls.iter())
        .filter(|l| l.time_blanked)
        .map(|l| l.site.line)
        .collect();
    assert_eq!(
        blanked_lines,
        vec![1, 3],
        "only the two clock-bearing lines are attributed"
    );
    assert_eq!(
        sw.time_blanked_lines,
        blanked_lines.len(),
        "aggregate and attribution disagree: {sw:?}"
    );
    let marker_lines: Vec<u32> = swept
        .iter()
        .flat_map(|(_, ls)| ls.iter())
        .filter(|l| l.ignored_line)
        .map(|l| l.site.line)
        .collect();
    assert_eq!(
        marker_lines,
        vec![3],
        "the marker must attribute its own line only"
    );
    assert_eq!(
        sw.lines_ignored,
        marker_lines.len(),
        "the ignored-line aggregate disagrees: {sw:?}"
    );
    // The marker exempts the coordinate on line 3 rather than hiding it: it is found, checked, and verdicted.
    assert_eq!(
        sw.ignored, 1,
        "the exempted coordinate leaves a trace: {sw:?}"
    );
    verify_accounted(&sw, &swept);
}

/// The engine's coordinate count must be the sum of the atom vectors it reports, everywhere.
///
/// `atoms()` and `atoms_found` are the population every identity is built on, while `accounting_gaps` compares
/// found against checked plus suppressed. If the two were derived from different things, a coordinate lost inside
/// the parser would balance out instead of failing.
#[test]
fn bare_gate_citation_atom_counts_are_internally_consistent_sam() {
    let sc = Scanner::new();
    // A ratio is matched and then suppressed: found-but-exempt, never silently dropped.
    let ratio = sc.scan("a 12:1 ratio");
    assert!(
        !ratio.is_empty(),
        "the ratio is still citation-shaped: {ratio:?}"
    );
    assert!(
        ratio.iter().all(|c| c.suppressed),
        "every match on a ratio line must be flagged suppressed: {:?}",
        ratio
            .iter()
            .map(|c| (&c.raw, c.suppressed))
            .collect::<Vec<_>>()
    );
    // A dash span is one citation holding two coordinates, which is the retired token's blind spot.
    let span = sc.scan("see `arena.rs:12-40`");
    assert_eq!(span.len(), 1, "a span is one citation, not two");
    assert_eq!(span.atoms(), 2, "and it carries both ends");
    assert_eq!(
        span.coords(),
        vec![12, 40],
        "both ends read in document order"
    );
    // Prose with nothing citation-shaped is genuinely empty.
    let none = sc.scan("prose with no coordinates at all");
    assert!(none.is_empty(), "prose must yield no citations: {none:?}");
    assert_eq!(none.atoms(), 0);

    // And over the real tree: the tally must be the atom vectors added up.
    let (_, swept) = tree();
    let by_vectors: usize = swept
        .iter()
        .flat_map(|(_, ls)| ls.iter())
        .map(|l| l.atoms_found())
        .sum();
    let by_tally: usize = swept.iter().map(|(t, _)| t.atoms_found).sum();
    assert_eq!(
        by_vectors, by_tally,
        "atoms_found is not the sum of the per-line atom counts, so the accounting identity compares two \
         different populations: accessors={by_vectors} tally={by_tally}"
    );
}

/// The retired-pattern count must reach the aggregate through the per-line field, and the surplus the gate exists
/// to claim must be visible line by line.
///
/// The coverage test asserts the tree totals differ. That can hold while one unrelated shape accounts for the
/// whole difference, and it can hide a tally that lost counts on the way up. Per-line summation pins the
/// aggregation; the line-level distribution is what justifies the claim being made.
#[test]
fn bare_gate_script_equivalent_atoms_reach_the_aggregate_sam() {
    let (sw, swept) = tree();
    let sum_script: usize = swept
        .iter()
        .flat_map(|(_, ls)| ls.iter())
        .map(|l| l.script_atoms)
        .sum();
    assert_eq!(
        sum_script, sw.script_atoms,
        "the per-line retired-pattern counts do not add up to the aggregate denominator: lines={sum_script} \
         sweep={}",
        sw.script_atoms
    );
    // Where the two disagree on a line, the engine must be the one seeing more, never less.
    let mut behind = 0usize;
    let mut ahead = 0usize;
    for l in swept.iter().flat_map(|(_, ls)| ls.iter()) {
        if l.script_atoms == 0 {
            continue;
        }
        if l.atoms_found() < l.script_atoms {
            behind += 1;
        } else if l.atoms_found() > l.script_atoms {
            ahead += 1;
        }
    }
    assert_eq!(
        behind, 0,
        "{behind} line(s) where the engine found fewer coordinates than the retired pattern, so the superset \
         property fails locally even though the tree total looks fine"
    );
    assert!(
        ahead > 0,
        "no single line shows a coordinate the retired token could not hold, so the superset claim is not \
         demonstrated at line granularity"
    );
    println!(
        "bare citation gate line-level coverage: {} line(s) carry extra coordinates, retired-pattern total {}",
        ahead, sw.script_atoms
    );
}

/// A fatal row must state the bound it failed against, and an in-range row must show the line it points at.
///
/// `row` is the field that makes a verdict readable without opening a file. For a number past end of file there is
/// no line to show, and fabricating one would be worse than leaving it empty.
#[test]
fn bare_gate_rows_carry_their_evidence_sam() {
    let arena = repo()
        .resolve("arena.rs")
        .expect("arena.rs must resolve to build a row-evidence fixture");
    let (sw, swept) = synth(&[&format!("`arena.rs:1` then `arena.rs:{}`", IMPOSSIBLE)]);
    let ok = findings(&swept, Verdict::InRange);
    assert_eq!(
        ok.len(),
        1,
        "the in-range coordinate must be judged: {sw:?}"
    );
    assert!(
        ok[0].row.is_some(),
        "an in-range row must show the cited line, so a reviewer sees both sides in one pass"
    );
    assert_eq!(
        ok[0].target_lines, arena.lines,
        "the pass must record what it was measured against"
    );
    let bad = findings(&swept, Verdict::RangeFail);
    assert_eq!(bad.len(), 1, "the impossible coordinate must fail: {sw:?}");
    assert!(
        bad[0].row.is_none(),
        "a coordinate past end of file cannot name a line, so a row here would be invented: {:?}",
        bad[0].row
    );
    assert_eq!(
        bad[0].target_lines, arena.lines,
        "a failure must report the bound it exceeded"
    );
    assert_eq!(sw.failures(), 1, "exactly one fatal row: {sw:?}");
    verify_accounted(&sw, &swept);
}

/// The inspection accessors must return the objects a sweep actually uses.
///
/// `scanner()` and `repo()` exist so a caller can explain a verdict by re-scanning the same shape. If the scanner
/// handed back a fresh one built from different patterns, an explanation produced that way would not describe the
/// scan that issued the verdict, which is the same class of false confidence the retired gate had.
#[test]
fn bare_gate_inspection_accessors_are_the_objects_in_use_sam() {
    let r = repo();
    let mut s = Sweeper::new(&r);
    assert_eq!(
        s.repo().root(),
        r.root(),
        "the sweeper must hold the repo it was opened with"
    );
    let line = "`arena.rs:1`, `:2` and `:3`";
    assert_eq!(
        s.scanner().scan(line).atoms(),
        3,
        "three coordinates on the fixture line"
    );
    // The accessor's scanner is the same one a real sweep used: identical counts over the whole file's text.
    let path = s
        .repo()
        .resolve("arena.rs")
        .expect("arena.rs resolves")
        .path;
    let text = std::fs::read_to_string(&path).expect("arena.rs is readable");
    let lines: Vec<&str> = text.lines().collect();
    let via_accessor: usize = lines.iter().map(|l| s.scanner().scan(l).atoms()).sum();
    let (sw, swept) = s.sweep(&[path]);
    assert_eq!(
        via_accessor,
        sw.atoms_found,
        "the accessor's scanner disagrees with the scanner the sweep used on the same {} lines",
        lines.len()
    );
    let per_line: usize = swept
        .iter()
        .flat_map(|(_, ls)| ls.iter())
        .map(|l| l.atoms_found())
        .sum();
    assert_eq!(
        per_line, via_accessor,
        "per-line scans and the sweep disagree"
    );
}

/// Whether an upstream tree is in scope must be stated, because it changes which file a name resolves to.
///
/// The candidate walk consults the upstream roots before the local tree, so a bare basename can resolve to an
/// upstream header and a verdict is then a claim about a file outside this repository. That is the retired gate's
/// behaviour and it is legitimate, but a green run that silently resolved names outside the tree under review is
/// not describing what anyone asked about.
#[test]
fn bare_gate_upstream_scope_is_stated_sam() {
    let r = repo();
    match r.upstream() {
        Some(p) => {
            assert!(
                p.is_dir(),
                "a recorded upstream root must be a directory: {}",
                p.display()
            );
            println!(
                "bare citation gate: upstream tree in scope at {}",
                p.display()
            );
        }
        None => println!("bare citation gate: no upstream tree, so every candidate is local"),
    }
    // The scope claim must be checkable against the resolution the sweep actually performs: every candidate the
    // engine offers is under one of the stated roots and is a real file.
    let local = r.root();
    for name in ["arena.rs", "lib.rs", "Cargo.toml"] {
        for c in r.candidates(name) {
            let under_local = c.path.starts_with(local);
            let under_up = r.upstream().is_some_and(|u| c.path.starts_with(u));
            assert!(
                under_local || under_up,
                "{name} resolved to {}, which is in neither the repository nor the upstream tree",
                c.path.display()
            );
            assert!(
                c.path.is_file(),
                "{name} resolved to a non-file: {}",
                c.path.display()
            );
            assert!(
                c.lines > 0,
                "{name} resolved to an empty file, so no citation can be in range: {}",
                c.path.display()
            );
        }
    }
}

/// The accounting identity must hold file by file, not only in the whole-run total.
///
/// `accounting_gaps` checks per line and `verify_accounted` checks the sweep total, but the per-file tally is what
/// a recorded run prints, and it is the level at which a file could gain and lose coordinates in equal measure and
/// still look clean in aggregate. `FileTally::unaccounted_atoms` and `FileTally::failures` are that level's own
/// statement of the two identities, so they are asserted against the per-file fields rather than left unused.
#[test]
fn bare_gate_accounting_holds_per_file_sam() {
    let (sw, swept) = tree();
    let mut sum_failures = 0usize;
    let mut worst: usize = 0;
    for (t, scans) in &swept {
        // `scans` is empty only for a file with no lines at all, which then has every counter at zero and closes
        // trivially below. The name comes from the line rows because the tally itself does not carry a path.
        let name = scans
            .first()
            .map(|l| l.site.path.to_string_lossy().to_string())
            .unwrap_or_else(|| "<file with no lines>".to_string());
        assert_eq!(
            t.unaccounted_atoms(),
            0,
            "{}: atoms_found ({}) is not atoms_checked ({}) + atoms_suppressed ({}), so this file's census is \
             not closed",
            name,
            t.atoms_found,
            t.atoms_checked,
            t.atoms_suppressed
        );
        assert_eq!(
            t.atoms_found,
            t.atoms_checked + t.atoms_suppressed,
            "{}: the file-level coordinate census does not add up: {t:?}",
            name
        );
        assert_eq!(
            t.failures(),
            t.range_fail + t.reversed_span,
            "{}: the fatal count must be exactly the two refused classes",
            name
        );
        // A file's verdict buckets must equal its checked population, independently of its neighbours.
        assert_eq!(
            t.atoms_checked,
            t.in_range
                + t.anchor_miss
                + t.unresolved
                + t.unanchored
                + t.ignored
                + t.reversed_span
                + t.range_fail,
            "{}: verdict buckets do not equal the checked population: {t:?}",
            name
        );
        // And the per-line rows must land in the buckets the file claims, so a tally cannot be filled without
        // producing the rows that justify it.
        let by_verdict = t.range_fail + t.reversed_span;
        let by_rows: usize = scans
            .iter()
            .flat_map(|l| l.verdict(Verdict::RangeFail))
            .count()
            + scans
                .iter()
                .flat_map(|l| l.verdict(Verdict::ReversedSpan))
                .count();
        assert_eq!(
            by_rows, by_verdict,
            "{}: {} fatal row(s) found per line but the file counts {}",
            name, by_rows, by_verdict
        );
        sum_failures += t.failures();
        worst = worst.max(t.failures());
    }
    // Summing per file must reproduce the whole-run figure.
    assert_eq!(
        sum_failures,
        sw.failures(),
        "per-file fatal counts sum to {sum_failures} but the sweep reports {}",
        sw.failures()
    );
    assert_eq!(
        worst, 0,
        "no file may carry a fatal citation for the gate to be green"
    );
    println!(
        "bare citation gate per-file accounting: {} file(s) closed individually",
        swept.len()
    );
}

/// The counter for each verdict class must equal the number of rows carrying that verdict.
///
/// The census is incremented by a `match` over the row's own verdict while the rows come from `judge`, so the two
/// can only disagree if something routes a verdict to the wrong bucket. Summing the buckets, which is what
/// `verify_accounted` does, is blind to a swap: sending REVERSED_SPAN into the in-range counter leaves the total,
/// the found/checked identity and the fatal population all still correct, while the printed census tells a
/// reviewer that a reversed span passed. That exact swap survived every other assertion in this file until this
/// one existed, so the counter a run reports has to be derivable from the rows a run can show.
///
/// Runs on a fixture built to populate all seven classes and again on the real tree, since a class with zero rows
/// on one source still has to be checked where it occurs.
fn bucket(t: &bare::FileTally, v: Verdict) -> usize {
    match v {
        Verdict::InRange => t.in_range,
        Verdict::AnchorMiss => t.anchor_miss,
        Verdict::Unresolved => t.unresolved,
        Verdict::Unanchored => t.unanchored,
        Verdict::Ignored => t.ignored,
        Verdict::ReversedSpan => t.reversed_span,
        Verdict::RangeFail => t.range_fail,
    }
}

fn sweep_bucket(s: &bare::Sweep, v: Verdict) -> usize {
    match v {
        Verdict::InRange => s.in_range,
        Verdict::AnchorMiss => s.anchor_miss,
        Verdict::Unresolved => s.unresolved,
        Verdict::Unanchored => s.unanchored,
        Verdict::Ignored => s.ignored,
        Verdict::ReversedSpan => s.reversed_span,
        Verdict::RangeFail => s.range_fail,
    }
}

/// Asserts, per verdict class, that the sweep counter, the sum of the per-file counters, and the rows reachable
/// through `findings` are one number. Any of the three drifting means a green census is describing a population
/// that the reportable rows do not support.
fn assert_counters_match_rows(
    sw: &bare::Sweep,
    swept: &[(bare::FileTally, Vec<bare::LineScan>)],
    where_: &str,
) {
    for v in ALL_VERDICTS {
        let rows = findings(swept, v).len();
        let total = sweep_bucket(sw, v);
        assert_eq!(
            total,
            rows,
            "{where_}: the {} counter reports {total} but {rows} row(s) carry that verdict, so the census and the \
             reportable rows disagree",
            v.label()
        );
        let per_file: usize = swept.iter().map(|(t, _)| bucket(t, v)).sum();
        assert_eq!(
            per_file,
            total,
            "{where_}: {} counts differ between the per-file tallies ({per_file}) and the sweep ({total}), so \
             folding a file into the total lost or invented rows",
            v.label()
        );
        // Every row of a class must name a site and a written form, or a reviewer cannot act on it.
        for c in findings(swept, v) {
            assert!(c.site.line > 0, "{} row has no line number: {c}", v.label());
            assert!(
                !c.citation.raw.is_empty(),
                "{} row has no written form: {c}",
                v.label()
            );
            assert_eq!(
                c.verdict,
                v,
                "findings({}) returned a row verdicted {:?}",
                v.label(),
                c.verdict
            );
        }
    }
}

#[test]
fn bare_gate_verdict_counters_match_their_rows_sam() {
    let (arena, ctm) = {
        let r = repo();
        (
            r.resolve("arena.rs")
                .expect("arena.rs must resolve for the verdict fixture"),
            r.resolve("Cargo.toml")
                .expect("Cargo.toml must resolve for the verdict fixture"),
        )
    };
    assert!(
        arena.lines > ctm.lines + 5,
        "the anchor-miss case needs a long file to recover against and a short one to miss, got arena={} \
         manifest={}",
        arena.lines,
        ctm.lines
    );
    // Every coordinate is interpolated from a named constant or a resolved length, never written as a literal
    // `name.ext:NNN` in this file's prose, because this file is itself swept by the whole-tree assertions and a
    // literal out-of-range citation here would be reported as a real finding.
    let lines: Vec<String> = vec![
        // UNANCHORED: a bare coordinate before any name has been seen in the file.
        format!("bare first `:{}`", ctm.lines),
        // IN_RANGE: a coordinate its own file holds.
        "in range `arena.rs:1`".to_string(),
        // UNRESOLVED: a name that matches no file, with a number no other name in the file can hold either, so
        // recovery cannot turn the miss into an anchor miss and the coordinate genuinely went unchecked.
        format!(
            "unresolvable `definitely-not-a-real-file-sam.md:{}`",
            IMPOSSIBLE
        ),
        // RANGE_FAIL: a number no file in the tree can hold, so recovery finds nothing either.
        format!("past everything `arena.rs:{}`", IMPOSSIBLE),
        // REVERSED_SPAN: both ends are in range for arena.rs, so only the ordering can fail.
        format!("reversed span `arena.rs:{}-{}`", SPAN_HIGH, SPAN_LOW),
        // IGNORED: the marker exempts its own line, and the number on it is impossible, so a marker that stopped
        // working would show up as a range failure rather than as a silent pass.
        format!(
            "marker line `arena.rs:{}` {}",
            IMPOSSIBLE,
            bare::IGNORE_MARKER
        ),
        // ANCHOR_MISS: out of range for the manifest it names, but recoverable against arena.rs, which the same
        // file also cites. Not fatal, because the attribution of a bare coordinate is a guess.
        format!("mis-anchored `Cargo.toml:{}`", ctm.lines + 30),
    ];
    let refs: Vec<&str> = lines.iter().map(String::as_str).collect();
    let (sw, swept) = synth(&refs);
    // Preconditions: a class with no rows here cannot be cross-checked, so the fixture has to produce all seven.
    // This asks the rows rather than the counters, because a counter is exactly what may be broken: reading it
    // here would report "the fixture produced no row" when rows exist and only the tally was misrouted.
    for v in ALL_VERDICTS {
        assert!(
            !findings(&swept, v).is_empty(),
            "the fixture produced no {} row, so that class is not cross-checked here",
            v.label()
        );
    }
    assert_counters_match_rows(&sw, &swept, "full-coverage fixture");
    verify_accounted(&sw, &swept);
    // The fatal population of this fixture is exactly the two refused classes, once each.
    assert_eq!(
        sw.failures(),
        2,
        "one range failure and one reversed span: {sw:?}"
    );

    // Again over the real tree, where the distribution is whatever the corpus happens to be.
    let (sw2, swept2) = tree();
    assert_counters_match_rows(&sw2, &swept2, "repository sweep");
    println!(
        "bare citation gate counter/row cross-check: 7 verdict classes over the fixture and {} swept file(s)",
        swept2.len()
    );
}

// ---------------------------------------------------------------------------
// Process level: what `run-gates-sam.sh` actually consumes from `fib-bare-sam`.
//
// Everything above drives the library. That is not the interface the runner uses: it execs the program, merges
// the two streams into a log (`run-gates-sam.sh:606`), reads `tail -1` for `N citation(s)` and
// `N file(s) scanned` by exact pattern, greps for a line beginning `RANGE_FAIL`, and branches on the exit code
// (0 ok, 2 loud skip, otherwise violation). A library test cannot observe an exit code, a stream assignment, or
// the summary's *wording*, all of which are the contract. So those are asserted here by spawning the binary.
//
// # Why the oracle is a checked-in shell log, not a live shell run
//
// `tests/data/bare-shell-sam.log` is the verbatim output of `scripts/check-bare-citations-sam.sh` captured at the
// clean submodule commit, on the same tree this gate sweeps. It is the shell's recorded answer, pinned as text,
// exactly as `tests/data/doc-warnings-sam.log` pins the doc stage for `runner_gate_sam.rs`. The gates below check
// the binary against that oracle and against the *runner's own extraction regexes*, so they keep passing after
// the script is deleted: a fixture written by hand would only prove the Rust agrees with itself, whereas this
// proves it agrees with what the shell recorded, which is what had to be true before deletion.
//
// The counts are floors, not equalities, because the engine is deliberately a superset: it finds every cluster
// on a line and every coordinate in a dash span, where the shell's tokenizer held at most one coordinate per
// token and examined only the first cluster. On the captured tree that is 6270 citations against the shell's
// 6257. `range_fail` is asserted equal (both zero here) because that is the fatal field the runner branches on;
// growth in the non-fatal citation count is allowed, a fall in the checked population is not.

use std::fs;
use std::path::Path;

/// The built `fib-bare-sam`, so a gate asserts about the process and not only the library. Cargo sets this for
/// integration tests of the same package; it is the only supported way to reach the binary under test.
fn bare_bin() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_fib-bare-sam"))
}

/// A checked-in fixture path under `tests/data`.
fn data(name: &str) -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests")
        .join("data")
        .join(name)
}

struct ProcRun {
    stdout: String,
    stderr: String,
    status: i32,
}

/// Run `args` through the binary from the repository root, capturing the two streams separately with a budget,
/// so a hang is distinguishable from normal work. The merged log the runner greps is `stdout + stderr`; keeping
/// them apart here lets a gate assert which stream a line belongs on.
fn run_bare(r: &Repo, args: &[&str], budget: u64) -> ProcRun {
    let mut cmd = std::process::Command::new(bare_bin());
    // Enforcement is pinned here for the same reason the quote suite pins it in `run_capture`: these invocations
    // assert the screen's own exit status, and `cli_out_of_range_is_fatal_and_self_consistent_sam` asserts status 1
    // outright. Advisory is the default now, so clearing the environment would leave every status-1 assertion here
    // measuring the advisory 0, a blind green. The advisory arm is tested by a test that sets the environment itself.
    cmd.env("FIBMALLOC_CITATION_STRICT", "1")
        .env_remove("FIBMALLOC_CITATION_DEV");
    // FIBMALLOC_REPO must be explicit: cargo hands every spawned test a CARGO_MANIFEST_DIR, and the binary's
    // discovery prefers the sibling checkout that implies over the cwd. Pinning it keeps a scratch-cwd run
    // pointing at the real tree, which is what the citation floors were measured against.
    cmd.current_dir(r.root())
        .env("FIBMALLOC_REPO", r.root())
        .args(args);
    // A per-invocation suffix, because these tests run on threads that share one process id: the pid alone would
    // make two runs collide on the same capture directory and one would delete the other's output mid-read.
    static SEQ: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = SEQ.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("fib-baresam-cap-{}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("capture scratch");
    let outp = dir.join("stdout");
    let errp = dir.join("stderr");
    cmd.stdout(std::process::Stdio::from(
        fs::File::create(&outp).expect("stdout file"),
    ))
    .stderr(std::process::Stdio::from(
        fs::File::create(&errp).expect("stderr file"),
    ));
    let mut child = cmd.spawn().expect("spawn fib-bare-sam");
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(budget);
    let status = loop {
        match child.try_wait() {
            Ok(Some(st)) => break st,
            Ok(None) if std::time::Instant::now() < deadline => {
                std::thread::sleep(std::time::Duration::from_millis(50))
            }
            Ok(None) => {
                let _ = child.kill();
                let _ = child.wait();
                let _ = fs::remove_dir_all(&dir);
                panic!("fib-bare-sam exceeded its {budget} s budget");
            }
            Err(e) => {
                let _ = fs::remove_dir_all(&dir);
                panic!("wait on fib-bare-sam: {e}");
            }
        }
    };
    let stdout = fs::read_to_string(&outp).expect("captured stdout");
    let stderr = fs::read_to_string(&errp).expect("captured stderr");
    let _ = fs::remove_dir_all(&dir);
    ProcRun {
        stdout,
        stderr,
        status: status.code().unwrap_or(-1),
    }
}

/// Reproduce the runner's two extractions verbatim: `[0-9]+ citation(s)` and `[0-9]+ file(s) scanned` off the
/// last line of the merged log. Returns (files, citations) or None if either pattern fails, which is itself the
/// gate: a reworded summary that the shell matched but the port does not would read to the runner as `0`.
fn runner_extracts(merged_tail: &str) -> Option<(usize, usize)> {
    let num = |pat: &str| -> Option<usize> {
        let re = regex::Regex::new(pat).expect("valid regex");
        re.find(merged_tail)
            .and_then(|m| regex::Regex::new("[0-9]+").unwrap().find(m.as_str()))
            .and_then(|m| m.as_str().parse().ok())
    };
    let cites = num(r###"[0-9]+ citation\(s\)"###);
    let files = num(r###"[0-9]+ file\(s\) scanned"###);
    Some((files?, cites?))
}

/// The shell oracle, parsed once: per-file (name, citations, range_fail) and the aggregate (files, citations,
/// range_failures). The oracle is text the shell produced; the gate compares the binary to it.
struct Oracle {
    files: Vec<(String, usize, usize)>,
    agg: (usize, usize, usize),
    range_fail_rows: usize,
}

fn parse_log(text: &str) -> Oracle {
    let re_file =
        regex::Regex::new(r###"check-bare-citations: (\d+) in (\S+); range_fail=(\d+)"###)
            .expect("valid");
    let re_agg = regex::Regex::new(
        r###"check-bare-citations: (\d+) file\(s\) scanned, (\d+) citation\(s\), (\d+) range failure\(s\)"###,
    )
    .expect("valid");
    let mut files = Vec::new();
    let mut agg = (0, 0, 0);
    for line in text.lines() {
        if let Some(caps) = re_file.captures(line) {
            files.push((
                caps[2].to_string(),
                caps[1].parse().unwrap(),
                caps[3].parse().unwrap(),
            ));
        } else if let Some(caps) = re_agg.captures(line) {
            agg = (
                caps[1].parse().unwrap(),
                caps[2].parse().unwrap(),
                caps[3].parse().unwrap(),
            );
        }
    }
    let rows = text.lines().filter(|l| l.starts_with("RANGE_FAIL")).count();
    Oracle {
        files,
        agg,
        range_fail_rows: rows,
    }
}

/// A checker the shell swept that has since been retired from the tree. The shell logged each of these as one of
/// the 44 files it scanned (`scripts/check-bare-citations-sam.sh`: 10 citations, range_fail 0;
/// `scripts/check-topology-footprint-sam.sh`: 0 citations, range_fail 0), so deleting one drops the port's sweep by
/// a file and removes its citations from any total. The oracle itself stays frozen: it is the shell's recorded
/// answer, the whole point of the durable proof. The assertions below therefore subtract each retired file's
/// contribution *only once it is absent*, so one helper is exact against the live shell during a parity window and
/// still true after `git rm`, rather than encoding 44 and 6257 as if the tree were immutable.
///
/// This is a list, not a constant, because retirement is a sequence: the bare checker went first, the footprint
/// checker next, and a single-name expectation silently breaks on the second deletion.
const RETIRED_SCRIPTS: &[&str] = &[
    "scripts/check-bare-citations-sam.sh",
    "scripts/check-topology-footprint-sam.sh",
];

/// Files added to the swept prefixes *after* the shell capture was taken. The capture is a frozen 44-file run with
/// no commit stamp in it, so the drift cannot be derived from the log and has to be declared.
///
/// `RETIRED_SCRIPTS` already made the expectation presence-aware for *deletions*; this list is the other half of
/// the same symmetry. Without it the gate asserts a corpus that grows on its own, so it fails for every lane that
/// adds a document or a test - which is what happened: fourteen swept files had landed since the capture, the
/// sweep reported 56 against an expected 44 (42 after retirements), and the failure looked like a regression in
/// the port rather than growth of the tree.
///
/// A new swept file that is not listed here is *still* a failure, and the message names it, so this is a
/// declaration rather than a licence to stop counting. One line added to this list is the whole cost.
///
/// Untracked files are deliberately NOT exempted wholesale. The sweep set comes from
/// `git ls-files --cached --others --exclude-standard`, so an untracked document in a swept prefix is really
/// scanned, and hiding that behind a blanket exemption would let scratch files enter and leave the corpus
/// without the gate noticing. The non-vacuity of that rule was proven by temporarily removing one entry: the
/// test failed and named the file.
const POST_CAPTURE_FILES: &[&str] = &[
    "docs-sam/api-crust-rtm-sam.md",
    "docs-sam/citation-runs-sam.md",
    "docs-sam/fibmalloc-build-sam.md",
    "docs-sam/fibmalloc-coverage-faq-sam.md",
    "docs-sam/fibmalloc-implementation-status-sam.md",
    // The evidence witness, added when 5d2ad7e split the README's stamp history out into docs-sam. It carries
    // file:line coordinates, so it belongs to the bare-citation sweep rather than being exempt from it.
    "docs-sam/fibmalloc-progress-evidence-sam.md",
    "docs-sam/fibmalloc-requirements-traceability-sam.md",
    "docs-sam/fibmalloc-test-harness-sam.md",
    "docs-sam/fibmalloc-unit-map-sam.md",
    "docs-sam/fibmalloc-usage-sam.md",
    "docs-sam/u10-review-goat-sam.md",
    "docs-sam/u10-review-sam.md",
    "fibmalloc-core/tests/resize_exhaustion_sam.rs",
    "fibmalloc-core/tests/uc01_sizes_test.rs",
    "fibmalloc-core/tests/uc02_realloc_test.rs",
    // Row 5's core-altitude breadth matrix, and the miri-tier no-boot companion. Both carry file:line
    // coordinates, so they belong to the sweep rather than being exempt from it. Declared, not ignored:
    // `cli_default_sweep_satisfies_the_runner_contract_sam` fails on an undeclared file precisely so a new
    // swept file is a decision someone made.
    "fibmalloc-core/tests/uc10_zeroed_miri_sam.rs",
    // The miri positive control for row 5. Declared for the same reason as the tier above: the bare sweep
    // covers every file in the tree, so an undeclared addition fails the contract gate whether or not a
    // mutation round runs it. This one is not a round oracle - it is `#[ignore]`d and run by hand under the
    // interpreter - but it still carries citations, so it still has to be clean.
    "fibmalloc-core/tests/uc10_zeroed_miri_control_sam.rs",
    "fibmalloc-core/tests/uc10_zeroed_test.rs",
    "fibmalloc-core/tests/uc_slice_test.rs",
    "scripts/crust-probe-2c-sam.rs",
    // The board suite, added when the one-file rule became the one-ball rule. Listed here rather than exempted:
    // the sweep really does scan it, and the point of this list is that a newly swept file has to be declared.
    "scripts/locks-sam-test-sam.sh",
];

/// The sweep set the port must produce, as a *set* rather than a number: every captured file still in the tree,
/// plus every declared post-capture file in the tree. Compared both ways, so a file the port skipped and a file
/// it gained beyond the declaration are each named rather than netted into a count that happens to agree.
///
/// Deleting a swept file can never break this, which is the property `RETIRED_SCRIPTS` was built for; adding one
/// requires declaring it, which is what the frozen 44 could not do.
fn expected_sweep(oracle: &Oracle, r: &Repo) -> std::collections::BTreeSet<String> {
    let mut want = std::collections::BTreeSet::new();
    for (name, _, _) in &oracle.files {
        if r.root().join(name).exists() {
            want.insert(name.clone());
        }
    }
    for name in POST_CAPTURE_FILES {
        if r.root().join(name).exists() {
            want.insert((*name).to_string());
        }
    }
    want
}

/// Set difference in both readable directions, so a missing file and an unexpected one are each named rather
/// than netted into a count that happens to agree. Both sides are normalised to one set element type first,
/// because `BTreeSet<String>` cannot be probed with a `&str` and `contains` on nested references reads badly.
fn diff_sets(
    want: &std::collections::BTreeSet<String>,
    got: &std::collections::BTreeSet<&str>,
) -> (Vec<String>, Vec<String>) {
    let want_set: std::collections::BTreeSet<&str> = want.iter().map(String::as_str).collect();
    let got_set: std::collections::BTreeSet<&str> = got.iter().copied().collect();
    let missing = want_set
        .difference(&got_set)
        .map(|s| s.to_string())
        .collect();
    let extra = got_set
        .difference(&want_set)
        .map(|s| s.to_string())
        .collect();
    (missing, extra)
}

/// Presence-aware parity expectation derived from the frozen oracle:
/// `(files_to_expect, citation_floor, oracle rows the port must still match)`. A file still in the tree is kept in
/// the comparison untouched; a retired one is dropped from the count, the citation floor, and the per-file rows.
/// So while every script is present this asserts byte-for-byte the shell's own sweep, and each deletion removes
/// exactly that file's contribution and nothing else.
///
/// `files_to_expect` is the *size of the live set*, not 44 minus retirements: the tree also grows, and files
/// declared in `POST_CAPTURE_FILES` belong to the expectation on exactly the same presence basis as the captured
/// ones. Before that, adding any swept document failed this gate for every lane that touched the tree.
fn oracle_expectation(oracle: &Oracle, r: &Repo) -> (usize, usize, Vec<(String, usize, usize)>) {
    let is_retired = |name: &str| RETIRED_SCRIPTS.contains(&name) && !r.root().join(name).exists();
    if !oracle.files.iter().any(|(n, _, _)| is_retired(n)) {
        // No retirement to subtract, but the set may still have grown since the capture, so the count comes from
        // the live set here too. Returning `oracle.agg.0` was the second half of the frozen-44 bug.
        return (
            expected_sweep(oracle, r).len(),
            oracle.agg.1,
            oracle.files.clone(),
        );
    }
    let mut rows = Vec::with_capacity(oracle.files.len());
    let mut dropped_cites = 0usize;
    let mut dropped = 0usize;
    for (name, c, f) in &oracle.files {
        if is_retired(name) {
            dropped_cites += c;
            dropped += 1;
            continue;
        }
        rows.push((name.clone(), *c, *f));
    }
    assert!(
        dropped > 0,
        "the oracle must still name every retired script it swept; a capture that never had them proves nothing"
    );
    assert_eq!(
        dropped,
        RETIRED_SCRIPTS
            .iter()
            .filter(|s| !r.root().join(s).exists())
            .count(),
        "every script absent from the tree must appear in the shell's capture, or the capture predates the port and cannot be the parity oracle"
    );
    (
        expected_sweep(oracle, r).len(),
        oracle.agg.1 - dropped_cites,
        rows,
    )
}

/// The decisive parity gate: the binary's default sweep satisfies the runner contract and matches the shell
/// oracle on every field the runner actually branches or prints on.
#[test]
fn cli_default_sweep_satisfies_the_runner_contract_sam() {
    let r = repo();
    let oracle = parse_log(&fs::read_to_string(data("bare-shell-sam.log")).expect("shell oracle"));
    // The oracle must itself be a complete run; a truncated capture would make every comparison below vacuous.
    assert_eq!(oracle.agg.0, oracle.files.len(), "oracle is a whole sweep");
    assert!(oracle.agg.1 > 0, "oracle checked citations");

    let out = run_bare(&r, &[], 120);
    assert_eq!(
        out.status, 0,
        "a clean tree exits 0 for the port as it did for the shell; stderr:\n{}",
        out.stderr
    );
    // The merged log's tail is what `tail -1` sees; findings and summaries both go to stdout, so tail of stdout
    // is the summary. Assert that, then run the runner's own extractions on it.
    let tail = out
        .stdout
        .lines()
        .last()
        .expect("a summary line is printed");
    let (cli_files, cli_cites) = runner_extracts(tail)
        .expect("the summary line must parse by the runner's exact citation(s) and file(s) scanned patterns");
    let (exp_files, _, exp_rows) = oracle_expectation(&oracle, &r);
    // The set, not just its size: a bare `56 != 42` says nothing about why, and the why here is files that
    // landed after the capture was frozen, which is growth of the tree rather than a fault in the port.
    let cli = parse_log(&out.stdout);
    let want = expected_sweep(&oracle, &r);
    // The floor is per file and derived by `file_floor`, not the number the frozen capture recorded: the
    // migration removed 3,316 citations from the API sources on purpose, and a gate that fails for the policy it
    // exists to protect has stopped measuring the port. Measured: 39 (the register's own grammar, not an
    // approximation) against a port aggregate of 5,517, so this assertion is a sanity bound on the summary line;
    // the real per-file teeth are in
    // `cli_per_file_matches_the_shell_oracle_sam`, which uses the same helper.
    let exp_floor: usize = exp_rows.iter().map(|(n, c, _)| file_floor(&r, n, *c)).sum();
    let got: std::collections::BTreeSet<&str> =
        cli.files.iter().map(|(n, _, _)| n.as_str()).collect();
    let (missing, extra) = diff_sets(&want, &got);
    assert!(
        missing.is_empty(),
        "the port skipped {} file(s) the shell swept or the tree declares: {missing:?}",
        missing.len()
    );
    assert!(
        extra.is_empty(),
        "the port swept {} file(s) outside the capture and POST_CAPTURE_FILES; add the file to that list if the \
         addition was intended: {extra:?}",
        extra.len()
    );
    assert_eq!(
        cli_files, exp_files,
        "the file count is the sweep's reach: the shell's set, less a retired checker once it is deleted, plus \
         the declared post-capture additions"
    );
    assert!(
        cli_cites >= exp_floor,
        "the port is a superset scanner; it may find more clusters and span coordinates than the shell, never fewer: port {cli_cites} vs shell floor {exp_floor}"
    );

    // RANGE_FAIL is what the runner greps and branches on. The number of column-zero rows must equal the
    // aggregate's `range failure(s)`, and both must be zero on this clean tree. This self-consistency is the
    // defect the shell's separate counter could not guarantee; the port derives one from the other.
    let cli_rows = out
        .stdout
        .lines()
        .filter(|l| l.starts_with("RANGE_FAIL"))
        .count();
    let (_, _, cli_bad) = {
        let o = parse_log(&out.stdout);
        o.agg
    };
    assert_eq!(
        cli_rows, cli_bad,
        "printed RANGE_FAIL rows must equal the summary's range failure(s); a mismatch means a counter drifts \
         from the rows"
    );
    assert_eq!(
        cli_bad, 0,
        "this tree is clean; a stale coordinate now exists"
    );
    assert_eq!(cli_bad, oracle.agg.2, "matches the shell's fatal count");
    assert_eq!(
        oracle.range_fail_rows, cli_rows,
        "the shell printed no RANGE_FAIL rows and neither may the port"
    );
}

/// Every file the shell swept, the port sweeps too, with the same fatal count and at least one citation where the
/// shell found any. This pins the *per-file* agreement the aggregate could hide: a port that scanned one file
/// deeply and skipped the rest would still print a plausible total.
///
/// It deliberately does NOT assert a per-file citation-count floor against the shell. The oracle is a frozen
/// snapshot of files as they stood when it was captured; the corpus is alive. Removing a dead coordinate from a
/// file (which the in-range gate requires, e.g. dropping a line-number reference to the bare script once that
/// file is deleted) lowers that file's live count below its frozen number for reasons that are the opposite of a scanner
/// regression. On frozen content the port is a strict superset - it saw 22 in this file where the shell recorded
/// 21 - and that superset is asserted where it is safe to assert it: at the aggregate level in
/// `cli_default_sweep_satisfies_the_runner_contract_sam`, whose floor is derived from the same oracle. What is
/// durable per file, and survives any edit, is the fatal verdict and non-blindspot presence; those are checked here.
#[test]
fn cli_per_file_matches_the_shell_oracle_sam() {
    let r = repo();
    let oracle = parse_log(&fs::read_to_string(data("bare-shell-sam.log")).expect("shell oracle"));
    let out = run_bare(&r, &[], 120);
    let cli = parse_log(&out.stdout);
    let by_name: std::collections::BTreeMap<&str, (usize, usize)> = cli
        .files
        .iter()
        .map(|(n, c, r)| (n.as_str(), (*c, *r)))
        .collect();
    let (exp_files, _, exp_rows) = oracle_expectation(&oracle, &r);
    let want = expected_sweep(&oracle, &r);
    let got: std::collections::BTreeSet<&str> =
        cli.files.iter().map(|(n, _, _)| n.as_str()).collect();
    let (missing, extra) = diff_sets(&want, &got);
    assert!(
        missing.is_empty(),
        "the port scanned a different set than the shell recorded; missing {missing:?}"
    );
    assert!(
        extra.is_empty(),
        "the port scanned file(s) outside the capture and POST_CAPTURE_FILES: {extra:?}"
    );
    assert_eq!(
        cli.files.len(),
        exp_files,
        "the port scanned a different number of files than the shell recorded (less the retired checker once it is deleted)"
    );
    for (name, o_cites, o_fail) in &exp_rows {
        let (c_cites, c_fail) = by_name
            .get(name.as_str())
            .unwrap_or_else(|| panic!("the port skipped a file the shell swept: {name}"));
        // Two blind-spot rules, split by whether the register migrated the file.
        //
        // A migrated API file: every coordinate line still on disk must be found. Its capture count is stale by
        // design (the register emptied the file), so the tree is the only honest expectation, and a scanner that
        // went blind on a residual line is still caught by it.
        //
        // Any other file: presence, not a frozen count. Content edited after the capture legitimately drops a
        // file's live count below its recorded one, which is the reason this loop never asserted a per-file
        // floor; `o_cites` stays in the message as history for the same reason.
        if is_register_migrated(name) {
            let residual = residual_lines(&r, name);
            if residual > 0 {
                assert!(
                    *c_cites >= residual,
                    "the port found {c_cites} citations in migrated file {name} but {residual} coordinate lines \
                     are still on disk; a per-file blind spot hidden by a plausible aggregate"
                );
            }
        } else if *o_cites > 0 {
            assert!(
                *c_cites > 0,
                "the port found no citations in {name} where the shell found {o_cites}; a per-file blind spot \
                 hidden by a plausible aggregate"
            );
        }
        assert_eq!(
            c_fail, o_fail,
            "fatal range_fail count diverged from the shell for {name}: port {c_fail} shell {o_fail}"
        );
    }
}

/// The exit-1 / RANGE_FAIL path, proved deterministically on a synthetic out-of-range citation. A clean whole-tree
/// sweep never exercises it, so without this the fatal behaviour of the gate is untested at process level.
#[test]
fn cli_out_of_range_is_fatal_and_self_consistent_sam() {
    let r = repo();
    // `arena.rs` is a real file in the sweep set; a coordinate far past its end is out of range by construction.
    // The prose file lives outside the repository so it cannot perturb any concurrent whole-tree sweep, and the
    // citation still resolves because candidate resolution walks the repo, not the prose file's directory.
    let dir = std::env::temp_dir().join(format!("fib-baresam-oor-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch");
    let probe = dir.join("probe-sam.md");
    // A qualified citation to a line no file holds: the port must print a RANGE_FAIL row and exit 1.
    fs::write(&probe, "see `lib.rs:999999`.\n").expect("write probe");

    let out = run_bare(&r, &[probe.to_str().expect("utf8")], 60);
    assert_eq!(
        out.status, 1,
        "an out-of-range coordinate is a violation, exit 1; got {} stderr:{}",
        out.status, out.stderr
    );
    let rows = out
        .stdout
        .lines()
        .filter(|l| l.starts_with("RANGE_FAIL"))
        .count();
    assert!(
        rows >= 1,
        "the RANGE_FAIL row the runner greps must be present, on stdout"
    );
    let agg = parse_log(&out.stdout).agg;
    assert_eq!(
        agg.2, rows,
        "the summary's range failure(s) equals the rows printed, not a separate counter"
    );
    assert!(agg.2 >= 1);
    let _ = fs::remove_dir_all(&dir);
}

/// The exit-2 conditions a runner treats as a loud skip, not a pass: a named file that does not exist, and a
/// named file that exists but holds no citation (the scanner-not-working guard). Both must be 2, not 0.
#[test]
fn cli_usage_errors_are_a_skip_not_a_pass_sam() {
    let r = repo();
    // A path that does not exist.
    let missing = "fibmalloc-core/src/no-such-file-xyz-sam.rs";
    let out = run_bare(&r, &[missing], 30);
    assert_eq!(
        out.status, 2,
        "a named-but-missing file is a usage error the runner reports as SKIPPED; got {}",
        out.status
    );
    assert!(
        out.stderr.contains("no such file"),
        "the skip names why: {}",
        out.stderr
    );

    // A file that exists but has no citation-shaped text: the zero-citation guard, scoped to an explicit file.
    let dir = std::env::temp_dir().join(format!("fib-baresam-zero-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch");
    let probe = dir.join("plain-sam.md");
    fs::write(&probe, "just prose, no citations at all here.\n").expect("write");
    let out = run_bare(&r, &[probe.to_str().expect("utf8")], 30);
    assert_eq!(
        out.status, 2,
        "a named file with zero citations means the scanner matched nothing: exit 2, not a clean 0; got {}",
        out.status
    );
    let _ = fs::remove_dir_all(&dir);
}

/// `--help` exits 0 and prints usage on stdout, and an unknown option exits 2: the two argument-handling shapes
/// a human at a terminal relies on, neither of which a library test can observe.
#[test]
fn cli_help_and_unknown_option_exit_codes_sam() {
    let r = repo();
    let help = run_bare(&r, &["--help"], 15);
    assert_eq!(help.status, 0, "--help is not an error");
    assert!(
        help.stdout.contains("file(s) scanned") || help.stdout.contains("fib-bare-sam"),
        "usage text reaches stdout: {:?}",
        help.stdout
    );
    let bad = run_bare(&r, &["--not-an-option"], 15);
    assert_eq!(bad.status, 2, "an unknown option is a usage error: exit 2");
}

/// The advisory arm of the exit policy, proved deliberately rather than by inheritance.
///
/// `run_bare` sets `FIBMALLOC_CITATION_STRICT=1` so every other CLI assertion in this file measures the enforced
/// exit codes of the binary and not the environment a lane happened to export. That is the right default for those
/// tests, but it means the advisory path would be untested without a test that clears the variable on purpose, which
/// is what this is. Advisory is now the *default*, so the roles are swapped from the old shape of the pair: the
/// control arm asks for enforcement and the reported arm asks for nothing. It reuses the same synthetic out-of-range
/// citation as the fatal test so the only difference between the two runs is the variable.
#[test]
fn cli_advisory_mode_exits_0_but_reports_sam() {
    let r = repo();
    let dir = std::env::temp_dir().join(format!("fib-baresam-advisory-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).expect("scratch");
    let probe = dir.join("probe-sam.md");
    fs::write(&probe, "see `lib.rs:999999`.\n").expect("write probe");

    let spawn = |enforce: bool| -> (i32, String, String) {
        let mut cmd = std::process::Command::new(bare_bin());
        cmd.current_dir(r.root())
            .env("FIBMALLOC_REPO", r.root())
            .env_remove("FIBMALLOC_CITATION_DEV")
            .env_remove("FIBMALLOC_CITATION_STRICT")
            .arg(probe.to_str().expect("utf8"));
        if enforce {
            cmd.env("FIBMALLOC_CITATION_STRICT", "1");
        }
        let out = cmd.output().expect("spawn fib-bare-sam");
        (
            out.status.code().unwrap_or(-1),
            String::from_utf8_lossy(&out.stdout).into_owned(),
            String::from_utf8_lossy(&out.stderr).into_owned(),
        )
    };

    let (strict, s_out, _) = spawn(true);
    assert_eq!(
        strict, 1,
        "the fixture must be fatal under the enforcement opt-in: {s_out}"
    );

    let (rc, out, err) = spawn(false);
    assert_eq!(
        rc, 0,
        "the advisory default must not fail the caller: {err}"
    );
    assert!(
        err.contains("ADVISORY") && err.contains("FIBMALLOC_CITATION_STRICT"),
        "the changed exit has to state its reason and the way back to enforcement: {err}"
    );
    // Reporting survives the verdict change: the RANGE_FAIL row is still printed, which is the whole value of the
    // mode. A switch that also muted findings would turn a checker off while looking like a green gate.
    assert!(
        out.contains("RANGE_FAIL") && out.contains("lib.rs:999999"),
        "the finding must still be printed: {out}"
    );
    // The scratch is removed only once both runs are done, which the first draft of this test got wrong by
    // deleting inside the closure: the second spawn then reported "no such file" and exited 2, which is the
    // correct behaviour for a missing named document and is why the failure was loud rather than a false pass.
    let _ = fs::remove_dir_all(&dir);
}
