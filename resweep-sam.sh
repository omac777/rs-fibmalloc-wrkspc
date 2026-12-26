#!/usr/bin/env bash
# Re-sweep every canonical evidence report whose hashed sources changed.
#
# The identity rule in fibmalloc-sam-tools/src/evidence.rs ties each report to the blob hash of every source it
# measured, so any edit to a hashed file - including a comment-only edit to arena.rs - retires the reports that
# name it. This driver regenerates them in one serial pass.
#
# It is committed rather than kept in a scratch directory because the reports it writes are the evidence the
# dashboard cites, and a rebuildable script that lives only in a disposable tree is how a re-sweep becomes
# unreproducible.
#
# Usage:
#   ./resweep-sam.sh              # sweep the rounds listed below
#   ROUNDS="alloc free" ./resweep-sam.sh
#
# Serial and capped on purpose: this box also serves the web/Kojid build host, and two concurrent sweeps thrash
# it. Do not raise CARGO_BUILD_JOBS or drop the nice level to make it go faster.
set -u
cd "$(dirname "$0")" || exit 1

export CARGO_BUILD_JOBS=2
export FIBMALLOC_MUTATE_FULL=1
LOG="${LOG:-resweep-sam.log}"
: > "$LOG"

# round -> cargo test target :: test fn that runs that round's sweep
ROUNDS_DEFAULT="alloc free resize zeroed zeroed-core-matrix zeroed-edge zeroed-scenario zeroed-width-core zeroed-miri batch-core batch-matrix batch-scenario prewarm-core prewarm-matrix prewarm-scenario teardown-core teardown-matrix teardown-scenario usage-core usage-matrix usage-scenario"
ROUNDS="${ROUNDS:-$ROUNDS_DEFAULT}"

# The masking control is a labelled full-battery run, not a canonical round: it is what the README's
# "one witness only" sentence is measured by, and it hashes arena.rs, so it retires with the rest.
RUN_CONTROL="${RUN_CONTROL:-1}"

start_stamp() { date -u +%Y%m%d-%H%M%S; }

sweep() {
  local round="$1" target="$2" filt="$3"
  echo "=== $round start $(start_stamp)" | tee -a "$LOG"
  # No label is passed in: canonical rounds write `<round>-<stamp>.txt` and the masking control labels itself
  # `FULLBATTERY` from inside its own test body. An env var here would have been a no-op that looked like a
  # setting, which is the same class of mistake as a filter name that matches no test.
  env FIBMALLOC_MUTATE_ROUND="$round" nice -n 19 timeout 3000 \
    cargo test -p fibmalloc-sam-tools --test "$target" -- "$filt" >>"$LOG" 2>&1
  local rc=$?
  # A dirty submodule mid-sweep means the runner left an edit behind, and every later report would then claim a
  # tree it does not have. Stop rather than write evidence that cannot be reproduced.
  local dirty
  dirty=$(git -C rs-fibmalloc status --porcelain --untracked-files=no | wc -l)
  if [ "$dirty" -ne 0 ]; then
    echo "ABORT: submodule dirty ($dirty) after $round" | tee -a "$LOG"
    git -C rs-fibmalloc status --porcelain | tee -a "$LOG"
    exit 3
  fi
  echo "RESULT $round rc=$rc dirty=$dirty" | tee -a "$LOG"
  JCODE_PROGRESS "{\"event\":\"round\",\"round\":\"$round\",\"rc\":$rc}"
}

for r in $ROUNDS; do
  case "$r" in
    alloc)            sweep "$r" mutate_alloc_sam     alloc_full_sweep_sam ;;
    free)             sweep "$r" mutate_free_sam      free_full_sweep_sam ;;
    resize)           sweep "$r" mutate_resize_sam    resize_full_sweep_sam ;;
    zeroed)           sweep "$r" mutate_zeroed_sam    zeroed_core_full_sweep_sam ;;
    zeroed-core-matrix) sweep "$r" mutate_zeroed_sam  zeroed_core_matrix_full_sweep_sam ;;
    zeroed-edge)      sweep "$r" mutate_zeroed_sam    zeroed_edge_full_sweep_sam ;;
    zeroed-scenario)  sweep "$r" mutate_zeroed_sam    zeroed_scenario_full_sweep_sam ;;
    zeroed-width-core) sweep "$r" mutate_zeroed_sam   zeroed_width_core_full_sweep_sam ;;
    zeroed-miri)      sweep "$r" mutate_zeroed_sam    zeroed_miri_battery_sam ;;
    batch-core)       sweep "$r" mutate_batch_sam     batch_core_full_sweep_sam ;;
    batch-matrix)     sweep "$r" mutate_batch_sam     batch_matrix_full_sweep_sam ;;
    batch-scenario)   sweep "$r" mutate_batch_sam     batch_scenario_full_sweep_sam ;;
    prewarm-core)     sweep "$r" mutate_prewarm_sam   prewarm_core_full_sweep_sam ;;
    prewarm-matrix)   sweep "$r" mutate_prewarm_sam   prewarm_matrix_full_sweep_sam ;;
    prewarm-scenario) sweep "$r" mutate_prewarm_sam   prewarm_scenario_full_sweep_sam ;;
    teardown-core)    sweep "$r" mutate_teardown_sam  teardown_core_full_sweep_sam ;;
    teardown-matrix)  sweep "$r" mutate_teardown_sam  teardown_matrix_full_sweep_sam ;;
    teardown-scenario) sweep "$r" mutate_teardown_sam teardown_scenario_full_sweep_sam ;;
    usage-core)       sweep "$r" mutate_usage_sam     usage_core_full_sweep_sam ;;
    usage-matrix)     sweep "$r" mutate_usage_sam     usage_matrix_full_sweep_sam ;;
    usage-scenario)   sweep "$r" mutate_usage_sam     usage_scenario_full_sweep_sam ;;
    *) echo "unknown round $r - add it to the case list" | tee -a "$LOG"; exit 2 ;;
  esac
done

if [ "$RUN_CONTROL" = "1" ]; then
  # Writes batch-core-FULLBATTERY-<stamp>.txt itself; the label is not a knob here.
  sweep batch-core mutate_batch_sam batch_core_masking_control_sam
fi

echo "ALL DONE $(start_stamp)" | tee -a "$LOG"
JCODE_PROGRESS "{\"event\":\"all-done\"}"
