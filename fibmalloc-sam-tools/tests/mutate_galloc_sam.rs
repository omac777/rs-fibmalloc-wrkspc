//! Battery for row 11 (spec UC-15): the process-allocator crust, and the release witness that closes its gap.
//!
//! Same two-tier shape as `mutate_libc_sam.rs`, the row whose conventions this follows: everything except the
//! `*_full_sweep_sam` tests reads files and runs no `cargo`, so it belongs in an ordinary `cargo test`, and the
//! static tier carries the weight because an anchor that matches nothing does not fail, it reports "0 mutants
//! applicable", which reads as a clean sweep and measures nothing.
//!
//! # The cell this row exists to make impossible
//!
//! Row 11's inherited scenario battery (`fibmalloc/tests/global_allocator_sam.rs`) passes with the body of
//! `GlobalAlloc::dealloc` replaced by a no-op, so every deallocation in the process leaks. Measured by the owner
//! on 2026-12-26 and re-measured here at 04:10:46Z: 9 passed, 0 failed against the stub. That is a *false green
//! about the load-bearing method of the row*, and the static tier below is written so the same class of mistake
//! cannot survive in this table: every filter is checked against the cell names actually present in the two
//! battery files, so a filter that selects nothing makes the round un-sweepable rather than quietly green.
//!
//! The 13 phantom filters an earlier draft of `mutate_rounds_galloc.rs` carried are exactly what those cells catch.
//! They named plausible-sounding tests that were never written, and had they been swept, each mutant would have
//! been judged by an empty battery. The engine can detect that after the fact (`classify_output` returns
//! `INVALID` for "vacuous run: no test matched the filters", `fibmalloc-sam-tools/src/mutate.rs:1787`-`:1791`) but
//! the round would still have printed a total, and a total is what gets copied into a dashboard.
//!
//! # Two rounds, because one table made survivors unattributable
//!
//! `galloc-crust` sweeps the trait seam and `with_arena`; `galloc-inherent` sweeps the inherent entry points the
//! trait forwards to. They are separate rounds that edit the same file so a survivor names the seam that is
//! unproven, which is the reason row 7 keeps `usage-facade` and `usage-route` apart. The partition (every scope
//! and every mutant in exactly one round) is asserted rather than assumed, because the two lists are written out
//! by hand: range indexing is not available in const context on stable, so the split cannot be derived.
//!
//! # Evidence
//!
//! Each sweep writes a UTC-stamped report through `fibmalloc_sam_tools::evidence`, the same module every other
//! tier uses, so concurrent sweeps cannot truncate each other and a labelled file is never auto-picked as the
//! sweep evidence. `galloc_control_inherited_sam` writes a *labelled* report (round `galloc-crust`, label
//! `INHERITED`) for the control measurement, which is deliberately not eligible to stand in for the sweep.

use fibmalloc_sam_tools::evidence;
use fibmalloc_sam_tools::mutate;
use fibmalloc_sam_tools::mutate_rounds_galloc as galloc;

use mutate::{
    FileGuard, Report, Runner, Status, apply_mutant, classify_output, dry_run, full_sweeps_enabled,
    options_from_env, repo_root, round_selected, sweep,
};
use std::collections::{BTreeMap, BTreeSet};
use std::io::Write;
use std::path::{Path, PathBuf};

/// The battery files whose cell names the filters select. Relative to the `rs-fibmalloc` checkout, which is what
/// `repo_root` returns.
const RELEASE_FILE: &str = "fibmalloc/tests/galloc_release_sam.rs";
const SCENARIO_FILE: &str = "fibmalloc/tests/global_allocator_sam.rs";

