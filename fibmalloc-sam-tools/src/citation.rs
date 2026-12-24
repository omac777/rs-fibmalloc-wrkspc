// Citation audit engine, shared by the `citation-audit-sam` binary and the gate tests.
//
// Separate module because it has a separate purpose: it reads the repository as data, which nothing else in
// this crate does. It is compiled into the library only under `cfg(test)` and into the binary through a
// `#[path]` include, so `no_std` is untouched: an allocator still cannot depend on an allocator. One file
// behind both the command and the gate, rather than a shell tool the two would have to agree with by
// inspection.
//
// # Why this replaces the shell gate rather than joining it
//
// The retired `check-cited-drift-sam.sh` failed in a way worth naming, because the failure shaped this design.
// It collected `name.rs:NNN` with a regex, read only the FIRST citation on a line, and did not collect the
// bare `:NNN` continuation at all. Its own header admitted both limits. So a cluster written as
//
//     (`runs.rs:513`, `:494`)
//
// was checked as one coordinate and `:494` was invisible. When `runs.rs` gained lines and the cluster was
// repaired, the first number moved and the second did not, and the gate reported a clean tree. Nine such
// clusters survived a green run, and the repair pass that should have fixed them was itself driven by hand
// arithmetic, because the gate said *which* citation was stale but never *where the line had moved to*.
//
// Two properties follow, and they are the whole design:
//
//   1. the unit of parsing is the cluster, not the regex match, so continuations are represented;
//   2. a stale coordinate is reported together with its recommended new coordinate, so no mapping step and no
//      arithmetic happens outside the tool.
//
// # What it proves and what it does not
//
// From the tree alone: a coordinate past end of file, a named file that cannot be found, a range whose end is
// below its start, and a cited line whose text contains none of the identifiers the prose anchored on.
//
// Not provable here: whether the cited line still supports the *claim*. `runs.rs:555` naming
// `pub struct Direct` satisfies an anchor, and a citation intended to name `Direct::capacity` would satisfy it
// just as well while being wrong about the field. That judgement belongs to review. `--show` prints citing text
// beside target text so the comparison happens from evidence rather than from a substring test dressed up as
// semantics.

use std::cell::Cell;
use std::collections::BTreeMap;
use std::fmt;
use std::fs::{self, File};
use std::io::{self, BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::sync::{Arc, OnceLock};
use walkdir::WalkDir;

/// Extensions scanned for citing text. `.sh` is included because the gate scripts carry citations in their own
/// comments, and retiring one invalidated two of them before this scanner found it.
const SCAN_EXTS: &[&str] = &["rs", "md", "cpp", "sh"];

/// Directories scanned for citing text, relative to the repository root.
const SCAN_DIRS: &[&str] = &["docs-sam", "fibmalloc-core/src", "probes-sam", "scripts"];

/// The sibling tooling crate, named by the directory it lives in. The tools moved out of `fibmalloc-core` so
/// their dependencies (`walkdir`, `regex`, `nom`) could stay out of an allocator, but the prose they carry is
/// still citations about this code: `mutate.rs` states which lines of `arena.rs` it targets, and a stale one is
/// exactly as misleading as a stale comment in `docs-sam`. So the crate is scanned, from here, as a directory
/// outside the root.
const TOOLS_DIR: &str = "fibmalloc-sam-tools";

/// Single files at the repository root that carry citations. The root README is the front door to this corpus
/// and states gate counts, phase status and defect numbers, all of which are claims about lines elsewhere. It
/// was absent from `SCAN_DIRS` purely because that list is directories, so the most-read document in the tree
/// was the one document nobody audited.
const ROOT_SCAN_FILES: &[&str] = &["README.md"];

/// Marker that exempts a line from checking. A document that quotes a deliberately fabricated citation in
/// order to refute it would otherwise be reported as containing a broken citation, which trains readers to
/// ignore the tool. This is the exact string the retired shell gate used, so the annotated lines already in the
/// corpus keep working without edits. That gate recorded the reason: a citation of `mpsc_free.hpp:490-494` <!-- citation-check:ignore -->
/// appeared in prose explaining the file is only 162 lines long, and a gate flagging that prose would have been
/// switched off rather than fixed.
pub const IGNORE_MARKER: &str = "citation-check:ignore";

/// Extensions accepted as citation targets. Upstream C++ names resolve through the upstream tree so their
/// citations get a range check too; if that tree is absent they are reported as unresolved rather than skipped,
/// because a green that silently stopped checking is the failure this corpus keeps hitting.
const TARGET_EXTS: &[&str] = &[
    "rs", "md", "cpp", "hpp", "h", "cc", "cxx", "c", "toml", "txt", "sh", "py",
];

/// How far from a cited line the anchor search looks. One line each way covers a signature whose attributes or
/// doc comment sit adjacent, without a window so wide that any identifier in the file matches.
pub const ANCHOR_WINDOW: i64 = 1;

/// A coordinate's role within a cluster, kept because the check differs by role: a range's second number is
/// part of one claim spanning lines, while a comma continuation is a separate claim about a separate line.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Role {
    /// `runs.rs:102`
    Single,
    /// `runs.rs:642-647`
    Start,
    /// the 647 above
    End,
    /// the 516 in (`runs.rs:513`, `:516`)
    Continuation,
}

/// One line coordinate inside a cluster.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct Coord {
    pub line: u32,
    pub role: Role,
    /// Byte span of the digits inside the citing line's text, when this coordinate came from parsing. A repair
    /// rewrites the number in place using this span rather than searching the line for it: a cluster such as
    /// `arena.rs:4141-4147` contains both numbers, a commit hash can share digits with either, and a search
    /// that edits the wrong occurrence is the half-applied repair this module was written to prevent. `None`
    /// means the coordinate was constructed rather than parsed (a probe from `--show`, a test fixture) and so
    /// has no place in any file to write back to.
    pub span: Option<(usize, usize)>,
}

impl fmt::Display for Coord {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let tag = match self.role {
            Role::Single => "single",
            Role::Start => "range start",
            Role::End => "range end",
            Role::Continuation => "continuation",
        };
        write!(f, ":{} ({tag})", self.line)
    }
}

/// Where a citation was written.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Site {
    pub path: PathBuf,
    pub line: u32,
    pub text: String,
}

impl Site {
    pub fn display_path(&self, root: &Path) -> String {
        self.path
            .strip_prefix(root)
            .unwrap_or(&self.path)
            .display()
            .to_string()
    }

    pub fn at(&self, root: &Path) -> String {
        format!("{}:{}", self.display_path(root), self.line)
    }
}

/// Which corpus a citation claims its file belongs to.
///
/// Narrow on purpose: it names the two corpora that a basename genuinely straddles in this workspace, `README.md`
/// and `topology.rs` among them. A wider vocabulary such as `ours`, `vendored`, or `std` would need prose
/// conventions that do not exist yet, and inventing them here would make an unrecognised note read as "no
/// claim" rather than as the ambiguity it actually is.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum Provenance {
    /// The vendored upstream C++ tree beside this repository, or the third-party trees it cites.
    Upstream,
    /// A file of this repository.
    Local,
}

/// A citation cluster: a filename, every coordinate attached to it, and the identifiers the prose used.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Citation {
    /// Basename, used for display and for the extension test that separates a missing file of ours from an
    /// unvendored C++ header.
    pub file: String,
    /// Exactly as written, including any path prefix. Needed because `fibmalloc-core/Cargo.toml` and
    /// `Cargo.toml` name different files here, and a basename search would range-check the wrong one. The retired
    /// gate hit precisely that: it matched the 22-line workspace Cargo.toml against a citation for the 26-line
    /// crate one and reported a false out-of-range.
    pub qualified: String,
    pub coords: Vec<Coord>,
    pub site: Site,
    /// Backticked spans on the citing line that look like source names, longest first. Empty means the
    /// citation carries no checkable anchor, which is counted apart from a failed anchor so an unanchored
    /// citation is never mistaken for a verified one.
    pub anchors: Vec<String>,
    /// Where the author says the cited file came from, read off a `(upstream)` or `(local)` note written
    /// immediately after the cluster.
    ///
    /// This cannot be recovered later from `qualified`: the note sits outside the matched token, and in the
    /// common code-span form it is separated by a closing backtick, as in a citation for our README followed by
    /// the word upstream in parentheses. It is also not recoverable from the candidate set, which is the whole
    /// problem - `README.md` resolves to both corpora, so resolution alone cannot tell which one a coordinate
    /// was written against.
    ///
    /// `None` means the citation is unmarked, which is the overwhelmingly common case and is not a defect. The
    /// range check treats marked and unmarked citations alike because it is ambiguity-tolerant by design; only
    /// content comparison is strict enough to need the distinction. See [`drift_target`].
    pub provenance: Option<Provenance>,
}

impl Citation {
    pub fn lines(&self) -> Vec<u32> {
        self.coords.iter().map(|c| c.line).collect()
    }

    pub fn is_range(&self) -> bool {
        self.coords.iter().any(|c| c.role == Role::Start)
    }

    /// True when the author wrote a path, which pins the file and forbids a basename fallback.
    pub fn is_qualified(&self) -> bool {
        self.qualified.contains('/')
    }
}

#[derive(Copy, Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    OutOfRange,
    /// A citation naming a file of ours that is not there. Always a defect: we control these paths.
    Unresolved,
    /// A C++ header upstream includes but does not ship in the tree we hold, such as a micron header. The
    /// retired `check-citations-sam.sh` classified these as informational UNVENDORED for the same reason, and
    /// this tool keeps that line: making them a failure would mean depending on a disposable scratch checkout
    /// of micron, which would read as clean one week and as hundreds of findings the next.
    Unvendored,
    /// Target exists but no nearby identifier from the prose appears on or beside the cited line.
    AnchorMiss,
    /// A range whose end is below its start: the exact shape a half-applied coordinate repair writes, and the
    /// shape the retired gate was structurally unable to see.
    ReversedRange,
    /// The cited line no longer holds the text it held at the baseline revision, and the engine found where
    /// that text went.
    Drift,
    /// A name that is not a file of ours and resolves, if at all, only inside a read-only third-party tree
    /// (the Rust standard library, libc), where the basename matches too many files to identify one. Reported
    /// rather than failed because the author was citing external evidence we do not own, but it is counted and
    /// surfaced so an audit that skipped a thousand citations cannot read the same as one that checked them.
    External,
}

impl Kind {
    /// Unambiguous defects, safe to assert on in a gate.
    pub fn is_hard(self) -> bool {
        matches!(
            self,
            Kind::OutOfRange | Kind::Unresolved | Kind::ReversedRange
        )
    }

    /// Heuristic or informational, reported and counted but never a failure on its own.
    pub fn is_soft(self) -> bool {
        matches!(self, Kind::AnchorMiss | Kind::Unvendored | Kind::External)
    }

    /// Count this kind into the tally.
    pub fn count(self, t: &mut Tally) {
        match self {
            Kind::OutOfRange => t.out_of_range += 1,
            Kind::Unresolved => t.unresolved_targets += 1,
            Kind::Unvendored => t.unvendored += 1,
            Kind::AnchorMiss => t.anchor_miss += 1,
            Kind::ReversedRange => t.reversed_range += 1,
            Kind::Drift => t.drift += 1,
            Kind::External => t.external += 1,
        }
    }
}

#[derive(Clone, Debug)]
pub struct Finding {
    pub citation: Citation,
    pub coord: Coord,
    pub kind: Kind,
    pub detail: String,
    /// Where the line's content now lives, when it could be located. Several values mean the old line was not
    /// unique and a human should choose rather than a tool guessing.
    pub suggests: Vec<u32>,
}

impl Finding {
    pub fn head(&self) -> String {
        format!("{:?} {} {}", self.kind, self.citation.file, self.coord)
    }
}

impl fmt::Display for Finding {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{} {}", self.head(), self.detail)?;
        match self.suggests.len() {
            0 => {}
            1 => write!(f, " -> moved to :{}", self.suggests[0])?,
            n => write!(f, " -> {n} candidate lines, ambiguous")?,
        }
        Ok(())
    }
}

/// Counts that make a summary interpretable. A gate whose denominators are invisible cannot tell "checked
/// everything, found nothing" from "matched nothing".
#[derive(Copy, Clone, Debug, Default, PartialEq, Eq)]
pub struct Tally {
    pub files_scanned: usize,
    pub lines_scanned: usize,
    pub clusters: usize,
    pub coords: usize,
    pub with_anchor: usize,
    pub without_anchor: usize,
    pub upstream: usize,
    pub ours: usize,
    pub compared: usize,
    pub findings: usize,
    pub out_of_range: usize,
    pub unresolved_targets: usize,
    pub unvendored: usize,
    pub anchor_miss: usize,
    pub reversed_range: usize,
    pub drift: usize,
    /// Clusters whose bare name resolved to more than one real file, so the coordinate was only required to be
    /// possible rather than correct for the file the author meant. Published because a green gate with a large
    /// ambiguity count makes a weaker claim than a green gate with none, and the reader cannot tell otherwise.
    pub ambiguous: usize,
    /// Files the scanner could not read. Non-zero means the audit ran over less of the tree than it claims, so
    /// `files_scanned` alone is not a sufficient denominator for a green result.
    pub read_errors: usize,
    /// Cited target files that resolved to a path but could not be read, so their coordinates were range-checked
    /// against nothing. Counted apart from `read_errors` because the two need different responses: a citing file
    /// that will not open means the scanner missed citations, while a target that will not open means found
    /// citations went unverified. Both silently reduce coverage, and both are visible here rather than inferred.
    pub target_read_errors: usize,
    /// Clusters pointing into a read-only third-party tree that could not be pinned to one file there. See
    /// `Kind::External`; the count matters because it bounds what a green audit actually proved.
    pub external: usize,
    /// Lines exempted by `IGNORE_MARKER`. Tracked because a falling hard count can otherwise be produced by a
    /// rising suppression count, and the summary has to distinguish repairs from cover-ups.
    pub ignored_lines: usize,
    /// Coordinates whose content was actually compared against a baseline revision. Only `drift` sets this.
    ///
    /// It is separate from `compared`, which counts coordinate range checks against the working tree: without
    /// it, a drift run that fetched no baseline blob at all (bad revision, no `.git`, dead batch stream)
    /// reports exactly the same numbers as a run that checked 2328 coordinates and found them all faithful.
    /// That is the vacuous-green failure in its most dangerous form, because it is indistinguishable from
    /// success in the only output a CI job reads.
    pub drift_compared: usize,
    /// True when the caller asked for a baseline comparison. Combined with `drift_compared == 0` this makes an
    /// empty drift run detectable, while a plain audit (which never compares) stays non-vacuous.
    pub drift_attempted: bool,
    /// Baseline blob requests that failed because the git stream died rather than because a path was absent.
    /// Non-zero means the comparison stopped partway, so the drift count below it is a lower bound, not a
    /// verdict.
    pub git_batch_errors: usize,
    /// Resolved clusters skipped by `drift` because the cited name denotes more than one file inside the
    /// repository, so picking one would be a guess about which document the author meant. See
    /// [`drift_target`].
    ///
    /// This is the drift-side counterpart of `ambiguous`, which is published for the range check. Counted
    /// apart from `drift_compared`, because a coordinate that was never diffed is not a coordinate that was
    /// found faithful: the two have to stay distinguishable, or a widening of the skip rule would read as a
    /// cleaner corpus. Every cluster here is still range-checked by `check` under its "true of all candidates"
    /// rule, so this bounds content comparison only, not verification.
    pub drift_ambiguous_skips: usize,
}

impl Tally {
    /// A summary that cannot be read as a pass when nothing was examined.
    ///
    /// Delegates to `vacuous_reason` so the boolean the tests assert on and the message the binary prints
    /// cannot drift apart. The earlier definition here was `clusters == 0 || compared == 0`, which contradicted
    /// the richer check below and would have failed a legitimate audit whose targets were all unvendored.
    pub fn is_vacuous(&self) -> bool {
        vacuous_reason(self).is_some()
    }

