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
///
/// A dirty tree is flagged `(dirty)`. Without that, a report swept with uncommitted edits claims its `HEAD`
/// contains bytes that commit does not have, and `git show <tree>:<file>` contradicts the report's own
/// `source:` lines. Row 12's first re-sweep did exactly that.
pub fn tree_identity(root: &Path, files: &[&str]) -> String {
    let mut s = String::new();
    let claim = rev(root);
    let suffix = if tree_dirty(root) { " (dirty)" } else { "" };
    s.push_str(&format!("tree: submodule {claim}{suffix}\n"));
    let workspace = root
        .parent()
        .map(Path::to_path_buf)
        .unwrap_or_else(|| root.to_path_buf());
    let ws_suffix = if tree_dirty(&workspace) {
        " (dirty)"
    } else {
        ""
    };
    s.push_str(&format!("tree: workspace {}{ws_suffix}\n", rev(&workspace)));
    for f in files {
        s.push_str(&format!("source: {f} git {}\n", source_hash(root, f)));
    }
    s
}

/// True when `dir` has tracked content that differs from `HEAD`.
fn tree_dirty(dir: &Path) -> bool {
    std::process::Command::new("git")
        .args([
            "-C",
            dir.to_string_lossy().as_ref(),
            "status",
            "--porcelain",
            "--untracked-files=no",
        ])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| !String::from_utf8_lossy(&o.stdout).trim().is_empty())
        // If git cannot answer, claim dirty: a report's clean-tree assertion has to be earned.
        .unwrap_or(true)
}

