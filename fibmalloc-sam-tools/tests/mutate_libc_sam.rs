//! Battery for row 12 (spec UC-16): the `fibmalloc-abi` C entry points and the `LD_PRELOAD` drop-in promise.
//!
//! Same two-tier split as `mutate_align_sam.rs`, the row this extends. Everything except the `*_full_sweep_sam`
//! test reads files and runs no `cargo`, so it belongs in an ordinary `cargo test`. The static tier carries the
//! weight here for the reason the engine already got wrong elsewhere in this project: an anchor that matches
//! nothing does not fail, it reports "0 mutants applicable", which reads as a clean sweep and measures nothing.
//! `dry_run` turns that into a hard failure, and the scope cells catch an anchor that still resolves but has
//! drifted out of the entry point it was meant to edit.
//!
//! # Why there is only one sweep in this row
//!
//! `fibmalloc-abi` has no test harness of its own and cannot have one (building its source as a test binary
//! would define strong `malloc`/`free` inside the process running the suite; `fibmalloc-abi/Cargo.toml`,
//! `test = false`). So the preloaded child in `fibmalloc/tests/abi_interpose_sam.rs` is the only oracle that
//! links the symbols, exactly as it is for rows 6 and 7. The level-0 in-process matrix
//! (`fibmalloc/tests/libc_surface_sam.rs`) links no ABI code at all - `fibmalloc` does not depend on
//! `fibmalloc-abi`, which is why the symbols are a separate artifact - so it can never be an oracle here; its job
//! is to pin the premise row 12's single equivalence rests on (`p01`) and the cross-row facts that explain why the
//! other survivors are gaps (`p02`), one of which belongs to row 6 (`p03`).
//! `libc_round_is_judged_only_by_the_linking_child_sam`
//! keeps the round honest about that: it may name no level-0 cell as a filter.
//!
//! # The evidence files
//!
//! The `*_full_sweep_sam` test writes a timestamped report under `evidence-sam/` and the union cell reads it
//! back. The timestamp scheme, the write path and the read-side shape all come from the shared
//! `fibmalloc_sam_tools::evidence` module, the same one every other tier uses, so a row-12 sweep
//! can never overwrite a concurrent worker's report, and so a labelled file (a `libc-abi-PRE-...txt` run kept
//! for the record) is never auto-selected as the sweep evidence.

use fibmalloc_sam_tools::evidence;
use fibmalloc_sam_tools::mutate;
use fibmalloc_sam_tools::mutate_rounds_align as align;
use fibmalloc_sam_tools::mutate_rounds_libc as libc;
use fibmalloc_sam_tools::mutate_rounds_usage as usage;

use mutate::{
    Mutant, Report, Runner, Status, apply_mutant, dry_run, full_sweeps_enabled, options_from_env,
    repo_root, round_selected, sweep,
};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

// ---------------------------------------------------------------------------
// Static tier: re-resolve the whole table against the source on disk.
// ---------------------------------------------------------------------------

/// The load-bearing cell, and the reason this file exists. For every round in the row: each scope resolves,
/// every anchor is applicable against the current source, and the dry run sees exactly as many mutants as the
/// table lists. A broken anchor is reported here as `invalid > 0` rather than as a clean sweep, because the silent
/// failure mode of this project's mutation work is an edit that never landed and a number that still prints.
#[test]
fn libc_round_resolves_against_the_current_source_sam() {
    let root = repo_root();
    for r in libc::all() {
        for t in r.targets {
            assert!(
                t.sig.contains("fn "),
                "round {} scope {:?} is not signature-shaped: {:?}",
                r.name,
                t.key,
                t.sig
            );
        }
        assert!(
            !r.filters.is_empty(),
            "round {} has no test filter, so a sweep would run the whole suite per mutant",
            r.name
        );

        let view = r.select_targets(&[]);
        assert_eq!(
            view.mutants.len(),
            r.mutants.len(),
            "round {}: selecting all scopes must keep every mutant",
            r.name
        );

        let rep = dry_run(&view, &root)
            .unwrap_or_else(|e| panic!("round {} dry run failed: {e}", r.name));
        assert_eq!(
            rep.total,
            r.mutants.len(),
            "round {}: the dry run saw a different number of mutants than the table",
            r.name
        );
        assert_eq!(
            rep.invalid,
            0,
            "round {}: {} mutant(s) are not applicable against the current source (an edit to the target moved \
             an anchor):\n{}",
            r.name,
            rep.invalid,
            rep.rows
                .iter()
                .filter(|row| row.status == Status::Invalid)
                .map(|row| format!("  {:?} (scope {:?}): {}", row.name, row.target, row.detail))
                .collect::<Vec<_>>()
                .join("\n")
        );
        assert_eq!(
            rep.survived,
            r.mutants.len(),
            "round {}: every applicable mutant is reported before a run",
            r.name
        );
        assert!(rep.restored, "a dry run must write nothing");
    }
}

