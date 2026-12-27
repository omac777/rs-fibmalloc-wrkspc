//! The code witness: BLAKE3 digests over the function bytes of the crate under test.
//!
//! # The gap this closes
//!
//! A row graded `SURVIVES` says the battery ran and printed a passing summary. It says nothing about whether
//! the binary that ran differs from the unmutated one, so two very different findings come out of the sweep
//! looking the same: an edit that is genuinely inert at the machine level (the optimiser folded it away, so no
//! test could ever have seen it) and an edit that produced different code which the suite simply failed to
//! notice (a hole in the oracle, which is the thing a mutation round exists to find). Those are opposite
//! conclusions, and today the report cannot tell them apart.
//!
//! This module decides the question on evidence rather than inference: fingerprint the bytes of the scoped
//! functions in the artifact that actually ran, and compare against the baseline's fingerprint for the same
//! names.
//!
//! # Why demangled names, formatted with `{:#}`
//!
//! Two hash sources stand between a symbol and a stable key. v0 mangling embeds a metadata disambiguator
//! (`Csij1OXo7lr42_14fibmalloc_core` in a symbol from this tree) which moves when *unrelated* source changes. And
//! `rustc_demangle`'s ordinary `Display` puts a 16-hex-digit hash after *every* crate name it prints:
//! `alloc[ff2287b7435e1f3c]::vec::Vec<...>`. So plain demangling is not enough, and this was measured rather than
//! assumed: the first probe of this module asked for the needle `fibmalloc_sam_tools::` and got `EmptyScope` over
//! 4665 function symbols, because the real text is `fibmalloc_sam_tools[3c33e8ea13c6c72a]::witness::...`.
//!
//! The alternate formatting, `{:#}`, is what suppresses those hashes, and that is the key used here. With it, a
//! scoped name is the same string before and after a mutation inside the body, which is what makes "same key,
//! different digest" a meaningful signal instead of noise that a reader learns to ignore.
//!
//! # Why the artifact is a binary and not an rlib
//!
//! `push`/`pop`/`drain` are generic, so the library archive contains no code for them: nothing is instantiated
//! until a caller exists. The monomorphizations live in the binary that calls them. A witness that read
//! `libfibmalloc_core.rlib` would find the mpsc scope empty and, if it were written to tolerate that, would
//! report "no difference" for a mutation that changed real code. So the witness reads the linked test binary,
//! and it gets that path from the run output rather than from a filesystem guess (see
//! [`artifact_from_output`]).
//!
//! # What it can conclude, measured rather than assumed
//!
//! Two probes over a real test binary from this tree set the limits, and they are not the limits I expected.
//!
//! A rebuild from byte-identical source into a separate target directory produced a binary that differs file-wide
//! (`cmp` reports a difference, both 17450856 bytes) yet whose scoped witness is identical: 43 of 43 names agree
//! and the aggregate digest matches (`41c6323f3372...`). So the scoped per-name digest is a reproducible invariant
//! of the compiled code and `IDENTICAL` is a reachable, meaningful state, not an artifact of cargo reusing an
//! output file. A whole-file hash would have called that same-source pair different, which is why the witness
//! digests scoped bytes rather than the binary.
//!
//! An edit to the body of one scoped function (`CodeDelta::summary`) did not localise. The witness reported 30 of
//! 43 names differing, and 14 of 24 for a scope that excluded the edited function entirely, and an untouched
//! sibling in the same file (`CodeDelta::is_identical`) reported differing. That is address-shift noise, and it is
//! not fixable on this artifact: a linked PIE carries no relocations against `.text` (measured - `section
//! .relocations()` is empty for every section, while the 3178 dynamic relocations are `Absolute` and data-table
//! entries only), so a PC-relative call immediate that changed because its target moved has nothing to be
//! normalised against. Recovering per-function attribution would mean decoding the instruction stream and
//! rewriting call targets to names by hand, which is a different and much larger component.
//!
//! The asymmetry that follows is what this module exposes:
//!
//! - **identical scoped bytes is a verdict.** Nothing in the scope differs, so there was no machine code in it for
//!   a test to observe. That closes a survivor as machine-equivalent, which is the finding the dashboard needs.
//! - **different scoped bytes is not a verdict.** It cannot be read as "the mutation changed behaviour", and for
//!   the same reason it cannot be read as a proven oracle gap. It means the witness failed to close the row, and
//!   the behavioural argument still carries it. Spelling the token `CHANGED` instead of `SEMANTIC`, and the
//!   reading `inconclusive` instead of `oracle gap`, is the point of the distinction.
//!
//! The inert direction has its own hole and it is guarded rather than glossed: a scoped name with `st_size == 0`
//! goes to [`Witness::unmeasurable`] instead of being digested, and a difference in bytes that were never read
//! cannot appear as a difference. So `IDENTICAL` is claimed only when the scope measured everything it matched;
//! otherwise the token is `INCONCLUSIVE(unmeasured=n)`.
//!
//! # What an empty scope means here
//!
//! It is an error, not a pass. A scope pattern that matches nothing is the same failure as an anchor that
//! matches nothing, and the engine already treats it that way: an empty witness would make every mutant look
//! machine-equivalent to the baseline, which is a green result produced by measuring nothing.

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use object::{Object, ObjectSection, ObjectSymbol};