/// The submodule revision a report claims, and whether it admitted a dirty tree.
///
/// A bare revision is a claim that the recorded bytes are the bytes *in that commit*, which
/// is only true when the tree was clean while it was measured.
pub fn claimed_tree(text: &str) -> Option<(String, bool)> {
    for l in text.lines() {
        if let Some(rest) = l.strip_prefix("tree: submodule ") {
            let rest = rest.trim();
            if rest.is_empty() || rest == "unknown" {
                return None;
            }
            if let Some(sha) = rest.strip_suffix(" (dirty)") {
                return Some((sha.to_string(), true));
            }
            return Some((rest.to_string(), false));
        }
    }
    None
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
    let child = std::process::Command::new("git")
        .args([
            "-C",
            root.to_string_lossy().as_ref(),
            "hash-object",
            "--stdin",
        ])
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

/// One committed sweep report, read back.
///
/// This exists because rows 1-6 read `B = 100` on sweeps whose output went to stderr and vanished: each tier
/// asserted against the `Report` it had just built in memory, which is sound while the process is alive and
/// worthless afterwards. A gate that instead reads the committed file can be run by anyone, on a fresh clone,
/// against the artifact the dashboard cites - but only if the file is parsed the same way every writer
/// formatted it.
///
/// Two header keys are accepted on purpose. The command is written `runner: cargo ...` by the tiers that share
/// these helpers and `cargo: test ...` by the earlier hand-rolled families (usage, teardown, prewarm, galloc,
/// libc). Both are recorded verbatim, because a reader that silently preferred one key would go blind on the
/// other family's reports and report a measured row as "no command recorded".
#[derive(Debug, Clone, Default)]
pub struct Committed {
    /// The `round:` label.
    pub round: String,
    /// The recorded sweep command, whichever key the writer used.
    pub command: String,
    /// `total:` from the header, or `None` if the writer omitted it.
    pub total: Option<usize>,
    /// `masked:` from the header, or `None` if omitted.
    pub masked: Option<usize>,
    /// The engine's `killed=` tally.
    pub killed: usize,
    /// See [`Committed::killed`].
    pub survived: usize,
    /// Invalid rows, which is what `bad=` counts.
    pub invalid: usize,
    /// See [`Committed::killed`].
    pub skipped: usize,
    /// Whether every mutated file was written back byte-identically.
    pub restored: bool,
    /// `equivalences asserted:` - survivors the table had labelled in advance.
    pub equivalences: usize,
    /// One entry per `verdict\t<name>\t<status>\t<target>` line.
    pub verdicts: Vec<(String, String, String)>,
    /// Names listed under `needs attention: GAP ...`.
    pub gaps: Vec<String>,
    /// Names listed under `needs attention: UNEXPECTED KILL ...`.
    pub unexpected_kills: Vec<String>,
    /// Whether the report records a submodule revision it can be tied to.
    pub has_identity: bool,
    /// The revision the report claims and whether it admitted a dirty tree, from `claimed_tree`.
    ///
    /// Kept as parsed fields rather than re-derived from text so a gate that holds a [`Committed`] and a gate
    /// that holds the raw report apply the same rule.
    pub tree_claim: Option<(String, bool)>,
    /// `source: <path> git <hash>` pairs, path -> hash.
    pub sources: BTreeMap<String, String>,
}

impl Committed {
    /// Whether a verdict status is one of the kill buckets.
    pub fn is_kill(status: &str) -> bool {
        status.starts_with("KILLED")
    }

    /// Names that survived.
    pub fn survivor_names(&self) -> Vec<&str> {
        self.verdicts
            .iter()
            .filter(|(_, s, _)| s == "SURVIVED")
            .map(|(n, _, _)| n.as_str())
            .collect()
    }
}

/// Parse a report as [`crate::mutate::Report::text`] and the tier headers write one.
///
/// Fields a writer might omit stay `None`/`false` rather than defaulting to a passing number: a gate has to
/// tell "recorded as zero" apart from "not recorded", because reading an absent `restored` as satisfied is how
/// a half-instrumented report quietly closes a row.
pub fn parse_report(text: &str) -> Committed {
    let mut ev = Committed::default();
    let mut in_attention = false;
    for line in text.lines() {
        let t = line.trim_end();
        if let Some(rest) = t.strip_prefix("round: ") {
            ev.round = rest.trim().to_string();
        } else if let Some(rest) = t.strip_prefix("runner: ") {
            ev.command = rest.trim().to_string();
        } else if let Some(rest) = t.strip_prefix("cargo: ") {
            // Only if no `runner:` line was seen, so a report carrying both keeps the newer key.
            if ev.command.is_empty() {
                ev.command = rest.trim().to_string();
            }
        } else if let Some(rest) = t.strip_prefix("total: ") {
            ev.total = rest.trim().parse().ok();
        } else if let Some(rest) = t.strip_prefix("masked: ") {
            ev.masked = rest.trim().parse().ok();
        } else if let Some(rest) = t.strip_prefix("equivalences asserted: ") {
            ev.equivalences = rest.trim().parse().unwrap_or(0);
        } else if let Some(rest) = t.strip_prefix("verdict\t") {
            let mut f = rest.split('\t');
            let name = f.next().unwrap_or_default().to_string();
            let status = f.next().unwrap_or_default().to_string();
            let target = f.next().unwrap_or_default().to_string();
            ev.verdicts.push((name, status, target));
        } else if t.starts_with("killed=") {
            // `killed=13 survived=1 bad=0 skipped=0 restored=yes`, the engine's own summary line. Anchored on
            // the literal prefix so `kill paths: KILLED-RUNTIME=13 SURVIVED=1` cannot be read as the tally.
            for kv in t.split_whitespace() {
                let mut p = kv.splitn(2, '=');
                let (k, v) = (p.next().unwrap_or_default(), p.next().unwrap_or_default());
                match k {
                    "killed" => ev.killed = v.parse().unwrap_or(0),
                    "survived" => ev.survived = v.parse().unwrap_or(0),
                    "bad" => ev.invalid = v.parse().unwrap_or(0),
                    "skipped" => ev.skipped = v.parse().unwrap_or(0),
                    "restored" => ev.restored = v == "yes",
                    _ => {}
                }
            }
            in_attention = false;
        } else if t == "needs attention:" {
            in_attention = true;
        } else if in_attention {
            // Sub-items are indented two spaces; anything else ends the block.
            if let Some(rest) = t.strip_prefix("  GAP ") {
                ev.gaps.push(rest.trim().to_string());
            } else if let Some(rest) = t.strip_prefix("  UNEXPECTED KILL ") {
                ev.unexpected_kills.push(rest.trim().to_string());
            } else if !t.starts_with("  ") {
                in_attention = false;
            }
        }
    }
    let (have, sources) = parse_identity(text);
    ev.has_identity = have;
    ev.tree_claim = claimed_tree(text);
    ev.sources = sources;
    ev
}

/// Everything that stops a report from closing its row; empty when it closes.
///
/// Problems are returned rather than panicked so a row backed by several tiers reports all of them at once -
/// five rounds failing the same way is one finding, not five stack traces - and the caller names the row.
///
/// `table` is `(name, labelled_equivalent)` taken from the round's own mutant list, which is what keeps this
/// honest in both directions: a survivor the table never expected must be excused by `allow_survivors` (killed
/// by a sibling tier in a union row, or a registered gap), and an equivalence the table claimed must actually
/// have survived. The label count is cross-checked against the report's own `equivalences asserted:` line, so a
/// table edited after the sweep cannot pass by agreeing only with itself.
pub fn closure_problems(
    ev: &Committed,
    round: &str,
    table: &[(&str, bool)],
    allow_survivors: &[&str],
    root: &Path,
    identity_files: &[&str],
) -> Vec<String> {
    let mut p = Vec::new();
    if ev.round != round {
        p.push(format!("report is for round {:?}, not {round:?}", ev.round));
    }
    if !ev.has_identity {
        p.push("report records no submodule revision, so it cannot be tied to a tree".to_string());
    }
    // The same rule the asserting gates use: the commit named must actually hold the bytes hashed.
    p.extend(tree_claim_problems(
        ev.tree_claim.as_ref(),
        &ev.sources,
        root,
    ));
    for path in identity_files {
        let want = source_hash(root, path);
        match ev.sources.get(*path) {
            Some(h) if h == &want => {}
            other => p.push(format!(
                "recorded hash for {path:?} is {other:?} but the tree now holds {want}, so this report \
                 predates an edit the measurement depends on"
            )),
        }
    }
    if ev.invalid != 0 {
        p.push(format!(
            "{} invalid rows (BAD-MUT): not every edit was judged",
            ev.invalid
        ));
    }
    if ev.skipped != 0 {
        p.push(format!("{} rows skipped", ev.skipped));
    }
    match ev.masked {
        Some(0) => {}
        Some(n) => p.push(format!("{n} failures masked against the baseline")),
        None => {
            p.push("no `masked:` line, so pre-existing failures cannot be ruled out".to_string())
        }
    }
    if !ev.restored {
        p.push(
            "`restored=yes` is not recorded, so the sweep may have left the tree mutated"
                .to_string(),
        );
    }
    if ev.total != Some(table.len()) {
        p.push(format!(
            "header total {:?} does not match the round table's {} edits",
            ev.total,
            table.len()
        ));
    }
    if ev.verdicts.len() != table.len() {
        p.push(format!(
            "{} verdict rows for a table of {} edits",
            ev.verdicts.len(),
            table.len()
        ));
    }
    let by_name: BTreeMap<&str, &str> = ev
        .verdicts
        .iter()
        .map(|(n, s, _)| (n.as_str(), s.as_str()))
        .collect();
    let mut survived_equiv = 0usize;
    for (name, equiv) in table {
        let Some(status) = by_name.get(*name) else {
            p.push(format!("table edit {name:?} has no verdict row"));
            continue;
        };
        let killed = Committed::is_kill(status);
        if killed && *equiv {
            // The engine flags this too; restating it means a report predating the label cannot slip through
            // on a `needs attention` block written against a different table.
            p.push(format!(
                "{name:?} was claimed equivalent but the sweep killed it ({status})"
            ));
        }
        if *status == "SURVIVED" {
            if *equiv {
                survived_equiv += 1;
            } else if !allow_survivors.contains(name) {
                p.push(format!(
                    "{name:?} survived and is neither labelled equivalent nor excused by a sibling tier or a \
                     registered gap"
                ));
            }
        }
        if *status == "MASKED" {
            p.push(format!(
                "{name:?} is MASKED, which is not a verdict on this tree"
            ));
        }
        if *status == "BAD-MUT" {
            p.push(format!("{name:?} is BAD-MUT, so it was never judged"));
        }
    }
    for (name, _, _) in &ev.verdicts {
        if !table.iter().any(|t| t.0 == name.as_str()) {
            p.push(format!("verdict row {name:?} is not in the round table"));
        }
    }
    if ev.equivalences != survived_equiv {
        p.push(format!(
            "report claims {} measured equivalences, the table accounts for {survived_equiv}",
            ev.equivalences
        ));
    }
    if !ev.unexpected_kills.is_empty() {
        p.push(format!(
            "UNEXPECTED KILL recorded for {:?}",
            ev.unexpected_kills
        ));
    }
    if ev.killed + ev.survived + ev.invalid != table.len() {
        p.push(format!(
            "tally {}+{}+{} does not cover the {} edits",
            ev.killed,
            ev.survived,
            ev.invalid,
            table.len()
        ));
    }
    p
}

/// The oracle files that judge a round, derived from how it was run and what it asked for, plus the
/// files the round edits.
///
/// Row 12 found this the hard way: two sweeps of different probe sets stamped the same
/// `fibmalloc-abi/src/lib.rs` hash and so looked identical, because identity covered only the mutated
/// artifact. A verdict is produced by the oracle as much as the code under test - delete the assertion
/// and a real kill becomes a survivor while every hash of the mutated file still matches.
///
/// The set is derived, not hand-listed per round, so a tier cannot forget to declare its battery.
/// Derivation reads the whole `Runner`, not a hand-picked triple, because the two facts that decide the
/// answer (`--lib` and the `--test` list) sit in different fields and a caller passing one without the
/// other gets a quietly smaller oracle set. The rules, checked against cargo's own behaviour:
///
/// - cargo unions target filters rather than letting a later one replace an earlier one. `--lib --test x`
///   runs the library's unit tests *and* harness `x`, and `--test x --test y` runs both harnesses. A
///   derivation that read only the first target, or that treated any `--test` as excluding `--lib`, hid
///   an oracle that judged the edit; the report then claimed kills with no hashed evidence behind them;
/// - a run with no target filter at all compiles every test target in the package, so candidates are
///   `<pkg>/src/**/*.rs` and `<pkg>/tests/*.rs`;
/// - a candidate is kept only if it *defines* a function whose name begins with one of the filters. A
///   substring test over-selects: filter text appears in prose, in comments and in helper names, and a
///   file that mentions a test does not run it. `fn <filter...` is what makes a file the witness;
/// - the mutated files are always kept, because a report should not verify against bytes it did not edit.
///
/// Where the oracle and the mutated file are the same file - a round that edits a crate whose unit tests
/// live in that crate's own `lib.rs` - the union is legitimately one entry, which is why a caller's check
/// that identity covers more than the mutated file has to compare sets rather than counts.
///
/// Missing paths are dropped rather than reported as `unknown`: inventing a line for a witness that does
/// not exist would make the gate claim coverage that is not there, and a path no blob can hash would keep
/// every report for the round permanently stale.
pub fn battery_files(
    root: &Path,
    runner: &crate::mutate::Runner,
    mutated: &[&str],
    filters: &[&str],
) -> Vec<String> {
    let mut out: Vec<String> = mutated.iter().map(|m| (*m).to_string()).collect();
    out.extend(witness_files(root, runner, filters));
    out.sort();
    out.dedup();
    out
}

/// Only the files that *define* a test the round filters for, without the mutated files.
///
/// Kept separate from [`battery_files`] because the closure gate needs to tell "the witness is this same file"
/// from "the filters resolved to nothing". The former is legitimate for a crate whose unit tests sit beside its
/// code; the latter means the report's identity has no link to any assertion at all, which is the hole that made
/// rows 1-6 unclosable.
///
/// An empty `filters` is not "resolved to nothing", it is "nothing was filtered": a sweep run without libtest
/// filters exercises every test in scope, so every file in scope is a witness. That is how a full-battery claim -
/// "this edit survives the whole unit battery, not just the nine tests the round filters for" - gets an identity
/// it cannot quietly drop.
pub fn witness_files(root: &Path, runner: &crate::mutate::Runner, filters: &[&str]) -> Vec<String> {
    let pkg = runner.pkg.as_str();
    let targets = test_targets_of(&runner.extra);
    let mut candidates: Vec<String> = Vec::new();
    // The unit tests are in scope when `--lib` was asked for, or when no `--test` narrows the run at all
    // (a plain `cargo test -p pkg` builds every target). Naming a harness does not withdraw `--lib`.
    if targets.is_empty() || runner.lib {
        collect_rs(root, &root.join(pkg).join("src"), &mut candidates);
    }
    if targets.is_empty() {
        // No `--test`: a bare run includes every harness, but `--lib` on its own includes none of them.
        if !runner.lib {
            let mut tests: Vec<String> = std::fs::read_dir(root.join(pkg).join("tests"))
                .map(|rd| {
                    rd.flatten()
                        .filter_map(|e| {
                            e.file_name()
                                .to_string_lossy()
                                .strip_suffix(".rs")
                                .map(|s| format!("{pkg}/tests/{s}.rs"))
                        })
                        .collect()
                })
                .unwrap_or_default();
            tests.sort();
            candidates.extend(tests);
        }
    } else {
        candidates.extend(targets.iter().map(|t| format!("{pkg}/tests/{t}.rs")));
    }
    let mut hits: Vec<String> = Vec::new();
    for c in &candidates {
        let Ok(text) = std::fs::read_to_string(root.join(c)) else {
            continue;
        };
        if filters.is_empty() || defines_filter(&text, filters) {
            hits.push(c.clone());
        }
    }
    hits.retain(|p| root.join(p).try_exists().unwrap_or(false));
    hits.sort();
    hits.dedup();
    hits
}

/// Every `.rs` under `dir`, recorded relative to `root` so the name matches a report's `source:` line.
fn collect_rs(root: &Path, dir: &Path, out: &mut Vec<String>) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    let mut names: Vec<String> = rd
        .flatten()
        .map(|e| e.file_name().to_string_lossy().into_owned())
        .collect();
    names.sort();
    for name in names {
        let p = dir.join(&name);
        if p.is_dir() {
            collect_rs(root, &p, out);
            continue;
        }
        if !name.ends_with(".rs") {
            continue;
        }
        if let Ok(rel) = p.strip_prefix(root) {
            out.push(rel.to_string_lossy().replace('\\', "/"));
        }
    }
}