/// Each `old` must occur exactly once *inside its own scope*. Whole-file uniqueness is not required and is false
/// here: `set_errno(ENOMEM);` occurs six times in the ABI file and `if p.is_null() {` twice, so the in-body count
/// is what `apply_mutant` respects when it resolves the mutant's target and edits inside that span.
#[test]
fn libc_anchors_are_unique_within_scope_sam() {
    let root = repo_root();
    for r in libc::all() {
        for t in r.targets {
            let text = std::fs::read_to_string(root.join(r.files[t.file].path))
                .expect("round file readable");
            let span = t.span(&text).unwrap_or_else(|e| {
                panic!("round {} scope {:?} does not resolve: {e}", r.name, t.key)
            });
            let body: String = text
                .lines()
                .skip(span.start_line - 1)
                .take(span.lines())
                .collect::<Vec<_>>()
                .join("\n");
            for m in r.mutants.iter().filter(|m| m.target == t.key) {
                let n = body.matches(m.old).count();
                assert_eq!(
                    n, 1,
                    "round {}: anchor {:?} appears {n} times in the {} body, so occ={} could land on the wrong \
                     arm (scope resolves to lines {}-{})",
                    r.name, m.old, t.key, m.occ, span.start_line, span.end_line
                );
            }
        }
    }
}

/// Every mutant has to actually change the file, inside the function its scope names, and it must change only
/// that function. The bound is derived from the resolved span (not a literal range), so it survives the file
/// growing; the outside-the-span check is the independent confirmation that a single-line anchor did not match a
/// same-shaped line in a sibling entry point that happens to fall outside the body.
#[test]
fn libc_mutants_apply_in_body_and_are_not_no_ops_sam() {
    let root = repo_root();
    for r in libc::all() {
        let view = r.select_targets(&[]);
        for m in &view.mutants {
            let t = view
                .target(m.target)
                .expect("every mutant names a scope that exists");
            let text = std::fs::read_to_string(root.join(r.files[t.file].path))
                .expect("the file the mutant's target names is readable");
            let a = apply_mutant(&view, &text, m)
                .unwrap_or_else(|e| panic!("{:?} must apply: {e}", m.name));
            assert_ne!(a.text, text, "{:?} changed nothing", m.name);
            let span = t.span(&text).expect("the scope resolves");
            assert!(
                a.line >= span.start_line && a.line <= span.end_line,
                "{:?} landed on line {}, outside the {} body ({}-{})",
                m.name,
                a.line,
                t.key,
                span.start_line,
                span.end_line
            );
            // Nothing outside the body may move: count lines before the body and after it.
            let same_before = a
                .text
                .lines()
                .take(span.start_line - 1)
                .eq(text.lines().take(span.start_line - 1));
            let tail_after: Vec<&str> = a.text.lines().skip(span.end_line).collect();
            let tail_orig: Vec<&str> = text.lines().skip(span.end_line).collect();
            assert!(
                same_before && tail_after == tail_orig,
                "{:?} changed text outside the {} body",
                m.name,
                t.key
            );
        }
    }
}

/// Mutant names are unique within the round, so a sweep row is always attributable to one edit.
#[test]
fn libc_mutant_names_are_unique_sam() {
    for r in libc::all() {
        let names: Vec<&str> = r.mutants.iter().map(|m| m.name).collect();
        let uniq: BTreeSet<&str> = names.iter().copied().collect();
        assert_eq!(
            uniq.len(),
            names.len(),
            "round {} has a duplicate mutant name",
            r.name
        );
    }
}

/// Row 12 exists because rows 6 and 7 left entry points unjudged. That claim is checked against the other two
/// tables rather than asserted: no two rounds may carry the same `(target, old)` pair (a shared edit would let one
/// row's green stand in for another's, since the file-level restore is last-writer-wins), and every scope row 12
/// edits must be one neither other table edits.
#[test]
fn libc_shares_no_scope_or_edit_with_rows_six_and_seven_sam() {
    // Row 12 shares no `(target, old)` edit with rows 6 or 7. A shared edit would let one row's green stand in for
    // another's, since the file-level restore is last-writer-wins. The map holds the other two rows only; a
    // duplicate *inside* row 7's own table is row 7's business (it may legitimately edit one scope twice via
    // `occ`), so this cell must not judge it.
    let mut other: BTreeMap<(&str, &str), &str> = BTreeMap::new();
    for (round, mutants) in [
        ("align-abi", align::ALIGN_ABI.mutants),
        ("usage-abi", usage::USAGE_ABI.mutants),
    ] {
        for m in mutants {
            other.insert((m.target, m.old), round);
        }
    }
    for m in libc::LIBC_ABI.mutants {
        if let Some(round) = other.get(&(m.target, m.old)) {
            panic!(
                "row 12 edit {:?} (target {:?}, anchor {:?}) is the same edit {round} already carries",
                m.name, m.target, m.old
            );
        }
    }

    // And the scope keys row 12 edits are disjoint from the scope keys rows 6 and 7 edit. This is the same claim
    // at function granularity: the tables must not overlap on which C function they attack.
    let other_scopes: BTreeSet<&str> = align::ALIGN_ABI_TARGETS
        .iter()
        .map(|t| t.key)
        .chain(usage::USAGE_ABI_TARGETS.iter().map(|t| t.key))
        .collect();
    for t in libc::LIBC_TARGETS {
        assert!(
            !other_scopes.contains(t.key),
            "row 12 edits scope {:?}, which rows 6 or 7 already own",
            t.key
        );
    }
}