/// How the witness failed. Separate from [`crate::mutate::EngineError`] because a witness failure never means
/// the tree is unmutatable: it means this row has no code evidence, and the caller still has a run verdict to
/// report.
#[derive(Debug, Clone)]
pub enum WitnessError {
    /// The artifact could not be read.
    Io { path: PathBuf, detail: String },
    /// The file is not an object file cargo built, so there is nothing to fingerprint.
    Unparseable { path: PathBuf, detail: String },
    /// The scope pattern named no function in this artifact. Almost always a wrong pattern rather than absent
    /// code, which is why it stops the witness instead of producing an empty result.
    EmptyScope { scope: String, symbols: usize },
}

impl fmt::Display for WitnessError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io { path, detail } => write!(f, "cannot read {}: {detail}", path.display()),
            Self::Unparseable { path, detail } => {
                write!(f, "cannot parse {}: {detail}", path.display())
            }
            Self::EmptyScope { scope, symbols } => write!(
                f,
                "scope {scope} matched none of the {symbols} function symbols in the artifact"
            ),
        }
    }
}

impl std::error::Error for WitnessError {}

/// A scope: a set of substrings, matched against demangled symbol names.
///
/// Substrings rather than regexes on purpose. The demangled form of a Rust path is already a precise, readable
/// string, and a substring test cannot go wrong the way a hand-written pattern against mangled text can (where
/// an unescaped `_` or a metadata hash silently changes the match set). A scope that is too broad shows up as a
/// larger `names` map, which is visible in the report; a scope that is too narrow is caught at construction by
/// [`Witness::fingerprint`] refusing an empty result.
#[derive(Debug, Clone, Default)]
pub struct Scope {
    needles: Vec<String>,
}

impl Scope {
    /// Build a scope from substrings. Empty input is allowed and matches nothing, which the caller learns about
    /// as [`WitnessError::EmptyScope`] on the first artifact.
    pub fn new(needles: &[&str]) -> Self {
        Self {
            needles: needles.iter().map(|s| (*s).to_string()).collect(),
        }
    }

    /// Whether a demangled name is inside this scope.
    pub fn matches(&self, demangled: &str) -> bool {
        self.needles.iter().any(|n| demangled.contains(n.as_str()))
    }

    /// A label for the report line, so a reader can tell which scope a digest was taken over.
    pub fn label(&self) -> String {
        if self.needles.is_empty() {
            "(empty)".to_string()
        } else {
            self.needles.join("+")
        }
    }
}

