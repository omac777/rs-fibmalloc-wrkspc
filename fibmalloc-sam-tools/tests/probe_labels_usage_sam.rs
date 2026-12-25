//! Row 7 label measurement: for every mutant in the USAGE rounds, write the edit into the file it claims to edit
//! and ask whether that crate type-checks. A `[compile]` label is a claim about the port's type rules - "this
//! replacement cannot build where it lands" - and if it is wrong the edit actually runs, so the `[compile]` bucket
//! books a guaranteed kill for a mutant the battery never refused to build. The claim has a converse: an edit with
//! no label is expected to build, because an unlabelled edit that fails to compile is classified `Invalid` by the
//! engine (a broken anchor, not a kill). Both directions are measured here, not reasoned about. Writes into
//! `rs-fibmalloc` and restores from the pre-probe bytes byte-for-byte; no sweep lease is taken because no test
//! binary runs and nothing is built twice.

use fibmalloc_sam_tools::mutate::{Classify, Mutant, Target, apply_mutant, repo_root};
use fibmalloc_sam_tools::mutate_rounds_usage as usage;
use std::io::Write;

/// The crate each `FileSpec` key builds. An edit to the core can only fail to build in the core; probing it
/// through the facade would report the facade's own success and hide the result.
fn pkg_for(key: &str) -> &'static str {
    match key {
        "core" => "fibmalloc-core",
        "facade" => "fibmalloc",
        "abi" => "fibmalloc-abi",
        other => panic!("no package mapped for file key {other:?}"),
    }
}

/// Build the crate with one edit applied and report whether it type-checked plus the first errors. Restores the
/// file before returning whatever `cargo` did.
fn compiles_with_edit(
    root: &std::path::Path,
    file_key: &str,
    path: &std::path::Path,
    text: &str,
) -> (bool, String) {
    let before = std::fs::read(path).expect("round file readable");
    std::fs::write(path, text.as_bytes()).expect("write mutant");
    let o = std::process::Command::new("cargo")
        .args(["check", "-p", pkg_for(file_key), "--quiet"])
        .current_dir(root)
        .output()
        .expect("spawn cargo check");
    std::fs::write(path, &before).expect("restore");
    assert_eq!(
        std::fs::read(path).expect("re-read"),
        before,
        "the probe must leave {} byte-identical",
        path.display()
    );
    let mut s = String::from_utf8_lossy(&o.stderr).to_string();
    s.push_str(&String::from_utf8_lossy(&o.stdout));
    let err: String = s
        .lines()
        .filter(|l| l.starts_with("error"))
        .take(2)
        .collect::<Vec<_>>()
        .join(" | ");
    (o.status.success(), err)
}

#[test]
#[ignore = "writes the working tree and re-runs `cargo check` per edit; run with --ignored when labels change"]
fn usage_compile_labels_measured_sam() {
    let root = repo_root();
    let mut stdout = std::io::stdout();
    // The core table rides three rounds and the facade table two; the type rule is the same edit either way, so
    // each distinct table is probed once (identity by the slice's data pointer, which survives a rename).
    let mut seen: Vec<*const Mutant> = Vec::new();
    let mut mismatches = 0usize;
    let mut labelled_failures = 0usize;
    let mut unlabelled_failures = 0usize;
    for r in usage::all() {
        let head = r.mutants.as_ptr();
        if seen.contains(&head) {
            continue;
        }
        seen.push(head);
        // The probe needs a real build, so a round that does not run tests cannot be probed. Every row-7 round
        // carries a test battery, but the buckets differ by `classify`, and `WithCompile` is the one whose sweep
        // would book a compile kill, so only those edits make a label claim worth measuring.
        assert_eq!(
            r.classify,
            Classify::WithCompile,
            "round {} does not use the compile bucket, so a `[compile]` label there is inert",
            r.name
        );
        let view = r.select_targets(&[]);
        for m in r.mutants.iter() {
            let t: &Target = view.target(m.target).expect("scope exists");
            let file = &r.files[t.file];
            let path = root.join(file.path);
            let text = std::fs::read_to_string(&path).expect("utf-8 source");
            let applied = apply_mutant(&view, &text, m)
                .unwrap_or_else(|e| panic!("{:?} must apply: {e}", m.name));
            let (ok, err) = compiles_with_edit(&root, file.key, &path, &applied.text);
            // A `[compile]` label claims the edit does NOT build; no label claims it does. Either way a
            // disagreement is a label that lies about what the sweep will record.
            let agrees = ok != m.labels.compile;
            if !agrees {
                mismatches += 1;
                if m.labels.compile {
                    labelled_failures += 1;
                } else {
                    unlabelled_failures += 1;
                }
            }
            writeln!(
                stdout,
                "  {} [{}] {} compiles={ok}{}: {name}",
                if agrees { "ok       " } else { "MISMATCH " },
                t.key,
                if m.labels.compile {
                    "[compile]"
                } else {
                    "[runtime] "
                },
                if err.is_empty() {
                    String::new()
                } else {
                    format!(" :: {err}")
                },
                name = m.name,
            )
            .unwrap();
        }
        stdout.flush().unwrap();
    }
    writeln!(
        stdout,
        "total mismatches: {mismatches} ({labelled_failures} labelled `[compile]` that build, \
         {unlabelled_failures} unlabelled that do not)"
    )
    .unwrap();
    drop(stdout);
    // The probe's own verdict, so a future label drift fails a test rather than printing into a log nobody reads.
    assert_eq!(
        mismatches, 0,
        "some labels disagree with what the compiler does; see the MISMATCH rows above"
    );
}

/// The measured label inventory, printed rather than asserted: which edits build and which do not. Run after the
/// sweep so the compile bucket's contents come from the compiler and not from the round's prose.
#[test]
#[ignore = "one `cargo check` per edit"]
fn usage_build_facts_printed_sam() {
    let root = repo_root();
    let mut stdout = std::io::stdout();
    let mut seen: Vec<*const Mutant> = Vec::new();
    for r in usage::all() {
        let head = r.mutants.as_ptr();
        if seen.contains(&head) {
            continue;
        }
        seen.push(head);
        let view = r.select_targets(&[]);
        for m in r.mutants.iter() {
            let t: &Target = view.target(m.target).expect("scope exists");
            let file = &r.files[t.file];
            let path = root.join(file.path);
            let text = std::fs::read_to_string(&path).expect("utf-8 source");
            let applied = apply_mutant(&view, &text, m).expect("edit applies");
            let (ok, err) = compiles_with_edit(&root, file.key, &path, &applied.text);
            writeln!(
                stdout,
                "  {tbl} :: {name} :: builds={ok}{err}",
                tbl = file.key,
                name = m.name,
                err = if err.is_empty() {
                    String::new()
                } else {
                    format!(" :: {err}")
                },
            )
            .unwrap();
        }
        stdout.flush().unwrap();
    }
}