/// The split covers the artifact. Every `pub unsafe extern "C" fn` the shim publishes is owned by exactly one
/// row's scope set: row 12's, or one of the six scopes `OTHER_ROWS_SCOPES` names. A published entry point with no
/// owner (a new symbol nobody sweeps) or an owned name that is not in the source (a stale scope) both fail here,
/// so the row's scope list cannot drift out of step with the artifact.
#[test]
fn libc_scopes_cover_every_published_entry_point_sam() {
    let root = repo_root();
    let text = std::fs::read_to_string(root.join(libc::ABI.path)).expect("abi source readable");
    let mut published: BTreeSet<String> = BTreeSet::new();
    for line in text.lines() {
        if let Some(rest) = line
            .trim_start()
            .strip_prefix("pub unsafe extern \"C\" fn ")
        {
            let name = rest
                .split('(')
                .next()
                .expect("a published entry point always has a parameter list")
                .trim()
                .to_string();
            published.insert(name);
        }
    }
    assert!(
        published.len() >= 13,
        "expected at least thirteen published entry points, found {published:?}"
    );

    let owned: BTreeSet<&str> = libc::LIBC_TARGETS
        .iter()
        .map(|t| t.key)
        .chain(libc::OTHER_ROWS_SCOPES.iter().copied())
        .collect();
    for p in &published {
        assert!(
            owned.contains(p.as_str()),
            "{p} is published by the artifact but owned by no row's scope set"
        );
    }
    // The three private helpers this row also edits must really be in the source under those names, so no owned
    // scope is a typo.
    for h in ["preserved_align", "c_layout", "set_errno"] {
        assert!(
            text.contains(&format!("fn {h}(")),
            "the helper {h} is claimed as a row-12 scope but is not in the artifact"
        );
    }
}

/// The labels this row is allowed to claim, stated rather than counted so a survivor must be explained. Exactly
/// one edit is labelled equivalent (the `free` null-guard, whose crust premise is measured in
/// `libc_surface_sam.rs::p01`) and none is labelled a compile case (every edit here is expressible in Rust, so a
/// compile failure during a sweep means a broken anchor, not a prevented mistake). If the table changes, this cell
/// forces the prose to change with it.
#[test]
fn libc_labels_are_recorded_and_stated_sam() {
    assert_eq!(
        Mutant::count_equiv(libc::LIBC_ABI.mutants),
        1,
        "only the measured `free`-null-guard redundancy may carry an equiv label in this row"
    );
    assert_eq!(
        Mutant::count_compile(libc::LIBC_ABI.mutants),
        0,
        "row 12 claims no compile-failure kill; usage-abi owns that convention for a label this table does not"
    );
    for m in libc::LIBC_ABI.mutants {
        if m.labels.equiv {
            assert_eq!(
                m.name, "free null guard removed",
                "unexpected equiv label in row 12: {:?}",
                m.name
            );
        }
        assert!(
            !m.labels.compile,
            "{:?} carries a compile label; row 12 claims none",
            m.name
        );
    }
    // TOTAL is defined as the table length, so it cannot drift; the floor is that the row still sweeps the gaps
    // its evidence closed with. A helper so the compared count is a runtime value, not a constant clippy flags.
    fn row_len() -> usize {
        libc::LIBC_ABI.mutants.len()
    }
    assert_eq!(libc::TOTAL, row_len());
    assert!(
        row_len() >= 15,
        "the table has shrunk below the gap count row 12 was scoped to: {}",
        row_len()
    );
}