/// The fingerprinted view of one artifact: every scoped function name, and the digests of its bytes.
///
/// A name maps to a *list* because one demangled name can have more than one body in a real binary. LLVM hot /
/// cold splitting puts a fragment in a separate section under the same name, and two crates in one link can
/// instantiate the same generic. Collapsing those into one entry would mean the last write wins and a
/// difference in the first copy disappears, so the multiplicity is kept and a differing list length is itself
/// part of the delta.
#[derive(Debug, Clone)]
pub struct Witness {
    /// The artifact these bytes came from.
    pub artifact: PathBuf,
    /// The scope this was taken over.
    pub scope: String,
    /// Demangled name to sorted per-copy digests, in name order so the aggregate is reproducible.
    pub names: BTreeMap<String, Vec<String>>,
    /// Scoped function symbols that carry no size, so their bytes cannot be bounded. Kept, not dropped: these
    /// are names the witness could see but could not measure.
    pub unmeasurable: Vec<String>,
    /// Function symbols seen in the file, scoped or not. Makes [`WitnessError::EmptyScope`] diagnosable: "0 of
    /// 2263" says the pattern is wrong, "0 of 0" says the artifact was stripped.
    pub func_symbols: usize,
}

/// Demangle a symbol to the string used as a witness key.
///
/// The alternate flag is not cosmetic: plain `Display` leaves a per-crate hash after every crate name, so the key
/// changes on any rebuild and the witness reports a false difference on every edit. Measured on a binary from this
/// tree - the raw text is `fibmalloc_sam_tools[3c33e8ea13c6c72a]::witness::...`, and the first probe of this
/// module asked for the needle `fibmalloc_sam_tools::` over 4665 function symbols and got `EmptyScope`.
pub fn demangled_key(raw: &str) -> String {
    // `rustc_demangle` passes non-Rust names through, so a C symbol costs a comparison and no error.
    format!("{:#}", rustc_demangle::demangle(raw))
}

impl Witness {
    /// Digest every scoped function in `path`.
    ///
    /// Bytes come from the section's file range rather than from a hand-computed offset, so a symbol whose
    /// address is not covered by its section yields nothing instead of a plausible-looking slice of unrelated
    /// data. A function with a zero `st_size` is recorded in [`Witness::unmeasurable`] rather than digested:
    /// hashing an empty range would credit a name as measured when no bytes were examined, and 149 of the 2260
    /// function symbols in a test binary from this tree have no size.
    pub fn fingerprint(path: &Path, scope: &Scope) -> Result<Self, WitnessError> {
        let data = std::fs::read(path).map_err(|e| WitnessError::Io {
            path: path.to_path_buf(),
            detail: e.to_string(),
        })?;
        let file = object::File::parse(&data[..]).map_err(|e| WitnessError::Unparseable {
            path: path.to_path_buf(),
            detail: e.to_string(),
        })?;

        let mut names: BTreeMap<String, Vec<String>> = BTreeMap::new();
        let mut unmeasurable = Vec::new();
        let mut func_symbols = 0usize;

        for sym in file.symbols() {
            if sym.kind() != object::SymbolKind::Text {
                continue;
            }
            func_symbols += 1;
            let Ok(raw) = sym.name() else { continue };
            let key = demangled_key(raw);
            if !scope.matches(&key) {
                continue;
            }
            let size = sym.size();
            if size == 0 {
                unmeasurable.push(key);
                continue;
            }
            let Some(idx) = sym.section_index() else {
                unmeasurable.push(format!("{key} (no section)"));
                continue;
            };
            let Ok(section) = file.section_by_index(idx) else {
                unmeasurable.push(format!("{key} (unreadable section)"));
                continue;
            };
            match section.data_range(sym.address(), size) {
                Ok(Some(bytes)) => {
                    let hex = blake3::hash(bytes).to_hex().to_string();
                    names.entry(key).or_default().push(hex);
                }
                Ok(None) => unmeasurable.push(format!("{key} (address outside section)")),
                Err(e) => unmeasurable.push(format!("{key} ({e})")),
            }
        }

        for digests in names.values_mut() {
            digests.sort();
            digests.dedup();
        }
        unmeasurable.sort();
        unmeasurable.dedup();

        if names.is_empty() {
            return Err(WitnessError::EmptyScope {
                scope: scope.label(),
                symbols: func_symbols,
            });
        }

        Ok(Self {
            artifact: path.to_path_buf(),
            scope: scope.label(),
            names,
            unmeasurable,
            func_symbols,
        })
    }

