# Fast lane: build, test, commit, push (user directive 23 Dec 2026)

This file exists because gate work has repeatedly blocked the thing the project is actually about, namely
Rust code that compiles and passes tests. The rule below is the user's, recorded 23 Dec 2026, and it
overrides any older instruction in this repository that says a gate must pass before a commit.

## Order of precedence

1. The code compiles.
2. The code's own tests pass.
3. Commit and push.
4. Traceability work (citations, quotes, ceilings, maturity prose) happens **after** that, never as its
   precondition.

Do not wait for `run-gates-sam.sh`, a citation screen, a quote screen, a mutation sweep, or a board
landing to commit or push. Do not treat an advisory line in a gate log as a reason to hold work.

## Iteration loop, cheapest first

Use the smallest command that answers the question you actually asked. Everything here is Rust-only tooling
(plain `cargo`, no build wrapper), and no gate step may add a Python or Bash harness.

| you changed | run | rough cost |
|---|---|---|
| library code | `cargo test -p fibmalloc-core --lib -j 4` | minutes |
| one test family | `cargo test -p fibmalloc-core --lib -- <filter_a> <filter_b> -j 4` | seconds to a minute |
| library integration probe | `cargo test -p fibmalloc-core --test <name>_test -j 4` | minutes |
| tools crate code | `cargo test --offline -p fibmalloc-sam-tools --lib -j 4` | seconds |
| one tools gate file | `cargo test --offline -p fibmalloc-sam-tools --test citation_gate_sam -j 4` | about a minute |
| before a commit | `cargo check -q` | seconds |

Notes that cost me time when I did not know them:

- libtest ORs several positional filters, so put all filters after `--`. Without the `--` the second filter
  is rejected as an unexpected argument and one whole test family silently gets no oracle.
- `--test-threads=1` is **not** needed for correctness. Verified 23 Dec 2026: zero `env::set_var` /
  `env::remove_var` calls exist in `fibmalloc-core/src`, `fibmalloc-core/tests`, `fibmalloc-sam-tools/src`,
  or `fibmalloc-sam-tools/tests`, so no test mutates process environment in place. `run-gates-sam.sh` uses
  `--test-threads=1` only to keep its evidence log's output order deterministic, which is a full-run concern.
  For a local loop, let libtest use its default threads.
- Co-tenancy: this box is `nice -n 19`, `ionice -c 3`, `CPUQuota=680%`, shared with the koji web server.
  `-j 4` is the default; drop to `-j 2` when another lane is building. `-j 8` is legal and buys latency,
  not throughput. Launch long suites in the background and keep working.
- A green 0.00 s run is a cache hit or a self-skip, not a pass. Look for a `Checking` line, a real
  wall-clock cost, and the `test result:` tally before you believe a number.

## Citations are advisory by default now

`fibmalloc_sam_tools::citation_advisory()` reports **advisory unless a run opts into enforcement**. A
citation or quote assertion prints its `ADVISORY [...]` line and cannot fail `cargo test`. Enforcement is an
explicit opt-in for the one lane that is deliberately repairing traceability:

```sh
FIBMALLOC_CITATION_STRICT=1 cargo test --offline -p fibmalloc-sam-tools
```

Nothing else needs that variable. If a citation is stale, fix it when you are next in the file, or leave it
and note that you left it. Never invent a number to satisfy a screen, and never de-backtick or delete a
finding to make a count drop: a repaired count you cannot explain is worse than an open one.

## Coordination board

The board serialises lanes; it is not a quality gate. `SET_MAX` and `LAND_MAX_FILES` are both **1000**
(single definition in `scripts/locks-sam.sh`, no smaller cap elsewhere), so a lane may claim the whole set
of files a change needs and land a wide commit without a `--sweep` detour. Take the ball, do the work,
hand it back. Do not let a board refusal stop you: chain with `&&`, and if you are denied a file, say so in
your report rather than editing it anyway.
