//! Register gate: the citation policy the owner set on 23 Dec 2026, enforced as a test rather than as a hope.
//!
//! The policy in one line each:
//!
//! 1. No coordinates in the core or facade source files. Every coordinate for that surface lives in
//!    `citation-register-sam/register-sam.md`, one per line.
//! 2. One generated macro file for the whole surface, `fibmalloc-core/src/citation_register_sam.rs`, with no
//!    backtick characters and no coordinate-shaped text outside the inert tuples.
//! 3. The macro module attaches under `cfg(test)` only, so a debug or release build of the library carries
//!    nothing about citations. Tracked in git, never ignored (owner correction the same day).
//!
//! The tests that *assert on the tree* are named `gate` so they can be selected with `-- gate`. The tests that
//! prove the rules can fail are named `selftest`: they plant a violation in a scratch tree and check the engine
//! catches it. That split matters - a green assertion about a repository cannot tell a working screen from a
//! screen that stopped looking, which is how the previous citation gate was retired (AGENTS.md section 10).

use fibmalloc_sam_tools::register::{self, Entry, Roots};
use std::path::PathBuf;

/// The workspace root, from the tools crate's own manifest directory (cargo sets it for tests) or the
/// environment for a hand-invoked run. Every gate here reads the real tree, so a wrong root is a wrong gate.
fn roots_sam() -> Roots {
    Roots::discover().expect("workspace root: run from the workspace, or set FIBMALLOC_WORKSPACE")
}

/// A scratch workspace skeleton: workspace dir, library checkout, and the paths `Roots` resolves.
fn synth_ws_sam(tag: &str) -> PathBuf {
    let root = std::env::temp_dir().join(format!("register-sam-{}-{}", std::process::id(), tag));
    std::fs::remove_dir_all(&root).ok();
    std::fs::create_dir_all(root.join("fibmalloc-sam-tools/src")).expect("mkdir tools");
    std::fs::create_dir_all(root.join("rs-fibmalloc/fibmalloc-core/src")).expect("mkdir core");
    root
}

// ---------------------------------------------------------------- tree state (the gate proper)

#[test]
fn gate_api_sources_carry_no_coordinates_sam() {
    let roots = roots_sam();
    let reg = register::load_register(&roots);
    let rep = register::check_surface(&roots, &reg).expect("surface audit");
    // An unmigrated surface is not a pass: before the migration landed there is no register, and a gate that
    // reports green because it found nothing to compare against is the failure mode this repo keeps paying for.
    assert!(
        rep.entries > 0,
        "register is empty: run fib-register-sam migrate before trusting the clean result"
    );
    assert!(
        rep.missing_files.is_empty(),
        "API files not found: {:?}",
        rep.missing_files
    );
    assert!(
        rep.violations == 0,
        "{} source lines still carry a forbidden coordinate: {:?}",
        rep.violations,
        rep.violation_sites
    );
}

#[test]
fn gate_macro_surface_is_inert_sam() {
    let roots = roots_sam();
    let reg = register::load_register(&roots);
    let rep = register::check_surface(&roots, &reg).expect("surface audit");
    assert!(
        rep.attached,
        "core does not attach the test-only macro module"
    );
    assert!(
        rep.macro_in_sync,
        "committed macro file drifted from the register: run fib-register-sam build"
    );
    assert_eq!(
        rep.macro_backticks, 0,
        "backtick found in the macro surface"
    );
    assert_eq!(
        rep.macro_coordinate_lines, 0,
        "coordinate-shaped line in the macro surface"
    );
}

#[test]
fn gate_register_holds_one_coordinate_per_line_sam() {
    let roots = roots_sam();
    let text = std::fs::read_to_string(roots.register()).expect("register document");
    let reg = register::parse_register(&text);
    let mut checked = 0;
    for line in text.lines() {
        let t = line.trim();
        if t.is_empty()
            || t.starts_with("<!--")
            || t.starts_with('#')
            || t.starts_with("source ")
            || t.starts_with("tokens ")
        {
            continue;
        }
        // Every coordinate line must be exactly one coordinate and nothing else, counted by the same helper
        // the parser uses: a line holding two silently loses one when the macros are generated, and a
        // second definition of "one per line" is how a format rule drifts from its own reader.
        assert_eq!(
            register::coordinate_count(t),
            1,
            "register line is not exactly one coordinate: {t:?}"
        );
        checked += 1;
    }
    let (entries, coords) = (
        reg.values().map(|v| v.len()).sum::<usize>(),
        register::all_coords(&reg).len(),
    );
    assert!(
        entries > 0 && coords > 0,
        "register parsed to nothing: {entries}/{coords}"
    );
    assert_eq!(
        checked, coords,
        "coordinate lines and parsed coordinates disagree"
    );
}