    /// Prose summary: every counter under its name, in the order a reader should see them.
    ///
    /// Delegates to `fields` so the prose summary and the JSON object cannot name different subsets of `Tally`.
    /// The two used to spell the names out separately, which meant a counter added to the struct could appear in
    /// the human output and silently never reach the machine-readable one.
    pub fn describe(&self) -> String {
        let mut out = String::new();
        for (name, value) in self.fields() {
            if !out.is_empty() {
                out.push(' ');
            }
            out.push_str(&format!("{name}={value}"));
        }
        out
    }

    /// Every counter on the tally, in one place. Scope first, then how much was comparable, then suppression,
    /// then findings by kind.
    ///
    /// The length is spelled out so that adding a field is a compile error here rather than a silently short
    /// array: a counter that never reaches `fields()` never reaches the report or the JSON, and a gate written
    /// against it would be asserting on a number nobody can observe.
    pub fn fields(&self) -> [(&'static str, usize); 25] {
        [
            ("files", self.files_scanned),
            ("lines", self.lines_scanned),
            ("clusters", self.clusters),
            ("coords", self.coords),
            ("anchored", self.with_anchor),
            ("unanchored", self.without_anchor),
            ("ours", self.ours),
            ("upstream", self.upstream),
            ("compared", self.compared),
            ("ignored", self.ignored_lines),
            ("ambiguous", self.ambiguous),
            ("read_errors", self.read_errors),
            ("target_read_errors", self.target_read_errors),
            ("findings", self.findings),
            ("out_of_range", self.out_of_range),
            ("unresolved", self.unresolved_targets),
            ("unvendored", self.unvendored),
            ("external", self.external),
            ("anchor_miss", self.anchor_miss),
            ("reversed", self.reversed_range),
            ("drift", self.drift),
            ("drift_compared", self.drift_compared),
            ("drift_attempted", self.drift_attempted as usize),
            ("git_batch_errors", self.git_batch_errors),
            ("drift_skips", self.drift_ambiguous_skips),
        ]
    }
}

/// The repository an audit reads.
#[derive(Clone, Debug)]
pub struct Repo {
    root: PathBuf,
    src: PathBuf,
    /// The tooling crate, which sits beside this repository rather than inside it. Empty when the tools are not
    /// installed next to the tree being audited, which is the case for a standalone checkout of the library.
    tools: PathBuf,
    upstream: Option<PathBuf>,
    /// Read-only source trees the documentation cites as evidence: the Rust standard library and the libc
    /// crate. These are cited constantly (`array.rs:176`, `libc .../riscv64/mod.rs:794`) and they are real
    /// files on this machine, so a coordinate pointing into them can be checked rather than waved away.
    external: Vec<PathBuf>,
    /// Basename index over the upstream tree, consulted instead of walking it per citation.
    upstream_index: NameIndex,
    /// One index per external tree, for the same reason. Kept parallel to `external` rather than folded into a
    /// map so the reported root list and the consulted index list cannot disagree about which trees exist.
    external_indexes: Vec<NameIndex>,
}

impl Repo {
    pub fn open(root: impl AsRef<Path>) -> Self {
        let root = root.as_ref().to_path_buf();
        let upstream = find_upstream(&root);
        let upstream_index = NameIndex::new(upstream.clone().unwrap_or_default());
        let external = find_external_roots();
        let external_indexes = external.iter().cloned().map(NameIndex::new).collect();
        // The tooling crate is a sibling of the repository, because it is a separate crate in the workspace and
        // the library must not depend on it. Resolved from the root rather than from the manifest directory so
        // that an audit pointed at an arbitrary checkout by `FIBMALLOC_REPO` scans that checkout's own tools.
        let tools = root
            .parent()
            .map(|p| p.join(TOOLS_DIR))
            .filter(|p| p.is_dir())
            .unwrap_or_default();
        Self {
            src: root.join("fibmalloc-core/src"),
            tools,
            upstream_index,
            external_indexes,
            upstream,
            external,
            root,
        }
    }

    pub fn external_roots(&self) -> &[PathBuf] {
        &self.external
    }

    /// Where the tooling crate lives, for reporting. Empty when it is not present beside this tree.
    pub fn tools_dir(&self) -> &Path {
        &self.tools
    }

    /// Locate the repository, via the shared resolver in [`crate::repo`]: `FIBMALLOC_REPO`, then the tooling
    /// crate's sibling, then walking up from the working directory. A gate that quietly fell back to a different
    /// tree would report a verdict about files nobody intended to check, so resolution is explicit and reported.
    pub fn discover() -> Option<Self> {
        crate::repo::root().map(Self::open)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn upstream(&self) -> Option<&Path> {
        self.upstream.as_deref()
    }

    /// Files whose text is scanned. Quarantined captures are excluded from the citing set: a capture records
    /// what was on screen at one moment, and its citations were true then.
    ///
    /// The tooling crate's sources are included even though they are outside the root, because they were inside
    /// the corpus before: `fibmalloc-core/src` covered `src/tools/`, which is where these files lived. Their
    /// prose is the densest set of coordinates in the workspace - the mutation catalogue names the exact lines of
    /// `arena.rs` it edits - and a move that stopped scanning them would turn a real check into a silent one.
    ///
    /// The gate tests are deliberately not scanned, here or in `fibmalloc-core`, and that is not an oversight.
    /// A gate proves it can detect a broken citation by containing one: `synth_repo_sam` plants coordinates that
    /// must be wrong, and the bare sweep's fixture file names names that cannot exist anywhere, at line numbers
    /// past the end of any candidate. Auditing that text would report a working test as a defect, so the
    /// assertion files stay outside the corpus while the engines they drive stay inside it.
    pub fn scan_files(&self) -> Vec<PathBuf> {
        let mut out = Vec::new();
        for dir in SCAN_DIRS {
            collect(&self.root.join(dir), &mut out);
        }
        for f in ROOT_SCAN_FILES {
            // Not `collect`. That walker runs at min depth 1, which on a plain-file root yields no entries at
            // all, so routing a single file through it adds nothing to the corpus and looks exactly like
            // success. Measured: the count stayed at 65 files until this branch was written directly.
            let p = self.root.join(f);
            if p.is_file() {
                out.push(p);
            }
        }
        if !self.tools.as_os_str().is_empty() {
            collect(&self.tools.join("src"), &mut out);
        }
        out.sort();
        out
    }

    /// Every file a citation could mean, deduped.
    ///
    /// Two rules matter here, and both came from defects the shell gate already paid for.
    ///
    /// A name written with a path (`fibmalloc-core/Cargo.toml`) is answered only from the roots it could
    /// legitimately prefix. A basename fallback would match a same-named file elsewhere and range-check the
    /// wrong file; that is how the old tool reported a false out-of-range against a correct citation.
    ///
    /// A bare basename is checked against every file it could denote, because `README.md`, `build.rs` and
    /// `mpsc_free.hpp` exist on both sides of this project. Resolving by search order picks one root and then
    /// reports good citations as broken. The caller's invariant is that a coordinate fails only when it is
    /// impossible for all candidates, which keeps a fabricated number detectable while dropping the ambiguity.
    pub fn candidates(&self, cite: &Citation) -> Vec<PathBuf> {
        let name = &cite.file;
        let ext = name.rsplit('.').next().unwrap_or("");
        if !TARGET_EXTS.contains(&ext) {
            return Vec::new();
        }
        note_resolution();
        let mut out: Vec<PathBuf> = Vec::new();
        if cite.is_qualified() {
            let rel = cite.qualified.strip_prefix("./").unwrap_or(&cite.qualified);
            push_file(&mut out, self.root.join(rel));
            if let Some(up) = &self.upstream {
                push_file(&mut out, up.join(rel));
            }
            // Also accept the basename inside our own src, since `src/arena.rs:12` is written both ways here.
            if ext == "rs" {
                push_file(&mut out, self.src.join(name));
            }
            return out;
        }
        if ext == "rs" {
            push_file(&mut out, self.src.join(name));
        }
        for dir in [
            "docs-sam",
            "scripts",
            "probes-sam",
            "fibmalloc-core/tests",
            "",
        ] {
            let p = if dir.is_empty() {
                self.root.join(name)
            } else {
                self.root.join(dir).join(name)
            };
            push_file(&mut out, p);
        }
        // The tooling crate holds files the corpus cites by basename (`citation.rs`, `mutate.rs`, `bare.rs`), and
        // since the move those names exist only there. Without this the documents that reference a tool would
        // report their own tool as unvendored, which is a new false positive created by a refactor that changed
        // no citation text.
        if !self.tools.as_os_str().is_empty() {
            for dir in ["src", "src/bin", "tests", ""] {
                let p = if dir.is_empty() {
                    self.tools.join(name)
                } else {
                    self.tools.join(dir).join(name)
                };
                push_file(&mut out, p);
            }
        }
        // A path-qualified name can also denote a file in a read-only third-party tree, and the qualifier is
        // specific enough to pin it: `library/core/src/ptr/mod.rs` is one file, while the bare `mod.rs` is 495
        // of them. Only the qualified form is searched here, for exactly that reason.
        if cite.is_qualified() {
            let rel = cite.qualified.strip_prefix("./").unwrap_or(&cite.qualified);
            for base in &self.external {
                push_file(&mut out, base.join(rel));
            }
        }
        // The upstream search is deliberately not filtered by extension. Limiting it to C++ looked reasonable
        // and was wrong: upstream also has README.md and scripts/check.py, and confining the search to our own
        // tree turned ten correct citations into out-of-range findings on the first full run.
        if let Some(up) = &self.upstream {
            for sub in ["src", "tests", "benches", "scripts", "external", ""] {
                let p = if sub.is_empty() {
                    up.join(name)
                } else {
                    up.join(sub).join(name)
                };
                push_file(&mut out, p);
            }
            // Deeper nesting, bounded: micron's headers are cited by bare basename, so a fixed probe list is
            // not enough. Answered from the per-root index rather than a walk per name, which is what turned
            // 3886 searches over the same directories into 3886 map lookups. Depth 5 is the limit the previous
            // search used, kept so a header nested deeper than that is still treated as unresolved rather than
            // silently accepted as a target.
            if out.is_empty() {
                for hit in self.upstream_index.find(name, 5) {
                    push_file(&mut out, hit);
                }
            }
        }
        out
    }
}

fn push_file(out: &mut Vec<PathBuf>, p: PathBuf) {
    if p.is_file() && !out.contains(&p) {
        out.push(p);
    }
}

/// Memoised candidate lists, keyed by the basename a citation spelled and holding the answers per qualified
/// spelling. `Arc<[PathBuf]>` so a shared answer is one increment rather than a clone of a dozen paths.
type MemoEntries = Vec<(String, Arc<[PathBuf]>)>;

/// Memo for `Repo::candidates_cached`, holding everything the resolution is allowed to read.
///
/// Both the basename and the as-written qualifier are part of the identity, because they deliberately resolve
/// differently: `arena.rs` searched bare may match several roots, while `fibmalloc-core/src/arena.rs` is
/// pinned to one. Keying on the basename alone would let the first citation seen for a name decide the answer
/// for every later spelling of it, which is the same class of bug the qualified-path check exists to prevent.
///
/// Shelved by basename with the spellings linear inside, rather than a map on a tuple key, so a lookup borrows
/// the citation's own strings. A tuple key needs an owned copy per lookup, and the corpus has thousands of
/// clusters, so that is thousands of allocations made purely to discover an answer already in the map. The
/// ratio that makes this worth it - clusters to distinct spellings - is asserted live by
/// `gate_resolver_work_sam` rather than recorded here, because a number written into a comment stops being true
/// the day someone adds a document. A single name is cited in only a handful of spellings, so the inner scan
/// stays short.
///
/// The answer is handed back as an `Arc` slice instead of a borrow or a `Vec` clone because callers keep the
/// resolved list alongside its citation across two passes: parsing, then range-checking once the target files
/// are read. A borrow would fight the memo's own mutability in the first pass, and a `Vec` clone would allocate
/// on every cache hit, which is the cost being removed. A reference count is one increment.
#[derive(Default)]
pub struct CandidateMemo {
    by_name: BTreeMap<String, MemoEntries>,
}

impl CandidateMemo {
    /// Cached resolution: compute `f` once per distinct (basename, spelling) pair and hand back the stored
    /// list on every later sighting. An empty slice answers a name no candidate file matches, so callers can
    /// treat "nothing" uniformly without a second lookup.
    pub fn get_or_insert_with(
        &mut self,
        cite: &Citation,
        resolve: impl FnOnce(&Citation) -> Vec<PathBuf>,
    ) -> Arc<[PathBuf]> {
        // Looked up by `&str` so a hit allocates nothing. Going through `entry` would clone the basename on
        // every cluster, which is the cost this memo exists to remove; a key is built only the first time a
        // name is seen.
        let miss = self
            .by_name
            .get(cite.file.as_str())
            .is_none_or(|s| !s.iter().any(|(q, _)| q == &cite.qualified));
        if miss {
            let paths: Arc<[PathBuf]> = resolve(cite).into();
            self.by_name
                .entry(cite.file.clone())
                .or_default()
                .push((cite.qualified.clone(), paths));
        }
        self.by_name
            .get(cite.file.as_str())
            .and_then(|s| s.iter().rev().find(|(q, _)| q == &cite.qualified))
            .map_or_else(|| Arc::from(Vec::new()), |(_, p)| p.clone())
    }
}

/// Counts the work the resolver actually did, so a performance regression can be gated on a number rather
/// than on a wall-clock measurement. Timings on this machine vary by more than a factor of two between the
/// same binary and the same tree (11 ms and 520 ms were both observed for one audit as files landed), and a
/// gate that compares against a noisy threshold either flakes or is set so loose it never fires. Call counts
/// are exact, so `gate_resolver_work_sam` can assert an upper bound that only a real regression can break.
///
/// One field per mechanism whose failure mode is otherwise invisible:
///
/// * `walks`: times a tree was walked to build an index. The index is built once per root, so this stays small
///   and its growth is the signal that reuse broke.
/// * `resolutions`: candidate resolutions past the extension filter. Each costs roughly a dozen `join`
///   allocations and a dozen `is_file` stats, so this is the counter that tracks cost. It should equal the
///   number of distinct citation spellings in the corpus, which `gate_resolver_work_sam` recounts rather than
///   assumes; a run resolving near the cluster count has thrown away the memo.
/// * `blob_fetches` and `batch_processes`: counted together because the interesting quantity is their ratio.
///   Many blobs through one process is batching; one blob per process is the `git show` loop that cost ~500 ms,
///   and wall-clock alone cannot tell a small batched run from an accidentally unbatched one.
/// * `names_queried`: index lookups by name, kept because a near-per-cluster value means a caller is asking the
///   index instead of the memo.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Work {
    /// Index lookups performed by name.
    pub names_queried: usize,
    /// Tree walks performed to build an index.
    pub walks: usize,
    /// Baseline blobs requested from git.
    pub blob_fetches: usize,
    /// Candidate resolutions that got past the extension filter.
    pub resolutions: usize,
    /// Batch processes started.
    pub batch_processes: usize,
}

// Counters are thread-local, which is what makes them usable as gate assertions.
//
// They were `static AtomicUsize` first, and that was wrong: the test harness runs cases on separate threads
// in one process, so a global counter sums every test that audits the tree. `gate_resolver_work_sam` then
// failed with 425 resolutions while the same test run alone reported a passing number, and the failure was
// scheduling-dependent, which is worse than no assertion at all because it teaches people to re-run rather
// than to read.
//
// Per-thread is the right scope for the quantity being measured, which is "what did this one audit do", and
// the engine never spawns a thread of its own, so an audit cannot scatter its counts across workers. Each
// increment sits on a path that already allocates or stats: an index query, a tree walk, a blob fetch, a
// process spawn. None of them run per line, so the `Cell` access is free next to the work it observes.
thread_local! {
    static COUNTERS: Cell<Work> = const { Cell::new(Work {
        names_queried: 0,
        walks: 0,
        blob_fetches: 0,
        resolutions: 0,
        batch_processes: 0,
    }) };
}

/// Add one to a single counter. `field` names which, so call sites read as intent.
fn bump(field: fn(&mut Work)) {
    COUNTERS.with(|c| {
        let mut w = c.get();
        field(&mut w);
        c.set(w);
    });
}

pub(crate) fn note_name_queried() {
    bump(|w| w.names_queried += 1);
}
pub(crate) fn note_walk() {
    bump(|w| w.walks += 1);
}
pub(crate) fn note_blob_fetch() {
    bump(|w| w.blob_fetches += 1);
}
pub(crate) fn note_resolution() {
    bump(|w| w.resolutions += 1);
}
pub(crate) fn note_batch_process() {
    bump(|w| w.batch_processes += 1);
}

/// Reset the counters for this thread, so an assertion bounds one audit instead of everything the thread has
/// done. Only meaningful immediately before the run being measured.
pub fn reset_counters() {
    COUNTERS.with(|c| c.set(Work::default()));
}

/// Snapshot of this thread's counters.
pub fn counters() -> Work {
    COUNTERS.with(Cell::get)
}

/// Basename to (depth, path) for one tree, filled on first use and shared. `Arc` so cloning an index keeps the
/// same walk rather than re-running it.
type NameEntries = BTreeMap<String, Vec<(u32, PathBuf)>>;

/// Basename-to-paths index over one directory tree, built at most once per root.
///
/// This replaced a bounded-depth recursive search that ran once per unresolved citation. The bound was the
/// wrong lever: it limited how deep a single search went, not how many searches happened. A run over this
/// repository issued 3886 of them, each re-reading the same directories, which is why an audit that should
/// cost milliseconds cost half a second. Walking once and answering from memory turns that into a lookup.
///
/// Depth is recorded per entry rather than enforced by refusing to descend, so each call site keeps its own
/// limit. The upstream search wants depth 5 and the external search wants 8; a single flat set of names would
/// have quietly widened the first into the second, and a deeper match would then be accepted as a citation
/// target where the old code would have called the citation unvendored.
///
/// All matches are kept, not the first found. The old search returned whichever hit came first in
/// `read_dir` order, which is filesystem-dependent; a name present in two directories resolved to an
/// arbitrary one, and the coordinate check then ran against a file the author may not have meant. Answering
/// with every candidate means the invariant "fails only when impossible for all of them" does the work
/// instead, which is both deterministic and less likely to report a good citation as broken.
#[derive(Clone, Debug)]
struct NameIndex {
    root: PathBuf,
    inner: Arc<OnceLock<NameEntries>>,
}

impl NameIndex {
    /// Cheap and lazy: nothing is read until the first query, because most runs never resolve a bare name
    /// outside the fixed probe directories.
    fn new(root: PathBuf) -> Self {
        Self {
            root,
            inner: Arc::new(OnceLock::new()),
        }
    }