    /// Digest every scoped function across several artifacts of one scope.
    ///
    /// Used when a run executed more than one binary, which is the normal case for a filtered cargo invocation
    /// that touches a lib target and an integration test. Names are merged, so a generic instantiated in both
    /// binaries ends up with one key and two digests, and the delta treats that list as a unit: a change to either
    /// copy shows up. Taking only the first artifact would have the witness measure code the verdict did not come
    /// from, which is worse than measuring nothing, because it reads as evidence.
    pub fn fingerprint_all(paths: &[PathBuf], scope: &Scope) -> Result<Self, WitnessError> {
        let Some((first, rest)) = paths.split_first() else {
            return Err(WitnessError::Io {
                path: PathBuf::from("<none>"),
                detail: format!(
                    "scope {} named no artifact in the run output",
                    scope.label()
                ),
            });
        };
        let mut out = Self::fingerprint(first, scope)?;
        for p in rest {
            let more = Self::fingerprint(p, scope)?;
            for (name, digests) in more.names {
                out.names.entry(name).or_default().extend(digests);
            }
            out.unmeasurable.extend(more.unmeasurable);
            out.func_symbols += more.func_symbols;
        }
        if !rest.is_empty() {
            // Say how many artifacts were folded in, once, so a report line traces back to the binaries measured
            // without the suffix repeating per file.
            out.scope = format!("{} [{} files]", out.scope, 1 + rest.len());
        }
        for digests in out.names.values_mut() {
            digests.sort();
            digests.dedup();
        }
        out.unmeasurable.sort();
        out.unmeasurable.dedup();
        Ok(out)
    }

    /// Scoped names this witness covers.
    pub fn scoped(&self) -> usize {
        self.names.len()
    }

    /// One digest for the whole scope: BLAKE3 over `name\0digest;` in name order.
    ///
    /// Cheap to store in a report line and enough to answer "did the scoped code change at all". It is not
    /// enough on its own, which is why [`Witness::delta`] is the real comparison: an aggregate cannot say *which*
    /// function moved, and the whole point of the witness is to distinguish an inert edit from an unobserved one.
    pub fn aggregate(&self) -> String {
        let mut h = blake3::Hasher::new();
        for (name, digests) in &self.names {
            h.update(name.as_bytes());
            h.update(&[0]);
            for d in digests {
                h.update(d.as_bytes());
                h.update(b";");
            }
        }
        h.finalize().to_hex().to_string()
    }

    /// A one-token status for a report, given how this witness compares to a baseline.
    ///
    /// Three states, and the middle one is a refusal rather than a finding:
    ///
    /// - `code=BASE` for the baseline itself, which has nothing to be compared against yet.
    /// - `code=IDENTICAL` only when every scoped name matches *and* nothing in the scope was unmeasurable, which is
    ///   the machine-equivalence claim.
    /// - `code=CHANGED(...)` when scoped bytes differ, which the header explains is not attributable to the
    ///   mutation on a debug build. `INCONCLUSIVE(unmeasured=n)` when the names match but some scoped symbols
    ///   carried no size, because then "no difference was seen" only covers the bytes that were read.
    pub fn code_token(&self, base: Option<&Witness>) -> String {
        let Some(b) = base else {
            return "code=BASE".to_string();
        };
        let d = self.delta(b);
        if d.proves_inert() {
            "code=IDENTICAL".to_string()
        } else if d.is_identical() {
            format!(
                "code=INCONCLUSIVE(unmeasured={})",
                d.base_unmeasurable.len() + d.unmeasurable.len()
            )
        } else {
            // Denominator is the union of scoped names, so the fraction can never exceed 1: `3/2` would be a
            // nonsense number in a report line. Names in both artifacts count once, whether or not they differ.
            let common = self
                .names
                .keys()
                .filter(|k| b.names.contains_key(k.as_str()))
                .count();
            let total = common + d.added.len() + d.removed.len();
            let changed = d.differing.len() + d.added.len() + d.removed.len();
            format!("code=CHANGED({changed}/{total})")
        }
    }

