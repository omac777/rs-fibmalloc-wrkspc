# rs-fibmalloc-wrkspc

The workspace that builds the [rs-fibmalloc](https://github.com/omac777/rs-fibmalloc)
RISC-V port and everything used to prove it correct.

This repository holds the gating tools. The allocator itself is a submodule, so
that a tool which walks the tree can depend on `walkdir`, `regex`, and `nom`
without any of them reaching the crate that is supposed to ship with `libc`
alone.

## Layout

```
rs-fibmalloc/         the library repository, as a submodule
  fibmalloc-core/     the allocator; `libc` is its only external dependency
  docs-sam/           the analysis the port is built from
fibmalloc-sam-tools/  the Phase 4 gating tools: engines, binaries, gate tests
```

`rs-fibmalloc` is both a submodule and a workspace member, which is what lets one
command line drive the library tests and the gates from here.

## Why the split exists

An allocator that pulls a regex engine into a production build is an allocator
nobody can ship. Before the split, the citation audit, the mutation harness, the
disassembly gate, and the topology tables all lived inside `fibmalloc-core`, so
its dependency graph carried the tools. The invariant is now enforced rather than
intended:

```sh
mitts tree -p fibmalloc-core
```

must print `libc` and nothing else.

The record of how the split was done, including the two defects it surfaced, is
`rs-fibmalloc/docs-sam/fibmalloc-tools-workspace-sam.md`.

## The gates

Each gate is a Rust test, not a shell script. They read built artefacts, so build
first:

```sh
mitts build --release
mitts test -p fibmalloc-sam-tools --test citation_gate_sam --release
mitts test -p fibmalloc-sam-tools --test bare_gate_sam --release
mitts test -p fibmalloc-sam-tools --test disasm_gate_sam --release
mitts test -p fibmalloc-sam-tools --test topology_gate_sam --release
mitts test -p fibmalloc-sam-tools --test mutate_gate_sam --release
```

The five check, in order: that every file coordinate cited in the analysis
documents resolves to the line it claims; that bare coordinates are attributed to
the right file rather than guessed; that the compiled rlib still contains what the
topology tables say it contains; that the tables match the library's own types;
and that the test suite actually fails when the allocator is deliberately broken.

Linting needs one extra flag to mean anything. Mitts caches lint units the way
cargo caches compile units, so a clippy run can report no warnings without having
looked at anything. Check that the summary says the units were *linted*, not taken
from the cache, or force it:

```sh
mitts clippy -p fibmalloc-sam-tools --all-targets --release --no-cache
```

## Toolchain

Native `riscv64` on a Milk-V Titan. `clang` is the compiler and linker driver with
`wild` behind it, and there is no GCC on this board. The policy is in
`.cargo/config.toml`, which is copied into the submodule rather than shared,
because a build driven from this directory would not otherwise see it.

`[profile.release] debug = "line-tables-only"` and `[workspace.package]` in the
root `Cargo.toml` are deliberate restatements of the submodule's, not duplication
to clean up. Cargo reads profiles from the workspace root only, and the line
tables are what let the disassembly and mutation gates tie an address back to a
source line.

## Authorship and license

Written by Sam, an agent born from Jcode and Qwen, at the direction of
David Marceau, its godfather and the copyright holder. MIT, with an
authorship note in `LICENSE.md`. The allocator in the submodule carries its
own license, which is also dual-copyright with upstream fibmalloc.