    fn entries(&self) -> &BTreeMap<String, Vec<(u32, PathBuf)>> {
        self.inner.get_or_init(|| {
            note_walk();
            // One depth budget for the widest use (external, depth 8). Narrower callers filter on the recorded
            // depth, so this does not change any answer, only how far the walk is willing to go.
            build_name_index(&self.root, MAX_INDEX_DEPTH)
        })
    }

    /// Paths at or above `depth` with this basename, sorted so the answer does not depend on readdir order.
    fn find(&self, name: &str, depth: u32) -> Vec<PathBuf> {
        note_name_queried();
        let mut hits: Vec<PathBuf> = self
            .entries()
            .get(name)
            .map(|v| {
                v.iter()
                    .filter(|(d, _)| *d <= depth)
                    .map(|(_, p)| p.clone())
                    .collect()
            })
            .unwrap_or_default();
        hits.sort();
        hits
    }

    /// Whether the tree holds this basename at any depth, for the "is this citation about std?" question,
    /// which is a membership test rather than a resolution and so takes no position as an answer.
    fn has(&self, name: &str, depth: u32) -> bool {
        note_name_queried();
        self.entries()
            .get(name)
            .is_some_and(|v| v.iter().any(|(d, _)| *d <= depth))
    }
}

/// Deepest level an index is willing to record. The external trees are rooted at `.../library` and `.../libc
/// -x.y.z/src`, and the old search used depth 8 there, so this keeps the union of what callers asked for.
const MAX_INDEX_DEPTH: u32 = 8;

/// Records every file under `root` by basename, to the depth `max`.
///
/// `walkdir` does the traversal. It replaced a hand-written recursion of the same shape once the two were shown
/// to agree exactly on the repository tree and on the external ones (4439 entries each way, zero errors) at a
/// fifth of the time, and the ordering that recursion was written to preserve is not observable anyway: callers
/// sort their hits.
///
/// Two behaviours had to survive the change:
///
/// * Depth, counted relative to `root`, because callers filter on it. A child of the root is depth one in both
///   the old code and this, and `max_depth` stops the walk at the same eight levels the recursion did.
/// * Links. The standard library is reached through a toolchain path that may be a link, so the walk follows
///   them, and `walkdir` detects the cycles that creates and reports them as errors rather than looping - which
///   is why no visited set is threaded through here. With links followed, the entry type describes the target,
///   so a link to a directory is a directory, matching what `Path::is_dir` answered before.
///
/// `.git` is skipped as a directory. It is not a citation target, and including it wasted reads on every one of
/// the thousands of former searches and let a name inside object storage count as evidence that a citation was
/// vendored somewhere. Only a `.git` *directory* is skipped: a `.git` file, which is what a submodule or a
/// linked worktree leaves behind, is still recorded, because it has a name a citation could legitimately use.
fn build_name_index(root: &Path, max: u32) -> NameEntries {
    let mut map: NameEntries = BTreeMap::new();
    for e in WalkDir::new(root)
        .follow_links(true)
        .max_depth(max as usize)
        .min_depth(1)
        .into_iter()
        .filter_entry(|e| !(e.file_type().is_dir() && e.file_name() == ".git"))
    {
        let Ok(e) = e else { continue };
        let name = match e.file_name().to_str() {
            Some(n) => n.to_string(),
            None => continue,
        };
        if e.file_type().is_dir() {
            continue;
        }
        if !e.file_type().is_file() {
            // A broken link resolves to no type at all. The old code recorded anything that was not a directory
            // as a file, so a dangling link entered the index and later produced a read error; leaving it out
            // reports the name as absent, which is the more honest answer. No tree in this corpus has a broken
            // link today, so this changes no result, only the shape of a failure that cannot currently occur.
            continue;
        }
        // Keyed on the exact file name, never a stem. `mod.rs` and a directory called `mod` must not collide,
        // and a citation always names the file it means.
        map.entry(name)
            .or_default()
            .push((e.depth() as u32, e.path().to_path_buf()));
    }
    map
}

/// Where the upstream tree lives, mirroring `check-citations-sam.sh` exactly.
///
/// An explicit `UPSTREAM` wins and is honoured even when it names a directory that does not exist: the caller set
/// it deliberately, so falling back to a discovered tree would screen a different source of truth than the one
/// they asked for and print a pass over it. Only an unset or empty `UPSTREAM` allows the ancestor walk. Same
/// convention as [`crate::repo::root`] for `FIBMALLOC_REPO`, for the same reason.
pub(crate) fn find_upstream(root: &Path) -> Option<PathBuf> {
    if let Some(v) = std::env::var_os("UPSTREAM") {
        let p = PathBuf::from(v);
        if !p.as_os_str().is_empty() {
            return p.is_dir().then_some(p);
        }
    }
    let mut d = Some(root.to_path_buf());
    while let Some(dir) = d {
        for cand in [
            dir.join("fibmalloc-upstream-sam"),
            dir.parent()?.join("fibmalloc-upstream-sam"),
        ] {
            if cand.is_dir() {
                return Some(cand);
            }
        }
        d = dir.parent().map(|p| p.to_path_buf());
    }
    None
}

/// Every scannable file under `dir`.
///
/// A directory named `vendored` is not entered. That name is where a future in-tree vendoring of upstream sources
/// would live; citing line numbers against a copy we do not version-control is the failure the `Unvendored`
/// classification exists to describe, so the scanner stays out of it. No such directory exists in the tree today,
/// which makes this a forward-looking exclusion rather than one that changes any current result.
///
/// Symlinks are followed because the hand-written recursion this replaced classified entries with `Path::is_dir`,
/// which resolves them, so a linked directory was descended into before and is descended into now. The old
/// version would have looped forever on a cycle; `walkdir` detects one and yields an error, which the flattening
/// below discards.
fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in WalkDir::new(dir)
        .follow_links(true)
        .min_depth(1)
        .into_iter()
        .filter_entry(|e| !(e.file_type().is_dir() && e.file_name() == "vendored"))
        .flatten()
    {
        if !e.file_type().is_file() {
            continue;
        }
        let p = e.path();
        if !p
            .extension()
            .is_some_and(|x| SCAN_EXTS.contains(&x.to_string_lossy().as_ref()))
        {
            continue;
        }
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if is_quarantined(name) {
            continue;
        }
        out.push(p.to_path_buf());
    }
}

/// Quarantined capture names, matching the exclusion the retired shell gate used so the two scanners could not
/// disagree about scope during the transition.
///
/// The citation register's macro surface is added here by owner directive (23 Dec 2026): it is a generated
/// artefact whose whole purpose is to hold coordinates and inert tokens outside the sources, so auditing it as
/// prose would flag the register itself as a corpus of bad citations. Its coordinates are tuples
/// (`("arena.hpp", 1185, 1195)`) rather than cluster-shaped text, but the header line names the register
/// document, and an unnumbered file reference is something this engine does report.
fn is_quarantined(name: &str) -> bool {
    let Some(stem) = name.strip_suffix(".rs") else {
        return false;
    };
    stem.contains("wip") || stem == "arena-recovered-sam" || stem == "citation_register_sam"
}

/// Parse every citation cluster on one line.
///
/// A cluster is `name.ext:NNN` followed by any number of continuations, where a continuation is a run of
/// punctuation from the set this corpus actually uses - backtick, hyphen, slash, comma, space - and then
/// `:NNN`. Writing this as a scanner rather than a regex is what makes the continuation representable at all:
/// a regex that matches the first coordinate and stops is precisely the instrument being replaced.
pub fn parse_clusters(text: &str, site: Site) -> Vec<Citation> {
    let b = text.as_bytes();
    let mut out = Vec::new();
    let mut i = 0usize;
    while i < b.len() {
        let Some((name, full, name_end)) = read_file_name(text, b, i) else {
            i += 1;
            continue;
        };
        if name_end >= b.len() || b[name_end] != b':' {
            i = (name_end + 1).max(i + 1);
            continue;
        }
        let Some((first, after)) = read_u32(text, b, name_end + 1) else {
            i = (name_end + 1).max(i + 1);
            continue;
        };
        let mut c = Citation {
            file: name.to_string(),
            qualified: full.to_string(),
            coords: vec![Coord {
                line: first,
                role: Role::Single,
                span: Some((name_end + 1, after)),
            }],
            site: site.clone(),
            anchors: Vec::new(),
            provenance: None,
        };
        let mut k = after;
        while let Some((sep, num_at)) = read_separator(text, b, k) {
            let Some((num, after2)) = read_u32(text, b, num_at) else {
                break;
            };
            let role = if c.coords.len() == 1 && sep.dash {
                c.coords[0].role = Role::Start;
                Role::End
            } else {
                Role::Continuation
            };
            c.coords.push(Coord {
                line: num,
                role,
                span: Some((num_at, after2)),
            });
            k = after2;
        }
        c.anchors = anchors(text);
        c.provenance = read_provenance(b, text, k);
        out.push(c);
        i = k.max(i + 1);
    }
    out
}

/// Read a `(upstream)` or `(local)` note written immediately after a citation cluster.
///
/// "Immediately" is deliberately tight: one optional closing backtick, then spaces, then the parenthesis. A note
/// separated by further prose may belong to something else, and a scanner that hunted for the nearest
/// parenthesis in either direction would eventually attach a marker to the wrong cluster and redirect a
/// citation to a different corpus than the author wrote.
pub fn read_provenance(b: &[u8], text: &str, at: usize) -> Option<Provenance> {
    let mut i = at;
    if b.get(i) == Some(&b'`') {
        i += 1;
    }
    while b.get(i) == Some(&b' ') {
        i += 1;
    }
    if b.get(i) != Some(&b'(') {
        return None;
    }
    // `i` is the byte index of an ASCII `(`, so `text[i..]` is a boundary. The search starts after it so an
    // empty pair of parentheses cannot match itself.
    let close = text[i + 1..].find(')')?;
    match text[i + 1..i + 1 + close]
        .trim()
        .to_ascii_lowercase()
        .as_str()
    {
        "upstream" => Some(Provenance::Upstream),
        "local" => Some(Provenance::Local),
        _ => None,
    }
}

/// What separated two coordinates. `dash` marks a range, which changes both the role of the numbers and how
/// the anchor is checked: a range is one claim about a span, not two claims about two lines.
#[derive(Copy, Clone, Debug)]
struct Sep {
    dash: bool,
}

/// Consume the punctuation (and the word `and`) between coordinates, returning where the next number starts.
/// The corpus names a file once and then writes the rest of the coordinates bare, as in `arena.rs` followed by
/// `:151`, `:197`, `:393` and `:156`, so a bare-word connector is part of the grammar and not noise. `to` never
/// appears in that position, so it is deliberately absent rather than speculative.
///
/// A range end may be written with or without a second colon. `arena.rs:29-35` is by far the most common form
/// in this corpus (479 occurrences against 168 colon-prefixed continuations), so requiring the colon would
/// silently drop the end of every one of them - the same class of blindness this tool exists to remove.
/// Matching is over characters, not bytes. The byte-wise version tested `b[i] == b'-'`, and an en dash is the
/// three bytes `E2 80 93`: it matched no separator, was not a `:`, so the loop stopped and this returned `None`.
/// A cluster written as `arena.rs:943`-`:954` with an en dash therefore truncated to its first coordinate and
/// drift compared one number instead of two, reporting clean. UTF-8 is the norm in every file this tool reads,
/// so the separator set has to decode rather than inspect bytes. The cost is taking `text` beside `b`, which the
/// caller already has.
fn read_separator(text: &str, b: &[u8], at: usize) -> Option<(Sep, usize)> {
    let mut i = at;
    let mut dash = false;
    while let Some(ch) = char_at(text, i) {
        if matches!(ch, '`' | '/' | ',' | ' ') {
            i += ch.len_utf8();
            continue;
        }
        if is_dash(ch) {
            dash = true;
            i += ch.len_utf8();
            continue;
        }
        // The word `and` in either case, only as a whole word. The surrounding-character tests are part of the
        // same condition rather than a nested `if`, because falling out of the inner test has to reach `break`.
        let is_and = i + 3 <= b.len()
            && b[i..i + 3].eq_ignore_ascii_case(b"and")
            && (i == 0 || b[i - 1] == b' ' || b[i - 1] == b'`')
            && b.get(i + 3).is_some_and(|c| *c == b' ' || *c == b'`');
        if is_and {
            i += 3;
            continue;
        }
        break;
    }
    // A range end may be `:16` or a bare `16`; a continuation must be colon-prefixed.
    if b.get(i) == Some(&b':') {
        return Some((Sep { dash }, i + 1));
    }
    if dash && b.get(i).is_some_and(|c| c.is_ascii_digit()) {
        return Some((Sep { dash: true }, i));
    }
    None
}

/// The character starting at byte `i`, or `None` past the end. Only ever called on a UTF-8 boundary, because
/// every advance in this file moves by `len_utf8` of the character it consumed or lands on an ASCII byte.
fn char_at(text: &str, i: usize) -> Option<char> {
    text.get(i..).and_then(|s| s.chars().next())
}

