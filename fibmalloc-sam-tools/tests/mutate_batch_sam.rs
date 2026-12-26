//! Mutation battery: the hand-authored row 13 (UC-14) BATCH rounds, over the batch allocation mechanism.
//!
//! Same two-tier split as `mutate_prewarm_sam.rs`: everything except the `*_full_sweep_sam` tests reads files and
//! runs no `cargo`, so it belongs in an ordinary test run; the live sweeps rebuild once per mutant and are opt-in
//! through `FIBMALLOC_MUTATE_FULL=1`. This is the battery that has to pass before dashboard row 13 moves off its
//! partial number. Row 13 sat there because entry coverage of `balloc` / `fetch` / `retire` proves the three names
//! exist and answer; it proves nothing about the *ladder* UC-14 is about. `Arena::push` is a queue-first route: a
//! sub-unit request consults a magazine, a whole request consults a parked run, and every miss falls through to
//! `allocate` with the caller's number discarded. A test that only checks "the returned span is writable and the
//! second retire says no" passes against a `push` whose tier bounds and table indices were transcribed wrong,
//! because the wrong tiers still hand back writable spans. That is the gap this battery closes: the tier bounds,
//! the class table index, the hot-slot arm, the magazine gate, and the four facade routes are all attacked, and
//! the mechanism is attacked against four separate batteries.
//!
//! Four rounds, each table riding one battery: `batch-core` (fourteen edits inside `push`, the arena unit
//! battery), `batch-scenario` (the same fourteen, judged by the UC-14 level-0 scenario), `batch-matrix` (the same
//! fourteen, judged by the UC-14 level-1 matrix), and `batch-facade` (ten edits over `balloc_in`, `fetch_in`,
//! `retire_in`, `pointer_to_grant`, judged by the committed batch-family API file). The split is load-bearing in
//! the opposite direction from row 8: there the same edit survived one battery and was killed by another, so the
//! rounds had to stay apart to keep the survivor visible; here the *reach* of the batteries differs (no
//! integration battery can arm the hot slot, since `hot_pop` is private to the crate and its only callers are
//! unit tests, so the hot arm's statements are dead there while its entry test is live everywhere), so an edit's
//! honest label depends on which battery judged it, and merging the tables would let a survivor in one battery
//! stand in for a kill in another. Fifty-two sweeps over twenty-four distinct edits; the re-runs are the row's
//! cross-level evidence, and `batch_sweep_count_is_edits_times_batteries_sam` pins the arithmetic both ways so a
//! table cannot silently claim reach it did not measure.
//!
//! # The traps the static tier is written against
//!
//! * An anchor that matches nothing does not fail; `dry_run` reports it, and a live sweep reports "0 mutants
//!   applicable", which reads as a clean sweep and measures nothing. `batch_rounds_resolve_against_the_current_source_sam`
//!   dry-runs every round against a throwaway copy, and `batch_anchors_are_unique_within_scope_sam` catches an
//!   anchor that still exists but has drifted out of the function it was meant to edit, or that repeats inside one
//!   body. The drift is not hypothetical here: `self.state.hot.available` is quoted verbatim in a doc comment above
//!   the body it edits, and `tag_word(p)` is both a definition line and `pointer_to_grant`'s tail, so the scopes do
//!   real work and this test verifies it.
//! * A filter that matches no test reports "0 tests", which looks like a weak suite rather than a broken battery.
//!   Every filter name is checked against the committed test names of the battery it is passed to, and the four
//!   batteries' filters are checked for *disjointness*: cargo stops at the first failing target, so a filter that
//!   reached two binaries would let one level be credited with the other's kills.
//! * A filter that names an `#[ignore]`d cell reports a pass, which would book a kill that never ran.
//!   `batch_matrix_has_no_ignored_cells_sam` pins both directions: no cell in the matrix or the facade battery is
//!   ignored, and each round's filter list covers every test the file declares, so a cell cannot be quietly left
//!   out of the row either.
//! * An `[equiv]` label is a claim, not a result: a survivor that is *not* why the edit was carried, or a
//!   survivor quietly re-labelled after the fact, would both print "clean". So each equivalence rests on a premise
//!   re-read from the current source (`batch_equiv_premises_stay_true_sam`), on the measured asymmetry of the
//!   batteries (`batch_matrix_reach_premises_stay_true_sam`), or on a hand-measured survivor recorded in the
//!   round's own committed evidence (`batch_union_closes_the_row_sam`, which cross-checks every label against the
//!   verdict the sweep actually printed).
//! * A `[compile]` label claimed without a witness inflates a row: row 7 carried eight such labels and all eight
//!   built. Row 13 claims none, and `batch_no_compile_claims_sam` pins that the count stays zero, so a future
//!   relabelling has to arrive with a recorded failing build instead of quietly becoming part of the row score.
//! * Numbers that no evidence backs: `batch_recorded_verdicts_match_the_tables_sam` refuses to read a report whose
//!   rows are not the round's mutants, and `batch_union_closes_the_row_sam` requires every distinct edit to be
//!   killed by some battery or explained by a label, and requires the labels to be *confirmed* by the recorded
//!   verdicts, not merely asserted by the tables.
//!
//! # Hermetic static tier
//!
//! The canned sweeps point at throwaway copies under a per-process temp dir, never at `repo_root()`, because the
//! engine writes the edited file transiently during a sweep while sibling tests in the same binary read those
//! files for their anchor checks. That is a self-race, and it is why a high-`--test-threads` run of a battery
//! written against the live tree flakes.

#[cfg(test)]
mod tests {
    use fibmalloc_sam_tools::mutate;
    use fibmalloc_sam_tools::mutate::{
        Classify, Mutant, Report, RoundView, Runner, Scripted, Status, SweepOptions, apply_mutant,
        dry_run, full_sweeps_enabled, options_from_env, repo_root, round_selected, sweep,
    };
    use fibmalloc_sam_tools::mutate_rounds_batch as batch;
    use std::collections::{BTreeMap, BTreeSet};
    use std::path::{Path, PathBuf};

    /// The tree the rounds edit (`fibmalloc-core/src/arena.rs` and `fibmalloc/src/lib.rs` are relative to it).
    fn repo() -> PathBuf {
        repo_root()
    }

    fn read(root: &Path, rel: &str) -> String {
        std::fs::read_to_string(root.join(rel)).unwrap_or_else(|e| panic!("{rel}: {e}"))
    }

    /// A throwaway tree containing only the files `r` edits, under a unique per-process temp dir, so a canned
    /// sweep can write here without any live reader observing a mutated source.
    fn hermetic_copy(r: &'static mutate::Round) -> PathBuf {
        let real = repo();
        let dir = std::env::temp_dir().join(format!(
            "fib-batch-canned-{}-{}",
            std::process::id(),
            r.name
        ));
        let _ = std::fs::remove_dir_all(&dir);
        for f in r.files {
            let src = real.join(f.path);
            let dst = dir.join(f.path);
            std::fs::create_dir_all(dst.parent().expect("parent")).expect("mkdir");
            std::fs::copy(&src, &dst).unwrap_or_else(|e| panic!("copy {}: {e}", src.display()));
        }
        dir
    }

    /// The committed test names of a battery file: each `#[test]` attribute and the `fn` that follows it, with an
    /// `#[ignore]` on the same test reported alongside the name.
    fn declared_tests(text: &str) -> Vec<(String, bool)> {
        let lines: Vec<&str> = text.lines().collect();
        let mut out = Vec::new();
        for (i, l) in lines.iter().enumerate() {
            if !l.trim().starts_with("#[test]") {
                continue;
            }
            let mut ignored = false;
            let mut k = i;
            while k > 0 {
                k -= 1;
                let p = lines[k].trim();
                if p.starts_with("#[ignore") {
                    ignored = true;
                    break;
                }
                if !p.starts_with("#[") && !p.is_empty() && !p.starts_with("///") {
                    break;
                }
            }
            for q in lines[i + 1..].iter().take(6) {
                let t = q.trim();
                if let Some(rest) = t.strip_prefix("fn ") {
                    let name: String = rest
                        .chars()
                        .take_while(|c| c.is_alphanumeric() || *c == '_')
                        .collect();
                    if !name.is_empty() {
                        out.push((name, ignored));
                    }
                    break;
                }
                if !t.starts_with("#[") && !t.is_empty() {
                    break;
                }
            }
        }
        out
    }

    /// Bare test name of a filter (filters may be module-anchored, cargo matches the suffix either way).
    fn bare(f: &str) -> &str {
        f.rsplit("::").next().unwrap_or(f)
    }

    /// Count `assert!(unsafe { fibmalloc::retire_in ..)` (accept==true) or `assert!(!unsafe { .. )` (refusal) in a
    /// battery, tolerant of the assertion being split across lines or re-indented. The point is to read what the
    /// battery *checks*, not to pin a specific message string that a reword would silently break.
    fn retire_asserts(text: &str, accept: bool) -> usize {
        let needle = "assert!(";
        let mut n = 0;
        let mut from = 0;
        while let Some(rel) = text[from..].find(needle) {
            let at = from + rel;
            from = at + needle.len();
            let tail = &text[at + needle.len()..];
            // Skip a leading `!` for the refusal form, then require the retire call to be the assertion's operand
            // (allowing newline/indent between the macro open and `unsafe`).
            let body = tail.trim_start();
            let negated = body.starts_with('!');
            let body = body.trim_start_matches('!').trim_start();
            let head: String = body
                .chars()
                .take("unsafe { fibmalloc::retire_in".len())
                .collect();
            if head == "unsafe { fibmalloc::retire_in" && negated != accept {
                n += 1;
            }
        }
        n
    }

