//! Probe 3: precision of the witness under a controlled single-function edit.
//!
//! Set `FIBMUT_BASE` and `FIBMUT_MUT` to two artifacts and `FIBMUT_SCOPE` to a comma-separated needle list. The
//! test is skipped when unset, so it never fakes an environment-dependent result in a normal run.

use std::path::PathBuf;

use fibmalloc_sam_tools::witness::{Scope, Witness};

#[test]
fn probe_precision() {
    let (Ok(base), Ok(mut_)) = (std::env::var("FIBMUT_BASE"), std::env::var("FIBMUT_MUT")) else {
        eprintln!("SKIP: FIBMUT_BASE / FIBMUT_MUT not set");
        return;
    };
    let scope = Scope::new(
        &std::env::var("FIBMUT_SCOPE")
            .unwrap_or_default()
            .split(',')
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>(),
    );
    let b = Witness::fingerprint(&PathBuf::from(base), &scope).unwrap();
    let m = Witness::fingerprint(&PathBuf::from(mut_), &scope).unwrap();
    let d = m.delta(&b);
    println!("base_scoped={} mut_scoped={}", b.scoped(), m.scoped());
    println!(
        "identical={} summary={} whole_file_same={}",
        d.is_identical(),
        d.summary(),
        std::fs::read(PathBuf::from(std::env::var("FIBMUT_BASE").unwrap())).unwrap()
            == std::fs::read(PathBuf::from(std::env::var("FIBMUT_MUT").unwrap())).unwrap()
    );
    println!("--- differing names ({}) ---", d.differing.len());
    for n in d.differing.iter().take(14) {
        println!("  DIFF {n}");
    }
    println!("--- added ({}) ---", d.added.len());
    for n in d.added.iter().take(6) {
        println!("  ADD {n}");
    }
    println!("--- removed ({}) ---", d.removed.len());
    for n in d.removed.iter().take(6) {
        println!("  DEL {n}");
    }
    println!(
        "unchanged_count={}",
        b.scoped() - d.differing.len() - d.removed.len()
    );
    println!(
        "agg_base={} agg_mut={}",
        &b.aggregate()[..12],
        &m.aggregate()[..12]
    );
}