/// True when `text` defines a function whose name is one of `filters`.
///
/// A libtest filter may be module-qualified (`arena_test::push_reuses_the_hot_slot_...`, or the fully
/// qualified `arena::arena_test::push_...`), while the source defines the bare `fn push_reuses_...`.
/// Comparing the whole string against the definition site silently finds nothing, which had dropped
/// every battery whose round filtered by module path - row 13's `batch-core` among them - so the
/// oracle set came out empty and a deleted test file went unnoticed.
fn defines_filter(text: &str, filters: &[&str]) -> bool {
    let mut at = 0usize;
    while let Some(rel) = text[at..].find("fn ") {
        let start = at + rel + 3;
        at = start;
        if filters.iter().any(|f| {
            // The bare name, i.e. everything after the last `::` in the filter.
            let name = f.rsplit("::").next().unwrap_or(f);
            (!name.is_empty()) && text[start..].starts_with(name)
        }) {
            return true;
        }
    }
    false
}

/// The libtest filters carried by a recorded runner line, i.e. everything after the `--` separator.
///
/// The gate needs a round's filters to re-derive its oracle set, and the report is the artefact both the sweep
/// and the gate are guaranteed to read, so they are taken back out of the command string rather than restated.
pub fn filters_of(command: &str) -> Vec<String> {
    match command.find(" -- ") {
        Some(i) => command[i + 4..]
            .split_whitespace()
            .map(str::to_string)
            .collect(),
        None => Vec::new(),
    }
}

/// The `--test` target a runner was pointed at, if any.
///
/// `Runner` stores this inside `extra` as the pair `("--test", name)`, so a reader that wants to know which battery
/// produced a report has to look there rather than guess from the round name.
pub fn test_target_of(extra: &[String]) -> Option<&str> {
    extra
        .iter()
        .position(|a| a == "--test")
        .and_then(|i| extra.get(i + 1))
        .map(String::as_str)
}

/// Every `--test` target a runner was pointed at, in the order given.
///
/// Plural because `Runner::with_target` pushes and a round may name two harnesses so both judge the same
/// edit (`galloc-crust` runs its release battery and the global-allocator test, `usage-route` the child
/// and the process-wide allocator). Reading only the first pair would credit a kill to an oracle the
/// report does not hash.
pub fn test_targets_of(extra: &[String]) -> Vec<&str> {
    extra
        .iter()
        .enumerate()
        .filter(|(_, a)| *a == "--test")
        .filter_map(|(i, _)| extra.get(i + 1).map(String::as_str))
        .collect()
}

/// The files a round's report must content-address: what it edits, what judged it, and anything else
/// the run depended on that no runner field can name.
///
/// One derivation, called by the writer and by the gate, so the two cannot disagree about what the
/// sweep covered. When they did - a tier hashing only its `FileSpec` paths while its verdicts came
/// from an integration harness elsewhere - the identity block proved the source was current and said
/// nothing about the battery that produced the kills, which is the hole rows 7, 8, 9, 11 and 13 had:
/// deleting that harness left every gate green.
///
/// A round whose filters resolve to no file is not failed here. That is a real state, not an error:
/// a unit battery can live inside the very file being edited, and an equivalence round may judge
/// through a helper no libtest filter names. The gate still insists at least one witness or one
/// extra file exists, so a report tied to *nothing* that asserts anything stays rejected.
pub fn identity_files(
    root: &Path,
    r: &crate::mutate::Round,
    runner: &crate::mutate::Runner,
    extra: &[&str],
) -> Vec<String> {
    let mutated: Vec<&str> = r.files.iter().map(|f| f.path).collect();
    let filters: Vec<&str> = r.filters.to_vec();
    let mut out = battery_files(root, runner, &mutated, &filters);
    for e in extra {
        if !out.iter().any(|p| p == e) {
            out.push((*e).to_string());
        }
    }
    out.sort();
    out.dedup();
    out
}

/// The `tree:`/`source:` lines for [`identity_files`], in sorted order.
pub fn round_identity(
    root: &Path,
    r: &crate::mutate::Round,
    runner: &crate::mutate::Runner,
    extra: &[&str],
) -> String {
    let files = identity_files(root, r, runner, extra);
    let refs: Vec<&str> = files.iter().map(String::as_str).collect();
    tree_identity(root, &refs)
}

/// [`round_identity`] for a run that used a different filter list than the round declares.
///
/// A full-battery control passes no libtest filters, so its oracle is every file in scope rather than the ones
/// the round's filters happen to name. The identity has to describe the run that happened, not the round it came
/// from, or the report claims a witness set its command never ran.
pub fn round_identity_with(
    root: &Path,
    r: &crate::mutate::Round,
    runner: &crate::mutate::Runner,
    filters: &[&str],
    extra: &[&str],
) -> String {
    let mutated: Vec<&str> = r.files.iter().map(|f| f.path).collect();
    let mut files = battery_files(root, runner, &mutated, filters);
    for e in extra {
        if !files.iter().any(|p| p == e) {
            files.push((*e).to_string());
        }
    }
    files.sort();
    files.dedup();
    let refs: Vec<&str> = files.iter().map(String::as_str).collect();
    tree_identity(root, &refs)
}

/// Assert that a report on disk is this round's measurement of this tree.
///
/// Three things, in the order that gives the clearest failure:
///
/// - the report names a submodule revision, so it belongs to some tree;
/// - the round's filters resolve to at least one test that exists, so the verdicts are tied to an
///   assertion the reader can go and look at. This is the check that fails when a battery is deleted;
/// - every file the derivation names - edited sources and batteries alike - still holds the bytes the
///   report hashed.
///
/// Row 12 and rows 1-6 each grew their own version of this, which is how rows 7, 8, 9, 11 and 13 ended
/// up with gates that checked a round name and a tally and nothing about the tree. A tier calls this and
/// gets the same rejection a rows 1-6 gate gives.
pub fn require_report_identity(
    r: &crate::mutate::Round,
    runner: &crate::mutate::Runner,
    text: &str,
    path: &Path,
    root: &Path,
) {
    require_report_identity_with(r, runner, r.filters, text, path, root)
}

/// [`require_report_identity`] for a run whose filter list differs from the round's declaration.
///
/// The full-battery control that supports row 13's masking claim passes no libtest filters at all, so its
/// witness set is every file in scope, not the nine the round names. Checking that report against the round's
/// own filters would demand an identity the run never had.
pub fn require_report_identity_with(
    r: &crate::mutate::Round,
    runner: &crate::mutate::Runner,
    filters: &[&str],
    text: &str,
    path: &Path,
    root: &Path,
) {
    require_report_identity_extra(r, runner, filters, text, path, root, &[])
}