/// The lines that tie a report to the exact source it measured.
///
/// Zero of the 26 committed reports record a revision, so an evidence file cannot be checked against the tree it
/// judged: a report swept at `ae52469` reads identically to one swept at `e8dc7d1`, which is the hazard that made
/// rows 1-6 scratch evidence silently stale. Row 11's reports carry the submodule HEAD, the workspace HEAD, and
/// the sha of every source file the round edits, so the union gate can refuse a report whose facade sha is not
/// the one the table's line references were measured against.
fn tree_identity(root: &Path, files: &[&str]) -> String {
    let rev = |dir: &Path| -> String {
        std::process::Command::new("git")
            .args(["-C", dir.to_string_lossy().as_ref(), "rev-parse", "HEAD"])
            .output()
            .ok()
            .filter(|o| o.status.success())
            .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
            .unwrap_or_else(|| "unknown".to_string())
    };
    let workspace = root.parent().map(Path::to_path_buf).unwrap_or_else(|| root.to_path_buf());
    let mut s = format!("tree: submodule {}\n", rev(root));
    s.push_str(&format!("tree: workspace {}\n", rev(&workspace)));
    for f in files {
        let text = std::fs::read(root.join(f)).unwrap_or_default();
        // sha256 via a tiny implementation is overkill for a battery; the engine already stores the pre-edit
        // bytes and `git hash-object` gives a stable content id without a new dependency.
        let blob = std::process::Command::new("git")
            .args(["-C", root.to_string_lossy().as_ref(), "hash-object", "--stdin"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::piped())
            .spawn();
        let hash = match blob {
            Ok(mut child) => {
                use std::io::Write;
                let _ = child.stdin.as_mut().map(|i| i.write_all(&text));
                child
                    .wait_with_output()
                    .ok()
                    .filter(|o| o.status.success())
                    .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                    .unwrap_or_else(|| "unknown".to_string())
            }
            Err(_) => "unknown".to_string(),
        };
        s.push_str(&format!("source: {f} git {}\n", hash));
    }
    s
}

/// The `source:` lines of a report, as path -> recorded hash, plus whether a submodule rev was recorded.
fn parse_identity(text: &str) -> (bool, BTreeMap<String, String>) {
    let mut have_rev = false;
    let mut sources = BTreeMap::new();
    for l in text.lines() {
        if let Some(rest) = l.strip_prefix("tree: submodule ") {
            if !rest.trim().is_empty() && rest.trim() != "unknown" {
                have_rev = true;
            }
        } else if let Some(rest) = l.strip_prefix("source: ") {
            // `source: <path> git <hash>`: the path has no spaces in this repo, so split off the last two fields.
            let mut f = rest.split_whitespace();
            let path = f.next().unwrap_or_default().to_string();
            let _ = f.next();
            if let Some(h) = f.next() {
                sources.insert(path, h.to_string());
            }
        }
    }
    (have_rev, sources)
}

/// The content id of a file as it stands right now, in the same notation the report records.
fn current_source_hash(root: &Path, path: &str) -> String {
    use std::io::Write;
    let text = std::fs::read(root.join(path)).unwrap_or_default();
    let mut child = std::process::Command::new("git")
        .args(["-C", root.to_string_lossy().as_ref(), "hash-object", "--stdin"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .expect("git hash-object");
    let _ = child.stdin.as_mut().map(|i| i.write_all(&text));
    child
        .wait_with_output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

/// The cell names in a battery file: the function each `#[test]` attribute is attached to.
///
/// Anchored on the attribute rather than on any `fn` line, because both battery files hold plain helpers
/// (`fill`, `intact`, `layout`, `live`) and a `fn`-shaped substring also occurs inside doc comments and
/// assertion messages. A filter that resolved to a helper instead of a cell would run a battery that never
/// asserts the thing the table claims, which is the same class of false green as a phantom name.
fn test_cell_names(root: &Path, path: &str) -> BTreeSet<String> {
    let text = std::fs::read_to_string(root.join(path))
        .unwrap_or_else(|e| panic!("battery file {path} unreadable: {e}"));
    let mut out = BTreeSet::new();
    let mut attr = false;
    for l in text.lines() {
        let t = l.trim();
        if t == "#[test]" {
            attr = true;
            continue;
        }
        if let Some(rest) = t.strip_prefix("fn ") {
            if attr {
                let name: String = rest
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                    .collect();
                if !name.is_empty() {
                    out.insert(name);
                }
            }
            attr = false;
            continue;
        }
        // Anything else that is not a comment or a blank line ends the attribute's run, so an
        // `#[ignore]`-and-`#[test]` pair or an intervening `#[should_panic]` cannot mis-attach a name.
        if !t.is_empty() && !t.starts_with('#') && !t.starts_with("//") {
            attr = false;
        }
    }
    out
}

/// The integration binaries the row's sweeps run, in the order the runner names them.
///
/// Both are named because the crust round's filters span both files. Naming targets is not optional: with
/// `lib = false` alone, cargo runs every target in the package and stops at the first failing one, so the
/// classifier sums only the summaries that got printed and credits a kill to a binary that never ran the
/// witness (`mutate_libc_sam.rs`, same note). `--no-fail-fast` is pushed on top so a mutant that kills the
/// first binary still gets judged by the second, which matters here because the release witness is the
/// load-bearing one and the scenario binary comes first alphabetically.
fn runner() -> Runner {
    let mut r = Runner {
        pkg: "fibmalloc".to_string(),
        lib: false,
        ..Default::default()
    };
    r.extra.push("--no-fail-fast".to_string());
    r = r.with_target("galloc_release_sam");
    r.with_target("global_allocator_sam")
}

/// The same runner for the inherent round, which reads only the release battery. Kept as one function with the
/// crust round so a `cargo:` line recorded in evidence always matches the command that produced it.
fn runner_inherent() -> Runner {
    let mut r = Runner {
        pkg: "fibmalloc".to_string(),
        lib: false,
        ..Default::default()
    };
    r.extra.push("--no-fail-fast".to_string());
    r.with_target("galloc_release_sam")
}

/// Survivors the row has classified and registered with a measured reason.
///
/// Built from the sweeps, not before them: a register written in advance is the laundering the dashboard rules
/// exist to prevent. Each entry names the mutant, says what the edit does to the running program, and gives the
/// reason the oracle cannot see it, the way `LIBC_GAP_NOTES` does for row 12.
///
/// One register serves both rounds, so the union gate checks membership against the union of the two tables
/// rather than against each round separately. The per-round survivor rule is unchanged.
///
/// Six entries. Three survivors were closed instead of registered, because they were holes in the battery rather
/// than blind spots in the crust: `galloc-fa-realloc-ptr-answers-old`, `galloc-fa-realloc-ptr-answers-null` and
/// `galloc-fa-try-zeroed-forgets-clearing` sat on entry points with zero call sites anywhere in `fibmalloc/tests`
/// (measured, not assumed), and `the_pointer_only_grow_moves_a_payload_it_cannot_hold` plus
/// `the_fallible_zeroing_wrapper_clears_a_recycled_grant` now kill all three. Two more were killed by witnesses
/// written for them, `galloc-wa-rebuilds-every-entry` and `galloc-trait-realloc-drops-alignment`; both had been
/// reported as invisible to pointer-identity oracles, which was true about identity and wrong about the rest.
///
/// The three `galloc-wa-` boot entries are the reason this register is not shorter than it looks. The first draft
/// of the table carried one entry named `galloc-wa-publishes-before-writing` whose edit did not publish anything
/// early: it replaced the whole guard condition, dropping the `!` along with the ordering, so the arena was never
/// booted at all. Naming a never-booted arena as a publish-order defect would have let a real claim and a false one
/// share a line. Split into the three distinct failure modes and measured each: the guard inverted
/// (`galloc-wa-never-boots`), the stores transposed (`galloc-wa-publishes-before-writing`), and the acquire dropped
/// from the load alone (`galloc-wa-acquire-dropped`). All three pass all 23 cells.
pub const GALLOC_GAP_NOTES: &[(&str, &str)] = &[
    // ---------------------------------------------------------------- cost-only routes
    (
        "galloc-trait-alloc-zeroed-route",
        "Routing the trait's alloc through alloc_zeroed returns the same pointer for the same layout and writes \
         zeros where a fresh anonymous page already holds zeros (`fibmalloc-core/src/region.rs:196`), so no value \
         oracle can tell the routes apart. Verified by hand at this tree rather than inferred from the sweep: with \
         the edit applied all 25 cells pass (galloc_release_sam 16, global_allocator_sam 9, exit 0). An earlier \
         sweep recorded this as KILLED and the kill line shows why that was wrong: \
         many_threads_release_through_the_trait_and_liveness_agrees is an aborting cell whose outcome depends on \
         arena state, so the verdict was an ordering accident, not a distinguisher. Headroom, not equivalence: it \
         clears bytes nobody asked to have cleared, and the crust reports no counter for work done.",
    ),
    (
        "galloc-fa-alloc-zeroed-route",
        "The same route swap on the inherent alloc, so the same reason applies, and the inherent sweep confirms it \
         independently: 14 cells run, all pass. A crust that clears on the plain route and one that does not \
         differ only in work done.",
    ),
    // ---------------------------------------------------------------- work inside a grant
    (
        "galloc-fa-dealloc-allocs",
        "A free that takes an 8-byte grant before releasing the caller's block leaks that grant. Every value \
         oracle passes: the block still stops being live, a double free is still refused, foreign pointers are \
         still ignored, and the payload read before the free is unchanged. The only public counters are \
         process-global (total_usage at `fibmalloc/src/lib.rs:691`, available_buffer at :697) and this battery \
         installs fibmalloc as the global allocator (:51), so libtest's own traffic and every parallel cell's \
         working set move them continuously and an 8-byte delta has no threshold to catch against. The crate has \
         no fork or pre_exec pattern in `fibmalloc/tests` to give a child a quiescent arena. Headroom: closing it \
         needs either a child process or a counter the crust does not offer.",
    ),
    // ---------------------------------------------------------------- the boot guard
    (
        "galloc-wa-never-boots",
        "The most interesting result in the row. `!built.load(Acquire)` becomes `built.load(Relaxed)`, which drops \
         the negation along with the ordering: `built` starts false (`fibmalloc/src/lib.rs:564`), so the original \
         boots on the first entry and the mutant's condition is false on every entry, forever. `Arena::new()` never \
         runs and the process allocates out of `MaybeUninit::zeroed()` at :563. All 23 cells pass, which is a \
         measurement worth stating precisely rather than a claim that zeroed equals constructed, because it is not: \
         `inbox` cells hold `seq: AtomicUsize::new(i)` (fibmalloc-core/src/mpsc.rs:197), which is non-zero for \
         every cell past the first, and the cached slots hold `run: NonNull::dangling()` \
         (fibmalloc-core/src/runs.rs:665), which is a sentinel, not null. Those differences do not show because \
         this profile is single-worker (`BYTES_PER_WORKER` is 0, config.rs:203), so neither the inbox nor the \
         hint machinery is on the path a grant takes. What the edit does change on the path is \
         `populate_write`, read at arena.rs:1389: false instead of true means the window is not prefaulted, so the \
         touching loop faults it page by page rather than one `MADV_POPULATE_WRITE` doing it, and both routes end \
         with the same bytes writable. Cost, not value. Headroom, not equivalence: the row's prose should say that \
         an arena which works while zeroed is a portability margin this battery happens to sit inside, not a \
         property it tests.",
    ),
    (
        "galloc-wa-acquire-dropped",
        "Downgrades the load only, so the guard keeps its shape and the boot branch still runs exactly once. It \
         survives because there is no reader that could be fooled: `built` is loaded at `fibmalloc/src/lib.rs:579` \
         and stored at :584, both inside the `Guard` taken at :578, and the store is the only write in the crate \
         (measured: two mentions in `fibmalloc/src/lib.rs`, none in `fibmalloc-abi/src/lib.rs`), so the lock \
         already orders them and the acquire adds no edge a test can observe. The kernel here is 7.3.10 riscv64, a \
         weakly ordered target, which is exactly where a dropped acquire would matter if a lock-free reader \
         existed. It does not. Headroom: closing it needs a reader outside the guard, which the crust has no way \
         to express.",
    ),
    (
        "galloc-wa-publishes-before-writing",
        "The store-half on its own, and the defect the name actually describes: announce the arena, then write it. \
         Same reachability reason as the load above, and it is listed separately because the name promises a claim \
         about publish order and the measurement supports only a claim about who can see the flag. With the store \
         first, a thread that reached the load without the guard would run `assume_init_mut()` on the \
         uninitialised cell at `fibmalloc/src/lib.rs:588`. No such path exists: the load at :579 is inside the \
         lock, so every reader is serialised and the window is never observable from a test. Closing it needs an \
         unlock-free reader or a memory-model checker; the crust has neither. Recorded, not closed.",
    ),
];

// ---------------------------------------------------------------------------
// Static tier: re-resolve the table and the batteries against the source.
// ---------------------------------------------------------------------------

/// Every scope resolves, every anchor is applicable, and the dry run sees as many mutants as the table lists.
///
/// The load-bearing cell of this file for the reason stated in the module header: an inapplicable anchor is
/// reported here as `invalid > 0` instead of as a clean sweep.
#[test]
fn galloc_rounds_resolve_against_the_current_source_sam() {
    let root = repo_root();
    let rounds = galloc::all();
    assert_eq!(
        rounds.len(),
        2,
        "row 11 is swept as two rounds so a survivor names its seam; got {:?}",
        rounds.iter().map(|r| r.name).collect::<Vec<_>>()
    );
    for r in rounds {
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

/// The partition the hand-written split depends on.
///
/// The two rounds are built from two lists each (targets and mutants) written out by hand, because range
/// indexing is unavailable in const context on stable. That makes the split a claim rather than a construction,
/// and a mutant left out of both lists is simply never swept, which is invisible in a report that totals what it
/// did run.
#[test]
fn galloc_rounds_partition_the_table_sam() {
    let crust = &galloc::GALLOC_CRUST;
    let inherent = &galloc::GALLOC_INHERENT;

    // Scopes: disjoint, and together the whole set of entry points the row sweeps.
    let ck: BTreeSet<&str> = crust.targets.iter().map(|t| t.key).collect();
    let ik: BTreeSet<&str> = inherent.targets.iter().map(|t| t.key).collect();
    assert_eq!(ck.len(), crust.targets.len(), "duplicate scope in crust");
    assert_eq!(
        ik.len(),
        inherent.targets.len(),
        "duplicate scope in inherent"
    );
    assert!(
        ck.is_disjoint(&ik),
        "scopes in both rounds: {:?}, so a mutant could be judged twice under different filters",
        ck.intersection(&ik).collect::<Vec<_>>()
    );
    for k in ["ga_alloc", "ga_dealloc", "ga_realloc", "ga_zeroed", "with_arena"] {
        assert!(ck.contains(k), "crust round is missing the trait/arena scope {k:?}");
    }
    for k in [
        "fa_alloc",
        "fa_alloc_zeroed",
        "fa_dealloc",
        "fa_realloc",
        "fa_realloc_ptr",
        "fa_try_alloc",
        "fa_try_alloc_zeroed",
        "fa_try_realloc",
        "fa_owns",
    ] {
        assert!(
            ik.contains(k),
            "inherent round is missing the inherent scope {k:?}"
        );
    }

    // Mutants: disjoint by name, and each one's scope belongs to the round that carries it.
    let cn: BTreeSet<&str> = crust.mutants.iter().map(|m| m.name).collect();
    let inn: BTreeSet<&str> = inherent.mutants.iter().map(|m| m.name).collect();
    assert_eq!(cn.len(), crust.mutants.len(), "duplicate mutant name in crust");
    assert_eq!(
        inn.len(),
        inherent.mutants.len(),
        "duplicate mutant name in inherent"
    );
    assert!(
        cn.is_disjoint(&inn),
        "mutants in both rounds: {:?}",
        cn.intersection(&inn).collect::<Vec<_>>()
    );
    for m in crust.mutants {
        assert!(
            ck.contains(m.target),
            "{:?} is carried by the crust round but edits scope {:?}, which is not in it",
            m.name,
            m.target
        );
    }
    for m in inherent.mutants {
        assert!(
            ik.contains(m.target),
            "{:?} is carried by the inherent round but edits scope {:?}, which is not in it",
            m.name,
            m.target
        );
    }

    // Every mutant in the source module is reachable through exactly one round, so nothing was dropped when the
    // single table was split.
    let listed = cn.len() + inn.len();
    assert_eq!(
        listed,
        galloc::GALLOC_CRUST_MUTANTS.len() + galloc::GALLOC_INHERENT_MUTANTS.len(),
        "the two round tables together do not hold every mutant"
    );
    // The load-bearing mutant for the row's acceptance bar is in the crust round, not the inherent one: the bar
    // is about the trait free path.
    assert!(
        cn.contains("galloc-trait-dealloc-noop"),
        "the row's acceptance mutant must be swept by the round that judges the trait seam"
    );
}

/// No mutant claims an equivalence, and none claims the type system prevents it.
///
/// Both labels turn a survivor into an expected result, so each is a claim that has to be earned. Row 11 starts
/// with neither: the crust is delegation and the interesting edits all have a witness-shaped consequence, and an
/// `[equiv]` label applied before a sweep is exactly the false green this dashboard keeps catching. If a sweep
/// later measures an equivalence, the label has to arrive with the premise cell that justifies it.
#[test]
fn galloc_table_makes_no_unearned_claims_sam() {
    for r in galloc::all() {
        for m in r.mutants {
            assert!(
                !m.labels.equiv,
                "{:?} is labelled equiv before any sweep has measured it; label survivors from evidence, not \
                 from a reading of the source",
                m.name
            );
            assert!(
                !m.labels.compile,
                "{:?} is labelled compile, which would book a build failure as a type-system kill; row 11 makes \
                 no such claim and has no recorded failing build to support one",
                m.name
            );
            assert!(
                !m.name.starts_with("galloc-fa-") || r.name == "galloc-inherent",
                "{:?} is an inherent-entry edit sitting in the {} round",
                m.name,
                r.name
            );
        }
        assert_eq!(
            r.classify,
            mutate::Classify::WithCompile,
            "round {} classifies with {:?}; with no compile-labelled mutant the two are indistinguishable, so \
             the field should say what the row is prepared to report",
            r.name,
            r.classify
        );
    }
}

/// Every filter names a cell that exists in one of the two battery files.
///
/// This is the cell that would have caught the 13 phantom filters. A filter that matches nothing produces an
/// empty battery: the engine reports the run as vacuous (`INVALID`) if no test matched at all, but a round whose
/// filters are a mix of real and invented names passes that check on the strength of the real ones while every
/// mutant is judged by less of the battery than the table claims. Checking the names statically costs no builds.
#[test]
fn galloc_filters_name_cells_that_exist_sam() {
    let root = repo_root();
    let release = test_cell_names(&root, RELEASE_FILE);
    let scenario = test_cell_names(&root, SCENARIO_FILE);
    assert!(
        release.len() >= 12,
        "{}: expected the row 11 witness battery's cells, found {}",
        RELEASE_FILE,
        release.len()
    );
    assert!(
        scenario.len() >= 9,
        "{}: expected the inherited scenario cells, found {}",
        SCENARIO_FILE,
        scenario.len()
    );

    for r in galloc::all() {
        for f in r.filters {
            assert!(
                release.contains(*f) || scenario.contains(*f),
                "round {} filter {f:?} matches no cell in either battery file, so the sweep runs an empty \
                 battery for whatever mutant was supposed to be caught by it",
                r.name
            );
            assert!(
                !release.contains(*f) || !scenario.contains(*f),
                "filter {f:?} names a cell in both battery files, so the sweep cannot say which binary killed",
            );
        }
        // The inherent round is judged only by the release witness, which is the row's B evidence.
        if r.name == "galloc-inherent" {
            for f in r.filters {
                assert!(
                    release.contains(*f),
                    "round {} borrows scenario cell {f:?}; an inherent-entry edit must be judged by the witness \
                     battery that closes the gap, not by the scenario battery that could not see the leak",
                    r.name
                );
            }
        }
    }

    // The load-bearing cell is filtered by the round that exists to witness it.
    let crust = &galloc::GALLOC_CRUST;
    assert!(
        crust
            .filters
            .contains(&"a_trait_free_ends_the_blocks_liveness"),
        "the crust round must run the cell that fails on a no-op trait dealloc, or `galloc-trait-dealloc-noop` \
         has no witness"
    );
    // And the premise cells are in both rounds' selections, so a drifted premise fails inside a sweep.
    for r in galloc::all() {
        for p in [
            "allocator_is_a_zero_sized_type",
            "trait_and_inherent_entry_points_agree_on_layout",
        ] {
            assert!(
                r.filters.contains(&p),
                "round {} does not run premise cell {p:?}, so the equivalence argument in the table header is \
                 unwatched between sweeps",
                r.name
            );
        }
    }
}

/// Each `old` occurs exactly once inside its own scope, and the edit is not a no-op there.
///
/// Whole-file uniqueness is not claimed: `Self::with_arena(...)` appears once per inherent method but the shapes
/// repeat across the table, and the engine respects the span. The in-span count is what `apply_mutant` honours.
#[test]
fn galloc_anchors_are_unique_within_scope_sam() {
    let root = repo_root();
    for r in galloc::all() {
        for t in r.targets {
            let text = std::fs::read_to_string(root.join(r.files[t.file].path))
                .expect("round file readable");
            let span = t
                .span(&text)
                .unwrap_or_else(|e| panic!("round {} scope {:?} does not resolve: {e}", r.name, t.key));
            let body: String = text
                .lines()
                .skip(span.start_line - 1)
                .take(span.lines())
                .collect::<Vec<_>>()
                .join("\n");
            let mut seen = 0usize;
            for m in r.mutants.iter().filter(|m| m.target == t.key) {
                let n = body.matches(m.old).count();
                assert_eq!(
                    n, 1,
                    "round {}: anchor {:?} appears {n} times in the {} body, so occ={} could land on the wrong \
                     arm (scope resolves to lines {}-{})",
                    r.name, m.old, t.key, m.occ, span.start_line, span.end_line
                );
                seen += 1;
            }
            assert!(
                seen > 0,
                "round {} scope {:?} is declared but no mutant edits it, so it is dead weight in the table",
                r.name,
                t.key
            );
        }
    }
}

/// Every mutant changes the file, inside the function its scope names, and nowhere else.
#[test]
fn galloc_mutants_apply_in_body_and_are_not_no_ops_sam() {
    let root = repo_root();
    for r in galloc::all() {
        let view = r.select_targets(&[]);
        for m in &view.mutants {
            let t = view
                .target(m.target)
                .expect("every mutant names a scope that exists");
            let text = std::fs::read_to_string(root.join(r.files[t.file].path))
                .expect("the file the mutant's target names is readable");
            let a = apply_mutant(&view, &text, m).unwrap_or_else(|e| panic!("{:?} must apply: {e}", m.name));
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
            let same_before = a
                .text
                .lines()
                .take(span.start_line - 1)
                .eq(text.lines().take(span.start_line - 1));
            // Compare the tail by content, anchored at the end of the file rather than at the original body's
            // closing line: several of this row's edits insert a line inside a body, so a fixed offset into the
            // mutated text lands mid-body and reports a change that is not there. What has to hold is that
            // nothing *after* the scope differs, which is a suffix comparison.
            let tail_orig: Vec<&str> = text.lines().skip(span.end_line).collect();
            let a_lines: Vec<&str> = a.text.lines().collect();
            let tail_after: Vec<&str> = if a_lines.len() >= tail_orig.len() {
                a_lines[a_lines.len() - tail_orig.len()..].to_vec()
            } else {
                a_lines.clone()
            };
            assert!(
                same_before && tail_after == tail_orig,
                "{:?} changed lines outside the {} body ({}-{}), so a kill would not be attributable to this edit",
                m.name,
                t.key,
                span.start_line,
                span.end_line
            );
        }
    }
}

/// The anchors that must be unique file-wide, because the crust forwards through them twice with the same shape.
///
/// The trait `dealloc` body is one line that also appears, with a different receiver, inside the inherent
/// `dealloc`; `Self::with_arena(|arena| alloc_in(arena, layout))` appears in two entry points. Checking the
/// whole-file counts here (rather than trusting the in-span counts alone) means a future edit that duplicates an
/// anchor inside its own body still fails loudly.
#[test]
fn galloc_cross_scope_anchor_shapes_are_disambiguated_sam() {
    let root = repo_root();
    let path = "fibmalloc/src/lib.rs";
    let text = std::fs::read_to_string(root.join(path)).expect("facade readable");
    let count = |s: &str| text.matches(s).count();
    // The trait seam's forward, once only.
    assert_eq!(
        count("        unsafe { Allocator::dealloc(ptr) };"),
        1,
        "the trait dealloc forward is not unique, so `galloc-trait-dealloc-noop` could land in an inherent body"
    );
    // The two `alloc_in` forwards are distinguished by their bodies, not by their receiver text.
    assert!(
        count("Self::with_arena(|arena| alloc_in(arena, layout))") >= 1,
        "the inherent alloc forward anchor is absent from the source"
    );
    // The trait method set the row sweeps is the four `GlobalAlloc` entries, and the impl block is still there.
    assert_eq!(
        count("impl GlobalAlloc for Allocator {"),
        1,
        "the crust's impl block is not present exactly once, so the row's target set is describing a different file"
    );
    for sig in [
        "    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {",
        "    unsafe fn dealloc(&self, ptr: *mut u8, _layout: Layout) {",
        // The trait takes a new *size*, not a layout, which is what the crust's layout rebuild is for. Spelled
        // wrong here it would count zero and the cell would fail, so this line is the check that the row's
        // target list describes the real signatures.
        "    unsafe fn realloc(&self, ptr: *mut u8, old: Layout, new_size: usize) -> *mut u8 {",
        "    unsafe fn alloc_zeroed(&self, layout: Layout) -> *mut u8 {",
    ] {
        assert_eq!(
            count(sig),
            1,
            "trait method signature {sig:?} is not unique in {path}; the crust round's scopes assume it is"
        );
    }
}

/// The scenario battery must still be the file the row's S evidence rests on, untouched by this row's work.
///
/// Row 11's S was scored on `global_allocator_sam.rs` as committed. B rests on the new witness. If the existing
/// file is edited to make B pass, the two cells of the row stop being separable and the score becomes one
/// measurement reported twice, which the README rule about not bundling forbids in substance even where it
/// permits it in wording.
#[test]
fn galloc_release_evidence_is_a_separate_battery_sam() {
    let root = repo_root();
    let scenario = std::fs::read_to_string(root.join(SCENARIO_FILE)).expect("scenario battery readable");
    let release = std::fs::read_to_string(root.join(RELEASE_FILE)).expect("witness battery readable");
    // Neither file is empty, and the witness is the larger of the two, which is the direction of new work.
    assert!(
        release.matches("#[test]").count() > scenario.matches("#[test]").count(),
        "the witness battery must not be smaller than the scenario battery it is closing a gap in"
    );
    // Both install the allocator: that is what makes a dead `dealloc` a process-wide leak rather than a no-op.
    for (p, t) in [(RELEASE_FILE, &release), (SCENARIO_FILE, &scenario)] {
        assert!(
            t.contains("#[global_allocator]"),
            "{p} does not install a global allocator, so it cannot witness UC-15 at all"
        );
    }
    // The witness battery is the only one of the two that reads liveness after a *trait* free.
    assert!(
        release.contains("GlobalAlloc::dealloc"),
        "the witness battery never calls the trait free, so it is not the release witness"
    );
    assert!(
        !scenario.contains("GlobalAlloc::dealloc"),
        "the scenario battery now calls the trait free directly; row 11's S and B evidence have collapsed into \
         one file and the two dashboard cells no longer describe independent measurements"
    );
}

/// Round names must be legal evidence labels: lower case, no separator suffix.
#[test]
fn galloc_round_names_are_legal_for_evidence_sam() {
    for r in galloc::all() {
        assert!(
            r.name.bytes().all(|b| !b.is_ascii_uppercase()),
            "round {:?} is not lower-case, so its reports would collide with superseded labelled runs",
            r.name
        );
        assert!(!r.name.ends_with('-'), "round {:?} ends in a separator", r.name);
        assert!(
            !r.name.contains('/') && !r.name.contains(".txt"),
            "round {:?} is not a bare identifier",
            r.name
        );
    }
}

// ---------------------------------------------------------------------------
// Evidence recording.
// ---------------------------------------------------------------------------

fn evidence_path(rnd: &str) -> PathBuf {
    evidence::resolve_report(&evidence::evidence_dir(), rnd)
}

/// Record a report under a guaranteed-unused UTC name.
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

/// The report plus the header a later verdict needs. The `cargo:` line is the exact command from `runner.args`,
/// never hand-written, so a closure cell can check the file it read came from this round's sweep.
///
/// Row 11 adds one line row 12 does not have: `targets:`, because two integration binaries are named per sweep
/// and the whole point of this row's evidence is *which* battery saw the mutant. A report that does not say that
/// cannot support a claim about the scenario battery's blindness.
fn evidence_text(r: &'static mutate::Round, runner: &Runner, report: &Report) -> String {
    let filters: Vec<String> = r.filters.iter().map(|s| (*s).to_string()).collect();
    let args = runner.args(&filters);
    let targets: Vec<&str> = runner
        .extra
        .iter()
        .enumerate()
        .filter(|(_, a)| a.as_str() == "--test")
        .filter_map(|(i, _)| runner.extra.get(i + 1).map(|s| s.as_str()))
        .collect();
    let mut s = format!(
        "round: {}\nprofile: {}\ncargo: {}\ntargets: {}\ntotal: {}\nmasked: {}\n",
        r.name,
        runner.profile(),
        args.join(" "),
        targets.join(","),
        report.total,
        report.masked
    );
    let files: Vec<&str> = r.files.iter().map(|f| f.path).collect();
    s.push_str(&tree_identity(&repo_root(), &files));
    for row in &report.rows {
        s.push_str(&format!(
            "verdict\t{}\t{}\t{}\t{}\n",
            row.name,
            row.status.label(),
            row.target,
            row.detail
        ));
    }
    s.push('\n');
    s.push_str(&report.text());
    s
}

struct RoundEvidence {
    round: String,
    cargo: String,
    targets: String,
    masked: Option<usize>,
    rows: Vec<(String, String, String, String)>,
    summary: String,
}

fn parse_evidence(text: &str) -> RoundEvidence {
    let mut ev = RoundEvidence {
        round: String::new(),
        cargo: String::new(),
        targets: String::new(),
        masked: None,
        rows: Vec::new(),
        summary: String::new(),
    };
    for l in text.lines() {
        if let Some(rest) = l.strip_prefix("round: ") {
            ev.round = rest.trim().to_string();
        } else if let Some(rest) = l.strip_prefix("cargo: ") {
            ev.cargo = rest.trim().to_string();
        } else if let Some(rest) = l.strip_prefix("targets: ") {
            ev.targets = rest.trim().to_string();
        } else if let Some(rest) = l.strip_prefix("masked: ") {
            ev.masked = rest.trim().parse().ok();
        } else if l.starts_with("killed=") {
            ev.summary = l.trim().to_string();
        } else if let Some(rest) = l.strip_prefix("verdict\t") {
            let mut f = rest.split('\t');
            ev.rows.push((
                f.next().unwrap_or_default().to_string(),
                f.next().unwrap_or_default().to_string(),
                f.next().unwrap_or_default().to_string(),
                f.next().unwrap_or_default().to_string(),
            ));
        }
    }
    ev
}

// ---------------------------------------------------------------------------
// Live sweep: opt-in, exclusive lease, one rebuild per mutant.
// ---------------------------------------------------------------------------

/// The trait seam plus the one-arena route.
#[test]
fn galloc_crust_full_sweep_sam() {
    sweep_round(&galloc::GALLOC_CRUST, &mut runner(), "galloc-crust");
}

/// The inherent entry points, judged by the release witness battery alone.
#[test]
fn galloc_inherent_full_sweep_sam() {
    sweep_round(&galloc::GALLOC_INHERENT, &mut runner_inherent(), "galloc-inherent");
}

/// Shared sweep body: label check, lease, snapshot, one round, evidence written before assertions, byte-exact
/// restore asserted whatever it measured. Same ordering as `mutate_libc_sam.rs` so a sweep that measured
/// something awkward still leaves its report behind.
fn sweep_round(r: &'static mutate::Round, runner: &mut Runner, label: &str) {
    if !full_sweeps_enabled() {
        eprintln!(
            "skipped: set FIBMALLOC_MUTATE_FULL=1 to sweep the {label} round ({} mutants, one rebuild each).",
            r.mutants.len()
        );
        return;
    }
    if !round_selected(r.name) {
        eprintln!("skipped: FIBMALLOC_MUTATE_ROUND does not select {:?}", r.name);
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
                !before.windows(b"// mutated:".len()).any(|w| w == b"// mutated:"),
                "{} already carries a mutation marker; another sweep owns this tree",
                f.path
            );
            (path, before)
        })
        .collect();

    // The same lease file every whole-tree sweep uses. Row 11 edits `fibmalloc/src/lib.rs`, which the rows 1-6
    // backfill sweeps also edit, so the lease is what keeps a concurrent snapshot-restore from reverting a
    // mutant mid-run and turning a kill into a false SURVIVED.
    let lease = root.join("target/mutate-sweep-sam.lock");
    std::fs::create_dir_all(lease.parent().expect("target exists")).expect("target dir");
    let mut handle = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&lease)
        .expect("another mutation sweep holds the lease; these sweeps must not run in parallel");
    let _ = handle.write_all(format!("pid {} {label} sweep\n", std::process::id()).as_bytes());
    drop(handle);

    let opts = options_from_env();
    let keys: Vec<&str> = opts.targets.iter().map(|s| s.as_str()).collect();
    let view = r.select_targets(&keys);
    let report: Report = sweep(&view, &root, &opts, runner);
    eprint!("{}", report.text());
    let ev = evidence_text(r, runner, &report);
    write_evidence(r.name, &ev);
    let _ = std::fs::remove_file(&lease);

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
    assert_eq!(report.invalid, 0, "{label}: invalid rows\n{}", report.text());
    assert!(report.restored, "{label}: source not restored");
    // The row's acceptance bar, checked against this very run rather than against prose in the table header:
    // the no-op trait free must be caught by the crust round.
    if label == "galloc-crust" {
        let row = report
            .rows
            .iter()
            .find(|row| row.name == "galloc-trait-dealloc-noop")
            .expect("the acceptance mutant is in the crust round");
        assert_ne!(
            row.status,
            Status::Survived,
            "galloc-trait-dealloc-noop SURVIVED the crust round, so the release witness does not in fact fail \
             on a no-op trait free: row 11's B cannot be closed and the dashboard claim would be false. \
             Measured detail: {}",
            row.detail
        );
        assert!(
            row.detail.contains("a_trait_free_ends_the_blocks_liveness"),
            "the acceptance mutant was killed but not by the cell written for it ({:?}); a kill attributed to \
             some other cell is a coincidence about process startup, not a release witness",
            row.detail
        );
    }
    // With no `[equiv]` label in the table, every survivor is an unaccounted hole. Fail closed and force the
    // classification to be recorded in `GALLOC_GAP_NOTES` with a measured reason.
    assert!(
        report.unexpected_kills.is_empty(),
        "{label}: a labelled equivalence was killed: {:?}",
        report.unexpected_kills
    );
    for g in &report.gaps {
        let registered: BTreeSet<&str> = GALLOC_GAP_NOTES.iter().map(|(n, _)| *n).collect();
        assert!(
            registered.contains(g.as_str()),
            "{label}: {g:?} survived and is not registered in GALLOC_GAP_NOTES, so it is a coverage hole the \
             row's prose does not describe"
        );
    }
}

/// The control measurement: the same edit the acceptance mutant makes, run against the inherited battery alone.
///
/// This is the row's justification for existing. The table can only claim `galloc-trait-dealloc-noop` is a
/// *newly* caught fault if the pre-existing battery still passes it, and that fact cannot live in a comment -
/// the comment in `mutate_rounds_galloc.rs` that asserted it was written before it was measured, and the
/// measurement is what row 11's whole audit trail keeps needing.
///
/// Written as a labelled evidence file (`galloc-crust-INHERITED-<stamp>.txt`) so it is never auto-selected as
/// the sweep report for the round, which is exactly what `evidence::labelled_path` exists to guarantee.
#[test]
fn galloc_control_inherited_sam() {
    if !full_sweeps_enabled() {
        eprintln!(
            "skipped: set FIBMALLOC_MUTATE_FULL=1 to re-measure the control (one rebuild; it proves the \
             inherited battery cannot see a no-op trait free)."
        );
        return;
    }
    let root = repo_root();
    let r = &galloc::GALLOC_CRUST;
    let path = root.join(galloc::FACADE.path);
    let before = std::fs::read(&path).expect("facade readable");
    // Capture through the engine's guard rather than writing the file by hand. The reason is not tidiness: the
    // control runs a battery between the edit and the restore, and a battery that panics (an aborting liveness
    // cell, a refused build) used to leave the user's `lib.rs` sitting mutated with nothing left to put it back.
    // `FileGuard::drop` restores, so the edit cannot outlive the cell.
    let mut guard = FileGuard::capture(&path).expect("facade captured");
    assert!(
        !before.windows(b"// mutated:".len()).any(|w| w == b"// mutated:"),
        "the facade already carries a mutation marker; another sweep owns this tree"
    );

    let lease = root.join("target/mutate-sweep-sam.lock");
    std::fs::create_dir_all(lease.parent().expect("target exists")).expect("target dir");
    let mut handle = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&lease)
        .expect("another mutation sweep holds the lease");
    let _ = handle.write_all(format!("pid {} galloc control\n", std::process::id()).as_bytes());
    drop(handle);

    let view = r.select_targets(&[]);
    let m = view
        .mutants
        .iter()
        .find(|m| m.name == "galloc-trait-dealloc-noop")
        .expect("the acceptance mutant exists");
    let text = String::from_utf8(before.clone()).expect("utf-8 source");
    let applied = apply_mutant(&view, &text, m).expect("the control edit applies");
    // The edit has to reach the file or the "control" measures the unmutated tree and reports the very pass it is
    // meant to attribute to the leak.
    guard.write(&applied.text).expect("control edit written");

    // Only the inherited battery, only its own cells, with the target named so no other binary can contribute
    // a summary to the verdict.
    let runner = Runner {
        pkg: "fibmalloc".to_string(),
        lib: false,
        ..Default::default()
    }
    .with_target("global_allocator_sam");
    let filters: Vec<String> = mutate_rounds_filters();
    let out = runner
        .run(&root, &filters)
        .expect("the inherited battery runs");
    let (status, detail) = classify_output(&out, mutate::Classify::Runtime, mutate::Labels::default());
    guard.restore().expect("facade restored");
    let restored = std::fs::read(&path).expect("facade readable") == before;

    let dir = evidence::evidence_dir();
    let body = format!(
        // Field order matches the engine's own reports (`verdict\t<name>\t<status>\t<target>`), not a local
        // convenience order. The draft wrote status/target/detail, which the read gate below parses as
        // name/status/target, so the gate would have failed to find the mutant name and the control evidence
        // would have been unverifiable by the cell that is supposed to re-read it.
        "round: {}\nlabel: INHERITED\nprofile: {}\ncargo: {}\nedit: {}\n{}verdict\t{}\t{}\t{}\t{}\n{}\n\n{}\n",
        r.name,
        runner.profile(),
        runner.args(&filters).join(" "),
        m.name,
        tree_identity(&root, &[galloc::FACADE.path]),
        m.name,
        status.label(),
        m.target,
        detail,
        format_args!("restored: {restored}"),
        out
    );
    // A labelled run still has to be collision-safe: this file is the record of what the pre-correction sweep
    // claimed, and truncating it against a second run in the same second destroys the only copy of that finding.
    let p = evidence::write_labelled(&dir, r.name, "INHERITED", &body);
    assert!(
        evidence::matches_labelled_name(
            p.file_name().unwrap().to_str().expect("utf-8 name"),
            r.name,
            "INHERITED"
        ),
        "control evidence landed at {p:?}, which is not a labelled {r_name} name",
        r_name = r.name,
    );
    assert!(
        evidence::newest_report(&dir, r.name).map(|n| n != p).unwrap_or(true),
        "the control file at {p:?} is selectable as the round's sweep evidence, so a control run could close B",
    );
    let _ = std::fs::remove_file(&lease);

    assert!(restored, "the control must leave the facade byte-identical");
    assert_eq!(
        status,
        Status::Survived,
        "the control no longer reproduces the gap: the inherited battery now fails on a no-op trait free \
         ({detail}), so row 11's premise changed and the finding has to be re-stated rather than swept on top \
         of the old one"
    );
}

/// The inherited battery's own cell names, as filters, for the control run.
fn mutate_rounds_filters() -> Vec<String> {
    let root = repo_root();
    let mut v: Vec<String> = test_cell_names(&root, SCENARIO_FILE).into_iter().collect();
    v.sort();
    v
}

// ---------------------------------------------------------------------------
// Closure gate: read the committed reports back.
// ---------------------------------------------------------------------------

/// The union cell: both rounds' newest committed reports close the row.
///
/// An absent report fails this cell rather than skipping it, unless a sweep is running in this same process. The
/// reason is the one `mutate_libc_sam.rs` states and row 11 needs even more sharply: a skip and a pass both read
/// `ok`, so a closure gate that returns when its evidence file is missing goes green on a fresh clone by measuring
/// nothing, and row 11's B cell is exactly the kind of claim that would get written from the table header instead
/// of from a report.
#[test]
fn galloc_union_closes_against_the_committed_reports_sam() {
    let sweeping = std::env::var("FIBMALLOC_MUTATE_FULL").is_ok();
    let mut checked = 0usize;
    for (r, runner) in [
        (&galloc::GALLOC_CRUST, runner()),
        (&galloc::GALLOC_INHERENT, runner_inherent()),
    ] {
        let p = evidence_path(r.name);
        if !p.is_file() {
            assert!(
                sweeping,
                "no committed report at {}: the row 11 closure gate has nothing to read, so it cannot confirm B \
                 closes. Run the sweep with FIBMALLOC_MUTATE_FULL=1 cargo test -p fibmalloc-sam-tools --test \
                 mutate_galloc_sam -- --exact {} and commit the report it writes under \
                 fibmalloc-sam-tools/evidence-sam/. A silent skip here is a green that measures nothing, which is \
                 the failure mode this row exists to close.",
                p.display(),
                round_test_name(r.name) + "_full_sweep_sam"
            );
            eprintln!("skipped: no report at {} yet", p.display());
            continue;
        }
        checked += 1;
        let text = std::fs::read_to_string(&p).expect("readable report");
        let ev = parse_evidence(&text);
        // Identity first: a verdict recorded against different source bytes than the tree now holds is not
        // evidence about this tree, whatever else in the report matches. This is the check that would have
        // caught the stale rows 1-6 scratch reports, and it gates on the edited file's content rather than the
        // rev, because an unrelated commit elsewhere in the submodule does not invalidate this round.
        let (have_rev, recorded) = parse_identity(&text);
        assert!(
            have_rev,
            "{}: the report records no submodule revision, so it cannot be tied to a tree",
            p.display()
        );
        for f in r.files {
            let want = current_source_hash(&repo_root(), f.path);
            match recorded.get(f.path) {
                Some(h) if h == &want => {}
                other => panic!(
                    "{}: recorded source hash for {:?} is {:?} but the tree now holds {want}, so this report \
                     predates an edit to the file the round mutates and cannot close B",
                    p.display(),
                    f.path,
                    other
                ),
            }
        }
        assert_eq!(ev.round, r.name, "{}: wrong round", p.display());
        assert_eq!(
            ev.cargo,
            runner.args(&r.filters.iter().map(|s| s.to_string()).collect::<Vec<String>>()).join(" "),
            "{}: the recorded command is not this round's sweep command",
            p.display()
        );
        assert_eq!(ev.masked, Some(0), "{}: masked rows were not measured", p.display());
        let reported: BTreeMap<&str, &str> = ev
            .rows
            .iter()
            .map(|(n, s, _, _)| (n.as_str(), s.as_str()))
            .collect();
        let gap_names: BTreeSet<&str> = GALLOC_GAP_NOTES.iter().map(|(n, _)| *n).collect();
        // Two rules, and they are not the same rule. A survivor must be *accounted for*; a registered gap must
        // not have come back killed. The earlier draft here panicked on every SURVIVED row and *also* panicked
        // on any registered gap that was killed, which no run can satisfy: registering a gap makes the first
        // panic fire, and not registering it makes the survivor unaccounted. That is why row 11's gate read red
        // on a sweep that had measured exactly what the prose says it measured. Row 12's gate
        // (`libc_union_closes_against_the_committed_report_sam`) is the reference: survived and registered is a
        // described gap, survived and unregistered is a hole, killed and registered means the register is stale.
        let mut survivors = 0usize;
        for m in r.mutants {
            let Some(status) = reported.get(m.name) else {
                panic!(
                    "{}: mutant {:?} has no verdict line, so it was not measured",
                    p.display(),
                    m.name
                );
            };
            if *status == "SURVIVED" {
                assert!(
                    gap_names.contains(m.name),
                    "{}: {:?} SURVIVED and is not registered in GALLOC_GAP_NOTES with a measured reason; an \
                     unaccounted survivor is a coverage hole the row's prose does not describe. Register it, do \
                     not leave it invisible so the tier passes.",
                    p.display(),
                    m.name
                );
                survivors += 1;
            } else {
                assert!(
                    !gap_names.contains(m.name),
                    "{}: registered gap {:?} was killed ({status}) - the battery now reaches the path the \
                     register says it misses, so shrink GALLOC_GAP_NOTES and the row prose together",
                    p.display(),
                    m.name
                );
            }
        }
        // And the register must not claim a gap the table does not contain. One register serves both rounds, so
        // a name belonging to the *other* round is not a stale entry here; checking membership against one
        // round's table at a time would reject every cross-round name and make the two rounds un-closeable
        // together. Membership is therefore checked against the union, and the per-round survivor rule below
        // still applies to each report separately.
        let every: BTreeSet<&str> = galloc::all()
            .iter()
            .flat_map(|x| x.mutants.iter().map(|m| m.name))
            .collect();
        for g in &gap_names {
            assert!(
                every.contains(g),
                "{}: GALLOC_GAP_NOTES names {g:?}, which is not an edit in either of the row's tables",
                p.display(),
            );
        }
        // Counts as well as membership, as row 12 does: a survivor the loop above would miss is caught here.
        let reported_survivors = ev.rows.iter().filter(|(_, s, _, _)| s == "SURVIVED").count();
        assert_eq!(
            survivors, reported_survivors,
            "{}: {reported_survivors} SURVIVED verdict lines but {survivors} are edits in this table, so a \
             survivor is recorded for a mutant the round does not carry",
            p.display()
        );
        if r.name == "galloc-crust" {
            let s = reported
                .get("galloc-trait-dealloc-noop")
                .expect("the acceptance mutant has a verdict line");
            assert!(
                !s.starts_with("SURVIVED"),
                "{}: the acceptance mutant survived the committed run, so row 11's B is not closed",
                p.display()
            );
            let detail = ev
                .rows
                .iter()
                .find(|(n, _, _, _)| n == "galloc-trait-dealloc-noop")
                .map(|(_, _, _, d)| d.clone())
                .unwrap_or_default();
            assert!(
                detail.contains("a_trait_free_ends_the_blocks_liveness"),
                "{}: the acceptance mutant was killed but the record does not name the release witness cell \
                 ({detail:?}), so the closure claim is about a process death rather than about a liveness oracle",
                p.display()
            );
        }
        assert!(
            ev.summary.contains("restored=yes") || ev.summary.contains("bad=0"),
            "{}: the summary does not show a clean, restored sweep: {:?}",
            p.display(),
            ev.summary
        );
    }
    // Both rounds must be present unless a sweep is in progress in this same run.
    assert!(
        checked == 2 || sweeping,
        "only {checked} of the row's two rounds has committed evidence"
    );
}

/// `galloc-crust` -> `galloc_crust_full_sweep_sam`, for the message that tells a reader what to run.
fn round_test_name(round: &str) -> String {
    round.replace('-', "_")
}

/// The control file, if one is committed, must still say the inherited battery passes the edit.
///
/// Read-side so the finding survives a fresh clone: the claim "row 11 closes a gap the scenario battery cannot
/// see" is only ever as good as a report nobody re-reads unless this cell re-reads it.
#[test]
fn galloc_control_report_still_shows_the_gap_sam() {
    let dir = evidence::evidence_dir();
    let mut newest: Option<(String, PathBuf)> = None;
    let rd: Option<std::fs::ReadDir> = std::fs::read_dir(&dir).ok();
    for e in rd.into_iter().flatten().flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if evidence::matches_labelled_name(&name, "galloc-crust", "INHERITED")
            && newest.as_ref().is_none_or(|(n, _)| &name > n)
        {
            newest = Some((name, e.path()));
        }
    }
    let Some((name, path)) = newest else {
        // Same discipline as the union gate: a missing control report fails the cell rather than returning ok,
        // because an `ok` here is the claim "the inherited battery is still blind to a no-op trait free". That
        // claim is what row 11's B gap rests on, so it must be re-measured or the prose must change.
        assert!(
            std::env::var("FIBMALLOC_MUTATE_FULL").is_ok(),
            "no committed control report matching galloc-crust-INHERITED-*.txt under {}: the row's stated gap \
             (the inherited battery passes a no-op trait free) is unverified. Run the control with \
             FIBMALLOC_MUTATE_FULL=1 cargo test -p fibmalloc-sam-tools --test mutate_galloc_sam -- --exact \
             galloc_control_inherited_sam and commit the report.",
            dir.display()
        );
        eprintln!("skipped: no control report under {} yet", dir.display());
        return;
    };
    let text = std::fs::read_to_string(&path).expect("readable control report");
    assert!(
        text.contains(&format!("edit: {}", "galloc-trait-dealloc-noop")),
        "{name}: the control report does not say which edit it measured"
    );
    assert!(
        text.contains("verdict\tgalloc-trait-dealloc-noop\tSURVIVED\t"),
        "{name}: the control no longer shows the inherited battery passing a no-op trait free, so the row's \
         stated gap needs re-measuring and re-stating"
    );
    assert!(
        text.contains("restored: true"),
        "{name}: the control did not restore the facade"
    );
}