/// The predictions in this row are a machine-checked partition, not prose. Every edit is predicted exactly one of
/// KILLED (the default), EQUIV (the single labelled guard), or GAP (named in `LIBC_GAP_NOTES`). A name in the gap
/// register that is not an edit, an edit listed twice, or the labelled equivalence also listed as a gap all fail
/// here. This is what stops the row from quietly re-labelling a coverage hole as an innocence: `p01` buys exactly
/// one equivalence and the register must show whatever the child still cannot judge. The counts are the measured
/// split of `libc-abi-20261226-064934.txt` (17 killed, 1 equivalence, 1 gap), which supersedes the first sweep's
/// 8/1/10 recorded in `libc-abi-20261226-023844.txt`. The two predictions that sweep proved wrong stay documented
/// on their mutants: `realloc zero size` (an unread errno channel, closed by §22) and `malloc grant failure` (the
/// exhaustion arm reached through `memalign`, not `malloc`, closed by §17).
#[test]
fn libc_predicted_verdicts_partition_the_table_sam() {
    let gap_names: BTreeSet<&str> = libc::LIBC_GAP_NOTES.iter().map(|(n, _)| *n).collect();
    assert_eq!(
        gap_names.len(),
        libc::LIBC_GAP_NOTES.len(),
        "a gap path is named twice, so the register no longer says which edits are silent"
    );
    let every: BTreeSet<&str> = libc::LIBC_ABI.mutants.iter().map(|m| m.name).collect();
    for g in &gap_names {
        assert!(
            every.contains(g),
            "gap register names {g:?}, which is not an edit in the table"
        );
    }
    let mut equiv_names: Vec<&str> = Vec::new();
    for m in libc::LIBC_ABI.mutants {
        if m.labels.equiv {
            equiv_names.push(m.name);
            assert!(
                !gap_names.contains(m.name),
                "{:?} is labelled equivalent and also registered as a gap: pick one, the row cannot claim both",
                m.name
            );
        }
    }
    assert_eq!(
        equiv_names,
        vec!["free null guard removed"],
        "exactly the p01-backed guard may be an equivalence in this row"
    );
    // The three buckets are disjoint and cover the table: 1 equiv + 1 gap + 17 kills = 19.
    let kills = libc::LIBC_ABI
        .mutants
        .iter()
        .filter(|m| !m.labels.equiv && !gap_names.contains(m.name))
        .count();
    assert_eq!(
        kills + equiv_names.len() + gap_names.len(),
        libc::LIBC_ABI.mutants.len(),
        "the predicted buckets must partition the table exactly"
    );
    assert_eq!(
        gap_names.len(),
        1,
        "the child still cannot judge exactly one ABI path (the preserved_align upper clamp, whose effect is a \
         grant size with no oracle asserting an expected value); if a probe closes it the register must empty and \
         the dashboard text must change with it, and if a new silent path appears it must be registered here \
         rather than surviving unexplained"
    );
    assert_eq!(
        kills, 17,
        "seventeen edits are killed: eight by assertions the child already had (§6 twice: the free release and \
         the cfree alias; §12 twice: the product check and the zero-fill on reused extent; §14's alignment \
         carry-forward; §9's page alignment; §15's rejection; §16's errno writer) and nine by the probes §17-§25 \
         added after the first sweep measured 8/1/10. Each of the nine names its killing § on its own mutant, and \
         §17's attribution was verified by deleting the probe and re-sweeping to watch the edit survive again. \
         The realloc zero-size arm that the first sweep found SURVIVED is now killed by §22: the crust's own \
         realloc_from_ptr frees and nulls on a zero layout, so §13's pointer and usable assertions pass on the \
         mutant and only an errno read separates the arms."
    );
}

/// The round must be judgable by the one oracle that links the symbols, and by nothing else. Its filter names the
/// preloaded child, it borrows no level-0 cell name as a filter (the in-process matrix links no ABI code and
/// could only produce a false green against a shim edit), and its single filter means one rebuild per mutant.
#[test]
fn libc_round_is_judged_only_by_the_linking_child_sam() {
    let root = repo_root();
    let r = &libc::LIBC_ABI;
    assert_eq!(r.filters.len(), 1, "one oracle, so one filter");
    let f = r.filters[0];
    assert_eq!(
        f, "interposed_symbols_serve_a_real_process",
        "the row's filter must name the preloaded child"
    );
    // It resolves to a real test in the child witness file, so a sweep is not running an empty battery.
    let child = std::fs::read_to_string(root.join("fibmalloc/tests/abi_interpose_sam.rs"))
        .expect("child witness readable");
    assert!(
        child.lines().any(|l| l.contains("fn ") && l.contains(f)),
        "filter {f:?} matches no test in abi_interpose_sam.rs, so the sweep runs an empty battery"
    );
    // No level-0 cell name may masquerade as this row's oracle. The names are read from the battery rather than
    // typed out here: an earlier version of this cell listed `c02a` and `c03a`, which do not exist, so it passed
    // while missing two real cells. Deriving the list means a renamed or added cell is covered the moment it
    // lands, and a phantom name cannot hide in the assertion.
    let battery = std::fs::read_to_string(root.join("fibmalloc/tests/libc_surface_sam.rs"))
        .expect("level-0 battery readable");
    let cells: Vec<String> = battery
        .lines()
        .filter_map(|l| l.strip_prefix("fn "))
        .filter(|rest| rest.starts_with("c0") || rest.starts_with("p0"))
        .map(|rest| rest.split('(').next().unwrap_or("").to_string())
        .filter(|name| !name.is_empty())
        .collect();
    assert!(
        cells.len() >= 6,
        "expected the level-0 matrix and premise cells in the battery, found {}",
        cells.len()
    );
    for g in &cells {
        assert!(
            !r.filters.contains(&g.as_str()),
            "the row must not borrow a level-0 cell {g} as a filter"
        );
    }
    // The child really preloads a built artifact, so this oracle is live in both profiles.
    assert!(
        child.contains("LD_PRELOAD") && child.contains("cdylib"),
        "the child no longer preloads a built cdylib, so row 12 has no live oracle"
    );
    assert!(matches!(r.classify, mutate::Classify::Runtime));
}

