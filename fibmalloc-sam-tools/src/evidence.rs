//! Committed sweep reports: unique timestamped names, and a reader that can only select a real sweep.
//!
//! Every sweep in this crate writes a report to `evidence-sam/` so a dashboard claim can be re-derived from an
//! artifact instead of from prose. Two properties matter, and they are easy to get wrong in opposite directions:
//!
//! 1. **A run must never overwrite an earlier run.** Two workers sweeping in parallel, or one worker re-running
//!    a round after correcting a label, must leave both artifacts. A rerun that destroys the prior report makes a
//!    corrected label indistinguishable from a quiet edit of history.
//! 2. **A reader must never select a file that is not a sweep report.** Reports kept for the record can carry a
//!    label, as `batch-core-PRE-20261225-230221.txt` does. Those are evidence of what was superseded, not the
//!    evidence that closes a row, so selection requires the exact unlabelled shape.
//!
//! Property 2 is the load-bearing one. A checker that reads a bare `<round>.txt` while the sweep writes
//! `<round>-<stamp>.txt` does not fail: it finds the legacy file left behind from an older run and goes **green
//! on stale data**. That is worse than a missing-file failure, which at least says nothing was measured.
//!
//! The row 13 tier hand-rolls these four helpers (`tests/mutate_batch_sam.rs`), and each of the eight other
//! tiers duplicates them, because integration test targets cannot share a module. This is the version new
//! families use. It differs from the batch copy in two deliberate ways:
//!
//! - The stamp is checked against its exact length, not merely "at least 15", so a file with trailing junk
//!   cannot sort as if it were the newest sweep.
//! - Writes go through [`write_unique`], which uses `create_new` and retries on a same-second collision, so two
//!   runs cannot race into one name. The batch version's plain `fs::write` would silently truncate.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

/// The one-second-resolution UTC stamp used in evidence names: `YYYYMMDD-HHMMSS`.
///
/// Zero padded on every field, which is what makes plain string comparison chronological, so "newest" is a
/// `max` on the name rather than a parse of the date. Derived from the system clock with no external crate;
/// days-since-epoch is split into year/month/day with Howard Hinnant's `civil_from_days`, which shifts the epoch
/// to 0000-03-01 so the leap day falls at the end of the year.
pub fn utc_stamp() -> String {
    civil_from_secs(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs() as i64)
            .unwrap_or(0),
    )
}

/// The stamp arithmetic, split out so a test can pin the calendar without racing the clock.
fn civil_from_secs(secs: i64) -> String {
    let days = secs.div_euclid(86_400);
    let sod = secs.rem_euclid(86_400);
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = z - era * 146_097; // [0, 146096]
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_095) / 365; // [0, 399]
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100); // [0, 365]
    let mp = (5 * doy + 2) / 153; // [0, 11], March = 0
    let d = doy - (153 * mp + 2) / 5 + 1; // [1, 31]
    let m = if mp < 10 { mp + 3 } else { mp - 9 }; // [1, 12]
    let y = if m <= 2 { y + 1 } else { y };
    let (h, mi, s) = (sod / 3600, (sod / 60) % 60, sod % 60);
    format!("{y:04}{m:02}{d:02}-{h:02}{mi:02}{s:02}")
}

/// True for a bare sweep stamp: exactly `YYYYMMDD-HHMMSS`.
///
/// Exact length, not a prefix test, so `20261226-010203Z` and `20261226-01020` are both rejected. A labelled
/// run has letters where digits are required, which is precisely why it can sit in the directory for the record
/// without ever being mistaken for the sweep that closes a row.
pub fn is_sweep_stamp(stamp: &str) -> bool {
    let b = stamp.as_bytes();
    b.len() == 15
        && b[..8].iter().all(u8::is_ascii_digit)
        && b[8] == b'-'
        && b[9..].iter().all(u8::is_ascii_digit)
}

/// The directory a tier's reports live in, resolved from the crate source so the test binary's working
/// directory does not matter.
pub fn evidence_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("evidence-sam")
}

/// The name a run of `round` writes: `<round>-<stamp>.txt`.
pub fn report_name(round: &str, stamp: &str) -> String {
    assert!(!round.is_empty(), "a round name cannot be empty");
    assert!(
        !round.contains('/') && !round.contains(".txt"),
        "round name {round:?} is not a bare round identifier"
    );
    // A round name ending in '-' would make `round-<stamp>` ambiguous with `round--<stamp>`.
    assert!(
        !round.ends_with('-'),
        "round name {round:?} must not end in a separator"
    );
    // Round names are lower-case and supersession labels are upper-case, and that case split is what makes
    // `round-LABEL-<stamp>` decidable without a registry of label words. Every declared round name already
    // satisfies this (checked by `every_declared_round_name_is_legal_for_this_scheme_sam`); enforcing it here
    // keeps a future `core-PRE` round from adopting the pre-correction reports it is meant to ignore.
    assert!(
        round.bytes().all(|b| !b.is_ascii_uppercase()),
        "round name {round:?} must be lower-case, since upper case marks a superseded labelled run"
    );
    assert!(is_sweep_stamp(stamp), "bad stamp {stamp:?}");
    format!("{round}-{stamp}.txt")
}

/// The path a run of `round` writes.
pub fn report_path(dir: &Path, round: &str, stamp: &str) -> PathBuf {
    dir.join(report_name(round, stamp))
}