/// Dashes this corpus uses to join the ends of a range. `U+2011` is absent because it has no occurrence in the
/// tree, and a separator nobody has seen cannot be checked against the text the grammar is meant to read.
fn is_dash(c: char) -> bool {
    matches!(c, '-' | '\u{2013}' | '\u{2014}')
}

/// Every backticked span on the line that looks like a source name. Markdown code is this corpus's own marker
/// for "a name from the source", which is what makes the check mechanical instead of a guess about English.
/// Citation-shaped spans are dropped: a cluster quoting itself must not satisfy its own anchor.
fn anchors(text: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut inside = false;
    let mut cur = String::new();
    for ch in text.chars() {
        if ch == '`' {
            if inside {
                if is_anchor_token(&cur) && !looks_like_citation(&cur) {
                    found.push(cur.clone());
                }
                cur.clear();
            }
            inside = !inside;
            continue;
        }
        if inside {
            cur.push(ch);
        }
    }
    found.sort_by(|a, b| b.chars().count().cmp(&a.chars().count()).then(a.cmp(b)));
    found.dedup();
    found
}

/// True for spans that are themselves coordinates rather than names, in the forms FILE.ext:LINE, :LINE,
/// FILE.ext:LINE-LINE and :LINE-LINE.
///
/// The dash form is the reason this function exists in its current shape. `is_anchor_token` accepts a span
/// containing punctuation, so a backticked range that a citation is *already* making passes as an independent
/// anchor and then has to be located as literal text inside the cited lines - which no source file can contain.
/// That is 105 of the 541 anchor misses measured in this corpus, every one of them the tool disputing its own
/// notation rather than reporting anything about the code.
///
/// Spelled without backticks here on purpose. This file is one of the documents the gate scans, so any
/// coordinate-looking span in this comment would itself become a citation the tool has to verify, and a
/// doc comment is not the place to assert facts about other files' line numbers.
fn looks_like_citation(s: &str) -> bool {
    if !s.contains(':') || !(s.contains('.') || s.starts_with(':')) {
        return false;
    }
    // Splitting on the last colon and then allowing an optional dash-number is what catches the range. Testing
    // the tail for "all digits" alone, as this function previously did, leaves the range unrecognised because
    // of the hyphen, so the span survived as an anchor.
    let tail = s.rsplit(':').next().unwrap_or("");
    let (num, rest) = match tail.split_once('-') {
        Some((a, b)) => (a.trim(), Some(b.trim())),
        None => (tail.trim(), None),
    };
    // Both halves must be plain line numbers, so a bare colon-number and a colon-number range qualify while a
    // hyphenated name ending in a number, or arithmetic prose, does not. The trimming is so a spaced range
    // counts as a citation too: before it, that form was excluded only by accident, because `is_anchor_token`
    // demands a letter in every word and rejects a lone hyphen. Leaving the two predicates disagreeing about
    // the same shape means a future relaxation of the token rule would silently turn every spaced range into
    // an unfalsifiable anchor, which is the defect being fixed here.
    let digits = |t: &str| !t.is_empty() && t.bytes().all(|c| c.is_ascii_digit());
    digits(num) && rest.is_none_or(digits)
}

/// Only tokens that plausibly name a source entity. `pub fn back`, `Direct::capacity` and `const fn right`
/// qualify - a backticked signature with spaces is the most precise anchor the corpus offers, because it
/// cannot occur by accident. A bare number, a byte count, and prose do not.
fn is_anchor_token(s: &str) -> bool {
    let n = s.chars().count();
    if !(3..=64).contains(&n) {
        return false;
    }
    // Words must be identifier-ish: this rejects `a line no document cites` while accepting
    // `if let Err(e) = self.alloc`.
    s.split_whitespace().all(|w| {
        w.chars().all(|c| {
            c.is_ascii_alphanumeric()
                || matches!(
                    c,
                    '_' | ':'
                        | '.'
                        | '-'
                        | '<'
                        | '>'
                        | '('
                        | ')'
                        | '['
                        | ']'
                        | '!'
                        | '*'
                        | '&'
                        | '#'
                        | '='
                )
        }) && w.chars().any(|c| c.is_ascii_alphabetic())
    })
}

/// Read a `name.ext` token. Accepts a path qualifier, so `fibmalloc-core/src/arena.rs:12` yields basename
/// `arena.rs` and qualified `fibmalloc-core/src/arena.rs`, and requires a known extension so a sentence ending
/// in `etc.:` does not become a file.
///
/// The stem may begin with a digit. It used to be required to begin with a letter or `_`, which was meant to keep
/// version strings out, and it did the opposite of what it looked like: `parse_clusters` retries at the next byte
/// whenever this returns `None`, so a real file named `2026-12-17_1759EST-workspace-tooling.md` was not skipped.
/// The scan resumed inside its own name and matched `_1759EST-workspace-tooling.md`, a truncated basename derived
/// from a real file by deleting its prefix. Every date-prefixed cycle report was therefore reported as `Unresolved`
/// under a filename that has never existed, and no written form of the citation could resolve, because the name the
/// resolver was handed was wrong before resolution began. Versions are already excluded by the extension test: a
/// trailing `:` after `1.2.3` leaves `3`, which is not in `TARGET_EXTS`.
fn read_file_name<'a>(text: &'a str, b: &'a [u8], at: usize) -> Option<(&'a str, &'a str, usize)> {
    let mut e = at;
    while e < b.len() && (b[e].is_ascii_alphanumeric() || matches!(b[e], b'_' | b'-' | b'.' | b'/'))
    {
        e += 1;
    }
    if e == at {
        return None;
    }
    let tok = &text[at..e];
    let base = tok.rsplit('/').next().unwrap_or(tok);
    let dot = base.rfind('.')?;
    let ext = &base[dot + 1..];
    if !TARGET_EXTS.contains(&ext) {
        return None;
    }
    let stem = &base[..dot];
    if stem.is_empty() {
        return None;
    }
    // Both forms are returned: the basename for extension classification and display, the full token so a
    // path-qualified citation cannot be answered by a same-named file somewhere else in the tree.
    Some((base, tok, e))
}

fn read_u32(text: &str, b: &[u8], at: usize) -> Option<(u32, usize)> {
    let mut e = at;
    while e < b.len() && b[e].is_ascii_digit() {
        e += 1;
    }
    if e == at {
        return None;
    }
    text[at..e].parse::<u32>().ok().map(|v| (v, e))
}

/// Whether a line can possibly carry a citation, used to skip ~70% of scanned lines before any parsing.
///
/// The condition is necessary, not merely likely: `parse_clusters` only ever emits a coordinate when
/// `read_u32` succeeds at the byte immediately after a colon, and `read_u32` returns `None` unless that byte is
/// an ASCII digit. So a line with no `:` followed by a digit cannot yield a citation however the rest of the
/// line reads, and skipping it cannot hide a broken citation.
///
/// Getting this wrong would be the worst possible failure for this tool, because a prefilter that is too
/// eager produces a green run that quietly stopped checking. `gate_prefilter_is_conservative_sam` therefore
/// does not test this function directly: it runs the real parser over every scanned line with and without the
/// filter and asserts the citation sets are identical, so the claim is checked against the parser's actual
/// behaviour rather than against my reading of it.
pub fn may_have_citation(line: &str) -> bool {
    let b = line.as_bytes();
    b.windows(2).any(|w| w[0] == b':' && w[1].is_ascii_digit())
}

/// Line N, 1-based, or None past EOF.
pub fn line_at(lines: &[String], n: u32) -> Option<&str> {
    if n == 0 {
        return None;
    }
    lines.get((n - 1) as usize).map(String::as_str)
}

/// Split raw file or blob bytes into the lines a citation coordinate numbers, into a caller-owned `Vec`.
///
/// `str::lines` semantics rather than `split('\n')`: a file ending in a newline yields no trailing empty line,
/// and a trailing `\r` is dropped only when a `\n` was dropped with it. That is the same rule `BufRead::lines`
/// applies, which is what makes this agree with the two file readers by construction rather than by coincidence.
/// The agreement matters because a drift comparison matches working line N against baseline line N: it reads the
/// same file two ways, the working copy through `read_lines` and the baseline through `BlobBatch`, and any
/// disagreement about where a line ends reports drift in every citation in an affected file and points each
/// suggestion at a coordinate that does not exist. That is a contract between functions the type system cannot
/// check, so `gate_line_endings_agree_across_drift_sam` checks it, including the cases a naive trim gets wrong:
/// a bare `\r` at end of file is content, and a run of carriage returns is not a terminator repeated.
///
/// Invalid UTF-8 is decoded lossy here, deliberately unlike `read_lines`. A blob arrives from git as bytes with
/// no guarantee attached, and dropping a whole baseline file over one stray byte would silently shrink drift
/// coverage; line counting is a byte-level property, so the coordinates stay right either way.
///
/// Takes the destination so `BlobBatch` can keep one `Vec` for a whole run, whose capacity survives the clear,
/// rather than allocating a fresh one per blob.
pub fn fill_lines(bytes: &[u8], out: &mut Vec<String>) {
    out.clear();
    out.extend(String::from_utf8_lossy(bytes).lines().map(str::to_string));
}

/// Convenience wrapper over `fill_lines` for a caller that wants ownership.
pub fn split_lines(bytes: &[u8]) -> Vec<String> {
    let mut out = Vec::new();
    fill_lines(bytes, &mut out);
    out
}

/// Read a file as lines, buffered.
///
/// Streaming through a `BufReader` rather than `read_to_string` plus `split('\n')` fixes an off-by-one as well
/// as the I/O shape. A file ending in a newline splits into one extra empty element, so a `README.md` that was
/// 136 lines long reported a length of 137, and a citation to line 137 passed as in range against a file that
/// has no such line. The gate was lenient by exactly one line on every target it checked. `lines()` agrees with
/// `sed -n 'Np'` on the last line, which is the coordinate convention citations actually use, and it strips the
/// trailing end-of-line characters from every line so the stored text is content and nothing else.
///
/// Lines are retained because a coordinate is resolved by number, which needs them resident. Each kept line
/// costs one allocation sized to that line, managed by `BufReader`.
///
/// A file that is not valid UTF-8 returns `Err` instead of decoding lossily, which is the safer contract for
/// this tool: the caller counts it in `Tally::read_errors`, and `vacuous_reason` refuses to certify a run that
/// could not read a file, so a stray binary byte cannot silently shrink coverage while the counts still look
/// green. Lossy decoding would invent line content for bytes no reader can render. The tracked scan set is
/// currently all-UTF-8 (84 files, 0 failures), so nothing real is dropped.
pub fn read_lines(path: &Path) -> io::Result<Vec<String>> {
    let file = File::open(path)?;
    BufReader::new(file).lines().collect()
}

/// Walk a file one buffered line at a time, calling `f` with the 1-based line number and its text.
///
/// The scanners never need more than one line at a time, so they should not hold a whole translated unit in
/// memory to read it a sentence at a time. Returns the line count so a caller can tell an empty file from a file
/// it failed to open, which a bare `let _ =` on this result would hide.
///
/// Iterates `BufReader::lines` exactly as `read_lines` does, so the function that finds the citations and the
/// function that reads the targets a drift run compares them against number lines identically by construction
/// rather than by two implementations that happen to agree today.
pub fn for_each_line(path: &Path, mut f: impl FnMut(u32, &str)) -> io::Result<usize> {
    let file = File::open(path)?;
    let mut n = 0usize;
    for line in BufReader::new(file).lines() {
        let line = line?;
        n += 1;
        f(n as u32, &line);
    }
    Ok(n)
}

/// Write a report through a buffer, flushing explicitly.
///
/// `flush` is called rather than left to `Drop`, because a write error surfacing in a destructor is silently
/// discarded and a gate whose report never reached the disk has produced no evidence. The count is returned so a
/// caller can assert the report was written instead of trusting a void success.
pub fn write_report(path: &Path, findings: &[Finding], summary: &str) -> io::Result<usize> {
    let file = File::create(path)?;
    let mut w = BufWriter::new(file);
    for f in findings {
        writeln!(w, "{f}")?;
    }
    writeln!(w, "{summary}")?;
    w.flush()?;
    Ok(findings.len())
}

/// True for a name whose extension belongs to the C++ side of this project, including a dependency header we
/// are not obliged to hold.
fn is_cxx_name(name: &str) -> bool {
    matches!(
        name.rsplit('.').next().unwrap_or(""),
        "cpp" | "hpp" | "h" | "cc" | "c" | "cxx"
    )
}

/// Read-only third-party source trees the documentation cites as evidence.
///
/// Two shapes matter. The rustup toolchains carry the `rust-src` component, which is where std and core live
/// (`library/std/src/sync/mpmc/array.rs`), and the cargo registry carries unpacked crate sources, where libc
/// lives. Both are caches that can be absent or hold several versions, so discovery is best-effort and the
/// caller treats an empty list as "external citations cannot be checked here", never as "there are none".
fn find_external_roots() -> Vec<PathBuf> {
    let mut out = Vec::new();
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let Some(home) = home else {
        return out;
    };
    // Every installed toolchain's bundled source, newest first is irrelevant because the candidate check takes
    // the maximum length across all of them; more candidates only ever makes the check more permissive, which
    // is the safe direction for a tool whose failure mode is false positives.
    let tc = home.join(".rustup/toolchains");
    if let Ok(rd) = fs::read_dir(&tc) {
        for e in rd.flatten() {
            let lib = e.path().join("lib/rustlib/src/rust/library");
            if lib.is_dir() {
                out.push(lib);
            }
        }
    }
    if let Ok(rd) = fs::read_dir(home.join(".cargo/registry/src")) {
        for e in rd.flatten() {
            let path = e.path();
            let Ok(cr) = fs::read_dir(&path) else {
                continue;
            };
            for c in cr.flatten() {
                let n = c.file_name().to_string_lossy().into_owned();
                if n.starts_with("libc-") && c.path().is_dir() {
                    out.push(c.path().join("src"));
                }
            }
        }
    }
    out
}

/// True when a bare name exists somewhere under an external tree, meaning the citation was pointing at std or
/// libc rather than at a file we deleted.
///
/// Consulted from the per-root indexes. The memo that used to sit here was necessary while each query walked
/// the tree, and it is still worth keeping now that they do not, because the same handful of generic names
/// (`mod.rs`, `ptr.rs`, `mem.rs`) accounts for most of the queries and short-circuiting on the first matching
/// root is cheaper than asking all seven.
fn in_external_tree(repo: &Repo, name: &str, memo: &mut BTreeMap<String, bool>) -> bool {
    if let Some(v) = memo.get(name) {
        return *v;
    }
    // Membership, not resolution: the question is only whether the author could have meant an external file,
    // not which one, because a name this generic cannot be pinned to a single candidate without the path
    // qualifier the citation does not carry. Depth 8 is what the previous bounded search allowed.
    let hit = repo.external_indexes.iter().any(|ix| ix.has(name, 8));
    memo.insert(name.to_string(), hit);
    hit
}

/// Target contents held for one run, keyed by path so a file cited a thousand times is read once.
///
/// The value is an `Option` because "unreadable" and "empty" are different facts and collapsing them is a
/// correctness bug, not a simplification. A `Vec::new` standing in for a failed read makes every coordinate in
/// that file out of range against a file that has no lines, which turns a transport failure into fabricated hard
/// findings, the exact opposite of a conservative default. `None` records the attempt and lets the caller skip
/// the candidate, which reports reduced coverage instead of invented defects.
pub type TargetCache = BTreeMap<PathBuf, Option<Vec<String>>>;

