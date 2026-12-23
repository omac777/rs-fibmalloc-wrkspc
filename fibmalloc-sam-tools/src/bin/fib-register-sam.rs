//! `fib-register-sam` is the CLI for the citation register: migrate a file's coordinates out of its comments into
//! the register document, build the register and the generated test-only macro file from it, audit the surface, and
//! clean orphans. Nothing else writes the register or the macro file.
//!
//! Usage:
//!   fib-register-sam migrate [path ...]   default: the whole API surface
//!   fib-register-sam build                regenerate the register document and the macro file
//!   fib-register-sam check                report: violations, orphans, out-of-sync macro
//!   fib-register-sam clean                drop register entries whose citation left the prose
//!   fib-register-sam attach               attach the test-only module declaration to the core library
//!   fib-register-sam detach               remove the module declaration and the macro file
//!
//! Exit codes: 0 clean, 1 violations found, 2 bad usage or unreadable tree.

use fibmalloc_sam_tools::register::{self, Roots};
use std::process::ExitCode;

fn main() -> ExitCode {
    let roots = match Roots::discover() {
        Some(r) => r,
        None => {
            eprintln!("error: cannot locate the workspace root; set FIBMALLOC_WORKSPACE");
            return ExitCode::from(2);
        }
    };
    let mut argv = std::env::args().skip(1);
    let verb = match argv.next() {
        Some(v) => v,
        None => {
            eprintln!(
                "usage: fib-register-sam <migrate|build|check|clean|reset|attach|detach> [path ...]"
            );
            return ExitCode::from(2);
        }
    };
    let paths: Vec<String> = argv.collect();
    let rep = match verb.as_str() {
        "reset" => match register::reset_artefacts(&roots, paths.iter().any(|p| p == "--force")) {
            Ok(register::ResetOutcome::Reset(n)) => {
                println!("reset: entries_removed={n} register emptied, macros and attach removed");
                return ExitCode::SUCCESS;
            }
            Ok(register::ResetOutcome::Refused(n)) => {
                eprintln!("error: reset refused: {n} entries are still referenced by the sources");
                eprintln!(
                    "       the sources must be restored first, or pass --force and accept the record is gone"
                );
                return ExitCode::from(3);
            }
            Err(e) => {
                eprintln!("error: reset: {e}");
                return ExitCode::from(2);
            }
        },
        "migrate" => match register::migrate_surface(&roots, &paths) {
            Ok(r) => {
                println!(
                    "migrate: files_read={} files_changed={} lines_rewritten={} coords={} scanned={} skipped_code={} fences_left={} ambiguous_bare={} ignored_lines={} line_count_stable={}",
                    r.files_read,
                    r.migrate.files,
                    r.migrate.lines_rewritten,
                    r.migrate.coords,
                    r.migrate.lines_scanned,
                    r.migrate.code_lines_skipped,
                    r.migrate.fenced_left,
                    r.migrate.ambiguous_bare,
                    r.migrate.ignored_lines,
                    r.line_count_stable
                );
                r
            }
            Err(e) => {
                eprintln!("error: migrate: {e}");
                return ExitCode::from(2);
            }
        },
        "build" => match register::build(&roots) {
            Ok(r) => {
                println!(
                    "build: entries={} coords={} violations={} left={} macro_in_sync={} attached={} backticks={} coordinate_lines={}",
                    r.entries,
                    r.coords,
                    r.violations,
                    r.left,
                    r.macro_in_sync,
                    r.attached,
                    r.macro_backticks,
                    r.macro_coordinate_lines
                );
                r
            }
            Err(e) => {
                eprintln!("error: build: {e}");
                return ExitCode::from(2);
            }
        },
        "clean" => match register::clean(&roots) {
            Ok((r, _)) => {
                println!(
                    "clean: orphans={} reanchored={} entries={} coords={}",
                    r.orphans, r.reanchored, r.entries, r.coords
                );
                r
            }
            Err(e) => {
                eprintln!("error: clean: {e}");
                return ExitCode::from(2);
            }
        },
        "check" => {
            let reg = register::load_register(&roots);
            match register::check_surface(&roots, &reg) {
                Ok(r) => {
                    println!(
                        "check: files_read={} missing_files={} entries={} coords={} violations={} left={} macro_in_sync={} attached={} backticks={} coordinate_lines={} coord_out_of_range={} coord_anchor_miss={} coord_unresolved={} coord_unverified={} coord_verified={} register_backticks={}",
                        r.files_read,
                        r.missing_files.len(),
                        r.entries,
                        r.coords,
                        r.violations,
                        r.left,
                        r.macro_in_sync,
                        r.attached,
                        r.macro_backticks,
                        r.macro_coordinate_lines,
                        r.coord_out_of_range.len(),
                        r.coord_anchor_miss,
                        r.coord_unresolved,
                        r.coord_unverified,
                        r.coord_verified,
                        r.register_backticks
                    );
                    r
                }
                Err(e) => {
                    eprintln!("error: check: {e}");
                    return ExitCode::from(2);
                }
            }
        }
        "attach" => match register::attach(&roots) {
            Ok(changed) => {
                println!(
                    "attach: {}",
                    if changed { "added" } else { "already present" }
                );
                return ExitCode::SUCCESS;
            }
            Err(e) => {
                eprintln!("error: attach: {e}");
                return ExitCode::from(2);
            }
        },
        "detach" => {
            match register::detach_core(&roots) {
                Ok(changed) => println!(
                    "detach: core module {}",
                    if changed { "removed" } else { "absent" }
                ),
                Err(e) => {
                    eprintln!("error: detach: {e}");
                    return ExitCode::from(2);
                }
            }
            match register::detach_artefacts(&roots) {
                Ok(n) => println!("detach: removed {n} artefact(s)"),
                Err(e) => {
                    eprintln!("error: detach: {e}");
                    return ExitCode::from(2);
                }
            }
            return ExitCode::SUCCESS;
        }
        other => {
            eprintln!("error: unknown verb {other}");
            return ExitCode::from(2);
        }
    };

    // Name the sites, not just the count: fourteen violations among thousands of comment lines is not findable
    // from a number, and an unfindable finding is the one that stays in the tree.
    for f in &rep.missing_files {
        println!("missing {f}");
    }
    for site in &rep.violation_sites {
        println!("violation {site}");
    }
    for k in &rep.duplicate_keys {
        println!("duplicate key {k}");
    }
    // A register coordinate that points past the end of a file it can find is the failure mode the register
    // exists to prevent: a citation that reads as checked because the gate that used to check it now skips the
    // register by design. Named per site, and fatal.
    for c in &rep.coord_out_of_range {
        println!("coord out of range {c}");
    }
    if rep.coord_unresolved > 0 {
        // Advisory, matching the screens: a bare coordinate with no file to inherit was their `Unanchored`
        // verdict, which was soft (every capture row reads unanchored=0 because a plain name mention supplied the
        // anchor at the time). Printed so the count cannot drift upward unnoticed.
        println!(
            "coord unanchored {} (bare coordinate with no file to inherit; soft, as in the screens)",
            rep.coord_unresolved
        );
    }
    if rep.register_backticks > 0 {
        println!(
            "register backticks: {} (the register must carry none)",
            rep.register_backticks
        );
    }
    if rep.coord_anchor_miss > 0 {
        // Soft, and the largest bucket: the target the prose named is too short but another file the same document
        // cites holds the number, so the coordinate is real and only its attribution is a guess. The retired
        // screens graded this ANCHOR_MISS and never failed on it (measured: arena.rs recorded anchor_miss=340
        // with range_fail=0; the port reproduces it per site, e.g. a coordinate past the end of a short file
        // resolves instead to a sibling file big enough to hold that line, so the screen reports ANCHOR_MISS
        // rather than OUT_OF_RANGE). Verified against that source file by running
        // fib-bare-sam --show on HEAD's arena.rs.
        println!(
            "coord anchor miss {} (line exists in another file the same document cites; soft, as ANCHOR_MISS was)",
            rep.coord_anchor_miss
        );
    }
    if rep.coord_unverified > 0 {
        // Not fatal: an upstream C++ header is legitimately absent from this checkout. Visible so a reader knows
        // how much of the register the coordinate check could actually reach.
        println!(
            "coord unverified {} (target file absent from these roots)",
            rep.coord_unverified
        );
    }
    // Leftovers with their text: the count of what a rewrite declined to touch is useless without the line,
    // because a trailing comment, a plain string, and a panic matcher need three different decisions.
    if std::env::var_os("FIBMALLOC_REGISTER_SITES").is_some() {
        for site in &rep.left_sites {
            println!("left {site}");
        }
    }
    let failed = rep.violations > 0
        || !rep.macro_in_sync
        || !rep.attached
        || rep.macro_backticks > 0
        || rep.macro_coordinate_lines > 0
        || !rep.duplicate_keys.is_empty()
        || !rep.missing_files.is_empty()
        || !rep.line_count_stable
        || !rep.coord_out_of_range.is_empty()
        || rep.register_backticks > 0;
    if failed {
        ExitCode::from(1)
    } else {
        ExitCode::SUCCESS
    }
}