/// The newest report for `round`, or `None` if there is no unlabelled timestamped file.
///
/// Selection is per-round and prefix-exact: for round `core`, a file named `core-matrix-20261226-010203.txt`
/// is not a candidate, because after stripping `core-` the remainder starts with letters rather than the eight
/// digits a stamp requires. Round names that are prefixes of each other therefore cannot read one another's
/// evidence.
pub fn newest_report(dir: &Path, round: &str) -> Option<PathBuf> {
    let prefix = format!("{round}-");
    let mut best: Option<String> = None;
    if let Ok(rd) = std::fs::read_dir(dir) {
        for entry in rd.flatten() {
            let name = entry.file_name().to_string_lossy().into_owned();
            let Some(rest) = name.strip_suffix(".txt") else {
                continue;
            };
            let Some(stamp) = rest.strip_prefix(prefix.as_str()) else {
                continue;
            };
            if !is_sweep_stamp(stamp) {
                continue;
            }
            if !entry.path().is_file() {
                continue;
            }
            if best.as_ref().is_none_or(|b| name.as_str() > b.as_str()) {
                best = Some(name);
            }
        }
    }
    best.map(|name| dir.join(name))
}

/// True if `name` is the file a sweep of `round` would write: exactly `<round>-<sweep stamp>.txt`.
///
/// This is the decomposition half of [`report_name`], and it exists so a checker can state the shape it
/// expects once instead of re-spelling the prefix strip, the `.txt` strip and the digit test. Those three
/// steps hand-rolled per tier is how two tiers ended up disagreeing about what a report file is: one
/// required exactly fifteen characters, the other accepted any run of digits and dashes. A name this
/// rejects cannot be selected by [`newest_report`], so a gate built on it agrees with the picker.
///
/// Exact about the round: `core-20260101-000000.txt` does not match round `co`, because the separator has
/// to sit where the round name ends.
pub fn matches_report_name(name: &str, round: &str) -> bool {
    let Some(rest) = name.strip_suffix(".txt") else {
        return false;
    };
    let Some(stamp) = rest.strip_prefix(format!("{round}-").as_str()) else {
        return false;
    };
    is_sweep_stamp(stamp)
}

/// True if `name` is the file a labelled, deliberately-superseded run would write: `<round>-<LABEL>-<stamp>.txt`.
///
/// The labelled sibling of [`matches_report_name`], and it deliberately shares its stamp rule: the label sits
/// where a digit is required, so a labelled file can never satisfy the unlabelled shape and no checker selects
/// it as the sweep that closes a row. A gate that wants a labelled run asks for it by name, which is the only
/// way `batch-core-FULLBATTERY-...` stays reachable while staying unselectable by default.
///
/// The stamp must be exactly `YYYYMMDD-HHMMSS`. A hand-rolled filter for the same family used to accept any
/// run of digits and dashes, so `batch-core-FULLBATTERY-1234.txt` would have been read as a recorded battery
/// run by the gate that built its own test and rejected by the one that shares this.
pub fn matches_labelled_name(name: &str, round: &str, label: &str) -> bool {
    assert!(
        !label.is_empty()
            && label
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b == b'_' || b == b'-'),
        "label {label:?} must be upper-case so it can never look like a stamp"
    );
    let prefix = format!("{round}-{label}-");
    let Some(rest) = name.strip_suffix(".txt") else {
        return false;
    };
    let Some(stamp) = rest.strip_prefix(prefix.as_str()) else {
        return false;
    };
    is_sweep_stamp(stamp)
}

/// The report a checker should read for `round`.
///
/// Prefers the newest timestamped sweep. The bare `<round>.txt` is a fallback for the legacy families that
/// predate timestamping, and a new family should never produce one: it pins an artifact to a name, so a second
/// run destroys the first.
pub fn resolve_report(dir: &Path, round: &str) -> PathBuf {
    newest_report(dir, round).unwrap_or_else(|| dir.join(format!("{round}.txt")))
}

/// Write a report under a guaranteed-unused name, returning the path actually used.
///
/// `create_new` is the whole mechanism: if the name exists, this is a second run inside the same wall-clock
/// second, so we wait for the clock to move and retry rather than truncate the artifact that is already there.
/// Panics if it cannot get a free name, because a sweep that cannot record its evidence has no business
/// reporting a verdict.
pub fn write_unique(round: &str, text: &str) -> PathBuf {
    write_unique_in(&evidence_dir(), round, text)
}

/// The directory-taking form, so the retry behaviour is testable without writing into the repo.
pub fn write_unique_in(dir: &Path, round: &str, text: &str) -> PathBuf {
    std::fs::create_dir_all(dir).expect("evidence dir");
    // Second-resolution stamps mean two runs inside the same wall-clock second want the same name. Sleeping
    // until the clock moves and retrying keeps both artifacts, which is the whole point; a plain `fs::write`
    // would silently truncate the run that got there first.
    let attempts = 120u32;
    for attempt in 0..attempts {
        let path = report_path(dir, round, &utc_stamp());
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut f) => {
                use std::io::Write;
                f.write_all(text.as_bytes()).expect("evidence written");
                f.flush().expect("evidence flushed");
                return path;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                std::thread::sleep(std::time::Duration::from_millis(250));
                if attempt + 1 == attempts {
                    panic!(
                        "no free evidence name for {round} after {attempts} attempts, last tried {}",
                        path.display()
                    );
                }
            }
            Err(e) => panic!("cannot write {}: {e}", path.display()),
        }
    }
    unreachable!()
}