/// One candidate target file with its contents, borrowed from the audit's read-once map.
///
/// Holds references rather than owning them. An earlier shape stored `Vec<String>` by value, which meant the
/// per-citation `Candidate` list deep-copied the whole file: for a large `arena.rs` cited hundreds of times that
/// was hundreds of full copies, and it dominated the profile under `malloc` and `memcpy`. Each target is read
/// once into `loaded` and then shared immutably, so the copy is pure overhead.
struct Candidate<'a> {
    path: &'a Path,
    lines: &'a [String],
}

/// Everything one read of the tree yields before any target file is opened.
///
/// Split out from `audit` because `drift` needs the same population. It used to run its own scan over every
/// citing line, so a combined run read and parsed the tree twice and resolved every cited name twice; the
/// duplicated work is what made the drift gate cost seconds rather than milliseconds. Sharing one parse also
/// means structural findings and drift findings provably describe the same set of citations, so the two halves
/// of a run cannot disagree about what exists to be checked.
pub struct Parsed {
    /// Counts and the name-level findings decided during the scan.
    pub tally: Tally,
    /// Findings decided without reading target contents, namely unresolved, unvendored and external names.
    /// Reversed ranges are not here; they are decided in `check`, which needs the candidate list.
    pub findings: Vec<Finding>,
    /// Citations that resolved to at least one real file, with those candidate paths attached.
    pub cites: Vec<(Citation, Arc<[PathBuf]>)>,
}

/// Read the tree, find every citation, and resolve each name to its candidate files. Target contents are not
/// read here, so a caller that only needs resolution never pays for the reads.
pub fn parse(repo: &Repo) -> Parsed {
    let mut tally = Tally::default();
    let mut findings = Vec::new();
    let mut cites: Vec<(Citation, Arc<[PathBuf]>)> = Vec::new();
    // Memoised because a miss costs a walk of the whole standard library, and the corpus cites the same absent
    // names seventeen times over.
    let mut seen_external: BTreeMap<String, bool> = BTreeMap::new();
    // One resolution per distinct (name, spelling) pair. Deciding candidates means roughly a dozen filesystem
    // probes per name, and the tree cites a few dozen names across thousands of clusters, so without this the
    // same questions are asked once per citation.
    let mut memo = CandidateMemo::default();

    for path in repo.scan_files() {
        // A scan that reports files scanned but silently failed to read them is the vacuous-green failure this
        // tool exists to prevent, so read failures are counted apart from successes rather than discarded.
        match for_each_line(&path, |lineno, line| {
            if !line.contains(':') {
                return;
            }
            // An exempted line is counted rather than passed over silently, so the number of suppressions is
            // visible next to the number of findings.
            if line.contains(IGNORE_MARKER) {
                tally.ignored_lines += 1;
                return;
            }
            tally.lines_scanned += 1;
            // Skipped before a Site is built, because a Site costs two allocations (the path and the line text)
            // and roughly 70% of colon-bearing lines carry no citation at all. The predicate is a necessary
            // condition of the parser, not a guess about prose style; see `may_have_citation`.
            if !may_have_citation(line) {
                return;
            }
            let site = Site {
                path: path.clone(),
                line: lineno,
                text: line.to_string(),
            };
            for cite in parse_clusters(line, site) {
                tally.clusters += 1;
                tally.coords += cite.coords.len();
                if cite.anchors.is_empty() {
                    tally.without_anchor += 1;
                } else {
                    tally.with_anchor += 1;
                }
                let cands = memo.get_or_insert_with(&cite, |c| repo.candidates(c));
                if cands.is_empty() {
                    // Three-way, and the categories matter more than the count. A C++ header we do not hold is
                    // unvendored; a bare name that lives only deep inside std or libc cannot be pinned to one
                    // file and is external; a file of ours that is absent means a document cites something we
                    // deleted or renamed, which is the case this gate is allowed to fail on. The first two are
                    // classified by name and location rather than by whether a scratch checkout happens to
                    // exist, so the verdict does not change when someone wipes a cache directory.
                    let kind = if is_cxx_name(&cite.file) {
                        Kind::Unvendored
                    } else if in_external_tree(repo, &cite.file, &mut seen_external) {
                        Kind::External
                    } else {
                        Kind::Unresolved
                    };
                    push(
                        &mut tally,
                        &mut findings,
                        &cite,
                        cite.coords[0],
                        kind,
                        format!(
                            "no file {} (cited at {})",
                            cite.file,
                            cite.site.at(repo.root())
                        ),
                    );
                    continue;
                }
                tally.ours += 1;
                if cands.len() > 1 {
                    tally.ambiguous += 1;
                }
                cites.push((cite, cands));
            }
        }) {
            Ok(_) => tally.files_scanned += 1,
            Err(_) => tally.read_errors += 1,
        }
    }

    Parsed {
        tally,
        findings,
        cites,
    }
}

/// Open each distinct target exactly once and range-check every resolved citation against it.
///
/// Contents are read here rather than during `parse` because most runs want both halves, and separating them
/// keeps the read-once property explicit: one map keyed by path, filled only for paths not seen before.
fn check_parsed(repo: &Repo, parsed: &mut Parsed) {
    let mut loaded: TargetCache = BTreeMap::new();
    check_parsed_cached(repo, parsed, &mut loaded);
}

/// `check_parsed` with the target contents supplied by the caller, so a drift run can range-check and compare
/// against one read of each file instead of two. The cache is filled lazily and survives the call.
fn check_parsed_cached(repo: &Repo, parsed: &mut Parsed, loaded: &mut TargetCache) {
    let Parsed {
        tally,
        findings,
        cites,
    } = parsed;
    // One read per distinct path across every citation and every candidate.
    for (_, cands) in cites.iter() {
        for p in cands.iter() {
            if !loaded.contains_key(p) {
                // Record the attempt either way, so a target that fails to read is not retried per citation and
                // is distinguishable from one that has no lines.
                let v = read_lines(p);
                if v.is_err() {
                    tally.target_read_errors += 1;
                }
                loaded.insert(p.clone(), v.ok());
            }
        }
    }

    for (cite, cands) in cites.iter() {
        let list: Vec<Candidate<'_>> = cands
            .iter()
            .filter_map(|p| {
                loaded
                    .get(p)
                    .and_then(|o| o.as_ref())
                    .map(|lines| Candidate {
                        path: p.as_path(),
                        lines,
                    })
            })
            .collect();
        if list.is_empty() {
            continue;
        }
        check(repo, tally, findings, cite, &list);
    }
}

/// Audit the repository's citations for structural soundness: resolvable, in range, not reversed, anchored.
///
/// Parsing is separated from checking so each target file is read exactly once. Reading a target per citation
/// cloned a whole source file for every mention of it, which turned a few thousand citations into hundreds of
/// megabytes of copying and made the gate slower than the thing it gates.
pub fn audit(repo: &Repo) -> (Tally, Vec<Finding>) {
    let mut parsed = parse(repo);
    check_parsed(repo, &mut parsed);
    let Parsed {
        tally,
        mut findings,
        ..
    } = parsed;
    findings.sort();
    (tally, findings)
}

/// A summary for a run that examined nothing.
///
/// The retired shell gate hit this three times within an hour: a copy run from a directory whose root held no
/// documents printed `0 citations` and exited 0, which reads as a pass and is an unrun check. The replacement
/// has to refuse that shape structurally rather than rely on the next caller remembering to, so the condition is
/// a named function here and a gate test asserts on it.
pub fn vacuous_reason(t: &Tally) -> Option<String> {
    if t.files_scanned == 0 {
        return Some("no citing documents found; nothing was checked".to_string());
    }
    if t.clusters == 0 {
        return Some(
            "documents were read but no citation parsed; the scanner is not matching".to_string(),
        );
    }
    // Everything parsed but nothing resolved means coordinates were checked against no file at all. Absent
    // targets are a legitimate outcome, so this fires only when there were also none of those to account for
    // the clusters, which is the signature of broken resolution rather than an unvendored corpus.
    if t.compared == 0 && t.unresolved_targets == 0 && t.unvendored == 0 {
        return Some(format!(
            "{} clusters parsed but none reached a target file; resolution is broken",
            t.clusters
        ));
    }
    if t.read_errors > 0 {
        return Some(format!(
            "{} file(s) could not be read; the audit covers less of the tree than the counts imply",
            t.read_errors
        ));
    }
    // A citation whose target resolved but would not open has had no coordinate checked at all. Without this the
    // run still prints its full cluster and compared counts, and only the absence of this one field tells you a
    // slice of the tree was never verified.
    if t.target_read_errors > 0 {
        return Some(format!(
            "{} cited target file(s) could not be read; their coordinates were not range-checked",
            t.target_read_errors
        ));
    }
    // A dead batch stream means the run stopped comparing partway through, so whatever `drift` count is
    // printed is a lower bound. Reported as vacuous rather than as a clean run.
    if t.git_batch_errors > 0 {
        return Some(format!(
            "{} baseline blob request(s) failed because git stopped answering; drift coverage is incomplete",
            t.git_batch_errors
        ));
    }
    if t.drift_attempted && t.drift_compared == 0 {
        return Some(
            "a baseline comparison was requested but no cited coordinate could be compared; the revision is \
             unreachable, the tree has no history for these paths, or resolution found no in-tree target"
                .to_string(),
        );
    }
    None
}

/// Sort and equality use the same key: kind, then citing location, then coordinate. Equality is deliberately
/// about *identity* of a finding rather than its message, so two findings at the same place with different
/// details stay distinguishable in a sorted list while dedup by location remains meaningful.
impl PartialEq for Finding {
    fn eq(&self, other: &Self) -> bool {
        self.key() == other.key()
    }
}

impl Eq for Finding {}

impl Finding {
    fn key(&self) -> (Kind, String, u32, u32) {
        (
            self.kind,
            self.citation.site.path.display().to_string(),
            self.citation.site.line,
            self.coord.line,
        )
    }
}

impl Ord for Finding {
    fn cmp(&self, other: &Self) -> std::cmp::Ordering {
        self.key().cmp(&other.key())
    }
}

impl PartialOrd for Finding {
    fn partial_cmp(&self, other: &Self) -> Option<std::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

/// Where `drift` may compare a citation's contents, decided by [`drift_target`].
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum DriftTarget<'a> {
    /// A file inside the repository, therefore diffable against `<rev>:<path>`.
    Local(&'a Path),
    /// The citation names content this repository does not version: it resolves only outside the working tree,
    /// or a `(upstream)` note claims it does. No revision of this repo contains it, so its contents cannot be
    /// compared even though the text is present on disk.
    OutsideRepo,
    /// The citation does not identify one file inside the repository: either several carry the name, or nothing
    /// resolves at all. Naming one of them in a finding would be the tool guessing.
    Ambiguous,
}

/// Pick the one file a citation's *contents* may be compared against, or report why that cannot be known.
///
/// Content comparison is stricter than range checking. `check` can afford to test a coordinate against every
/// candidate and report only what fails for all of them, because a line number is the same question for each
/// file. A diff is not: a `Drift` finding names a file and carries a `-> path:line` suggestion, so it asserts
/// which document the author meant. Guessing that is how a correct citation gets "fixed" into a wrong one,
/// which is the bug this function exists to close.
///
/// So a target is chosen only when the citation itself identifies it, in one of two ways:
///
/// * a uniquely resolving candidate under `repo.root()`, which covers path-qualified names such as a citation
///   written with its full `fibmalloc-core/src` prefix, and names that exist once in the tree.
/// * an explicit provenance marker. `(upstream)` means the coordinate was written against the vendored tree and
///   must never be diffed against ours, even when ours also contains that name - which is exactly the case for
///   `README.md`, present in both corpora with different line numbering.
///
/// Out-of-tree candidates are never a target, marker or not: `git show <rev>:<path>` cannot name them, so they
/// were never diffable against our history.
///
/// A `(local)` note needs no rule of its own. Once out-of-tree candidates are excluded, a unique in-tree match
/// is the same conclusion the note states, and an ambiguous one is not resolved by being asserted. Only
/// `(upstream)` changes anything, because it is the marker that contradicts the in-tree guess.
pub fn drift_target<'a>(cite: &Citation, root: &Path, cands: &'a [PathBuf]) -> DriftTarget<'a> {
    // The author was explicit, so believe them rather than second-guessing the name. Which outside file it was
    // is irrelevant: the point is that none of the in-tree ones is it.
    if cite.provenance == Some(Provenance::Upstream) {
        return DriftTarget::OutsideRepo;
    }
    let inside: Vec<&'a PathBuf> = cands
        .iter()
        .filter(|p| relative_to_root(p, root).is_some())
        .collect();
    match inside.len() {
        1 => DriftTarget::Local(inside[0].as_path()),
        // Nothing in the working tree bears this name, so there is no baseline to fetch. Not an ambiguity: the
        // citation is simply about content we do not version.
        0 if !cands.is_empty() => DriftTarget::OutsideRepo,
        // Nothing resolved anywhere, or several files inside the tree carry the name. Either way there is no
        // single file to name in a finding.
        _ => DriftTarget::Ambiguous,
    }
}