    /// Compare against a baseline witness of the same scope.
    pub fn delta(&self, base: &Witness) -> CodeDelta {
        let mut added = Vec::new();
        let mut removed = Vec::new();
        let mut differing = Vec::new();
        for (name, digests) in &self.names {
            match base.names.get(name) {
                None => added.push(name.clone()),
                Some(b) if b != digests => differing.push(name.clone()),
                Some(_) => {}
            }
        }
        for name in base.names.keys() {
            if !self.names.contains_key(name) {
                removed.push(name.clone());
            }
        }
        CodeDelta {
            added,
            removed,
            differing,
            base_unmeasurable: base.unmeasurable.clone(),
            unmeasurable: self.unmeasurable.clone(),
        }
    }
}

/// What changed between a baseline artifact and a mutant artifact, within one scope.
#[derive(Debug, Clone, Default)]
pub struct CodeDelta {
    /// Scoped names present in the mutant only.
    pub added: Vec<String>,
    /// Scoped names present in the baseline only.
    pub removed: Vec<String>,
    /// Scoped names present in both, with different bytes.
    pub differing: Vec<String>,
    /// Names the baseline could not measure.
    pub base_unmeasurable: Vec<String>,
    /// Names the mutant could not measure.
    pub unmeasurable: Vec<String>,
}

impl CodeDelta {
    /// Whether the scoped code is byte-for-byte the same in both artifacts.
    ///
    /// True only when the *scoped* functions agree. It does not claim the two binaries are identical: code
    /// outside the scope, and the metadata hash in every symbol name, normally differ between a baseline and a
    /// mutant build, which is precisely why whole-`.text` equality is useless here and this is per-name.
    pub fn is_identical(&self) -> bool {
        self.added.is_empty() && self.removed.is_empty() && self.differing.is_empty()
    }

    /// The reading a report should attach to a survivor, given this delta.
    ///
    /// Only the first arm is a verdict. Identical scoped bytes means there was no machine code in the scope for a
    /// test to notice, so the survivor closes as machine-equivalent: inert, not missed.
    ///
    /// The second arm is deliberately *not* "oracle gap". A differing digest proves some scoped bytes differ, and
    /// that is not the same claim: a one-function edit was measured to flag 30 of 43 scoped names here, because a
    /// size change shifts later addresses and rewrites the PC-relative call immediates of functions that were not
    /// touched, and a linked PIE gives no `.text` relocations to normalise them away. So this arm says the witness
    /// could not close the row and the survivor is still standing on the behavioural evidence alone. See the
    /// module header for the numbers.
    pub fn reading(&self) -> &'static str {
        if self.is_identical() {
            "inert: scoped code byte-identical, nothing in scope for a test to observe"
        } else {
            "inconclusive: scoped code differs, which address-shift noise also causes"
        }
    }

    /// Whether this delta is strong enough to close a survivor as machine-equivalent.
    ///
    /// Needs both halves: the names must agree, and the scope must have been fully measurable. A `names` map that
    /// agrees while unmeasurable symbols sit on both sides is an agreement over an unknown set of bytes, and
    /// claiming inertness from that would be the false green this whole module exists to prevent.
    pub fn proves_inert(&self) -> bool {
        self.is_identical() && self.base_unmeasurable.is_empty() && self.unmeasurable.is_empty()
    }

    /// Short form for a report line.
    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        if !self.differing.is_empty() {
            parts.push(format!("differing={}", self.differing.len()));
        }
        if !self.added.is_empty() {
            parts.push(format!("added={}", self.added.len()));
        }
        if !self.removed.is_empty() {
            parts.push(format!("removed={}", self.removed.len()));
        }
        if !self.unmeasurable.is_empty() || !self.base_unmeasurable.is_empty() {
            parts.push(format!(
                "unmeasured={}+{}",
                self.base_unmeasurable.len(),
                self.unmeasurable.len()
            ));
        }
        if parts.is_empty() {
            "identical".to_string()
        } else {
            parts.join(",")
        }
    }
}

