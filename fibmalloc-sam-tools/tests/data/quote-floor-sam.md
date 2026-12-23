# Post-migration reach baseline for the quote screen, and the floors derived from it.
#
# Why this is a separate artefact and not more lines in `quote-full-sam.log`: that file is the shell's frozen
# pre-migration capture, and `oracle()` takes the LAST parseable `check-citations:` summary as its totals.
# Appending a second summary there would have silently re-pointed every expectation drawn from it, including the
# `quote_mismatch` floor, while looking like an additive annotation. Two captures with two provenances, two files.
#
# Provenance of the live numbers, measured 2026-12-23 rather than assumed:
#   Library HEAD  : d2f70bc "citation: invert the enforcement default in the gate runner too", plus the
#                   uncommitted citation migration. That migrated working tree is what the live run screens.
#   Screen        : this workspace's `target/debug/fib-quote-sam`, rebuilt from the current `quote.rs`, so this
#                   baseline and the live gate runs share one screen logic (AGENTS.md section 14).
#   Invocation    : `fib-quote-sam --full`, default corpus = `docs-sam/**/*.md` + `fibmalloc-core/src/**/*.rs`.
#                   Plain and explicit-`--full` runs agree on all six counters on this tree.
#                   Read the counts below as dated, not as invariants: `citations` and `absent` move with every
#                   edit to a document in the corpus (adding 13 prose citations to one docs-sam file took the
#                   live total 4288 -> 4301 within this session), and `absent` also depends on the search root
#                   because bare-name candidate resolution starts from the current directory. `quote_spans` and
#                   `quote_mismatch` are the stable ones here and are the only two this file derives anything from.
#                   The figures recorded as KEY: value below were captured from the workspace root.
#   Comparison    : `git archive d2f70bc` extracted to a scratch dir and screened with the same binary, so the
#                   two sides differ in source content only, never in screen logic.
#   Corpus scope  : the generated register module is skipped by `quote::collect_ext` (it is inert by owner
#                   directive, so screening it as prose would report the register as a corpus of bad citations),
#                   which is why its 3376 internal coordinates do not appear in any total here. Passing it
#                   explicitly on the command line does read it: 3376 citations, 0 spans.
#
# live (migrated), default corpus, from the workspace root, 2026-12-23:
#   4288 citations; out_of_range=0 unvendored=498 absent=244 quote_spans=262 quote_mismatch=18
# (the same corpus from the library root reports absent=264 for the same reason given above; citations identical)
LIVE_QUOTE_SPANS: 262
LIVE_CITATIONS: 4288

# The drop is accounted for by corpus part, which is the evidence that the screen did not lose reach and that the
# migration is not a regression. Each row is the same binary over the named subset:
#   pre-migration content, default corpus           : 5278 citations; quote_spans=556 quote_mismatch=37
#   pre-migration content, docs-sam only            : 3899 citations; quote_spans=262 quote_mismatch=18
#   pre-migration content, fibmalloc-core/src only  : 1379 citations; quote_spans=294 quote_mismatch=19
#   migrated tree, fibmalloc-core/src only          : no summary line - 0 spans, which the binary reports as
#                                                     vacuous ("no backticked span was compared")
#   migrated tree, docs-sam only                    : 3899 citations; quote_spans=262 quote_mismatch=18
# Spans: the doc corpus contributes byte-identical numbers on both trees (3899 citations, 262 spans, 18 verdicts),
# which isolates the whole change to core sources. 262 + 294 = 556 before, 262 + 0 = 262 after. The 19 lost
# verdicts were all raised against core source lines, so `quote_mismatch` moves 37 -> 18 by the same cause.
# Citations close the same way: 4288 - 3899 = 389 left in core sources, down from 1379, and what survives is
# filename mentions rather than coordinates (the screen's own grammar, not a raw regex, is the count; one
# coordinate-shaped string remains in core and sits on a line marked `citation-check:ignore`).
# `absent` and `unvendored` are not comparable across invocations (search-root and corpus-scope effects, above);
# the same-comparison runs here differ by 518 -> 498 unvendored, which is the removed core coordinates leaving the
# unvendored path rather than anything the screen changed.
PREMIGRATION_QUOTE_SPANS_TOTAL: 556
PREMIGRATION_QUOTE_SPANS_DOCS: 262
PREMIGRATION_QUOTE_SPANS_CORE: 294
MIGRATED_QUOTE_SPANS_CORE: 0

# QUOTE_SPAN_FLOOR: derived, not chosen.
#   Both inputs are records in this pair of files. The shell capture's floor sat at 444 against a then-live 556, a
#   ratio of 0.799; applying that historical ratio to the post-migration total gives floor(262 * 444 / 556) = 209.
#   Stated plainly, it pairs a number measured before the policy (444) with one measured after it (262), so it is
#   a proportion carried across, not a measurement of any single tree.
#   It is NOT 262. A floor equal to today's total goes red when documentation improves, because retiring a bad
#   citation retires the span that carried it - the misaligned incentive this suite already removed once from its
#   verdict pin. It is NOT above 262 either: the migration is a one-way owner policy (no citations and no inert
#   citation tokens in core/facade/ABI source), so the core contribution can only move further toward zero, and a
#   floor that needed core backticks would forbid the policy it has to survive.
#   The primary guards are not this number: `is_vacuous` rejects spans == 0, `spans >= mismatch` and `citations >=
#   spans` are structural, claim-by-claim parity names any captured claim the tree still asserts that the screen
#   fails to report, and `quote_gate_sam::core_facade_and_abi_sources_add_no_spans` pins the policy side
#   directly - core sources must contribute exactly 0 spans, so a screen going blind cannot hide behind a floor.
QUOTE_SPAN_FLOOR: 209

# CITATION_FLOOR: kept at the shell capture's own 3381 rather than raised to today's live inventory. It remains a
#   true lower bound (the docs corpus alone measures 3899), and the counter exists to catch whole documents or
#   citations going missing, not to track prose growth. Raising it to a live total would convert an inventory
#   canary into a pin that goes red when documentation gets shorter - which is the frozen-count error the sibling
#   capture was rewritten away from, and it would also need re-measuring after every docs edit.
CITATION_FLOOR: 3381