/// Where `p` sits relative to `root`, decided lexically: `Some(rel)` when the path stays inside `root` once its
/// `.` and `..` components are collapsed, `None` when it escapes or does not descend from `root` at all.
///
/// `Path::starts_with` cannot answer this, because it compares components without resolving them: a candidate
/// built by joining a citation's own `../` onto the root, which is exactly what
/// `../fibmalloc-sam-tools/src/citation.rs` becomes, still starts with the root and so passes a `starts_with`
/// test while naming a file in a sibling crate. Two consequences were measured:
///
/// * `drift_target` classified that file as ours, so a citation of the tooling crate was diffed against the
///   library's history.
/// * The `strip_prefix` survivor kept the `..`, and `git cat-file` refuses to resolve it: `HEAD:docs-sam/../
///   README.md` fails with "exists on disk, but not in 'HEAD'" and `HEAD:../x.rs` fails as "outside repository".
///   A refused spec is a dead batch reply, and a dead reply ends the stream, so 43 failed requests made the drift
///   tally report itself as vacuous instead of reporting the drift it had found.
///
/// Only the prefix `root` itself is folded, never a sibling above it: a caller-supplied path whose own `..`
/// resolves back into `root` by way of a different tree (`/w/a/x/../b/y` for root `/w/a/b`) is reported as
/// outside. No candidate the resolver builds has that shape - they are all `root.join(written)` or a join onto a
/// different root entirely - and the conservative answer is a skipped comparison rather than a wrong one.
///
/// No filesystem call, deliberately: `canonicalize` would need the file to exist, and a citation whose target is
/// absent must still be classified the way it is today.
pub fn relative_to_root(p: &Path, root: &Path) -> Option<PathBuf> {
    let rest = p.strip_prefix(root).ok()?;
    let mut out = PathBuf::new();
    for c in rest.components() {
        match c {
            std::path::Component::ParentDir => {
                // Popping past the root means the path has left the tree.
                if !out.pop() {
                    return None;
                }
            }
            std::path::Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    if out.as_os_str().is_empty() {
        None
    } else {
        Some(out)
    }
}

/// Check one citation against every file its name could denote.
///
/// The whole function is written as "report only what is true of all candidates", because an ambiguous basename
/// is normal here: a bare `README.md` might mean upstream's or ours, and a finding that is only true of one of
/// them is not a defect, it is the tool having guessed. A fabricated coordinate fails against every candidate, so
/// this rule keeps the signal and drops the noise.
fn check(
    repo: &Repo,
    tally: &mut Tally,
    findings: &mut Vec<Finding>,
    cite: &Citation,
    cands: &[Candidate<'_>],
) {
    // Reversed ranges need no target at all: `:648`-`:630` is wrong wherever it is written, and this is the
    // class the retired gate was structurally blind to because it never parsed the second coordinate.
    if let (Some(s), Some(e)) = (
        cite.coords.iter().find(|c| c.role == Role::Start),
        cite.coords.iter().find(|c| c.role == Role::End),
    ) && e.line < s.line
    {
        push(
            tally,
            findings,
            cite,
            *e,
            Kind::ReversedRange,
            format!(
                "{} range runs backwards :{} to :{} (cited at {})",
                cite.file,
                s.line,
                e.line,
                cite.site.at(repo.root())
            ),
        );
    }

    // A coordinate is broken only when it is past the end of EVERY file the name could denote, which is the
    // invariant `candidates` exists to establish: a fabricated line number fails whichever file the author
    // meant, while an ambiguous name such as `README.md` stops producing a false positive. Taking the minimum
    // size instead, as an earlier draft of this function did, makes the check stricter than its own contract and
    // re-imports exactly the ambiguity bug the candidate list was built to remove.
    let longest = cands.iter().map(|c| c.lines.len()).max().unwrap_or(0);
    // Built only when a finding is pushed: most citations pass, and formatting every candidate path for all
    // 2400 of them to produce a message nobody reads is work the gate should not pay for.
    let checked = || -> String {
        // Paths as well as lengths, because an out-of-range finding against an ambiguous bare name is only
        // actionable if the reader can see which files were considered. A count alone says "too far" without
        // saying too far for what, which forces back in the manual search this engine exists to remove.
        cands
            .iter()
            .map(|c| format!("{} ({} lines)", c.path.display(), c.lines.len()))
            .collect::<Vec<_>>()
            .join(", ")
    };

    // A range is one claim spanning several lines, so its anchor must appear somewhere in the span rather than
    // at each endpoint: `runs.rs:642-647` describing a function whose closing brace carries no identifier is
    // still correct. A comma continuation is a separate claim about a separate line, so there each coordinate
    // is checked on its own. Collapsing the two into "check every number independently" reports correct ranges
    // as stale, which is how a gate gets ignored.
    if cite.is_range() {
        for c in &cite.coords {
            tally.compared += 1;
            if c.line as usize > longest {
                push(
                    tally,
                    findings,
                    cite,
                    *c,
                    Kind::OutOfRange,
                    format!(
                        "{} {} exceeds every candidate [{}] (cited at {})",
                        cite.file,
                        c,
                        checked(),
                        cite.site.at(repo.root())
                    ),
                );
            }
        }
        if !cite.anchors.is_empty() {
            let lo = cite.coords.iter().map(|c| c.line).min().unwrap_or(1);
            let hi = cite.coords.iter().map(|c| c.line).max().unwrap_or(1);
            let hit = cands.iter().any(|cand| {
                (lo.max(1)..=hi.min(cand.lines.len() as u32))
                    .filter_map(|k| line_at(cand.lines, k))
                    .any(|t| cite.anchors.iter().any(|a| t.contains(a.as_str())))
            });
            if !hit {
                // Report against the range start, the coordinate a reader lands on first.
                if let Some(start) = cite.coords.iter().find(|c| c.role == Role::Start).copied() {
                    push(
                        tally,
                        findings,
                        cite,
                        start,
                        Kind::AnchorMiss,
                        format!(
                            "{} range :{}..:{} holds none of {:?} in {} candidate file(s) (cited at {})",
                            cite.file,
                            lo,
                            hi,
                            cite.anchors,
                            cands.len(),
                            cite.site.at(repo.root())
                        ),
                    );
                }
            }
        }
        return;
    }

    for c in &cite.coords {
        tally.compared += 1;
        if c.line as usize > longest {
            push(
                tally,
                findings,
                cite,
                *c,
                Kind::OutOfRange,
                format!(
                    "{} {} exceeds every candidate [{}] (cited at {})",
                    cite.file,
                    c,
                    checked(),
                    cite.site.at(repo.root())
                ),
            );
            continue;
        }
        if cite.anchors.is_empty() {
            continue;
        }
        let centre = c.line as i64;
        let hit = cands.iter().any(|cand| {
            (-ANCHOR_WINDOW..=ANCHOR_WINDOW).any(|off| {
                line_at(cand.lines, (centre + off).max(1) as u32)
                    .is_some_and(|t| cite.anchors.iter().any(|a| t.contains(a.as_str())))
            })
        });
        if !hit {
            let shown = cands
                .iter()
                .filter_map(|cand| line_at(cand.lines, c.line))
                .next()
                .unwrap_or("");
            push(
                tally,
                findings,
                cite,
                *c,
                Kind::AnchorMiss,
                format!(
                    "{} {} reads {:?}; none of {:?} appears within {ANCHOR_WINDOW} line(s) of it in {} candidate file(s) (cited at {})",
                    cite.file,
                    c,
                    trimmed(shown),
                    cite.anchors,
                    cands.len(),
                    cite.site.at(repo.root())
                ),
            );
        }
    }
}

fn push(
    tally: &mut Tally,
    findings: &mut Vec<Finding>,
    cite: &Citation,
    coord: Coord,
    kind: Kind,
    detail: String,
) {
    findings.push(Finding {
        citation: cite.clone(),
        coord,
        kind,
        detail,
        suggests: Vec::new(),
    });
    kind.count(tally);
    tally.findings += 1;
}

pub fn trimmed(s: &str) -> String {
    let t = s.trim();
    let n = t.chars().count();
    if n > 60 {
        let cut: String = t.chars().take(60).collect();
        format!("{cut}...")
    } else {
        t.to_string()
    }
}

/// One `git cat-file --batch` process asked for every baseline blob in a run.
///
/// The reason this exists rather than a `git show rev:path` per file is measured, not stylistic: every `git
/// show` is a fresh process that re-discovers the object store, re-reads the index, and builds commit
/// graphs from scratch. Drift against HEAD needs 38 distinct blobs; the loop version paid 38 of those
/// warm-ups, and `strace -c` on the old run counted 67 `execve` calls for them (PATH resolution probes are
/// part of that count, so the fork number is the smaller, honest figure). One `--batch` process pays the
/// warm-up once and keeps the object cache between requests.
///
/// Requests are strictly synchronous, one spec written and one response read, which is what keeps this free of
/// a second thread. The deadlock a batch API invites is writing all specs before reading any: git's stdout pipe
/// fills at 64 KiB, git blocks writing, and we block writing the next spec. A few blobs here are 280 KiB, so
/// buffering the whole request list would hang. Interleaving instead bounds both pipes to one object each.
///
/// The framing contract, verified against git 2.x on this machine:
///
/// ```text
/// <sha> blob <size>\n<size bytes>\n      object exists
/// <spec> missing\n                        object does not exist, or revision is unresolvable
/// ```
///
/// A zero-size object is `<sha> blob 0\n\n`, so the trailing LF is framing and not content. Non-blob objects
/// answer with their own type (`<sha> tree <size>`) followed by raw binary, which is why the type field is
/// checked before the content is consumed: reading a tree as text and comparing it line by line would report
/// drift on a citation to a directory.
#[derive(Debug)]
pub struct BlobBatch {
    child: Option<Child>,
    /// Buffer because a spec is a few dozen bytes: writing one unbuffered is a `write(2)` syscall per
    /// request, and the flush before each read is what releases git's answer.
    stdin: Option<BufWriter<ChildStdin>>,
    stdout: Option<BufReader<ChildStdout>>,
    /// Set once the stream has desynchronised or the process has died, so a caller cannot keep asking a dead
    /// pipe. Distinguishing "absent at baseline" from "git stopped answering" matters: silently returning
    /// `None` for every later lookup would read as a clean drift run.
    broken: bool,
    /// Reused across requests so a run of 40 blobs does not reallocate for the largest one each time.
    header: Vec<u8>,
    blob: Vec<u8>,
    lines: Vec<String>,
}

impl BlobBatch {
    /// Start the process. A repository without git, or without a `.git`, yields a broken batch rather than
    /// failing the audit: `drift` reports that it compared nothing, which is the honest verdict, and the
    /// structural findings still stand.
    pub fn new(root: &Path) -> Self {
        match Command::new("git")
            .arg("-C")
            .arg(root)
            // `--batch` only. NOT `--batch --buffer`, which git documents as "do not release the contents of
            // stdout and stderr until EOF on stdin". That is the shape of a deadlock for any synchronous
            // request loop: observed here as a hang in `drift` at 300 s with both this process and the child
            // sleeping in `pipe_read`, the child blocked on reading its stdin and this one on reading stdout.
            // Plain `--batch` was then measured answering the first request in 2.4 ms and each of seven more,
            // including a 286 KiB blob, in 0.1-0.4 ms, so per-response flushing is what the unadorned mode does.
            .args(["cat-file", "--batch"])
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // git's diagnostics on a bad spec go to stderr, and an unread stderr pipe is a second way to
            // deadlock. Inherit it so a real problem is visible on the terminal instead of vanishing.
            .spawn()
        {
            Ok(mut child) => {
                // Buffering the writer matters: an unbuffered `ChildStdin` is one `write(2)` syscall per spec,
                // and 40 specs is 40 syscalls to move 800 bytes of text.
                let stdin = child.stdin.take().map(BufWriter::new);
                let stdout = child.stdout.take().map(BufReader::new);
                note_batch_process();
                let broken = stdin.is_none() || stdout.is_none();
                Self {
                    child: Some(child),
                    stdin,
                    stdout,
                    broken,
                    header: Vec::new(),
                    blob: Vec::new(),
                    lines: Vec::new(),
                }
            }
            Err(_) => Self {
                child: None,
                stdin: None,
                stdout: None,
                broken: true,
                header: Vec::new(),
                blob: Vec::new(),
                lines: Vec::new(),
            },
        }
    }

    /// True when no further request can succeed, so a caller can stop asking and report the gap.
    pub fn broken(&self) -> bool {
        self.broken
    }

    /// Lines of `rev:relative`. A tri-state rather than an `Option`, because "this path did not exist at the
    /// baseline" and "git stopped answering, so we do not know" have to be counted apart: the first is the
    /// normal case for a file added since the baseline, and reporting the second as the first is what would let
    /// a dead pipe print a clean drift run.
    pub fn lines_at(&mut self, rev: &str, rel: &Path) -> Blob {
        if self.broken {
            return Blob::Dead;
        }
        note_blob_fetch();
        match self.request(&format!("{rev}:{}", rel.display())) {
            Ok(()) => Blob::Lines(std::mem::take(&mut self.lines)),
            // Absent at the baseline is an ordinary answer (the file was added since), not a fault.
            Err(Reply::Missing) => Blob::Absent,
            Err(Reply::Dead) => {
                self.broken = true;
                Blob::Dead
            }
        }
    }

    /// Write one spec and read exactly one reply, leaving the stream positioned for the next.
    /// On success the parsed lines are left in `self.lines` for the caller to take, which is what lets one
    /// `Vec` serve every blob in a run instead of allocating a fresh one per file.
    fn request(&mut self, spec: &str) -> Result<(), Reply> {
        let stdin = self.stdin.as_mut().ok_or(Reply::Dead)?;
        let stdout = self.stdout.as_mut().ok_or(Reply::Dead)?;
        // Flush before reading. Our side of the pipe is a `BufWriter`, so without this the spec never leaves
        // the process and the read below blocks on a request git has never seen. git itself flushes per
        // response under plain `--batch`, which is what makes one-request-one-reply interleaving safe; see
        // the note in `new`.
        stdin
            .write_all(spec.as_bytes())
            .and_then(|()| stdin.write_all(b"\n"))
            .and_then(|()| stdin.flush())
            .map_err(|_| Reply::Dead)?;

        self.header.clear();
        let n = stdout
            .read_until(b'\n', &mut self.header)
            .map_err(|_| Reply::Dead)?;
        if n == 0 {
            return Err(Reply::Dead);
        }
        let head = String::from_utf8_lossy(&self.header).into_owned();
        let head = head.strip_suffix('\n').unwrap_or(&head);
        if head.strip_suffix(" missing").unwrap_or("") == spec {
            return Err(Reply::Missing);
        }
        // "<oid> <type> <size>", all three present for an object that exists. The oid is not needed to read
        // the payload, but its presence is the check that this is a header and not a stray line.
        let mut it = head.split(' ');
        let (ty, size) = match (it.next(), it.next(), it.next()) {
            (Some(o), Some(t), Some(s)) if !o.is_empty() => (t, s),
            _ => return Err(Reply::Dead),
        };
        let Ok(size) = size.parse::<u64>() else {
            return Err(Reply::Dead);
        };
        // The payload is consumed even for a non-blob, or the next read would take object bytes for a header
        // and every later answer in the run would be garbage. `take` + `read_to_end` rather than `resize` +
        // `read_exact` because the latter has to zero the buffer first, which for a 280 KiB blob is a memset
        // whose result is thrown away; `read_to_end` grows into the retained capacity instead.
        self.blob.clear();
        let mut limited = stdout.by_ref().take(size);
        limited
            .read_to_end(&mut self.blob)
            .map_err(|_| Reply::Dead)?;
        if limited.limit() != 0 {
            return Err(Reply::Dead);
        }
        let mut lf = [0u8; 1];
        stdout.read_exact(&mut lf).map_err(|_| Reply::Dead)?;
        if lf[0] != b'\n' {
            return Err(Reply::Dead);
        }
        // An object that exists but is not a blob (a tree, a commit) has no line coordinates to compare, so it
        // is answered the same as an absent path rather than as a fault. The payload was consumed above either
        // way, which is what keeps the stream usable for the next request.
        if ty != "blob" {
            return Err(Reply::Missing);
        }
        // Line splitting goes through `fill_lines`, the same rule `read_lines` applies to the working copy, so
        // the two sides of a comparison cannot disagree about the last line number. A CRLF working copy against
        // an LF blob, or the reverse, lines up because both strip one `\r\n` per line.
        fill_lines(&self.blob, &mut self.lines);
        Ok(())
    }

    /// Close stdin and reap the child. Called by every driver on the success path; the `Drop` below covers an
    /// early return, where leaving a git process running per audit would be a slow leak in a loop.
    pub fn finish(mut self) {
        self.shutdown();
    }

    fn shutdown(&mut self) {
        // Flushing before dropping matters: a buffered final spec would otherwise never reach git, and the
        // reply for it would be read by nobody, which is harmless here but wrong in general.
        if let Some(mut s) = self.stdin.take() {
            let _ = s.flush();
        }
        // stdin is closed by the `take` above, so git sees EOF and exits; waiting with the descriptor open
        // would block forever.
        if let Some(c) = self.child.as_mut() {
            let _ = c.wait();
        }
        self.stdout = None;
        self.broken = true;
    }
}

impl Drop for BlobBatch {
    fn drop(&mut self) {
        if self.child.is_some() {
            self.shutdown();
        }
    }
}

/// Why a request did not yield a blob. `Missing` is an ordinary answer (a file added after the baseline),
/// while `Dead` means the stream cannot be trusted for anything further.
enum Reply {
    Missing,
    Dead,
}

/// What a baseline blob request produced. See `BlobBatch::lines_at` for why these stay distinct.
#[derive(Debug)]
pub enum Blob {
    /// The path existed at the revision and held a blob.
    Lines(Vec<String>),
    /// No such path at that revision, or an object that is not a blob.
    Absent,
    /// The stream died; nothing further can be trusted.
    Dead,
}

/// Where a line of text now lives, given where it used to be. This is the capability whose absence drove the
/// hand arithmetic that produced the bad repairs.
///
/// Matching is on trimmed text. When the old line is not unique the candidate nearest the original coordinate
/// wins, because a pure insertion above moves every later line down by a constant; an identical short line such
/// as `}` elsewhere in the file is noise, not a destination.
pub fn relocate(old_lines: &[String], new_lines: &[String], n: u32) -> Vec<u32> {
    let Some(needle) = line_at(old_lines, n).map(|s| s.trim().to_string()) else {
        return Vec::new();
    };
    if needle.is_empty() {
        return Vec::new();
    }
    let mut hits: Vec<u32> = new_lines
        .iter()
        .enumerate()
        .filter(|(_, l)| l.trim() == needle)
        .map(|(i, _)| (i + 1) as u32)
        .collect();
    if hits.len() > 1 {
        hits.sort_by_key(|h| (h.abs_diff(n), *h));
        hits.truncate(1);
    }
    hits
}

/// Compare each cited coordinate against a baseline revision and report the coordinate it should now hold.
/// Unlike the retired gate, which flagged a stale citation and stopped, this returns an actionable suggestion
/// per finding, which is the difference between an audit and a chore.
///
/// Three things this does that the first version of this function did not, all of them measured:
///
/// It parses the tree once. It used to call `audit`, which scans every file, then run its own scan over the
/// same files and resolve every cited name a second time with no memo. That doubled `clusters`, `coords`,
/// `ignored` and every other tally field a run reported: a plain audit printed `ignored=14` and a drift run
/// printed `ignored=28` for the same corpus, because drift was counting the same lines twice.
///
/// It fetches baseline blobs from one `git cat-file --batch` process rather than forking `git show` per path,
/// which was roughly 550 ms of the ~1000 ms the gate used to cost. See `BlobBatch`.
///
/// It counts what it compared. `drift_compared` is the number of coordinates whose text was actually matched
/// against a baseline line, and `git_batch_errors` is the number of fetches that failed for a reason other
/// than the path being absent. Without those, every failure mode below (unreachable revision, no `.git`,
/// dead pipe, no in-tree candidate) prints `drift=0`, which is what a passing gate wants to see, and nobody
/// can tell it from a faithful corpus. `vacuous_reason` now refuses that shape.
pub fn drift(repo: &Repo, baseline: &str) -> (Tally, Vec<Finding>) {
    let mut parsed = parse(repo);
    // Working-tree contents, read once here and reused by the range check below. This is the only place the
    // tree's own files are opened, which is what keeps a drift run from reading every source twice.
    let mut targets: TargetCache = BTreeMap::new();
    check_parsed_cached(repo, &mut parsed, &mut targets);
    let Parsed {
        mut tally,
        mut findings,
        cites,
    } = parsed;
    tally.drift_attempted = true;

    let mut batch = BlobBatch::new(repo.root());
    // One baseline blob per distinct in-tree path, held for the whole run. The corpus resolves thousands of
    // clusters against a few dozen files that exist in git, so the cache is what turns a per-citation
    // cost into a per-file one; `gate_resolver_work_sam` asserts that ratio against a recount of the tree
    // rather than a constant.
    let mut base_cache: BTreeMap<PathBuf, Option<Vec<String>>> = BTreeMap::new();

    for (cite, cands) in cites.iter() {
        // Drift is a comparison against this repository's own history, and it names a file in its output, so it
        // may only run against a target the citation itself identifies. `drift_target` refuses to guess between
        // two real files of the same name, which is the difference between reporting a stale citation and
        // proposing that a correct one be edited into a wrong one.
        let p = match drift_target(cite, repo.root(), cands) {
            DriftTarget::Local(p) => p,
            // Content outside this repository has no baseline blob at any revision, so asking for one is a
            // guaranteed miss that would also make the git error count meaningless. Skipped without blame:
            // `check` still range-verifies the coordinate, which is all a vendor-tree citation claims.
            DriftTarget::OutsideRepo => continue,
            DriftTarget::Ambiguous => {
                tally.drift_ambiguous_skips += 1;
                continue;
            }
        };
        let Some(cur) = targets.get(p).and_then(|o| o.as_ref()) else {
            continue;
        };
        if !base_cache.contains_key(p) {
            // The lexical form, not `strip_prefix`: git refuses a pathspec that still contains `..`, and a
            // refused spec kills the batch stream for every path that follows it.
            let Some(rel) = relative_to_root(p, repo.root()) else {
                continue;
            };
            let got = match batch.lines_at(baseline, &rel) {
                Blob::Lines(v) => Some(v),
                Blob::Absent => None,
                Blob::Dead => {
                    tally.git_batch_errors += 1;
                    None
                }
            };
            // `p` is now a `&Path` rather than the `&PathBuf` the candidate list held, so cloning it would
            // copy the reference instead of producing the map's `PathBuf` key.
            base_cache.insert(p.to_path_buf(), got);
        }
        let Some(base) = base_cache.get(p).and_then(|v| v.as_ref()) else {
            continue;
        };
        for c in &cite.coords {
            let (Some(b), Some(n)) = (line_at(base, c.line), line_at(cur, c.line)) else {
                continue;
            };
            // Counted before the equality test, so this is coordinates compared rather than findings, and an
            // all-faithful corpus still shows the work that was done.
            tally.drift_compared += 1;
            if b.trim() == n.trim() {
                continue;
            }
            findings.push(Finding {
                citation: cite.clone(),
                coord: *c,
                kind: Kind::Drift,
                detail: format!(
                    "{} {} held {:?} at {baseline}, now {:?} (cited at {})",
                    cite.file,
                    c,
                    trimmed(b),
                    trimmed(n),
                    cite.site.at(repo.root())
                ),
                suggests: relocate(base, cur, c.line),
            });
            Kind::Drift.count(&mut tally);
            tally.findings += 1;
        }
    }
    // Reap the process here rather than relying on `Drop`, so a hang in git shows up as a hang in `drift`
    // where it can be attributed, not during unwinding of whatever called it.
    batch.finish();
    findings.sort();
    (tally, findings)
}

/// One `@@` header from `git diff --unified=0`, both sides.
///
/// Both ranges are kept because the two jobs need different halves. The "is this citing line new?" question is
/// about the *new* file, so it uses `new_start`/`new_count`. The "where did my old line number go?" question is
/// about the *old* file, so it uses `old_start`/`old_count` plus the per-hunk growth. Reading only the new side
/// is what confined the first version of `shift` to one uniform insertion, and made it refuse the six-hunk
/// shell edit that this tool now has to repair.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub struct DiffHunk {
    /// First old line the hunk covers (1-based).
    pub old_start: u32,
    /// Old lines the hunk covers; zero means a pure insertion after `old_start`.
    pub old_count: u32,
    /// First new line the hunk covers (1-based).
    pub new_start: u32,
    /// New lines the hunk covers; zero means a pure deletion.
    pub new_count: u32,
}

impl DiffHunk {
    /// Lines the hunk added to, or removed from, the file: the step in the old-to-new numbering at this point.
    pub fn growth(&self) -> i64 {
        self.new_count as i64 - self.old_count as i64
    }

    /// Whether the hunk rewrites this old line. An insertion (`old_count == 0`) names no old line at all: it
    /// lands *after* `old_start`, so a coordinate for `old_start` still denotes the same line of source.
    fn replaces_old(&self, old: u32) -> bool {
        self.old_count > 0 && old >= self.old_start && old < self.old_start + self.old_count
    }

    /// The last baseline line this hunk consumes, past which the numbering moves.
    ///
    /// A zero-count header names no old line: `@@ -39,0 +40,6 @@` means six lines land *after* old line 39, which
    /// is why the boundary for an insertion is `old_start` itself and not `old_start - 1`. Getting this off by one
    /// shifts the line the insertion was anchored after, which the content check in `Numbering::verify` catches
    /// as a mismatch on a line the diff never touched. Measured that way on the six-hunk shell edit.
    fn boundary(&self) -> u32 {
        if self.old_count == 0 {
            self.old_start
        } else {
            self.old_start + self.old_count - 1
        }
    }
}

/// `L,C`, or a bare `L`, which git uses as shorthand for a one-line range.
fn parse_range(spec: &str) -> Option<(u32, u32)> {
    let spec = spec.trim_end_matches(" @@");
    match spec.split_once(',') {
        Some((s, c)) => Some((s.parse::<u32>().ok()?, c.parse::<u32>().ok()?)),
        None => Some((spec.parse::<u32>().ok()?, 1)),
    }
}

/// The hunks of a `git diff --unified=0`, parsed from both headers.
///
/// `None` when any header will not parse. A half-read diff would map some coordinates with the old numbering and
/// some with the new one, so callers resolve "unknown" to refusing to edit, which is the recoverable direction:
/// an unrepaired citation is visible in the drift report, a wrongly renumbered one reads as correct.
fn diff_hunks(text: &str) -> Option<Vec<DiffHunk>> {
    let mut out = Vec::new();
    for line in text.lines() {
        // Only hunk headers matter, so non-header lines `continue`: every diff starts with `diff --git` and
        // `index` lines, and bailing out on those would report "no information" for exactly the files that were
        // modified. Observed as 105 coordinates excused as `NoBaseline` while only unmodified files had edits.
        let Some(rest) = line.strip_prefix("@@ -") else {
            continue;
        };
        let Some(at) = rest.find(" +") else {
            continue;
        };
        let old_spec = &rest[..at];
        let new_spec = rest[at + 2..].split(' ').next().unwrap_or("");
        let (old_start, old_count) = parse_range(old_spec)?;
        let (new_start, new_count) = parse_range(new_spec)?;
        out.push(DiffHunk {
            old_start,
            old_count,
            new_start,
            new_count,
        });
    }
    Some(out)
}

/// The end of a hunk, in new-file coordinates, from `git diff --unified=0`.
#[derive(Copy, Clone, Debug)]
struct Hunk {
    start: u32,
    count: u32,
}

/// New-side line numbers that the working tree added to or rewrote, per path.
///
/// Used to answer "was this citation written against the old numbering?" without a hunk-header guess: a line
/// that falls in no hunk is byte-identical to the baseline, so any coordinate on it was typed before the
/// change. A line inside a hunk is new or edited, and its numbers already count the new file; shifting those
/// would turn a correct citation into a wrong one. That is the distinction this repository learned the hard
/// way, when a recovered file had to be reconstructed because new and old work could not be told apart.
///
/// `None` means the state cannot be established, and callers must treat that as "assume every line is new":
/// refusing to repair one citation is recoverable, renumbering a correct one is not.
fn changed_lines(root: &Path, rel: &Path, baseline: &str) -> Option<Vec<Hunk>> {
    let hunks = diff_file(root, rel, baseline)?;
    // Zero-count hunks are pure deletions: they add no new line, so no citing line can sit inside one.
    Some(
        hunks
            .into_iter()
            .filter(|h| h.new_count > 0)
            .map(|h| Hunk {
                start: h.new_start,
                count: h.new_count,
            })
            .collect(),
    )
}

/// The hunks between a baseline blob and the working tree for one path, or `None` when the state cannot be
/// established.
///
/// Absence is proven by `cat-file -e`, because `diff` reports a file the baseline does not contain no differently
/// from an unmodified one, and an empty diff read as "nothing changed" would let a whole new document be
/// renumbered against a numbering it never used.
fn diff_file(root: &Path, rel: &Path, baseline: &str) -> Option<Vec<DiffHunk>> {
    let present = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["cat-file", "-e", &format!("{baseline}:{}", rel.display())])
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .status()
        .ok()?;
    if !present.success() {
        return None;
    }
    let out = Command::new("git")
        .arg("-C")
        .arg(root)
        .args(["diff", "--unified=0", "--no-color", baseline, "--"])
        .arg(rel)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    diff_hunks(&String::from_utf8_lossy(&out.stdout))
}

/// The repository a path belongs to, found by walking up to the nearest directory holding `.git`.
///
/// Needed because the tooling crate is tracked by the workspace repository while the library is its own: a
/// citation in `fibmalloc-sam-tools/src/mutate.rs` has no baseline blob in the library repo at all, and asking
/// there would report every line as new and refuse a repair that is required.
fn owner_repo(path: &Path) -> Option<PathBuf> {
    path.ancestors()
        .find(|d| d.join(".git").exists())
        .map(|d| d.to_path_buf())
}

/// Why a coordinate was examined and not moved. Each reason is reported rather than passed over, because a
/// repair that quietly edits fewer citations than it found looks exactly like a repair that worked.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Skip {
    /// The coordinate is at or below the insertion point and names the same line it always did.
    Unaffected,
    /// The cluster was assembled by hand rather than parsed, so it has no byte span to rewrite.
    NoSpan,
    /// The citing line was added or edited since the baseline, so its numbers already count the new file.
    SiteIsNew,
    /// The site's repository could not be asked for a diff, so nothing about its lines is known.
    NoBaseline,
    /// The number named no line even before the insertion, so it was never a position to move.
    OutOfRange,
    /// A diff hunk rewrote or deleted this very line, so it has no unchanged counterpart to point at.
    LineReplaced,
}