/// The path a labelled, deliberately-superseded run writes: `<round>-<LABEL>-<stamp>.txt`.
///
/// The label sits where a digit is required, so [`newest_report`] skips it. That is the point: keep the record
/// of a pre-correction sweep without letting any checker select it as the sweep that closes the row.
pub fn labelled_path(dir: &Path, round: &str, label: &str, stamp: &str) -> PathBuf {
    assert!(
        !label.is_empty()
            && label
                .bytes()
                .all(|b| b.is_ascii_uppercase() || b == b'_' || b == b'-'),
        "label {label:?} must be upper-case so it can never look like a stamp"
    );
    dir.join(format!("{round}-{label}-{stamp}.txt"))
}

/// The tree a measurement judged, as header lines.
///
/// Written into a report so a later reader can tie a verdict to the bytes that produced it. Without this, a report
/// swept at one revision is textually indistinguishable from one swept at another, which is the hazard that made
/// rows 1-6 scratch evidence silently stale: the round tables carry line references and anchor strings, so a
/// re-sweep after any edit to the judged source can invalidate a committed verdict, and nothing on disk says
/// which source was judged.
///
/// `root` is the judged checkout (the `rs-fibmalloc` submodule), and its parent is taken as the workspace. `files`
/// are paths relative to `root`, and each is content-addressed with `git hash-object` rather than a hand-rolled
/// digest: the engine already stores pre-edit bytes, and this gives a stable id with no new dependency. A missing
/// git or unreadable file records `unknown` rather than failing the sweep, because losing the measurement is
/// worse than a header that admits it could not be completed.
pub fn tree_identity(root: &Path, files: &[&str]) -> String {
    let mut s = String::new();
    s.push_str(&format!("tree: submodule {}\n", rev(root)));
    let workspace = root
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| root.to_path_buf());
    s.push_str(&format!("tree: workspace {}\n", rev(&workspace)));
    for f in files {
        s.push_str(&format!("source: {f} git {}\n", source_hash(root, f)));
    }
    s
}