#[test]
fn gate_core_attaches_the_module_only_under_cfg_test_sam() {
    let roots = roots_sam();
    let lib = std::fs::read_to_string(roots.core_lib()).expect("core lib.rs");
    let line = lib
        .lines()
        .position(|l| l.contains("mod citation_register_sam;"))
        .expect("core must attach the register module for the test build");
    let prev = lib.lines().nth(line.saturating_sub(1)).unwrap_or("");
    assert!(
        prev.trim() == "#[cfg(test)]",
        "register module attached unconditionally at core lib.rs line {}: preceding line is {prev:?}",
        line + 1
    );
}

#[test]
fn gate_no_artefact_is_git_ignored_sam() {
    let roots = roots_sam();
    for rel in [
        register::MACRO_FILE,
        "fibmalloc-core/src/lib.rs",
        "fibmalloc-abi/src/lib.rs",
        "fibmalloc/src/lib.rs",
    ] {
        let p = roots.lib.join(rel);
        assert!(p.is_file(), "tracked artefact missing: {rel}");
    }
    assert!(roots.register().is_file(), "register document missing");
    // `git check-ignore` is the authority: a file that exists but is ignored disappears from clones, which is
    // the one-machine-claim failure AGENTS.md section 10 names.
    let out = std::process::Command::new("git")
        .args(["check-ignore", "--no-index", register::MACRO_FILE])
        .current_dir(&roots.lib)
        .status();
    if let Ok(st) = out {
        assert!(
            !st.success(),
            "{} is matched by an ignore rule; the register macro surface must be committed",
            register::MACRO_FILE
        );
    }
}

// ---------------------------------------------------------------- selftests (the rules can fail)

#[test]
fn selftest_a_planted_coordinate_in_a_source_is_a_violation_sam() {
    let root = synth_ws_sam("plant");
    let core = root.join("rs-fibmalloc/fibmalloc-core/src");
    std::fs::write(
        core.join("arena.rs"),
        "// Spans `arena.hpp:1185`-`:1195`.\nfn resize() {}\n",
    )
    .expect("write");
    for rel in register::API_FILES {
        let p = root.join("rs-fibmalloc").join(rel);
        if !p.is_file() {
            std::fs::create_dir_all(p.parent().unwrap()).ok();
            std::fs::write(&p, "// nothing\n").ok();
        }
    }
    let roots = Roots::without_upstream(root.join("rs-fibmalloc"), root.clone());
    let rep = register::check_surface(&roots, &std::collections::BTreeMap::new()).expect("audit");
    assert!(
        rep.violations > 0,
        "a planted coordinate in a comment escaped the audit"
    );
    assert!(
        rep.violation_sites
            .iter()
            .any(|s| s.starts_with("fibmalloc-core/src/arena.rs:1")),
        "violation site not named: {:?}",
        rep.violation_sites
    );
    std::fs::remove_dir_all(&root).ok();
}