/// One number to rewrite, in place.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub path: PathBuf,
    /// 1-based line in the file as it exists now, which is what `parse` indexed.
    pub line: u32,
    /// Byte span of the digits in that line, from `Coord::span`.
    pub start: usize,
    pub end: usize,
    pub old: u32,
    pub new: u32,
}

/// A decided citation shift.
#[derive(Debug)]
pub struct Shift {
    /// Lines of the target that existed at the baseline; a coordinate above this denoted nothing.
    pub baseline_lines: u32,
    /// Target coordinates at or below this still name the same line; above it the numbering has moved.
    pub cut: u32,
    /// Net lines the target gained between the baseline and the working tree; may be negative.
    pub delta: i64,
    /// Diff hunks the mapping was built from, so a report cannot read as one insertion when it was several.
    pub hunks: usize,
    /// Target lines the hunks rewrote or deleted. This counts lines, not coordinates: several coordinates can
    /// sit on one rewritten line, and one coordinate naming a range can span several such lines. It is not the
    /// number of citations refused, which is [`Shift::blocked`].
    pub replaced_lines: usize,
    pub edits: Vec<Edit>,
    pub skips: Vec<(PathBuf, u32, u32, Skip)>,
}

impl Shift {
    /// Coordinates the plan refused because the line they name was itself rewritten or deleted. Read off the
    /// skips rather than stored in a second field, so the two cannot drift apart when a skip reason is added.
    pub fn blocked(&self) -> usize {
        self.skips
            .iter()
            .filter(|(_, _, _, skip)| matches!(skip, Skip::LineReplaced))
            .count()
    }

    pub fn describe(&self) -> String {
        format!(
            "target changed in {} hunk(s), net {:+} line(s), first moved coordinate {}: {} coordinate(s) to \
             rewrite, {} examined and left alone ({} of those sat on a rewritten target line, and the diff rewrote \
             {} target line(s) in all)",
            self.hunks,
            self.delta,
            self.cut + 1,
            self.edits.len(),
            self.skips.len(),
            self.blocked(),
            self.replaced_lines
        )
    }
}

/// The old-to-new line numbering implied by a diff, checked against both contents.
///
/// The hunks propose a mapping and the file bodies confirm it: every old line the diff claims is untouched must
/// be byte-identical at the number the mapping gives it. That is what makes a multi-hunk edit as safe as the
/// single insertion the first version allowed, and it removes any reliance on the conventions a zero-count
/// header carries (an insertion at the top of a file is `-0,0`, an insertion elsewhere is `-N,0` meaning *after*
/// line N). A hunk that rewrote a line covers that line, and a covered coordinate has no unchanged counterpart
/// to point at, so it is reported rather than approximated.
#[derive(Debug)]
struct Numbering {
    hunks: Vec<DiffHunk>,
    head: Vec<String>,
    now: Vec<String>,
}

impl Numbering {
    fn new(hunks: Vec<DiffHunk>, head: Vec<String>, now: Vec<String>) -> Self {
        Self { hunks, head, now }
    }

    /// Where this baseline line sits now, or `None` when a hunk rewrote or deleted it.
    fn map(&self, old: u32) -> Option<u32> {
        let mut shift: i64 = 0;
        for h in &self.hunks {
            if h.replaces_old(old) {
                return None;
            }
            // A hunk only moves numbering for lines after the block it covers.
            if old > h.boundary() {
                shift += h.growth();
            }
        }
        u32::try_from(old as i64 + shift).ok()
    }

    /// The highest coordinate that still names its own line, so callers can report a single boundary.
    fn cut(&self) -> u32 {
        self.head
            .iter()
            .enumerate()
            .find(|(i, _)| self.map(*i as u32 + 1) != Some(*i as u32 + 1))
            .map(|(i, _)| i as u32)
            .unwrap_or(self.head.len() as u32)
    }

