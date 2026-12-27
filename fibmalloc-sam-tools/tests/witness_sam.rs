//! Tests for the code witness: key stability, scope refusal, delta semantics, artifact discovery.
//!
//! These are deliberately self-contained. Nothing here reads a binary from `target/`, because a test that depends
//! on which artifacts happen to be cached on this board would pass or fail for reasons unrelated to the code under
//! test. The witness behaviour that needs a real ELF is covered by the `probe_witness*_sam` binaries, which read
//! their artifact from an environment variable and skip when it is absent; what is asserted here is the logic
//! around those digests, plus the key derivation, using symbol text copied out of a real binary from this tree.

use std::path::{Path, PathBuf};

use fibmalloc_sam_tools::witness::{
    CodeDelta, Scope, Witness, artifact_from_output, demangled_key,
};

/// A v0-mangled symbol taken from `nm` output on a test binary built in this workspace.
const REAL_SYMBOL: &str = "_RINvMNtCsh1GQPv3YPJV_4core6resultINtB3_6ResultINtNtCslU4LYDcenkm_5alloc3vec3VechENtNtNtB5_2io5error5ErrorE7map_errNtNtCs5asolvsErMY_19fibmalloc_sam_tools7witness12WitnessErrorNCNvMs1_B1Q_NtB1Q_7Witness11fingerprint0EB1S_";

// --- key derivation -------------------------------------------------------------

/// The `{:#}` choice is load-bearing and this is the test that would notice if it were reverted.
#[test]
fn witness_key_has_no_per_crate_hash() {
    let alt = demangled_key(REAL_SYMBOL);
    // The needle a caller would write must actually be present, which was not true of plain Display: the first
    // probe of the module asked for `fibmalloc_sam_tools::` over 4665 function symbols and got EmptyScope.
    assert!(
        alt.contains("fibmalloc_sam_tools::witness"),
        "alternate-form key lost the crate path: {alt}"
    );
    assert!(
        !alt.contains('['),
        "alternate-form key still carries a bracketed per-crate hash: {alt}"
    );

    // And the contrast: plain Display does emit those hashes, so the two forms are not interchangeable.
    let plain = rustc_demangle::demangle(REAL_SYMBOL).to_string();
    assert!(
        plain.contains('['),
        "expected plain Display to carry a per-crate hash, so this test would catch a revert; got {plain}"
    );
}

#[test]
fn witness_key_passes_through_a_c_symbol() {
    // The witness walks every STT_FUNC symbol in the file, including libc bits, so a non-Rust name must produce a
    // usable key rather than an error.
    assert_eq!(demangled_key("memcpy"), "memcpy");
}

// --- scope ---------------------------------------------------------------------

#[test]
fn scope_matches_any_needle() {
    let s = Scope::new(&["fibmalloc_core::mpsc", "MpscFreeQueue"]);
    assert!(s.matches("fibmalloc_core::mpsc::MpscFreeQueue::<4>::pop"));
    assert!(s.matches("x::MpscFreeQueue::y"));
    assert!(!s.matches("fibmalloc_core::arena::alloc"));
}

#[test]
fn scope_label_is_diagnosable() {
    assert_eq!(Scope::new(&[]).label(), "(empty)");
    assert_eq!(
        Scope::new(&["a", "b"]).label(),
        "a+b",
        "the label names every needle, so a report says what was measured"
    );
}

// --- delta semantics -----------------------------------------------------------

fn witness_with(entries: &[(&str, &str)]) -> Witness {
    let mut names = std::collections::BTreeMap::new();
    for (k, v) in entries {
        names.insert((*k).to_string(), vec![(*v).to_string()]);
    }
    Witness {
        artifact: PathBuf::from("/not/read/in/delta"),
        scope: "test".to_string(),
        names,
        unmeasurable: Vec::new(),
        func_symbols: entries.len(),
    }
}

/// The only direction the witness can close, so its truth table is pinned here.
#[test]
fn delta_identical_means_proves_inert() {
    let base = witness_with(&[("a::pop", "d1"), ("a::push", "d2")]);
    let same = witness_with(&[("a::pop", "d1"), ("a::push", "d2")]);
    let d = same.delta(&base);
    assert!(d.is_identical());
    assert!(
        d.proves_inert(),
        "a fully measured, matching scope is the inert case"
    );
    assert_eq!(
        d.reading(),
        "inert: scoped code byte-identical, nothing in scope for a test to observe"
    );
    assert_eq!(same.code_token(Some(&base)), "code=IDENTICAL");
    assert_eq!(base.code_token(None), "code=BASE");
}

