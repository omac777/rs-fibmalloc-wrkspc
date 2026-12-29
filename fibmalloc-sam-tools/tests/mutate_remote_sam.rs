//! Mutation battery: the row 10 wiring rounds over the cross-thread free path.
//!
//! `mpsc-cross-thread` judges the queue in `mpsc.rs`. This harness judges the code that turns that
//! queue into the capability: `RemoteFree`, the owner drain, `Arena::teardown`'s drain call, and
//! `Heap::reclaim_remote`. Two rounds: `remote-core` (eleven core edits against the UC-12 scenario and
//! matrix targets) and `remote-facade` (one facade route edit against the UC-12 entry battery).
//!
//! Static tier: every anchor applies against the current source and no edit carries an equivalence
//! or compile label. Live tier (`FIBMALLOC_MUTATE_FULL=1`, `#[ignore]d`, whole-tree lease): sweep a
//! round, write its report through `write_unique` before asserting, restore the file byte-exact,
//! and fail on any unlabelled survivor. The union gate reads both committed reports through
//! `evidence::gate`, which re-derives the command, hashes the edited file and its battery, and
//! rejects a stale tree claim.

use fibmalloc_sam_tools::evidence;
use fibmalloc_sam_tools::mutate::{
    self, Report, Runner, SweepLease, dry_run, full_sweeps_enabled, options_from_env, repo_root,
    round_selected, sweep,
};
use fibmalloc_sam_tools::mutate_rounds_remote as remote;

fn runner_for(name: &str) -> Runner {
    match name {
        "remote-core" => Runner {
            pkg: "fibmalloc-core".to_string(),
            lib: false,
            ..Default::default()
        }
        .with_target("uc12_remote_free_scenario_sam")
        .with_target("uc12_remote_free_matrix_sam"),
        "remote-facade" => Runner {
            pkg: "fibmalloc".to_string(),
            lib: false,
            ..Default::default()
        }
        .with_target("uc12_remote_free_sam"),
        other => panic!("no runner declared for round {other:?}"),
    }
}