/// As [`require_report_identity_with`], plus witness files the filters cannot name.
///
/// A round judged by an oracle outside its own filter still depends on that oracle's bytes, and an edit there
/// changes the verdicts the same way an edit to a filtered test does. The writer hashes such files, so the gate
/// has to check them too; the filters alone would not have found them.
pub fn require_report_identity_extra(
    r: &crate::mutate::Round,
    runner: &crate::mutate::Runner,
    filters: &[&str],
    text: &str,
    path: &Path,
    root: &Path,
    extra: &[&str],
) {
    let (have_rev, recorded) = parse_identity(text);
    assert!(
        have_rev,
        "{}: the report records no submodule revision, so it cannot be tied to a tree",
        path.display()
    );
    let witnesses = witness_files(root, runner, filters);
    assert!(
        !witnesses.is_empty(),
        "{}: nothing the run's filters name as a test exists in the tree, so the verdicts are tied to no \
         assertion and deleting the battery that judged them would go unnoticed",
        path.display()
    );
    let mutated: Vec<&str> = r.files.iter().map(|f| f.path).collect();
    let mut witnesses = battery_files(root, runner, &mutated, filters);
    witnesses.extend(extra.iter().map(|f| (*f).to_string()));
    witnesses.sort();
    witnesses.dedup();
    for f in witnesses {
        let want = source_hash(root, &f);
        assert!(
            recorded.get(f.as_str()).map(String::as_str) == Some(want.as_str()),
            "{}: recorded hash for {:?} is {:?} but the tree now holds {want}, so this report predates an \
             edit the measurement depends on and cannot close a row",
            path.display(),
            f,
            recorded.get(f.as_str())
        );
    }
    require_committed_tree(text, path, root);
}

/// Problems with a tree claim, given the claim and the sources the report hashed.
///
/// A dirty-tree report measured real bytes but names a commit that does not contain them, so the measurement
/// cannot be reproduced from the identity it prints. A clean-tree report is checked against that commit, because
/// an unverifiable clean claim is exactly the misattribution the header exists to prevent. Takes fields rather
/// than a `Committed` so the asserting gates and the problem-collecting one share one implementation.
pub fn tree_claim_problems(
    claim: Option<&(String, bool)>,
    sources: &BTreeMap<String, String>,
    root: &Path,
) -> Vec<String> {
    let mut p = Vec::new();
    let Some((sha, dirty)) = claim else {
        return p;
    };
    if *dirty {
        p.push(format!(
            "swept against a dirty tree at {sha}, so the sources it hashed are not the bytes that commit holds \
             and the measurement cannot be reproduced from the identity it records; commit the tree and re-sweep"
        ));
        return p;
    }
    // A root that is not a git work tree has no history to resolve against, so there is nothing to check. That
    // is only true of synthetic fixtures: every gate's root is the judged checkout, so committed evidence is
    // never waved through by this branch.
    if !git_output(root, &["rev-parse", "--is-inside-work-tree"]).is_some_and(|v| v == "true") {
        return p;
    }
    // A revision the repository does not have is a claim nothing can reproduce, whether or not the hashes
    // happen to match the files on disk: `source_hash` reads the working copy, so a fabricated `tree:` line
    // would otherwise pass every other check in this module.
    if git_output(root, &["cat-file", "-t", &format!("{sha}^{{commit}}")]).as_deref()
        != Some("commit")
    {
        p.push(format!(
            "claims tree {sha}, which is not a commit in this repository, so the identity cannot be resolved \
             and the sweep must be re-run on a real revision"
        ));
        return p;
    }
    for (file, hash) in sources {
        if hash == "unknown" {
            continue;
        }
        let in_tree =
            git_output(root, &["rev-parse", &format!("{sha}:{file}")]).unwrap_or_default();
        if &in_tree != hash {
            p.push(format!(
                "claims a clean tree at {sha} but {sha}:{file} is {in_tree}, not the recorded {hash}, so the \
                 report's identity is misattributed and the sweep must be re-run on a committed tree"
            ));
        }
    }
    p
}

/// `git <args>` stdout from `dir`, trimmed, or `None` if git could not be run or failed.
fn git_output(dir: &Path, args: &[&str]) -> Option<String> {
    let mut cmd = std::process::Command::new("git");
    cmd.arg("-C").arg(dir);
    cmd.args(args);
    cmd.output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
}

/// Require that a report's own tree claim reconstructs the bytes it hashed.
pub fn require_committed_tree(text: &str, path: &Path, root: &Path) {
    let (_, sources) = parse_identity(text);
    let claim = claimed_tree(text);
    let problems = tree_claim_problems(claim.as_ref(), &sources, root);
    assert!(
        problems.is_empty(),
        "{}: {}",
        path.display(),
        problems.join("; ")
    );
}

/// The `(name, labelled_equivalent)` pairs a closure gate needs, read straight off a round's own table.
///
/// This exists so a gate cannot pass a hand-copied list that drifted from the round it claims to check: the
/// equivalence flags come from the same `Mutant` values the sweep applied, so adding an edit or relabelling one
/// changes the gate's input automatically. If it did not, editing a table to make a gate green would be as easy
/// as editing an assertion.
pub fn table_of(mutants: &[crate::mutate::Mutant]) -> Vec<(&'static str, bool)> {
    mutants.iter().map(|m| (m.name, m.labels.equiv)).collect()
}