#[test]
fn delta_counts_each_kind_of_change() {
    let base = witness_with(&[("a::pop", "d1"), ("a::gone", "d9")]);
    let mut_ = witness_with(&[("a::pop", "changed"), ("a::new", "d5")]);
    let d = mut_.delta(&base);
    assert_eq!(d.differing, vec!["a::pop"]);
    assert_eq!(d.added, vec!["a::new"]);
    assert_eq!(d.removed, vec!["a::gone"]);
    assert!(!d.is_identical());
    assert!(!d.proves_inert());
    // Deliberately not "oracle gap": a differing digest is not attributable to the edit on a debug build, because
    // address shifts rewrite call immediates in functions nobody touched (measured: 30 of 43 names flagged by a
    // one-function edit). The token says code differs; the reading says that does not close the row either way.
    assert!(d.reading().starts_with("inconclusive:"));
    // Two names in base, two in the mutant, one shared: the union is 3, of which 3 differ or appear/disappear.
    assert_eq!(mut_.code_token(Some(&base)), "code=CHANGED(3/3)");
}

/// A zero-size symbol cannot be digested, so an otherwise-matching scope has not measured everything it saw.
#[test]
fn unmeasurable_symbols_block_the_inert_claim() {
    let mut base = witness_with(&[("a::pop", "d1")]);
    base.unmeasurable = vec!["a::pop (size 0)".to_string()];
    let mut mut_ = witness_with(&[("a::pop", "d1")]);
    mut_.unmeasurable = base.unmeasurable.clone();
    let d = mut_.delta(&base);
    assert!(d.is_identical(), "the names that were read do agree");
    assert!(
        !d.proves_inert(),
        "but agreement over an unknown set of bytes is not machine equivalence"
    );
    assert_eq!(
        mut_.code_token(Some(&base)),
        "code=INCONCLUSIVE(unmeasured=2)",
        "and the report token must refuse the claim rather than round it down to IDENTICAL"
    );
}

#[test]
fn multiplicity_is_part_of_the_delta() {
    // One demangled name can own several bodies (hot/cold splitting, two instantiations of a generic in one
    // link). Dropping the multiplicity would let a change to the first copy vanish.
    let base = witness_with(&[("a::pop", "d1")]);
    let mut split = Witness {
        names: std::collections::BTreeMap::from([(
            "a::pop".to_string(),
            vec!["d1".to_string(), "d2".to_string()],
        )]),
        ..base.clone()
    };
    split.scope = base.scope.clone();
    let d = split.delta(&base);
    assert_eq!(
        d.differing,
        vec!["a::pop"],
        "one copy becoming two is a difference, not a new name"
    );
}

#[test]
fn summary_reports_the_counts_it_claims() {
    let d = CodeDelta::default();
    assert_eq!(d.summary(), "identical");
    let base = witness_with(&[("a", "1"), ("b", "2")]);
    let mut_ = witness_with(&[("a", "9")]);
    let d = mut_.delta(&base);
    let s = d.summary();
    assert!(s.contains("differing=1"), "{s}");
    assert!(s.contains("removed=1"), "{s}");
}

// --- behaviour on a real ELF ---------------------------------------------------

/// The module claims to read a linked test binary and key it by demangled name. Run that against the binary this
/// test is executing: it always exists, so unlike a path under `target/` it cannot go stale, and it proves the
/// digest side end to end rather than only the delta logic above.
#[test]
fn fingerprint_of_the_running_test_binary_is_reusable() {
    let exe = std::env::current_exe().unwrap();
    let scope = Scope::new(&["fibmalloc_sam_tools::witness"]);
    let w = Witness::fingerprint(&exe, &scope).expect("scoped functions in this very binary");
    assert!(w.scoped() > 0);
    assert_eq!(w.scope, scope.label());
    assert!(
        w.func_symbols > w.scoped(),
        "the file has unscooped functions too"
    );

    // Digesting the same file twice must agree: the aggregate is a property of the bytes, not of iteration order.
    let again = Witness::fingerprint(&exe, &scope).unwrap();
    assert_eq!(w.aggregate(), again.aggregate());
    assert!(
        w.delta(&again).proves_inert(),
        "the same artifact against itself is the trivially inert case"
    );
    assert_eq!(w.code_token(Some(&again)), "code=IDENTICAL");

    // Keys are the alternate demangled form, so a needle a human would type actually hits.
    assert!(
        w.names
            .keys()
            .any(|k| k.contains("fibmalloc_sam_tools::witness::")),
        "scoped keys: {:?}",
        w.names.keys().take(4).collect::<Vec<_>>()
    );
}