/// A section with one entry used to vanish on a round trip, because `parse_register` closed an entry when the next
/// `###` arrived and grouped it under whatever heading was current *then*. The register document is regenerated from
/// that map by `build`, so the loss was silent: entries and coordinates all survived, only the grouping moved, and
/// the first file's section could disappear. This is the shape of gate failure AGENTS.md section 10 warns about -
/// a screen that stops looking, reporting green.
#[test]
fn selftest_a_single_entry_section_survives_a_render_round_trip_sam() {
    let doc = "<!-- register:begin (generated between the markers by fib-register-sam; edit coordinates, not structure) -->\n\n## fibmalloc-abi/src/lib.rs\n\n### abi-lib-top-1\nsource fibmalloc-abi/src/lib.rs line 73\nmalloc-c.hpp:97\n\n## fibmalloc-core/src/arena.rs\n\n### arena-top-1\nsource fibmalloc-core/src/arena.rs line 1\narena.hpp:23\n\n<!-- register:end -->\n";
    let parsed = register::parse_register(doc);
    assert_eq!(
        parsed
            .get("fibmalloc-abi/src/lib.rs")
            .map(|v| v.len())
            .unwrap_or_default(),
        1,
        "an entry must be grouped under the heading that introduced it"
    );
    let out = register::render_register(doc, &parsed);
    let heads: Vec<&str> = out.lines().filter(|l| l.starts_with("## ")).collect();
    assert_eq!(
        heads,
        vec![
            "## fibmalloc-abi/src/lib.rs",
            "## fibmalloc-core/src/arena.rs"
        ],
        "every section keeps its heading across parse-render, or a build silently re-groups the register"
    );
}

/// The coordinates a migration recorded, in order, as `(target, line, end)`. A range is one coordinate with an
/// end, so the end is part of what the rule is trusted with: `hi` is what capacity is tested against.
fn coords_for_sam(
    text: &str,
    caps: &dyn Fn(&str) -> Option<usize>,
) -> (Vec<(String, u32, Option<u32>)>, register::MigrateReport) {
    let mut reg = std::collections::BTreeMap::new();
    let mut rep = register::MigrateReport::default();
    register::migrate_file_caps(
        "fibmalloc-core/src/arena.rs",
        text,
        &mut reg,
        &mut rep,
        caps,
    );
    let entries: Vec<&Entry> = reg
        .get("fibmalloc-core/src/arena.rs")
        .map(|v| v.iter().collect())
        .unwrap_or_default();
    let coords = entries
        .iter()
        .flat_map(|e| {
            e.coords.iter().map(|c| {
                (
                    c.target.clone().unwrap_or_else(|| "<none>".to_string()),
                    c.line,
                    c.end,
                )
            })
        })
        .collect();
    (coords, rep)
}

/// The defect this rule exists for. `arena.rs` opens by citing `arena.hpp:23-1565`, then cites
/// `fib_runs.hpp:308` a few lines later, then a bare `:859`. Recency alone inherits `fib_runs.hpp`, which is 322
/// lines long, so the register asserted a coordinate that cannot exist. Capacity says the number can only mean
/// the earlier file, and that is what it must record.
#[test]
fn selftest_a_bare_coordinate_skips_a_file_too_small_for_the_number_sam() {
    let caps = |n: &str| match n {
        "arena.hpp" => Some(1565),
        "fib_runs.hpp" => Some(322),
        _ => None,
    };
    let text = "//! see `arena.hpp:23-1565`\n//! `fib_runs.hpp:308`-`:315` covers it\n//! `:859` declares the gate, `:858` the access\n";
    let (got, rep) = coords_for_sam(text, &caps);
    assert_eq!(
        got,
        vec![
            ("arena.hpp".to_string(), 23, Some(1565)),
            ("fib_runs.hpp".to_string(), 308, Some(315)),
            ("arena.hpp".to_string(), 859, None),
            ("arena.hpp".to_string(), 858, None),
        ],
        "the bare continuation must land on the older file that can hold the line, and the named range must stay put"
    );
    assert_eq!(
        rep.ambiguous_bare, 0,
        "a bare coordinate that resolves against a cited file is not an unanchored one"
    );
}

/// The safety half of the same rule: a bare coordinate that the most recent file *can* hold must not move.
/// Without this, a capacity check could quietly re-point thousands of correct rows at an earlier name.
#[test]
fn selftest_a_bare_coordinate_a_file_can_hold_is_not_moved_sam() {
    let caps = |n: &str| match n {
        "arena.hpp" => Some(1565),
        "fib_runs.hpp" => Some(322),
        _ => None,
    };
    let text = "//! see `arena.hpp:23-1565`\n//! `fib_runs.hpp:308`-`:315` covers it\n//! and `:311` holds the bin\n";
    let (got, _rep) = coords_for_sam(text, &caps);
    assert_eq!(
        got.last(),
        Some(&("fib_runs.hpp".to_string(), 311, None)),
        "311 fits fib_runs.hpp, so recency still wins and the row stays where it was"
    );
}

