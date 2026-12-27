//! Probe 2: are digests content-addressed across two real binaries?

use fibmalloc_sam_tools::witness::{Scope, Witness};
use std::path::PathBuf;

#[test]
fn probe_two_binaries() {
    let root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../target/debug/build");
    let mut found = Vec::new();
    for pkg in ["fibmalloc-sam-tools"] {
        let dir = root.join(pkg);
        let Ok(rd) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in rd.flatten() {
            let out = e.path().join("out");
            let Ok(rd2) = std::fs::read_dir(&out) else {
                continue;
            };
            for f in rd2.flatten() {
                let p = f.path();
                let Some(n) = p.file_name().map(|s| s.to_string_lossy().into_owned()) else {
                    continue;
                };
                if n.ends_with(".d") || n.contains("lib") {
                    continue;
                }
                if n.starts_with("dashboard_sam-") || n.starts_with("citation_gate_sam-") {
                    found.push(p);
                }
            }
        }
    }
    println!("candidates={}", found.len());
    if found.len() < 2 {
        println!("SKIP: need two binaries");
        return;
    }
    let scope = Scope::new(&["fibmalloc_sam_tools::"]);
    let a = match Witness::fingerprint(&found[0], &scope) {
        Ok(w) => w,
        Err(e) => {
            println!("SKIP: {e}");
            return;
        }
    };
    let b = Witness::fingerprint(&found[1], &scope).unwrap();
    println!("{} scoped={}", found[0].display(), a.scoped());
    println!("{} scoped={}", found[1].display(), b.scoped());
    let shared: Vec<String> = a
        .names
        .keys()
        .filter(|k| b.names.contains_key(k.as_str()))
        .cloned()
        .collect();
    println!("shared_names={}", shared.len());
    let same = shared.iter().filter(|k| a.names[*k] == b.names[*k]).count();
    let diff = shared.iter().filter(|k| a.names[*k] != b.names[*k]).count();
    println!("same_digest={same} diff_digest={diff}");
    for k in shared.iter().take(3) {
        println!("  {k} -> {:?}", a.names[k.as_str()]);
    }
    let d = a.delta(&b);
    println!("delta={} identical={}", d.summary(), d.is_identical());
    // do the two files differ as a whole? (they should: different test mains)
    let ba = std::fs::read(&found[0]).unwrap();
    let bb = std::fs::read(&found[1]).unwrap();
    println!("whole_files_identical={}", ba == bb);
    println!(
        "agg_a={} agg_b={}",
        &a.aggregate()[..12],
        &b.aggregate()[..12]
    );
}