/// The parity contract, copied from rows 6 and 7: the row 12 round must not disturb the generated catalogue.
#[test]
fn libc_round_is_not_counted_in_the_generated_catalogue_sam() {
    let names: Vec<&str> = fibmalloc_sam_tools::mutate_rounds::all()
        .iter()
        .map(|r| r.name)
        .collect();
    assert!(
        !names.contains(&libc::LIBC_ABI.name),
        "libc-abi leaked into the generated catalogue"
    );
    assert_eq!(names.len(), 12, "the generated catalogue is twelve rounds");
    assert_eq!(
        fibmalloc_sam_tools::mutate_rounds::TOTAL,
        377,
        "and its mutant count is untouched by this row"
    );
}

// ---------------------------------------------------------------------------
// Evidence reading + writing (timestamped, via the shared `evidence` module).
// ---------------------------------------------------------------------------

/// Where a round's measured report is read from. Committed rather than scratch: a dashboard number with no
/// report behind it is what this row was at 75 for.
///
/// Delegates to [`evidence::resolve_report`] rather than re-spelling the picker. The shape test is the part
/// that must not be local: this tier used to carry its own copy of the scan, which accepted a fifteen-or-more
/// character stamp while the shared one requires exactly fifteen, so a file this tier would select as the
/// closing sweep could be one no other checker sees. A row closed on such a file is a closure nobody else can
/// reproduce.
fn evidence_path(rnd: &str) -> PathBuf {
    evidence::resolve_report(&evidence::evidence_dir(), rnd)
}

/// Record a sweep's report under a guaranteed-unused name.
///
/// [`evidence::write_unique`] opens with `create_new` and retries on collision, which a plain `fs::write`
/// does not: two sweeps in the same wall-clock second used to let the second truncate the first.
fn write_evidence(rnd: &str, text: &str) {
    let p = evidence::write_unique(rnd, text);
    assert_eq!(
        p.parent().map(Path::to_path_buf),
        Some(evidence::evidence_dir()),
        "report {p:?} landed outside the committed evidence directory"
    );
    assert!(
        evidence::matches_report_name(
            p.file_name().unwrap().to_str().expect("utf-8 name"),
            rnd
        ),
        "report name {} is not a legal sweep name for {rnd}",
        p.display()
    );
}

/// The verbatim report plus the header a later verdict needs. The `cargo:` line is the exact command (so a reader
/// can re-run it), taken from `runner.args`, never hand-written. The `verdict` lines are the machine-readable
/// copy of `report.rows`, written from the struct rather than re-parsed from its `Display` output.
///
/// The `tree:`/`source:` lines come from the shared [`evidence::tree_identity`] and name the bytes this sweep
/// judged. Row 12's committed report predates them, which is exactly the hole the rows 1-6 audit found: a verdict
/// that cannot be tied to a revision is a claim about some tree, not about this one.
fn evidence_text(
    r: &'static mutate::Round,
    runner: &Runner,
    report: &Report,
    measurement: &str,
) -> String {
    let args = runner.args(
        &r.filters
            .iter()
            .map(|s| (*s).to_string())
            .collect::<Vec<String>>(),
    );
    let files: Vec<&str> = r.files.iter().map(|f| f.path).collect();
    let mut s = format!(
        "round: {}\nprofile: {}\ncargo: {}\ntotal: {}\nmasked: {}\n",
        r.name,
        runner.profile(),
        args.join(" "),
        report.total,
        report.masked
    );
    // The mutated artifact alone is not this row's identity. Every verdict here is produced by the preloaded
    // child, so two sweeps of the same `lib.rs` bytes with a different probe set are different measurements and
    // must not stamp the same header - they did, across the 8-of-19 and 17-of-19 sweeps, until the oracle's own
    // bytes were added to the identity.
    let mut id_files = files.clone();
    id_files.push("fibmalloc/tests/abi_interpose_sam.rs");
    id_files.push("fibmalloc/tests/libc_surface_sam.rs");
    s.push_str(&evidence::tree_identity(&repo_root(), &id_files));
    // Measurements ride after the identity lines so they are tied to the bytes that produced them.
    s.push_str(measurement);
    for row in &report.rows {
        s.push_str(&format!(
            "verdict\t{}\t{}\t{}\n",
            row.name,
            row.status.label(),
            row.target
        ));
    }
    s.push('\n');
    s.push_str(&report.text());
    s
}

/// One recorded round, read back.
struct RoundEvidence {
    round: String,
    cargo: String,
    masked: Option<usize>,
    rows: Vec<(String, String, String)>,
    summary: String,
}

fn parse_evidence(text: &str) -> RoundEvidence {
    let mut ev = RoundEvidence {
        round: String::new(),
        cargo: String::new(),
        masked: None,
        rows: Vec::new(),
        summary: String::new(),
    };
    for l in text.lines() {
        if let Some(rest) = l.strip_prefix("round: ") {
            ev.round = rest.trim().to_string();
        } else if let Some(rest) = l.strip_prefix("cargo: ") {
            ev.cargo = rest.trim().to_string();
        } else if let Some(rest) = l.strip_prefix("masked: ") {
            ev.masked = rest.trim().parse().ok();
        } else if l.starts_with("killed=") {
            ev.summary = l.trim().to_string();
        } else if let Some(rest) = l.strip_prefix("verdict\t") {
            let mut f = rest.split('\t');
            let name = f.next().unwrap_or_default().to_string();
            let status = f.next().unwrap_or_default().to_string();
            let target = f.next().unwrap_or_default().to_string();
            ev.rows.push((name, status, target));
        }
    }
    ev
}