/// With no capacity data the rule must be the old rule, not a guess. Every synthetic test root and every file
/// outside the three roots reaches this arm, so a green run here is what lets the other assertions mean what they
/// say: they changed behaviour only where a real line count was known.
#[test]
fn selftest_an_invisible_file_behaves_like_the_old_most_recent_rule_sam() {
    let caps = |_n: &str| None;
    let text = "//! see `arena.hpp:23-1565`\n//! `fib_runs.hpp:308`-`:315` covers it\n//! `:859` declares the gate\n";
    let (got, _rep) = coords_for_sam(text, &caps);
    assert_eq!(
        got.last(),
        Some(&("fib_runs.hpp".to_string(), 859, None)),
        "no capacity means no evidence to override recency"
    );
}

/// When no cited file can hold the number the rule keeps the most recent name rather than picking some unrelated
/// file whose capacity happens to be large enough. A wrong-but-plausible target is harder to notice than an
/// impossible one, and the impossible one is already reported by the audit.
#[test]
fn selftest_no_capable_file_keeps_the_most_recent_name_rather_than_inventing_one_sam() {
    let caps = |n: &str| match n {
        "arena.hpp" => Some(100),
        "fib_runs.hpp" => Some(50),
        _ => None,
    };
    let text = "//! see `arena.hpp:90`\n//! `fib_runs.hpp:40` then `:500` follows\n";
    let (got, _rep) = coords_for_sam(text, &caps);
    assert_eq!(
        got.last(),
        Some(&("fib_runs.hpp".to_string(), 500, None)),
        "an over-range bare coordinate must stay attributed to the nearest name, not be re-pointed"
    );
}

#[test]
fn selftest_register_roundtrip_survives_a_regeneration_sam() {
    let mut reg: std::collections::BTreeMap<String, Vec<Entry>> = std::collections::BTreeMap::new();
    reg.insert(
        "fibmalloc-core/src/arena.rs".into(),
        vec![Entry {
            key: "arena-resize-1".into(),
            source_file: "fibmalloc-core/src/arena.rs".into(),
            source_line: 7142,
            coords: vec![
                register::Coord {
                    target: Some("arena.hpp".into()),
                    line: 1185,
                    end: None,
                },
                register::Coord {
                    target: Some("arena.hpp".into()),
                    line: 1195,
                    end: Some(1199),
                },
            ],
            tokens: vec!["resize".into()],
        }],
    );
    let doc = register::render_register("", &reg);
    let back = register::parse_register(&doc);
    let e = &back["fibmalloc-core/src/arena.rs"][0];
    let rendered: Vec<String> = e.coords.iter().map(register::Coord::render).collect();
    assert_eq!(
        rendered,
        vec!["arena.hpp:1185", "arena.hpp:1195-1199"],
        "{rendered:?}"
    );
    assert_eq!(e.source_line, 7142);
    assert_eq!(e.tokens, vec!["resize".to_string()]);
    // Prose outside the markers survives, because the register document is a reviewable record, not only output.
    let edited = format!("Notes I wrote by hand.\n{doc}");
    let doc2 = register::render_register(&edited, &back);
    assert!(
        doc2.starts_with("Notes I wrote by hand."),
        "hand prose was dropped"
    );
}