/// `HEAD` of `dir`, or `unknown`.
pub fn rev(dir: &Path) -> String {
    std::process::Command::new("git")
        .args(["-C", dir.to_string_lossy().as_ref(), "rev-parse", "HEAD"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_else(|| "unknown".to_string())
}

/// The content id of `path` (relative to `root`) as it stands right now.
pub fn source_hash(root: &Path, path: &str) -> String {
    use std::io::Write;
    let text = std::fs::read(root.join(path)).unwrap_or_default();
    let mut child = std::process::Command::new("git")
        .args(["-C", root.to_string_lossy().as_ref(), "hash-object", "--stdin"])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn();
    match child {
        Ok(mut c) => {
            let _ = c.stdin.as_mut().map(|i| i.write_all(&text));
            c.wait_with_output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_else(|| "unknown".to_string())
        }
        Err(_) => "unknown".to_string(),
    }
}

/// The identity lines of a report: whether a submodule rev was recorded, and path -> recorded hash.
pub fn parse_identity(text: &str) -> (bool, BTreeMap<String, String>) {
    let mut have_rev = false;
    let mut sources = BTreeMap::new();
    for l in text.lines() {
        if let Some(rest) = l.strip_prefix("tree: submodule ") {
            if !rest.trim().is_empty() && rest.trim() != "unknown" {
                have_rev = true;
            }
        } else if let Some(rest) = l.strip_prefix("source: ") {
            // `source: <path> git <hash>`: paths in this repo have no spaces, so take the first and last field.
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

/// Write a labelled, deliberately-superseded run and return the path used.
///
/// The companion to [`labelled_path`], and it exists for the same reason [`write_unique`] does: a tier that builds
/// the name and then calls `fs::write` can truncate a second labelled run that landed in the same wall-clock
/// second, which is exactly the artifact a reader consults to see what a pre-correction sweep claimed. The label
/// still keeps the file out of [`newest_report`]'s selection.
pub fn write_labelled(dir: &Path, round: &str, label: &str, text: &str) -> PathBuf {
    std::fs::create_dir_all(dir).expect("evidence dir");
    // Retries on collision exactly like the unlabelled writer. Two labelled runs in one second are unlikely but
    // not impossible (a re-measure loop, a retried control), and the cost of a collision is destroying the only
    // record of a superseded finding, which is the artifact this naming scheme exists to preserve.
    let attempts = 120u32;
    for attempt in 0..attempts {
        let path = labelled_path(dir, round, label, &utc_stamp());
        match std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
        {
            Ok(mut f) => {
                use std::io::Write;
                f.write_all(text.as_bytes()).expect("labelled evidence written");
                f.flush().expect("labelled evidence flushed");
                return path;
            }
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {
                std::thread::sleep(std::time::Duration::from_millis(250));
                if attempt + 1 == attempts {
                    panic!(
                        "no free labelled evidence name for {round} under {label} after {attempts} attempts, \
                         last tried {}",
                        path.display()
                    );
                }
            }
            Err(e) => panic!("cannot write {}: {e}", path.display()),
        }
    }
    unreachable!()
}

#[cfg(test)]
mod evidence_test {
    use super::*;

    /// Scratch dir per test, marked so it is obviously mine, and removed at the end of the cell.
    fn scratch(tag: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!(
            "fibmalloc-evidence-sam-{tag}-{}-{}",
            std::process::id(),
            utc_stamp()
        ));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).expect("scratch");
        d
    }

    #[test]
    fn stamp_shape_and_length_boundaries_sam() {
        assert!(is_sweep_stamp("20261226-010203"));
        // One digit short, one digit long, wrong separator, and letters in a digit field.
        assert!(!is_sweep_stamp("20261226-01020"));
        assert!(!is_sweep_stamp("20261226-0102030"));
        assert!(!is_sweep_stamp("20261226_010203"));
        assert!(!is_sweep_stamp("20261226-01020P"));
        assert!(!is_sweep_stamp("PRE-20261226-010203"));
    }

    #[test]
    fn utc_stamp_is_self_consistent_sam() {
        let a = utc_stamp();
        let b = utc_stamp();
        assert!(is_sweep_stamp(&a), "utc_stamp() produced {a:?}");
        assert!(a.starts_with("20"), "expected a modern year in {a:?}");
        assert!(a <= b, "stamps must not run backwards: {a:?} then {b:?}");
    }

    #[test]
    fn calendar_pins_the_epoch_and_both_century_edges_sam() {
        // 1970-01-01T00:00:00Z, and two dates whose arithmetic exercises the leap-year and century rules.
        assert_eq!(civil_from_secs(0), "19700101-000000");
        assert_eq!(civil_from_secs(1_700_000_000), "20231114-221320");
        // 2024-02-29T12:00:00Z is 19782 days from the epoch (verified against `date -u`), plus 43200 seconds.
        assert_eq!(civil_from_secs(19782 * 86_400 + 43_200), "20240229-120000");
        // Negative side, because div_euclid/rem_euclid must agree with the era shift.
        assert_eq!(civil_from_secs(-1), "19691231-235959");
    }

    #[test]
    fn matches_helpers_agree_with_the_constructors_sam() {
        let d = scratch("agree");
        let round = "galloc-core";
        let stamp = "20260101-000000";
        let plain = std::fs::read_to_string(report_path(&d, round, stamp)).is_err();
        assert!(plain, "the constructor must not create the file as a side effect");
        let name = report_name(round, stamp);
        assert!(
            matches_report_name(&name, round),
            "{name}: a name this module writes must be a name this module recognises"
        );
        assert!(
            !matches_labelled_name(&name, round, "PRE"),
            "{name}: an unlabelled sweep name must not satisfy the labelled rule"
        );
        let lab = labelled_path(&d, round, "PRE", stamp)
            .file_name()
            .unwrap()
            .to_string_lossy()
            .into_owned();
        assert!(
            matches_labelled_name(&lab, round, "PRE"),
            "{lab}: a labelled name this module builds must match the labelled rule"
        );
        assert!(
            !matches_report_name(&lab, round),
            "{lab}: a labelled run must never be selectable as the sweep that closes a row"
        );

        // The boundary that separated two tiers from the rest. Both used to accept a stamp longer than
        // YYYYMMDD-HHMMSS, so each selected a file no other checker could see.
        assert!(!matches_report_name("galloc-core-20260101-0000000.txt", round));
        assert!(!matches_report_name("galloc-core-20260101-000000Z.txt", round));
        assert!(!matches_report_name("galloc-core-20260101000000.txt", round));
        // And the labelled gate used to accept any run of digits and dashes with no length bound at all.
        assert!(!matches_labelled_name("galloc-core-PRE-1234.txt", round, "PRE"));
        assert!(!matches_labelled_name("galloc-core-PRE-20260101-00.txt", round, "PRE"));
        // Prefix-exact on the round: a shorter round name must not claim a longer one's file.
        assert!(!matches_report_name(&name, "galloc"));
        assert!(!matches_labelled_name(&lab, "galloc", "PRE"));
        // The label is checked the same way `labelled_path` checks it, so a lower-case label (which would
        // collide with the stamp shape) cannot be requested by a gate.
        let err = std::panic::catch_unwind(|| matches_labelled_name(&lab, round, "pre"));
        assert!(err.is_err(), "a lower-case label must be rejected, not silently unmatched");
        let _ = std::fs::remove_dir_all(&d);
    }

    /// Evidence naming has exactly one implementation. This is the check for the user's rule that no tier may
    /// take a different approach anywhere, and it is deliberately structural rather than a count of files:
    /// the day a tier re-rolls its own stamp arithmetic or its own directory scan, this fails at the moment the
    /// divergence is written, instead of after two gates have disagreeing answers about which report closes a
    /// row. Three tiers each carried a copy of the same scan once, and the copies drifted in the shape test,
    /// which is the failure this prevents.
    ///
    /// Banned are the *implementations* (`fn utc_stamp`, `fn newest_report`, the digit scan) and not the
    /// thin per-tier wrappers that delegate: `fn evidence_path(rnd) { resolve_report(..) }` is allowed and
    /// encouraged, since it keeps call sites unchanged while the rule lives in one place.
    #[test]
    fn no_tier_reimplements_evidence_naming_sam() {
        let tests_dir = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
        let entries: Vec<PathBuf> = std::fs::read_dir(&tests_dir)
            .expect("tests dir")
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.file_name()
                    .is_some_and(|n| n.to_string_lossy().starts_with("mutate_"))
            })
            .collect();
        assert!(
            entries.len() >= 10,
            "expected the sweep tiers to be present, found {}",
            entries.len()
        );
        // A local copy of an algorithm that already lives here. Signatures, not prose, so a comment
        // explaining the history of the divergence cannot trip this cell.
        let banned = [
            "fn utc_stamp(",
            "fn civil_from",
            "fn is_sweep_stamp(",
            "fn newest_report(",
            "fn report_name(",
            "fn evidence_write_path(",
            "fn matches_report_name(",
            "fn matches_labelled_name(",
            "fn labelled_path(",
            "fn tree_identity(",
            "fn parse_identity(",
            "fn source_hash(",
        ];
        for path in &entries {
            let src = std::fs::read_to_string(path).expect("tier source readable");
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            for b in banned {
                assert!(
                    !src.contains(b),
                    "{name} defines {b:?}, which is the shared module's job; a second copy drifts \
                     (three tiers disagreed about stamp length for a while) - call \
                     `evidence::{}` instead",
                    b.trim_start_matches("fn ").split('(').next().unwrap()
                );
            }
            // A tier must not build an evidence path or split a report name by hand, even if it never names
            // a helper after the shared one. Before this commit every one of these appeared in a tier: the
            // hand-rolled directory join, the literal `.txt` concatenation, the suffix strip, and the digit
            // scan, each paired with a subtly different shape rule. These patterns are chosen to have no
            // false positive: `report_name(` is deliberately NOT banned, because `matches_report_name(` and
            // `evidence::report_name(` are the delegating calls this rule asks for, and banning the bare
            // token would fail the very code that complies.
            for b in [
                "join(\"evidence-sam\")",
                "strip_suffix(\".txt\")",
                "}.txt",
                "is_ascii_digit",
            ] {
                assert!(
                    !src.contains(b),
                    "{name} contains {b:?} outside the shared module; evidence names are built, \
                     resolved, and recognised in one place (`fibmalloc_sam_tools::evidence`), and a \
                     local copy of the shape test is what let three tiers disagree about which files \
                     count as a sweep report"
                );
            }
        }
        // Every tier that records a sweep writes through the collision-safe open, so no artifact is ever
        // truncated by a second run in the same second. Derived from the sources rather than listed: a new
        // tier that writes evidence is covered the day it appears, and one that stops writing is not
        // asserted about.
        for path in &entries {
            let src = std::fs::read_to_string(path).expect("tier source readable");
            let name = path.file_name().unwrap().to_string_lossy().into_owned();
            if !src.contains("fn write_evidence") {
                continue;
            }
            assert!(
                src.contains("write_unique("),
                "{name} defines write_evidence but never calls `evidence::write_unique`, so it can \
                 truncate a concurrent or same-second run's report"
            );
            assert!(
                !src.contains("fs::write("),
                "{name} still truncates with a plain fs::write into the evidence directory"
            );
        }
    }

    #[test]
    fn newest_selects_max_stamp_and_ignores_labelled_runs_sam() {
        let d = scratch("newest");
        for name in [
            "core-20261225-010203.txt",
            "core-20261226-010203.txt",
            "core-20261224-235959.txt",
        ] {
            std::fs::write(d.join(name), "old").unwrap();
        }
        // A labelled run, an over-long stamp, a legacy bare name, and a sibling round's file.
        std::fs::write(d.join("core-PRE-20261227-010203.txt"), "pre").unwrap();
        std::fs::write(d.join("core-20261227-010203Z.txt"), "junk").unwrap();
        std::fs::write(d.join("core.txt"), "legacy").unwrap();
        std::fs::write(d.join("matrix-20261228-010203.txt"), "other").unwrap();

        let got = newest_report(&d, "core").expect("a timestamped report must be found");
        assert_eq!(
            got.file_name().unwrap().to_str().unwrap(),
            "core-20261226-010203.txt"
        );
        // The newest real sweep wins over the labelled and malformed files, which sort later.
        assert_eq!(
            resolve_report(&d, "core"),
            got,
            "a labelled or malformed name must never be what a checker reads"
        );
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn bare_name_is_the_fallback_when_nothing_is_stamped_sam() {
        let d = scratch("fallback");
        std::fs::write(d.join("usage-abi.txt"), "legacy").unwrap();
        assert_eq!(
            resolve_report(&d, "usage-abi"),
            d.join("usage-abi.txt"),
            "the five older families must keep resolving"
        );
        assert!(newest_report(&d, "usage-abi").is_none());
        // Nothing at all: a path that does not exist, so the caller's read fails with a useful message.
        let missing = resolve_report(&d, "no-such-round");
        assert!(
            !missing.exists(),
            "an absent round must resolve to an unreadable path, not to another round's file"
        );
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn prefix_related_round_names_cannot_read_each_other_sam() {
        // The shape check is what stops round "core" from selecting "core-matrix-<stamp>.txt".
        let d = scratch("prefix");
        std::fs::write(d.join("core-matrix-20261226-010203.txt"), "sibling").unwrap();
        assert!(
            newest_report(&d, "core").is_none(),
            "round `core` must not adopt a sibling round's report"
        );
        assert_eq!(
            newest_report(&d, "core-matrix"),
            Some(d.join("core-matrix-20261226-010203.txt"))
        );
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn two_runs_never_share_a_file_and_the_first_survives_sam() {
        let d = scratch("unique");
        let p1 = write_unique_in(&d, "galloc-core", "first");
        let body1 = std::fs::read_to_string(&p1).unwrap();
        // Same round, immediately again: the second run must land on a different name, and the first report must
        // still be there byte-for-byte. This is the property a fixed name cannot give.
        let p2 = write_unique_in(&d, "galloc-core", "second");
        assert_ne!(
            p1, p2,
            "a rerun must not overwrite the report it is checking"
        );
        assert_eq!(
            std::fs::read_to_string(&p1).unwrap(),
            body1,
            "first report was clobbered"
        );
        assert_eq!(std::fs::read_to_string(&p2).unwrap(), "second");
        // And the checker now reads the newer one.
        assert_eq!(newest_report(&d, "galloc-core"), Some(p2));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn parallel_writers_from_two_threads_get_distinct_names_sam() {
        // Two workers sweeping the same round concurrently is the case the owner asked about. Threads rather
        // than processes because the property under test is name allocation, not process isolation.
        let d = scratch("parallel");
        let dir = d.clone();
        let handles: Vec<_> = (0..4)
            .map(|i| {
                let dir = dir.clone();
                std::thread::spawn(move || {
                    write_unique_in(&dir, "libc-abi", &format!("worker {i}"))
                })
            })
            .collect();
        let paths: Vec<PathBuf> = handles.into_iter().map(|h| h.join().unwrap()).collect();
        let uniq: std::collections::BTreeSet<&PathBuf> = paths.iter().collect();
        assert_eq!(
            uniq.len(),
            4,
            "four writers produced a shared name: {paths:?}"
        );
        assert!(newest_report(&d, "libc-abi").is_some());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn report_names_and_paths_are_consistent_sam() {
        let d = Path::new("/nonexistent-sam");
        assert_eq!(
            report_path(d, "align-abi", "20261226-010203"),
            d.join("align-abi-20261226-010203.txt")
        );
        assert_eq!(
            report_name("align-abi", "20261226-010203"),
            "align-abi-20261226-010203.txt"
        );
    }

    #[test]
    fn labelled_runs_keep_the_record_but_stay_unselectable_sam() {
        let d = scratch("labelled");
        let real = write_unique_in(&d, "batch-core", "measured");
        let pre = labelled_path(&d, "batch-core", "PRE", "20990101-000000");
        std::fs::write(&pre, "superseded").unwrap();
        // The labelled file is far "newer" by name, and must still lose to the real sweep.
        assert_eq!(newest_report(&d, "batch-core"), Some(real));
        assert!(pre.exists(), "the superseded record must survive on disk");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn identity_lines_survive_a_write_and_round_trip_sam() {
        let d = scratch("identity");
        // The submodule checkout is the judged tree for every tier, so identity must resolve inside it rather than
        // against the sam-tools crate that asks.
        let root = repo_root_for_test();
        let files: Vec<&str> = vec!["fibmalloc/src/lib.rs"];
        let header = tree_identity(&root, &files);
        let text = format!("round: probe\n{header}verdict\tx\tSURVIVED\ty\n");
        let body = write_unique_in(&d, "probe", &text);
        let read = std::fs::read_to_string(&body).unwrap();
        let (have_rev, sources) = parse_identity(&read);
        assert!(have_rev, "a report written through the shared header lost its revision");
        // A recorded content id must equal the file's current one, or the gate would reject its own reports.
        let want = source_hash(&root, files[0]);
        assert_ne!(want, "unknown", "git hash-object could not be run in this environment");
        assert_eq!(
            sources.get(files[0]),
            Some(&want),
            "identity did not round-trip through a written report"
        );
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_report_with_no_identity_lines_is_reported_as_such_sam() {
        // A gate that treats a missing revision as "nothing to check" is the bug this guards, not a design: the
        // pre-identity reports must fail closed so no tier can quietly drop the header.
        let (have_rev, sources) = parse_identity("round: probe\nverdict\tx\tSURVIVED\ty\n");
        assert!(!have_rev);
        assert!(sources.is_empty());
        let (unknown, _) = parse_identity("tree: submodule unknown\n");
        assert!(!unknown, "'unknown' is a failed lookup, not a revision");
    }

    /// The tree the tiers judge. Duplicated rather than imported from the engine because `evidence` must not
    /// depend on `mutate`.
    fn repo_root_for_test() -> std::path::PathBuf {
        let manifest = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let sibling = manifest.join("..").join("rs-fibmalloc");
        sibling.canonicalize().unwrap_or(sibling)
    }

    #[test]
    fn a_labelled_write_keeps_both_runs_and_stays_unselectable_sam() {
        let d = scratch("labelwrite");
        let sweep = write_unique_in(&d, "batch-core", "measured");
        // Two labelled runs named for the same round and label must not truncate each other; the helper's whole
        // purpose is that the second one gets its own name.
        let first = write_labelled(&d, "batch-core", "PRE", "finding one");
        let second = write_labelled(&d, "batch-core", "PRE", "finding two");
        assert_ne!(first, second, "two labelled runs collided on one name");
        assert_eq!(std::fs::read_to_string(&first).unwrap(), "finding one");
        assert_eq!(std::fs::read_to_string(&second).unwrap(), "finding two");
        assert!(matches_labelled_name(
            second.file_name().unwrap().to_str().unwrap(),
            "batch-core",
            "PRE"
        ));
        // And neither may be picked as the sweep that closes the round.
        assert_eq!(newest_report(&d, "batch-core"), Some(sweep));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    #[should_panic(expected = "must be upper-case")]
    fn a_lowercase_label_that_could_look_like_a_stamp_is_refused_sam() {
        let d = scratch("badlabel");
        let _ = labelled_path(&d, "core", "pre-20261226-01020", "20261226-010203");
    }

    #[test]
    #[should_panic(expected = "bad stamp")]
    fn a_loose_stamp_is_refused_at_naming_sam() {
        let _ = report_name("core", "yesterday");
    }

    #[test]
    #[should_panic(expected = "bare round identifier")]
    fn a_path_injected_round_name_is_refused_sam() {
        let _ = report_name("../escape", "20261226-010203");
    }

    /// Every round name the tables declare. Used to prove a labelled head is not also a live round, which the
    /// case split relies on and which a future upper-case round name would break silently.
    fn all_round_names() -> Vec<String> {
        let mut v = Vec::new();
        // The generated catalogue holds most rounds (`bin`, `evict`, `extent`, `narrow`, ...), so including it is
        // what makes this an enumeration rather than a sample of the hand-authored families.
        for r in crate::mutate_rounds::all() {
            v.push(r.name.to_string());
        }
        for r in crate::mutate_rounds_align::all() {
            v.push(r.name.to_string());
        }
        for r in crate::mutate_rounds_alloc::all() {
            v.push(r.name.to_string());
        }
        for r in crate::mutate_rounds_free::all() {
            v.push(r.name.to_string());
        }
        for r in crate::mutate_rounds_resize::all() {
            v.push(r.name.to_string());
        }
        for r in crate::mutate_rounds_zeroed::all() {
            v.push(r.name.to_string());
        }
        for r in crate::mutate_rounds_usage::all() {
            v.push(r.name.to_string());
        }
        for r in crate::mutate_rounds_teardown::all() {
            v.push(r.name.to_string());
        }
        for r in crate::mutate_rounds_prewarm::all() {
            v.push(r.name.to_string());
        }
        for r in crate::mutate_rounds_batch::all() {
            v.push(r.name.to_string());
        }
        for r in crate::mutate_rounds_libc::all() {
            v.push(r.name.to_string());
        }
        for r in crate::mutate_rounds_galloc::all() {
            v.push(r.name.to_string());
        }
        v
    }

    #[test]
    fn every_declared_round_name_is_legal_for_this_scheme_sam() {
        // The invariant the labelled/unlabelled split rests on, checked against the real tables rather than
        // against a remembered list: lower case, no separator at the end, no path punctuation.
        let names = all_round_names();
        assert!(
            names.len() >= 40,
            "expected to enumerate the generated catalogue plus the hand rows, got {}",
            names.len()
        );
        for n in &names {
            assert!(
                n.bytes().all(|b| !b.is_ascii_uppercase()) && !n.ends_with('-'),
                "round {n:?} would collide with the labelled-run naming scheme"
            );
            let _ = report_name(n, "20261226-010203");
        }
    }

    #[test]
    fn the_bare_name_fallback_still_works_sam() {
        // Proves the fallback mechanism, in a scratch directory rather than against the committed tree: the tree
        // is stamped now, so a cell that needed a bare file to exist would be asserting history instead of
        // behaviour. `resolve_report` must prefer a stamp and use the bare name only when nothing is stamped.
        let dir = scratch("legacy-fallback");
        std::fs::write(dir.join("usage-core.txt"), "legacy").unwrap();
        assert_eq!(
            resolve_report(&dir, "usage-core"),
            dir.join("usage-core.txt")
        );
        assert!(newest_report(&dir, "usage-core").is_none());
        // Once a stamped run exists it wins, and the bare file is no longer selected.
        let fresh = write_unique_in(&dir, "usage-core", "stamped");
        assert_eq!(resolve_report(&dir, "usage-core"), fresh);
        assert!(
            dir.join("usage-core.txt").exists(),
            "the fallback file is kept, not deleted"
        );
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn no_committed_report_has_a_bare_name_sam() {
        // The owner's rule, as an executable: every evidence file carries its date and time in the name, so no
        // task anywhere can overwrite another's output, and a rerun preserves the report it is checking. A bare
        // `<round>.txt` appearing here is a tier that stopped using the shared writer.
        let dir = evidence_dir();
        let mut bare: Vec<String> = Vec::new();
        let mut stamped = 0usize;
        for entry in std::fs::read_dir(&dir).expect("evidence dir") {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            if !name.ends_with(".txt") {
                continue;
            }
            let rest = name.trim_end_matches(".txt");
            let tail_ok = rest.len() >= 16
                && rest.as_bytes()[rest.len() - 16] == b'-'
                && is_sweep_stamp(&rest[rest.len() - 15..]);
            if tail_ok {
                stamped += 1;
            } else {
                bare.push(name);
            }
        }
        assert!(
            bare.is_empty(),
            "these committed reports have no date-time stamp in their name: {bare:?}"
        );
        // A floor, not an exact count. The rule this cell exists to enforce is `bare.is_empty()` above, and an
        // exact total would make a legitimate re-sweep look like a regression: unique timestamped names exist
        // so a second run adds a file instead of overwriting one, which means growth here is the mechanism
        // working. The number only guards against a vacuous pass on an empty or partly-deleted directory.
        // 26 stamped files as of 2026-12-26: 21 unlabelled sweep reports across 20 rounds, plus 5 labelled
        // superseded runs. Raise when evidence is
        // added; never lower it to make a failure go away.
        assert!(
            stamped >= 26,
            "expected at least 26 stamped reports, found {stamped}; either files went missing or the \n             naming rule stopped holding",
        );
    }

    #[test]
    fn a_stamped_run_shadows_the_bare_file_for_the_same_round_sam() {
        // The hazard this module exists to prevent, stated as an executable: when both exist, the stamped run
        // wins, so a stale bare file cannot be what closes a row.
        let dir = scratch("shadow");
        std::fs::write(
            dir.join("usage-core.txt"),
            "round: usage-core\nSTALE ARTIFACT",
        )
        .unwrap();
        let fresh = write_unique_in(&dir, "usage-core", "round: usage-core\nMEASURED TODAY");
        assert_eq!(resolve_report(&dir, "usage-core"), fresh);
        assert_eq!(
            std::fs::read_to_string(resolve_report(&dir, "usage-core")).unwrap(),
            "round: usage-core\nMEASURED TODAY"
        );
        // And the superseded one survives on disk as the record, unread and undeleted.
        assert!(dir.join("usage-core.txt").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn real_committed_reports_all_resolve_and_the_labels_never_win_sam() {
        // Keeps the helper honest against the artifacts it was written from. Round names in this repo are all
        // lower-case, so a head carrying an upper-case segment is a labelled run (PRE, FULLBATTERY) and a head
        // that does not is the round itself.
        let dir = evidence_dir();
        // Split on the trailing stamp, not on the last '-': the stamp contains one, so rfind would slice through
        // the middle of it and every file would look malformed. A fn rather than a closure, so the returned
        // borrows carry the input lifetime.
        fn split(name: &str) -> Option<(&str, &str)> {
            let rest = name.strip_suffix(".txt")?;
            if rest.len() < 16 || rest.as_bytes()[rest.len() - 16] != b'-' {
                return None;
            }
            let (head, stamp) = rest.split_at(rest.len() - 15);
            // The character before a stamp is always the '-', so it belongs to the separator, not the round.
            // Leaving it in would turn `batch-core-PRE-<stamp>` into head `batch-core-PRE-` and then a split on
            // the last '-' would yield a bogus round `batch-core-PRE` that legitimately owns that file.
            let head = head.strip_suffix('-')?;
            is_sweep_stamp(stamp).then_some((head, stamp))
        }
        let mut sweep_reports = 0usize;
        let mut labelled_runs = 0usize;
        let mut shadowed_older = 0usize;
        let mut seen: Vec<String> = Vec::new();
        // Round -> that round's newest committed report. Grouping first is what lets this cell tolerate more
        // than one sweep per round, which the old per-file assertion could not.
        let mut newest_for: std::collections::HashMap<String, (String, String)> =
            Default::default();
        for entry in std::fs::read_dir(&dir).expect("evidence dir") {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            let Some((head, stamp)) = split(&name) else {
                seen.push(format!("unparsed {name}"));
                continue;
            };
            let is_labelled = head.bytes().any(|b| b.is_ascii_uppercase());
            if is_labelled {
                // Strip the label segment to get the round, then require that the labelled file is NOT what a
                // checker selects for that round, even though its stamp is the newest in the directory.
                let base = head.rsplit_once('-').map(|(r, _)| r).unwrap_or(head);
                labelled_runs += 1;
                if let Some(got) = newest_report(&dir, base) {
                    assert_ne!(
                        got.file_name().and_then(|s| s.to_str()).unwrap(),
                        name.as_str(),
                        "labelled run {name} was auto-selected as round {base}'s evidence"
                    );
                }
                // The case split is the discriminator: a real round name is lower-case, so a head carrying upper
                // case can never be a round a tier declares. Checked against the tables, not asserted in passing.
                assert!(
                    !all_round_names().iter().any(|r| r == head),
                    "a round named {head} exists, so its labelled runs would be addressable evidence"
                );
                // A labelled run is never what closes a row, so it is not a candidate for the per-round
                // newest check below.
                continue;
            }
            // Unlabelled: the head is the round. Keep the greatest stamp, which is the newest instant because
            // the stamp is fixed-width UTC with its fields in descending significance, so byte order and
            // chronological order agree.
            match newest_for.get(head) {
                None => {
                    newest_for.insert(head.to_string(), (name.clone(), stamp.to_string()));
                }
                Some((_, best)) if stamp > best.as_str() => {
                    *newest_for.get_mut(head).unwrap() = (name.clone(), stamp.to_string());
                }
                Some(_) => {}
            }
        }
        for (round, (newest_name, _)) in &newest_for {
            let got = newest_report(&dir, round)
                .unwrap_or_else(|| panic!("no report resolves for round {round}"));
            assert_eq!(
                got.file_name().and_then(|s| s.to_str()).unwrap(),
                newest_name.as_str(),
                "round {round} selected a file other than its newest report"
            );
            sweep_reports += 1;
        }
        // And every committed report that is NOT its round's newest is provably unread. That is the actual
        // row-closure hazard: libc-abi has two sweeps on disk, the first recording a prediction the second
        // corrected, and what must never happen is a checker closing a row on the older artifact. The scratch
        // tests cover two synthetic files; this covers the real ones.
        for entry in std::fs::read_dir(&dir).expect("evidence dir") {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            let Some((head, _)) = split(&name) else {
                continue;
            };
            if head.bytes().any(|b| b.is_ascii_uppercase()) || newest_for[head].0 == name {
                continue;
            }
            shadowed_older += 1;
            assert_ne!(
                newest_report(&dir, head)
                    .unwrap()
                    .file_name()
                    .and_then(|s| s.to_str())
                    .unwrap(),
                name.as_str(),
                "older report {name} is what a checker would read for round {head}"
            );
        }
        // Floors rather than exact totals, for the same reason as the stamping cell: these rise every time a
        // lane re-sweeps, which is the intended behaviour. 21 rounds with a stamped report and 5 labelled
        // superseded runs as of 2026-12-26. 21 unlabelled files group into 20 rounds, because libc-abi
        // has two sweeps: the first recorded a prediction the second corrected.
        assert!(
            sweep_reports >= 20,
            "expected at least 21 resolvable rounds, saw {sweep_reports}; unrecognised files: {seen:?}"
        );
        assert!(
            labelled_runs >= 5,
            "expected at least 5 labelled superseded runs, saw {labelled_runs}"
        );
        // At least one shadowed older report must exist for the newest-wins rule to be tested against the
        // real artifacts rather than only against scratch fixtures.
        assert!(
            shadowed_older >= 1,
            "no round has more than one committed sweep, so newest-wins is untested against the artifacts \n             it was written for"
        );
    }
}