// ---------------------------------------------------------------------------
// Live sweep: opt-in, exclusive lease, one rebuild per mutant.
// ---------------------------------------------------------------------------

/// The ABI sweep: the entry-point and helper edits rows 6 and 7 left unjudged, through the preloaded child. The
/// runner names `abi_interpose_sam` with `lib = false`, because `lib = false` alone would run every target in the
/// package, cargo would stop at the first failing one, and the classifier would sum whatever summaries it did see,
/// crediting the child with kills another binary produced.
#[test]
fn libc_abi_full_sweep_sam() {
    let r = &libc::LIBC_ABI;
    let runner = Runner {
        pkg: "fibmalloc".to_string(),
        lib: false,
        ..Default::default()
    }
    .with_target("abi_interpose_sam");
    sweep_round(r, &runner, "libc-abi");
}

/// Shared sweep body: label check, lease, one round, evidence written before assertions, byte-exact restore
/// asserted whatever it measured. Copied from `mutate_batch_sam.rs` so the tree serialisation and the
/// "leave the failure behind" ordering are identical to the rest of the family.
fn sweep_round(r: &'static mutate::Round, runner: &Runner, label: &str) {
    if !full_sweeps_enabled() {
        eprintln!(
            "skipped: set FIBMALLOC_MUTATE_FULL=1 to sweep the {label} round ({} mutants, one rebuild each).",
            r.mutants.len()
        );
        return;
    }
    if !round_selected(r.name) {
        eprintln!(
            "skipped: FIBMALLOC_MUTATE_ROUND does not select {:?}",
            r.name
        );
        return;
    }
    assert_eq!(
        r.name, label,
        "the label must match the round or evidence is misfiled"
    );
    let root = repo_root();
    let originals: Vec<(PathBuf, Vec<u8>)> = r
        .files
        .iter()
        .map(|f| {
            let path = root.join(f.path);
            let before = std::fs::read(&path).expect("round file readable");
            assert!(
                !before
                    .windows(b"// mutated:".len())
                    .any(|w| w == b"// mutated:"),
                "{} already carries a mutation marker; another sweep owns this tree",
                f.path
            );
            (path, before)
        })
        .collect();

    // The same lease file every other whole-tree sweep uses, so they serialise against each other. Held by a
    // guard rather than written-and-dropped: the old shape left the file on disk when a sweep failed an assertion,
    // which then blocked every later sweep with "another mutation sweep holds the lease" until it was deleted by
    // hand. That happened twice while closing this row.
    // Bound to a name, not `_`: `let _ = guard;` drops on the next statement and releases the lease early.
    let _lease = mutate::SweepLease::acquire(&root.join("target/mutate-sweep-sam.lock"), label)
        .expect("another mutation sweep holds the lease; these sweeps must not run in parallel");

    let opts = options_from_env();
    let keys: Vec<&str> = opts.targets.iter().map(|s| s.as_str()).collect();
    let view = r.select_targets(&keys);
    let mut runner = runner.clone();
    let report: Report = sweep(&view, &root, &opts, &mut runner);
    eprint!("{}", report.text());
    // One more run of the child, now that the tree is restored, purely to carry what it measured. The sweep
    // keeps output only from runs that *fail*, so a fact the oracle reports without asserting (the
    // `preserved_align` clamp's observed alignment, §26) would otherwise appear in no log. Recording it is what
    // lets the gap register say "measured, no value oracle" instead of "unexamined", and it is stamped with the
    // bytes it came from below, so it cannot be reused after the oracle changes. `--nocapture` is needed because
    // a *passing* test's output is otherwise hidden by the harness, and this one is expected to pass.
    let mut mf = r.filters.iter().map(|s| (*s).to_string()).collect::<Vec<String>>();
    mf.push("--exact".to_string());
    mf.push("--nocapture".to_string());
    let measurement = runner
        .run(&root, &mf)
        .unwrap_or_default()
        .lines()
        // `find`, not `starts_with`: with `--nocapture` libtest writes a passing test's captured output onto the
        // same line as its `test <name> ... ` status prefix, so the child's report arrives embedded after a
        // prefix rather than at column 0. Measured - a `starts_with` filter here silently produced an empty
        // measurement, which is exactly the kind of clean-looking nothing this row keeps having to catch.
        .filter_map(|l| l.find("measured, not asserted:").map(|i| l[i..].trim_end().to_string()))
        .collect::<BTreeSet<String>>()
        .into_iter()
        .map(|l| format!("measure\t{l}\n"))
        .collect::<String>();
    assert!(
        !measurement.is_empty(),
        "the child reported no `measured, not asserted:` line, so the row's one unasserted measurement is \
         absent from this report - the evidence would read as an unexamined path rather than a measured one"
    );
    let evidence = evidence_text(r, &runner, &report, &measurement);
    // Written before the checks, so a sweep that measured something awkward still leaves its report behind.
    write_evidence(r.name, &evidence);

    for (path, before) in &originals {
        let after = std::fs::read(path).expect("round file readable");
        assert_eq!(
            &after,
            before,
            "the sweep must restore {} byte-for-byte, whatever it measured",
            path.display()
        );
    }

    assert_eq!(
        report.total,
        r.mutants.len(),
        "{label}: the report saw every mutant"
    );
    assert_eq!(report.masked, 0, "{label}: masked rows were not measured");
    assert_eq!(
        report.invalid,
        0,
        "{label}: invalid rows\n{}",
        report.text()
    );
    // A row-12 sweep must leave the tree exactly as it found it, and its verdict must be the partition the table
    // claims: no masked rows, no invalid anchors, and no survivor that is neither the labelled equivalence nor a
    // registered gap.
    assert!(report.restored, "{label}: source not restored");
    let gap_names: BTreeSet<&str> = libc::LIBC_GAP_NOTES.iter().map(|(n, _)| *n).collect();
    for g in &report.gaps {
        assert!(
            gap_names.contains(g.as_str()),
            "{label}: {g:?} survived but is not a registered coverage gap, so it is a new hole in the child \
             that the row's prose does not describe"
        );
    }
    for (name, why) in libc::LIBC_GAP_NOTES {
        assert!(
            report.gaps.iter().any(|g| g == name),
            "{label}: registered gap {name:?} ({why}) was KILLED, so the child does exercise that path after all \
             and the register plus the dashboard text need updating"
        );
    }
    // A row-12 sweep may report gaps (survivors with no equiv label - real coverage holes in the child) and
    // equivalences (the one labelled edit surviving as claimed). What it may not have is a labelled equivalence
    // killed, or a compile-path kill this row does not claim. Those mean the table's own claims are wrong.
    assert!(
        report.unexpected_kills.is_empty(),
        "{label}: a labelled equivalence was killed, so the label claims indistinguishability the child disproves: \
         {:?}",
        report.unexpected_kills
    );
    assert!(
        report.kill_paths.iter().all(|(s, _)| !matches!(
            s,
            Status::KilledCompile | Status::KilledConst | Status::KilledNotConst
        )),
        "{label}: row 12 claims only runtime kills, got {:?}",
        report.kill_paths
    );
}

