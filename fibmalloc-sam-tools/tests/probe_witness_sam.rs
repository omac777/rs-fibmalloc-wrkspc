//! Probe, not committed evidence: what does the witness actually see in a real artifact?

use fibmalloc_sam_tools::witness::{Scope, Witness};

#[test]
fn probe_self_elf() {
    let exe = std::env::current_exe().unwrap();
    let scope = Scope::new(&["fibmalloc_sam_tools::"]);
    let w = Witness::fingerprint(&exe, &scope).unwrap_or_else(|e| {
        panic!("the alternate-demangle key form should make this needle hit: {e}")
    });
    println!(
        "func_symbols={} scoped={} unmeasurable={}",
        w.func_symbols,
        w.scoped(),
        w.unmeasurable.len()
    );
    let hashed = w.names.keys().filter(|k| k.contains('[')).count();
    println!("keys_containing_bracket_hash={hashed}");
    for k in w.names.keys().take(4) {
        println!("  key: {k}");
    }
    let w2 = Witness::fingerprint(&exe, &scope).unwrap();
    println!("stable_aggregate={}", w2.aggregate() == w.aggregate());
    println!("self_delta_identical={}", w.delta(&w2).is_identical());
    println!("self_token={}", w.code_token(Some(&w2)));
    println!("base_token={}", w.code_token(None));
    println!("aggregate_len={}", w.aggregate().len());

    // A name that is NOT scoped must be absent: proves scoping is a filter, not a no-op.
    let leaked = w.names.keys().any(|k| !k.contains("fibmalloc_sam_tools::"));
    println!("out_of_scope_leak={leaked}");

    // Whole-namespace scope vs a narrow one, to show scoping changes the key set.
    let wide = Witness::fingerprint(&exe, &Scope::new(&["core::"])).unwrap();
    println!(
        "wide_core_scoped={} narrow_scoped={} overlap={}",
        wide.scoped(),
        w.scoped(),
        wide.names
            .keys()
            .filter(|k| w.names.contains_key(*k))
            .count()
    );
    let d = w.delta(&wide);
    println!("cross_scope_delta={}", d.summary());
    println!("cross_scope_identical={}", d.is_identical());
    println!("cross_reading={}", d.reading());
}