    /// Round by name, so a test can say which battery it means.
    fn round(name: &str) -> &'static mutate::Round {
        batch::all()
            .into_iter()
            .find(|r| r.name == name)
            .unwrap_or_else(|| panic!("no round named {name}"))
    }

    /// The committed body of one test in a battery file, brace-matched from its `fn name() {` line. Premise
    /// claims about *what a test asks for* have to be read per-test: a whole-file count of `FIB_DIRECT_LIMIT`
    /// says nothing about the eight tests this row's core round actually runs.
    fn test_body(text: &str, name: &str) -> String {
        let lines: Vec<&str> = text.lines().collect();
        let start = lines
            .iter()
            .position(|l| l.trim() == format!("fn {name}() {{"))
            .unwrap_or_else(|| panic!("no test function {name} in the battery"));
        let mut depth = 0isize;
        let mut out = Vec::new();
        for l in &lines[start..] {
            out.push(*l);
            depth += l.matches('{').count() as isize - l.matches('}').count() as isize;
            if depth == 0 && out.len() > 1 {
                break;
            }
        }
        out.join("\n")
    }

    /// Every round must resolve against the tree as it is now, and every mutant must be applicable inside its
    /// named scope. A dry run against a copy is the check that costs no rebuild: an anchor that has drifted out of
    /// the function shows up here as an invalid row, and a file that moved shows up as a read error.
    #[test]
    fn batch_rounds_resolve_against_the_current_source_sam() {
        let root = repo();
        let paths: Vec<PathBuf> = batch::all()
            .iter()
            .flat_map(|r| r.files.iter().map(|f| root.join(f.path)))
            .collect();
        let before: Vec<Vec<u8>> = paths
            .iter()
            .map(|p| std::fs::read(p).expect("round file readable"))
            .collect();
        assert!(
            paths.iter().all(|p| p.exists()),
            "every FileSpec must resolve: {:?}",
            paths
        );

        for r in batch::all() {
            assert_eq!(
                r.files.len(),
                1,
                "round {} edits {} files; one file per round is what makes a survivor attributable",
                r.name,
                r.files.len()
            );
            assert!(
                !r.filters.is_empty(),
                "round {} has no test filter, so a sweep would run the whole suite per mutant",
                r.name
            );
            for t in r.targets {
                assert!(
                    t.sig.contains("fn "),
                    "round {} scope {:?} is not signature-shaped: {:?}",
                    r.name,
                    t.key,
                    t.sig
                );
                assert_eq!(
                    t.file, 0,
                    "round {} scope {:?} names file index {} but the round carries one file",
                    r.name, t.key, t.file
                );
            }
            let view = r.select_targets(&[]);
            assert_eq!(
                view.mutants.len(),
                r.mutants.len(),
                "round {}: selecting all scopes must keep every mutant",
                r.name
            );
            let tmp = hermetic_copy(r);
            let rep = dry_run(&view, &tmp)
                .unwrap_or_else(|e| panic!("round {} dry run failed: {e}", r.name));
            std::fs::remove_dir_all(&tmp).expect("temp removed");
            assert_eq!(
                rep.invalid,
                0,
                "round {}: {} mutant(s) are not applicable against the current source:\n{}",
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
                rep.total,
                r.mutants.len(),
                "round {}: the dry run saw {} of {} mutants",
                r.name,
                rep.total,
                r.mutants.len()
            );
            assert!(rep.restored, "a dry run must write nothing");
        }

        for (p, b) in paths.iter().zip(&before) {
            assert_eq!(
                std::fs::read(p).unwrap(),
                *b,
                "the static tier must leave {} byte-identical",
                p.display()
            );
        }
    }

    /// The row's arithmetic, stated as numbers and pinned to the tables. Fifty-two sweeps over twenty-four
    /// distinct edits: fourteen `push` edits each ride three batteries (unit, scenario, matrix) and ten facade
    /// edits ride one, so 14 x 3 + 10 = 52. A table that silently dropped an edit, or grew one without the header
    /// and dashboard following it, fails here.
    #[test]
    fn batch_expectations_are_recorded_sam() {
        assert_eq!(batch::BATCH_CORE_MUTANTS.len(), 14);
        assert_eq!(batch::BATCH_SCENARIO_MUTANTS.len(), 14);
        assert_eq!(batch::BATCH_MATRIX_MUTANTS.len(), 14);
        assert_eq!(batch::BATCH_FACADE_MUTANTS.len(), 10);
        assert_eq!(
            batch::TOTAL,
            14 + 14 + 14 + 10,
            "TOTAL counts sweeps (fifty-two), not edits"
        );
        assert_eq!(batch::distinct_edits(), 24, "twenty-four distinct edits");
        assert_eq!(
            batch::all().iter().map(|r| r.mutants.len()).sum::<usize>(),
            batch::TOTAL,
            "the sum of the four tables equals the row's sweep count"
        );

        // Label counts per table, pinned in both directions: the shape of the row's honesty is these numbers, so a
        // label added to the wrong table or dropped from one has to fail something.
        let per_table: Vec<(&str, usize, usize)> = batch::all()
            .iter()
            .map(|r| {
                (
                    r.name,
                    Mutant::count_equiv(r.mutants),
                    Mutant::count_compile(r.mutants),
                )
            })
            .collect();
        assert_eq!(
            per_table,
            vec![
                ("batch-core", 2, 0),
                ("batch-scenario", 7, 0),
                ("batch-matrix", 6, 0),
                ("batch-facade", 5, 0),
            ],
            "core: the rank bound and the whole-tier bound (a shipped-profile equivalence); scenario: the three \
             hot-arm statements plus the route, the class index, the rank bound, and the whole-tier bound; matrix: \
             the hot-arm statements, the whole-tier bound, and the rank bound; facade: the two guards, the forward, \
             the route swap, and the zero-forced guard-ordering equivalence"
        );
        let equiv: usize = per_table.iter().map(|(_, e, _)| e).sum();
        assert_eq!(equiv, 20, "twenty swept equivalence rows");
        let runtime: usize = batch::all()
            .iter()
            .map(|r| r.mutants.len() - Mutant::count_equiv(r.mutants))
            .sum();
        assert_eq!(runtime, 32, "thirty-two runtime expectations");
        assert_eq!(
            batch::BATCH_CORE_MUTANTS.len() - Mutant::count_equiv(batch::BATCH_CORE_MUTANTS),
            12,
            "twelve unit-battery kills: the hot-arm statements and the class-table index are live in the unit \
             battery, which is the row's asymmetry against the integration tables"
        );

        // Which edits are the same claim at different reaches, and which diverge. `cached-slot route removed` is a
        // core kill and an integration equivalence *on purpose*, so a drift that quietly relabels it in one table
        // has to show up here.
        let mut labels: BTreeMap<&str, Vec<(&str, bool)>> = BTreeMap::new();
        for r in batch::all() {
            for m in r.mutants {
                labels
                    .entry(m.name)
                    .or_default()
                    .push((r.name, m.labels.equiv));
            }
        }
        assert_eq!(
            labels.len(),
            batch::distinct_edits(),
            "one entry per distinct edit"
        );
        let divergent: Vec<&str> = labels
            .iter()
            .filter(|(_, v)| v.iter().map(|(_, e)| *e).collect::<BTreeSet<bool>>().len() > 1)
            .map(|(n, _)| *n)
            .collect();
        assert_eq!(
            divergent,
            vec![
                "cached-slot route removed",
                "class table index granularity halved",
                "reuse arm forgets to release the slot",
                "reuse window flipped",
                "spill on the too-big request dropped"
            ],
            "the only edits allowed to carry different labels per battery are the five reach-driven ones the module \
             header documents, and this list is sorted so a new divergence is a visible change. `whole-tier bound one \
             rung short` left this set when the profile premise made it an equivalence at all three reaches."
        );
        // The core/scenario/matrix tables carry identical edit sets: the row's claim is that the *same* fourteen
        // mechanism edits were judged at three reaches, so a table that quietly grew its own private edit would
        // pass a count check and fail this.
        let core_set: BTreeSet<&str> = batch::BATCH_CORE_MUTANTS.iter().map(|m| m.name).collect();
        for (label, table) in [
            ("scenario", batch::BATCH_SCENARIO_MUTANTS),
            ("matrix", batch::BATCH_MATRIX_MUTANTS),
        ] {
            let set: BTreeSet<&str> = table.iter().map(|m| m.name).collect();
            assert_eq!(
                set, core_set,
                "{label} must judge exactly the push edits the core table declares"
            );
        }
        // Same name, same anchor, same replacement, in all three core-side tables: the divergence above is a label,
        // never a different edit.
        for m in batch::BATCH_CORE_MUTANTS {
            for (label, table) in [
                ("scenario", batch::BATCH_SCENARIO_MUTANTS),
                ("matrix", batch::BATCH_MATRIX_MUTANTS),
            ] {
                let other = table
                    .iter()
                    .find(|x| x.name == m.name)
                    .expect("same edit set");
                assert_eq!(
                    (other.old, other.new, other.occ, other.target),
                    (m.old, m.new, m.occ, m.target),
                    "{label} carries a different edit under the name {:?}",
                    m.name
                );
            }
        }
    }

    /// The sweep-count arithmetic, asserted the other way round: sweeps = distinct edits x the batteries that
    /// judge them, and the tables must equal that product. A row that claimed "52 mutation tests" by padding a
    /// table with an edit no battery can reach fails this instead of the count check above.
    #[test]
    fn batch_sweep_count_is_edits_times_batteries_sam() {
        let push_edits = batch::BATCH_CORE_MUTANTS.len();
        let facade_edits = batch::BATCH_FACADE_MUTANTS.len();
        assert_eq!(
            batch::all().len(),
            4,
            "three core-side batteries plus the facade battery"
        );
        assert_eq!(
            batch::TOTAL,
            push_edits * 3 + facade_edits,
            "each push edit rides unit + scenario + matrix; each facade edit rides the API battery"
        );
        let sum: usize = batch::all().iter().map(|r| r.mutants.len()).sum();
        assert_eq!(sum, batch::TOTAL);
        assert_eq!(sum, 52);
    }

    /// Every mutant has to actually change the file, and change it inside the function its scope names. The bound
    /// comes from the resolved span, not a literal line range, so it survives the file growing. A replacement
    /// equal to the anchor would be a no-op that reports SURVIVED forever.
    #[test]
    fn batch_mutants_all_apply_and_are_not_no_ops_sam() {
        let root = repo();
        let mut checked = 0usize;
        for r in batch::all() {
            let view = r.select_targets(&[]);
            for m in &view.mutants {
                assert_ne!(
                    m.old, m.new,
                    "{}: mutant {} replaces text with itself",
                    r.name, m.name
                );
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
                checked += 1;
            }
        }
        assert_eq!(checked, batch::TOTAL, "every mutant in every table");
    }

    /// Each `old` must occur exactly once *inside its scope*. Whole-file uniqueness is not required and is not the
    /// point (it is false here for `if p.is_null() {`, three times in lib.rs), but an anchor that repeats inside
    /// one body means `occ` decides which arm the edit lands on, and an edit whose intended arm was chosen by
    /// accident is not evidence about anything. The `push` scope resolves to exactly one body, and so does each
    /// facade scope.
    #[test]
    fn batch_anchors_are_unique_within_scope_sam() {
        let root = repo();
        let mut checked = 0usize;
        for r in batch::all() {
            for t in r.targets {
                let text = read(&root, r.files[t.file].path);
                let span = t.span(&text).unwrap_or_else(|e| {
                    panic!("round {} scope {:?} does not resolve: {e}", r.name, t.key)
                });
                let body: String = text
                    .lines()
                    .skip(span.start_line - 1)
                    .take(span.lines())
                    .collect::<Vec<_>>()
                    .join("\n");
                assert!(
                    body.contains(t.sig.trim_end()),
                    "round {}: the resolved {} body does not contain its signature",
                    r.name,
                    t.key
                );
                for m in r.mutants.iter().filter(|m| m.target == t.key) {
                    // Multi-line anchors are written as whole lines joined with `\n`, so a match count is
                    // meaningful; a one-line anchor counts within its line.
                    let n = if m.old.contains('\n') {
                        body.matches(m.old).count()
                    } else {
                        body.lines().filter(|l| l.contains(m.old)).count()
                    };
                    assert_eq!(
                        n, 1,
                        "round {}: anchor {:?} appears {} time(s) in the {} body ({}-{}), so occ={} could land on \
                         the wrong arm",
                        r.name, m.old, n, t.key, span.start_line, span.end_line, m.occ
                    );
                    checked += 1;
                }
            }
        }
        // 14 x 3 core-side + 10 facade: every mutant's anchor is checked against its own body.
        assert_eq!(checked, batch::TOTAL);
    }

    /// The scope must be doing real work where it is the only thing separating an anchor, and be harmless where
    /// the anchor is already file-unique. Both directions are pinned, so a future edit that duplicates one of these
    /// anchors (or moves one out of its function) fails here rather than silently changing what a scope means.
    #[test]
    fn batch_scope_separation_is_measured_not_assumed_sam() {
        let root = repo();
        let arena = read(&root, batch::CORE.path);
        let facade = read(&root, batch::FACADE.path);
        // The five scope signatures are file-unique, which is what `Target::body` needs to resolve them.
        for sig in [
            "pub fn push(&mut self, n: usize) -> Chunk {",
            "pub fn balloc_in(arena: &mut Arena, size: usize) -> Chunk {",
            "pub fn fetch_in(arena: &mut Arena, size: usize) -> Chunk {",
            "pub unsafe fn retire_in(arena: &mut Arena, p: *mut u8) -> bool {",
            "pub fn pointer_to_grant(p: *const u8) -> *mut u8 {",
        ] {
            assert_eq!(
                arena.matches(sig).count() + facade.matches(sig).count(),
                1,
                "scope signature {sig:?} must be unique in the file it names"
            );
        }
        // Measured: every push anchor is file-unique in arena.rs *except* the hot-slot test, which a doc comment
        // above the body quotes verbatim. That single exception is the reason the scope is load-bearing rather
        // than decorative, and the reason `mutate::apply_mutant` restricts to code lines: an unscoped
        // substring replace would hit the quoted line and edit a comment.
        for a in [
            "if n != 0 && n < FIB_UNIT {",
            "cap.wrapping_sub(n) <= n / 2 + 31",
            "self.state.hot.available = false;",
            "self.state.spill_hot();",
            "if mag < self.state.recent.len() && !self.state.recent[mag].empty() {",
            "if ri < RANK_COUNT {",
            "} else if (FIB_UNIT..=crate::config::FIB_DIRECT_LIMIT).contains(&n) {",
            "self.allocate(n)",
            "let entry_meta = crate::runs::CLASSES_BY_SIZE[(n - 1) / 32];",
            "if const { crate::config::LAUNDER } {",
        ] {
            assert_eq!(
                arena.matches(a).count(),
                1,
                "push anchor {a:?} was measured file-unique when this row was written; a second copy means the \
                 scope is the only thing separating the edits and the claim needs re-reading"
            );
        }
        assert_eq!(
            arena.matches("if self.state.hot.available {").count(),
            1,
            "the hot-slot test appears once as code (measured)"
        );
        assert_eq!(
            arena.matches("self.state.hot.available").count(),
            2,
            "the code token appears twice: the guard at the arm and the release write inside it"
        );
        // And the C++ form of the guard is quoted in doc comments (three spellings in the file), which is what an
        // unscoped `rg`-style replace could hit; `apply_in_span` restricts to code lines, checked below.
        assert!(
            arena.contains("if ( hot.available ) {")
                && arena.contains("///     if ( hot.available ) {"),
            "the quoted C++ guard, which the code-line filter in `apply_mutant` is there to skip"
        );
        assert!(
            !arena.contains("///    `if self.state.hot.available {`"),
            "the Rust form is not quoted verbatim in any doc line (measured); if that changes, the scope becomes \
             load-bearing for this anchor and the claim above needs re-reading"
        );
        // In the facade file the anchors are file-unique as written; the near-miss shapes are recorded so a future
        // duplicate shows up as a change of fact, not a silent scope decision.
        assert_eq!(
            facade.matches("tag_word(p)").count(),
            2,
            "definition + p2g tail"
        );
        assert_eq!(
            facade.matches("    tag_word(p)").count(),
            1,
            "the tail alone"
        );
        assert_eq!(facade.matches("arena.ts_pop(").count(), 1);
        assert_eq!(facade.matches("arena.push(size)").count(), 1);
        assert_eq!(facade.matches("    balloc_in(arena, size)").count(), 1);
        assert_eq!(
            facade.matches("arena.push(").count(),
            2,
            "balloc_in's route + alloc_in's grant"
        );
        // Row 2's and row 6's bodies live in the same file as `push` and are not this round's scopes;
        // `push_zeroed` carries its own copy of the hot-adoption lines, which is exactly how an unscoped edit
        // would find the wrong arm.
        assert_eq!(
            arena
                .matches("pub fn push_zeroed(&mut self, n: usize) -> Chunk {")
                .count(),
            1
        );
        assert_eq!(
            arena
                .matches("pub fn pop(&mut self, p: *mut u8, claimed: usize) -> bool {")
                .count(),
            1
        );
        let push_body = arena
            .lines()
            .skip({
                let i = arena
                    .lines()
                    .position(|l| l.contains("pub fn push(&mut self, n: usize)"))
                    .expect("push");
                i
            })
            .take_while(|l| !l.contains("pub fn push_zeroed(&mut self"))
            .collect::<Vec<_>>()
            .join("\n");
        let zeroed_body = arena
            .lines()
            .skip(
                arena
                    .lines()
                    .position(|l| l.contains("pub fn push_zeroed(&mut self"))
                    .expect("push_zeroed"),
            )
            .take_while(|l| !l.contains("fn drop(&mut self)"))
            .collect::<Vec<_>>()
            .join("\n");
        let shared: Vec<&str> = batch::BATCH_CORE_MUTANTS
            .iter()
            .filter(|m| zeroed_body.contains(m.old))
            .map(|m| m.name)
            .collect();
        // Measured: `push_zeroed` copies none of this row's anchors verbatim (it spells its hot-adoption lines
        // differently), so an unscoped edit can only land on the wrong arm through a near-miss shape, not this
        // row's own anchors. If a future refactor makes an anchor shared, this stays a warning note only while
        // the scope still resolves; the hard guarantee is `batch_mutants_all_apply_and_are_not_no_ops_sam`,
        // which asserts every landing line inside the scoped body.
        assert!(
            shared.is_empty(),
            "core anchors now shared with push_zeroed: {shared:?}"
        );
        for m in batch::BATCH_CORE_MUTANTS {
            assert!(
                push_body.contains(m.old),
                "core edit {} is outside the push body",
                m.name
            );
        }
    }

    /// No edit in this row may be a statement deletion that orphans a binding the surrounding body reads, because
    /// that would stop compiling and, with no `[compile]` label, be booked as a compile-shaped invalid row rather
    /// than measured. The static tier cannot run rustc on all 52 shapes cheaply, so it checks the property that
    /// actually breaks, and checks the applied text on a copy.
    #[test]
    fn batch_replacements_are_runtime_edits_sam() {
        for r in batch::all() {
            let view = r.select_targets(&[]);
            let tmp = hermetic_copy(r);
            let text = std::fs::read_to_string(tmp.join(r.files[0].path)).expect("copy readable");
            for m in &view.mutants {
                if m.new.trim() == ";" {
                    let old = m.old.trim();
                    assert!(
                        !(old.starts_with("let ") || old.starts_with("let mut ")),
                        "{:?}: a `;` replacement would drop a live binding ({:?}) and stop compiling, so an \
                         unlabelled mutant would be booked as a compile failure",
                        m.name,
                        m.old
                    );
                }
                if matches!(m.new.trim(), "if false {" | "if true {") {
                    assert!(
                        m.old.ends_with('{'),
                        "{:?}: expected an `if <cond> {{` shape for the constant-test replacement",
                        m.name
                    );
                }
                let a = apply_mutant(&view, &text, m).expect("applies");
                assert!(
                    a.text.contains(m.new),
                    "{:?}: replacement missing after apply",
                    m.name
                );
                // The edit must be single-point: everything before the anchor line, and everything after the
                // anchor's own lines, must be byte-identical. Line-delta arithmetic rather than a changed-line
                // count, because a multi-line anchor that collapses to one line shifts every following line and a
                // `zip` diff would count the whole tail as changed.
                let before: Vec<&str> = text.lines().collect();
                let after: Vec<&str> = a.text.lines().collect();
                let anchor_lines = m.old.lines().count();
                let new_lines = m.new.lines().count();
                let start = a.line - 1;
                assert!(
                    start < before.len(),
                    "{:?}: reported line out of range",
                    m.name
                );
                assert_eq!(
                    before.len() as isize - after.len() as isize,
                    anchor_lines as isize - new_lines as isize,
                    "{:?}: only the anchor's own lines may change height",
                    m.name
                );
                assert!(
                    before[..start] == after[..start],
                    "{:?}: something above the anchor changed",
                    m.name
                );
                assert!(
                    before[start + anchor_lines..] == after[start + new_lines..],
                    "{:?}: something below the anchor changed",
                    m.name
                );
            }
            std::fs::remove_dir_all(&tmp).expect("temp removed");
        }
    }

    /// Filters are the part of a mutation harness that can fail silently in both directions: a name that matches
    /// nothing gives a vacuous run that prints a clean-looking summary, and a name that matches a test in a
    /// *different* battery lets one level be credited with another level's kill, because cargo stops at the first
    /// failing target and the classifier sums whatever summaries it saw. So every filter is checked against the
    /// committed test names of its own file, and the four filter sets are checked for disjointness.
    #[test]
    fn batch_filters_reach_their_own_battery_sam() {
        let root = repo();
        let unit = read(&root, "fibmalloc-core/src/arena_test.rs");
        let scenario = read(&root, "fibmalloc-core/tests/uc14_batch_scenario_sam.rs");
        let matrix = read(&root, "fibmalloc-core/tests/uc14_batch_matrix_sam.rs");
        let facade = read(&root, "fibmalloc/tests/batch_family_sam.rs");

        let unit_tests: BTreeSet<String> =
            declared_tests(&unit).into_iter().map(|(n, _)| n).collect();
        let scenario_tests: BTreeSet<String> = declared_tests(&scenario)
            .into_iter()
            .map(|(n, _)| n)
            .collect();
        let matrix_tests: BTreeSet<String> = declared_tests(&matrix)
            .into_iter()
            .map(|(n, _)| n)
            .collect();
        let facade_tests: BTreeSet<String> = declared_tests(&facade)
            .into_iter()
            .map(|(n, _)| n)
            .collect();
        assert!(
            unit_tests.len() > 300,
            "arena_test.rs must be a real battery ({} tests found)",
            unit_tests.len()
        );
        assert_eq!(scenario_tests.len(), 1, "the scenario is one level-0 story");
        assert_eq!(matrix_tests.len(), 9, "the matrix is nine cells");
        assert_eq!(facade_tests.len(), 10, "the facade battery is ten tests");

        // Each core-side filter must be a test in its own battery, module-anchored so it cannot match a
        // same-named test in another target, and absent from the integration batteries.
        for f in batch::BATCH_CORE_FILTERS {
            assert!(
                unit_tests.contains(bare(f)),
                "core filter {f:?} names no test in arena_test.rs"
            );
            assert!(
                f.starts_with("arena_test::"),
                "core filter {f:?} must be module-anchored so it cannot match a same-named test elsewhere"
            );
            assert!(
                !matrix_tests.contains(bare(f)) && !scenario_tests.contains(bare(f)),
                "core filter {f:?} also reaches an integration battery"
            );
        }
        for f in batch::BATCH_SCENARIO_FILTERS {
            assert!(
                scenario_tests.contains(*f),
                "scenario filter {f:?} matches no test in uc14_batch_scenario_sam.rs"
            );
            assert!(
                !matrix_tests.contains(*f),
                "scenario filter {f:?} also matches a matrix cell"
            );
        }
        for f in batch::BATCH_MATRIX_FILTERS {
            assert!(
                matrix_tests.contains(*f),
                "matrix filter {f:?} matches no cell in uc14_batch_matrix_sam.rs"
            );
            assert!(
                !scenario_tests.contains(*f),
                "matrix filter {f:?} also matches the scenario"
            );
            assert!(
                !unit_tests.contains(*f) && !facade_tests.contains(*f),
                "matrix filter {f:?} also reaches the unit or facade battery"
            );
        }
        for f in batch::BATCH_FACADE_FILTERS {
            assert!(
                facade_tests.contains(*f),
                "facade filter {f:?} matches no test in batch_family_sam.rs"
            );
            assert!(
                !unit_tests.contains(*f)
                    && !matrix_tests.contains(*f)
                    && !scenario_tests.contains(*f),
                "facade filter {f:?} also reaches a core battery"
            );
        }
        // No filter is a substring of another filter in the same round: libtest's own prefix matching would then
        // run more than the list says, so the round's evidence would not name its cell. (libtest treats a filter
        // as a substring of the full test path, so the check is bidirectional.)
        for r in batch::all() {
            assert!(!r.filters.is_empty(), "{}: no filters", r.name);
            for a in r.filters {
                for b in r.filters {
                    if a != b {
                        assert!(
                            !b.contains(a) && !a.contains(b),
                            "{}: filters {a:?} and {b:?} overlap, so one selects the other's test as well",
                            r.name
                        );
                    }
                }
            }
        }
        // Each round's filters are exactly its own battery's tests (except the unit round, whose battery is the
        // 424-test inline module and whose filters are the eight `push`-family witnesses the row attacks against).
        let rounds_files: [(&str, &str); 4] = [
            ("batch-core", "fibmalloc-core/src/arena_test.rs"),
            (
                "batch-scenario",
                "fibmalloc-core/tests/uc14_batch_scenario_sam.rs",
            ),
            (
                "batch-matrix",
                "fibmalloc-core/tests/uc14_batch_matrix_sam.rs",
            ),
            ("batch-facade", "fibmalloc/tests/batch_family_sam.rs"),
        ];
        for (rn, file) in rounds_files {
            let r = round(rn);
            let declared: BTreeSet<String> = declared_tests(&read(&root, file))
                .into_iter()
                .map(|(n, _)| n)
                .collect();
            let mine: BTreeSet<String> = r.filters.iter().map(|f| bare(f).to_string()).collect();
            assert!(
                mine.is_subset(&declared),
                "{rn}: filters outside its battery file: {:?}",
                mine.difference(&declared).collect::<Vec<_>>()
            );
            if rn != "batch-core" {
                assert_eq!(
                    mine, declared,
                    "{rn} must carry every test its battery declares, so no cell is silently unjudged"
                );
            }
        }
    }

    /// A live filter that names an `#[ignore]`d cell reports a pass, which books a kill that never ran. Neither
    /// integration battery nor the facade battery has an ignored cell, and each round's filter list covers every
    /// test the file declares, so a future RSS-or-timing cell added to these files (row 9's trap) fails here and
    /// forces the filter list to be revisited instead of quietly narrowing the row.
    #[test]
    fn batch_matrix_has_no_ignored_cells_sam() {
        let root = repo();
        for (label, rel) in [
            ("matrix", "fibmalloc-core/tests/uc14_batch_matrix_sam.rs"),
            ("facade battery", "fibmalloc/tests/batch_family_sam.rs"),
            (
                "scenario",
                "fibmalloc-core/tests/uc14_batch_scenario_sam.rs",
            ),
        ] {
            let text = read(&root, rel);
            let ignored: Vec<String> = declared_tests(&text)
                .into_iter()
                .filter(|(_, i)| *i)
                .map(|(n, _)| n)
                .collect();
            assert_eq!(
                ignored.len(),
                0,
                "{label} battery carries ignored test(s) {ignored:?}; every live filter must be runnable, so prune \
                 them from the round's filters or run the battery serially with a note"
            );
            assert!(
                !text.contains("#[ignore"),
                "{label} battery mentions #[ignore] outside a test attribute"
            );
        }
        // The filter lists are the sizes the row's claims are written against.
        assert_eq!(batch::BATCH_MATRIX_FILTERS.len(), 9);
        assert_eq!(batch::BATCH_FACADE_FILTERS.len(), 10);
        assert_eq!(batch::BATCH_CORE_FILTERS.len(), 9);
        assert_eq!(batch::BATCH_SCENARIO_FILTERS.len(), 1);
        // And the unit battery's nine tests are distinct names, so no filter stands for two cells.
        let names: BTreeSet<&str> = batch::BATCH_CORE_FILTERS.iter().copied().collect();
        assert_eq!(names.len(), 9, "core filters must be distinct");
        let total_filters: usize = batch::all().iter().map(|r| r.filters.len()).sum::<usize>();
        assert_eq!(
            total_filters, 29,
            "9 unit + 1 scenario + 9 matrix + 10 facade"
        );
    }

    /// No `[compile]` label in this row. Row 7's live sweep found eight compile claims where every edit built,
    /// which silently inflated the row's kill count. Nothing here is argued to be refused by the type system: the
    /// laundering arm's const-falseness is carried as a *runtime* witness (forcing the test live makes every
    /// `push` hit the `debug_assert!(false, ...)` inside the block), and the matrix's profile cell asserts the pin.
    /// If an edit is ever relabelled, it must come with a recorded failing build, and this test fails first.
    #[test]
    fn batch_no_compile_claims_sam() {
        for r in batch::all() {
            assert!(
                r.compile_names().is_empty(),
                "{} carries compile-labelled mutants {:?}",
                r.name,
                r.compile_names()
            );
            assert_eq!(
                r.classify,
                Classify::WithCompile,
                "compile-shaped *output* is still classified, so a mutant that fails to build reports as one \
                 instead of being counted as a runtime kill"
            );
        }
        let total_compile: usize = batch::all()
            .iter()
            .map(|r| Mutant::count_compile(r.mutants))
            .sum();
        assert_eq!(total_compile, 0, "row 13 claims zero compile kills");
    }

    /// Every `[equiv]` in this row rests on a fact about the sources, re-read here rather than remembered:
    ///
    /// * the rank bound: `RANKS` is a fixed-size table over unit counts whose builder clamps every entry below
    ///   `MAX_RANK_LIMIT`, and `RANK_COUNT` is `MAX_RANK + 1`, so `ri < RANK_COUNT` holds for every index the tier
    ///   bound permits and the `else` arm (a `debug_assert!(false, ...)`) is unreachable;
    /// * the whole-tier bound: no unit-battery test requests exactly `FIB_DIRECT_LIMIT`, which is why the same edit
    ///   is a kill at the scenario and matrix and an equivalence at the unit battery;
    /// * the class index: no unit-battery request distinguishes `(n-1)/32` from `(n-1)/16`, while c02's census and
    ///   c03's grid rule do;
    /// * the hot arm: `hot_pop` is the only writer of `hot.available = true`, it is crate-private, and its only
    ///   callers in the tree are unit tests, so no integration battery can enter the arm;
    /// * the laundering arm: `LAUNDER` is pinned false in the shipped config, which is why forcing the test live
    ///   trips a debug assertion at runtime rather than being a compile claim;
    /// * the facade guards: `Arena::allocate` answers a zero request with the empty chunk and `tag_word` answers
    ///   null with null, which `ts_pop` then refuses, so dropping either guard leaves the observable answers alone;
    /// * the `fetch_in` forward and the `retire_in` route: `fetch_in`'s body is the one call, and `pop`/`ts_pop`
    ///   both end at `release` differing only in the retire flag, so answer-reading tests agree either way.
    #[test]
    fn batch_equiv_premises_stay_true_sam() {
        let root = repo();
        let arena = read(&root, batch::CORE.path);
        let facade = read(&root, batch::FACADE.path);
        let topo = read(&root, "fibmalloc-core/src/topology.rs");
        let cfg = read(&root, "fibmalloc-core/src/config.rs");
        let runs = read(&root, "fibmalloc-core/src/runs.rs");

        // 1. The rank table's end, and the guard the equivalence rests on.
        assert_eq!(arena.matches("if ri < RANK_COUNT {").count(), 1);
        assert!(
            topo.contains("pub static RANKS: [u8; FIB_UNITS + 1] = build_ranks();"),
            "RANKS must stay a fixed-size table over unit counts"
        );
        assert!(
            topo.contains("while rank < MAX_RANK_LIMIT as usize"),
            "build_ranks must clamp below MAX_RANK_LIMIT, which is what makes every entry a valid index"
        );
        assert!(
            topo.contains("pub const RANK_COUNT: usize = MAX_RANK as usize + 1;"),
            "RANK_COUNT = MAX_RANK + 1 is the other half of the unreachable-else premise"
        );
        // 2. The whole-tier bound and the class index: the shapes the two claims need.
        assert_eq!(
            arena
                .matches("} else if (FIB_UNIT..=crate::config::FIB_DIRECT_LIMIT).contains(&n) {")
                .count(),
            1
        );
        assert_eq!(
            arena
                .matches("let entry_meta = crate::runs::CLASSES_BY_SIZE[(n - 1) / 32];")
                .count(),
            1,
            "the class-table index the matrix census reads must still be /32"
        );
        assert!(
            runs.contains("pub static CLASSES_BY_SIZE: [ClassEntry; CLASS_TABLE_ENTRIES]"),
            "the class table is indexed by (n-1)/32 over CLASS_TABLE_ENTRIES"
        );
        // 3. The hot arm's only writer, and the arm site's own location. `Arena::push_zeroed` keeps its own copy
        //    of the guard for row 6, and `hot_pop`'s doc block quotes the assignment, so the writer premise is
        //    stated on the code lines that write it: exactly one, inside `hot_pop`'s body.
        let arm_lines: Vec<usize> = arena
            .lines()
            .enumerate()
            .filter(|(_, l)| {
                let t = l.trim();
                (t.ends_with("hot.available = true;") || t.contains("self.hot.available = true;"))
                    && !t.starts_with("///")
            })
            .map(|(i, _)| i)
            .collect();
        assert_eq!(
            arm_lines.len(),
            1,
            "exactly one arm site in code: {arm_lines:?}"
        );
        let arm_at = arm_lines[0];
        let hot_pop_decl = arena
            .lines()
            .position(|l| l.contains("fn hot_pop(&mut self, p: *mut u8) -> bool {"))
            .expect("hot_pop's body");
        // The body's extent, brace-matched rather than guessed at a window: the arm site is 64 lines into the
        // function, and a fixed "within 40 lines" window would be a number that breaks when the body grows.
        let hot_pop_end = {
            let mut depth = 0isize;
            let mut end = hot_pop_decl;
            for (i, l) in arena.lines().enumerate().skip(hot_pop_decl) {
                depth += l.matches('{').count() as isize - l.matches('}').count() as isize;
                if depth == 0 && i > hot_pop_decl {
                    end = i;
                    break;
                }
            }
            end
        };
        assert!(
            hot_pop_decl < arm_at && arm_at < hot_pop_end,
            "the single arm site (line {}) must sit inside hot_pop's body ({}-{})",
            arm_at + 1,
            hot_pop_decl + 1,
            hot_pop_end + 1
        );
        assert!(arena.contains("fn hot_pop(&mut self, p: *mut u8) -> bool {"));
        // 4. The laundering pin: const-false at the shipped profile, plus the in-body debug_assert that makes
        //    forcing the test live a runtime trip rather than a compile claim.
        assert!(
            cfg.contains("pub const LAUNDER: bool = false;"),
            "the laundering arm's const-falseness is the premise of the runtime witness"
        );
        assert!(arena.contains("push: launder(n) is unported and LAUNDER is pinned false"));
        // 4b. The whole-tier bound, now a profile-wide equivalence at every reach: with `FIB_DIAGNOSTIC == 0`
        // the tier arm this edit narrows and `allocate`'s direct-limit arm coincide at `FIB_DIRECT_LIMIT`, so a
        // request the narrowed arm declines is answered identically by the fall-through. Both premises re-read
        // from the committed config and source: the constant's value, and `allocate`'s bound expressed as
        // `FIB_DIRECT_LIMIT - FIB_DIAGNOSTIC` inside its own body (the file has the same expression in
        // `temporal_key`, which is why the check is scoped to the function).
        assert!(
            cfg.contains("pub const FIB_DIAGNOSTIC: usize = if DOCTOR { HDR_OFFSET } else { 0 };")
        );
        assert!(
            cfg.contains("assert_eq!(FIB_DIAGNOSTIC, 0);"),
            "config's own unit test pins the shipped value"
        );
        {
            let alloc_start = arena
                .find("pub fn allocate(&mut self, n: usize) -> Chunk {")
                .expect("allocate's body");
            let alloc_body = &arena[alloc_start..];
            assert!(
                alloc_body.contains("} else if n <= crate::config::FIB_DIRECT_LIMIT - crate::config::FIB_DIAGNOSTIC {"),
                "allocate's direct arm is bounded by the same limit minus the diagnostic, which is what makes the \
                 tier fall-through answer identically when FIB_DIAGNOSTIC == 0"
            );
        }
        // 5. The facade guards, and the two answers that make them pass-throughs.
        assert_eq!(
            facade.matches("if size == 0 {").count(),
            1,
            "balloc_in's zero guard is the file's only size==0 test"
        );
        assert!(facade.contains("    if size == 0 {\n        return Chunk::EMPTY;\n    }"));
        assert!(
            facade.contains("    if size == 0 {\n        return Chunk::EMPTY;\n    }\n    let c = arena.push(size);"),
            "balloc_in's zero guard returns before the push line the size.max(1) edit mutates, which is the \
             order premise of the zero-forced equivalence"
        );
        assert!(
            arena.contains("        if n == 0 {\n            return Chunk::EMPTY;\n        }"),
            "allocate's zero arm is what makes dropping balloc_in's guard an equivalence"
        );
        assert!(
            facade.contains("    if p.is_null() || !(p as usize).is_multiple_of(TAG_SIZE) {\n        return core::ptr::null_mut();\n    }"),
            "tag_word's null arm is half the null-guard premise"
        );
        assert!(
            arena.contains("        if p.is_null() {\n            return false;\n        }\n        self.state.release(p, claimed, true, None)"),
            "ts_pop refusing null is the other half"
        );
        // 6. `fetch_in` is a bare forward: measured, its whole body is the one call.
        assert!(facade.contains("pub fn fetch_in(arena: &mut Arena, size: usize) -> Chunk {\n    balloc_in(arena, size)\n}"));
        // 7. The route swap's premise: both routes end at `release`, differing by the retire flag.
        assert!(
            arena.contains("self.state.release(p, claimed, true, None)"),
            "ts_pop = release with the retire flag true"
        );
        assert!(
            arena
                .matches("self.state.release(p, claimed, false, None)")
                .count()
                >= 1,
            "pop = release with the flag false, which is the shared answer path"
        );
        assert!(
            runs.contains("take() on an empty batch magazine")
                || runs.contains("take() on an empty magazine"),
            "Magazine::take's non-empty assertion is what makes the guard-drop edit observable at all"
        );
    }

    /// The integration equivalences ("the hot arm's statements are dead at these two batteries", "the magazine
    /// route is never filled there", "the facade battery reads answers, not queues") are claims about what the
    /// *committed battery files* can do, so this test re-reads the files. If a battery ever grows the reach the
    /// labels say it lacks, the labels stop being measured and the row would be claiming a survivor it never
    /// observed; that has to fail here.
    #[test]
    fn batch_matrix_reach_premises_stay_true_sam() {
        let root = repo();
        let scenario = read(&root, "fibmalloc-core/tests/uc14_batch_scenario_sam.rs");
        let matrix = read(&root, "fibmalloc-core/tests/uc14_batch_matrix_sam.rs");
        for (name, text) in [("scenario", &scenario), ("matrix", &matrix)] {
            for banned in ["hot_pop", "spill_hot", "store_slot", "cache_slot"] {
                assert_eq!(
                    text.matches(banned).count(),
                    0,
                    "{name} must not mention {banned}: arming the hot slot or filling a magazine is the only way \
                     an integration battery could make the hot-arm statements live, and the hot-arm and route \
                     `[equiv]` labels rest on it not happening (the whole-tier and rank equivalences rest on \
                     separate premises, not this one)"
                );
            }
            // And no private state access at all: these batteries are integration tests, so `arena.state` is not
            // even visible to them. The check is that they do not reach inside the arena by any other name.
            assert!(
                !text.contains("state.hot"),
                "{name} must not touch the hot slot"
            );
            assert!(
                !text.contains("recent["),
                "{name} must not index the recent-magazine array"
            );
            // They are integration tests of the *core* type, which is what makes them able to call `push` at all.
            assert!(
                text.contains("use fibmalloc_core") || text.contains("Arena::new()"),
                "{name} must exercise the arena directly"
            );
        }
        // The core unit battery *does* reach the arm-writer, which is what makes the core table's twelve kills
        // live rather than the same dead code measured three times. Measured: twelve hot_pop call sites, all in
        // `arena_test.rs`, none anywhere else in the tree (checked repo-wide at drafting).
        let unit = read(&root, "fibmalloc-core/src/arena_test.rs");
        let callers: Vec<&str> = unit.lines().filter(|l| l.contains(".hot_pop(")).collect();
        assert_eq!(
            callers.len(),
            12,
            "measured: twelve hot_pop call sites in the unit battery"
        );
        assert!(unit.contains("a.state.hot_pop(w.ptr), \"the whole grant pops through hot\""));
        assert!(unit.contains("a.state.hot_pop(c.ptr)"));
        // The tests this row's core filters name are among the ones that reach it: the reuse test arms the slot
        // and drives push's own spill-then-re-serve round trip (the class-index witness), the cached-slot witness
        // isolates push's [arena-push-8] spill (the too-big-spill witness), the rank test pops a whole grant
        // through it, and the spill tests exercise the drain.
        for f in [
            "push_reuses_the_hot_slot_then_spills_to_the_magazine",
            "push_spills_a_too_big_hot_block_before_serving_a_cached_slot",
            "push_takes_a_parked_whole_run_for_a_rank_request",
            "spill_hot_empties_the_slot_and_clears_hot",
        ] {
            assert!(
                unit.contains(&format!("fn {f}")),
                "core filter names a test that must exist: {f}"
            );
        }
        // The batteries call the mechanism directly (core altitude), which is the row's level-1 claim.
        assert!(scenario.contains("a.push(") && matrix.contains("a.push("));
        // The unit battery's requests, which is half of the whole-tier-bound premise and the whole of the
        // class-index *kill* premise. Scoped to *the nine tests this round runs*, not the file: `arena_test.rs`
        // mentions `FIB_DIRECT_LIMIT` 23 times in tests this row does not filter, so a whole-file count would be
        // the wrong measure. Read per test body instead: none of the nine pushes exactly `FIB_DIRECT_LIMIT` (so
        // the tier bound stays an equivalence at this reach), *and* the filtered set does read the class table
        // (so the index is a kill here, not the equivalence it was mislabelled as before).
        let mut filtered = String::new();
        for f in batch::BATCH_CORE_FILTERS {
            let name = bare(f);
            let b = test_body(&unit, name);
            filtered.push_str(&b);
            filtered.push('\n');
            assert_eq!(
                b.matches("push(FIB_DIRECT_LIMIT)").count()
                    + b.matches("push(crate::config::FIB_DIRECT_LIMIT)").count(),
                0,
                "core filter {name:?} pushes exactly the direct limit, so the whole-tier-bound `[equiv]` would \
                 become a kill and must be relabelled"
            );
        }
        assert!(
            filtered.matches("CLASSES_BY_SIZE").count() >= 1,
            "a filtered core test reads the class table (the reuse test drives push's own spill/re-serve, and the \
             cached-slot witness keys the magazine explicitly), which is exactly why the index is a KILL at this \
             reach and must not be relabelled `[equiv]` here"
        );
        // The oversize arm that *is* here asks for one unit past the limit, which the bound admits either way;
        // the measured shape of that request, pinned so the equivalence is about a real code path and not about
        // a battery that never reaches the tier at all.
        assert!(
            filtered.contains("let over = crate::config::FIB_DIRECT_LIMIT + FIB_UNIT;"),
            "the oversize fall-through witness is what keeps the bound claim about an exercised arm"
        );
        assert!(
            unit.contains("a.push(0)"),
            "the zero witness is here, which is what kills the guard edits"
        );
        // The facade battery's sizes: the `fetch_in` equivalence is claimed only for sizes where the guards are
        // pass-throughs, so the exact request set is pinned.
        let facade = read(&root, "fibmalloc/tests/batch_family_sam.rs");
        assert!(
            facade.contains("const BATCH: usize = 4096;"),
            "the facade battery's size"
        );
        assert_eq!(facade.matches("fetch_in(&mut arena, BATCH)").count(), 1);
        assert_eq!(facade.matches("fetch_in(&mut arena, 0)").count(), 1);
        assert!(
            !facade.contains("fetch_in(&mut arena, 1)"),
            "a fetch request below the unit would make the guard-skipping equivalence measurable, so it must be \
             relabelled rather than left as a claim"
        );
        // And the facade battery reads no queue state, which is the route-swap premise: it asserts answers only.
        for banned in [
            "state.parked",
            "state.quarantined",
            "state.recent",
            "state.hot",
        ] {
            assert!(
                !facade.contains(banned),
                "the facade battery must not read {banned}: the route-swap equivalence is claimed because it \
                 observes answers, not queues"
            );
        }
        // c04 is the battery that *does* separate the two routes, which is why the facade label is scoped to the
        // facade battery rather than stated as a property of the mechanism.
        assert!(
            matrix.contains("c04_parked_and_quarantined_returns_differ_on_the_next_request_sam")
        );
    }

    /// Each kill claim names a witness assertion. This re-reads the committed assertions, so a battery that was
    /// later "simplified" into not checking the thing the label claims fails the static tier instead of leaving a
    /// round whose survivors are argued rather than measured.
    #[test]
    fn batch_witnesses_still_assert_what_the_claims_need_sam() {
        let root = repo();
        let unit = read(&root, "fibmalloc-core/src/arena_test.rs");
        let scenario = read(&root, "fibmalloc-core/tests/uc14_batch_scenario_sam.rs");
        let matrix = read(&root, "fibmalloc-core/tests/uc14_batch_matrix_sam.rs");
        let facade = read(&root, "fibmalloc/tests/batch_family_sam.rs");

        // Unit battery: the hot-slot / reuse / spill / magazine witnesses, the parked-run and zero witnesses, and
        // the new isolated spill witness that kills `spill on the too-big request dropped` at this reach.
        for w in [
            "push hands back the outstanding hot slot",
            "the new grant became hot",
            "the spilled slot came back from the magazine",
            "push's [arena-push-8] spill parked c in its magazine",
            "push took the parked run",
            "a zero request is not served",
            "and re-parks",
            "and the grant is the whole capacity, not 48",
        ] {
            assert!(unit.contains(w), "arena_test.rs no longer asserts {w:?}");
        }
        // Scenario: the three ladder rungs (1, 6144, the direct limit), the writable span, and the whole return.
        for w in [
            "let small = a.push(1);",
            "assert_eq!(small.len, 32",
            "let whole = a.push(6144);",
            "assert_eq!(whole.len, 8192",
            "let big = a.push(FIB_DIRECT_LIMIT);",
            "assert_eq!(big.len, 364_544",
        ] {
            assert!(
                scenario.contains(w),
                "the scenario no longer contains {w:?}"
            );
        }
        let requests: Vec<&str> = scenario.lines().filter(|l| l.contains("a.push(")).collect();
        assert!(
            requests.len() >= 3,
            "the scenario must still make several tier requests"
        );
        // Matrix: the census (the class-index witness), the grid rule, the ladder rung, the re-serve identity, the
        // quarantine half, and the profile pin (the bound and laundering claims' premise).
        assert!(
            matrix.contains("for n in 1..400usize {")
                && matrix.contains("(387, 399)")
                && matrix.contains("c.len % 32 == 0"),
            "c02's overshoot census and c03's grid rule are the class-index witness; all parts must be there"
        );
        assert!(
            matrix.contains("(FIB_DIRECT_LIMIT, 364_544)"),
            "c01's ladder rung is the whole-tier bound's witness"
        );
        assert!(
            matrix.contains(
                "assert_eq!(again.ptr, w.ptr, \"c04: push takes the parked run for its rank\")"
            ),
            "c04's re-serve identity is the parked-arm witness and the premise the facade route-swap label leans on"
        );
        assert!(
            matrix.contains("assert_ne!(later.ptr, again.ptr"),
            "c04's quarantine half"
        );
        assert!(
            matrix.contains("assert_eq!(FIB_DIRECT_LIMIT, 262_144")
                && matrix.contains("!fibmalloc_core::config::LAUNDER"),
            "the profile cell pins the constants the bound and laundering claims rest on"
        );
        // Facade: the whole-grant answer, the writable-span bound, the zero answer, the refusals, and the round trip.
        for w in [
            "let c = fibmalloc::balloc_in(&mut arena, BATCH);",
            "fill(&c, 0x5a);",
            "*c.ptr.add(c.len - 1)",
            "retire_in accepted a tagged usable pointer",
            "retire_in refused a real grant base",
            "let base = fibmalloc::pointer_to_grant(p);",
        ] {
            assert!(
                facade.contains(w),
                "the facade battery no longer contains {w:?}"
            );
        }
        assert!(
            facade.contains("assert!(!c.ptr.is_null()"),
            "balloc_in's grant is checked for presence"
        );
        // The off-grid truncation witness: a 1000-byte request must report the 1024 grant, never the 1000 asked
        // for. This is the committed assertion that kills `grant truncated to the request` at the facade reach.
        assert!(
            facade.contains("assert_eq!(off.len, 1024, \"the grant is rounded up to the capacity, not truncated to the 1000 asked for\")"),
            "the facade battery no longer contains the off-grid truncation witness"
        );
        assert_eq!(
            facade.matches("fibmalloc::retire_in").count(),
            18,
            "the measured refusal/accept read sites"
        );
    }

    /// An `[equiv]` label is a claim about a *specific* battery's blindness, not about the mechanism. So the
    /// battery has to be a real battery: if the facade file were one smoke test, four `[equiv]` labels would be
    /// "nothing was tested" dressed as a measured equivalence.
    #[test]
    fn batch_equivalence_labels_are_not_substitutes_for_a_battery_sam() {
        let root = repo();
        let facade = read(&root, "fibmalloc/tests/batch_family_sam.rs");
        let tests = declared_tests(&facade);
        assert_eq!(tests.len(), 10);
        // Answers in both directions: grants accepted, and refusals for gone / foreign / null / tagged pointers.
        // Counted from the assertion shape (not a message string) so a reword cannot silently zero the witness.
        let accepts = retire_asserts(&facade, true);
        let refuses = retire_asserts(&facade, false);
        assert_eq!(
            accepts, 7,
            "the battery must accept live grants at 7 measured sites"
        );
        assert_eq!(
            refuses, 6,
            "and refuse gone/foreign/null/tagged ones at 6 measured sites"
        );
        assert!(
            facade.contains("core::ptr::null_mut()"),
            "the null-answer witness (the null-guard equivalence's surrounding contract)"
        );
        // Same shape at the matrix: nine cells, and the profile cell is one of them.
        let matrix = read(&root, "fibmalloc-core/tests/uc14_batch_matrix_sam.rs");
        assert_eq!(declared_tests(&matrix).len(), 9);
        assert!(matrix.contains("fn batch_matrix_shipped_profile_sam"));
        // And at the scenario: one committed level-0 story, with the divide-and-return-through-the-queue half.
        let scenario = read(&root, "fibmalloc-core/tests/uc14_batch_scenario_sam.rs");
        assert_eq!(declared_tests(&scenario).len(), 1);
        assert!(
            scenario.contains("a.pop("),
            "the scenario's whole-return half reads the queue route"
        );
    }

    /// The canned sweep, run against a throwaway copy: the loop must classify each output shape into the bucket
    /// the tables expect, and a broken battery must not be able to report a passing row. The outputs are what
    /// cargo actually prints; a mutant that stops the battery building prints no test summary, which is `Invalid`
    /// (not a kill) because this row claims no compile kills.
    #[test]
    fn batch_sweep_loop_classifies_canned_output_sam() {
        let r = round("batch-matrix");
        let view = r.select_targets(&[]);
        let tmp = hermetic_copy(r);

        // Kill for every runtime edit, survived for every labelled one, in table order.
        let outs: Vec<String> = view
            .mutants
            .iter()
            .map(|m| {
                if m.labels.equiv {
                    format!(
                        "running {} tests\ntest result: ok. {} passed; 0 failed; 0 ignored; 0 measured\n",
                        r.filters.len(),
                        r.filters.len()
                    )
                } else {
                    format!(
                        "running {} tests\ntest c02_most_small_requests_answer_as_a_larger_whole_span_sam ... FAILED\n\
                         test result: FAILED. {} passed; 1 failed; 0 ignored; 0 measured\n",
                        r.filters.len(),
                        r.filters.len() - 1
                    )
                }
            })
            .collect();
        let mut backend = Scripted::new(&outs.iter().map(|s| s.as_str()).collect::<Vec<_>>());
        let rep: Report = sweep(&view, &tmp, &SweepOptions::default(), &mut backend);
        assert_eq!(rep.total, r.mutants.len());
        assert_eq!(
            rep.killed,
            r.mutants.len() - Mutant::count_equiv(r.mutants),
            "canned kills: {}",
            rep.summary_line()
        );
        assert_eq!(
            rep.equivalences.len(),
            Mutant::count_equiv(r.mutants),
            "canned equivalences"
        );
        assert_eq!(rep.invalid, 0);
        assert_eq!(rep.masked, 0);
        assert_eq!(
            rep.gaps,
            Vec::<String>::new(),
            "no unlabelled survivors: {:?}",
            rep.rows
        );
        assert_eq!(rep.unexpected_kills, Vec::<String>::new());
        assert!(rep.restored, "the sweep must restore the copy");
        assert!(
            rep.passes(),
            "the canned clean round must pass: {}",
            rep.text()
        );
        std::fs::remove_dir_all(&tmp).expect("temp removed");

        // A compile failure on an unlabelled mutant is invalid, never a silent kill: that is the exact shape row
        // 7's bogus compile claims took.
        for r2 in batch::all() {
            let view2 = r2.select_targets(&[]);
            let n = view2.mutants.len();
            let bad = "error[E0308]: mismatched types\n  --> fibmalloc-core/src/arena.rs:6770:29\ncould not compile for `fibmalloc-core`\n";
            let tmp2 = hermetic_copy(r2);
            let outs = vec![bad; n];
            let mut backend = Scripted::new(&outs);
            let rep: Report = sweep(&view2, &tmp2, &SweepOptions::default(), &mut backend);
            std::fs::remove_dir_all(&tmp2).ok();
            assert_eq!(rep.invalid, n, "{}: a build failure is not a kill", r2.name);
            assert_eq!(rep.killed, 0);
            assert_eq!(
                rep.equivalences.len(),
                0,
                "nothing was measured, so no label is confirmed"
            );
            assert!(!rep.passes());
        }
    }

    /// A battery that never runs is worse than a missing one: an anchor that stopped matching, or a filter that
    /// selects nothing, both print a summary that reads as "the suite is weak" or "the round is clean". Forcing a
    /// vacuous backend (canned `ok. 0 passed` for every mutant) proves the classifier marks every row invalid and
    /// that the round cannot pass.
    #[test]
    fn batch_canned_zero_tests_is_vacuous_not_clean_sam() {
        let vacuous = "running 0 tests\ntest result: ok. 0 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n";
        for r in batch::all() {
            let view = r.select_targets(&[]);
            let n = view.mutants.len();
            let tmp = hermetic_copy(r);
            let outs = vec![vacuous; n];
            let mut backend = Scripted::new(&outs);
            let rep: Report = sweep(&view, &tmp, &SweepOptions::default(), &mut backend);
            std::fs::remove_dir_all(&tmp).expect("temp removed");
            assert_eq!(rep.invalid, n, "{:?} must be reported vacuous", r.name);
            assert_eq!(rep.killed, 0, "{:?} measured nothing", r.name);
            assert_eq!(
                rep.equivalences.len(),
                0,
                "{:?} has no measured rows",
                r.name
            );
            assert!(!rep.passes(), "a vacuous sweep cannot pass: {}", r.name);
        }
    }

    /// These rounds stay out of the generated catalogue, so `mutate_rounds::TOTAL` remains a contract with that
    /// module's own battery and row 13's numbers are checkable only against row 13's own evidence files.
    #[test]
    fn batch_rounds_are_not_counted_in_the_generated_catalogue_sam() {
        let names: Vec<&str> = fibmalloc_sam_tools::mutate_rounds::all()
            .iter()
            .map(|r| r.name)
            .collect();
        for n in [
            "batch-core",
            "batch-scenario",
            "batch-matrix",
            "batch-facade",
        ] {
            assert!(
                !names.contains(&n),
                "{n} leaked into the generated catalogue"
            );
        }
        assert_eq!(names.len(), 12, "the generated catalogue is twelve rounds");
        assert_eq!(
            fibmalloc_sam_tools::mutate_rounds::TOTAL,
            377,
            "and its mutant count is untouched by these rounds"
        );
        for r in batch::all() {
            assert!(r.neuter.is_none(), "{} uses no neuter pass", r.name);
        }
    }

    /// The row's cross-reach claim, stated as the tables must agree: the same `push` edit is labelled differently
    /// at different batteries *only* for the six documented reach reasons. A new divergence (or a removed one)
    /// means a table was edited without the measurement that justifies it.
    #[test]
    fn batch_reach_asymmetry_is_the_documented_one_sam() {
        let mut by_name: BTreeMap<&str, BTreeMap<&str, bool>> = BTreeMap::new();
        for r in batch::all() {
            for m in r.mutants {
                by_name
                    .entry(m.name)
                    .or_default()
                    .insert(r.name, m.labels.equiv);
            }
        }
        // 1. The hot-arm statements and the magazine route: kill at the unit, equivalence at both integration
        //    batteries. Their premise is `hot_pop` being unit-test-only (`batch_matrix_reach_premises_stay_true_sam`).
        for n in [
            "reuse window flipped",
            "reuse arm forgets to release the slot",
            "spill on the too-big request dropped",
            "cached-slot route removed",
        ] {
            let m = &by_name[n];
            assert_eq!(
                (
                    m.get("batch-core"),
                    m.get("batch-scenario"),
                    m.get("batch-matrix")
                ),
                (Some(&false), Some(&true), Some(&true)),
                "{n}: expected a unit kill and two integration equivalences"
            );
        }
        // 2. The whole-tier bound is a profile-wide equivalence at every reach: with `FIB_DIAGNOSTIC == 0` the
        //    tier arm and `allocate`'s direct-limit arm coincide at FIB_DIRECT_LIMIT and drain the same parked list,
        //    so narrowing the arm moves *which* function answers, never the answer. No battery kills it.
        let m = &by_name["whole-tier bound one rung short"];
        assert_eq!(
            (
                m.get("batch-core"),
                m.get("batch-scenario"),
                m.get("batch-matrix")
            ),
            (Some(&true), Some(&true), Some(&true)),
            "the bound is the same equivalence at every reach (a shipped-profile fact, not a battery blind spot)"
        );
        // 3. The class index: a kill at the unit battery and the matrix census, an equivalence only at the
        //    scenario (whose requests never consult the shifted index or land on one entry).
        let m = &by_name["class table index granularity halved"];
        assert_eq!(
            (
                m.get("batch-core"),
                m.get("batch-scenario"),
                m.get("batch-matrix")
            ),
            (Some(&false), Some(&true), Some(&false)),
            "the class index is killed by the unit reuse test and the matrix census, equivalent only at the \
             scenario"
        );
        // 4. Everything else is claimed live at all three reaches.
        let live_at_all: Vec<&str> = by_name
            .iter()
            .filter(|(_, m)| m.len() == 3 && m.values().all(|v| !*v))
            .map(|(n, _)| *n)
            .collect();
        assert_eq!(
            live_at_all,
            vec![
                "empty-magazine guard dropped",
                "fall-through tail answers nothing",
                "hot availability test inverted",
                "laundering arm forced live",
                "parked-run re-serve guard never taken",
                "small-tier bound widened to every size",
                "small-tier zero guard dropped"
            ],
            "the seven edits the row claims as kills at every battery"
        );
        // 5. The rank bound equivalence is claimed at all three, for the same table-end premise.
        let m = &by_name["parked-run re-serve bound test deleted"];
        assert_eq!(m.len(), 3);
        assert!(
            m.values().all(|v| *v),
            "unreachable else arm at every reach"
        );
    }

    // -------------------------------------------------------------------------
    // Evidence reading: the committed reports, and the union they have to close.
    // -------------------------------------------------------------------------

    /// Where a round's measured report lives. Committed rather than scratch: a dashboard number with no report
    /// behind it is exactly what this row was partial for.
    ///
    /// Where a round's measured report is read from.
    ///
    /// Delegates to the shared module rather than re-spelling the scan. The local copy required a stamp of
    /// fifteen characters *or more* where the shared rule requires exactly fifteen, so this tier would pick a
    /// file no other checker can select, and the two disagree in writing about which sweep closed the row.
    fn evidence_path(rnd: &str) -> PathBuf {
        fibmalloc_sam_tools::evidence::resolve_report(
            &fibmalloc_sam_tools::evidence::evidence_dir(),
            rnd,
        )
    }

    /// One recorded round, read back.
    struct RoundEvidence {
        round: String,
        runner: String,
        summary: String,
        /// edit name, recorded verdict label, scope key
        rows: Vec<(String, String, String)>,
    }

    fn parse_evidence(text: &str) -> RoundEvidence {
        let mut ev = RoundEvidence {
            round: String::new(),
            runner: String::new(),
            summary: String::new(),
            rows: Vec::new(),
        };
        for l in text.lines() {
            if let Some(rest) = l.strip_prefix("round: ") {
                ev.round = rest.trim().to_string();
            } else if let Some(rest) = l.strip_prefix("runner: ") {
                ev.runner = rest.trim().to_string();
            } else if l.starts_with("killed=") {
                ev.summary = l.trim().to_string();
            } else if let Some(rest) = l.strip_prefix("verdict\t") {
                let mut f = rest.split('\t');
                let name = f.next().unwrap_or_default().to_string();
                let status = f.next().unwrap_or_default().to_string();
                let target = f.next().unwrap_or_default().to_string();
                if !name.is_empty() && !status.is_empty() {
                    ev.rows.push((name, status, target));
                }
            }
        }
        ev
    }

    /// The recorded verdict for one edit in one round.
    fn verdict_of<'a>(ev: &'a RoundEvidence, name: &str) -> Option<&'a str> {
        ev.rows
            .iter()
            .find(|(n, _, _)| n == name)
            .map(|(_, s, _)| s.as_str())
    }

    /// A round's committed report must be that round's: right name, one row per mutant in its table, the same
    /// edit names, and no row that failed to decide. Otherwise a stale file from a renamed table could be counted
    /// toward the row, or an INVALID/MASKED row read as a result.
    #[test]
    fn batch_recorded_verdicts_match_the_tables_sam() {
        for r in batch::all() {
            let text = std::fs::read_to_string(evidence_path(r.name)).unwrap_or_else(|e| {
                panic!(
                    "{}: no committed evidence ({e}): run the live sweep",
                    r.name
                )
            });
            let ev = parse_evidence(&text);
            assert_eq!(ev.round, r.name, "evidence file is for another round");
            assert_eq!(
                ev.rows.len(),
                r.mutants.len(),
                "{}: the recorded report has {} row(s), the table has {} mutant(s)",
                r.name,
                ev.rows.len(),
                r.mutants.len()
            );
            let recorded: BTreeSet<&str> = ev.rows.iter().map(|(n, _, _)| n.as_str()).collect();
            let declared: BTreeSet<&str> = r.mutants.iter().map(|m| m.name).collect();
            assert_eq!(
                recorded, declared,
                "{}: rows are not the table's edits",
                r.name
            );
            assert!(!ev.summary.is_empty(), "{}: no summary line", r.name);
            assert!(
                ev.runner.contains("--test") || ev.runner.contains("--lib"),
                "{}: the recorded command must name the battery it ran, so the verdicts are attributable",
                r.name
            );
            for (name, status, _) in &ev.rows {
                assert!(
                    matches!(
                        status.as_str(),
                        "KILLED-RUNTIME"
                            | "SURVIVED"
                            | "KILLED-COMPILE"
                            | "KILLED-CONST"
                            | "KILLED-NOTCONST"
                    ),
                    "{}: recorded verdict {status:?} for {name:?} is not a measurement (BAD-MUT/MASKED means the \
                     round did not decide it)",
                    r.name
                );
                assert!(
                    !status.contains("COMPILE"),
                    "{}: a compile kill was recorded in a row that claims none",
                    r.name
                );
            }
        }
    }

    /// The row's verdict, read off the committed reports rather than reasoned: every labelled equivalence is
    /// confirmed SURVIVED by the round that carried it, no unlabelled edit survived, and every distinct edit is
    /// either killed by some battery or equivalent everywhere it is claimed. A label the sweep did not confirm, or
    /// a survivor with no label, fails here. This runs un-gated on `FIBMALLOC_MUTATE_FULL`, like rows 7 and 8.
    #[test]
    fn batch_union_closes_the_row_sam() {
        let mut by_round: BTreeMap<&str, RoundEvidence> = BTreeMap::new();
        let mut missing: Vec<&str> = Vec::new();
        for r in batch::all() {
            let p = evidence_path(r.name);
            match std::fs::read_to_string(&p) {
                Ok(text) => {
                    fibmalloc_sam_tools::evidence::require_report_identity(
                        r,
                        &runner_for(r.name),
                        &text,
                        &p,
                        &repo_root(),
                    );
                    by_round.insert(r.name, parse_evidence(&text));
                }
                Err(_) => missing.push(r.name),
            }
        }
        assert!(
            missing.is_empty(),
            "no recorded report for {missing:?}; row 13's breadth claim needs all four sweeps on file. Re-measure \
             with FIBMALLOC_MUTATE_FULL=1 cargo test -p fibmalloc-sam-tools --test mutate_batch_sam -- --exact \
             tests::batch_<round>_full_sweep_sam, which writes evidence-sam/<round>-<UTC timestamp>.txt"
        );

        let mut gaps: Vec<String> = Vec::new();
        let mut unconfirmed: Vec<String> = Vec::new();
        let mut lines: Vec<String> = Vec::new();
        let mut killed_edits = 0usize;
        let mut equiv_edits = 0usize;

        // Every sweep row must match the label its table carries: runtime-labelled edits killed, `[equiv]` edits
        // survived. A survivor that is not labelled is a gap in the battery; a kill against a label means the
        // label claims indistinguishability the battery disproves.
        for r in batch::all() {
            let ev = &by_round[r.name];
            for m in r.mutants {
                let v = verdict_of(ev, m.name).expect("row exists");
                if m.labels.equiv {
                    if v != "SURVIVED" {
                        unconfirmed.push(format!(
                            "{}: {:?} labelled [equiv] recorded {v}",
                            r.name, m.name
                        ));
                    }
                } else if v == "SURVIVED" {
                    gaps.push(format!("{}: {:?} survived with no label", r.name, m.name));
                }
            }
        }

        // Per distinct edit: killed somewhere, or equivalence everywhere it is claimed.
        let mut seen: BTreeMap<&str, Vec<(&str, bool, &str)>> = BTreeMap::new();
        for r in batch::all() {
            for m in r.mutants {
                let v = verdict_of(&by_round[r.name], m.name).expect("row exists");
                seen.entry(m.name)
                    .or_default()
                    .push((r.name, m.labels.equiv, v));
            }
        }
        for (name, rows) in &seen {
            let any_kill = rows.iter().any(|(_, _, v)| v.starts_with("KILLED"));
            let all_equiv = rows.iter().all(|(_, e, _)| *e);
            if all_equiv {
                equiv_edits += 1;
            } else if any_kill {
                killed_edits += 1;
            } else {
                gaps.push(format!(
                    "{name}: no battery killed it and it is not labelled equivalent everywhere"
                ));
            }
            let killers: Vec<&str> = rows
                .iter()
                .filter(|(_, _, v)| v.starts_with("KILLED"))
                .map(|(rn, _, _)| *rn)
                .collect();
            lines.push(format!(
                "  {:<44} {:>7} {}",
                name,
                if all_equiv { "equiv" } else { "killed" },
                killers.join("+")
            ));
        }
        assert!(
            unconfirmed.is_empty(),
            "labelled equivalences the recorded sweeps did NOT confirm:\n{}",
            unconfirmed.join("\n")
        );
        assert!(
            gaps.is_empty(),
            "row 13 does not close: {}\n{}",
            gaps.join("\n"),
            lines.join("\n")
        );
        assert_eq!(
            seen.len(),
            batch::distinct_edits(),
            "the union is over the row's distinct edits"
        );
        assert_eq!(
            killed_edits + equiv_edits,
            batch::distinct_edits(),
            "every edit is either killed somewhere or equivalent everywhere: {}",
            lines.join("\n")
        );
        // The row's shape, from the reports: eighteen edits killed, six no battery can kill.
        assert_eq!(killed_edits, 17, "edit-level kills: {}", lines.join("\n"));
        assert_eq!(
            equiv_edits, 7,
            "edits no battery can kill, and that is the measured answer"
        );

        // And the per-battery kill counts, since the dashboard row cites them.
        let kills = |rn: &str| -> usize {
            by_round[rn]
                .rows
                .iter()
                .filter(|(_, v, _)| v.starts_with("KILLED"))
                .count()
        };
        assert_eq!(kills("batch-core"), 12, "the unit battery's twelve kills");
        assert_eq!(kills("batch-scenario"), 7, "the level-0 battery's seven");
        assert_eq!(kills("batch-matrix"), 8, "the level-1 battery's eight");
        assert_eq!(kills("batch-facade"), 5, "the API battery's five");
    }

    /// The reports must be reproducible commands, not prose: the recorded runner carries every filter the round
    /// declares, so a reader can re-run exactly the battery that decided the verdicts.
    #[test]
    fn batch_evidence_names_the_battery_it_ran_sam() {
        for r in batch::all() {
            let text = std::fs::read_to_string(evidence_path(r.name)).expect("committed evidence");
            let ev = parse_evidence(&text);
            for f in r.filters {
                assert!(
                    ev.runner.contains(f),
                    "{}: the recorded command does not carry the filter {f:?}, so the report cannot be re-run \
                     against the same battery",
                    r.name
                );
            }
            assert!(
                ev.runner.contains("cargo"),
                "recorded command: {}",
                ev.runner
            );
            assert!(
                text.contains(&format!("profile: {}", ev_runner_profile(&ev.runner))),
                "{}: the report must state the build profile it measured, so a dev-profile survivor is not read as \
                 a release-profile one",
                r.name
            );
        }
    }

    /// Both READMEs claim the too-big-spill survivor was a blind spot rather than an equivalence, in a specific
    /// measurable form: deleting push's own `[arena-push-8]` `spill_hot()` passes the whole arena unit battery and
    /// fails only the witness. The `batch-core` sweep cannot show that, because it runs nine filtered tests, so the
    /// claim used to rest on a run nobody had recorded. This reads the full-battery report: 425 pass, one fails,
    /// and the one is the witness. Any other outcome means either the masking story is wrong or the battery grew a
    /// test that sees the edit, and in both cases the sentence in the docs has to change.
    #[test]
    fn batch_too_big_spill_masking_is_measured_at_full_battery_sam() {
        let dir = fibmalloc_sam_tools::evidence::evidence_dir();
        let newest = std::fs::read_dir(&dir)
            .expect("evidence dir")
            .flatten()
            .map(|e| e.file_name().to_string_lossy().to_string())
            // The shared labelled-shape rule, so this gate accepts exactly the names `labelled_path` writes
            // and a malformed one like `batch-core-FULLBATTERY-1234.txt` cannot stand in for a battery run.
            .filter(|n| {
                fibmalloc_sam_tools::evidence::matches_labelled_name(n, "batch-core", "FULLBATTERY")
            })
            .max()
            .expect("a committed full-battery report for the too-big-spill claim");
        let text = std::fs::read_to_string(dir.join(&newest)).expect("readable report");

        // The same identity check the row gate applies to every sweep report, with the filters the control
        // actually used: none. Without this the masking claim's record is a file nothing hashes, so its witness
        // could be edited or removed and the claim would still read as measured. Row 13's committed
        // `FULLBATTERY` report predates this and carries no identity, so it is rejected on its face and
        // `batch_core_masking_control_sam` has to be re-run to replace it.
        fibmalloc_sam_tools::evidence::require_report_identity_with(
            &batch::BATCH_CORE,
            &runner_for("batch-core"),
            &[],
            &text,
            &dir.join(&newest),
            &repo_root(),
        );

        // Everything below reads fields the shared writer emits, rather than greping cargo output that someone
        // transcribed by hand. The old checks (`425 passed; 1 failed`, a `restored_by: git checkout ...` line,
        // and `test ... FAILED` rows) were pinned to a pasted terminal transcript: they were already wrong for
        // any report a sweep produces, and a transcribed count goes stale the day the battery grows a test.

        // It must be the full library battery, not a filtered run. `filters: 0` and no `--` separator are what
        // the writer records for a run that passed no libtest filters.
        assert!(
            text.contains("runner: cargo test -p fibmalloc-core --lib\n"),
            "{newest}: not recorded as an unfiltered --lib run, so it does not measure the whole battery: {:?}",
            text.lines().find(|l| l.starts_with("runner:"))
        );
        assert!(
            text.contains("\nfilters: 0\n"),
            "{newest}: a filtered run cannot support a whole-battery claim: {:?}",
            text.lines().find(|l| l.starts_with("filters:"))
        );
        assert!(
            text.contains("restored=yes"),
            "{newest}: a mutating run must record that it put the source back: {:?}",
            text.lines().find(|l| l.starts_with("killed="))
        );
        assert_eq!(
            text.lines().filter(|l| l.starts_with("verdict\t")).count(),
            1,
            "{newest}: the control measures one edit, so it must carry one verdict row"
        );

        // The claim is that the witness is the ONLY test that sees the edit. The engine records the failing
        // test names in the row's detail, which is a measurement, not a transcript.
        let row = text
            .lines()
            .find(|l| l.starts_with("KILLED-") || l.starts_with("SURVIVED"))
            .unwrap_or_else(|| panic!("{newest}: no verdict line for the edit"));
        assert!(
            row.starts_with("KILLED-RUNTIME"),
            "{newest}: the whole battery must fail this edit through the witness; a survivor means the witness \
             does not do its job, and the sentence in the READMEs would be wrong: {row}"
        );
        let n_failed: usize = row
            .split(" test(s) failed")
            .next()
            .and_then(|head| head.rsplit(' ').next())
            .and_then(|n| n.parse().ok())
            .unwrap_or(0);
        assert_eq!(
            n_failed, 1,
            "{newest}: exactly one test may see the edit; a second means the blind spot has partly closed and \
             the READMEs must change: {row}"
        );
        assert!(
            row.contains("push_spills_a_too_big_hot_block_before_serving_a_cached_slot"),
            "{newest}: the one failing test must be the witness the claim names: {row}"
        );
    }

    /// The profile a recorded runner line implies, for the cross-check above.
    fn ev_runner_profile(runner: &str) -> String {
        if runner.contains("--release") {
            "release".to_string()
        } else {
            "test(dev)".to_string()
        }
    }

    // -------------------------------------------------------------------------
    // Live sweeps: opt-in, sequential, exclusive lease, one rebuild per mutant.
    // -------------------------------------------------------------------------

    /// Shared sweep body: lease, one round, byte-exact restore asserted whatever it measured. Sequential by
    /// construction (one round per test, one mutant at a time inside the engine) and guarded by the same lock file
    /// the other hand-authored rows use, so two whole-tree sweeps cannot interleave and a parallel worker cannot
    /// corrupt another row's verdicts.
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
                    !before.windows(9).any(|w| w == b"mutated:"),
                    "{} already carries a mutation marker; another sweep owns this tree",
                    f.path
                );
                (path, before)
            })
            .collect();

        // The same lease file every other whole-tree sweep uses, so they serialise against each
        // other, held by a guard rather than written-and-dropped. The old shape left the file on
        // disk whenever a sweep failed an assertion mid-run, which is routine here because a
        // runtime abort is a legitimate kill; every later sweep then refused with "another
        // mutation sweep holds the lease" until the file was deleted by hand. Bound to a name,
        // not `_`: `let _ = guard;` drops on the next statement and releases early.
        let _lease = mutate::SweepLease::acquire(&root.join("target/mutate-sweep-sam.lock"), label)
            .expect(
                "another mutation sweep holds the lease; these sweeps must not run in parallel",
            );
        let opts = options_from_env();
        let keys: Vec<&str> = opts.targets.iter().map(|s| s.as_str()).collect();
        let view: RoundView<'_> = r.select_targets(&keys);
        let mut runner = runner.clone();
        let report: Report = sweep(&view, &root, &opts, &mut runner);
        eprint!("{}", report.text());
        let evidence = evidence_text(r, &runner, &report);
        // Written before the checks, so a sweep that measured something awkward still leaves its report behind:
        // discarding the evidence of a failure is how a row ends up argued instead of measured.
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
        assert_eq!(
            report.gaps,
            Vec::<String>::new(),
            "{label}: survivors with no `[equiv]` label are gaps in this battery"
        );
        assert!(
            report.unexpected_kills.is_empty(),
            "{label}: a labelled equivalence was killed, so the label claims indistinguishability this battery \
             disproves: {:?}",
            report.unexpected_kills
        );
        assert!(report.restored, "{label}: source not restored");
        assert!(
            report.kill_paths.iter().all(|(s, _)| !matches!(
                s,
                Status::KilledCompile | Status::KilledConst | Status::KilledNotConst
            )),
            "{label}: row 13 claims only runtime kills, got {:?}",
            report.kill_paths
        );
        assert!(
            report.passes(),
            "{label}: the round did not close: {}",
            report.text()
        );
    }

    fn write_evidence(rnd: &str, text: &str) {
        // Delegates to the shared helper so the open is `create_new`: two runs inside the same wall-clock second
        // get distinct files instead of the second one truncating the first. This tier already stamped its names,
        // but a plain fs::write kept the collision possible, which is the failure the rule exists to remove.
        let p = fibmalloc_sam_tools::evidence::write_unique(rnd, text);
        assert_eq!(
            p.parent().map(|d| d.to_path_buf()),
            Some(fibmalloc_sam_tools::evidence::evidence_dir()),
            "row 13's reports must stay beside the battery, not under repo_root()"
        );
    }

    /// The runner that judges each round, keyed by the round's name.
    ///
    /// Shared by the sweeps and by the closure gate. Row 13 built a runner inside each test and recorded no
    /// identity in its reports, so a gate reading one could not tell which tree it measured, and a verdict
    /// was attributed to a battery nothing content-addressed. A fresh runner per arm, because `with_target`
    /// pushes onto `extra` and two arms sharing one value would inherit each other's harness.
    pub(crate) fn runner_for(name: &str) -> Runner {
        let core = || Runner {
            pkg: "fibmalloc-core".to_string(),
            lib: false,
            ..Default::default()
        };
        match name {
            "batch-core" => mutate::Runner {
                lib: true,
                ..core()
            },
            "batch-scenario" => core().with_target("uc14_batch_scenario_sam"),
            "batch-matrix" => core().with_target("uc14_batch_matrix_sam"),
            "batch-facade" => Runner {
                pkg: "fibmalloc".to_string(),
                lib: false,
                ..Default::default()
            }
            .with_target("batch_family_sam"),
            _ => Runner::default(),
        }
    }

    /// The verbatim report plus the header a later verdict needs: the round, the exact command (so a reader can
    /// re-run it), the profile, and one machine-readable verdict line per edit.
    fn evidence_text(r: &mutate::Round, runner: &Runner, report: &Report) -> String {
        let filters: Vec<String> = r.filters.iter().map(|s| (*s).to_string()).collect();
        let mut s = format!(
            "round: {}\nrunner: {} {}\nprofile: {}\nfilters: {}\ntotal: {}\nmasked: {}\n",
            r.name,
            // The program that actually ran, not the literal `cargo`. Row 13 hardcoded it, so a sweep
            // driven through a different program would still claim to have been cargo.
            runner.program,
            runner.args(&filters).join(" "),
            runner.profile(),
            r.filters.len(),
            report.total,
            report.masked
        );
        // Which bytes the sweep judged, and which batteries judged them.
        s.push_str(&fibmalloc_sam_tools::evidence::round_identity(
            &repo_root(),
            r,
            runner,
            &[],
        ));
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

    /// The core sweep: the fourteen `push` edits, judged by the arena unit tests. `--lib` is the battery, and no
    /// target is named, so cargo runs the inline module the witnesses live in. This is the round expected to
    /// *survive* the whole-tier bound and the class index: the unit battery asks for neither size, which is the
    /// row's evidence for why the scenario and matrix batteries exist.
    #[test]
    fn batch_core_full_sweep_sam() {
        sweep_round(&batch::BATCH_CORE, &runner_for("batch-core"), "batch-core");
    }

    /// The level-0 sweep: the same fourteen edits, judged by the UC-14 scenario. The target is named because
    /// `lib = false` alone would run every integration target in the package, cargo would stop at the first
    /// failure, and the classifier would sum whatever summaries it saw, crediting the scenario with kills another
    /// binary produced.
    #[test]
    fn batch_scenario_full_sweep_sam() {
        sweep_round(
            &batch::BATCH_SCENARIO,
            &runner_for("batch-scenario"),
            "batch-scenario",
        );
    }

    /// The level-1 sweep: the same fourteen edits, judged by the UC-14 matrix's nine cells. Every cell is
    /// deterministic (no RSS witness in this row), so the whole nine-cell battery is the filter set.
    #[test]
    fn batch_matrix_full_sweep_sam() {
        sweep_round(
            &batch::BATCH_MATRIX,
            &runner_for("batch-matrix"),
            "batch-matrix",
        );
    }

    /// The facade sweep: the ten entry-point edits, judged by the committed batch-family API battery. `--lib` on
    /// the facade package would run the inline module, which calls none of these names, so the target is named and
    /// the inline module is excluded from the row's credit.
    #[test]
    fn batch_facade_full_sweep_sam() {
        sweep_round(
            &batch::BATCH_FACADE,
            &runner_for("batch-facade"),
            "batch-facade",
        );
    }

    /// The full-battery control behind row 13's masking claim, produced rather than transcribed.
    ///
    /// The claim in both READMEs is narrower than "the battery misses it": deleting push's own `spill_hot()` left
    /// the other 425 arena tests passing and failed only the witness written for it, which is what makes it a
    /// blind spot rather than an equivalence. That is a statement about the whole battery, not about the round's
    /// nine filters, so it needs a run with no filters at all: one mutant, every unit test, exactly one failing
    /// test, and its name must be the witness.
    ///
    /// Until now the only record of it, `batch-core-FULLBATTERY-*.txt`, was hand-written in a docs commit. No
    /// test produced it, it carried no `tree:`/`source:` identity, and the gate that reads it greped its own text
    /// for `425 passed; 1 failed` plus a `git status --short: CLEAN` line. Those numbers turned out to be right -
    /// the control measures 426 tests passing unmutated and one failing under the edit, i.e. 425 - which is
    /// exactly the problem: a pasted count cannot be checked, so it certifies nothing about the tree it claims to
    /// describe and goes stale silently the day the battery changes size. This writes the header every other
    /// report carries, so the claim is tied to the bytes it judged. Opt-in like the sweeps: one rebuild for the
    /// mutant plus a baseline pass.
    #[test]
    fn batch_core_masking_control_sam() {
        if !full_sweeps_enabled() {
            eprintln!(
                "skipped: set FIBMALLOC_MUTATE_FULL=1 to run the full-battery masking control (one mutant, whole \
                 --lib battery, one rebuild)."
            );
            return;
        }
        if !round_selected("batch-core") {
            eprintln!("skipped: FIBMALLOC_MUTATE_ROUND does not select batch-core");
            return;
        }
        let root = repo_root();
        // The one edit the claim is about, looked up by name so a renamed or deleted mutant fails here rather
        // than silently measuring something else.
        let name = "spill on the too-big request dropped";
        // The witness the claim says is the only test that sees the edit. Named here so the control measures the
        // sentence in the READMEs rather than whatever happens to fail.
        let witness = "push_spills_a_too_big_hot_block_before_serving_a_cached_slot";
        let picked: Vec<&Mutant> = batch::BATCH_CORE
            .mutants
            .iter()
            .filter(|m| m.name == name)
            .collect();
        assert_eq!(
            picked.len(),
            1,
            "the masking claim names exactly one edit, found {}",
            picked.len()
        );
        let _lease = mutate::SweepLease::acquire(
            &root.join("target/mutate-sweep-sam.lock"),
            "batch-core-FULL",
        )
        .expect("another mutation sweep holds the lease; these sweeps must not run in parallel");

        let mut opts = options_from_env();
        // Whole battery: no libtest filters. `sweep` passes `round.filters` to the runner, so the view has to
        // carry a round with none. The selection is one edit, narrowed on the view rather than through
        // `SweepOptions::names`, because `report.total` counts the view's mutants - filtering after the fact
        // would leave the report claiming fourteen edits were measured.
        opts.targets.clear();
        opts.names.clear();
        opts.limit = 0;
        let mut round = batch::BATCH_CORE.clone();
        round.filters = &[];
        let keys: Vec<&str> = Vec::new();
        let mut view: RoundView<'_> = round.select_targets(&keys);
        view.mutants.retain(|m| m.name == name);
        assert_eq!(
            view.mutants.len(),
            1,
            "the view must carry exactly the edit the claim is about"
        );

        let mut runner = runner_for("batch-core");
        let report: Report = sweep(&view, &root, &opts, &mut runner);
        eprint!("{}", report.text());

        // The claim has to be about this run, not about a run that measured something else.
        assert_eq!(report.total, 1, "one edit selected");
        assert!(report.restored, "the tree must be handed back");
        assert_eq!(report.invalid, 0, "the edit applied cleanly");
        let row = report.rows.first().expect("one row for one mutant");
        // With the witness in the battery the edit is a kill. What the control measures is that it is a kill by
        // that one test and no other: any second failing test would mean the blind spot has partly closed, and a
        // survival would mean the witness does not do its job.
        assert_eq!(
            row.status,
            Status::KilledRuntime,
            "the whole battery must fail this edit, and only through the witness: {}",
            row.detail
        );
        let n_failed: usize = row
            .detail
            .split_whitespace()
            .next()
            .and_then(|s| s.parse().ok())
            .unwrap_or(0);
        assert_eq!(
            n_failed, 1,
            "exactly one test may see the edit, the witness; got: {}",
            row.detail
        );
        assert!(
            row.detail.contains(witness),
            "the failing test must be the witness the claim names: {}",
            row.detail
        );

        let mut text = evidence_text(&round, &runner, &report);
        // The claim this record exists to support, spelled out next to the bytes that measured it.
        text.push_str(&format!(
            concat!(
                "purpose: full-battery control for the claim that deleting push's own [arena-push-8] ",
                "spill_hot() passes every other arena unit test, i.e. the edit is a blind spot closed only by ",
                "the witness written for it, not an equivalence.\n",
                "edit: {} {}\n",
                "witness: {}\n"
            ),
            round.files.first().map(|f| f.path).unwrap_or("?"),
            name,
            witness
        ));
        let dir = fibmalloc_sam_tools::evidence::evidence_dir();
        fibmalloc_sam_tools::evidence::write_labelled(&dir, "batch-core", "FULLBATTERY", &text);
    }
}