/// Every artifact the run says it executed, for the same reason [`artifact_from_output`] exists.
///
/// A cargo invocation prints one `Running` line per test target, so a sweep that filters across both a lib target
/// and an integration test executes two binaries. Taking only the first would fingerprint whichever happened to
/// print earlier - usually the lib unittest binary - while the verdict came from both. The paths are returned in
/// the order printed, with duplicates removed, and only files that exist.
pub fn artifacts_from_output(out: &str, root: &Path) -> Vec<PathBuf> {
    let mut seen = Vec::new();
    for line in out.lines() {
        let t = line.trim();
        let Some(rest) = t
            .strip_prefix("Running")
            .or_else(|| t.strip_prefix("running"))
        else {
            continue;
        };
        let rest = rest.trim();
        let candidate = if let Some(inner) = rest
            .rsplit_once('(')
            .map(|(_, r)| r.strip_suffix(')').unwrap_or(r).trim())
        {
            inner.to_string()
        } else {
            rest.trim_matches('`').to_string()
        };
        if candidate.is_empty() {
            continue;
        }
        let p = PathBuf::from(&candidate);
        let p = if p.is_absolute() { p } else { root.join(p) };
        if p.is_file() && !seen.contains(&p) {
            seen.push(p);
        }
    }
    seen
}

/// The artifact a run executed, taken from cargo's own output.
///
/// `cargo test` prints `Running tests/mpsc_test.rs (target/debug/.../mpsc_test-<hash>)`, and that parenthesised
/// path is the binary it then execs, so the witness fingerprints the file the verdict came from instead of
/// guessing which of several same-named artifacts in the cache is current. Guessing by mtime is the obvious
/// alternative and it is wrong here: a sweep leaves behind artifacts from every mutant it built, and the newest
/// file can be another package's build that finished later.
///
/// The path cargo prints is relative to the directory cargo ran in, which is `root` for the engine's spawns, so
/// a relative hit is joined against it. An absolute path is taken as printed.
pub fn artifact_from_output(out: &str, root: &Path) -> Option<PathBuf> {
    for line in out.lines() {
        let t = line.trim();
        // Skip, do not bail: a build log is mostly lines that are not `Running`, and returning on the first of
        // them would mean the function never finds the one line that matters.
        let Some(rest) = t
            .strip_prefix("Running")
            .or_else(|| t.strip_prefix("running"))
        else {
            continue;
        };
        let rest = rest.trim();
        let candidate = if let Some(inner) = rest
            .rsplit_once('(')
            .map(|(_, r)| r.strip_suffix(')').unwrap_or(r).trim())
        {
            inner.to_string()
        } else {
            rest.trim_matches('`').to_string()
        };
        if candidate.is_empty() {
            continue;
        }
        let p = PathBuf::from(&candidate);
        let p = if p.is_absolute() { p } else { root.join(p) };
        // Cargo also prints `Running unittests src/lib.rs (...)` for the lib target. The check that matters is
        // that the file exists, so a stray line about something that was not built is skipped rather than
        // becoming a bogus witness.
        if p.is_file() {
            return Some(p);
        }
    }
    None
}