/// The union cell: read the newest committed report back and check it closes the row. It resolves the filename
/// through `evidence_path` (the same strict-shape picker the sweep writes against), so it can never go green on a
/// stale bare `libc-abi.txt` while the sweep writes a timestamped one.
///
/// An absent report fails this cell rather than skipping it, unless `FIBMALLOC_MUTATE_FULL` is set. The reason is
/// specific to row 12's named failure mode: a skip and a pass both read `ok`, so a closure gate that returns when
/// its evidence file is missing goes green on every fresh clone and every CI run by measuring nothing - which is
/// the exact laundering this row exists to prevent, and it is invisible locally because the report sits in the
/// working tree uncommitted. Under `FIBMALLOC_MUTATE_FULL` the sweep is about to write the file, so the absent
/// case is expected and the cell prints its skip line instead of failing.
#[test]
fn libc_union_closes_against_the_committed_report_sam() {
    let p = evidence_path(libc::LIBC_ABI.name);
    if !p.is_file() {
        let sweeping = std::env::var("FIBMALLOC_MUTATE_FULL").is_ok();
        assert!(
            sweeping,
            "no committed report at {}: the closure gate has nothing to read, so it cannot \
             confirm the row closes. Commit the report the sweep wrote under \
             fibmalloc-sam-tools/evidence-sam/ alongside this file. A silent skip here is a green that measures \
             nothing on a fresh clone, which is the failure mode row 12 exists to close. Run the sweep with \
             FIBMALLOC_MUTATE_FULL=1 cargo test -p fibmalloc-sam-tools --test mutate_libc_sam -- --exact \
             libc_abi_full_sweep_sam, which writes evidence-sam/<round>-<UTC timestamp>.txt.",
            p.display()
        );
        eprintln!(
            "skipped: no committed report at {} yet, but FIBMALLOC_MUTATE_FULL is set so the sweep writes \
             one into this run",
            p.display()
        );
        return;
    }
    let text = std::fs::read_to_string(&p).expect("readable report");
    // Freshness, before any verdict is trusted. This gate is read-only: nothing here proves the report describes
    // the tree that exists now, so a report copied from an older submodule pointer, or simply left behind after the
    // oracle grew, would close the row on verdicts that were never measured against this code. Row 12 is worse than
    // most, because its measurement is produced by the *oracle* as much as by the mutated artifact - a sweep whose
    // probe set changed stamps the same `lib.rs` hash - so the child's own bytes are checked here too.
    let (have_rev, recorded) = evidence::parse_identity(&text);
    assert!(
        have_rev,
        "{}: the report records no submodule revision, so it cannot be tied to a tree and cannot close the row",
        p.display()
    );
    let mut identity_files: Vec<&str> = libc::LIBC_ABI.files.iter().map(|f| f.path).collect();
    identity_files.push("fibmalloc/tests/abi_interpose_sam.rs");
    identity_files.push("fibmalloc/tests/libc_surface_sam.rs");
    for path in identity_files {
        let want = evidence::source_hash(&repo_root(), path);
        match recorded.get(path) {
            Some(h) if h == &want => {}
            other => panic!(
                "{}: recorded source hash for {path:?} is {other:?} but the tree now holds {want}, so this \
                 report predates an edit to a file this row's measurement depends on",
                p.display()
            ),
        }
    }
    // The unasserted measurement the row's one remaining gap rests on must be in the report, not merely claimed
    // in prose: `preserved_align clamp dropped` is registered as measured-but-not-pinned, and that is only true
    // if the number the child observed is on the record.
    assert!(
        text.lines().any(|l| l.starts_with("measure\tmeasured, not asserted:")),
        "{}: no `measure` line, so the row's claim that the clamp path was measured is unverifiable - the \
         report would be reading as an unexamined survivor",
        p.display()
    );
    let ev = parse_evidence(&text);
    assert_eq!(
        ev.round,
        libc::LIBC_ABI.name,
        "{}: the report is for a different round",
        p.display()
    );
    assert_eq!(
        ev.cargo,
        Runner {
            pkg: "fibmalloc".to_string(),
            lib: false,
            ..Default::default()
        }
        .with_target("abi_interpose_sam")
        .args(&["interposed_symbols_serve_a_real_process".to_string()])
        .join(" "),
        "{}: the recorded command is not this round's sweep command",
        p.display()
    );
    assert_eq!(
        ev.masked,
        Some(0),
        "{}: masked rows were not measured",
        p.display()
    );
    // Every mutant in the table has a verdict line, so no edit was silently dropped from the run.
    let reported: BTreeSet<&str> = ev.rows.iter().map(|(n, _, _)| n.as_str()).collect();
    for m in libc::LIBC_ABI.mutants {
        assert!(
            reported.contains(m.name),
            "{}: mutant {:?} has no verdict line, so it was not measured",
            p.display(),
            m.name
        );
    }
    // The one labelled equivalence must have survived as claimed (a kill contradicts the label); a compile-path
    // verdict is not claimed by this row.
    let gap_names: BTreeSet<&str> = libc::LIBC_GAP_NOTES.iter().map(|(n, _)| *n).collect();
    let mut equiv_survived = 0usize;
    for m in libc::LIBC_ABI.mutants {
        if let Some((_, status, _)) = ev.rows.iter().find(|(n, _, _)| n == m.name) {
            if m.labels.equiv {
                assert_eq!(
                    status,
                    "SURVIVED",
                    "{}: {:?} is labelled equiv but was reported {status}",
                    p.display(),
                    m.name
                );
                equiv_survived += 1;
            }
            // The closure check this gate was missing. A SURVIVED row that is neither the labelled equivalence
            // nor a registered coverage gap is a survivor nobody accounted for - the laundering path the row
            // exists to close. The live sweep already checks this against its in-memory report, but a committed
            // file that was hand-edited, or a table whose register drifted after the sweep, reaches this gate
            // alone, so the read side has to fail closed too. This is what bit on the first sweep: 11 survivors
            // measured, 9 registered plus 1 equivalence = 10 accounted, and `realloc zero size` slipped through
            // until it was registered for the errno reason its table comment now gives.
            if status == "SURVIVED" {
                assert!(
                    m.labels.equiv || gap_names.contains(m.name),
                    "{}: {:?} SURVIVED but is neither the labelled equivalence nor a registered gap: an \
                     unaccounted survivor is a coverage hole the row's prose does not describe. Register it with \
                     the measured reason; do not let the tier pass by leaving it invisible.",
                    p.display(),
                    m.name
                );
            } else {
                // Killed. It must not be a registered gap, or the child grew the assertion the register says it
                // lacks, and the dashboard text needs updating with it.
                assert!(
                    !gap_names.contains(m.name),
                    "{}: registered gap {:?} was KILLED ({status}), so the child does exercise that path after \
                     all - shrink LIBC_GAP_NOTES and update the row prose to match.",
                    p.display(),
                    m.name
                );
            }
        }
    }
    // Counts as well as membership: every SURVIVED row is one of the two accounted buckets, and the two buckets
    // are exactly the register plus the single equivalence surviving. This catches a survivor the per-row loop
    // above would also catch, and catches a gap registered but killed from the other direction.
    let survivors = ev.rows.iter().filter(|(_, s, _)| s == "SURVIVED").count();
    assert_eq!(
        survivors,
        gap_names.len() + equiv_survived,
        "{}: {} survivors reported, but {} registered gaps + {} surviving equivalences = {} accounted. A \
         survivor that is unregistered, or a registered gap that came back killed, breaks the row's claim to \
         have classified every survivor.",
        p.display(),
        survivors,
        gap_names.len(),
        equiv_survived,
        gap_names.len() + equiv_survived
    );
    assert!(
        ev.summary.contains("restored=yes") || ev.summary.contains("bad=0"),
        "{}: the summary does not show a clean, restored sweep: {:?}",
        p.display(),
        ev.summary
    );
}