#[test]
fn selftest_a_moved_tag_is_reanchored_not_dropped_sam() {
    let root = synth_ws_sam("reanchor");
    let core = root.join("rs-fibmalloc/fibmalloc-core/src");
    // Two lines of prose above the tagged line: the tag moved from line 1 to line 3.
    std::fs::write(
        core.join("arena.rs"),
        "// inserted\n// more code\n// Read back at [arena-resize-1].\nfn resize() {}\n",
    )
    .expect("write");
    let roots = Roots::without_upstream(root.join("rs-fibmalloc"), root.clone());
    let mut reg: std::collections::BTreeMap<String, Vec<Entry>> = std::collections::BTreeMap::new();
    reg.insert(
        "fibmalloc-core/src/arena.rs".into(),
        vec![Entry {
            key: "arena-resize-1".into(),
            source_file: "fibmalloc-core/src/arena.rs".into(),
            source_line: 1,
            coords: vec![register::Coord {
                target: Some("arena.hpp".into()),
                line: 1185,
                end: None,
            }],
            tokens: vec![],
        }],
    );
    let (orphans, reanchored) = register::prune(&roots, &mut reg);
    assert_eq!(
        (orphans, reanchored),
        (0, 1),
        "a moved tag must not cost traceability"
    );
    assert_eq!(reg["fibmalloc-core/src/arena.rs"][0].source_line, 3);

    // And a citation deleted from the prose really is an orphan.
    std::fs::write(
        core.join("arena.rs"),
        "// the citation is gone\nfn resize() {}\n",
    )
    .expect("write");
    let mut reg2 = register::parse_register(&register::render_register("", &reg));
    reg2.get_mut("fibmalloc-core/src/arena.rs").unwrap()[0].source_line = 1;
    let (orphans, _) = register::prune(&roots, &mut reg2);
    assert_eq!(
        orphans, 1,
        "a deleted citation must be reported as an orphan"
    );
    assert!(
        reg2.is_empty(),
        "the orphan's file bucket should be dropped with it"
    );
    std::fs::remove_dir_all(&root).ok();
}

fn read_sam(p: &std::path::Path) -> String {
    std::fs::read_to_string(p).expect("read")
}

/// A duplicate key is a duplicate macro_rules! name: a hard compile error in the test build, not a cosmetic
/// clash. The audit has to name it, because cargo check is not something this lane runs per edit.
#[test]
fn selftest_duplicate_register_keys_are_reported_sam() {
    let root = synth_ws_sam("dupkeys");
    let roots = Roots::without_upstream(root.join("rs-fibmalloc"), root.clone());
    let doc = root.join("citation-register-sam/register-sam.md");
    std::fs::create_dir_all(doc.parent().unwrap()).expect("mkdir doc");
    std::fs::write(
        &doc,
        "## fibmalloc-core/src/arena.rs\n\n### arena-top-1\nsource fibmalloc-core/src/arena.rs line 3\narena.hpp:1\n\n### arena-top-1\nsource fibmalloc-core/src/arena.rs line 4\narena.hpp:2\n",
    )
    .expect("write doc");
    let rep = register::check_surface(&roots, &register::load_register(&roots)).expect("audit");
    assert_eq!(
        rep.duplicate_keys,
        vec!["arena-top-1".to_string()],
        "a duplicated key must be named by the audit, not left to rustc"
    );
    std::fs::remove_dir_all(&root).ok();
}

/// The bug that made 776 duplicate macros: migrate appends to a register that already holds keys, so a counter
/// that starts at zero re-allocates arena-top-1 for a second site. Two migrations must not collide.
#[test]
fn selftest_remigration_does_not_reallocate_a_live_key_sam() {
    let root = synth_ws_sam("reseq");
    let core = root.join("rs-fibmalloc/fibmalloc-core/src");
    let src = "// arena.hpp:1185 the first\n// arena.hpp:1190 the second\nfn resize() {}\n";
    std::fs::write(core.join("arena.rs"), src).expect("write");
    let roots = Roots::without_upstream(root.join("rs-fibmalloc"), root.clone());
    let path = core.join("arena.rs");
    let mut reg = register::load_register(&roots);
    let mut r1 = register::MigrateReport::default();
    register::migrate_file(
        "fibmalloc-core/src/arena.rs",
        &read_sam(&path),
        &mut reg,
        &mut r1,
    );
    // Restore the coordinates so the second run sees them against a register that already has keys.
    std::fs::write(&path, src).expect("rewrite");
    let mut r2 = register::MigrateReport::default();
    register::migrate_file(
        "fibmalloc-core/src/arena.rs",
        &read_sam(&path),
        &mut reg,
        &mut r2,
    );
    let rep = register::check_surface(&roots, &reg).expect("audit");
    assert!(
        rep.duplicate_keys.is_empty(),
        "the second migration re-allocated keys {:?}",
        rep.duplicate_keys
    );
    assert!(
        rep.entries >= 2,
        "both sites stay recorded, got {}",
        rep.entries
    );
    std::fs::remove_dir_all(&root).ok();
}