/// A throwaway copy of the single file a round edits, used by the dry run so no live reader sees
/// a transient mutation.
fn hermetic_copy(r: &mutate::Round) -> std::path::PathBuf {
    let real = repo_root();
    let dir = std::env::temp_dir().join(format!(
        "fib-remote-canned-{}-{}",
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

#[test]
fn remote_rounds_resolve_against_the_current_source_sam() {
    let root = repo_root();
    let before: Vec<Vec<u8>> = remote::all()
        .iter()
        .flat_map(|r| r.files.iter().map(|f| root.join(f.path)))
        .map(|p| std::fs::read(&p).expect("round file readable"))
        .collect();

    let mut total = 0usize;
    for r in remote::all() {
        assert_eq!(r.files.len(), 1, "one file per round");
        assert!(!r.targets.is_empty(), "{} has no scopes", r.name);
        total += r.mutants.len();
        for m in r.mutants {
            assert!(
                !m.labels.equiv && !m.labels.compile && !m.labels.hangs,
                "{}: {:?} carries a label, but every wiring edit is a runtime kill",
                r.name,
                m.name
            );
        }
        let view = r.select_targets(&[]);
        let tmp = hermetic_copy(r);
        let rep =
            dry_run(&view, &tmp).unwrap_or_else(|e| panic!("round {} dry run failed: {e}", r.name));
        std::fs::remove_dir_all(&tmp).expect("temp removed");
        assert_eq!(rep.total, r.mutants.len(), "{}: mutant count", r.name);
        assert_eq!(
            rep.invalid,
            0,
            "{}: anchors that do not apply:\n{}",
            r.name,
            rep.rows
                .iter()
                .filter(|row| row.status == mutate::Status::Invalid)
                .map(|row| format!("  {:?}: {}", row.name, row.detail))
                .collect::<Vec<_>>()
                .join("\n")
        );
        assert_eq!(rep.survived, r.mutants.len(), "{}: dry run", r.name);
        assert!(rep.restored, "{}: dry run must write nothing", r.name);
    }
    assert_eq!(total, remote::TOTAL, "TOTAL tracks the two tables");
    assert_eq!(remote::TOTAL, 12, "eleven core edits and one facade edit");

    let after: Vec<Vec<u8>> = remote::all()
        .iter()
        .flat_map(|r| r.files.iter().map(|f| root.join(f.path)))
        .map(|p| std::fs::read(&p).expect("round file readable"))
        .collect();
    assert_eq!(
        before, after,
        "the static tier leaves the tree byte-identical"
    );
}

#[test]
fn remote_rounds_are_not_counted_in_the_generated_catalogue_sam() {
    let names: Vec<&str> = fibmalloc_sam_tools::mutate_rounds::all()
        .iter()
        .map(|r| r.name)
        .collect();
    for n in ["remote-core", "remote-facade"] {
        assert!(
            !names.contains(&n),
            "{n} leaked into the generated catalogue"
        );
    }
}

/// The union gate: both committed reports must close their round (no survivor, no gap, identity
/// current). Runs un-gated like row 9's gate: the reports are committed under `evidence-sam/`.
#[test]
fn remote_union_closes_row_10_wiring_sam() {
    let root = repo_root();
    let mut seen = 0usize;
    for r in remote::all() {
        let ev = evidence::gate(r, &runner_for(r.name), &[], &root, &[]);
        assert_eq!(
            ev.killed,
            r.mutants.len(),
            "{}: {} of {} edits were not killed at runtime:\n{}",
            r.name,
            ev.killed,
            r.mutants.len(),
            ev.verdicts
                .iter()
                .filter(|(_, s, _)| s != "KILLED-RUNTIME" && !s.starts_with("KILLED"))
                .map(|(n, s, t)| format!("  {n} [{t}]: {s}"))
                .collect::<Vec<_>>()
                .join("\n")
        );
        assert_eq!(
            ev.survived, 0,
            "{}: a wiring edit survived; register a witness or fix the table rather than excusing it",
            r.name
        );
        assert!(
            ev.gaps.is_empty(),
            "{}: unsolved gaps {:?}",
            r.name,
            ev.gaps
        );
        seen += r.mutants.len();
    }
    assert_eq!(seen, remote::TOTAL, "both rounds were read back");
}

fn evidence_text(r: &'static mutate::Round, runner: &mut Runner, report: &Report) -> String {
    let args = runner.args(
        &r.filters
            .iter()
            .map(|s| (*s).to_string())
            .collect::<Vec<_>>(),
    );
    let mut s = format!(
        "round: {}\nprofile: {}\nrunner: {} {}\ntotal: {}\nmasked: {}\n",
        r.name,
        runner.profile(),
        runner.program,
        args.join(" "),
        report.total,
        report.masked
    );
    s.push_str(&evidence::round_identity(&repo_root(), r, runner, &[]));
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

fn sweep_round(r: &'static mutate::Round) {
    if !full_sweeps_enabled() {
        eprintln!(
            "skipped: set FIBMALLOC_MUTATE_FULL=1 to sweep the {} round ({} mutants).",
            r.name,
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
    let root = repo_root();
    let originals: Vec<(std::path::PathBuf, Vec<u8>)> = r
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
    let _lease = SweepLease::acquire(&root.join("target/mutate-sweep-sam.lock"), r.name)
        .expect("another mutation sweep holds the lease");
    let mut run = runner_for(r.name);
    let opts = options_from_env();
    let view = r.select_targets(&opts.targets.iter().map(|s| s.as_str()).collect::<Vec<_>>());
    let report: Report = sweep(&view, &root, &opts, &mut run);
    eprint!("{}", report.text());
    let text = evidence_text(r, &mut run, &report);
    let path = evidence::write_unique(r.name, &text);
    eprintln!("evidence: {}", path.display());
    for (path, before) in &originals {
        let after = std::fs::read(path).expect("round file readable");
        assert_eq!(
            &after,
            before,
            "the sweep must restore {} byte-for-byte",
            path.display()
        );
    }
    assert_eq!(report.total, r.mutants.len(), "the report saw every mutant");
    assert_eq!(
        report.masked, 0,
        "{}: masked rows were not measured",
        r.name
    );
    assert_eq!(
        report.invalid,
        0,
        "{}: invalid rows: {}",
        r.name,
        report.text()
    );
    assert!(report.restored, "{}: source not restored", r.name);
    assert_eq!(
        report.survived,
        0,
        "{}: {} edit(s) survived:\n{}",
        r.name,
        report.survived,
        report.text()
    );
    assert!(
        report.gaps.is_empty(),
        "{}: gaps remain: {:?}",
        r.name,
        report.gaps
    );
}

#[test]
#[ignore = "runs the remote-core sweep: FIBMALLOC_MUTATE_FULL=1 and the tree lease"]
fn remote_core_full_sweep_sam() {
    sweep_round(&remote::REMOTE_CORE);
}

#[test]
#[ignore = "runs the remote-facade sweep: FIBMALLOC_MUTATE_FULL=1 and the tree lease"]
fn remote_facade_full_sweep_sam() {
    sweep_round(&remote::REMOTE_FACADE);
}