/// A needle that matches nothing must fail loudly: an empty witness would make every mutant look inert, which is a
/// green produced by measuring nothing.
#[test]
fn empty_scope_is_an_error_not_a_pass() {
    let exe = std::env::current_exe().unwrap();
    let err = Witness::fingerprint(&exe, &Scope::new(&["no_such_crate_at_all::Xyz"]))
        .expect_err("a scope matching nothing must not produce a witness");
    assert!(
        matches!(
            err,
            fibmalloc_sam_tools::witness::WitnessError::EmptyScope { .. }
        ),
        "got {err:?}"
    );
    // The message carries the symbol count, which is how a reader tells a wrong needle from a stripped binary.
    assert!(err.to_string().contains("function symbols"), "{err}");

    // Same for a wholly empty needle list.
    assert!(Witness::fingerprint(&exe, &Scope::new(&[])).is_err());
}

#[test]
fn unparseable_file_is_reported_not_panic() {
    let dir = std::env::temp_dir().join(format!("fibwitness-bad-sam-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let junk = dir.join("not-an-elf");
    std::fs::write(&junk, b"this is not object code at all").unwrap();
    let err =
        Witness::fingerprint(&junk, &Scope::new(&["x"])).expect_err("junk must not fingerprint");
    assert!(
        matches!(
            err,
            fibmalloc_sam_tools::witness::WitnessError::Unparseable { .. }
        ),
        "got {err}"
    );
    std::fs::remove_dir_all(&dir).ok();
}

// --- artifact discovery --------------------------------------------------------

/// A sweep leaves one artifact per mutant under the same package directory, so the path has to come from the run
/// output. This is the parser that keeps it honest.
#[test]
fn artifact_parsed_from_cargo_running_line() {
    let root = Path::new("/work");
    let out = "\
   Compiling fibmalloc-core v0.1.0 (/work/rs-fibmalloc/fibmalloc-core)
    Finished test [unoptimized] target(s) in 4.11s
     Running unittests src/lib.rs (target/debug/deps/fibmalloc_core-11111111)
     Running tests/mpsc_test.rs (target/debug/build/fibmalloc-core/52af6fec5c900ce3/out/mpsc_test-52af6fec5c900ce3)

running 26 tests
test result: ok. 26 passed; 0 failed; 0 ignored
";
    // Only paths that exist are returned, so with an empty tree nothing is reported rather than something invented.
    assert_eq!(artifact_from_output(out, root), None);

    // Now materialise the integration-test artifact and expect exactly that one to be found.
    let dir = std::env::temp_dir().join(format!("fibwitness-sam-{}", std::process::id()));
    let real = dir.join("target/debug/build/fibmalloc-core/52af6fec5c900ce3/out");
    std::fs::create_dir_all(&real).unwrap();
    let artifact = real.join("mpsc_test-52af6fec5c900ce3");
    std::fs::write(&artifact, b"not an elf, only a path check").unwrap();
    assert_eq!(
        artifact_from_output(out, &dir).as_deref(),
        Some(artifact.as_path()),
        "the returned artifact is the one the run named, joined against the cargo root"
    );

    // A line that is not `Running` must be skipped, not treated as a terminal miss: a build log is mostly noise
    // before the line that matters.
    let noisy = format!("   Compiling whatever v1.0\n{out}");
    assert_eq!(
        artifact_from_output(&noisy, &dir).as_deref(),
        Some(artifact.as_path())
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn artifact_absolute_path_is_taken_as_printed() {
    let dir = std::env::temp_dir().join(format!("fibwitness-abs-sam-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let artifact = dir.join("mpsc_test-abc");
    std::fs::write(&artifact, b"x").unwrap();
    let out = format!("     Running tests/mpsc_test.rs ({})\n", artifact.display());
    assert_eq!(
        artifact_from_output(&out, Path::new("/nonexistent-root")).as_deref(),
        Some(artifact.as_path()),
        "an absolute path in the output is not re-rooted"
    );
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn artifact_absent_when_output_has_no_running_line() {
    assert_eq!(
        artifact_from_output("test result: ok. 3 passed; 0 failed\n", Path::new("/work")),
        None
    );
    assert_eq!(artifact_from_output("", Path::new("/work")), None);
}