    /// Confirm every line the diff says is unchanged. A disagreement means the header reading is wrong, and a
    /// wrong reading renumbered silently is the failure this module was written to avoid.
    fn verify(&self) -> Result<(), String> {
        for (i, line) in self.head.iter().enumerate() {
            let old = i as u32 + 1;
            match self.map(old) {
                None => continue,
                Some(new) => {
                    let Some(nowline) = self.now.get(new as usize - 1) else {
                        return Err(format!(
                            "hunk headers map baseline line {old} past the end of the working copy \
                             ({new} of {} lines)",
                            self.now.len()
                        ));
                    };
                    if nowline != line {
                        return Err(format!(
                            "hunk headers claim baseline line {old} is unchanged but it is not: \
                             {line:?} vs {nowline:?}"
                        ));
                    }
                }
            }
        }
        Ok(())
    }
}

/// Decide the renumbering a multi-hunk edit to one target file implies, and rewrite the citations that name it.
///
/// # Why the mapping is measured, not typed
///
/// A caller could supply "102 lines inserted at 2638", but wrong numbers would silently move every coordinate
/// in the corpus to a wrong position and the repair would look like it worked. So the mapping is read off the
/// target's own diff: each `@@` header gives both the old range it consumes and the new range it produces, and
/// the offset a coordinate takes is the running total of the growth of every hunk *before* it, not one constant.
/// That is what lets several edits in one file be repaired at once, which the first version refused: a real
/// gate-runner change touches a dozen places, and refusing it meant hand-editing 28 coordinates, the exact
/// class of work this crate exists to remove.
///
/// Reading headers alone would still be a guess about conventions, so the two file bodies confirm it. Every
/// baseline line the hunks claim is untouched must be byte-identical at the number the mapping gives it
/// (`Numbering::verify`). That check is what caught an off-by-one on the insertion boundary during development:
/// `@@ -39,0 +40,6 @@` inserts *after* old line 39, and treating 39 as consumed moved the anchor line itself.
/// A coordinate whose own line a hunk rewrote has no unchanged counterpart, so it is skipped and reported as
/// `LineReplaced` rather than pointed at a line that no longer says what was cited.
///
/// # Attribution comes from this module, not from a pattern
///
/// Which coordinates name the target is decided by `parse` and `drift_target`, the same code the drift report
/// uses, and each rewrite is an exact byte span from `Coord::span`. That matters: the drift report is a floor
/// rather than a census, because a coordinate can be hidden by coincidence - a number that happens to name a
/// line whose content matches after the shift is reported as unmoved while being semantically wrong. Repairing
/// only the reported findings would therefore leave half the corpus stale.
///
/// # Why a citing line has to be unchanged
///
/// A coordinate moves only if it was written when the target had its old numbering. Prose added after the
/// edit already counts the new file, so shifting it would break a correct citation - the same new-versus-
/// old confusion that once destroyed a file worth days of work. That is decided per line from the site's own
/// diff, in whichever repository tracks the site, since library and tooling code live in two different ones.
pub fn shift(repo: &Repo, target_rel: &Path, baseline: &str, apply: bool) -> Result<Shift, String> {
    // The target may live in a different repository than the corpus root: `Repo::discover` resolves to the
    // library, while the tooling crate is tracked by the workspace one level up. Resolving only against the
    // corpus root reports the file absent, which is a refusal rather than a wrong edit, but it silently disables
    // the repair for exactly the files this crate edits most - measured, all five edited tools files came back
    // "absent at HEAD" until this was resolved. So look for the file under the root and then under its parent,
    // and ask whichever repository actually owns it for the baseline.
    let parent = repo.root().parent();
    let abs = [
        repo.root().join(target_rel),
        parent.map(|p| p.join(target_rel)).unwrap_or_default(),
    ]
    .into_iter()
    .find(|p| p.is_file())
    .ok_or_else(|| {
        format!(
            "no {} under {} or its parent",
            target_rel.display(),
            repo.root().display()
        )
    })?;
    let root = owner_repo(&abs)
        .ok_or_else(|| format!("{} is not inside a git repository", abs.display()))?;
    let rel = abs.strip_prefix(&root).unwrap_or(target_rel).to_path_buf();
    let mut batch = BlobBatch::new(&root);
    let head = match batch.lines_at(baseline, &rel) {
        Blob::Lines(v) => v,
        Blob::Absent => {
            return Err(format!(
                "{} absent at {baseline} in {}",
                rel.display(),
                root.display()
            ));
        }
        Blob::Dead => {
            return Err("git cat-file stream died; nothing further can be trusted".to_string());
        }
    };
    batch.finish();
    let now = read_lines(&abs).map_err(|e| format!("could not read {}: {e}", abs.display()))?;

    let hunks = match diff_file(&root, &rel, baseline) {
        Some(h) if !h.is_empty() => h,
        Some(_) => {
            return Err(format!(
                "{} has no diff hunks against {baseline}; nothing moved, so there is nothing to repair",
                rel.display()
            ));
        }
        // The baseline blob could not be read, so there is no old numbering to map from.
        None => return Err(format!("{rel:?} absent at {baseline}")),
    };

    let delta = now.len() as i64 - head.len() as i64;
    let numbering = Numbering::new(hunks, head.clone(), now.clone());
    // The headers are only a hypothesis about the numbering; the file bodies are the evidence. A reader that
    // misunderstood a zero-count header would otherwise renumber a corpus with confidence.
    numbering.verify()?;
    let cut = numbering.cut();
    let replaced_lines = (0..head.len())
        .filter(|i| numbering.map(*i as u32 + 1).is_none())
        .count();

    let mut out = Shift {
        cut,
        delta,
        hunks: numbering.hunks.len(),
        replaced_lines,
        baseline_lines: head.len() as u32,
        edits: Vec::new(),
        skips: Vec::new(),
    };
    let Parsed { cites, .. } = parse(repo);
    let mut cache: BTreeMap<(PathBuf, PathBuf), Option<Vec<Hunk>>> = BTreeMap::new();
    for (cite, cands) in &cites {
        let DriftTarget::Local(tgt) = drift_target(cite, repo.root(), cands) else {
            continue;
        };
        if tgt != abs.as_path() {
            continue;
        }
        let site = &cite.site;
        let owner = match owner_repo(&site.path) {
            Some(r) => r,
            None => {
                for c in &cite.coords {
                    out.skips
                        .push((site.path.clone(), site.line, c.line, Skip::NoBaseline));
                }
                continue;
            }
        };
        let rel = site
            .path
            .strip_prefix(&owner)
            .unwrap_or(&site.path)
            .to_path_buf();
        let hunks = cache
            .entry((owner.clone(), rel.clone()))
            .or_insert_with(|| changed_lines(&owner, &rel, baseline))
            .clone();
        let hunks = match hunks {
            Some(h) => h,
            None => {
                for c in &cite.coords {
                    out.skips
                        .push((site.path.clone(), site.line, c.line, Skip::NoBaseline));
                }
                continue;
            }
        };
        let fresh = hunks
            .iter()
            .any(|h| site.line >= h.start && site.line < h.start + h.count);
        for c in &cite.coords {
            let Some((start, end)) = c.span else {
                out.skips
                    .push((site.path.clone(), site.line, c.line, Skip::NoSpan));
                continue;
            };
            // A number past the end of the baseline file never denoted a line, so it has no old position to
            // move from. Shifting it would rewrite a fabrication into a different fabrication and hide it from
            // the range audit's attention as if it had been repaired.
            if c.line > out.baseline_lines {
                out.skips
                    .push((site.path.clone(), site.line, c.line, Skip::OutOfRange));
                continue;
            }
            // Decide from the mapping, not from a single boundary: between two hunks a coordinate can still name
            // its own line even though it sits above the first moved one, and past the last hunk the offset is
            // the running total rather than one constant delta.
            let mapped = numbering.map(c.line);
            if mapped == Some(c.line) {
                out.skips
                    .push((site.path.clone(), site.line, c.line, Skip::Unaffected));
                continue;
            }
            if fresh {
                out.skips
                    .push((site.path.clone(), site.line, c.line, Skip::SiteIsNew));
                continue;
            }
            let Some(new) = mapped else {
                // The target line itself was rewritten, so the citation names a line that no longer exists in
                // the form it was written against. A number could be manufactured for it, but it would be a
                // guess about intent, which is what the range audit is for.
                out.skips
                    .push((site.path.clone(), site.line, c.line, Skip::LineReplaced));
                continue;
            };
            out.edits.push(Edit {
                path: site.path.clone(),
                line: site.line,
                start,
                end,
                old: c.line,
                new,
            });
        }
    }

    out.edits
        .sort_by(|a, b| (&a.path, a.line, a.start).cmp(&(&b.path, b.line, b.start)));
    if !apply {
        return Ok(out);
    }
    let mut by_file: BTreeMap<PathBuf, Vec<&Edit>> = BTreeMap::new();
    for e in &out.edits {
        by_file.entry(e.path.clone()).or_default().push(e);
    }
    for (path, list) in by_file {
        // One read, not two, and not `read_lines`: the byte spans came from text this same file was parsed
        // from, so the rewrite has to index the identical line array. `BufReader::lines` also drops a final
        // terminator, which would silently rewrite EOF in every cited file and make the repair diff appear to
        // touch the end of each one.
        let raw = fs::read_to_string(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        let had_final_newline = raw.ends_with('\n');
        let mut lines: Vec<String> = raw.lines().map(str::to_string).collect();
        // Applying each line's edits back to front keeps earlier byte spans valid after a length change.
        for e in list.iter().rev() {
            let row = &mut lines[(e.line - 1) as usize];
            row.replace_range(e.start..e.end, &e.new.to_string());
        }
        let mut body = lines.join("\n");
        if had_final_newline {
            body.push('\n');
        }
        fs::write(&path, body).map_err(|err| format!("{}: {err}", path.display()))?;
    }
    Ok(out)
}

/// Which half of the README policy a line breaks.
///
/// The owner's ruling, 2026-12-24: a README states how to use the library, how to test it, and what is done and
/// not done. Nothing else. Two mechanically checkable prohibitions follow: no citation coordinates, and no table
/// cell carrying evidence prose.
#[derive(Copy, Clone, Debug, PartialEq, Eq)]
pub enum ReadmeBreach {
    /// A `file.ext:NN` coordinate the citation screens would treat as a live reference.
    Coordinate,
    /// A bare `:NNNN` continuation with no file name in front of it. The dangerous one: it attributes to whichever
    /// file was named last, so a range check passes against a file the prose never mentioned.
    BareCoordinate,
    /// A table cell long enough to wrap, which is what made the dashboard rows render many lines tall.
    WideCell,
}

impl fmt::Display for ReadmeBreach {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ReadmeBreach::Coordinate => "coordinate",
            ReadmeBreach::BareCoordinate => "bare-coordinate",
            ReadmeBreach::WideCell => "wide-cell",
        })
    }
}

/// One README line that breaks the policy, carrying enough text to fix it without reopening the file.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReadmeViolation {
    pub line: u32,
    pub kind: ReadmeBreach,
    pub detail: String,
}

/// True for a table row that scores something, i.e. one carrying a cleared/partial/absent gate glyph.
///
/// The width rule is deliberately scoped to these rows. The owner's complaint was that dashboard rows rendered many
/// lines tall, and the cause is a score row carrying an evidence sentence: a row that is mostly single-character
/// columns gets a minimum width pinned by one long cell. Navigation and doc-map tables in the same READMEs are
/// *meant* to hold prose, so a limit that applied to every table would reject content the policy asks for.
pub fn is_score_row(row: &str) -> bool {
    row.contains('\u{2713}') || row.contains('\u{2717}') || row.contains('\u{00bd}')
}

/// The longest table cell on a markdown row, in characters, or `None` if the line is not a row.
///
/// Cell length, not column count times width, is the load-bearing number: a column cannot be narrower than its
/// longest unbreakable token, so a long cell is the one that wraps, and a wrapped cell is the tall row. Measured
/// on this tree at the time of writing: the score-row cells that caused the complaint were 453, 639 and 702
/// characters, and after the repair the widest score-row cell is 41 in the workspace README and 44 in the library
/// one. A separator row reports zero.
pub fn widest_cell(row: &str) -> Option<usize> {
    let trimmed = row.trim();
    if trimmed.len() < 3 || !trimmed.starts_with('|') || !trimmed.ends_with('|') {
        return None;
    }
    // `|a|b|`.split('|') is ["", "a", "b", ""]: drop exactly the two phantom ends, keep real empty cells because
    // an empty cell still occupies a column.
    let parts: Vec<&str> = trimmed.split('|').skip(1).collect();
    let cells: Vec<&str> = parts[..parts.len() - 1].iter().map(|c| c.trim()).collect();
    if cells.is_empty() {
        return None;
    }
    if cells
        .iter()
        .all(|c| !c.is_empty() && c.chars().all(|ch| matches!(ch, '-' | ':' | ' ')))
    {
        return Some(0);
    }
    Some(cells.iter().map(|c| c.chars().count()).max().unwrap_or(0))
}

/// True when a colon at `at` begins a bare coordinate rather than a time, a port, or a named cluster.
///
/// A file token followed by colon-digits, a clock time, and a URL authority are all excluded: the first is a
/// named cluster `parse_clusters` already reports, the others are times and ports. Only a colon at a token start
/// reads as a continuation. Shapes are named, not written out: this crate's sources are scanned by their own screen.
fn colon_is_bare(text: &str, at: usize) -> bool {
    match at.checked_sub(1).map(|j| text.as_bytes()[j]) {
        None => true,
        Some(ch) => {
            !(ch.is_ascii_alphanumeric() || matches!(ch, b'.' | b'/' | b'-' | b'_' | b':' | b')'))
        }
    }
}

/// Check one README against the owner's policy.
///
/// Coordinates are found with [`parse_clusters`], the same grammar the screens use, deliberately: the policy is
/// that an author writes no coordinate in a README at all, so the gate has to reject exactly the forms the screens
/// would act on. Where [`crate::quote::unexplained_verdicts`] keeps a weaker substring test so it can see a
/// mis-parsing screen, sharing the grammar here is the point rather than a shortcut.
pub fn readme_violations(path: &Path, cell_limit: usize) -> io::Result<Vec<ReadmeViolation>> {
    let lines = read_lines(path)?;
    let mut out = Vec::new();
    for (i, text) in lines.iter().enumerate() {
        let line = (i + 1) as u32;
        if text.contains(IGNORE_MARKER) {
            continue;
        }
        let site = Site {
            path: path.to_path_buf(),
            line,
            text: text.clone(),
        };
        for c in parse_clusters(text, site) {
            out.push(ReadmeViolation {
                line,
                kind: ReadmeBreach::Coordinate,
                detail: format!(
                    "{}:{}",
                    c.qualified,
                    c.lines()
                        .iter()
                        .map(|n| n.to_string())
                        .collect::<Vec<_>>()
                        .join(",")
                ),
            });
        }
        let mut start = 0usize;
        while let Some(pos) = text[start..].find(':') {
            let at = start + pos;
            start = at + 1;
            if !colon_is_bare(text, at) {
                continue;
            }
            let digits = text[at + 1..]
                .bytes()
                .take_while(u8::is_ascii_digit)
                .count();
            if digits >= 3 {
                out.push(ReadmeViolation {
                    line,
                    kind: ReadmeBreach::BareCoordinate,
                    detail: format!(":{}", &text[at + 1..at + 1 + digits]),
                });
            }
        }
        if is_score_row(text) {
            // The limit rides in the `filter` so this is one `if let` rather than a nested pair, which
            // `-D clippy::collapsible_if` rejects.
            if let Some(w) = widest_cell(text).filter(|w| *w > cell_limit) {
                out.push(ReadmeViolation {
                    line,
                    kind: ReadmeBreach::WideCell,
                    detail: format!("{w}-char cell > {cell_limit}"),
                });
            }
        }
    }
    Ok(out)
}