/// One tier's committed-report check, shared by every row gate so the tiers cannot drift apart.
///
/// Takes the `Round` and the `Runner` rather than a flattened list of strings, because every one of those strings
/// is something a gate would otherwise have to reconstruct by hand. That reconstruction is where gates went wrong
/// before: row 5's gate expected `--lib` where the sweep had recorded `--test uc10_zeroed_test`, and an 11-positional
/// signature with four `&[&str]` parameters would let a caller swap two of them and still compile. Asking for the
/// round and runner means the command, the filters, the package, the target and the edit table all come from the
/// same values the sweep used.
///
/// Returns the parsed report for the caller to assert its own headline numbers against. Fails closed on an absent
/// file (which is the point: rows 1-6 read `B = 100` with no report on disk at all) unless
/// `FIBMALLOC_MUTATE_FULL` is set, in which case the sweep running in this same process is about to write it.
///
/// `extra_identity` lets a tier add files the run depends on that the runner cannot name by itself, the way row
/// 12 lists its C child probes.
pub fn gate(
    r: &crate::mutate::Round,
    runner: &crate::mutate::Runner,
    allow_survivors: &[&str],
    root: &Path,
    extra_identity: &[&str],
) -> Committed {
    let round = r.name;
    let table = table_of(r.mutants);
    let total = r.mutants.len();
    let filters: Vec<&str> = r.filters.to_vec();

    let path = resolve_report(&evidence_dir(), round);
    if !path.is_file() {
        assert!(
            crate::mutate::full_sweeps_enabled(),
            "no committed report at {}: the row cites {total} sweeps for round {round:?} and nothing on disk \
             records them. Run FIBMALLOC_MUTATE_FULL=1 cargo test -p fibmalloc-sam-tools --test <tier> -- \
             --test-threads=1, which writes evidence-sam/{round}-<UTC stamp>.txt, then commit it. A silent \
             skip here is a green that measures nothing on a fresh clone.",
            path.display()
        );
        eprintln!("skipped: FIBMALLOC_MUTATE_FULL is set, so this run writes {round}'s report");
        return Committed::default();
    }
    let text = std::fs::read_to_string(&path).expect("readable report");
    let ev = parse_report(&text);

    // The command is rebuilt from the round and runner rather than copied out of the file, so a report recorded
    // against different filters, a different package, or a different target is rejected here instead of being
    // trusted because it has the right round name.
    let expected_command = format!(
        "{} {}",
        runner.program,
        runner
            .args(&filters.iter().map(|s| s.to_string()).collect::<Vec<_>>())
            .join(" ")
    );
    assert_eq!(
        ev.command,
        expected_command,
        "{}: recorded command is not this round's sweep command",
        path.display()
    );

    // A witness set that resolves to nothing is the shape a report has when its battery was deleted: the
    // source hashes still match, every verdict row is present, and no assertion on disk produced any of it.
    // A round whose oracle *is* the file it edits is legitimate and still has a witness, so this rejects
    // only the case where the filters name no test anywhere the command could have run.
    let witnesses = witness_files(root, runner, &filters);
    assert!(
        !witnesses.is_empty() || !extra_identity.is_empty(),
        "{}: nothing in this round's identity defines a test its filters name ({filters:?}), so the report's \
         verdicts are not tied to any assertion on disk. A gate that passed on this would still pass after the \
         battery that justified the row was deleted.",
        path.display()
    );

    let id_files = identity_files(root, r, runner, extra_identity);
    let refs: Vec<&str> = id_files.iter().map(String::as_str).collect();

    let problems = closure_problems(&ev, round, &table, allow_survivors, root, &refs);
    assert!(
        problems.is_empty(),
        "{}: the committed {round} report does not close its row:\n{}",
        path.display(),
        problems.join("\n")
    );
    ev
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
                f.write_all(text.as_bytes())
                    .expect("labelled evidence written");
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

    /// A report in the exact shape `evidence_text` plus `Report::text` produce, for a 3-edit round.
    ///
    /// Written by hand rather than generated so the parser is tested against the format as committed, not
    /// against whatever the parser happens to like: if the writer's format changes, this fixture should stop
    /// matching, and that failure is the point.
    fn fixture_report(round: &str, rev: &str) -> String {
        format!(
            "round: {round}\nrunner: cargo test -p fibmalloc-core --lib -- some_filter\nprofile: test(dev)\nfilters: 1\ntotal: 3\nmasked: 0\ntree: submodule {rev}\ntree: workspace 1111111111111111111111111111111111111111\nsource: fibmalloc-core/src/arena.rs git aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa\nverdict\ta\tKILLED-RUNTIME\tallocate\nverdict\tb\tSURVIVED\tallocate\nverdict\tc\tSURVIVED\tallocate\n\nkilled=1 survived=2 bad=0 skipped=0 restored=yes\nequivalences asserted: 1\nkill paths: KILLED-RUNTIME=1 SURVIVED=2\nneeds attention:\n  GAP c\n"
        )
    }

    #[test]
    fn parse_report_reads_every_committed_key_sam() {
        let ev = parse_report(&fixture_report("probe", "deadbeef"));
        assert_eq!(ev.round, "probe");
        assert_eq!(
            ev.command,
            "cargo test -p fibmalloc-core --lib -- some_filter"
        );
        assert_eq!(ev.total, Some(3));
        assert_eq!(ev.masked, Some(0));
        assert_eq!(
            (ev.killed, ev.survived, ev.invalid, ev.skipped),
            (1, 2, 0, 0)
        );
        assert!(ev.restored, "restored=yes must be read as satisfied");
        assert_eq!(ev.equivalences, 1);
        assert_eq!(ev.verdicts.len(), 3);
        assert_eq!(ev.survivor_names(), vec!["b", "c"]);
        assert_eq!(ev.gaps, vec!["c"]);
        assert!(ev.unexpected_kills.is_empty());
        assert!(ev.has_identity);
        assert_eq!(
            ev.sources
                .get("fibmalloc-core/src/arena.rs")
                .map(String::as_str),
            Some("aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa")
        );
    }

    /// The `killed=` line and the `kill paths:` line both contain `KILLED`-shaped tokens and both start with
    /// letters the other keys share. A prefix match on the wrong one reads the per-bucket line as the tally,
    /// which would report killed=0 for a round that killed everything.
    #[test]
    fn parse_report_does_not_read_the_bucket_line_as_the_tally_sam() {
        let ev = parse_report(&fixture_report("probe", "deadbeef"));
        assert_eq!(
            ev.killed, 1,
            "kill paths KILLED-RUNTIME=1 is not the tally line"
        );
        // And a report whose only tally is the summary must not pick up `filters: 1` as a count.
        let no_summary = "round: x\ntotal: 2\nverdict\ta\tSURVIVED\tt\nverdict\tb\tSURVIVED\tt\n";
        let ev2 = parse_report(no_summary);
        assert_eq!(ev2.total, Some(2));
        assert_eq!(ev2.killed, 0);
        assert!(
            !ev2.restored,
            "an absent restored must read as not-satisfied, never as assumed"
        );
        assert!(!ev2.has_identity);
    }

    /// An empty `needs attention:` block would otherwise make every following top-level line a sub-item.
    #[test]
    fn parse_report_ends_the_attention_block_on_dedent_sam() {
        let text =
            "round: x\nverdict\ta\tSURVIVED\tt\n\nneeds attention:\n  GAP a\nprofile: test(dev)\n";
        let ev = parse_report(text);
        assert_eq!(ev.gaps, vec!["a"]);
        assert_eq!(
            ev.equivalences, 0,
            "the line after the block must not be swallowed"
        );
    }

    #[test]
    fn closure_problems_accepts_a_clean_row_and_names_every_hole_sam() {
        let root = std::env::temp_dir();
        let table = vec![("a", false), ("b", true), ("c", false)];
        // Identity is checked against the tree, so pass no files: this cell is about the verdict logic.
        let ok = closure_problems(
            &parse_report(&fixture_report("probe", "d")),
            "probe",
            &table,
            &["c"],
            &root,
            &[],
        );
        assert_eq!(
            ok,
            Vec::<String>::new(),
            "a consistent report must close: {ok:?}"
        );

        // Wrong round label.
        let p = closure_problems(
            &parse_report(&fixture_report("other", "d")),
            "probe",
            &table,
            &["c"],
            &root,
            &[],
        );
        assert!(p.iter().any(|s| s.contains("not \"probe\"")), "{p:?}");

        // An unexcused survivor is a hole, and naming it is the whole point of the gate.
        let p = closure_problems(
            &parse_report(&fixture_report("probe", "d")),
            "probe",
            &table,
            &[],
            &root,
            &[],
        );
        assert!(
            p.iter()
                .any(|s| s.contains("\"c\"") && s.contains("neither labelled equivalent")),
            "an unlabelled survivor must be reported: {p:?}"
        );

        // A survivor the table never listed at all (a new edit added to the table after the sweep).
        let grown = vec![("a", false), ("b", true), ("c", false), ("d", false)];
        let p = closure_problems(
            &parse_report(&fixture_report("probe", "d")),
            "probe",
            &grown,
            &["c"],
            &root,
            &[],
        );
        assert!(
            p.iter()
                .any(|s| s.contains("has no verdict row") && s.contains("\"d\"")),
            "{p:?}"
        );
        assert!(
            p.iter()
                .any(|s| s.contains("does not match the round table")),
            "{p:?}"
        );

        // An equivalence the sweep killed: claimed equivalent, actually KILLED.
        let killed_equiv = "round: probe\ntotal: 1\nmasked: 0\nverdict\tb\tKILLED-RUNTIME\tt\n\n\
            killed=1 survived=0 bad=0 skipped=0 restored=yes\nequivalences asserted: 0\n";
        let p = closure_problems(
            &parse_report(killed_equiv),
            "probe",
            &[("b", true)],
            &[],
            &root,
            &[],
        );
        assert!(
            p.iter()
                .any(|s| s.contains("claimed equivalent but the sweep killed it")),
            "{p:?}"
        );

        // `restored` absent, and `masked` absent, both fail closed rather than default to passing.
        let thin = "round: probe\ntotal: 0\nverdict\t\n";
        let p = closure_problems(&parse_report(thin), "probe", &[], &[], &root, &[]);
        assert!(p.iter().any(|s| s.contains("restored")), "{p:?}");
        assert!(p.iter().any(|s| s.contains("masked")), "{p:?}");
        assert!(
            p.iter().any(|s| s.contains("no submodule revision")),
            "{p:?}"
        );
    }

    /// The parser must read the real artifacts, not just this module's own fixture: a gate that agrees with a
    /// fixture it wrote and disagrees with a sweep it shipped is worse than no gate, because it looks verified.
    #[test]
    fn parse_report_reads_a_committed_sweep_sam() {
        let dir = evidence_dir();
        let path = resolve_report(&dir, "alloc");
        if !path.is_file() {
            // Row 1's report is committed in this tree, so a missing file is a real finding, not a skip - but
            // the cell still has to run in a checkout that has never swept, so say which case it is.
            eprintln!("skipped: no committed alloc report at {}", path.display());
            return;
        }
        let text = std::fs::read_to_string(&path).expect("readable");
        let ev = parse_report(&text);
        assert_eq!(ev.round, "alloc");
        assert_eq!(ev.total, Some(14), "the alloc round has 14 edits");
        assert_eq!(ev.verdicts.len(), 14);
        assert_eq!(ev.killed, 13, "the alloc sweep killed 13 of 14");
        assert_eq!(ev.survived, 1);
        assert_eq!(ev.invalid, 0);
        assert_eq!(ev.skipped, 0);
        assert_eq!(ev.masked, Some(0));
        assert!(ev.restored);
        assert!(ev.has_identity);
        assert_eq!(ev.equivalences, 1);
        assert!(
            ev.gaps.is_empty(),
            "alloc left no unlabelled survivor: {:?}",
            ev.gaps
        );
        // The header keys differ across families; `alloc` is a `runner:` writer.
        assert!(
            ev.command.starts_with("cargo test -p fibmalloc-core"),
            "{}",
            ev.command
        );
    }

    /// `battery_files` is what makes a report's identity cover the oracle, so its inclusion rules have to be
    /// pinned: hashing nothing extra is the hole that let two different probe sets look identical on row 12.
    #[test]
    fn battery_files_derives_the_oracle_from_the_run_sam() {
        // A real checkout, because existence filtering cannot be exercised against a path that does not exist.
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("..")
            .join("rs-fibmalloc");
        if !root.join("fibmalloc-core/src/arena.rs").is_file() {
            eprintln!("skipped: no submodule checkout at {}", root.display());
            return;
        }
        let arena = ["fibmalloc-core/src/arena.rs"];

        // The core rounds: a `--lib` run over `arena.rs` filtered on `push_zeroed_`, whose witness is defined in
        // the sibling module, which is what a libtest run of that package compiles in.
        let core = battery_files(
            &root,
            &lib_runner("fibmalloc-core", true),
            &arena,
            &["push_zeroed_"],
        );
        assert!(
            core.iter().any(|p| p == "fibmalloc-core/src/arena_test.rs"),
            "the file holding the assertions must be hashed: {core:?}"
        );

        // A module-qualified filter names the same test the runner runs. Row 13's `batch-core` round filters on
        // `arena_test::push_...` while the source defines a bare `fn push_...`, and the comparison used to
        // match the whole string: the battery dropped out of the identity set, so deleting `arena_test.rs`
        // would have left the row's gate with nothing to notice.
        let qualified = battery_files(
            &root,
            &lib_runner("fibmalloc-core", true),
            &arena,
            &["arena_test::push_reuses_the_hot_slot_then_spills_to_the_magazine"],
        );
        assert!(
            qualified
                .iter()
                .any(|p| p == "fibmalloc-core/src/arena_test.rs"),
            "a `module::test` filter must resolve to the file defining the test: {qualified:?}"
        );
        // Fully qualified, as the engine reports a crashing test name, resolves the same way. A filter whose
        // last segment matches nothing still resolves to nothing rather than to a file that only mentions it.
        let fully = witness_files(
            &root,
            &lib_runner("fibmalloc-core", true),
            &["arena::arena_test::push_reuses_the_hot_slot_then_spills_to_the_magazine"],
        );
        assert!(
            fully
                .iter()
                .any(|p| p == "fibmalloc-core/src/arena_test.rs"),
            "{fully:?}"
        );
        let nores = witness_files(
            &root,
            &lib_runner("fibmalloc-core", true),
            &["arena_test::no_such_test_defined_anywhere_sam"],
        );
        assert!(
            nores.is_empty(),
            "an unmatched qualified filter invents no witness: {nores:?}"
        );

        // A filter matches a definition, not a mention. `release_` names tests in several modules of the core
        // crate, so all of them are oracles; a file that merely discusses one in a comment is not.
        let free = battery_files(
            &root,
            &lib_runner("fibmalloc-core", true),
            &arena,
            &["release_", "pop_"],
        );
        assert!(
            free.iter().any(|p| p == "fibmalloc-core/src/arena_test.rs"),
            "{free:?}"
        );
        assert!(
            !free.iter().any(|p| p.ends_with("/topology.rs")),
            "a file that only mentions the test name is not the file that runs it: {free:?}"
        );

        // An integration target resolves to that harness, and no other harness.
        let one = battery_files(
            &root,
            &lib_runner("fibmalloc", false).with_target("uc10_calloc_matrix_sam"),
            &arena,
            &["every_rung", "mass_calloc"],
        );
        assert!(
            one.iter()
                .any(|p| p == "fibmalloc/tests/uc10_calloc_matrix_sam.rs"),
            "{one:?}"
        );
        assert!(
            one.iter()
                .filter(|p| p.starts_with("fibmalloc/tests/"))
                .count()
                == 1,
            "one named harness means one oracle file: {one:?}"
        );

        // cargo unions target filters, it does not let the last one win. A `--lib` run that also names a
        // harness - `usage-facade` does exactly this - executes the unit tests *and* that harness, so each
        // is an oracle for its own filter. The derivation used to drop `src/` whenever a target was named,
        // which left unit-test kills with nothing hashed behind them. `witness_files` is queried here rather
        // than `battery_files` because the mutated file would otherwise satisfy the assertion by itself.
        let union_runner = lib_runner("fibmalloc", true).with_target("facade_surface_sam");
        let unit_side = witness_files(&root, &union_runner, &["interior_pointers_are_not_blocks"]);
        assert!(
            unit_side.iter().any(|p| p.starts_with("fibmalloc/src/")),
            "`--lib --test x` still runs the unit tests, so their file must be hashed: {unit_side:?}"
        );
        let harness_side = witness_files(
            &root,
            &union_runner,
            &["is_ours_refuses_wild_pointers_without_reading_them"],
        );
        assert!(
            harness_side
                .iter()
                .any(|p| p == "fibmalloc/tests/facade_surface_sam.rs"),
            "and the named harness judged the same edit: {harness_side:?}"
        );
        let both = battery_files(
            &root,
            &union_runner,
            &["fibmalloc/src/lib.rs"],
            &[
                "interior_pointers_are_not_blocks",
                "is_ours_refuses_wild_pointers_without_reading_them",
            ],
        );
        assert!(
            both.iter()
                .any(|p| p == "fibmalloc/tests/facade_surface_sam.rs")
                && both.iter().any(|p| p == "fibmalloc/src/lib.rs"),
            "the union is what a report records: {both:?}"
        );

        // An empty filter list means the run filtered nothing, so the whole battery in scope is the oracle.
        // This is what lets a full-battery control ("the edit survives all 425 unit tests, not just the nine
        // the round names") carry an identity. Previously the same case returned an empty list, so the report
        // would hash only the mutated source and the claim's own witness could be deleted unnoticed.
        let unfiltered = witness_files(&root, &lib_runner("fibmalloc-core", true), &[]);
        assert!(
            unfiltered
                .iter()
                .any(|p| p == "fibmalloc-core/src/arena_test.rs"),
            "an unfiltered `--lib` run exercises every unit test, so their file is a witness: {unfiltered:?}"
        );
        assert!(
            unfiltered
                .iter()
                .any(|p| p == "fibmalloc-core/src/arena.rs"),
            "and the inline module of the crate under test: {unfiltered:?}"
        );

        // Two `--test`s run two harnesses. `galloc-crust` names both, and its filters genuinely split
        // across them: the release witnesses are in one file, `the_global_allocator_is_actually_ours` in the
        // other. Crediting a kill to the second harness while hashing only the first is the same hole as
        // dropping `src/`, in a different shape.
        let two = battery_files(
            &root,
            &lib_runner("fibmalloc", false)
                .with_target("galloc_release_sam")
                .with_target("global_allocator_sam"),
            &["fibmalloc/src/lib.rs"],
            &[
                "a_trait_free_ends_the_blocks_liveness",
                "the_global_allocator_is_actually_ours",
            ],
        );
        assert!(
            two.iter()
                .any(|p| p == "fibmalloc/tests/galloc_release_sam.rs"),
            "{two:?}"
        );
        assert!(
            two.iter()
                .any(|p| p == "fibmalloc/tests/global_allocator_sam.rs"),
            "both named harnesses must be hashed, not just the first: {two:?}"
        );

        // A run with no target filter sweeps the integration harnesses that define a filtered test.
        let all = battery_files(
            &root,
            &lib_runner("fibmalloc", false),
            &["fibmalloc/src/lib.rs"],
            &["mass_calloc"],
        );
        assert!(
            all.iter()
                .any(|p| p == "fibmalloc/tests/uc10_calloc_matrix_sam.rs"),
            "the harnesses a plain `cargo test -p fibmalloc` runs must be hashed: {all:?}"
        );

        // Nonexistent and unmatched paths are dropped rather than recorded as `unknown`: a filter no file
        // defines has no witness to hash, and claiming one would be a false coverage assertion.
        let bare = battery_files(
            &root,
            &lib_runner("fibmalloc-core", false),
            &["fibmalloc-core/src/topology.rs"],
            &[],
        );
        assert!(
            bare.iter().all(|p| root.join(p).is_file()),
            "only existing paths may be listed: {bare:?}"
        );
        // A `--test` target that does not exist contributes nothing, but the mutated file stays: identity has to
        // record it, and a file that is gone hashes as `unknown` so the report stops verifying, which is the
        // fail-closed direction.
        let ghost = battery_files(
            &root,
            &lib_runner("fibmalloc-core", false).with_target("no_such_target_sam"),
            &["fibmalloc-core/src/arena.rs"],
            &["no_such_test_at_all_sam"],
        );
        assert_eq!(
            ghost,
            vec!["fibmalloc-core/src/arena.rs".to_string()],
            "{ghost:?}"
        );

        // `witness_files` is the same query with the mutated files taken back out, which is what lets the gate
        // tell "the witness is this file" from "no file defines these filters".
        let none = witness_files(
            &root,
            &lib_runner("fibmalloc-core", true),
            &["no_such_test_at_all_sam"],
        );
        assert!(none.is_empty(), "{none:?}");
    }

    /// A runner with no profile flags, so a target test asserts on target selection alone.
    fn lib_runner(pkg: &str, lib: bool) -> crate::mutate::Runner {
        crate::mutate::Runner {
            program: "cargo".to_string(),
            pkg: pkg.to_string(),
            lib,
            extra: Vec::new(),
        }
    }

    /// Filters are recovered from the recorded command, which is the one artefact both sides read.
    #[test]
    fn filters_of_round_trips_the_command_tail_sam() {
        assert_eq!(
            filters_of("cargo test -p fibmalloc-core --lib -- push_zeroed_ alloc_zeroed"),
            vec!["push_zeroed_".to_string(), "alloc_zeroed".to_string()]
        );
        assert!(filters_of("cargo test -p fibmalloc-core --lib").is_empty());
    }

    /// `Runner` hides its targets inside `extra`, so a reader needs one agreed way to pull them back out.
    #[test]
    fn test_targets_of_reads_every_pair_runner_stores_sam() {
        let one: Vec<String> = ["--profile", "test", "--test", "uc11_aligned_sam"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(test_targets_of(&one), vec!["uc11_aligned_sam"]);
        assert_eq!(test_targets_of(&[]), Vec::<&str>::new());
        // A trailing `--test` with no name must not index past the end.
        let dangling: Vec<String> = vec!["--test".to_string()];
        assert_eq!(test_targets_of(&dangling), Vec::<&str>::new());
        // Two targets, both returned, in order: a round may name two harnesses on purpose.
        let two: Vec<String> = ["--test", "a_sam", "--no-fail-fast", "--test", "b_sam"]
            .iter()
            .map(|s| s.to_string())
            .collect();
        assert_eq!(test_targets_of(&two), vec!["a_sam", "b_sam"]);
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
        assert!(
            plain,
            "the constructor must not create the file as a side effect"
        );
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
        assert!(!matches_report_name(
            "galloc-core-20260101-0000000.txt",
            round
        ));
        assert!(!matches_report_name(
            "galloc-core-20260101-000000Z.txt",
            round
        ));
        assert!(!matches_report_name(
            "galloc-core-20260101000000.txt",
            round
        ));
        // And the labelled gate used to accept any run of digits and dashes with no length bound at all.
        assert!(!matches_labelled_name(
            "galloc-core-PRE-1234.txt",
            round,
            "PRE"
        ));
        assert!(!matches_labelled_name(
            "galloc-core-PRE-20260101-00.txt",
            round,
            "PRE"
        ));
        // Prefix-exact on the round: a shorter round name must not claim a longer one's file.
        assert!(!matches_report_name(&name, "galloc"));
        assert!(!matches_labelled_name(&lab, "galloc", "PRE"));
        // The label is checked the same way `labelled_path` checks it, so a lower-case label (which would
        // collide with the stamp shape) cannot be requested by a gate.
        let err = std::panic::catch_unwind(|| matches_labelled_name(&lab, round, "pre"));
        assert!(
            err.is_err(),
            "a lower-case label must be rejected, not silently unmatched"
        );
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
        assert!(
            have_rev,
            "a report written through the shared header lost its revision"
        );
        // A recorded content id must equal the file's current one, or the gate would reject its own reports.
        let want = source_hash(&root, files[0]);
        assert_ne!(
            want, "unknown",
            "git hash-object could not be run in this environment"
        );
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

    #[test]
    fn a_bare_tree_claim_asserts_a_clean_tree_sam() {
        // `(dirty)` is the difference between a report a reader can reproduce and one that
        // misattributes its bytes to a commit that does not hold them, so the parser has to
        // tell the two apart rather than trimming the admission away.
        assert_eq!(
            claimed_tree("tree: submodule abc\n"),
            Some(("abc".to_string(), false))
        );
        assert_eq!(
            claimed_tree("tree: submodule abc (dirty)\n"),
            Some(("abc".to_string(), true))
        );
        // No revision, or a failed lookup, claims nothing to check against.
        assert_eq!(claimed_tree("round: probe\n"), None);
        assert_eq!(claimed_tree("tree: submodule unknown\n"), None);
        // The workspace line is context, not the claim a gate resolves sources against.
        assert_eq!(
            claimed_tree("tree: workspace def (dirty)\ntree: submodule abc\n"),
            Some(("abc".to_string(), false))
        );
    }

    #[test]
    #[should_panic(expected = "dirty tree")]
    fn a_sweep_on_an_uncommitted_tree_is_rejected_sam() {
        // The report measures real bytes but names a commit that does not hold them, so a
        // reader cannot rebuild the measurement from the identity it prints.
        let root = repo_root_for_test();
        let text = format!(
            "round: probe\ntree: submodule {} (dirty)\ntree: workspace {}\nsource: fibmalloc/src/lib.rs git {}\n",
            rev(&root),
            rev(&root.parent().expect("a workspace above the judged tree")),
            source_hash(&root, "fibmalloc/src/lib.rs")
        );
        require_committed_tree(&text, std::path::Path::new("report.txt"), &root);
    }

    #[test]
    #[should_panic(expected = "misattributed")]
    fn a_clean_claim_the_commit_does_not_support_is_rejected_sam() {
        // The exact shape row 12's invalidated sweep had: a real commit, real hashes of the bytes on disk, and
        // the two do not agree because the tree was dirty when it was measured. Every other check in this module
        // passes on that report, because they all compare recorded hashes to the working copy.
        let root = repo_root_for_test();
        let file = "fibmalloc/src/lib.rs";
        let hash = source_hash(&root, file);
        // An ancestor whose copy of the file differs, so the claim is checkable and false.
        let mut other = None;
        for c in (1..40).flat_map(|n| {
            let spec = format!("HEAD~{n}");
            std::process::Command::new("git")
                .args(["-C", root.to_string_lossy().as_ref(), "rev-parse", &spec])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        }) {
            let blob = std::process::Command::new("git")
                .args([
                    "-C",
                    root.to_string_lossy().as_ref(),
                    "rev-parse",
                    &format!("{c}:{file}"),
                ])
                .output()
                .ok()
                .filter(|o| o.status.success())
                .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
                .unwrap_or_default();
            if !blob.is_empty() && blob != hash {
                other = Some(c);
                break;
            }
        }
        let sha = other.expect("a commit whose lib.rs differs from the working copy");
        let text = format!("round: probe\ntree: submodule {sha}\nsource: {file} git {hash}\n");
        require_committed_tree(&text, std::path::Path::new("report.txt"), &root);
    }

    #[test]
    fn the_collecting_gate_applies_the_same_tree_rule_sam() {
        // Rows 1-6 collect problems instead of panicking, so the rule has to be proven on that path as well:
        // a gate that checked it only for rows 7-13 would leave six closed rows on unverifiable headers.
        let root = repo_root_for_test();
        let file = "fibmalloc/src/lib.rs";
        let hash = source_hash(&root, file);
        let head = rev(&root);
        let mut prior = None;
        for n in 1..40 {
            let sha = git_output(&root, &["rev-parse", &format!("HEAD~{n}")]).unwrap_or_default();
            let blob =
                git_output(&root, &["rev-parse", &format!("{sha}:{file}")]).unwrap_or_default();
            if !sha.is_empty() && !blob.is_empty() && blob != hash {
                prior = Some(sha);
                break;
            }
        }
        let mk = |sha: &str| {
            format!(
                "round: probe\nrunner: cargo test -p fibmalloc --lib -- x\ntotal: 1\nmasked: 0\n\
                 tree: submodule {sha}\nsource: {file} git {hash}\n\
                 killed=1 survived=0 bad=0 skipped=0 restored=yes\n\
                 verdict\ta\tKILLED-RUNTIME\tx\n\n\n"
            )
        };
        // Same tree as the sources, same everything else: the rule stays silent on a report it cannot fault.
        let clean = closure_problems(
            &parse_report(&mk(&head)),
            "probe",
            &[("a", false)],
            &[],
            &root,
            &[],
        );
        assert_eq!(
            clean,
            Vec::<String>::new(),
            "the tree rule rejected a report whose tree matches: {clean:?}"
        );
        let bad = closure_problems(
            &parse_report(&mk(&prior.expect("an ancestor with a different lib.rs"))),
            "probe",
            &[("a", false)],
            &[],
            &root,
            &[],
        );
        assert!(
            bad.iter().any(|x| x.contains("misattributed")),
            "the collecting gate did not apply the tree rule: {bad:?}"
        );
    }

    #[test]
    #[should_panic(expected = "not a commit")]
    fn a_tree_that_does_not_exist_is_rejected_sam() {
        // A fabricated revision passes every working-copy hash check, because those hashes are taken from the
        // files as they stand. Only resolving the claim against history catches it.
        let root = repo_root_for_test();
        let text = format!(
            "round: probe\ntree: submodule {}\nsource: fibmalloc/src/lib.rs git {}\n",
            "0".repeat(40),
            source_hash(&root, "fibmalloc/src/lib.rs")
        );
        require_committed_tree(&text, std::path::Path::new("report.txt"), &root);
    }

    #[test]
    fn docs_cite_evidence_files_that_exist_sam() {
        // Renaming a report to supersede it is the whole point of the label scheme, and it silently breaks every
        // prose citation written before the rename. This happened to row 12 twice in one day: the READMEs still
        // named `libc-abi-20261226-065815.txt` after it had become `SUPERSEDED`, so the documents pointed at files
        // that no longer exist. A citation is part of the evidence, so a dangling one is a failure, not a typo.
        // Synthetic names inside this file's own scratch tests are excluded by scanning documents only.
        let ws = evidence_dir()
            .parent()
            .expect("crate dir")
            .parent()
            .expect("workspace root")
            .to_path_buf();
        // Enumerated, not listed. A hand-written list is a claim about which documents exist, and the day a row's
        // evidence moves into a new one the scan silently stops covering it - the same drift this module keeps
        // finding in the tiers, where a fixed file list fell behind the rounds it was meant to describe. Depth is
        // bounded so vendored and build trees stay out without racing a deny-list.
        let mut docs: Vec<std::path::PathBuf> = Vec::new();
        collect_md(&ws, &ws, 3, &mut docs);
        docs.sort();
        docs.dedup();
        // A document that cannot be read is a hole in coverage, so it is a failure rather than a `continue`. A
        // scan that skips its inputs is exactly how a green test ends up measuring nothing.
        let mut unreadable: Vec<String> = Vec::new();
        let mut scanned = 0usize;
        let mut dangling: Vec<String> = Vec::new();
        let mut cited = 0usize;
        for d in &docs {
            let path = ws.join(d);
            let Ok(text) = std::fs::read_to_string(&path) else {
                unreadable.push(d.display().to_string());
                continue;
            };
            scanned += 1;
            for (ln, line) in text.lines().enumerate() {
                let b = line.as_bytes();
                for (stamp_at, end) in stamps(line) {
                    // Walk back through the round and any label to the first byte that cannot be part of a name.
                    let mut start = stamp_at - 1;
                    while start > 0 && is_name_byte(b[start - 1]) {
                        start -= 1;
                    }
                    let name = &line[start..end];
                    cited += 1;
                    if !evidence_dir().join(format!("{name}.txt")).is_file() {
                        dangling.push(format!("{}:{} -> {name}", d.display(), ln + 1));
                    }
                }
            }
        }
        assert!(
            unreadable.is_empty(),
            "these documents were enumerated but could not be read, so the citation scan silently skipped them: \
             {unreadable:?}"
        );
        assert!(
            scanned >= 6,
            "expected to read several project documents, read {scanned}; a scan over almost nothing is a \
             vacuous pass"
        );
        assert!(
            cited >= 20,
            "expected to find citations across the documents, found {cited}; a scan that matches nothing passes \
             without checking anything"
        );
        assert!(
            dangling.is_empty(),
            "these docs cite an evidence file that is not on disk: {dangling:?}"
        );
    }

    /// `<round>-<YYYYMMDD-HHMMSS>`, with an optional `-{LABEL}` segment between them. Scanned over bytes so a
    /// multi-byte character in the prose cannot land in the middle of a slice.
    fn is_name_byte(b: u8) -> bool {
        b.is_ascii_alphanumeric() || b == b'-'
    }

    /// Every sweep stamp in `line`, as byte ranges.
    fn stamps(line: &str) -> Vec<(usize, usize)> {
        let b = line.as_bytes();
        let mut hits = Vec::new();
        let mut i = 1usize;
        while i + 15 <= b.len() {
            // The window is ASCII digits and '-' by construction of `is_sweep_stamp`, so the UTF-8 check is what
            // rules out starting a match in the middle of a character.
            if let Ok(win) = std::str::from_utf8(&b[i..i + 15]) {
                if b[i - 1] == b'-' && is_sweep_stamp(win) {
                    // It must not be followed by another name byte, or the "stamp" is the tail of a longer token.
                    if i + 15 == b.len() || !is_name_byte(b[i + 15]) {
                        hits.push((i, i + 15));
                    }
                }
            }
            i += 1;
        }
        hits
    }

    /// Markdown files at most `depth` levels below `dir`, reported relative to `root` so the caller can open
    /// them. Relativising against the recursion's own directory was the bug: nested paths came back bare and
    /// resolved to nothing, so the scan "passed" while reading no document below the first level.
    fn collect_md(root: &Path, dir: &Path, depth: usize, out: &mut Vec<std::path::PathBuf>) {
        if depth == 0 {
            return;
        }
        let Ok(entries) = std::fs::read_dir(dir) else {
            return;
        };
        for e in entries.flatten() {
            let name = e.file_name().to_string_lossy().into_owned();
            if name.starts_with('.')
                // Skip is by directory *role*, not by a name that happens to exist today. Build trees carry
                // generated and fixture markdown (`target/doc/**`, `target/.parity-sam/cluster-fixture.md`);
                // `evidence-sam` holds the reports themselves, whose mutual citations are structural and
                // checked by the gates rather than as prose; scratch and dot-directories are throwaway.
                || name.starts_with("target")
                || matches!(name.as_str(), "node_modules" | "evidence-sam" | "scratch")
            {
                continue;
            }
            let path = e.path();
            if path.is_dir() {
                collect_md(root, &path, depth - 1, out);
            } else if name.ends_with(".md") {
                if let Ok(rel) = path.strip_prefix(root) {
                    out.push(rel.to_path_buf());
                }
            }
        }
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
        // And every committed report that is NOT its round's newest is provably unread. What must never happen
        // is a checker closing a row on an older artifact. Until 2026-12-26 `libc-abi` kept two unlabelled sweeps
        // on disk and this loop was the only thing checking newest-wins against a real pair; the older one is now
        // labelled, so the same hazard is asserted as an invariant further down instead.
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
        // lane re-sweeps, which is the intended behaviour. 37 rounds with a stamped report and 72 labelled
        // superseded runs as of 2026-12-26; the label count jumped when rows 7, 8, 9, 11 and 13 moved onto
        // identity-checked reports and their predecessors were renamed out of the selection.
        assert!(
            sweep_reports >= 20,
            "expected at least 21 resolvable rounds, saw {sweep_reports}; unrecognised files: {seen:?}"
        );
        assert!(
            labelled_runs >= 5,
            "expected at least 5 labelled superseded runs, saw {labelled_runs}"
        );
        // Every round now holds at most one unlabelled report, which is the property the labels were introduced
        // to create: a superseded sweep is renamed out of the selectable set rather than left behind for
        // newest-wins to quietly outrank. That makes the shadowed-older loop above vacuous on today's tree, so
        // the invariant is asserted directly. Newest-wins itself is still exercised against real artifacts the
        // day someone re-sweeps without labelling, and against synthetic pairs in the scratch cells.
        assert_eq!(
            shadowed_older, 0,
            "a round has two unlabelled sweeps: newest-wins would decide which closes the row, so the older one \n             needs a label that keeps it as a record and takes it out of the selection"
        );
        // And an unlabelled report is only allowed to exist if it can be verified against the tree it claims.
        let mut no_identity: Vec<String> = Vec::new();
        for entry in std::fs::read_dir(&dir).expect("evidence dir") {
            let name = entry.unwrap().file_name().to_string_lossy().into_owned();
            let Some((head, _)) = split(&name) else {
                continue;
            };
            if head.bytes().any(|b| b.is_ascii_uppercase()) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(dir.join(&name)) else {
                continue;
            };
            if !text.contains("tree: submodule") {
                no_identity.push(name);
            } else if claimed_tree(&text).is_some_and(|(_, dirty)| dirty) {
                // A dirty-tree sweep is kept as the record of what was seen, but it is not
                // reproducible from the commit it names, so it must not be selectable evidence.
                no_identity.push(format!("{name} (uncommitted tree)"));
            }
        }
        assert!(
            no_identity.is_empty(),
            "these selectable reports are not tied to a reproducible tree, so a gate could close a \n             row on evidence it cannot re-derive from the revision it names: {no_identity:?}"
        );
    }
}
